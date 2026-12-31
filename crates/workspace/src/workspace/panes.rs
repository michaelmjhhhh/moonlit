use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    Bounds, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point,
    Render, SharedString, Styled as _, Window, canvas, div, fill, px,
};

use super::tabs::DocumentTab;
use super::{SplitLeft, SplitRight, Workspace};
use crate::LayoutMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub(super) fn stacked(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    pub(super) fn first(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }

    pub(super) fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct DropLayout {
    area: Bounds<Pixels>,
    divider: Point<Pixels>,
}

impl DropLayout {
    fn side(self, point: Point<Pixels>) -> Side {
        let x = (point.x - self.area.left()) / self.area.size.width - 0.5;
        let y = (point.y - self.area.top()) / self.area.size.height - 0.5;
        if y.abs() > x.abs() {
            if point.y < self.divider.y {
                Side::Top
            } else {
                Side::Bottom
            }
        } else if point.x < self.divider.x {
            Side::Left
        } else {
            Side::Right
        }
    }

    fn target(self, point: Point<Pixels>) -> Bounds<Pixels> {
        let mut target = self.area;
        match self.side(point) {
            Side::Left => target.size.width = self.divider.x - self.area.left(),
            Side::Right => {
                target.origin.x = self.divider.x;
                target.size.width = self.area.right() - self.divider.x;
            }
            Side::Top => target.size.height = self.divider.y - self.area.top(),
            Side::Bottom => {
                target.origin.y = self.divider.y;
                target.size.height = self.area.bottom() - self.divider.y;
            }
        }
        target
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PaneSplit {
    pub(super) first: u64,
    pub(super) second: u64,
    pub(super) focused: Side,
}

impl PaneSplit {
    pub(super) fn side_of(&self, id: u64) -> Option<Side> {
        if id == self.first {
            Some(if self.focused.stacked() {
                Side::Top
            } else {
                Side::Left
            })
        } else if id == self.second {
            Some(if self.focused.stacked() {
                Side::Bottom
            } else {
                Side::Right
            })
        } else {
            None
        }
    }

    pub(super) fn id(&self, side: Side) -> u64 {
        if side.first() {
            self.first
        } else {
            self.second
        }
    }
}

#[derive(Clone)]
pub(super) struct DraggedFile {
    pub(super) path: PathBuf,
    pub(super) name: SharedString,
}

pub(super) struct DragLabel {
    pub(super) name: SharedString,
    pub(super) press_offset: Point<Pixels>,
}

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let chip = div()
            .px_2p5()
            .py_1()
            .rounded(theme.radius)
            .bg(theme.popover)
            .shadow(crate::chrome::floating_surface_shadow(cx))
            .text_sm()
            .text_color(theme.popover_foreground)
            .child(self.name.clone());
        // EXTERNAL(gpui): drag visuals originate at the dragged element's corner rather than the pointer, so offset by press_offset.
        div()
            .pl(self.press_offset.x + px(12.))
            .pt(self.press_offset.y + px(8.))
            .child(chip)
    }
}

impl Workspace {
    pub(super) fn split_right(
        &mut self,
        _: &SplitRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.split_pane(Side::Right, window, cx);
    }

    pub(super) fn split_left(
        &mut self,
        _: &SplitLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.split_pane(Side::Left, window, cx);
    }

    fn split_pane(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.set_settings_open(false, window, cx);
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        let current = self.tab().id;
        let ix = self.push_tab(window, cx);
        let new = self.tabs[ix].id;
        self.pair(new, side, current);
        self.show_tab_id(new, window, cx);
    }

    pub(super) fn split_index_of(&self, id: u64) -> Option<usize> {
        self.splits
            .iter()
            .position(|split| split.side_of(id).is_some())
    }

    pub(super) fn active_split(&self) -> Option<(PaneSplit, Side)> {
        let id = self.tab().id;
        let split = self.splits[self.split_index_of(id)?];
        Some((split, split.side_of(id)?))
    }

    pub(super) fn other_pane_tab(&self) -> Option<&DocumentTab> {
        let (split, side) = self.active_split()?;
        let other = split.id(side.opposite());
        self.tabs.iter().find(|tab| tab.id == other)
    }

    fn pair(&mut self, focused: u64, side: Side, other: u64) {
        self.unpair(focused);
        self.unpair(other);
        let (first, second) = if side.first() {
            (focused, other)
        } else {
            (other, focused)
        };
        let active = self.tab().id;
        let position = |tabs: &[DocumentTab], id| tabs.iter().position(|tab| tab.id == id);
        let (Some(a), Some(b)) = (position(&self.tabs, first), position(&self.tabs, second)) else {
            return;
        };
        if a > b {
            self.tabs[b..=a].rotate_right(1);
        } else if b > a + 1 {
            self.tabs[a + 1..=b].rotate_right(1);
        }
        self.active_tab = position(&self.tabs, active).unwrap_or_default();
        self.splits.push(PaneSplit {
            first,
            second,
            focused: side,
        });
    }

    pub(super) fn unpair(&mut self, id: u64) {
        if let Some(ix) = self.split_index_of(id) {
            self.splits.remove(ix);
        }
    }

    fn show_tab_id(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.iter().position(|tab| tab.id == id) {
            self.active_tab = ix;
            self.show_active_tab(window, cx);
        }
    }

    pub(super) fn focus_other_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self
            .other_pane_tab()
            .and_then(|other| self.tabs.iter().position(|tab| tab.id == other.id))
        else {
            return;
        };
        self.activate_tab(ix, window, cx);
    }

    pub(super) fn focus_pane(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .active_split()
            .is_some_and(|(_, active_side)| active_side.first() != side.first())
        {
            self.focus_other_pane(window, cx);
        }
    }

    pub(super) fn on_pane_focused(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .other_pane_tab()
            .is_some_and(|other| other.id == tab_id)
        {
            self.focus_other_pane(window, cx);
        }
    }

    pub(super) fn drop_file(
        &mut self,
        path: PathBuf,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragging_file.set(None);
        if self.is_busy() {
            return;
        }
        if let Some(id) = self.tab_id_of_path(&path) {
            self.drop_tab(id, side, window, cx);
            return;
        }
        if let Some((split, _)) = self.active_split() {
            let here = split.id(side);
            if self.is_blank(here, cx) {
                self.drop_tab(here, side, window, cx);
                self.open_path(path, window, cx);
                return;
            }
        } else if self.is_blank(self.tab().id, cx) {
            self.open_path(path, window, cx);
            return;
        }
        let ix = self.push_tab(window, cx);
        self.drop_tab(self.tabs[ix].id, side, window, cx);
        self.open_path(path, window, cx);
    }

    fn drop_tab(&mut self, id: u64, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging_tab.set(None);
        if self.is_busy() {
            return;
        }
        let beside = if let Some((split, _)) = self.active_split() {
            if split.side_of(id) == Some(side) {
                self.show_tab_id(id, window, cx);
                return;
            }
            if split.id(side.opposite()) == id {
                split.id(side)
            } else {
                split.id(side.opposite())
            }
        } else if self.tab().id != id {
            self.tab().id
        } else {
            return;
        };
        self.pair(id, side, beside);
        self.show_tab_id(id, window, cx);
    }

    pub(super) fn prepare_note_tab(
        &mut self,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if beside && let Some((split, side)) = self.active_split() {
            let other = side.opposite();
            if self.is_blank(split.id(other), cx) {
                self.focus_pane(other, window, cx);
            } else {
                self.split_pane(other, window, cx);
            }
        } else if !self.is_blank(self.tab().id, cx) {
            if beside {
                self.split_pane(Side::Right, window, cx);
            } else {
                self.new_tab(&super::NewTab, window, cx);
            }
        }
    }

    fn is_blank(&self, id: u64, cx: &gpui_kit::App) -> bool {
        self.tabs.iter().any(|tab| {
            tab.id == id
                && tab.document.path().is_none()
                && !tab.document.is_dirty()
                && tab.editor.read(cx).text().len() == 0
        })
    }

    fn tab_id_of_path(&self, path: &std::path::Path) -> Option<u64> {
        self.tab_index_of_path(path).map(|ix| self.tabs[ix].id)
    }

    pub(super) fn sync_previews(&self, cx: &mut Context<Self>) {
        let shown = !self.settings_open && self.layout != LayoutMode::Editor;
        let split = shown && self.layout == LayoutMode::Split;
        let active = self.tab().id;
        let other = self.other_pane_tab().map(|tab| tab.id);
        for tab in &self.tabs {
            let on = shown
                && tab.board.is_none()
                && tab.html.is_none()
                && (tab.id == active || Some(tab.id) == other);
            tab.preview.update(cx, |preview, cx| {
                if on {
                    preview.set_compact(split, cx);
                }
                preview.set_active(on, cx);
            });
            tab.editor_pane
                .update(cx, |pane, cx| pane.set_sync_preview(on && split, cx));
        }
        if !shown {
            self.outline
                .update(cx, |outline, cx| outline.resume_if_pending(cx));
        }
    }

    pub(super) fn drop_zone(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = Rc::new(Cell::new(DropLayout::default()));
        let file_layout = layout.clone();
        let tab_layout = layout.clone();
        let rows = self.pane_rows.clone();
        let columns = self.pane_sizes.clone();
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, _, window, cx| {
                        let cut = |sizes: &[Pixels], length: Pixels, minimum: f32| {
                            let ratio = match sizes {
                                [a, b] if *a + *b > px(0.) => *a / (*a + *b),
                                _ => 0.5,
                            };
                            let min = (window.rem_size() * minimum).min(length * 0.5);
                            (length * ratio).clamp(min, length - min)
                        };
                        let divider = area.origin
                            + gpui_kit::point(
                                cut(
                                    columns.read(cx).sizes(),
                                    area.size.width,
                                    super::SPLIT_PANE_MIN_REMS,
                                ),
                                cut(
                                    rows.read(cx).sizes(),
                                    area.size.height,
                                    super::SPLIT_PANE_MIN_HEIGHT_REMS,
                                ),
                            );
                        let geometry = DropLayout { area, divider };
                        layout.set(geometry);
                        let point = window.mouse_position();
                        if !area.contains(&point) {
                            return;
                        }
                        let target = geometry.target(point);
                        let theme = cx.theme();
                        window.paint_quad(
                            fill(target.inset(px(5.)), theme.drop_target)
                                .corner_radii(theme.radius)
                                .border_widths(px(1.))
                                .border_color(theme.primary.opacity(0.5)),
                        );
                    },
                )
                .size_full(),
            )
            .on_drop(cx.listener(move |this, file: &DraggedFile, window, cx| {
                let side = file_layout.get().side(window.mouse_position());
                this.drop_file(file.path.clone(), side, window, cx);
            }))
            .on_drop(cx.listener(move |this, tab: &DraggedTab, window, cx| {
                if this.dragging_tab.get() == Some(tab.0) {
                    let side = tab_layout.get().side(window.mouse_position());
                    this.drop_tab(tab.0, side, window, cx);
                }
            }))
    }
}

pub(super) struct DraggedTab(pub(super) u64);
