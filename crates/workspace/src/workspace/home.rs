use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, Theme, WindowExt as _};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, BoxShadow, Context, Corners, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Path as GpuiPath, PathBuilder, Pixels, Point, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity,
    Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder as _,
    px, size,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{
    NewBoard, NewTab, OpenFolder, OpenRecentFolder, Workspace, format_count, home_dir, tabular_nums,
};
use crate::KEY_CONTEXT as WORKSPACE_KEY_CONTEXT;
use crate::folder::is_markdown;
use crate::recent_folders::{self, Label};

pub(crate) const KEY_CONTEXT: &str = "Home";
pub(crate) const BINDING_CONTEXT: &str = "Workspace > Home";

gpui_kit::actions!(
    home,
    [
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        OpenSelected,
        OpenSelectedInNewWindow,
    ]
);

const TAB_RATIO: f32 = 0.06;
const PAPERS: usize = 3;
const CARD_ASPECT: f32 = 264. / 236.;
const MAX_SCAN_DEPTH: usize = 12;
const MAX_SCAN_ENTRIES: usize = 10_000;
const MAX_PREVIEW_BYTES: usize = 4096;
const MAX_EXCERPT_CHARS: usize = 180;
const MAX_TITLE_CHARS: usize = 96;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NotePreview {
    pub(super) title: SharedString,
    pub(super) excerpt: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct FolderSnapshot {
    pub(super) missing: bool,
    pub(super) truncated: bool,
    pub(super) note_count: usize,
    whiteboard_count: usize,
    pub(super) latest_note: Option<NotePreview>,
    pub(super) paper_seeds: [u64; PAPERS],
}

impl FolderSnapshot {
    fn document_count(&self) -> usize {
        self.note_count + self.whiteboard_count
    }

    fn count_label(&self) -> SharedString {
        if self.missing {
            return "Unavailable".into();
        }
        let count = self.document_count();
        if self.truncated && count == 0 {
            return "Large folder".into();
        }
        let noun = match (self.note_count, self.whiteboard_count) {
            (_, 0) => "note",
            (0, _) => "whiteboard",
            _ => "document",
        };
        let suffix = if self.truncated { "+" } else { "" };
        let plural = if count == 1 && !self.truncated {
            ""
        } else {
            "s"
        };
        format!("{}{suffix} {noun}{plural}", format_count(count)).into()
    }
}

#[derive(Clone, Copy)]
struct Spring1D {
    p: f32,
    v: f32,
    to: f32,
    k: f32,
    d: f32,
}

impl Spring1D {
    fn new(p: f32, k: f32, d: f32) -> Self {
        Self { p, v: 0., to: p, k, d }
    }

    fn snap(&mut self) {
        self.p = self.to;
        self.v = 0.;
    }

    fn step(&mut self, dt: f32) -> bool {
        const MAX_SUBSTEP: f32 = 1. / 240.;
        let steps = ((dt / MAX_SUBSTEP).ceil() as usize).clamp(1, 8);
        let h = dt / steps as f32;
        for _ in 0..steps {
            let accel = -self.k * (self.p - self.to) - self.d * self.v;
            self.v += accel * h;
            self.p += self.v * h;
        }
        if self.v.abs() < 0.0008 && (self.p - self.to).abs() < 0.0008 {
            self.snap();
            false
        } else {
            true
        }
    }
}

struct FolderFx {
    open: Spring1D,
    papers: [Spring1D; PAPERS],
    dip: Spring1D,
    last: Option<Instant>,
}

impl FolderFx {
    fn new() -> Self {
        Self {
            open: Spring1D::new(0., 260., 21.),
            papers: [
                Spring1D::new(0., 320., 21.),
                Spring1D::new(0., 230., 18.),
                Spring1D::new(0., 170., 15.5),
            ],
            dip: Spring1D::new(0., 520., 15.),
            last: None,
        }
    }

    fn settle(&mut self, dt: f32, animate: bool) -> bool {
        let mut moving = false;
        for spring in [&mut self.open, &mut self.dip]
            .into_iter()
            .chain(self.papers.iter_mut())
        {
            if animate {
                moving |= spring.step(dt);
            } else {
                spring.snap();
            }
        }
        if !moving {
            self.last = None;
        }
        moving
    }
}

#[derive(Clone, Copy)]
struct PaperPose {
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    rot: f32,
    seed: u64,
}

impl PaperPose {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.rot.sin_cos();
        let (lx, ly) = (x - self.w / 2., y - self.h / 2.);
        (self.cx + lx * c - ly * s, self.cy + lx * s + ly * c)
    }
}

#[derive(Clone)]
struct CardPose {
    w: f32,
    h: f32,
    lift: f32,
    open: f32,
    yl: f32,
    yr: f32,
    inset: f32,
    papers: [PaperPose; PAPERS],
}

#[derive(Clone, Copy)]
struct CardPalette {
    is_dark: bool,
    plate_top: Hsla,
    plate_bottom: Hsla,
    paper_fill: Hsla,
    paper_rim: Hsla,
    paper_head: Hsla,
    paper_line: Hsla,
    glass_top: Hsla,
    glass_bottom: Hsla,
    glass_tint_top: Hsla,
    glass_tint_bottom: Hsla,
    glass_hair: Hsla,
    glass_lit: Hsla,
    paper_shadow: Hsla,
    card_shadow_base: f32,
    card_shadow_lift: f32,
}

impl CardPalette {
    fn from_theme(theme: &Theme) -> Self {
        let is_dark = theme.is_dark();
        let fg = theme.foreground;
        let bg = theme.background;
        let raised = if is_dark { theme.secondary } else { bg };
        let glass_surface = if is_dark { theme.popover } else { bg };
        Self {
            is_dark,
            plate_top: fg.opacity(if is_dark { 0.115 } else { 0.105 }),
            plate_bottom: fg.opacity(if is_dark { 0.06 } else { 0.065 }),
            paper_fill: raised,
            paper_rim: fg.opacity(if is_dark { 0.10 } else { 0.085 }),
            paper_head: fg.opacity(0.52),
            paper_line: fg.opacity(if is_dark { 0.11 } else { 0.095 }),
            glass_top: glass_surface.opacity(0.78),
            glass_bottom: glass_surface.opacity(if is_dark { 0.96 } else { 0.97 }),
            glass_tint_top: fg.opacity(if is_dark { 0.02 } else { 0.012 }),
            glass_tint_bottom: fg.opacity(if is_dark { 0.05 } else { 0.036 }),
            glass_hair: fg.opacity(if is_dark { 0.10 } else { 0.075 }),
            glass_lit: if is_dark {
                fg.opacity(0.20)
            } else {
                bg.opacity(0.92)
            },
            paper_shadow: gpui_kit::black().opacity(if is_dark { 0.32 } else { 0.07 }),
            card_shadow_base: if is_dark { 0.34 } else { 0.06 },
            card_shadow_lift: if is_dark { 0.10 } else { 0.04 },
        }
    }
}

#[derive(Clone, Copy)]
struct PaperMotion {
    rest: (f32, f32, f32),
    rise: (f32, f32, f32),
}

const PAPER_MOTIONS: [PaperMotion; PAPERS] = [
    PaperMotion {
        rest: (0.0, 0.16, 0.0),
        rise: (0.0, -0.072, 0.0),
    },
    PaperMotion {
        rest: (0.03, 0.135, 2.5),
        rise: (0.028, -0.056, 2.0),
    },
    PaperMotion {
        rest: (-0.035, 0.115, -3.0),
        rise: (-0.028, -0.05, -2.5),
    },
];

struct FolderCard {
    parent: WeakEntity<HomeView>,
    home_focus: FocusHandle,
    path: PathBuf,
    label: Label,
    pinned: bool,
    card_id: SharedString,
    pin_id: SharedString,
    more_id: SharedString,
    a11y_label: SharedString,
    count_text: SharedString,
    snapshot: FolderSnapshot,
    scanned: bool,
    fx: FolderFx,
    hovered: bool,
    selected: bool,
    card_size: Rc<Cell<(f32, f32)>>,
}

impl FolderCard {
    fn new(
        parent: WeakEntity<HomeView>,
        home_focus: FocusHandle,
        path: PathBuf,
        label: Label,
        pinned: bool,
        card_size: Rc<Cell<(f32, f32)>>,
    ) -> Self {
        let display = path.display().to_string();
        let snapshot = FolderSnapshot {
            paper_seeds: default_seeds(&path),
            ..Default::default()
        };
        let a11y_label = SharedString::from(folder_display_name(&path));
        Self {
            parent,
            home_focus,
            path,
            label,
            pinned,
            card_id: SharedString::from(format!("home-folder-{display}")),
            pin_id: SharedString::from(format!("home-pin-{display}")),
            more_id: SharedString::from(format!("home-more-{display}")),
            a11y_label,
            count_text: "Scanning…".into(),
            snapshot,
            scanned: false,
            fx: FolderFx::new(),
            hovered: false,
            selected: false,
            card_size,
        }
    }

    fn update_metadata(&mut self, label: Label, pinned: bool, cx: &mut Context<Self>) {
        if self.label != label || self.pinned != pinned {
            self.label = label;
            self.pinned = pinned;
            cx.notify();
        }
    }

    fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        if self.selected != selected {
            self.selected = selected;
            cx.notify();
        }
    }

    fn set_snapshot(&mut self, snapshot: FolderSnapshot, cx: &mut Context<Self>) {
        let changed = !self.scanned || self.snapshot != snapshot;
        self.scanned = true;
        if !changed {
            return;
        }
        self.count_text = snapshot.count_label();
        self.a11y_label = SharedString::from(format!(
            "{}, {}",
            folder_display_name(&self.path),
            self.count_text
        ));
        self.snapshot = snapshot;
        cx.notify();
    }
}

impl Render for FolderCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card_w, card_h) = self.card_size.get();
        let rem = window.rem_size();
        let theme = cx.theme();
        let palette = CardPalette::from_theme(theme);
        let animate = !cx.reduce_motion();
        let now = Instant::now();
        let is_selected = self.selected && self.home_focus.is_focused(window);

        let dt = self
            .fx
            .last
            .replace(now)
            .map_or(1. / 120., |prev| now.duration_since(prev).as_secs_f32().min(0.032));
        let target = if self.hovered || is_selected { 1. } else { 0. };
        self.fx.open.to = target;
        for paper in &mut self.fx.papers {
            paper.to = target;
        }
        if self.fx.settle(dt, animate) {
            window.request_animation_frame();
        }

        let open = self.fx.open.p;
        let dip = self.fx.dip.p;
        let lift = -5. * open + 3. * dip;
        let lean = 0.03 * card_h * open + 0.05 * card_h * dip;

        let pw = 0.80 * card_w;
        let ph = 0.64 * card_h;
        let papers = std::array::from_fn(|ix| {
            let PaperMotion { rest, rise } = PAPER_MOTIONS[ix];
            let progress = self.fx.papers[ix].p;
            let dx = (rest.0 + rise.0 * progress) * card_w;
            let top = (rest.1 + rise.1 * progress) * card_h + lift;
            PaperPose {
                cx: card_w / 2. + dx,
                cy: top + ph / 2.,
                w: pw,
                h: ph,
                rot: (rest.2 + rise.2 * progress).to_radians(),
                seed: self.snapshot.paper_seeds[ix],
            }
        });

        let pose = CardPose {
            w: card_w,
            h: card_h,
            lift,
            open,
            yl: 0.49 * card_h + lean,
            yr: 0.54 * card_h + lean,
            inset: -3. * open,
            papers,
        };

        let hidden = crate::settings_file::hide_note_previews(cx);
        let back_pose = pose.clone();
        let visible_papers = if self.snapshot.missing {
            0
        } else {
            self.snapshot.document_count().min(PAPERS)
        };
        let back_canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_back_plate(bounds.origin, &back_pose, palette, window);
                for (ix, paper) in back_pose.papers[..visible_papers].iter().enumerate().rev() {
                    paint_paper(bounds.origin, *paper, ix > 0 || hidden, palette, window);
                }
            },
        )
        .absolute()
        .inset_0();

        let front_paper = pose.papers[0];
        let paper_text_pad = rem * 0.75;
        let paper_title_size = rem * 0.78;
        let paper_body_size = rem * 0.64;
        let preview = self.snapshot.latest_note.as_ref().filter(|_| !hidden);
        let paper_content = preview.map(|note| {
            div()
                .absolute()
                .left(px(front_paper.cx - front_paper.w / 2.))
                .top(px(front_paper.cy - front_paper.h / 2.))
                .w(px(front_paper.w))
                .h(px(front_paper.h))
                .rounded(px(10.))
                .overflow_hidden()
                .px(paper_text_pad)
                .pt(rem * 0.65)
                .pb(rem * 0.5)
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(paper_title_size)
                        .line_height(paper_title_size * 1.32)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .line_clamp(2)
                        .child(note.title.clone()),
                )
                .when(!note.excerpt.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(paper_body_size)
                            .line_height(paper_body_size * 1.48)
                            .text_color(theme.muted_foreground)
                            .line_clamp(4)
                            .child(note.excerpt.clone()),
                    )
                })
        });

        let front_pose = pose.clone();
        let ring = theme.ring;
        let front_canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_glass_front(bounds.origin, &front_pose, palette, window);
                if is_selected {
                    paint_plate_outline(bounds.origin, &front_pose, ring.opacity(0.75), window);
                }
            },
        )
        .absolute()
        .inset_0();

        let reveal = open.clamp(0., 1.);
        let muted = theme.muted_foreground;
        let fg = theme.foreground;
        let surface_bg = if palette.is_dark {
            theme.popover
        } else {
            theme.background
        };
        let border_color = theme.input;
        let pinned = self.pinned;
        let pin_path = self.path.clone();
        let menu_path = self.path.clone();
        let ctx_path = self.path.clone();
        let click_path = self.path.clone();

        let action_buttons = div()
            .absolute()
            .right_0()
            .bottom_0()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .opacity(reveal)
            .child(
                Button::new(self.pin_id.clone())
                    .xsmall()
                    .outline()
                    .rounded_full()
                    .size_6()
                    .bg(surface_bg)
                    .border_color(border_color)
                    .icon(
                        Icon::new(if pinned {
                            AssetIcon::PinOff
                        } else {
                            AssetIcon::Pin
                        })
                        .xsmall(),
                    )
                    .text_color(muted)
                    .accessibility_label(if pinned { "Unpin folder" } else { "Pin folder" })
                    .tooltip(if pinned { "Unpin" } else { "Pin" })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        recent_folders::set_pinned(&pin_path, !pinned, cx);
                    }),
            )
            .child(
                Button::new(self.more_id.clone())
                    .xsmall()
                    .outline()
                    .rounded_full()
                    .size_6()
                    .bg(surface_bg)
                    .border_color(border_color)
                    .icon(Icon::new(IconName::Ellipsis).xsmall())
                    .text_color(muted)
                    .accessibility_label("Folder actions")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        folder_card_menu(menu, &menu_path, pinned)
                    }),
            );

        let actions_room = px(reveal * (f32::from(rem) * 3.5));
        let label_layer = div()
            .absolute()
            .left(rem * 0.9)
            .right(rem * 0.75)
            .bottom(px((f32::from(rem) * 0.8 - lift).max(4.)))
            .flex()
            .items_end()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mr(actions_room)
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rem * 0.875)
                                    .line_height(rem * 1.15)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(self.label.name.clone()),
                            )
                            .when(pinned, |el| {
                                el.child(
                                    Icon::new(AssetIcon::Pin)
                                        .xsmall()
                                        .flex_none()
                                        .text_color(muted),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .min_w_0()
                            .text_size(rem * 0.72)
                            .line_height(rem * 0.95)
                            .text_color(muted)
                            .font_features(tabular_nums())
                            .child(div().flex_none().child(self.count_text.clone()))
                            .when_some(self.label.parents.clone(), |el, parents| {
                                el.child(div().flex_none().child("·"))
                                    .child(div().min_w_0().truncate().child(parents))
                            }),
                    ),
            )
            .child(action_buttons);

        div()
            .id(self.card_id.clone())
            .relative()
            .flex_none()
            .w(px(card_w))
            .h(px(card_h))
            .role(gpui_kit::Role::Button)
            .aria_label(self.a11y_label.clone())
            .on_hover(cx.listener(|this, hovering: &bool, _, cx| {
                this.hovered = *hovering;
                if *hovering {
                    this.selected = false;
                    let parent = this.parent.clone();
                    cx.defer(move |cx| {
                        let _ = parent.update(cx, |home, cx| home.clear_selection(cx));
                    });
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.fx.dip.v = 18.;
                    this.selected = false;
                    let parent = this.parent.clone();
                    cx.defer(move |cx| {
                        let _ = parent.update(cx, |home, cx| home.clear_selection(cx));
                    });
                    cx.notify();
                }),
            )
            .on_click(move |event, window, cx| {
                let new_window = event.modifiers().secondary();
                window.dispatch_action(
                    Box::new(OpenRecentFolder {
                        path: click_path.clone(),
                        new_window,
                    }),
                    cx,
                );
            })
            .child(back_canvas)
            .children(paper_content)
            .child(front_canvas)
            .child(label_layer)
            .context_menu(move |menu, _, _| folder_card_menu(menu, &ctx_path, pinned))
    }
}

pub(super) struct HomeView {
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    active: bool,
    hide_note_previews: bool,
    order: Vec<PathBuf>,
    cards: HashMap<PathBuf, Entity<FolderCard>>,
    card_size: Rc<Cell<(f32, f32)>>,
    scan_cancel: Option<Arc<AtomicBool>>,
    scan_task: Option<Task<()>>,
    in_flight: HashSet<PathBuf>,
    selected: Option<PathBuf>,
    shelf_width: Rc<Cell<Pixels>>,
    last_cols: Cell<usize>,
    _subscriptions: Vec<Subscription>,
}

impl HomeView {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let mut subscriptions = vec![recent_folders::observe_in(cx, |this, cx| {
            let new_paths = this.sync_cards(cx);
            if this.active && !new_paths.is_empty() {
                this.scan_paths(new_paths, false, cx);
            }
            cx.notify();
        })];
        subscriptions.push(crate::settings_file::observe(cx, |this, cx| {
            let hidden = crate::settings_file::hide_note_previews(cx);
            if this.hide_note_previews == hidden {
                return;
            }
            this.hide_note_previews = hidden;
            if hidden {
                for card in this.cards.values() {
                    card.update(cx, |card, cx| {
                        card.snapshot.latest_note = None;
                        cx.notify();
                    });
                }
            }
            this.refresh(cx);
        }));
        let mut view = Self {
            hide_note_previews: crate::settings_file::hide_note_previews(cx),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            active: false,
            order: Vec::new(),
            cards: HashMap::new(),
            card_size: Rc::new(Cell::new((210., 210. * CARD_ASPECT))),
            scan_cancel: None,
            scan_task: None,
            in_flight: HashSet::new(),
            selected: None,
            shelf_width: Rc::new(Cell::new(Pixels::ZERO)),
            last_cols: Cell::new(3),
            _subscriptions: subscriptions,
        };
        view.sync_cards(cx);
        view
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    pub(super) fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            self.refresh(cx);
        } else {
            self.cancel_scan();
            self.clear_selection(cx);
        }
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        self.clear_selection(cx);
        self.sync_cards(cx);
        let paths = self.order.clone();
        self.scan_paths(paths, true, cx);
        cx.notify();
    }

    fn cancel_scan(&mut self) {
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.scan_task = None;
        self.in_flight.clear();
    }

    fn sync_cards(&mut self, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let folders = recent_folders::recent(cx);
        let labels = recent_folders::label_parts(&folders);
        let live: HashSet<PathBuf> = folders
            .iter()
            .map(|folder| folder.path().to_path_buf())
            .collect();
        self.cards.retain(|path, _| live.contains(path));
        self.in_flight.retain(|path| live.contains(path));
        if self
            .selected
            .as_ref()
            .is_some_and(|path| !live.contains(path))
        {
            self.selected = None;
        }

        let parent = cx.weak_entity();
        let home_focus = self.focus_handle.clone();
        let mut order = Vec::with_capacity(folders.len());
        let mut unscanned = Vec::new();
        for (folder, label) in folders.into_iter().zip(labels) {
            let path = folder.path().to_path_buf();
            let pinned = folder.is_pinned();
            if let Some(card) = self.cards.get(&path) {
                card.update(cx, |card, cx| card.update_metadata(label, pinned, cx));
                if !card.read(cx).scanned && !self.in_flight.contains(&path) {
                    unscanned.push(path.clone());
                }
            } else {
                let card = cx.new(|_| {
                    FolderCard::new(
                        parent.clone(),
                        home_focus.clone(),
                        path.clone(),
                        label,
                        pinned,
                        self.card_size.clone(),
                    )
                });
                self.cards.insert(path.clone(), card);
                unscanned.push(path.clone());
            }
            order.push(path);
        }
        self.order = order;
        unscanned
    }

    fn scan_paths(&mut self, paths: Vec<PathBuf>, replace_running: bool, cx: &mut Context<Self>) {
        let paths = if replace_running {
            self.cancel_scan();
            paths
        } else if self.scan_task.is_some() {
            let mut combined: Vec<PathBuf> = self
                .order
                .iter()
                .filter(|path| self.in_flight.contains(*path) || paths.contains(*path))
                .cloned()
                .collect();
            for path in paths {
                if !combined.contains(&path) {
                    combined.push(path);
                }
            }
            self.cancel_scan();
            combined
        } else {
            paths
        };
        if paths.is_empty() {
            return;
        }

        self.in_flight.extend(paths.iter().cloned());
        let cancel = Arc::new(AtomicBool::new(false));
        self.scan_cancel = Some(cancel.clone());
        let (tx, mut rx) = mpsc::unbounded();
        let show_previews = !self.hide_note_previews;
        cx.background_spawn({
            let cancel = cancel.clone();
            async move {
                for path in paths {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let snapshot = scan_folder_preview_cancellable(&path, &cancel, show_previews);
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if tx.unbounded_send((path, snapshot)).is_err() {
                        break;
                    }
                }
            }
        })
        .detach();

        self.scan_task = Some(cx.spawn(async move |this, cx| {
            while let Some((path, snapshot)) = rx.next().await {
                let keep_going = this
                    .update(cx, |this, cx| {
                        this.in_flight.remove(&path);
                        if let Some(card) = this.cards.get(&path) {
                            card.update(cx, |card, cx| card.set_snapshot(snapshot, cx));
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
            let _ = this.update(cx, |this, _| {
                this.scan_task = None;
                this.scan_cancel = None;
                this.in_flight.clear();
            });
        }));
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.selected.take()
            && let Some(card) = self.cards.get(&prev)
        {
            card.update(cx, |card, cx| card.set_selected(false, cx));
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.order.is_empty() {
            self.clear_selection(cx);
            return;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|path| self.order.iter().position(|candidate| candidate == path));
        let next = match current {
            Some(ix) => (ix as isize + delta).clamp(0, self.order.len() as isize - 1) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    self.order.len() - 1
                }
            }
        };
        let next_path = self.order[next].clone();
        if self.selected.as_ref() != Some(&next_path) {
            self.clear_selection(cx);
            if let Some(card) = self.cards.get(&next_path) {
                card.update(cx, |card, cx| card.set_selected(true, cx));
            }
            self.selected = Some(next_path);
        }
        let cols = self.last_cols.get().max(1);
        self.scroll_handle.scroll_to_item(next / cols);
    }

    fn open_selected(&mut self, new_window: bool, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.selected.clone().or_else(|| self.order.first().cloned());
        let Some(path) = path else {
            return;
        };
        self.clear_selection(cx);
        window.dispatch_action(Box::new(OpenRecentFolder { path, new_window }), cx);
    }
}

fn folder_card_menu(
    menu: gpui_kit::component::menu::PopupMenu,
    path: &Path,
    pinned: bool,
) -> gpui_kit::component::menu::PopupMenu {
    let open_path = path.to_path_buf();
    let new_win_path = path.to_path_buf();
    let pin_path = path.to_path_buf();
    let reveal_path = path.to_path_buf();
    let remove_path = path.to_path_buf();
    menu.item(PopupMenuItem::new("Open").on_click(move |_, window, cx| {
        window.dispatch_action(
            Box::new(OpenRecentFolder {
                path: open_path.clone(),
                new_window: false,
            }),
            cx,
        );
    }))
    .item(
        PopupMenuItem::new("Open in New Window").on_click(move |_, window, cx| {
            window.dispatch_action(
                Box::new(OpenRecentFolder {
                    path: new_win_path.clone(),
                    new_window: true,
                }),
                cx,
            );
        }),
    )
    .separator()
    .item(
        PopupMenuItem::new(if pinned { "Unpin" } else { "Pin" }).on_click(move |_, _, cx| {
            recent_folders::set_pinned(&pin_path, !pinned, cx);
        }),
    )
    .item(
        PopupMenuItem::new("Reveal in Finder").on_click(move |_, _, cx| {
            cx.reveal_path(&reveal_path);
        }),
    )
    .separator()
    .item(
        PopupMenuItem::new("Remove from Recent").on_click(move |_, _, cx| {
            recent_folders::remove(&remove_path, cx);
        }),
    )
}

impl Focusable for HomeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for HomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let fg = theme.foreground;
        let muted_fg = theme.muted_foreground;
        let rem = window.rem_size();
        let rem_f = f32::from(rem);

        let new_whiteboard = |id: &'static str| {
            Button::new(id)
                .small()
                .ghost()
                .icon(AssetIcon::Shapes)
                .label("New Whiteboard…")
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(NewBoard), cx);
                })
        };
        let hidden = self.hide_note_previews;
        let privacy_label = if hidden {
            "Show note previews"
        } else {
            "Hide note previews"
        };
        let header = div()
            .flex()
            .flex_wrap()
            .flex_none()
            .items_center()
            .justify_between()
            .px_6()
            .pt(px(7.))
            .pb_3()
            .gap_3()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .flex()
                    .items_center()
                    .gap_1()
                    .child("Folders")
                    .child(
                        Button::new("home-privacy")
                            .small()
                            .ghost()
                            .text_color(muted_fg)
                            .icon(if hidden {
                                AssetIcon::Eye
                            } else {
                                AssetIcon::EyeOff
                            })
                            .tooltip(privacy_label)
                            .accessibility_label(privacy_label)
                            .on_click(move |_, window, cx| {
                                let result = crate::settings_file::try_update(cx, |settings| {
                                    settings.hide_note_previews = !hidden;
                                });
                                if result.is_err() {
                                    let message = if crate::settings_file::hide_note_previews(cx) == hidden {
                                        "Couldn’t change note preview visibility."
                                    } else if hidden {
                                        "Couldn’t save this setting. Note previews may be hidden after restart."
                                    } else {
                                        "Couldn’t save this setting. Note previews may reappear after restart."
                                    };
                                    window.push_notification(Notification::error(message), cx);
                                }
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .min_h_7()
                    .child(
                        Button::new("home-new-note")
                            .small()
                            .ghost()
                            .text_color(muted_fg)
                            .icon(AssetIcon::FilePlus)
                            .label("New Note")
                            .tooltip_with_action(
                                "New note",
                                &NewTab,
                                Some(WORKSPACE_KEY_CONTEXT),
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(NewTab), cx);
                            }),
                    )
                    .child(new_whiteboard("home-new-whiteboard").text_color(muted_fg))
                    .child(
                        Button::new("home-open-folder")
                            .small()
                            .ghost()
                            .text_color(muted_fg)
                            .icon(IconName::FolderOpen)
                            .label("Open Folder…")
                            .tooltip_with_action(
                                "Open folder…",
                                &OpenFolder,
                                Some(WORKSPACE_KEY_CONTEXT),
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(OpenFolder), cx);
                            }),
                    ),
            );

        let body = if self.order.is_empty() {
            Empty::new()
                .flex_1()
                .justify_center()
                .px_8()
                .header(
                    EmptyHeader::new()
                        .media(
                            EmptyMedia::new()
                                .with_variant(EmptyMediaVariant::Icon)
                                .child(Icon::new(IconName::FolderOpen)),
                        )
                        .title(EmptyTitle::new().child("No folders yet"))
                        .description(
                            EmptyDescription::new()
                                .child("Open a folder to browse your notes and whiteboards."),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .child(
                            Button::new("home-empty-open-folder")
                                .small()
                                .outline()
                                .icon(IconName::FolderOpen)
                                .label("Open Folder…")
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(OpenFolder), cx);
                                }),
                        )
                        .child(
                            Button::new("home-empty-new-note")
                                .small()
                                .ghost()
                                .icon(AssetIcon::FilePlus)
                                .label("New Note")
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(NewTab), cx);
                                }),
                        )
                        .child(new_whiteboard("home-empty-new-whiteboard")),
                )
                .into_any_element()
        } else {
            let pad_x = rem_f * 1.5;
            let gap_x = rem_f * 1.125;
            let gap_y = rem_f * 1.35;
            let measured = f32::from(self.shelf_width.get());
            let inner_w = if measured > 100. {
                (measured - 2. * pad_x).max(rem_f * 20.)
            } else {
                (f32::from(window.viewport_size().width) - rem_f * 16. - 2. * pad_x)
                    .max(rem_f * 20.)
            };
            let min_card_w = rem_f * 12.25;
            let cols = (((inner_w + gap_x) / (min_card_w + gap_x)).floor() as usize).max(2);
            self.last_cols.set(cols);
            let card_w = ((inner_w - gap_x * (cols.saturating_sub(1)) as f32) / cols as f32)
                .max(rem_f * 9.5);
            let card_h = card_w * CARD_ASPECT;
            self.card_size.set((card_w, card_h));

            let rows: Vec<AnyElement> = self
                .order
                .chunks(cols)
                .map(|chunk| {
                    div()
                        .flex()
                        .flex_none()
                        .items_start()
                        .gap(px(gap_x))
                        .children(
                            chunk
                                .iter()
                                .filter_map(|path| self.cards.get(path).cloned()),
                        )
                        .into_any_element()
                })
                .collect();

            let width_cell = self.shelf_width.clone();
            let weak = cx.weak_entity();
            let measure = canvas(
                move |bounds, window, cx| {
                    let prev = width_cell.get();
                    let width = bounds.size.width;
                    if (f32::from(prev) - f32::from(width)).abs() > 0.5 {
                        width_cell.set(width);
                        let weak = weak.clone();
                        window.defer(cx, move |_, cx| {
                            weak.update(cx, |_, cx| cx.notify()).ok();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();

            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(measure)
                .child(
                    div()
                        .id("home-shelf")
                        .size_full()
                        .flex()
                        .flex_col()
                        .gap(px(gap_y))
                        .px(px(pad_x))
                        .pt(rem * 0.5)
                        .pb(rem * 1.75)
                        .track_scroll(&self.scroll_handle)
                        .overflow_y_scrollbar()
                        .children(rows),
                )
                .into_any_element()
        };

        div()
            .id("home-view")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.clear_selection(cx);
                    this.focus(window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| this.move_selection(1, cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                let step = this.last_cols.get().max(1) as isize;
                this.move_selection(-step, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                let step = this.last_cols.get().max(1) as isize;
                this.move_selection(step, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, window, cx| {
                this.open_selected(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSelectedInNewWindow, window, cx| {
                this.open_selected(true, window, cx);
            }))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(header)
            .child(body)
    }
}

impl Workspace {
    pub(super) fn render_home_sidebar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let reading = self.folder_task.is_some();
        let enabled = !reading && !self.is_busy();
        let folders = recent_folders::recent(cx);
        let labels = recent_folders::label_parts(&folders);
        let theme = cx.theme();
        let rem = window.rem_size();
        let muted = theme.muted_foreground;
        let radius = rem * crate::chrome::SIDEBAR_ROW_RADIUS_REMS;
        let row_height = rem * crate::chrome::SIDEBAR_ROW_HEIGHT_REMS;
        let sidebar_inset = rem * crate::chrome::SIDEBAR_INSET_REMS;
        let active_folder = self.folder.as_deref();
        let home_open = self.home_open;
        let home_icon_color = crate::chrome::sidebar_icon_color(home_open, cx);

        let home_row = ListItem::new("sidebar-home")
            .h(row_height)
            .px_0()
            .py_0()
            .pl(rem * 0.5)
            .pr(rem * 0.5)
            .rounded(radius)
            .text_size(crate::chrome::label_size())
            .selected(home_open)
            .accessibility_label("Home")
            .on_click(cx.listener(|this, _, window, cx| {
                this.set_home_open(true, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .child(
                        Icon::new(AssetIcon::House)
                            .small()
                            .flex_none()
                            .text_color(home_icon_color),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(home_open, |el| el.font_weight(FontWeight::MEDIUM))
                            .child("Home"),
                    ),
            );

        let home_prefix = home_dir();
        let folder_rows: Vec<AnyElement> = folders
            .iter()
            .zip(labels)
            .map(|(folder, label)| {
                let path = folder.path().to_path_buf();
                let pinned = folder.is_pinned();
                let is_current = !home_open && active_folder == Some(path.as_path());
                let a11y = label.to_string();
                let tooltip_path = label.parents.is_some().then(|| {
                    SharedString::from(
                        match home_prefix
                            .as_deref()
                            .and_then(|home| path.strip_prefix(home).ok())
                        {
                            Some(rel) => format!("~/{}", rel.display()),
                            None => path.display().to_string(),
                        },
                    )
                });
                let click_path = path.clone();
                let ctx_path = path.clone();
                let folder_icon_color = crate::chrome::sidebar_icon_color(is_current, cx);
                ListItem::new(SharedString::from(format!(
                    "sidebar-folder-{}",
                    path.display()
                )))
                .h(row_height)
                .px_0()
                .py_0()
                .pl(rem * 0.5)
                .pr(rem * 0.5)
                .rounded(radius)
                .text_size(crate::chrome::label_size())
                .selected(is_current)
                .disabled(!enabled)
                .accessibility_label(a11y)
                .when_some(tooltip_path, |el, location| {
                    el.tooltip(move |window, cx| Tooltip::new(location.clone()).build(window, cx))
                })
                .on_click(move |event, window, cx| {
                    window.dispatch_action(
                        Box::new(OpenRecentFolder {
                            path: click_path.clone(),
                            new_window: event.modifiers().secondary(),
                        }),
                        cx,
                    );
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .min_w_0()
                        .child(
                            Icon::new(IconName::Folder)
                                .small()
                                .flex_none()
                                .text_color(folder_icon_color),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(label.name)),
                )
                .suffix(move |_, _| {
                    div().when(pinned, |el| {
                        el.child(Icon::new(AssetIcon::Pin).xsmall().text_color(muted))
                    })
                })
                .context_menu(move |menu, _, _| folder_card_menu(menu, &ctx_path, pinned))
                .into_any_element()
            })
            .collect();

        let list_body = if reading && self.folder.is_none() {
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_3()
                .text_size(crate::chrome::label_size())
                .text_color(muted)
                .child(Spinner::new().xsmall())
                .child("Opening folder…")
                .into_any_element()
        } else if folder_rows.is_empty() {
            div()
                .px_2()
                .py_2()
                .text_xs()
                .text_color(muted)
                .child("No recent folders")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .children(folder_rows)
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .pb_2()
            .text_color(theme.sidebar_foreground)
            .child(div().flex_none().px(sidebar_inset).pt_2().child(home_row))
            .child(
                div()
                    .flex_none()
                    .h_px()
                    .my_2()
                    .mx(sidebar_inset)
                    .bg(theme.sidebar_border),
            )
            .child(
                div()
                    .flex_none()
                    .px(sidebar_inset)
                    .pl(sidebar_inset + rem * 0.5)
                    .pb_1()
                    .text_xs()
                    .text_color(muted)
                    .child("Folders"),
            )
            .child(
                div()
                    .id("home-sidebar-folders")
                    .flex_1()
                    .min_h_0()
                    .px(sidebar_inset)
                    .overflow_y_scrollbar()
                    .child(list_body),
            )
            .into_any_element()
    }
}

fn rounded_rect_path(
    origin: Point<Pixels>,
    center: (f32, f32),
    w: f32,
    h: f32,
    r: f32,
    rot: f32,
) -> Option<GpuiPath<Pixels>> {
    let mut pb = PathBuilder::fill();
    append_rounded_rect(&mut pb, origin, center, w, h, r, rot);
    pb.build().ok()
}

fn append_rounded_rect(
    pb: &mut PathBuilder,
    origin: Point<Pixels>,
    center: (f32, f32),
    w: f32,
    h: f32,
    r: f32,
    rot: f32,
) {
    let (s, c) = rot.sin_cos();
    let r = r.min(w / 2.).min(h / 2.);
    let mut first = true;
    for (ox, oy, start) in [
        (w / 2. - r, -h / 2. + r, -90.0_f32),
        (w / 2. - r, h / 2. - r, 0.0_f32),
        (-w / 2. + r, h / 2. - r, 90.0_f32),
        (-w / 2. + r, -h / 2. + r, 180.0_f32),
    ] {
        for i in 0..=6 {
            let angle = (start + 15. * i as f32).to_radians();
            let (x, y) = (ox + r * angle.cos(), oy + r * angle.sin());
            let pt = origin + point(px(center.0 + x * c - y * s), px(center.1 + x * s + y * c));
            if first {
                pb.move_to(pt);
                first = false;
            } else {
                pb.line_to(pt);
            }
        }
    }
    pb.close();
}

fn paint_back_plate(
    origin: Point<Pixels>,
    pose: &CardPose,
    palette: CardPalette,
    window: &mut Window,
) {
    if let Some(path) = plate_path(origin, pose.w, pose.h, pose.lift) {
        window.paint_path(
            path,
            linear_gradient(
                180.,
                linear_color_stop(palette.plate_top, 0.),
                linear_color_stop(palette.plate_bottom, 1.),
            ),
        );
    }
}

fn paint_plate_outline(
    origin: Point<Pixels>,
    pose: &CardPose,
    color: Hsla,
    window: &mut Window,
) {
    let mut pb = PathBuilder::stroke(px(1.5));
    trace_plate(&mut pb, origin, pose.w, pose.h, pose.lift);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn plate_path(origin: Point<Pixels>, w: f32, h: f32, lift: f32) -> Option<GpuiPath<Pixels>> {
    let mut pb = PathBuilder::fill();
    trace_plate(&mut pb, origin, w, h, lift);
    pb.build().ok()
}

fn trace_plate(pb: &mut PathBuilder, origin: Point<Pixels>, w: f32, h: f32, lift: f32) {
    let r = (w * 0.075).clamp(12., 18.);
    let top = TAB_RATIO * h + lift;
    let tab_top = lift;
    let tab = 0.40 * w;
    let pt = |x: f32, y: f32| origin + point(px(x), px(y));
    pb.move_to(pt(0., h - r + lift));
    pb.line_to(pt(0., tab_top + r));
    pb.curve_to(pt(r, tab_top), pt(0., tab_top));
    pb.line_to(pt(tab - 20., tab_top));
    pb.cubic_bezier_to(
        pt(tab + 12., top),
        pt(tab - 5., tab_top),
        pt(tab - 2., top),
    );
    pb.line_to(pt(w - r, top));
    pb.curve_to(pt(w, top + r), pt(w, top));
    pb.line_to(pt(w, h - r + lift));
    pb.curve_to(pt(w - r, h + lift), pt(w, h + lift));
    pb.line_to(pt(r, h + lift));
    pb.curve_to(pt(0., h - r + lift), pt(0., h + lift));
    pb.close();
}

fn paint_paper(
    origin: Point<Pixels>,
    paper: PaperPose,
    sketch: bool,
    palette: CardPalette,
    window: &mut Window,
) {
    let bounds = gpui_kit::Bounds::new(
        origin + point(px(paper.cx - paper.w / 2.), px(paper.cy - paper.h / 2.)),
        size(px(paper.w), px(paper.h)),
    );
    window.paint_drop_shadows(
        bounds,
        Corners::all(px(10.)),
        &[BoxShadow {
            color: palette.paper_shadow,
            offset: point(px(0.), px(3.)),
            blur_radius: px(10.),
            spread_radius: px(0.),
            inset: false,
        }],
    );
    if let Some(rim) = rounded_rect_path(
        origin,
        (paper.cx, paper.cy),
        paper.w + 1.,
        paper.h + 1.,
        10.5,
        paper.rot,
    ) {
        window.paint_path(rim, palette.paper_rim);
    }
    if let Some(fill) = rounded_rect_path(
        origin,
        (paper.cx, paper.cy),
        paper.w,
        paper.h,
        10.,
        paper.rot,
    ) {
        window.paint_path(fill, palette.paper_fill);
    }
    if !sketch {
        return;
    }
    let mut rng = paper.seed.max(1);
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % 1000) as f32 / 1000.
    };
    let pad = 12.;
    let full = (paper.w - 2. * pad).max(12.);
    let heading_len = full * (0.42 + 0.30 * next());
    if let Some(heading) = rounded_rect_path(
        origin,
        paper.at(pad + heading_len / 2., 16.),
        heading_len,
        4.,
        2.,
        paper.rot,
    ) {
        window.paint_path(heading, palette.paper_head);
    }
    let mut pb = PathBuilder::fill();
    let mut y = 30.;
    let mut has_lines = false;
    while y < paper.h - 16. {
        let len = if next() < 0.2 {
            full * (0.32 + 0.30 * next())
        } else {
            full * (0.70 + 0.28 * next())
        };
        append_rounded_rect(
            &mut pb,
            origin,
            paper.at(pad + len / 2., y),
            len,
            3.,
            1.5,
            paper.rot,
        );
        has_lines = true;
        y += 8.5;
    }
    if has_lines && let Ok(lines) = pb.build() {
        window.paint_path(lines, palette.paper_line);
    }
}

fn paint_glass_front(
    origin: Point<Pixels>,
    pose: &CardPose,
    palette: CardPalette,
    window: &mut Window,
) {
    let w = pose.w;
    let h = pose.h + pose.lift;
    let r = (w * 0.075).clamp(12., 18.);
    let yl = pose.yl + pose.lift;
    let yr = pose.yr + pose.lift;
    let i = pose.inset;
    let step = 0.44 * w;
    let pt = |x: f32, y: f32| origin + point(px(x), px(y));
    let trace_top_edge = |pb: &mut PathBuilder| {
        pb.move_to(pt(i, yl + r));
        pb.curve_to(pt(i + r, yl), pt(i, yl));
        pb.line_to(pt(step - 14., yl));
        pb.cubic_bezier_to(
            pt(step + 24., yr),
            pt(step + 5., yl),
            pt(step + 5., yr),
        );
        pb.line_to(pt(w - i - r, yr));
        pb.curve_to(pt(w - i, yr + r), pt(w - i, yr));
    };

    let lift_norm = (-pose.lift / 5.).clamp(0., 1.);
    window.paint_drop_shadows(
        gpui_kit::Bounds::new(
            pt(6., yr + 10.),
            size(px((w - 12.).max(1.)), px((h - yr - 10.).max(1.))),
        ),
        Corners::all(px(r)),
        &[BoxShadow {
            color: gpui_kit::black()
                .opacity(palette.card_shadow_base + palette.card_shadow_lift * lift_norm),
            offset: point(px(0.), px(8. + 6. * lift_norm)),
            blur_radius: px(20. + 10. * lift_norm),
            spread_radius: px(-2.),
            inset: false,
        }],
    );

    let mut fill = PathBuilder::fill();
    trace_top_edge(&mut fill);
    fill.line_to(pt(w, h - r));
    fill.curve_to(pt(w - r, h), pt(w, h));
    fill.line_to(pt(r, h));
    fill.curve_to(pt(0., h - r), pt(0., h));
    fill.close();
    if let Ok(path) = fill.build() {
        window.paint_path(
            path.clone(),
            linear_gradient(
                180.,
                linear_color_stop(palette.glass_top, 0.),
                linear_color_stop(palette.glass_bottom, 0.42),
            ),
        );
        window.paint_path(
            path,
            linear_gradient(
                180.,
                linear_color_stop(palette.glass_tint_top, 0.),
                linear_color_stop(palette.glass_tint_bottom, 1.),
            ),
        );
    }

    let mut hair = PathBuilder::stroke(px(1.));
    trace_top_edge(&mut hair);
    hair.line_to(pt(w, h - r));
    hair.curve_to(pt(w - r, h), pt(w, h));
    hair.line_to(pt(r, h));
    hair.curve_to(pt(0., h - r), pt(0., h));
    hair.close();
    if let Ok(path) = hair.build() {
        window.paint_path(path, palette.glass_hair);
    }

    let mut lit = PathBuilder::stroke(px(1.5));
    trace_top_edge(&mut lit);
    if let Ok(path) = lit.build() {
        let boost = if palette.is_dark {
            0.80 + 0.20 * pose.open.clamp(0., 1.)
        } else {
            0.85 + 0.15 * pose.open.clamp(0., 1.)
        };
        window.paint_path(path, palette.glass_lit.opacity(boost));
    }
}

fn path_seed(path: &Path) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish().max(1)
}

fn default_seeds(path: &Path) -> [u64; PAPERS] {
    let base = path_seed(path);
    [
        base,
        base.wrapping_mul(6364136223846793005).wrapping_add(1),
        base.wrapping_mul(1442695040888963407).wrapping_add(3),
    ]
}

fn folder_display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn open_regular_nofollow(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        #[cfg(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        ))]
        const O_NOFOLLOW: i32 = 0x0100;
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "aarch64", target_arch = "arm")
        ))]
        const O_NOFOLLOW: i32 = 0o100000;
        #[cfg(all(
            target_os = "linux",
            not(any(target_arch = "aarch64", target_arch = "arm"))
        ))]
        const O_NOFOLLOW: i32 = 0o400000;
        opts.custom_flags(O_NOFOLLOW);
    }
    #[cfg(not(unix))]
    {
        if fs::symlink_metadata(path)?.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "symlink preview refused",
            ));
        }
    }
    let file = opts.open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

fn scan_folder_preview_cancellable(
    path: &Path,
    cancel: &AtomicBool,
    show_previews: bool,
) -> FolderSnapshot {
    let Ok(root_meta) = fs::symlink_metadata(path) else {
        return FolderSnapshot {
            missing: true,
            paper_seeds: default_seeds(path),
            ..Default::default()
        };
    };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return FolderSnapshot {
            missing: true,
            paper_seeds: default_seeds(path),
            ..Default::default()
        };
    }

    let Ok(root_entries) = fs::read_dir(path) else {
        return FolderSnapshot {
            missing: true,
            paper_seeds: default_seeds(path),
            ..Default::default()
        };
    };

    struct WalkState<'a> {
        cancel: &'a AtomicBool,
        visited: usize,
        truncated: bool,
        note_count: usize,
        whiteboard_count: usize,
        recent: Vec<(SystemTime, PathBuf)>,
    }

    fn walk_entries(entries: fs::ReadDir, depth: usize, state: &mut WalkState<'_>) {
        for entry in entries {
            if state.cancel.load(Ordering::Relaxed) {
                return;
            }
            let Ok(entry) = entry else {
                state.truncated = true;
                continue;
            };
            state.visited += 1;
            if state.visited > MAX_SCAN_ENTRIES {
                state.truncated = true;
                return;
            }
            let name = entry.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                state.truncated = true;
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                walk(&entry.path(), depth + 1, state);
            } else if kind.is_file() && board::is_board(Path::new(&name)) {
                state.whiteboard_count += 1;
            } else if kind.is_file() && is_markdown(Path::new(&name)) {
                state.note_count += 1;
                let file_path = entry.path();
                let modified = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                state.recent.push((modified, file_path));
                if state.recent.len() > PAPERS * 4 {
                    state
                        .recent
                        .sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                    state.recent.truncate(PAPERS);
                }
            }
        }
    }

    fn walk(dir: &Path, depth: usize, state: &mut WalkState<'_>) {
        if state.cancel.load(Ordering::Relaxed) {
            return;
        }
        if depth > MAX_SCAN_DEPTH || state.visited >= MAX_SCAN_ENTRIES {
            state.truncated = true;
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            state.truncated = true;
            return;
        };
        walk_entries(entries, depth, state);
    }

    let mut state = WalkState {
        cancel,
        visited: 0,
        truncated: false,
        note_count: 0,
        whiteboard_count: 0,
        recent: Vec::new(),
    };
    walk_entries(root_entries, 0, &mut state);
    if cancel.load(Ordering::Relaxed) {
        return FolderSnapshot {
            missing: false,
            truncated: true,
            note_count: state.note_count,
            whiteboard_count: state.whiteboard_count,
            latest_note: None,
            paper_seeds: default_seeds(path),
        };
    }
    state
        .recent
        .sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    state.recent.truncate(PAPERS);

    let mut seeds = default_seeds(path);
    for (ix, (_, note_path)) in state.recent.iter().enumerate().take(PAPERS) {
        seeds[ix] = path_seed(note_path);
    }

    let latest_note = if show_previews {
        state
            .recent
            .iter()
            .find_map(|(_, note_path)| read_note_preview(note_path))
    } else {
        None
    };

    FolderSnapshot {
        missing: false,
        truncated: state.truncated,
        note_count: state.note_count,
        whiteboard_count: state.whiteboard_count,
        latest_note,
        paper_seeds: seeds,
    }
}

fn read_note_preview(path: &Path) -> Option<NotePreview> {
    let file = open_regular_nofollow(path).ok()?;
    let mut buf = Vec::new();
    let _ = file.take(MAX_PREVIEW_BYTES as u64).read_to_end(&mut buf);
    let slice = match std::str::from_utf8(&buf) {
        Ok(valid) => valid.to_string(),
        Err(err) if err.error_len().is_none() => {
            String::from_utf8_lossy(&buf[..err.valid_up_to()]).into_owned()
        }
        Err(_) => String::from_utf8_lossy(&buf).into_owned(),
    };
    Some(extract_note_preview(path, &slice))
}

fn extract_note_preview(path: &Path, raw: &str) -> NotePreview {
    let content = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let (frontmatter_title, body) = split_frontmatter(content);

    let mut title = String::new();
    let mut has_heading_title = false;
    let mut in_title_heading = false;
    let mut excerpt = String::new();
    let mut excerpt_chars = 0usize;
    let mut skip_depth = 0usize;

    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES;
    for event in Parser::new_ext(body, options) {
        match event {
            Event::Start(Tag::Heading { .. })
                if !has_heading_title && excerpt.is_empty() && skip_depth == 0 =>
            {
                in_title_heading = true;
            }
            Event::End(TagEnd::Heading(_)) if in_title_heading => {
                in_title_heading = false;
                let trimmed = collapse_whitespace(&title);
                if !trimmed.is_empty() {
                    title = trimmed;
                    has_heading_title = true;
                } else {
                    title.clear();
                }
            }
            Event::Start(
                Tag::CodeBlock(_)
                | Tag::Image { .. }
                | Tag::HtmlBlock
                | Tag::MetadataBlock(_)
                | Tag::FootnoteDefinition(_),
            ) => {
                skip_depth += 1;
            }
            Event::End(
                TagEnd::CodeBlock
                | TagEnd::Image
                | TagEnd::HtmlBlock
                | TagEnd::MetadataBlock(_)
                | TagEnd::FootnoteDefinition,
            ) => {
                skip_depth = skip_depth.saturating_sub(1);
            }
            Event::Text(text) | Event::Code(text) if skip_depth == 0 => {
                if in_title_heading {
                    title.push_str(&text);
                } else if excerpt_chars <= MAX_EXCERPT_CHARS {
                    push_normalized(&mut excerpt, &mut excerpt_chars, &text, MAX_EXCERPT_CHARS + 1);
                }
            }
            Event::SoftBreak | Event::HardBreak if skip_depth == 0 => {
                if in_title_heading {
                    title.push(' ');
                } else if !excerpt.is_empty() && !excerpt.ends_with(' ') {
                    excerpt.push(' ');
                    excerpt_chars += 1;
                }
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::BlockQuote(_)
                | TagEnd::TableCell
                | TagEnd::TableRow,
            ) if skip_depth == 0 && !in_title_heading => {
                if !excerpt.is_empty() && !excerpt.ends_with(' ') {
                    excerpt.push(' ');
                    excerpt_chars += 1;
                }
                if excerpt_chars > MAX_EXCERPT_CHARS {
                    break;
                }
            }
            _ => {}
        }
    }

    let resolved_title = if has_heading_title {
        title
    } else {
        frontmatter_title.unwrap_or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled".to_string())
        })
    };

    NotePreview {
        title: truncate_chars(&resolved_title, MAX_TITLE_CHARS).into(),
        excerpt: truncate_chars(excerpt.trim(), MAX_EXCERPT_CHARS).into(),
    }
}

fn split_frontmatter(text: &str) -> (Option<String>, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    let mut offset = 0;
    let mut fm_title = None;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        offset += line.len();
        if trimmed == "---" || trimmed == "..." {
            return (fm_title, &rest[offset..]);
        }
        if fm_title.is_none()
            && let Some(value) = trimmed
                .strip_prefix("title:")
                .or_else(|| trimmed.strip_prefix("Title:"))
        {
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            if !value.is_empty() {
                fm_title = Some(value.to_string());
            }
        }
    }
    (fm_title, "")
}

fn push_normalized(out: &mut String, count: &mut usize, input: &str, limit: usize) {
    for ch in input.chars() {
        if *count >= limit {
            break;
        }
        if ch.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
                *count += 1;
            }
        } else {
            out.push(ch);
            *count += 1;
        }
    }
}

fn collapse_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut count = 0;
    push_normalized(&mut out, &mut count, input, usize::MAX);
    out.trim_end().to_string()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = format!(
                "moonlit-home-test-{tag}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn extracts_heading_and_clean_excerpt_past_frontmatter() {
        let doc = "---\ntitle: Ignored\ntags: [notes]\n---\n\n# Reading Log 2026\n\nFinished **DDIA** and read [chapter 4](https://example.com) on *storage*.\n\n```rust\nlet ignored = 1;\n```\n\n- Second paragraph line.\n";
        let preview = extract_note_preview(Path::new("reading.md"), doc);
        assert_eq!(preview.title.as_ref(), "Reading Log 2026");
        assert_eq!(
            preview.excerpt.as_ref(),
            "Finished DDIA and read chapter 4 on storage. Second paragraph line."
        );
    }

    #[test]
    fn preserves_csharp_heading_and_snake_case_identifiers() {
        let doc = "# Learning C#\n\nCall `compute_hash` on `snake_case_name` and plain snake_case words.\n";
        let preview = extract_note_preview(Path::new("csharp.md"), doc);
        assert_eq!(preview.title.as_ref(), "Learning C#");
        assert_eq!(
            preview.excerpt.as_ref(),
            "Call compute_hash on snake_case_name and plain snake_case words."
        );
    }

    #[test]
    fn truncated_frontmatter_never_leaks_into_excerpt() {
        let doc = format!(
            "---\ntitle: \"Long YAML\"\ndescription: {}\n",
            "x".repeat(5000)
        );
        let preview = extract_note_preview(Path::new("yaml.md"), &doc[..MAX_PREVIEW_BYTES]);
        assert_eq!(preview.title.as_ref(), "Long YAML");
        assert_eq!(preview.excerpt.as_ref(), "");
    }

    #[test]
    fn falls_back_to_frontmatter_or_filename_when_no_heading() {
        let with_fm = "---\ntitle: \"Field Notes\"\n---\nClear dry air after the cold front.\n";
        let preview = extract_note_preview(Path::new("2026-12-24.md"), with_fm);
        assert_eq!(preview.title.as_ref(), "Field Notes");
        assert_eq!(
            preview.excerpt.as_ref(),
            "Clear dry air after the cold front."
        );

        let plain = "Just a quick paragraph without heading.";
        let preview = extract_note_preview(Path::new("scratch-pad.md"), plain);
        assert_eq!(preview.title.as_ref(), "scratch-pad");
        assert_eq!(
            preview.excerpt.as_ref(),
            "Just a quick paragraph without heading."
        );
    }

    #[test]
    fn scans_temp_folder_counts_markdown_and_skips_hidden() {
        let dir = TempDir::new("scan");
        fs::create_dir_all(dir.0.join(".hidden")).unwrap();
        fs::create_dir_all(dir.0.join("sub")).unwrap();
        fs::write(dir.0.join(".hidden/secret.md"), "# Secret\nHidden").unwrap();
        fs::write(dir.0.join("notes.txt"), "Not markdown").unwrap();
        fs::write(dir.0.join("alpha.md"), "# Alpha\nFirst note body.").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(dir.0.join("sub/beta.md"), "# Beta\nLatest note body.").unwrap();

        let cancel = AtomicBool::new(false);
        let snapshot = scan_folder_preview_cancellable(&dir.0, &cancel, true);
        assert!(!snapshot.missing);
        assert_eq!(snapshot.note_count, 2);
        let latest = snapshot.latest_note.expect("latest note");
        assert_eq!(latest.title.as_ref(), "Beta");
        assert_eq!(latest.excerpt.as_ref(), "Latest note body.");
    }

    #[test]
    fn marks_snapshot_truncated_when_depth_exceeds_limit() {
        let dir = TempDir::new("deep");
        let mut cur = dir.0.clone();
        for level in 0..=(MAX_SCAN_DEPTH + 1) {
            cur = cur.join(format!("d{level}"));
        }
        fs::create_dir_all(&cur).unwrap();
        fs::write(cur.join("deep.md"), "# Deep\nBody").unwrap();

        let cancel = AtomicBool::new(false);
        let snapshot = scan_folder_preview_cancellable(&dir.0, &cancel, true);
        assert!(!snapshot.missing);
        assert!(snapshot.truncated);
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinked_markdown_files_and_refuses_nofollow_open() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new("symlink");
        let outside = TempDir::new("outside");
        let secret = outside.0.join("secret.md");
        fs::write(&secret, "# Outside Secret\nDo not read.").unwrap();
        let link = dir.0.join("leak.md");
        symlink(&secret, &link).unwrap();

        let cancel = AtomicBool::new(false);
        let snapshot = scan_folder_preview_cancellable(&dir.0, &cancel, true);
        assert!(!snapshot.missing);
        assert_eq!(snapshot.note_count, 0);
        assert!(snapshot.latest_note.is_none());
        assert!(open_regular_nofollow(&link).is_err());
    }
}
