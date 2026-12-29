mod releases;
mod shortcuts;

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Link;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, FocusableExt as _, Icon, IconName, Selectable as _,
    Sizable as _, ThemeConfig, TitleBar, try_parse_color,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, Hsla, InteractiveElement as _, IntoElement, Keystroke, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
    img, prelude::FluentBuilder as _, relative, rems,
};

use crate::SETTINGS_KEY_CONTEXT;
use crate::default_app::{self, Handler};
use crate::settings_file;
use crate::theme::{self, Appearance};
use crate::typography::{Pane, Typography};
use crate::updater::{self, UpdaterStatus};
use crate::workspace::{
    CloseSettings, LayoutMode, SIDEBAR_MIN_WIDTH_REMS, SIDEBAR_WIDTH_REMS, TITLE_BAR_REMS,
};

const INNER_MIN_REMS: f32 = 38.;
const INNER_MAX_REMS: f32 = 45.5;
const COLUMN_SHEET_SHARE: f32 = 0.78;
const PAD_X_MIN_REMS: f32 = 1.25;
const PAD_X_MAX_REMS: f32 = 2.25;
const PAD_X_SHEET_SHARE: f32 = 0.04;
const THUMBNAIL_ASPECT: f32 = 0.46;
const THUMBNAIL_MIN_REMS: f32 = 4.5;
const THUMBNAIL_MAX_REMS: f32 = 5.75;
const THUMBNAIL_MIN_WIDTH_REMS: f32 = 7.;
const CHOICE_CARD_COUNT: f32 = 3.;
const CHOICE_CARD_GAP_REMS: f32 = 0.75;
const CHOICE_CARD_PADDING_REMS: f32 = 0.375;
const PICKER_COLUMN_SHARE: f32 = 0.34;
const PICKER_MIN_REMS: f32 = 11.5;
const PICKER_MAX_REMS: f32 = 15.;
const SHEET_MIN_REMS: f32 = 28.;
const SHEET_FLOOR_REMS: f32 = 24.;
const INNER_FLOOR_REMS: f32 = 20.;
const COMPACT_VIEWPORT_HEIGHT_REMS: f32 = 35.;
const TALL_VIEWPORT_HEIGHT_REMS: f32 = 55.;
const UPDATER_POLL_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
struct SettingsLayout {
    keyboard_focus: bool,
    sidebar_rems: f32,
    column_rems: f32,
    pad_x_rems: f32,
    header_pt_rems: f32,
    header_pb_rems: f32,
    body_pt_rems: f32,
    body_pb_rems: f32,
    section_gap_rems: f32,
    thumbnail_height_rems: f32,
    picker_width_rems: f32,
}

impl SettingsLayout {
    fn for_window(sidebar_width: Option<gpui_kit::Pixels>, window: &Window) -> Self {
        let rem = f32::from(window.rem_size()).max(1.);
        let viewport = window.viewport_size();
        let vp_w = f32::from(viewport.width) / rem;
        let vp_h = f32::from(viewport.height) / rem;

        let raw_sidebar = sidebar_width.map_or(SIDEBAR_WIDTH_REMS, |width| f32::from(width) / rem);
        let sidebar_cap = (vp_w - SHEET_MIN_REMS).max(SIDEBAR_MIN_WIDTH_REMS);
        let sidebar_rems = raw_sidebar.min(sidebar_cap).max(SIDEBAR_MIN_WIDTH_REMS);

        let sheet_rems = (vp_w - sidebar_rems).max(SHEET_FLOOR_REMS);
        let pad_x_rems = (sheet_rems * PAD_X_SHEET_SHARE).clamp(PAD_X_MIN_REMS, PAD_X_MAX_REMS);
        let avail_inner_rems = (sheet_rems - 2. * pad_x_rems).max(INNER_FLOOR_REMS);
        let inner_rems = (avail_inner_rems * COLUMN_SHEET_SHARE)
            .clamp(INNER_MIN_REMS, INNER_MAX_REMS)
            .min(avail_inner_rems);
        let column_rems = inner_rems + 2. * pad_x_rems;

        let card_gaps_rems = CHOICE_CARD_GAP_REMS * (CHOICE_CARD_COUNT - 1.);
        let thumb_width_rems = ((inner_rems - card_gaps_rems) / CHOICE_CARD_COUNT
            - 2. * CHOICE_CARD_PADDING_REMS)
            .max(THUMBNAIL_MIN_WIDTH_REMS);
        let thumbnail_height_rems =
            (thumb_width_rems * THUMBNAIL_ASPECT).clamp(THUMBNAIL_MIN_REMS, THUMBNAIL_MAX_REMS);
        let picker_width_rems =
            (inner_rems * PICKER_COLUMN_SHARE).clamp(PICKER_MIN_REMS, PICKER_MAX_REMS);

        let t = ((vp_h - COMPACT_VIEWPORT_HEIGHT_REMS)
            / (TALL_VIEWPORT_HEIGHT_REMS - COMPACT_VIEWPORT_HEIGHT_REMS))
            .clamp(0., 1.);
        let lerp = |a: f32, b: f32| a + (b - a) * t;

        Self {
            keyboard_focus: window.last_input_was_keyboard(),
            sidebar_rems,
            column_rems,
            pad_x_rems,
            header_pt_rems: lerp(1.0, 1.375),
            header_pb_rems: lerp(0.75, 1.0),
            body_pt_rems: lerp(1.0, 1.5),
            body_pb_rems: lerp(2.0, 3.0),
            section_gap_rems: lerp(1.25, 1.5),
            thumbnail_height_rems,
            picker_width_rems,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Appearance,
    Typography,
    Editor,
    Shortcuts,
    Updates,
}

impl Section {
    const PREFERENCES: [Self; 4] = [
        Self::Appearance,
        Self::Typography,
        Self::Editor,
        Self::Shortcuts,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Typography => "Typography",
            Self::Editor => "Editor",
            Self::Shortcuts => "Shortcuts",
            Self::Updates => "Updates",
        }
    }

    fn icon(self) -> AssetIcon {
        match self {
            Self::Appearance => AssetIcon::Palette,
            Self::Typography => AssetIcon::ALargeSmall,
            Self::Editor => AssetIcon::FileText,
            Self::Shortcuts => AssetIcon::Keyboard,
            Self::Updates => AssetIcon::RefreshCw,
        }
    }
}

pub(crate) struct LineNumbersChanged(pub(crate) bool);

pub(crate) struct RelativeLineNumbersChanged(pub(crate) bool);

pub(crate) struct SettingsView {
    open: bool,
    viewport_size: Option<gpui_kit::Size<gpui_kit::Pixels>>,
    sidebar_width: Option<gpui_kit::Pixels>,
    section: Section,
    typography: Entity<Typography>,
    line_numbers: bool,
    relative_line_numbers: bool,
    readable_line_length: bool,
    linting: bool,
    lint_issues: bool,
    lint_on_save: bool,
    attachments_in_assets: bool,
    vim_mode: bool,
    absolute_line_numbers_in_insert: bool,
    default_layout: LayoutMode,
    markdown_handler: Option<Handler>,
    asking_default_app: bool,
    updater_status: Option<UpdaterStatus>,
    updater_last_checked: Option<SharedString>,
    updater_poll: Option<Task<()>>,
    releases: Vec<releases::Notes>,
    releases_fetched_at: Option<Instant>,
    release_request: Option<Task<()>>,
    release_error: bool,
    shortcut_query: Entity<InputState>,
    shortcuts: Vec<shortcuts::Group>,
    focus_handle: FocusHandle,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<LineNumbersChanged> for SettingsView {}
impl EventEmitter<RelativeLineNumbersChanged> for SettingsView {}

impl SettingsView {
    pub(crate) fn new(
        typography: Entity<Typography>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shortcut_query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search shortcuts"));
        let subscriptions = [
            cx.subscribe(&shortcut_query, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            settings_file::observe(cx, |this, cx| {
                let vim_mode = settings_file::vim_mode(cx);
                if this.vim_mode != vim_mode {
                    this.vim_mode = vim_mode;
                    cx.notify();
                }
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                let size = window.viewport_size();
                if this.open && this.viewport_size != Some(size) {
                    this.viewport_size = Some(size);
                    cx.notify();
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if this.open && this.section == Section::Updates && window.is_window_active() {
                    this.refresh_updater(cx);
                }
            }),
        ];
        let saved = settings_file::saved(cx);
        Self {
            open: false,
            viewport_size: None,
            sidebar_width: None,
            section: Section::Appearance,
            typography,
            line_numbers: saved.line_numbers,
            relative_line_numbers: saved.relative_line_numbers,
            readable_line_length: saved.readable_line_length,
            linting: saved.linting,
            lint_issues: saved.lint_issues,
            lint_on_save: saved.lint_on_save,
            attachments_in_assets: saved.attachments_in_assets,
            vim_mode: saved.vim_mode,
            absolute_line_numbers_in_insert: saved.absolute_line_numbers_in_insert,
            default_layout: saved.default_layout,
            markdown_handler: None,
            asking_default_app: false,
            updater_status: None,
            updater_last_checked: None,
            updater_poll: None,
            releases: Vec::new(),
            releases_fetched_at: None,
            release_request: None,
            release_error: false,
            shortcut_query,
            shortcuts: Vec::new(),
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn set_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.section = section;
        if self.open {
            self.set_open(true, window, cx);
        }
        cx.notify();
    }

    fn fetch_releases(&mut self, cx: &mut Context<Self>) {
        const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
        if self.release_request.is_some()
            || self
                .releases_fetched_at
                .is_some_and(|time| time.elapsed() < CACHE_TTL)
        {
            return;
        }
        self.release_error = false;
        let request = cx.background_spawn(async { releases::fetch() });
        self.release_request = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                this.release_request = None;
                if let Some(releases) = result {
                    this.releases = releases;
                    this.releases_fetched_at = Some(Instant::now());
                } else {
                    this.release_error = true;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn refresh_updater(&mut self, cx: &mut Context<Self>) {
        let status = updater::status(cx);
        let last_checked = status.map(|status| {
            SharedString::from(updater::format_last_checked(
                status.last_checked_unix_secs(),
            ))
        });
        if self.updater_status != status || self.updater_last_checked != last_checked {
            self.updater_status = status;
            self.updater_last_checked = last_checked;
            cx.notify();
        }
    }

    fn sync_updater_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open || self.section != Section::Updates || !updater::is_registered(cx) {
            self.updater_poll = None;
            return;
        }
        self.updater_status = updater::status(cx);
        self.updater_last_checked = self.updater_status.map(|status| {
            SharedString::from(updater::format_last_checked(
                status.last_checked_unix_secs(),
            ))
        });
        if self.updater_status.is_none() {
            self.updater_poll = None;
            return;
        }
        if self.updater_poll.is_some() {
            return;
        }
        self.updater_poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(UPDATER_POLL_INTERVAL).await;
                let keep_polling = this
                    .update(cx, |this, cx| {
                        if !this.open
                            || this.section != Section::Updates
                            || !updater::is_registered(cx)
                        {
                            this.updater_poll = None;
                            return false;
                        }
                        this.refresh_updater(cx);
                        if this.updater_status.is_none() {
                            this.updater_poll = None;
                            return false;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_polling {
                    break;
                }
            }
        }));
    }

    pub(crate) fn set_sidebar_width(&mut self, width: gpui_kit::Pixels, cx: &mut Context<Self>) {
        if self.sidebar_width != Some(width) {
            self.sidebar_width = Some(width);
            cx.notify();
        }
    }

    pub(crate) fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = open;
        if open {
            self.viewport_size = Some(window.viewport_size());
            if self.shortcuts.is_empty() {
                self.shortcuts = shortcuts::all(cx);
            }
            let saved = settings_file::saved(cx);
            self.line_numbers = saved.line_numbers;
            self.relative_line_numbers = saved.relative_line_numbers;
            self.readable_line_length = saved.readable_line_length;
            self.linting = saved.linting;
            self.lint_issues = saved.lint_issues;
            self.lint_on_save = saved.lint_on_save;
            self.attachments_in_assets = saved.attachments_in_assets;
            self.vim_mode = saved.vim_mode;
            self.absolute_line_numbers_in_insert = saved.absolute_line_numbers_in_insert;
            self.default_layout = saved.default_layout;
            self.markdown_handler = default_app::current();
        }
        if open && self.section == Section::Updates {
            self.fetch_releases(cx);
        }
        self.sync_updater_poll(window, cx);
        self.typography.update(cx, |typography, cx| {
            if open && self.section == Section::Typography {
                typography.show_pickers(&self.focus_handle, window, cx);
            } else {
                typography.hide_pickers();
            }
        });
    }

    fn render_sidebar(
        &self,
        layout: SettingsLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sidebar_inset = window.rem_size() * crate::chrome::SIDEBAR_INSET_REMS;
        let row_height = window.rem_size() * crate::chrome::SIDEBAR_ROW_HEIGHT_REMS;
        let row_radius = window.rem_size() * crate::chrome::SIDEBAR_ROW_RADIUS_REMS;
        let title_bar_h = window.rem_size() * TITLE_BAR_REMS;
        let sidebar_item = |section: Section, cx: &mut Context<Self>| {
            let selected = section == self.section;
            let icon_color = crate::chrome::sidebar_icon_color(selected, cx);
            Button::new(section.title())
                .focus_ring(layout.keyboard_focus)
                .ghost()
                .small()
                .w_full()
                .h(row_height)
                .px_2()
                .rounded(row_radius)
                .selected(selected)
                .accessibility_label(section.title())
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .text_size(crate::chrome::label_size())
                        .child(Icon::new(section.icon()).small().text_color(icon_color))
                        .child(
                            div()
                                .when(selected, |this| this.font_weight(FontWeight::MEDIUM))
                                .child(section.title()),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.section = section;
                    this.focus_handle.focus(window, cx);
                    this.set_open(true, window, cx);
                    cx.notify();
                }))
        };
        let border = cx.theme().border;
        let sidebar_foreground = cx.theme().sidebar_foreground;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(window.rem_size() * layout.sidebar_rems)
            .h_full()
            .pt(title_bar_h)
            .text_color(sidebar_foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_8()
                    .mx(sidebar_inset)
                    .pl_2()
                    .text_size(crate::chrome::label_size())
                    .font_weight(FontWeight::MEDIUM)
                    .child("Settings"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(gpui_kit::px(1.))
                    .pt_1()
                    .px(sidebar_inset)
                    .children(
                        Section::PREFERENCES
                            .into_iter()
                            .map(|section| sidebar_item(section, cx)),
                    )
                    .child(div().mx_1().my_1p5().h_px().bg(border))
                    .child(sidebar_item(Section::Updates, cx)),
            )
    }

    fn render_sheet(
        &self,
        layout: SettingsLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let body = match self.section {
            Section::Appearance => self.render_appearance(layout, cx).into_any_element(),
            Section::Typography => self.render_typography(layout, cx).into_any_element(),
            Section::Editor => self.render_editor(layout, cx).into_any_element(),
            Section::Shortcuts => self.render_shortcuts(layout, cx),
            Section::Updates => self.render_updates(layout, cx).into_any_element(),
        };
        let search = (self.section == Section::Shortcuts).then(|| self.shortcut_filter(cx));
        let column = || {
            div()
                .flex()
                .flex_col()
                .w_full()
                .max_w(rems(layout.column_rems))
                .mx_auto()
                .px(rems(layout.pad_x_rems))
        };
        let theme = cx.theme();
        let title_bar_h = window.rem_size() * TITLE_BAR_REMS;
        div().flex_1().min_w_0().h_full().child(
            div()
                .flex()
                .flex_col()
                .size_full()
                .pt(title_bar_h)
                .bg(theme.background)
                .shadow(crate::chrome::plane_shadow(0., cx))
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            column()
                                .pt(rems(layout.header_pt_rems))
                                .pb(rems(layout.header_pb_rems))
                                .gap_2p5()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(self.section.title()),
                                )
                                .children(search),
                        ),
                )
                .child(
                    div().flex_1().min_h_0().child(
                        div()
                            .id(("settings-scroll", self.section as usize))
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(
                                column()
                                    .pt(rems(layout.body_pt_rems))
                                    .pb(rems(layout.body_pb_rems))
                                    .child(body),
                            ),
                    ),
                ),
        )
    }

    fn render_appearance(
        &self,
        layout: SettingsLayout,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = theme::appearance(cx);
        let light = Palette::from_config(&cx.theme().light_theme, cx);
        let dark = Palette::from_config(&cx.theme().dark_theme, cx);
        section(
            "Theme",
            Some("System follows the appearance set in macOS."),
            None,
            div()
                .flex()
                .gap_3()
                .children(Appearance::ALL.map(|appearance| {
                    let selected = appearance == current;
                    let thumbnail = match appearance {
                        Appearance::System => split_thumbnail(&light, &dark),
                        Appearance::Light => light.thumbnail(),
                        Appearance::Dark => dark.thumbnail(),
                    };
                    choice_card(
                        appearance.label(),
                        format!("{} appearance", appearance.label()),
                        selected,
                        thumbnail,
                        layout,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        theme::set_appearance(appearance, window, cx);
                    })
                })),
        )
    }

    fn render_editor(&self, layout: SettingsLayout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let palette = Palette::current(cx);
        let default_view = section(
            "Default view",
            Some("New windows open in this view. ⌘1, ⌘2 and ⌘3 switch it in a window."),
            None,
            div()
                .flex()
                .gap_3()
                .children(LayoutMode::ALL.map(|layout_mode| {
                    choice_card(
                        layout_mode.label(),
                        format!("Open in {}", layout_mode.label()),
                        layout_mode == self.default_layout,
                        palette.layout_thumbnail(layout_mode),
                        layout,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.default_layout = layout_mode;
                        settings_file::update(cx, |settings| settings.default_layout = layout_mode);
                        cx.notify();
                    }))
                })),
        );
        let card = |rows: Vec<AnyElement>| settings_card(rows, cx);
        let muted = theme.muted_foreground;
        let switch_row =
            |label: &'static str, description: Option<&'static str>, switch: Switch| {
                settings_switch_row(label, description, switch, layout, cx)
            };
        let line_numbers = section(
            "Line numbers",
            Some(
                "Show line numbers in the editor gutter. ⇧⌘L toggles them for the current window.",
            ),
            None,
            card(vec![
                switch_row(
                    "Show line numbers",
                    None,
                    Switch::new("line-numbers")
                        .checked(self.line_numbers)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.line_numbers = *checked;
                            settings_file::update(cx, |settings| settings.line_numbers = *checked);
                            cx.emit(LineNumbersChanged(*checked));
                            cx.notify();
                        })),
                ),
                switch_row(
                    "Relative line numbers",
                    Some(
                        "Count lines from the cursor when line numbers are shown, so motions like \
                         5j land on line 5.",
                    ),
                    Switch::new("relative-line-numbers")
                        .checked(self.relative_line_numbers)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.relative_line_numbers = *checked;
                            settings_file::update(cx, |settings| {
                                settings.relative_line_numbers = *checked
                            });
                            cx.emit(RelativeLineNumbersChanged(*checked));
                            cx.notify();
                        })),
                ),
            ]),
        );
        let line_length = section(
            "Line length",
            Some(
                "Center notes in a comfortable reading column instead of spanning the full window width.",
            ),
            None,
            card(vec![switch_row(
                "Readable line length",
                None,
                Switch::new("readable-line-length")
                    .checked(self.readable_line_length)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.readable_line_length = *checked;
                        settings_file::update(cx, |settings| {
                            settings.readable_line_length = *checked
                        });
                        cx.notify();
                    })),
            )]),
        );
        let mut vim_rows = vec![switch_row(
            "Use Vim keys in the editor",
            None,
            Switch::new("vim-mode")
                .checked(self.vim_mode)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.vim_mode = *checked;
                    settings_file::update(cx, |settings| settings.vim_mode = *checked);
                    cx.notify();
                })),
        )];
        if self.vim_mode {
            vim_rows.push(switch_row(
                "Absolute line numbers in Insert mode",
                None,
                Switch::new("absolute-line-numbers-in-insert")
                    .checked(self.absolute_line_numbers_in_insert)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.absolute_line_numbers_in_insert = *checked;
                        settings_file::update(cx, |settings| {
                            settings.absolute_line_numbers_in_insert = *checked
                        });
                        cx.notify();
                    })),
            ));
        }
        let vim_mode = section(
            "Vim keys",
            Some(
                "Navigate and edit with Vim motions (i to insert, v to select, Esc for Normal). \
                 Toggle with ⌃⌘V.",
            ),
            None,
            card(vim_rows),
        );
        let attachments = section(
            "Attachments",
            Some(
                "Images and files pasted or dropped into a note are copied here, \
                 and the note links to them.",
            ),
            None,
            card(vec![switch_row(
                "Save in an assets folder beside the note",
                None,
                Switch::new("attachments-in-assets")
                    .checked(self.attachments_in_assets)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.attachments_in_assets = *checked;
                        settings_file::update(cx, |settings| {
                            settings.attachments_in_assets = *checked
                        });
                        cx.notify();
                    })),
            )]),
        );
        let mut lint_rows = vec![switch_row(
            "Lint notes",
            None,
            Switch::new("linting")
                .checked(self.linting)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.linting = *checked;
                    settings_file::update(cx, |settings| settings.linting = *checked);
                    cx.notify();
                })),
        )];
        if self.linting {
            lint_rows.push(switch_row(
                "Mark issues in the editor",
                None,
                Switch::new("lint-issues")
                    .checked(self.lint_issues)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.lint_issues = *checked;
                        settings_file::update(cx, |settings| settings.lint_issues = *checked);
                        cx.notify();
                    })),
            ));
            lint_rows.push(switch_row(
                "Fix spacing on save",
                None,
                Switch::new("lint-on-save")
                    .checked(self.lint_on_save)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.lint_on_save = *checked;
                        settings_file::update(cx, |settings| settings.lint_on_save = *checked);
                        cx.notify();
                    })),
            ));
            if let Some(shortcut) = self.shortcut("Fix lint issues") {
                lint_rows.push(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .min_h_10()
                        .px_4()
                        .py_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(crate::chrome::label_size())
                                .child("Fix lint issues in the note"),
                        )
                        .child(shortcut_keys(shortcut, cx))
                        .into_any_element(),
                );
            }
        }
        let linting = section(
            "Linting",
            Some(
                "Rules come from a .neonlint.toml in the note’s folder or above it, \
                 or from lint.toml beside Moonlit’s settings.",
            ),
            None,
            card(lint_rows),
        );
        let success = theme.success;
        let default_app = self.markdown_handler.clone().map(|handler| {
            let (label, is_moonlit) = match handler {
                Handler::Moonlit => ("Moonlit is the default app for Markdown files".into(), true),
                Handler::Other(Some(app)) => (
                    SharedString::from(format!("Markdown files open in {app}")),
                    false,
                ),
                Handler::Other(None) => ("No default app set for Markdown files".into(), false),
            };
            section(
                "Default app",
                Some("Choose which app opens Markdown files from Finder."),
                None,
                card(vec![
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .min_h_10()
                        .px_4()
                        .py_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(crate::chrome::label_size())
                                .child(label),
                        )
                        .map(|this| {
                            if is_moonlit {
                                this.child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap_1()
                                        .text_size(crate::chrome::status_size())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(muted)
                                        .child(
                                            Icon::new(IconName::Check).small().text_color(success),
                                        )
                                        .child("Default"),
                                )
                            } else {
                                this.child(
                                    Button::new("make-default-app")
                                        .focus_ring(layout.keyboard_focus)
                                        .small()
                                        .outline()
                                        .label("Make Default")
                                        .accessibility_label(
                                            "Make Moonlit the default app for Markdown files",
                                        )
                                        .loading(self.asking_default_app)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.make_default_app(cx)),
                                        ),
                                )
                            }
                        })
                        .into_any_element(),
                ]),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(rems(layout.section_gap_rems))
            .children(default_app)
            .child(default_view)
            .child(line_numbers)
            .child(line_length)
            .child(vim_mode)
            .child(attachments)
            .child(linting)
    }

    fn make_default_app(&mut self, cx: &mut Context<Self>) {
        self.asking_default_app = true;
        cx.notify();
        let answered = default_app::make_default();
        cx.spawn(async move |this, cx| {
            answered.await;
            this.update(cx, |this, cx| {
                this.asking_default_app = false;
                this.markdown_handler = default_app::current();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn shortcut(&self, label: &str) -> Option<&shortcuts::Shortcut> {
        self.shortcuts
            .iter()
            .flat_map(|group| &group.shortcuts)
            .find(|shortcut| shortcut.label == label)
    }

    fn shortcut_filter(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let theme = cx.theme();
        let search = Input::new(&self.shortcut_query)
            .small()
            .prefix(
                Icon::new(IconName::Search)
                    .small()
                    .text_color(theme.muted_foreground),
            )
            .cleanable(true)
            .aria_label("Search shortcuts");
        div()
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.shortcut_query.read(cx).value().is_empty() {
                    cx.propagate();
                    return;
                }
                this.shortcut_query
                    .update(cx, |query, cx| query.set_value("", window, cx));
                cx.notify();
            }))
            .child(search)
    }

    fn render_shortcuts(&self, layout: SettingsLayout, cx: &mut Context<Self>) -> AnyElement {
        let query = self.shortcut_query.read(cx).value().to_string();
        let groups = shortcuts::filter(&self.shortcuts, &query);
        let theme = cx.theme();
        if groups.is_empty() {
            div()
                .py_8()
                .text_center()
                .text_size(crate::chrome::label_size())
                .text_color(theme.muted_foreground)
                .child(format!("No shortcuts match “{}”.", query.trim()))
                .into_any_element()
        } else {
            let row_hover = theme.list_hover;
            div()
                .flex()
                .flex_col()
                .gap(rems(layout.section_gap_rems))
                .children(groups.into_iter().map(|(group, shortcuts)| {
                    let rows = shortcuts.into_iter().map(|shortcut| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .h_8()
                            .mx_1()
                            .px_3()
                            .rounded(theme.radius)
                            .hover(move |style| style.bg(row_hover))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(crate::chrome::label_size())
                                    .child(shortcut.label),
                            )
                            .child(shortcut_keys(shortcut, cx))
                    });
                    section(
                        group.title,
                        group.description,
                        None,
                        div()
                            .flex()
                            .flex_col()
                            .py_1()
                            .rounded(theme.radius_lg)
                            .bg(theme.group_box)
                            .shadow(crate::chrome::card_edge_shadow(cx))
                            .overflow_hidden()
                            .children(rows),
                    )
                }))
                .into_any_element()
        }
    }

    fn render_typography(
        &self,
        layout: SettingsLayout,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(rems(layout.section_gap_rems))
            .children(
                Pane::ALL
                    .into_iter()
                    .filter_map(|pane| self.render_pane(pane, layout, cx)),
            )
    }

    fn render_pane(
        &self,
        pane: Pane,
        layout: SettingsLayout,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let typography = self.typography.read(cx);
        let font = typography.font(pane, cx);
        let size = typography.size(pane, cx);
        let font_state = typography.font_state(pane)?.clone();
        let size_state = typography.size_state(pane)?.clone();
        let is_default = typography.is_default(pane, cx);
        let title = pane.title();
        let (description, sample) = match pane {
            Pane::Editor => ("The Markdown source.", "# A place for your ideas"),
            Pane::Preview => (
                "The formatted document. Code keeps its monospace font.",
                "A place for your ideas",
            ),
        };
        let reset = (!is_default).then(|| {
            Button::new(SharedString::from(format!("reset-{title}")))
                .focus_ring(layout.keyboard_focus)
                .xsmall()
                .outline()
                .label("Reset")
                .accessibility_label(format!("Reset {title} typography"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.typography
                        .update(cx, |typography, cx| typography.reset(pane, window, cx));
                }))
                .into_any_element()
        });
        let theme = cx.theme();
        let row = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .h_10()
                .px_4()
                .child(div().text_size(crate::chrome::label_size()).child(label))
                // EXTERNAL(gpui-kit): Select sizes against its parent container, so it requires an explicit wrapper width.
                .child(
                    div()
                        .flex_none()
                        .w(rems(layout.picker_width_rems))
                        .child(control),
                )
        };

        let pane = section(
            title,
            Some(description),
            reset,
            div()
                .flex()
                .flex_col()
                .rounded(theme.radius_lg)
                .bg(theme.group_box)
                .shadow(crate::chrome::card_edge_shadow(cx))
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_h_16()
                        .px_4()
                        .py_3()
                        .bg(theme.background)
                        .border_b_1()
                        .border_color(theme.border)
                        .font_family(font)
                        .text_size(rems(size / 16.))
                        .child(sample),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .bg(theme.group_box)
                        .child(row(
                            "Font",
                            Select::new(&font_state)
                                .small()
                                .menu_width(rems((layout.picker_width_rems + 1.5).max(15.)))
                                .accessibility_label(format!("{title} font"))
                                .w_full()
                                .into_any_element(),
                        ))
                        .child(div().mx_4().h_px().bg(theme.border))
                        .child(row(
                            "Size",
                            Select::new(&size_state)
                                .small()
                                .accessibility_label(format!("{title} size"))
                                .w_full()
                                .into_any_element(),
                        )),
                ),
        )
        .into_any_element();
        Some(pane)
    }

    fn render_updates(&self, layout: SettingsLayout, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let link = theme.link;
        let link_hover = theme.link_hover;
        let link_active = theme.link_active;
        let ring = theme.ring;
        let radius = theme.radius;
        let status = self.updater_status;
        let can_check = status.is_some_and(|status| status.can_check());
        let status_line: SharedString = match self.updater_last_checked.clone() {
            Some(last_checked) => last_checked,
            None if updater::is_registered(cx) => {
                "Updates couldn’t be initialized in this session.".into()
            }
            None => "In-app updates require the packaged macOS app.".into(),
        };
        let version_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_4()
            .py_3()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_3()
                    .child(img(crate::APP_ICON_ASSET).size_10().flex_none())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(crate::chrome::label_size())
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Moonlit"),
                                    )
                                    .child(
                                        div()
                                            .text_size(crate::chrome::status_size())
                                            .text_color(muted)
                                            .child(format!(
                                                "Version {}",
                                                env!("CARGO_PKG_VERSION")
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(crate::chrome::status_size())
                                    .text_color(muted)
                                    .child(status_line),
                            ),
                    ),
            )
            .child(
                Button::new("check-for-updates")
                    .focus_ring(layout.keyboard_focus)
                    .small()
                    .outline()
                    .label("Check for Updates…")
                    .disabled(!can_check)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let _ = updater::check_for_updates(cx);
                        this.refresh_updater(cx);
                    })),
            )
            .into_any_element();
        let release_link = Link::new("release-notes")
            .href(updater::RELEASES_URL)
            .open_with(|url, _, _, cx| cx.open_url(url))
            .accessibility_label("View all releases on GitHub")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px_1()
            .py_0p5()
            .mr(rems(-0.25))
            .rounded(radius)
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .cursor_pointer()
            .text_size(crate::chrome::status_size())
            .text_color(link)
            .text_decoration_1()
            .text_decoration_color(link.opacity(0.5))
            .hover(move |style| {
                style
                    .text_color(link_hover)
                    .text_decoration_1()
                    .text_decoration_color(link_hover)
            })
            .active(move |style| {
                style
                    .text_color(link_active)
                    .text_decoration_1()
                    .text_decoration_color(link_active)
            })
            .when(layout.keyboard_focus, |this| {
                this.focus_visible(move |style| style.border_color(ring).bg(ring.opacity(0.12)))
            })
            .child("All releases on GitHub")
            .child(Icon::new(IconName::ExternalLink).xsmall())
            .into_any_element();
        let version_section = section("Version", None, None, settings_card(vec![version_row], cx));
        let automatic_section = status.map(|status| {
            let mut rows = vec![settings_switch_row(
                "Automatically check for updates",
                None,
                Switch::new("auto-check-updates")
                    .checked(status.automatically_checks())
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        updater::set_automatically_checks(*checked, cx);
                        this.refresh_updater(cx);
                    })),
                layout,
                cx,
            )];
            if status.automatically_checks() {
                rows.push(settings_switch_row(
                    "Download updates automatically",
                    Some(
                        "Download new versions in the background so they are ready to install \
                         on relaunch.",
                    ),
                    Switch::new("auto-download-updates")
                        .checked(status.automatically_downloads())
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            updater::set_automatically_downloads(*checked, cx);
                            this.refresh_updater(cx);
                        })),
                    layout,
                    cx,
                ));
            }
            section(
                "Automatic updates",
                Some("Check for new versions in the background."),
                None,
                settings_card(rows, cx),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(rems(layout.section_gap_rems))
            .child(version_section)
            .children(automatic_section)
            .child(section(
                "What’s new",
                None,
                Some(release_link),
                self.release_card(layout, cx),
            ))
    }

    fn release_card(&self, layout: SettingsLayout, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let mut rows = Vec::new();
        if self.release_error || self.releases.is_empty() {
            let message = if self.release_error {
                "Couldn’t refresh release notes from GitHub."
            } else if self.release_request.is_some() {
                "Loading release notes…"
            } else {
                "No releases available."
            };
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .text_size(crate::chrome::label_size())
                    .text_color(muted)
                    .child(message)
                    .when(self.release_error, |row| {
                        row.child(
                            Button::new("retry-releases")
                                .small()
                                .outline()
                                .focus_ring(layout.keyboard_focus)
                                .label("Retry")
                                .on_click(cx.listener(|this, _, _, cx| this.fetch_releases(cx))),
                        )
                    })
                    .into_any_element(),
            );
        }
        rows.extend(self.releases.iter().map(|release| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_4()
                .py_3()
                .text_size(crate::chrome::label_size())
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(release.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(crate::chrome::status_size())
                                .text_color(muted)
                                .child(release.date.clone()),
                        ),
                )
                .when(release.points.is_empty(), |row| {
                    row.child(div().text_color(muted).child("No highlights available."))
                })
                .children(release.points.iter().map(|point| {
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .line_height(relative(1.5))
                        .child(div().text_color(muted).child("•"))
                        .child(div().flex_1().min_w_0().child(point.clone()))
                }))
                .into_any_element()
        }));
        settings_card(rows, cx)
    }
}

fn settings_card(rows: Vec<AnyElement>, cx: &App) -> gpui_kit::Div {
    let theme = cx.theme();
    let border = theme.border;
    div()
        .flex()
        .flex_col()
        .rounded(theme.radius_lg)
        .bg(theme.group_box)
        .shadow(crate::chrome::card_edge_shadow(cx))
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(|(ix, row)| {
            div()
                .flex()
                .flex_col()
                .when(ix > 0, |this| this.child(div().mx_4().h_px().bg(border)))
                .child(row)
        }))
}

fn settings_switch_row(
    label: &'static str,
    description: Option<&'static str>,
    switch: Switch,
    layout: SettingsLayout,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .min_h_10()
        .px_4()
        .py_2()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_size(crate::chrome::label_size()).child(label))
                .when_some(description, |this, description| {
                    this.child(
                        div()
                            .text_size(crate::chrome::status_size())
                            .text_color(muted)
                            .child(description),
                    )
                }),
        )
        .child(
            switch
                .focus_ring(layout.keyboard_focus)
                .accessibility_label(label),
        )
        .into_any_element()
}

fn shortcut_keys(shortcut: &shortcuts::Shortcut, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let separator = theme.muted_foreground.opacity(0.6);
    let mut row = div().flex().flex_none().items_center().gap_1p5();
    for (index, chord) in shortcut.keys.iter().enumerate() {
        if index > 0 {
            row = row.child(
                div()
                    .flex_none()
                    .text_xs()
                    .line_height(relative(1.))
                    .text_color(separator)
                    .child("/"),
            );
        }
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(chord.iter().map(|stroke| {
                    div().flex().items_center().gap(rems(3. / 16.)).children(
                        shortcut_keycaps(stroke).map(|key| {
                            Kbd::new(key)
                                .outline()
                                .border_color(theme.input)
                                .text_color(theme.foreground.opacity(0.88))
                                .font_weight(FontWeight::MEDIUM)
                                .min_w(rems(22. / 16.))
                                .py_1()
                        }),
                    )
                })),
        );
    }
    row
}

fn shortcut_keycaps(stroke: &Keystroke) -> impl Iterator<Item = Keystroke> + '_ {
    let modifiers = &stroke.modifiers;
    let key = match stroke.key.as_str() {
        "escape" => "esc",
        key => key,
    };
    [
        (modifiers.control, "ctrl"),
        (modifiers.alt, "alt"),
        (modifiers.shift, "shift"),
        (modifiers.platform, "cmd"),
        (true, key),
    ]
    .into_iter()
    .filter(|(pressed, _)| *pressed)
    .map(|(_, key)| Keystroke {
        key: key.into(),
        ..Default::default()
    })
}

fn section(
    title: &'static str,
    description: Option<&'static str>,
    action: Option<AnyElement>,
    content: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(crate::chrome::label_size())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .children(description.map(SectionDescription)),
                )
                .children(action),
        )
        .child(content)
}

fn choice_card(
    label: &'static str,
    accessibility_label: String,
    selected: bool,
    thumbnail: AnyElement,
    layout: SettingsLayout,
    cx: &App,
) -> Button {
    let theme = cx.theme();
    Button::new(label)
        .focus_ring(layout.keyboard_focus)
        .ghost()
        .selected(selected)
        .toggled(selected)
        .flex_1()
        .h_auto()
        .p_1p5()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(if selected {
            theme.border
        } else {
            gpui_kit::transparent_black()
        })
        .when(selected, |this| this.bg(theme.muted))
        .accessibility_label(accessibility_label)
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .gap_1p5()
                .child(
                    div()
                        .w_full()
                        .h(rems(layout.thumbnail_height_rems))
                        .rounded(theme.radius)
                        .overflow_hidden()
                        .map(|this| {
                            if selected {
                                this.border_2().border_color(theme.primary)
                            } else {
                                this.border_1().border_color(theme.input)
                            }
                        })
                        .child(thumbnail),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(crate::chrome::label_size())
                        .when(selected, |this| {
                            this.font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                        })
                        .when(!selected, |this| this.text_color(theme.muted_foreground))
                        .child(label),
                ),
        )
}

#[derive(IntoElement)]
struct SectionDescription(&'static str);

impl gpui_kit::RenderOnce for SectionDescription {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .text_size(crate::chrome::status_size())
            .text_color(cx.theme().muted_foreground)
            .child(self.0)
    }
}

struct Palette {
    chrome: Hsla,
    sheet: Hsla,
    border: Hsla,
    text: Hsla,
    faint: Hsla,
    accent: Hsla,
}

impl Palette {
    fn current(cx: &App) -> Self {
        let theme = cx.theme();
        Self {
            chrome: theme.sidebar,
            sheet: theme.background,
            border: theme.border,
            text: theme.foreground,
            faint: theme.muted_foreground.opacity(0.5),
            accent: theme.primary,
        }
    }

    fn layout_thumbnail(&self, layout: LayoutMode) -> AnyElement {
        let line = |width: f32| {
            div()
                .h(rems(0.2))
                .w(relative(width))
                .rounded_full()
                .bg(self.faint)
        };
        let pane = |title: gpui_kit::Div| {
            div()
                .flex()
                .flex_col()
                .justify_center()
                .flex_1()
                .min_w_0()
                .gap(rems(0.4))
                .px(rems(0.75))
                .child(title)
                .children([0.95, 0.85, 0.9, 0.6].map(line))
        };
        let source = || pane(line(0.5));
        let preview = || {
            pane(
                div()
                    .h(rems(0.3))
                    .w(relative(0.55))
                    .rounded_full()
                    .bg(self.text.opacity(0.75)),
            )
        };
        div()
            .flex()
            .size_full()
            .bg(self.sheet)
            .map(|this| match layout {
                LayoutMode::Editor => this.child(source()),
                LayoutMode::Preview => this.child(preview()),
                LayoutMode::Split => this
                    .child(source())
                    .child(
                        div()
                            .flex_none()
                            .w_px()
                            .h_full()
                            .bg(self.faint.opacity(0.45)),
                    )
                    .child(preview()),
            })
            .into_any_element()
    }

    fn from_config(config: &ThemeConfig, cx: &App) -> Self {
        let theme = cx.theme();
        let colors = &config.colors;
        let parse = |value: &Option<SharedString>, fallback: Hsla| {
            value
                .as_deref()
                .and_then(|value| try_parse_color(value).ok())
                .unwrap_or(fallback)
        };
        let text = parse(&colors.foreground, theme.foreground);
        Self {
            chrome: parse(&colors.sidebar, theme.sidebar),
            sheet: parse(&colors.background, theme.background),
            border: parse(&colors.border, theme.border),
            text,
            faint: parse(&colors.muted_foreground, theme.muted_foreground).opacity(0.5),
            accent: parse(&colors.primary, theme.primary),
        }
    }

    fn thumbnail(&self) -> AnyElement {
        let line = |width: f32, color: Hsla| {
            div()
                .h(rems(0.25))
                .w(relative(width))
                .rounded_full()
                .bg(color)
        };
        div()
            .flex()
            .size_full()
            .bg(self.chrome)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(relative(0.28))
                    .gap(rems(0.3))
                    .pt(rems(0.9))
                    .px(rems(0.4))
                    .child(line(0.8, self.faint))
                    .child(line(0.6, self.faint))
                    .child(line(0.7, self.faint)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .gap(rems(0.3))
                    .px(rems(0.5))
                    .pt(rems(0.9))
                    .pb(rems(0.5))
                    .border_l_1()
                    .border_color(self.border)
                    .bg(self.sheet)
                    .child(line(0.5, self.text))
                    .child(line(0.9, self.faint))
                    .child(line(0.75, self.faint))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.15))
                            .child(line(0.4, self.faint).flex_none())
                            .child(div().w(rems(0.1)).h(rems(0.5)).bg(self.accent)),
                    ),
            )
            .into_any_element()
    }
}

fn split_thumbnail(light: &Palette, dark: &Palette) -> AnyElement {
    div()
        .relative()
        .size_full()
        .child(light.thumbnail())
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .w(relative(0.5))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .w(relative(2.))
                        .child(dark.thumbnail()),
                ),
        )
        .into_any_element()
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shortcuts.is_empty() {
            self.shortcuts = shortcuts::all(cx);
        }
        let layout = SettingsLayout::for_window(self.sidebar_width, window);
        div()
            .id("settings")
            .key_context(SETTINGS_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .child(
                div()
                    .flex()
                    .size_full()
                    .child(self.render_sidebar(layout, window, cx))
                    .child(self.render_sheet(layout, window, cx)),
            )
            .child(
                div().absolute().top_0().left_0().right_0().occlude().child(
                    TitleBar::new()
                        .h(window.rem_size() * TITLE_BAR_REMS)
                        .bg(gpui_kit::transparent_black())
                        .border_b_0()
                        .pr(window.rem_size() * 0.75)
                        .child(
                            div().flex().flex_1().justify_end().child(
                                Button::new("close-settings")
                                    .focus_ring(layout.keyboard_focus)
                                    .small()
                                    .label("Done")
                                    .tooltip_with_action(
                                        "Close settings",
                                        &CloseSettings,
                                        Some(SETTINGS_KEY_CONTEXT),
                                    )
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(CloseSettings), cx)
                                    }),
                            ),
                        ),
                ),
            )
    }
}
