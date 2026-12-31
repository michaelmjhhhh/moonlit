use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::folder::{
    FileKind, copy_entry, delete_entry, file_kind, find_note, is_html, is_markdown, is_taken,
    name_error, rename_entry, renamed_path, scan_folder, trash_entry,
};
use crate::session_file::{InitialPath, LastFile, ResolvedPath, Session};
use crate::typography::Typography;
use export::ExportFormat;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{ResizeHandleRenderer, ResizeHandleState, motion};
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::input::{
    self, EditorState, Enter, Escape, Indent, IndentInline, Input, InputEvent, InputState,
    MoveDown, MoveUp, Outdent, OutdentInline, RopeExt as _,
};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{
    ResizableState, h_resizable, resizable_panel, resize_handle_appearance, v_resizable,
};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{Tree, TreeEntry, TreeEvent, TreeState};
use gpui_kit::component::{ActiveTheme as _, TitleBar, WindowExt as _};
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Entity, ExternalPaths, FocusHandle,
    Focusable, FontFeatures, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, PathPromptOptions, Pixels, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, Subscription,
    Task, Window, div, prelude::FluentBuilder as _,
};
use markdown_preview::{MarkdownPreview, OpenLinkedFile};
use serde::{Deserialize, Serialize};

use crate::KEY_CONTEXT;
use crate::document_file::{self, DiskCheck, DocumentFile, WriteError};
use crate::inline_format::{self, Style};
use crate::list_continuation;
use crate::present_now::{self, NativeView};
use crate::scroll_metrics::ScrollMetrics;
use crate::settings::{
    LineNumbersChanged, RelativeLineNumbersChanged, Section as SettingsSection, SettingsView,
};
use crate::slash_commands::SlashMenu;
use crate::theme::{self, Appearance};
use crate::updater::{self, CheckForUpdates};
use crate::word_count::WordCount;

mod attachments;
mod changes;
mod disk;
pub(crate) mod drawing;
pub(crate) mod folder_switcher;
mod history;
pub(crate) mod home;
mod html;
mod lint;
mod navigation;
mod outline;
pub(crate) mod palette;
mod panes;
mod search;
mod tabs;
use changes::{Changes, SidebarView};
pub use changes::{
    Commit, Push, ShowChanges, ShowFiles, ShowHistory, ShowOutline, StageAll, UnstageAll,
};
use history::History;
use home::HomeView;
use outline::OutlineView;
use panes::{DragLabel, DraggedFile, PaneSplit, Side};
use search::Search;
pub use search::{SelectNextMatch, SelectPreviousMatch, ShowSearch};
use tabs::DocumentTab;

#[cfg(feature = "memory-bench")]
#[path = "memory_bench.rs"]
mod memory_bench;
#[cfg(feature = "memory-bench")]
pub use memory_bench::MemoryBench;

struct Guide {
    name: &'static str,
    text: &'static str,
}

const MARKDOWN_BASICS: Guide = Guide {
    name: "Markdown Basics.md",
    text: include_str!("../../../assets/guides/Markdown Basics.md"),
};
const USING_MOONLIT: Guide = Guide {
    name: "Using Moonlit.md",
    text: include_str!("../../../assets/guides/Using Moonlit.md"),
};

gpui_kit::actions!(
    workspace,
    [
        NewFile,
        NewBoard,
        MarkdownBasics,
        UsingMoonlit,
        NewTab,
        ReopenClosedTab,
        CloseTab,
        GoBack,
        GoForward,
        NextTab,
        PreviousTab,
        SplitRight,
        SplitLeft,
        FocusLeftPane,
        FocusRightPane,
        NewFolder,
        CopyEntry,
        PasteEntry,
        DuplicateEntry,
        RenameEntry,
        TrashEntry,
        CopyEntryPath,
        CopyEntryLink,
        RevealEntry,
        ViewEntry,
        Open,
        OpenFolder,
        SwitchFolder,
        QuickOpen,
        ClearRecentFolders,
        RefreshFolder,
        OpenSettings,
        CloseSettings,
        ToggleSidebar,
        ToggleHome,
        ToggleLineNumbers,
        ToggleRelativeLineNumbers,
        ToggleBold,
        ToggleItalic,
        FixLintIssues,
        Save,
        SaveAs,
        ExportHtml,
        ExportPdf,
        ExportDocx,
        ShowEditor,
        ShowSplit,
        ShowPreview,
        ToggleTheme,
        ToggleVimMode,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        CloseWindow,
        Quit
    ]
);

#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = workspace, no_json)]
pub struct OpenRecentFolder {
    pub path: PathBuf,
    pub new_window: bool,
}

const MIN_EAGER_PRESENT_INTERVAL: Duration = Duration::from_micros(16_600);

pub(crate) const TITLE_BAR_REMS: f32 = 2.5;
const SPLIT_PANE_MIN_REMS: f32 = 20.;
const SPLIT_PANE_MIN_HEIGHT_REMS: f32 = 9.;
const SINGLE_PANE_MIN_COLUMN_REMS: f32 = 16.;
pub(crate) const SIDEBAR_WIDTH_REMS: f32 = 15.;
pub(crate) const SIDEBAR_MIN_WIDTH_REMS: f32 = 12.;
const SIDEBAR_MAX_WIDTH_REMS: f32 = 22.;
const SIDEBAR_OPEN_SPRING: motion::Spring =
    motion::Spring::new(Duration::from_millis(250)).with_epsilon(0.004);
const SIDEBAR_CLOSE_SPRING: motion::Spring =
    motion::Spring::new(Duration::from_millis(210)).with_epsilon(0.004);
const TAB_STRIP_SPRING: motion::Spring =
    motion::Spring::new(Duration::from_millis(300)).with_epsilon(0.004);
const SIDEBAR_PARALLAX_REMS: f32 = 1.25;
const SIDEBAR_FADE_START: f32 = 0.18;
const SIDEBAR_FADE_END: f32 = 0.78;
const EDITOR_MEASURE_CHARS: f32 = 80.;
// EXTERNAL(gpui-base): editor leading text offset without line numbers is fixed at 30 px (6 px inset + 6 px gutter margin + 18 px fold lane).
const EDITOR_TEXT_LEADING: Pixels = gpui_kit::px(30.);
// EXTERNAL(gpui-base): editor trailing inset reserved for the overlay scrollbar is fixed at 10 px.
const EDITOR_TEXT_TRAILING: Pixels = gpui_kit::px(10.);
// EXTERNAL(gpui-base): editor line-number gutter width clamps digit count to 3..=7.
const MIN_GUTTER_DIGITS: usize = 3;
const MAX_GUTTER_DIGITS: usize = 7;
// EXTERNAL(macos): traffic-light window controls occupy 78 physical px from the leading edge.
const WINDOW_CONTROLS_END: Pixels = gpui_kit::px(78.);
// EXTERNAL(macos): fullscreen display corner radius is fixed physical geometry (20 px) independent of rem size.
const FULLSCREEN_CORNER_RADIUS: Pixels = gpui_kit::px(20.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutMode {
    Editor,
    #[default]
    Split,
    Preview,
}

impl LayoutMode {
    pub(crate) const ALL: [Self; 3] = [Self::Editor, Self::Split, Self::Preview];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Editor => "Editor",
            Self::Split => "Split",
            Self::Preview => "Preview",
        }
    }

    pub(crate) fn icon(self) -> AssetIcon {
        match self {
            Self::Editor => AssetIcon::PenLine,
            Self::Split => AssetIcon::Columns2,
            Self::Preview => AssetIcon::BookOpen,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Editor => "layout-editor",
            Self::Split => "layout-split",
            Self::Preview => "layout-preview",
        }
    }

    fn action(self) -> &'static dyn gpui_kit::Action {
        match self {
            Self::Editor => &ShowEditor,
            Self::Split => &ShowSplit,
            Self::Preview => &ShowPreview,
        }
    }

    fn shows_editor(self) -> bool {
        self != Self::Preview
    }
}

struct Renaming {
    path: PathBuf,
    id: SharedString,
    is_dir: bool,
    extension: Option<String>,
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl Renaming {
    fn new_name(&self, cx: &gpui_kit::App) -> String {
        let typed = self.input.read(cx).value().trim().to_string();
        let has_extension = if board::is_board(&self.path) {
            board::is_board(Path::new(&typed))
        } else if is_html(&self.path) {
            is_html(Path::new(&typed))
        } else {
            is_markdown(Path::new(&typed))
        };
        match &self.extension {
            Some(extension) if !typed.is_empty() && !has_extension => typed + extension,
            _ => typed,
        }
    }
}

#[derive(Clone)]
struct RenamedLabel {
    old_id: SharedString,
    label: SharedString,
}

struct ClickedPlaceholder {
    editor: Entity<EditorState>,
    range: std::ops::Range<usize>,
}

pub struct Workspace {
    tabs: Vec<DocumentTab>,
    active_tab: usize,
    splits: Vec<PaneSplit>,
    next_tab_id: u64,
    tab_scroll: ScrollHandle,
    closed_tabs: tabs::ClosedTabs,
    navigation: navigation::Navigation,
    folder: Option<PathBuf>,
    tree: Entity<TreeState>,
    folder_task: Option<Task<()>>,
    folder_restore_pending: bool,
    folder_select: Option<SharedString>,
    folder_empty: bool,
    expanded_folders: HashSet<SharedString>,
    copied_entry: Option<PathBuf>,
    renaming: Option<Renaming>,
    entry_task: Option<Task<()>>,
    renamed_label: Option<RenamedLabel>,
    tree_press: Rc<Cell<bool>>,
    dragging_file: Cell<Option<FileKind>>,
    dragging_tab: Cell<Option<u64>>,
    dragging_paths: Cell<bool>,
    quick_files: Arc<Vec<palette::Entry>>,
    recent_files: Vec<PathBuf>,
    folder_file_counts: Rc<HashMap<SharedString, usize>>,
    sidebar_visible: bool,
    sidebar_shown: f32,
    sidebar_view: SidebarView,
    changes: Changes,
    history: History,
    search: Search,
    outline: Entity<OutlineView>,
    pending_heading: Option<String>,
    panes: Entity<ResizableState>,
    split: Entity<ResizableState>,
    pane_sizes: Entity<ResizableState>,
    pane_rows: Entity<ResizableState>,
    pane_columns: [Entity<ResizableState>; 2],
    line_numbers: bool,
    relative_line_numbers: bool,
    readable_line_length: bool,
    lint: crate::settings_file::LintSettings,
    gutter_digits: Cell<usize>,
    settings_open: bool,
    settings: Entity<SettingsView>,
    home_open: bool,
    home: Entity<HomeView>,
    sidebar: Entity<WorkspaceSidebar>,
    typography: Entity<Typography>,
    scroll_metrics: Entity<ScrollMetrics>,
    word_count: Entity<WordCount>,
    slash_menu: Entity<SlashMenu>,
    mouse_down: bool,
    clicked_placeholder: Option<ClickedPlaceholder>,
    layout: LayoutMode,
    focus_handle: FocusHandle,
    load_task: Option<Task<()>>,
    save_task: Option<Task<()>>,
    export_task: Option<Task<()>>,
    file_watcher: Option<disk::FileWatcher>,
    watch_task: Option<Task<()>>,
    disk_check: Option<Task<()>>,
    disk_recheck: bool,
    eager_draw: Option<Task<()>>,
    last_eager_present: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

pub(crate) fn tabular_nums() -> FontFeatures {
    static TNUM: OnceLock<FontFeatures> = OnceLock::new();
    TNUM.get_or_init(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
        .clone()
}

fn gutter_digits(lines: usize) -> usize {
    (lines.max(1).ilog10() as usize + 1).clamp(MIN_GUTTER_DIGITS, MAX_GUTTER_DIGITS)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoteTarget {
    Current,
    Tab,
    Beside,
}

pub(super) enum FolderLoad {
    Switch,
    Restore,
    Refresh(Option<SharedString>),
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let slash_menu = cx.new(|_| SlashMenu::default());
        let saved = crate::settings_file::saved(cx);
        let (line_numbers, layout) = (saved.line_numbers, saved.default_layout);
        let relative_line_numbers = saved.relative_line_numbers;
        let readable_line_length = saved.readable_line_length;
        let typography = cx.new(|cx| Typography::new(window, cx));
        let tab = DocumentTab::new(
            0,
            line_numbers,
            readable_line_length,
            &slash_menu,
            &typography,
            window,
            cx,
        );
        tab.editor.update(cx, |editor, cx| {
            editor.set_relative_line_number(relative_line_numbers, cx)
        });
        let scroll_metrics = cx.new(|cx| {
            let mut metrics = ScrollMetrics::new(
                tab.editor.clone(),
                tab.editor_pane.clone(),
                tab.preview.clone(),
                window,
                cx,
            );
            metrics.set_layout(layout, cx);
            metrics
        });
        let word_count = cx.new(|_| WordCount::default());

        let tree = cx.new(|cx| TreeState::new(cx));
        let changes = Changes::new(window, cx);
        let history = History::new(cx);
        let search = Search::new(window, cx);
        let outline = cx.new({
            let workspace = cx.weak_entity();
            |_| OutlineView::new(workspace)
        });
        let settings = cx.new(|cx| SettingsView::new(typography.clone(), window, cx));
        let home = cx.new(HomeView::new);
        let sidebar = cx.new({
            let workspace = cx.weak_entity();
            |_| WorkspaceSidebar { workspace }
        });
        let subscriptions = vec![
            // EXTERNAL(gpui): cached views only redraw when they or their descendants notify, not when a WeakEntity they read notifies.
            cx.observe_self(|this, cx| this.sidebar.update(cx, |_, cx| cx.notify())),
            cx.subscribe(&tree, |this, _, event, _| match event {
                TreeEvent::Expanded(id) => {
                    this.expanded_folders.insert(id.clone());
                }
                TreeEvent::Collapsed(id) => {
                    this.expanded_folders.remove(id);
                }
            }),
            cx.observe_in(&tree, window, |this, tree, window, cx| {
                if this.tree_press.get() {
                    return;
                }
                let path = tree
                    .read(cx)
                    .selected_entry()
                    .filter(|entry| !entry.is_folder() && !entry.is_disabled())
                    .map(|entry| PathBuf::from(entry.item().id.as_ref()))
                    .filter(|path| is_markdown(path) || board::is_board(path) || is_html(path));
                if let Some(path) = path {
                    this.open_tree_file(path, window, cx);
                }
            }),
            cx.subscribe(&typography, |this, state, _, cx| {
                let state = state.read(cx);
                let font = state.preview_font(cx);
                let scale = state.preview_size(cx) / 16.;
                for tab in &this.tabs {
                    let font = font.clone();
                    tab.preview
                        .update(cx, |preview, cx| preview.set_typography(font, scale, cx));
                    tab.editor_pane
                        .update(cx, |pane, cx| pane.anchor_scroll(cx));
                }
                cx.notify();
            }),
            cx.subscribe_in(&settings, window, |this, _, event, window, cx| {
                let LineNumbersChanged(visible) = *event;
                this.set_line_numbers(visible, window, cx);
            }),
            cx.subscribe(&settings, |this, _, event, cx| {
                let RelativeLineNumbersChanged(relative) = *event;
                this.relative_line_numbers = relative;
                this.sync_relative_line_numbers(cx);
            }),
            crate::recent_folders::observe_in(cx, |this, cx| {
                if this.folder.is_none() || this.home_open {
                    cx.notify();
                }
            }),
            crate::settings_file::observe(cx, |this, cx| {
                let saved = crate::settings_file::saved(cx);
                if this.readable_line_length != saved.readable_line_length {
                    this.set_readable_line_length(saved.readable_line_length, cx);
                }
                let lint = crate::settings_file::lint_settings(cx);
                if this.lint != lint {
                    this.lint = lint;
                    this.relint(cx);
                }
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::apply_appearance(window, cx);
            }),
            cx.observe_window_bounds(window, |this, _, cx| {
                this.sync_outline_position(cx);
            }),
            crate::settings_file::observe_in(window, cx, |this, window, cx| {
                let vim = crate::settings_file::vim_mode(cx);
                for tab in &this.tabs {
                    tab.editor_pane
                        .update(cx, |pane, cx| pane.set_vim(vim, window, cx));
                }
                this.sync_relative_line_numbers(cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.remember_session(cx);
                    this.relint(cx);
                    this.refresh_changes(cx);
                    this.check_open_files(window, cx);
                    if this.home_open {
                        this.home.update(cx, |home, cx| home.refresh(cx));
                    }
                }
            }),
            // EXTERNAL(gpui): removing a focused element drops focus instead of moving it to an ancestor, so shortcuts stop working until focus is explicitly restored.
            cx.on_focus_lost(window, |this, window, cx| {
                if window.has_active_dialog(cx) {
                    return;
                }
                let target = window
                    .focus_lost_restore_target(cx)
                    .unwrap_or_else(|| this.focus_handle.clone());
                window.focus(&target, cx);
            }),
        ];

        let workspace = Self {
            tabs: vec![tab],
            active_tab: 0,
            splits: Vec::new(),
            next_tab_id: 0,
            tab_scroll: ScrollHandle::new(),
            closed_tabs: tabs::ClosedTabs::default(),
            navigation: navigation::Navigation::default(),
            folder: None,
            tree,
            folder_task: None,
            folder_restore_pending: false,
            folder_select: None,
            folder_empty: true,
            expanded_folders: HashSet::new(),
            copied_entry: None,
            renaming: None,
            entry_task: None,
            renamed_label: None,
            tree_press: Rc::default(),
            dragging_file: Cell::new(None),
            dragging_tab: Cell::new(None),
            dragging_paths: Cell::new(false),
            quick_files: Arc::default(),
            recent_files: Vec::new(),
            folder_file_counts: Rc::default(),
            sidebar_visible: true,
            sidebar_shown: 1.,
            sidebar_view: SidebarView::default(),
            changes,
            history,
            search,
            outline,
            pending_heading: None,
            panes: cx.new(|_| ResizableState::default()),
            split: cx.new(|_| ResizableState::default()),
            pane_sizes: cx.new(|_| ResizableState::default()),
            pane_rows: cx.new(|_| ResizableState::default()),
            pane_columns: [
                cx.new(|_| ResizableState::default()),
                cx.new(|_| ResizableState::default()),
            ],
            line_numbers,
            relative_line_numbers,
            readable_line_length,
            lint: crate::settings_file::lint_settings(cx),
            gutter_digits: Cell::new(0),
            settings_open: false,
            settings,
            home_open: false,
            home,
            sidebar,
            typography,
            scroll_metrics,
            word_count,
            slash_menu,
            mouse_down: false,
            clicked_placeholder: None,
            layout,
            focus_handle: cx.focus_handle(),
            load_task: None,
            save_task: None,
            export_task: None,
            file_watcher: None,
            watch_task: None,
            disk_check: None,
            disk_recheck: false,
            eager_draw: None,
            last_eager_present: None,
            _subscriptions: subscriptions,
        };
        theme::apply_appearance(window, cx);
        workspace.sync_previews(cx);
        workspace.install_close_guard(window, cx);
        workspace.update_window_title(window);
        // EXTERNAL(gpui): focus requests require the target element to have been rendered at least once.
        cx.on_next_frame(window, |this, window, cx| this.focus_content(window, cx));
        workspace
    }

    pub fn editor(&self) -> &Entity<EditorState> {
        &self.tab().editor
    }

    pub fn preview(&self) -> &Entity<MarkdownPreview> {
        &self.tab().preview
    }

    pub fn document(&self) -> &DocumentFile {
        &self.tab().document
    }

    fn tab_layout(&self, tab: &DocumentTab) -> LayoutMode {
        if tab.html.is_some() {
            tab.html_layout
        } else {
            self.layout
        }
    }

    pub fn layout(&self) -> LayoutMode {
        self.tab_layout(self.tab())
    }

    pub fn is_loading(&self) -> bool {
        self.load_task.is_some()
    }

    pub(super) fn has_blank_only_tab(&self, cx: &gpui_kit::App) -> bool {
        self.tabs.len() == 1
            && self.tab().document.path().is_none()
            && !self.tab().document.is_dirty()
            && !self.is_loading()
            && self.tab().editor.read(cx).text().len() == 0
    }

    pub fn is_pristine(&self, cx: &gpui_kit::App) -> bool {
        self.folder.is_none() && self.has_blank_only_tab(cx)
    }

    pub fn shows_folder(&self, folder: &Path) -> bool {
        self.folder.as_deref() == Some(folder)
    }

    pub fn focus_content(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            self.settings.read(cx).focus_handle(cx).focus(window, cx);
        } else if self.home_open {
            self.home.update(cx, |home, cx| home.focus(window, cx));
        } else if let Some(board) = &self.tab().board {
            board.read(cx).focus.clone().focus(window, cx);
        } else if self.layout().shows_editor() {
            self.tab()
                .editor
                .update(cx, |editor, cx| editor.focus(window, cx));
        } else if let Some(html) = &self.tab().html {
            html.read(cx).focus.clone().focus(window, cx);
        } else {
            let handle = self.tab().preview.read(cx).focus_handle(cx);
            handle.focus(window, cx);
        }
    }

    pub fn reopen_current_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active_file = self.tab().document.path();
        if let Some(folder) = &self.folder
            && !self.is_busy()
            && self.folder_task.is_none()
            && active_file.is_none_or(|file| !file.starts_with(folder))
        {
            self.load_folder(folder.clone(), FolderLoad::Switch, window, cx);
            return;
        }
        self.set_home_open(false, window, cx);
    }

    fn toggle_home(&mut self, _: &ToggleHome, window: &mut Window, cx: &mut Context<Self>) {
        self.set_home_open(!self.home_open, window, cx);
    }

    pub(super) fn close_home_quietly(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.home_open {
            self.home_open = false;
            self.home.update(cx, |home, cx| home.set_active(false, cx));
            self.catch_up_search(window, cx);
            self.catch_up_history(cx);
        }
    }

    pub(super) fn set_home_open(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.home_open == open {
            if open {
                self.set_settings_open(false, window, cx);
                self.home.update(cx, |home, cx| home.focus(window, cx));
            }
            return;
        }
        self.home_open = open;
        if open {
            self.set_settings_open(false, window, cx);
        }
        self.home.update(cx, |home, cx| home.set_active(open, cx));
        self.catch_up_search(window, cx);
        self.catch_up_history(cx);
        self.focus_content(window, cx);
        cx.notify();
    }

    fn open_tree_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab().document.path() == Some(path.as_path()) || self.is_busy() {
            return;
        }
        match self.tab_index_of_path(&path) {
            Some(ix) => self.activate_tab(ix, window, cx),
            None => self.confirm_discard(window, cx, move |this, window, cx| {
                this.open_path(path.clone(), window, cx);
            }),
        }
    }

    fn end_tree_press(&mut self, cx: &mut Context<Self>) {
        if self.tree_press.replace(false) {
            self.select_open_file_in_tree(false, cx);
        }
    }

    pub fn restore_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Session { folder, file } = crate::session_file::saved(cx);
        if folder.is_none() && file.is_none() {
            if crate::session_file::first_launch(cx) {
                self.show_guide(MARKDOWN_BASICS, window, cx);
                self.show_guide(USING_MOONLIT, window, cx);
                self.activate_tab(0, window, cx);
                return;
            }
            self.home_open = true;
            self.home.update(cx, |home, cx| home.set_active(true, cx));
            return;
        }
        if let Some(path) = folder {
            self.resolve_initial_path(InitialPath::SavedFolder(path), window, cx);
        }
        if let Some(path) = file {
            self.resolve_initial_path(InitialPath::SavedFile(path), window, cx);
        }
    }

    pub fn open_initial_path(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resolve_initial_path(InitialPath::Requested(path), window, cx);
    }

    fn resolve_initial_path(
        &mut self,
        path: InitialPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder_only = matches!(path, InitialPath::SavedFolder(_));
        let check = cx.background_spawn(async move { path.resolve() });
        let task = cx.spawn_in(window, async move |this, cx| {
            let path = check.await;
            this.update_in(cx, |this, window, cx| {
                if folder_only {
                    this.folder_task = None;
                } else {
                    this.load_task = None;
                    this.set_editor_readonly(false, window, cx);
                }
                match path {
                    Some(ResolvedPath::Folder(path)) => {
                        let mode = if folder_only {
                            FolderLoad::Restore
                        } else {
                            FolderLoad::Switch
                        };
                        this.load_folder(path, mode, window, cx);
                    }
                    Some(ResolvedPath::File(path)) => {
                        this.open_note(path, NoteTarget::Current, window, cx);
                    }
                    None => {
                        this.remember_session(cx);
                        if this.folder_task.is_none()
                            && this.load_task.is_none()
                            && this.is_pristine(cx)
                        {
                            this.set_home_open(true, window, cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        });
        if folder_only {
            self.folder_task = Some(task);
        } else {
            self.set_editor_readonly(true, window, cx);
            self.load_task = Some(task);
        }
    }

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if path.is_dir() {
            self.load_folder(path, FolderLoad::Switch, window, cx);
            return;
        }
        self.open_note(path, NoteTarget::Current, window, cx);
    }

    fn open_note(
        &mut self,
        path: PathBuf,
        target: NoteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        if self.has_open_file(&path) {
            self.select_note(path, target, window, cx);
            return;
        }
        let read = cx.background_spawn({
            let path = path.clone();
            async move {
                let path = std::fs::canonicalize(path)?;
                let (text, stamp) = document_file::read_with_stamp(&path)?;
                let board = board::is_board(&path)
                    .then(|| board::Drawing::parse(&text))
                    .transpose()
                    .map_err(std::io::Error::other)?;
                Ok::<_, std::io::Error>((path, text, stamp, board))
            }
        });
        self.set_editor_readonly(true, window, cx);
        self.load_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            this.update_in(cx, |this, window, cx| {
                this.load_task = None;
                this.set_editor_readonly(false, window, cx);
                match result {
                    Ok((path, _, _, _)) if this.has_open_file(&path) => {
                        this.select_note(path, target, window, cx);
                    }
                    Ok((path, text, stamp, board)) => {
                        let leaving_home = this.home_open;
                        let previous_focus = match target {
                            NoteTarget::Current
                                if !leaving_home
                                    && board.is_none()
                                    && this.tab().board.is_none()
                                    && !is_html(&path)
                                    && this.tab().html.is_none() =>
                            {
                                window.focused(cx)
                            }
                            NoteTarget::Current => None,
                            NoteTarget::Tab | NoteTarget::Beside => {
                                if this.is_busy() {
                                    return;
                                }
                                this.prepare_note_tab(target == NoteTarget::Beside, window, cx);
                                None
                            }
                        };
                        this.show_content(
                            DocumentFile::saved(path, stamp),
                            &text,
                            board,
                            window,
                            cx,
                        );
                        if let Some(focus) = previous_focus {
                            focus.focus(window, cx);
                        }
                    }
                    Err(error) => {
                        this.pending_heading = None;
                        let missing = error.kind() == std::io::ErrorKind::NotFound;
                        if missing {
                            this.recent_files.retain(|p| p != &path);
                            crate::session_file::forget_file(&path, cx);
                            this.refresh_folder(&RefreshFolder, window, cx);
                        }
                        if let Some(direction) = this.navigation.failed(missing) {
                            this.navigate(direction, window, cx);
                            cx.notify();
                            return;
                        }
                        this.sync_tree_selection(cx);
                        this.remember_session(cx);
                        let name = file_name(&path);
                        window.push_notification(
                            Notification::error(format!("Couldn’t open “{name}”. {error}.")),
                            cx,
                        );
                    }
                }
                this.reveal_pending_search_match(window, cx);
                this.reveal_pending_heading(window, cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn select_note(
        &mut self,
        path: PathBuf,
        target: NoteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target == NoteTarget::Beside && self.tab().document.path() != Some(&path) {
            let side = self
                .active_split()
                .map_or(Side::Right, |(_, side)| side.opposite());
            self.drop_file(path, side, window, cx);
        } else if let Some(ix) = self.tab_index_of_path(&path) {
            self.activate_tab(ix, window, cx);
        }
        if target != NoteTarget::Current {
            self.focus_content(window, cx);
        }
    }

    fn set_editor_readonly(&self, readonly: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(board) = &self.tab().board {
            board.update(cx, |v, cx| v.set_busy(readonly, window, cx));
        }
        self.tab()
            .editor_pane
            .update(cx, |pane, cx| pane.set_readonly(readonly, cx));
    }

    fn count_selection(&self, cx: &mut Context<Self>) {
        let editor = self.tab().editor.read(cx);
        let source = editor.text().clone();
        let range = if self.layout().shows_editor() {
            editor.selected_range()
        } else {
            0..0
        };
        self.word_count
            .update(cx, |count, cx| count.set_selection(source, range, cx));
    }

    fn show_document(
        &mut self,
        document: DocumentFile,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_content(document, text, None, window, cx)
    }
    fn make_html(
        &self,
        tab_id: u64,
        path: Option<&Path>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<html::HtmlView>, Subscription) {
        let path = path.map(Path::to_path_buf);
        let folder = self.folder.clone();
        let source: Arc<str> = text.into();
        let view = cx.new(|cx| html::HtmlView::new(path, folder.as_deref(), source, window, cx));
        let focus = view.read(cx).focus.clone();
        let subscription = cx.on_focus_in(&focus, window, move |this, window, cx| {
            this.on_pane_focused(tab_id, window, cx)
        });
        (view, subscription)
    }

    fn show_content(
        &mut self,
        document: DocumentFile,
        text: &str,
        board: Option<board::Drawing>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = if board.is_some() { "" } else { text };
        let html_file = board.is_none() && document.path().is_some_and(is_html);
        let view = board.map(|d| self.make_board(d, window, cx));
        let tab_id = self.tab().id;
        let html_pair =
            html_file.then(|| self.make_html(tab_id, document.path(), text, window, cx));
        self.tab_mut().board = view;
        if let Some((html_view, html_focus)) = html_pair {
            self.tab_mut().html = Some(html_view);
            self.tab_mut().html_focus = Some(html_focus);
            self.tab_mut().html_layout = LayoutMode::Preview;
        } else {
            self.tab_mut().html = None;
            self.tab_mut().html_focus = None;
        }
        self.folder_restore_pending = false;
        self.close_home_quietly(window, cx);
        let language = if html_file { "html" } else { "markdown" };
        self.tab().editor.update(cx, |editor, cx| {
            if editor.language_name().as_ref() != language {
                editor.set_highlighter(language, cx);
            }
            editor.set_value(text, window, cx);
        });
        let source = self.tab().editor.read(cx).text().clone();
        self.word_count
            .update(cx, |count, cx| count.set_source(source.clone(), cx));
        let base_dir = document.path().and_then(Path::parent).map(Arc::from);
        if html_file {
            self.tab().preview.update(cx, |preview, cx| {
                preview.load_source(input::Rope::new(), None, cx)
            });
        } else {
            self.tab()
                .preview
                .update(cx, |preview, cx| preview.load_source(source, base_dir, cx));
        }
        self.update_outline(true, cx);
        self.count_selection(cx);
        let tab = self.tab_mut();
        tab.document = document;
        tab.noticed_change = None;
        tab.take_in = None;
        tab.external_edit = None;
        tab.revealed_cursor = None;
        tab.text_version += 1;
        let layout = self.layout();
        self.scroll_metrics
            .update(cx, |metrics, cx| metrics.set_layout(layout, cx));
        self.sync_previews(cx);
        self.watch_open_files(window, cx);
        self.lint_visible_tabs(cx);
        self.record_visit();
        self.remember_session(cx);
        self.sync_tree_selection(cx);
        self.update_window_title(window);
        self.focus_content(window, cx);
        cx.notify();
    }

    fn on_editor_event(
        &mut self,
        editor: &Entity<EditorState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let Some(ix) = self.tab_index_of_editor(editor) else {
            return;
        };
        let tab = &mut self.tabs[ix];
        if tab.board.is_some() {
            return;
        }
        let external = tab.external_edit.take() == Some(editor.read(cx).text().len());
        let was_dirty = tab.document.is_dirty();
        if !external {
            tab.document.record_edit();
        }
        self.text_changed(ix, cx);
        let tab = &mut self.tabs[ix];
        let source = editor.read(cx).text().clone();
        let is_html_tab = tab.html.is_some();
        if let Some(html) = &tab.html {
            let live: Arc<str> = source.to_string().into();
            html.update(cx, |view, cx| view.update_live_source(live, cx));
        } else {
            tab.preview
                .update(cx, |preview, cx| preview.set_source(source.clone(), cx));
        }
        if ix != self.active_tab {
            if !was_dirty {
                self.update_window_title(window);
            }
            cx.notify();
            return;
        }
        if !external && !is_html_tab {
            let cursor = editor.read(cx).cursor();
            self.update_slash_menu(editor, &source, cursor, true, cx);
        }
        let digits = gutter_digits(source.lines_len());
        if self.line_numbers
            && self.readable_line_length
            && self.layout() == LayoutMode::Editor
            && self.gutter_digits.replace(digits) != digits
        {
            cx.notify();
        }
        self.word_count
            .update(cx, |count, cx| count.set_source(source, cx));
        self.update_outline(false, cx);
        self.count_selection(cx);
        if !external {
            self.draw_soon(window, cx);
        }
        if !was_dirty {
            self.update_window_title(window);
            cx.notify();
        }
    }

    fn on_editor_notified(
        &mut self,
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab().board.is_some() || self.tab().editor != editor {
            return;
        }
        self.count_selection(cx);
        let cursor = editor.read(cx).cursor();
        if self.tab().revealed_cursor == Some(cursor) {
            return;
        }
        self.tab_mut().revealed_cursor = Some(cursor);
        let text = editor.read(cx).text().clone();
        if self.tab().html.is_none() {
            self.update_slash_menu(&editor, &text, cursor, false, cx);
        }
        if self.outline_shown()
            && let Some(caret) = self.caret_in_view(cx)
        {
            self.outline
                .update(cx, |outline, cx| outline.set_position(Some(caret), cx));
        }
        self.draw_soon(window, cx);
        self.tab().editor_pane.read(cx).resync();
    }

    fn update_slash_menu(
        &mut self,
        editor: &Entity<EditorState>,
        text: &input::Rope,
        cursor: usize,
        edited: bool,
        cx: &mut Context<Self>,
    ) {
        let normal_mode = self
            .tabs
            .iter()
            .any(|tab| tab.editor == *editor && tab.editor_pane.read(cx).in_normal_mode());
        if normal_mode {
            self.close_slash_menu(cx);
            return;
        }
        let selection = editor.read(cx).selected_range();
        let id = editor.entity_id();
        let placeholder = self.slash_menu.update(cx, |menu, cx| {
            if menu.update(id, text, cursor, edited) {
                cx.notify();
            }
            menu.touch_placeholder(id, text, cursor, selection, self.mouse_down)
        });
        if self.mouse_down {
            if let Some(range) = placeholder {
                self.clicked_placeholder = Some(ClickedPlaceholder {
                    editor: editor.clone(),
                    range,
                });
            }
        } else if let Some(range) = placeholder {
            editor.update(cx, |editor, cx| editor.set_selected_range(range, cx));
        }
    }

    fn on_mouse_up(&mut self, cx: &mut Context<Self>) {
        self.mouse_down = false;
        let Some(ClickedPlaceholder { editor, range }) = self.clicked_placeholder.take() else {
            return;
        };
        editor.update(cx, |editor, cx| {
            let selected = editor.selected_range();
            if range.start <= selected.start && selected.end <= range.end {
                editor.set_selected_range(range, cx);
            }
        });
    }

    pub(super) fn close_slash_menu(&mut self, cx: &mut Context<Self>) {
        self.slash_menu.update(cx, |menu, cx| {
            if menu.close() {
                cx.notify();
            }
        });
    }

    fn slash_menu_shown(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        let editor = &self.tab().editor;
        editor.read(cx).focus_handle(cx).is_focused(window)
            && self.slash_menu.read(cx).shown(editor.entity_id()).is_some()
    }

    fn accept_slash_command(
        &mut self,
        complete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.slash_menu.update(cx, |menu, cx| {
            cx.notify();
            menu.accept(complete)
        }) else {
            return;
        };
        let editor = self.tab().editor.clone();
        let (text, cursor) = editor.update(cx, |editor, cx| {
            editor.set_selected_range(edit.range, cx);
            editor.replace(edit.text, window, cx);
            if let Some(selection) = edit.selection {
                editor.set_selected_range(selection, cx);
            }
            (editor.text().clone(), editor.cursor())
        });
        self.slash_menu.update(cx, |menu, _| {
            menu.track_placeholders(editor.entity_id(), &text, cursor, edit.placeholders)
        });
    }

    // EXTERNAL(gpui): GPUI draws on display-link ticks (~1 refresh later); synchronous displayLayer: presents immediately, but a second present within one refresh blocks the main thread until vsync.
    fn draw_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.eager_draw.is_some()
            || self
                .last_eager_present
                .is_some_and(|at| at.elapsed() < MIN_EAGER_PRESENT_INTERVAL)
        {
            return;
        }
        let ticked = Rc::new(Cell::new(false));
        window.on_next_frame({
            let ticked = ticked.clone();
            move |_, _| ticked.set(true)
        });
        self.eager_draw = Some(cx.spawn_in(window, async move |this, cx| {
            this.update(cx, |this, _| this.eager_draw = None).ok();
            if ticked.get() {
                return;
            }
            let Ok(view) = cx.update(|window, _| NativeView::of(window)) else {
                return;
            };
            let Some(view) = view else {
                cx.update(|window, cx| window.draw(cx).clear(cx)).ok();
                return;
            };
            this.update(cx, |this, _| this.last_eager_present = Some(Instant::now()))
                .ok();
            // EXTERNAL(gpui): displayLayer: invokes GPUI's frame callback, which updates App, so it must run outside cx.update.
            present_now::present(view);
        }));
    }

    fn open_guide(&mut self, guide: Guide, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || window.has_active_dialog(cx) {
            return;
        }
        self.set_settings_open(false, window, cx);
        self.show_guide(guide, window, cx);
    }

    fn show_guide(&mut self, guide: Guide, window: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(LayoutMode::Split, window, cx);
        if let Some(ix) = self
            .tabs
            .iter()
            .position(|tab| tab.document.draft_name() == Some(guide.name))
        {
            self.activate_tab(ix, window, cx);
            self.focus_content(window, cx);
            return;
        }
        if !self.has_blank_only_tab(cx) {
            let ix = self.push_tab(window, cx);
            self.tabs[ix].document = DocumentFile::named_draft(guide.name);
            self.activate_tab(ix, window, cx);
        }
        self.show_document(
            DocumentFile::named_draft(guide.name),
            guide.text,
            window,
            cx,
        );
    }

    fn new_file(&mut self, _: &NewFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder.is_some() {
            self.close_home_quietly(window, cx);
            self.prompt_create_file(window, cx);
        } else if self.home_open && self.has_blank_only_tab(cx) {
            self.set_home_open(false, window, cx);
        } else {
            self.confirm_discard(window, cx, |this, window, cx| {
                this.show_document(DocumentFile::default(), "", window, cx);
            });
        }
    }

    fn open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_open(window, cx);
    }

    fn prompt_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab_id = self.tab().id;
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if let Some(ix) = this.tab_index_of_path(&path) {
                    this.activate_tab(ix, window, cx);
                } else if this.return_to_tab(tab_id, window, cx) {
                    this.confirm_discard(window, cx, move |this, window, cx| {
                        this.open_path(path.clone(), window, cx);
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        match self.tab().document.path() {
            Some(path) => self.save_to(path.to_path_buf(), true, window, cx),
            None => self.prompt_save_as(window, cx),
        }
    }

    fn save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_save_as(window, cx);
    }

    fn default_directory(&self) -> PathBuf {
        self.tab()
            .document
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.folder.clone())
            .or_else(home_dir)
            .unwrap_or_default()
    }

    fn prompt_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = self.default_directory();
        let suggested_name = match self.tab().document.path() {
            Some(_) => self.tab().document.display_name(),
            None => self
                .tab()
                .document
                .draft_name()
                .unwrap_or("Untitled.md")
                .to_string(),
        };
        let tab_id = self.tab().id;
        let path = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if this.return_to_tab(tab_id, window, cx) {
                    this.save_to(path, false, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn prompt_export(&mut self, format: ExportFormat, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_task.is_some() || self.is_loading() {
            return;
        }
        if self.tab().html.is_some() {
            window.push_notification(
                Notification::info("Markdown export is unavailable for HTML files."),
                cx,
            );
            return;
        }
        let drawing = self.tab().board.clone().map(|board| {
            board.update(cx, |view, cx| {
                view.finish_input(window, cx);
                view.drawing.clone()
            })
        });
        if drawing.as_ref().is_some_and(board::Drawing::is_empty) {
            window.push_notification(
                Notification::warning("Add something to the drawing before exporting."),
                cx,
            );
            return;
        }
        let directory = self.default_directory();
        let stem = self
            .tab()
            .document
            .path()
            .and_then(Path::file_stem)
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_string());
        let suggested_name = format!("{stem}.{}", format.extension());
        let tab_id = self.tab().id;
        let path = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if this.return_to_tab(tab_id, window, cx) {
                    this.export_to(format, path, drawing, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn export_to(
        &mut self,
        format: ExportFormat,
        path: PathBuf,
        drawing: Option<board::Drawing>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.export_task.is_some() || self.is_loading() {
            return;
        }
        let destination = export::Destination::selected(path, format.extension());
        let name = file_name(destination.path());
        let markdown_rope = self.tab().editor.read(cx).text().clone();
        let title = self
            .tab()
            .document
            .path()
            .and_then(Path::file_stem)
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".to_string());
        let base_dir = self
            .tab()
            .document
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let mut style = self.typography.read(cx).export_style(cx);
        #[cfg(target_os = "macos")]
        if let Some(paper) = export::pdf::default_paper() {
            style.paper = paper;
        }
        let run = cx.background_spawn(async move {
            let markdown;
            let document = match drawing.as_ref() {
                Some(drawing) => export::Document::Drawing {
                    drawing,
                    title: &title,
                },
                None => {
                    markdown = markdown_rope.to_string();
                    export::Document::Markdown(export::ExportSource {
                        markdown: &markdown,
                        title: &title,
                        base_dir: base_dir.as_deref(),
                    })
                }
            };
            export::export_document(format, document, &style, &destination)
        });
        self.export_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = run.await;
            this.update_in(cx, |this, window, cx| {
                this.export_task = None;
                let notification = match result {
                    Ok(warnings) => match warnings.message() {
                        Some(message) => {
                            Notification::warning(format!("Exported “{name}”. {message}"))
                        }
                        None => Notification::success(format!("Exported “{name}”.")),
                    },
                    Err(error) => Notification::error(format!(
                        "Couldn’t export “{name}”. {}",
                        sentence(&format!("{error:#}"))
                    )),
                };
                window.push_notification(notification, cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn save_to(&mut self, path: PathBuf, check: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(board) = self.tab().board.clone() {
            let revision = board.update(cx, |v, cx| {
                v.finish_input(window, cx);
                v.document_revision()
            });
            self.tabs[self.active_tab]
                .document
                .set_drawing_revision(revision);
        }
        let tab_id = self.tab().id;
        if self.tab().board.is_some() != board::is_board(&path) {
            window.push_notification(
                Notification::error("Keep the original document format when saving."),
                cx,
            );
            return;
        }
        if self
            .tab()
            .board
            .as_ref()
            .is_some_and(|v| v.read(cx).drawing.readonly())
        {
            window.push_notification(Notification::warning("This drawing is read-only."), cx);
            return;
        }
        let mut replaced_tab = None;
        if self.tab().document.path() != Some(path.as_path())
            && let Ok(target) = std::fs::canonicalize(&path)
            && let Some(other) = self
                .tabs
                .iter()
                .find(|tab| tab.id != tab_id && tab.document.path() == Some(target.as_path()))
        {
            if other.document.is_dirty() {
                let name = file_name(&path);
                window.push_notification(
                    Notification::error(format!(
                        "Couldn’t save “{name}”. It is open in another tab with unsaved edits."
                    )),
                    cx,
                );
                return;
            }
            replaced_tab = Some(other.id);
        }
        let mut expected = self
            .tab()
            .document
            .disk_stamp()
            .filter(|_| check && self.tab().document.path() == Some(path.as_path()));
        let board_snapshot = self.tab().board.as_ref().map(|view| {
            let view = view.read(cx);
            (view.document_revision(), view.drawing.clone())
        });
        let clean_board = self.tab().board.is_some() && !self.tab().document.is_dirty();
        let disk_check = expected.map(|expected| {
            let path = path.clone();
            cx.background_spawn(async move { document_file::check_disk(&path, expected) })
        });
        let fix = if self.tab().board.is_none() && self.tab().html.is_none() {
            self.fix_before_save(tab_id, &path, cx)
        } else {
            None
        };
        let version = self.tab().text_version;
        self.save_task = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(disk_check) = disk_check {
                match disk_check.await {
                    Ok(DiskCheck::Changed(changed)) => {
                        this.update_in(cx, |this, window, cx| {
                            this.save_task = None;
                            this.resolve_conflict(tab_id, path, changed.stamp, window, cx);
                            cx.notify();
                        })
                        .ok();
                        return;
                    }
                    Ok(DiskCheck::Unchanged(current)) if clean_board => {
                        this.update(cx, |this, cx| {
                            this.save_task = None;
                            if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == tab_id) {
                                tab.document.set_disk_stamp(Some(current));
                            }
                            cx.notify();
                        })
                        .ok();
                        return;
                    }
                    Ok(DiskCheck::Unchanged(current)) => expected = Some(current),
                    Ok(DiskCheck::Missing) | Err(_) => {}
                }
            }
            if let Some(fix) = fix {
                let fixed = fix.await;
                this.update_in(cx, |this, window, cx| {
                    this.apply_save_fix(tab_id, version, fixed, window, cx)
                })
                .ok();
            }
            let read = this.update(cx, |this, cx| {
                let tab = this.tabs.iter().find(|tab| tab.id == tab_id)?;
                let text = tab.editor.read(cx).text().clone();
                Some(match board_snapshot {
                    Some((revision, drawing)) => (revision, text, Some(drawing)),
                    None => (tab.document.edit_revision(), text, None),
                })
            });
            let Ok(Some((revision, text, drawing))) = read else {
                this.update(cx, |this, _| this.save_task = None).ok();
                return;
            };
            let write = cx.background_spawn({
                let path = path.clone();
                async move {
                    let contents = match drawing {
                        Some(d) => d.serialize().map_err(std::io::Error::other)?,
                        None => text.to_string(),
                    };
                    let stamp = document_file::write_unless_changed(&path, &contents, expected)?;
                    Ok::<_, WriteError>((std::fs::canonicalize(path)?, stamp))
                }
            });
            let result = write.await;
            this.update_in(cx, |this, window, cx| {
                this.save_task = None;
                match result {
                    Ok((path, stamp)) => {
                        if board::is_board(&path) {
                            this.refresh_board(&path, cx);
                        }
                        let same_existing_path = this
                            .tabs
                            .iter()
                            .find(|tab| tab.id == tab_id)
                            .and_then(|tab| tab.document.path())
                            .is_some_and(|existing| existing == path.as_path())
                            && this
                                .tree
                                .read(cx)
                                .index_of(&SharedString::from(path.to_string_lossy().into_owned()))
                                .is_some();
                        let folder = this.folder.clone();
                        let mut new_html: Option<(PathBuf, String)> = None;
                        let mut switched_html_mode = false;
                        if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.id == tab_id) {
                            let is_html_path = is_html(&path);
                            tab.document.record_save(path.clone(), revision, stamp);
                            tab.noticed_change = None;
                            let base_dir =
                                tab.document.path().and_then(Path::parent).map(Arc::from);
                            if is_html_path {
                                let source_str = tab.editor.read(cx).text().to_string();
                                if let Some(html) = &tab.html {
                                    html.update(cx, |view, cx| {
                                        view.load_from_disk(
                                            path.clone(),
                                            folder.as_deref(),
                                            source_str.into(),
                                            cx,
                                        )
                                    });
                                } else {
                                    new_html = Some((path.clone(), source_str));
                                }
                            } else {
                                if tab.html.take().is_some() {
                                    switched_html_mode = true;
                                    tab.html_focus = None;
                                    tab.editor.update(cx, |editor, cx| {
                                        editor.set_highlighter("markdown", cx)
                                    });
                                    let source = tab.editor.read(cx).text().clone();
                                    tab.preview.update(cx, |preview, cx| {
                                        preview.load_source(source, base_dir, cx)
                                    });
                                } else {
                                    tab.preview.update(cx, |preview, cx| {
                                        preview.set_base_dir(base_dir, cx)
                                    });
                                }
                            }
                        }
                        if let Some((html_path, source_str)) = new_html {
                            switched_html_mode = true;
                            let (html_view, html_focus) =
                                this.make_html(tab_id, Some(&html_path), &source_str, window, cx);
                            if let Some(tab) = this.tabs.iter_mut().find(|tab| tab.id == tab_id) {
                                tab.html = Some(html_view);
                                tab.html_focus = Some(html_focus);
                                tab.html_layout = LayoutMode::Preview;
                                tab.editor
                                    .update(cx, |editor, cx| editor.set_highlighter("html", cx));
                                tab.preview.update(cx, |preview, cx| {
                                    preview.load_source(input::Rope::new(), None, cx)
                                });
                            }
                        }
                        if switched_html_mode {
                            this.sync_previews(cx);
                            this.lint_visible_tabs(cx);
                            this.update_outline(true, cx);
                            this.scroll_metrics
                                .update(cx, |metrics, cx| metrics.set_layout(this.layout(), cx));
                            if this.tab().id == tab_id {
                                this.focus_content(window, cx);
                            }
                        }
                        if let Some(ix) = replaced_tab
                            .and_then(|id| this.tabs.iter().position(|tab| tab.id == id))
                        {
                            this.remove_tab(ix, window, cx);
                        }
                        this.watch_open_files(window, cx);
                        this.record_visit();
                        this.remember_session(cx);
                        this.update_window_title(window);
                        if same_existing_path {
                            if let Some(folder) = this.folder.clone() {
                                this.discover_repository(folder, cx);
                            } else {
                                this.refresh_changes(cx);
                            }
                            this.refresh_search(window, cx);
                        } else {
                            this.refresh_folder(&RefreshFolder, window, cx);
                        }
                    }
                    Err(WriteError::ChangedOnDisk) => {
                        this.resolve_conflict(tab_id, path, None, window, cx);
                    }
                    Err(WriteError::Io(error)) => {
                        let name = file_name(&path);
                        window.push_notification(
                            Notification::error(format!("Couldn’t save “{name}”. {error}.")),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn sync_tree_selection(&self, cx: &mut Context<Self>) {
        self.select_open_file_in_tree(true, cx);
    }

    fn select_open_file_in_tree(&self, reveal: bool, cx: &mut Context<Self>) {
        let id = self
            .tab()
            .document
            .path()
            .map(|path| SharedString::from(path.to_string_lossy().into_owned()));
        self.tree.update(cx, |tree, cx| {
            if let Some(id) = id {
                if reveal {
                    tree.reveal_item(&id, gpui_kit::ScrollStrategy::Center, cx);
                }
                tree.set_selected_index(tree.index_of(&id), cx);
            } else {
                tree.set_selected_index(None, cx);
            }
        });
    }

    fn remember_session(&mut self, cx: &mut Context<Self>) {
        if self.load_task.is_some() || self.folder_task.is_some() {
            return;
        }
        if self.tab().document.draft_name().is_some()
            && (self.folder.is_none() || self.folder == crate::session_file::saved(cx).folder)
        {
            return;
        }
        let session = Session {
            folder: self.folder.clone(),
            file: self.tab().document.path().map(Path::to_path_buf),
        };
        if let Some(file) = &session.file {
            self.recent_files.retain(|p| p != file);
            self.recent_files.insert(0, file.clone());
            self.recent_files.truncate(32);
        }
        crate::session_file::remember(session, cx);
    }

    fn is_busy(&self) -> bool {
        self.load_task.is_some() || self.save_task.is_some() || self.entry_task.is_some()
    }

    fn open_linked_file(
        &mut self,
        action: &OpenLinkedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let heading = action.heading.clone();
        if action.path.is_absolute() && action.path.is_file() {
            self.open_linked_note(action.path.clone(), heading, window, cx);
            return;
        }
        let name = file_name(&action.link);
        let drawing = board::is_board(&action.link);
        let Some(folder) = self.folder.clone() else {
            Self::report_missing_file(&name, drawing, window, cx);
            return;
        };
        let link = action.link.clone();
        let search = cx.background_spawn(async move { find_note(&folder, &link) });
        cx.spawn_in(window, async move |this, cx| {
            let found = search.await;
            this.update_in(cx, |this, window, cx| match found {
                Some(path) => this.open_linked_note(path, heading, window, cx),
                None => Self::report_missing_file(&name, drawing, window, cx),
            })
            .ok();
        })
        .detach();
    }

    fn open_linked_note(
        &mut self,
        path: PathBuf,
        heading: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        self.pending_heading = heading;
        if let Some(ix) = self.tab_index_of_path(&path) {
            self.activate_tab(ix, window, cx);
            self.reveal_pending_heading(window, cx);
            return;
        }
        if board::is_board(&path) {
            self.open_note(path, NoteTarget::Tab, window, cx);
            return;
        }
        if self.tab().document.is_dirty() {
            self.new_tab(&NewTab, window, cx);
        }
        self.open_path(path, window, cx);
    }

    fn report_missing_file(name: &str, drawing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let kind = if drawing { "drawing" } else { "note" };
        window.push_notification(
            Notification::warning(format!("There is no {kind} named “{name}” yet.")),
            cx,
        );
    }

    fn open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || self.folder_task.is_some() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                this.update_in(cx, |this, window, cx| {
                    this.load_folder(path, FolderLoad::Switch, window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    fn load_folder(
        &mut self,
        path: PathBuf,
        mode: FolderLoad,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reveal = !matches!(mode, FolderLoad::Refresh(_));
        let open_last_file = matches!(mode, FolderLoad::Switch);
        if open_last_file
            && self.load_task.is_none()
            && let (Some(folder), Some(file)) = (self.folder.as_deref(), self.tab().document.path())
        {
            crate::session_file::remember_folder_file(folder, file, cx);
        }
        let select = match mode {
            FolderLoad::Refresh(select) => select,
            FolderLoad::Switch | FolderLoad::Restore => None,
        }
        .or_else(|| self.folder_select.take());
        self.folder_select = select.clone();
        let saved_files = if open_last_file {
            crate::session_file::folder_files(cx)
        } else {
            Vec::new()
        };
        let scan = cx.background_spawn({
            let path = path.clone();
            async move {
                let path = std::fs::canonicalize(path)?;
                let entries = scan_folder(&path)?;
                let mut counts = HashMap::new();
                let total = entries
                    .iter()
                    .map(|entry| entry.count_files(&mut counts))
                    .sum();
                counts.insert(path.to_string_lossy().into_owned().into(), total);
                let mut files = Vec::with_capacity(total);
                for entry in &entries {
                    entry.collect_notes(&mut files);
                }
                let index = palette::index_files(&path, files);
                let last_file = if open_last_file {
                    crate::session_file::resolve_last_file(&path, &saved_files)
                } else {
                    LastFile::None
                };
                Ok::<_, std::io::Error>((path, entries, counts, index, last_file))
            }
        });
        self.folder_restore_pending = open_last_file;
        self.folder_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = scan.await;
            this.update_in(cx, |this, window, cx| {
                this.folder_task = None;
                this.folder_select = None;
                let restore = std::mem::take(&mut this.folder_restore_pending);
                match result {
                    Ok((path, entries, counts, index, last_file)) => {
                        this.quick_files = index;
                        this.folder_empty = entries.is_empty();
                        this.folder_file_counts = Rc::new(counts);
                        if this.folder.as_deref() != Some(path.as_path()) {
                            this.expanded_folders.clear();
                            crate::recent_folders::record(&path, cx);
                        }
                        let target_file =
                            this.resolve_folder_target_file(&path, restore, last_file, cx);
                        let select = select.filter(|id| Path::new(id.as_ref()).starts_with(&path));
                        let active = target_file
                            .as_deref()
                            .or_else(|| this.tab().document.path())
                            .map(|path| SharedString::from(path.to_string_lossy().into_owned()));
                        this.discover_repository(path.clone(), cx);
                        this.folder = Some(path);
                        this.sidebar_visible |= reveal;
                        if reveal && this.home_open {
                            this.home_open = false;
                            this.home.update(cx, |home, cx| home.set_active(false, cx));
                        }
                        this.refresh_search(window, cx);
                        this.catch_up_history(cx);
                        this.tree.update(cx, |tree, cx| {
                            tree.set_items(
                                entries
                                    .into_iter()
                                    .map(|entry| entry.into_tree_item(&this.expanded_folders))
                                    .collect::<Vec<_>>(),
                                cx,
                            );
                            if let Some(id) = select.as_ref().or(active.as_ref()) {
                                tree.reveal_item(id, gpui_kit::ScrollStrategy::Center, cx);
                            }
                            let entry =
                                |id: &SharedString| tree.index_of(id).and_then(|ix| tree.entry(ix));
                            let selected = select
                                .filter(|id| entry(id).is_some_and(TreeEntry::is_folder))
                                .or(active);
                            if let Some(id) = selected {
                                tree.set_selected_index(tree.index_of(&id), cx);
                            }
                        });
                        if let Some(file) = target_file {
                            this.open_folder_last_file(file, window, cx);
                        } else {
                            this.remember_session(cx);
                            if reveal {
                                this.focus_content(window, cx);
                            }
                        }
                        let tree = this.tree.read(cx);
                        let listed = |id: &SharedString| tree.index_of(id).is_some();
                        let label_done = this
                            .renamed_label
                            .as_ref()
                            .is_some_and(|renamed| !listed(&renamed.old_id));
                        let editing_gone = this
                            .renaming
                            .as_ref()
                            .is_some_and(|renaming| !listed(&renaming.id));
                        if label_done {
                            this.renamed_label = None;
                        }
                        if editing_gone {
                            this.end_rename(window, cx);
                        }
                    }
                    Err(error) => {
                        this.remember_session(cx);
                        window.push_notification(
                            Notification::error(format!(
                                "Couldn’t read folder “{}”. {error}",
                                path.display()
                            )),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn resolve_folder_target_file(
        &self,
        folder: &Path,
        should_open: bool,
        last_file: LastFile,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        if !should_open || self.is_busy() {
            return None;
        }
        let active_file = self.tab().document.path();
        let candidate = match last_file {
            LastFile::Found(file) => file,
            LastFile::Missing(file) if self.has_open_file(&file) => file,
            missing => {
                if let LastFile::Missing(file) = missing {
                    crate::session_file::forget_file(&file, cx);
                }
                if active_file.is_some_and(|file| file.starts_with(folder)) {
                    return None;
                }
                self.open_tab_in_folder(folder)?
            }
        };
        (active_file != Some(candidate.as_path())).then_some(candidate)
    }

    fn open_tab_in_folder(&self, folder: &Path) -> Option<PathBuf> {
        self.recent_files
            .iter()
            .find(|path| path.starts_with(folder) && self.has_open_file(path))
            .cloned()
            .or_else(|| {
                self.tabs
                    .iter()
                    .filter_map(|tab| tab.document.path())
                    .find(|path| path.starts_with(folder))
                    .map(Path::to_path_buf)
            })
    }

    fn open_folder_last_file(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        self.set_settings_open(false, window, cx);
        if let Some(ix) = self.tab_index_of_path(&file) {
            if ix != self.active_tab {
                self.activate_tab(ix, window, cx);
            } else {
                self.remember_session(cx);
            }
            return;
        }
        let target = if self.tab().document.is_dirty() {
            NoteTarget::Tab
        } else {
            self.focus_content(window, cx);
            NoteTarget::Current
        };
        self.open_note(file, target, window, cx);
    }

    fn refresh_folder(&mut self, _: &RefreshFolder, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.folder.clone() {
            self.load_folder(path, FolderLoad::Refresh(None), window, cx);
        }
    }

    fn target_directory(&self, cx: &gpui_kit::App) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?;
        let directory = self
            .tree
            .read(cx)
            .selected_entry()
            .map(entry_directory)
            .unwrap_or_else(|| folder.clone());
        Some(directory)
    }

    fn selected_entry_path(&self, cx: &gpui_kit::App) -> Option<PathBuf> {
        self.selected_entry(cx).map(|(path, _)| path)
    }

    fn selected_entry(&self, cx: &gpui_kit::App) -> Option<(PathBuf, bool)> {
        self.tree
            .read(cx)
            .selected_entry()
            .filter(|entry| !entry.is_disabled())
            .map(|entry| (PathBuf::from(entry.item().id.as_ref()), entry.is_folder()))
    }

    fn prompt_create_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(directory) = self.target_directory(cx) else {
            return;
        };
        let tab_id = self.tab().id;
        let path = cx.prompt_for_new_path(&directory, Some("Untitled.md"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return;
            };
            if !is_markdown(&path) && !board::is_board(&path) && !is_html(&path) {
                let mut name = path.as_os_str().to_os_string();
                name.push(".md");
                path = name.into();
            }
            this.update_in(cx, |this, window, cx| {
                if this.return_to_tab(tab_id, window, cx) {
                    this.confirm_discard(window, cx, move |this, window, cx| {
                        this.create_file(path.clone(), false, window, cx);
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    fn create_file(
        &mut self,
        path: PathBuf,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let create = cx.background_spawn({
            let path = path.clone();
            async move {
                let stamp = document_file::create_new(&path)?;
                std::fs::canonicalize(path).map(|path| (path, stamp))
            }
        });
        self.set_editor_readonly(true, window, cx);
        self.load_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = create.await;
            this.update_in(cx, |this, window, cx| {
                this.load_task = None;
                this.set_editor_readonly(false, window, cx);
                match result {
                    Ok((path, stamp)) => {
                        if new_tab {
                            this.new_tab(&NewTab, window, cx);
                        }
                        let board = board::is_board(&path)
                            .then(|| board::Drawing::parse(board::EMPTY).unwrap());
                        this.show_content(DocumentFile::saved(path, stamp), "", board, window, cx);
                        this.refresh_folder(&RefreshFolder, window, cx);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        window.push_notification(
                            Notification::error(format!(
                                "“{}” already exists. Choose a different name.",
                                file_name(&path)
                            )),
                            cx,
                        );
                    }
                    Err(error) => window.push_notification(
                        Notification::error(format!(
                            "Couldn’t create “{}”. {error}",
                            path.display()
                        )),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn new_folder(&mut self, _: &NewFolder, window: &mut Window, cx: &mut Context<Self>) {
        let Some(directory) = self.target_directory(cx) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Folder name"));
        let attempted = Rc::new(Cell::new(false));
        let this = cx.weak_entity();
        let location: SharedString = format!(
            "In {}",
            self.folder
                .as_deref()
                .and_then(|folder| {
                    let relative = directory.strip_prefix(folder).ok()?;
                    let parts = std::iter::once(file_name(folder)).chain(
                        relative
                            .components()
                            .map(|part| part.as_os_str().to_string_lossy().into_owned()),
                    );
                    Some(parts.collect::<Vec<_>>().join(" / "))
                })
                .unwrap_or_else(|| file_name(&directory))
        )
        .into();
        window.open_dialog(cx, {
            let input = input.clone();
            move |dialog, window, cx| {
                let name = input.read(cx).value().trim().to_string();
                let error = name_problem(&directory, &name).filter(|_| attempted.get());
                let theme = cx.theme();
                let (muted, danger) = (theme.muted_foreground, theme.danger);
                let on_ok = {
                    let input = input.clone();
                    let attempted = attempted.clone();
                    let this = this.clone();
                    let directory = directory.clone();
                    move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut gpui_kit::App| {
                        let name = input.read(cx).value().trim().to_string();
                        if name_problem(&directory, &name).is_some() {
                            attempted.set(true);
                            window.refresh();
                            return false;
                        }
                        this.update(cx, |this, cx| {
                            this.create_folder(directory.join(name), window, cx)
                        })
                        .ok();
                        true
                    }
                };
                crate::chrome::style_dialog(dialog, cx)
                    .close_button(false)
                    .w(window.rem_size() * crate::chrome::PROMPT_WIDTH_REMS)
                    .margin_top(crate::chrome::prompt_top(window))
                    .p_4()
                    .title(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .gap_1()
                            .child("New Folder")
                            .child(
                                div()
                                    .id("folder-destination")
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(muted)
                                    .tooltip({
                                        let location = location.clone();
                                        move |window, cx| {
                                            Tooltip::new(location.clone()).build(window, cx)
                                        }
                                    })
                                    .child(location.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            // EXTERNAL(gpui-kit): dialog body clips at its top edge, cutting off Input's outer focus ring without top padding.
                            .pt_1()
                            .child(Input::new(&input).aria_label("Folder name"))
                            .when_some(error, |this, error| {
                                this.child(div().text_xs().text_color(danger).child(error))
                            }),
                    )
                    .footer(
                        DialogFooter::new()
                            .gap_2()
                            .child(crate::chrome::dialog_cancel())
                            .child(crate::chrome::dialog_action(
                                Button::new("create-folder").label("Create").primary(),
                            )),
                    )
                    .on_ok(on_ok)
            }
        });
        // EXTERNAL(gpui-kit): open_dialog focuses the dialog container itself, so focus must be moved to the input afterward.
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn create_folder(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let create = cx.background_spawn({
            let path = path.clone();
            async move {
                std::fs::create_dir(&path)?;
                std::fs::canonicalize(path)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = create.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(path) => {
                    let id = SharedString::from(path.to_string_lossy().into_owned());
                    this.expanded_folders.insert(id.clone());
                    if let Some(folder) = this.folder.clone() {
                        this.load_folder(folder, FolderLoad::Refresh(Some(id)), window, cx);
                    }
                }
                Err(error) => window.push_notification(
                    Notification::error(format!(
                        "Couldn’t create “{}”. {}",
                        file_name(&path),
                        sentence(&error.to_string())
                    )),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn set_copied_entry(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.copied_entry = Some(path);
        cx.notify();
    }

    fn paste_into(&mut self, directory: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = self.copied_entry.clone() {
            self.copy_into(source, directory, "paste", window, cx);
        }
    }

    fn duplicate(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(directory) = path.parent().map(Path::to_path_buf) {
            self.copy_into(path, directory, "duplicate", window, cx);
        }
    }

    fn copy_into(
        &mut self,
        source: PathBuf,
        directory: PathBuf,
        verb: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let copy = cx.background_spawn({
            let source = source.clone();
            async move { copy_entry(&source, &directory) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = copy.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(path) => {
                    let id = SharedString::from(path.to_string_lossy().into_owned());
                    if let Some(folder) = this.folder.clone() {
                        this.load_folder(folder, FolderLoad::Refresh(Some(id)), window, cx);
                    }
                }
                Err(error) => window.push_notification(
                    Notification::error(format!(
                        "Couldn’t {verb} “{}”. {}",
                        file_name(&source),
                        sentence(&error.to_string())
                    )),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn copy_selected_entry(&mut self, _: &CopyEntry, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected_entry_path(cx) {
            self.set_copied_entry(path, cx);
        }
    }

    fn paste_entry(&mut self, _: &PasteEntry, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(directory) = self.target_directory(cx) {
            self.paste_into(directory, window, cx);
        }
    }

    fn duplicate_selected_entry(
        &mut self,
        _: &DuplicateEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.selected_entry_path(cx) {
            self.duplicate(path, window, cx);
        }
    }

    fn copy_selected_entry_path(
        &mut self,
        _: &CopyEntryPath,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.selected_entry_path(cx) {
            copy_path(&path, cx);
        }
    }

    fn reveal_selected_entry(&mut self, _: &RevealEntry, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected_entry_path(cx) {
            cx.reveal_path(&path);
        }
    }

    fn rename_selected_entry(
        &mut self,
        _: &RenameEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((path, is_dir)) = self.selected_entry(cx) {
            self.start_rename(path, is_dir, window, cx);
        }
    }

    fn start_rename(
        &mut self,
        path: PathBuf,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = SharedString::from(path.to_string_lossy().into_owned());
        if self.is_busy() || self.tree.read(cx).index_of(&id).is_none() {
            return;
        }
        self.commit_rename(false, window, cx);
        let name = file_name(&path);
        let (stem, extension) =
            if is_dir || !(is_markdown(&path) || board::is_board(&path) || is_html(&path)) {
                (name, None)
            } else {
                split_extension(&name)
            };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(stem));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_rename(true, window, cx),
                InputEvent::Blur => this.commit_rename(false, window, cx),
                _ => {}
            },
        );
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.renaming = Some(Renaming {
            id,
            path,
            is_dir,
            extension,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn commit_rename(&mut self, keep_editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.as_ref() else {
            return;
        };
        let name = renaming.new_name(cx);
        if name.is_empty() || name == file_name(&renaming.path) {
            self.end_rename(window, cx);
            return;
        }
        let problem = if self.is_busy() {
            Some("A file is still being opened or saved. Try again in a moment.".into())
        } else {
            rename_problem(&renaming.path, &name, renaming.is_dir)
        };
        if let Some(problem) = problem {
            window.push_notification(Notification::warning(problem), cx);
            if !keep_editing {
                self.end_rename(window, cx);
            }
            return;
        }
        let Some(renaming) = self.end_rename(window, cx) else {
            return;
        };
        self.renamed_label = Some(RenamedLabel {
            old_id: renaming.id,
            label: name.clone().into(),
        });
        let from = renaming.path;
        let rename = cx.background_spawn({
            let from = from.clone();
            async move { rename_entry(&from, &name) }
        });
        self.entry_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = rename.await;
            this.update_in(cx, |this, window, cx| {
                this.entry_task = None;
                match result {
                    Ok(to) => this.follow_rename(&from, to, window, cx),
                    Err(error) => {
                        this.renamed_label = None;
                        window.push_notification(
                            Notification::error(format!(
                                "Couldn’t rename “{}”. {}",
                                file_name(&from),
                                sentence(&error.to_string())
                            )),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn end_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Renaming> {
        let renaming = self.renaming.take()?;
        if renaming.input.read(cx).focus_handle(cx).is_focused(window) {
            self.tree.update(cx, |tree, cx| tree.focus(window, cx));
        }
        cx.notify();
        Some(renaming)
    }

    fn follow_rename(
        &mut self,
        from: &Path,
        to: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved = |path: &Path| renamed_path(path, from, &to);
        self.navigation.rename(from, &to);
        for recent in &mut self.recent_files {
            if let Some(new) = moved(recent) {
                *recent = new;
            }
        }
        let folder = self.folder.clone();
        for tab in &mut self.tabs {
            if let Some(path) = tab.document.path().and_then(moved) {
                let base_dir = path.parent().map(Arc::from);
                let dirty_source = tab
                    .document
                    .is_dirty()
                    .then(|| Arc::<str>::from(tab.editor.read(cx).text().to_string()));
                tab.document.moved_to(path.clone());
                if let Some(html) = &tab.html {
                    html.update(cx, |view, cx| {
                        view.moved_to(path, folder.as_deref(), dirty_source, cx)
                    });
                }
                tab.preview
                    .update(cx, |preview, cx| preview.set_base_dir(base_dir, cx));
            }
        }
        let id = |path: &Path| SharedString::from(path.to_string_lossy().into_owned());
        self.expanded_folders = std::mem::take(&mut self.expanded_folders)
            .into_iter()
            .map(|folder| moved(Path::new(folder.as_ref())).map_or(folder, |path| id(&path)))
            .collect();
        if let Some(path) = self.copied_entry.as_deref().and_then(moved) {
            self.copied_entry = Some(path);
        }
        crate::session_file::rename(from, &to, cx);
        self.watch_open_files(window, cx);
        self.remember_session(cx);
        self.update_window_title(window);
        if let Some(folder) = self.folder.clone() {
            self.load_folder(folder, FolderLoad::Refresh(Some(id(&to))), window, cx);
        }
    }

    fn trash_selected_entry(
        &mut self,
        _: &TrashEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((path, is_dir)) = self.selected_entry(cx) {
            self.confirm_trash(path, is_dir, window, cx);
        }
    }

    fn confirm_trash(
        &mut self,
        path: PathBuf,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title: SharedString = format!("Move “{}” to the Trash?", file_name(&path)).into();
        let mut description = if is_dir {
            "Everything in it goes too, including files the sidebar doesn’t list. You can \
             restore it from the Trash in Finder."
        } else {
            "You can restore it from the Trash in Finder."
        }
        .to_string();
        let edited: Vec<String> = self
            .tabs
            .iter()
            .filter(|tab| tab.document.is_dirty() && shows_entry(tab, &path))
            .map(|tab| tab.document.display_name())
            .collect();
        match edited.as_slice() {
            [] => {}
            [name] => description += &format!(" Unsaved edits to “{name}” will be lost."),
            _ => {
                description +=
                    &format!(" Unsaved edits to {} documents will be lost.", edited.len())
            }
        }
        self.confirm_removal(path, false, title, description.into(), window, cx);
    }

    fn confirm_delete(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let title = format!("Delete “{}” immediately?", file_name(&path)).into();
        let description = "Its volume has no Trash, so it can’t be restored. You can’t undo \
                           this."
            .into();
        self.confirm_removal(path, true, title, description, window, cx);
    }

    fn confirm_removal(
        &mut self,
        path: PathBuf,
        permanently: bool,
        title: SharedString,
        description: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert, window, cx| {
            let (this, path) = (this.clone(), path.clone());
            crate::chrome::style_alert_dialog(alert, window, cx)
                .title(title.clone())
                .description(description.clone())
                .confirm()
                .ok_text(if permanently {
                    "Delete"
                } else {
                    "Move to Trash"
                })
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("Cancel")
                .on_ok(move |_, window, cx| {
                    this.update(cx, |this, cx| {
                        this.remove_entry(path.clone(), permanently, window, cx)
                    })
                    .ok();
                    true
                })
        });
    }

    fn remove_entry(
        &mut self,
        path: PathBuf,
        permanently: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            window.push_notification(
                Notification::warning(
                    "A file is still being opened or saved. Try again in a moment.",
                ),
                cx,
            );
            return;
        }
        let remove = cx.background_spawn({
            let path = path.clone();
            async move {
                if permanently {
                    delete_entry(&path)
                } else {
                    trash_entry(&path)
                }
            }
        });
        self.entry_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = remove.await;
            this.update_in(cx, |this, window, cx| {
                this.entry_task = None;
                match result {
                    Ok(()) => this.forget_removed(&path, window, cx),
                    Err(error)
                        if error.kind() == std::io::ErrorKind::Unsupported && !permanently =>
                    {
                        this.confirm_delete(path, window, cx)
                    }
                    Err(error) => {
                        if error.kind() == std::io::ErrorKind::NotFound {
                            this.refresh_folder(&RefreshFolder, window, cx);
                        }
                        let name = file_name(&path);
                        let failed = if permanently {
                            format!("Couldn’t delete “{name}”.")
                        } else {
                            format!("Couldn’t move “{name}” to the Trash.")
                        };
                        window.push_notification(
                            Notification::error(format!(
                                "{failed} {}",
                                sentence(&error.to_string())
                            )),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn forget_removed(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let mut closed_any = false;
        while let Some(ix) = self.tabs.iter().position(|tab| shows_entry(tab, path)) {
            if self.tabs.len() > 1 {
                self.remove_tab(ix, window, cx);
            } else {
                self.show_document(DocumentFile::default(), "", window, cx);
            }
            closed_any = true;
        }
        crate::session_file::forget_file(path, cx);
        self.recent_files.retain(|p| !p.starts_with(path));
        if closed_any {
            self.tree.update(cx, |tree, cx| tree.focus(window, cx));
        }
        self.expanded_folders
            .retain(|folder| !Path::new(folder.as_ref()).starts_with(path));
        if self
            .copied_entry
            .as_deref()
            .is_some_and(|copied| copied.starts_with(path))
        {
            self.copied_entry = None;
        }
        self.refresh_folder(&RefreshFolder, window, cx);
    }

    fn continue_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab().html.is_some() {
            return;
        }
        let editor = self.tab().editor.read(cx);
        if self.is_loading()
            || !editor.focus_handle(cx).is_focused(window)
            || self.slash_menu_shown(window, cx)
        {
            return;
        }
        let selection = editor.selected_range();
        if !selection.is_empty() {
            return;
        }
        let Some((range, text)) = list_continuation::on_enter(editor.text(), selection.start)
        else {
            return;
        };
        cx.stop_propagation();
        self.tab().editor.update(cx, |editor, cx| {
            editor.set_selected_range(range, cx);
            editor.replace(text, window, cx);
        });
    }

    fn on_list_item(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        if self.tab().html.is_some() {
            return false;
        }
        let editor = self.tab().editor.read(cx);
        let selection = editor.selected_range();
        !self.is_loading()
            && editor.focus_handle(cx).is_focused(window)
            && !self.slash_menu_shown(window, cx)
            && selection.is_empty()
            && list_continuation::is_list_item(editor.text(), selection.start)
    }

    fn toggle_style(&mut self, style: Style, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab().html.is_some() {
            return;
        }
        let editor = self.tab().editor.read(cx);
        if self.is_loading() || !editor.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(edit) =
            inline_format::toggle_in_rope(editor.text(), editor.selected_range(), style)
        else {
            return;
        };
        self.tab().editor.update(cx, |editor, cx| {
            editor.set_selected_range(edit.range, cx);
            editor.replace(edit.text, window, cx);
            editor.set_selected_range(edit.selection, cx);
        });
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, window: &mut Window, cx: &mut Context<Self>) {
        if self.home_open {
            return;
        }
        self.sidebar_visible = !self.sidebar_visible;
        if !self.sidebar_visible {
            self.focus_content(window, cx);
        }
        self.catch_up_search(window, cx);
        self.catch_up_history(cx);
        cx.notify();
    }

    fn toggle_line_numbers(
        &mut self,
        _: &ToggleLineNumbers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_line_numbers(!self.line_numbers, window, cx);
    }

    fn set_line_numbers(&mut self, visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.line_numbers = visible;
        for tab in &self.tabs {
            tab.editor
                .update(cx, |editor, cx| editor.set_line_number(visible, window, cx));
        }
        cx.notify();
    }

    fn toggle_relative_line_numbers(
        &mut self,
        _: &ToggleRelativeLineNumbers,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.relative_line_numbers = !self.relative_line_numbers;
        self.sync_relative_line_numbers(cx);
    }

    fn sync_relative_line_numbers(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            self.sync_tab_relative_line_numbers(tab, cx);
        }
    }

    fn sync_tab_relative_line_numbers(&self, tab: &DocumentTab, cx: &mut Context<Self>) {
        let absolute = crate::settings_file::absolute_line_numbers_in_insert(cx)
            && tab.editor_pane.read(cx).in_insert_mode();
        let relative = self.relative_line_numbers && !absolute;
        tab.editor.update(cx, |editor, cx| {
            editor.set_relative_line_number(relative, cx)
        });
    }

    fn set_readable_line_length(&mut self, readable: bool, cx: &mut Context<Self>) {
        self.readable_line_length = readable;
        for tab in &self.tabs {
            tab.preview.update(cx, |preview, cx| {
                preview.set_readable_line_length(readable, cx)
            });
        }
        cx.notify();
    }

    fn zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.typography
            .update(cx, |typography, cx| typography.zoom(1, window, cx));
    }

    fn zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.typography
            .update(cx, |typography, cx| typography.zoom(-1, window, cx));
    }

    fn reset_zoom(&mut self, _: &ResetZoom, window: &mut Window, cx: &mut Context<Self>) {
        self.typography
            .update(cx, |typography, cx| typography.reset_sizes(window, cx));
    }

    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.set_settings_open(true, window, cx);
    }

    fn check_for_updates(
        &mut self,
        _: &CheckForUpdates,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if updater::check_for_updates(cx) {
            return;
        }
        self.settings.update(cx, |settings, cx| {
            settings.set_section(SettingsSection::Updates, window, cx)
        });
        self.set_settings_open(true, window, cx);
    }

    fn close_settings(&mut self, _: &CloseSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.set_settings_open(false, window, cx);
    }

    fn set_settings_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open == open {
            return;
        }
        self.settings_open = open;
        self.settings
            .update(cx, |settings, cx| settings.set_open(open, window, cx));
        self.sync_previews(cx);
        self.focus_content(window, cx);
        cx.notify();
    }

    fn render_sidebar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.folder.is_none() && self.sidebar_view == SidebarView::Files {
            return self.render_home_sidebar(window, cx);
        }
        let switch = self.render_sidebar_switch(window, cx);
        let git_view = match self.sidebar_view {
            SidebarView::Files => None,
            SidebarView::Outline => Some(self.outline.clone().into_any_element()),
            SidebarView::Search => Some(self.render_search(window, cx)),
            _ if !self.has_repository() => None,
            SidebarView::Changes => Some(self.render_changes(window, cx)),
            SidebarView::History => Some(self.render_history(window, cx)),
        };
        let theme = cx.theme();
        let active = self
            .tab()
            .document
            .path()
            .map(|path| path.to_string_lossy().into_owned());
        let reading = self.folder_task.is_some();
        let can_open_folder = !reading && !self.is_busy();
        let can_paste = self.copied_entry.is_some();

        let sidebar_inset = window.rem_size() * crate::chrome::SIDEBAR_INSET_REMS;
        let controls_row = div()
            .flex()
            .flex_none()
            .items_center()
            .h_8()
            .mx(sidebar_inset)
            .child(switch);
        if let Some(view) = git_view {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .min_h_0()
                .text_color(theme.sidebar_foreground)
                .child(controls_row)
                .child(view)
                .into_any_element();
        }

        let hover_bg = theme.sidebar_accent;
        let show_create_tools = !self.folder_empty;
        let header =
            self.folder.as_deref().map(|folder| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .h_8()
                    .mx(sidebar_inset)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .min_w_0()
                            .text_size(crate::chrome::label_size())
                            .child(
                                // EXTERNAL(gpui-kit): Button does not shrink below its label's intrinsic width, so a div with Role::Button is used for truncation.
                                div()
                                    .id("switch-folder")
                                    .flex()
                                    .flex_shrink(1.)
                                    .min_w_0()
                                    .items_center()
                                    .gap_0p5()
                                    .h_6()
                                    .px_1()
                                    .rounded(theme.radius)
                                    .hover(move |style| style.bg(hover_bg))
                                    .role(gpui_kit::Role::Button)
                                    .aria_label(format!("{}, Switch folder…", file_name(folder)))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Switch folder…")
                                            .action(&SwitchFolder, Some(KEY_CONTEXT))
                                            .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.switch_folder(&SwitchFolder, window, cx)
                                    }))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(file_name(folder)),
                                    )
                                    .child(
                                        Icon::new(IconName::ChevronDown)
                                            .xsmall()
                                            .flex_none()
                                            .text_color(theme.muted_foreground),
                                    ),
                            ),
                    )
                    .when(reading, |this| {
                        this.child(Spinner::new().xsmall().color(theme.muted_foreground))
                    })
                    .when(show_create_tools, |this| {
                        this.child(
                            crate::chrome::icon_button(
                                "new-file",
                                AssetIcon::FilePlus,
                                "New file…",
                                &NewFile,
                                false,
                                cx,
                            )
                            .map(|button| crate::chrome::sidebar_tool(button, window, cx))
                            .disabled(self.is_busy())
                            .on_click(cx.listener(
                                |this, _, window, cx| this.new_file(&NewFile, window, cx),
                            )),
                        )
                        .child(
                            crate::chrome::icon_button(
                                "new-drawing",
                                AssetIcon::Shapes,
                                "New drawing…",
                                &NewBoard,
                                false,
                                cx,
                            )
                            .map(|button| crate::chrome::sidebar_tool(button, window, cx))
                            .disabled(self.is_busy())
                            .on_click(cx.listener(
                                |this, _, window, cx| this.new_board(&NewBoard, window, cx),
                            )),
                        )
                        .child(
                            crate::chrome::icon_button(
                                "new-folder",
                                AssetIcon::FolderPlus,
                                "New folder…",
                                &NewFolder,
                                false,
                                cx,
                            )
                            .map(|button| crate::chrome::sidebar_tool(button, window, cx))
                            .on_click(cx.listener(
                                |this, _, window, cx| this.new_folder(&NewFolder, window, cx),
                            )),
                        )
                    })
                    .child(
                        crate::chrome::icon_control(
                            "folder-actions",
                            IconName::Ellipsis,
                            "Folder actions",
                            false,
                            cx,
                        )
                        .map(|button| crate::chrome::sidebar_tool(button, window, cx))
                        .dropdown_menu_with_anchor(
                            Anchor::TopRight,
                            move |menu, _, _| {
                                let menu = if !show_create_tools {
                                    menu.menu("New Folder…", Box::new(NewFolder))
                                } else {
                                    menu
                                };
                                menu.menu_with_disabled("Paste", Box::new(PasteEntry), !can_paste)
                                    .separator()
                                    .menu_with_disabled(
                                        "Open Folder…",
                                        Box::new(OpenFolder),
                                        !can_open_folder,
                                    )
                                    .menu_with_disabled(
                                        "Refresh Folder",
                                        Box::new(RefreshFolder),
                                        reading,
                                    )
                            },
                        ),
                    )
            });

        let body = if self.folder.is_none() && reading {
            Empty::new()
                .flex_none()
                .justify_start()
                .px_4()
                .pt_10()
                .header(
                    EmptyHeader::new()
                        .media(EmptyMedia::new().child(Spinner::new().small()))
                        .title(EmptyTitle::new().child("Opening folder…")),
                )
                .into_any_element()
        } else if self.folder_empty && !reading {
            sidebar_empty_state(
                IconName::FileText,
                "No notes or drawings",
                "Markdown and Excalidraw files in this folder appear here.",
            )
            .child(
                crate::chrome::sidebar_action("new-file-empty", window)
                    .small()
                    .icon(AssetIcon::FilePlus)
                    .label("New File…")
                    .tooltip_with_action("New file…", &NewFile, Some(KEY_CONTEXT))
                    .disabled(self.is_busy())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.new_file(&NewFile, window, cx)),
                    ),
            )
            .child(
                crate::chrome::sidebar_action("new-drawing-empty", window)
                    .small()
                    .icon(AssetIcon::Shapes)
                    .label("New Drawing…")
                    .disabled(self.is_busy())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.new_board(&NewBoard, window, cx)),
                    ),
            )
            .into_any_element()
        } else {
            let muted = theme.muted_foreground;
            let guide = theme.sidebar_border;
            let row_radius = window.rem_size() * crate::chrome::SIDEBAR_ROW_RADIUS_REMS;
            let row_height = window.rem_size() * crate::chrome::SIDEBAR_ROW_HEIGHT_REMS;
            let row_inset = sidebar_inset;
            let row_pressed = Rc::new(Cell::new(false));
            let tree_press = self.tree_press.clone();
            let tree = self.tree.clone();
            let workspace = cx.weak_entity();
            let row_workspace = workspace.clone();
            let renaming = self
                .renaming
                .as_ref()
                .map(|renaming| (renaming.id.clone(), renaming.input.clone()));
            let renamed_label = self.renamed_label.clone();
            div()
                .id("folder-tree")
                .flex_1()
                .min_h_0()
                .pt_1()
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.end_tree_press(cx)),
                )
                .on_mouse_up_out(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.end_tree_press(cx)),
                )
                .on_action(cx.listener(|this, _: &input::Copy, window, cx| {
                    this.copy_selected_entry(&CopyEntry, window, cx)
                }))
                .on_action(cx.listener(|this, _: &input::Paste, window, cx| {
                    this.paste_entry(&PasteEntry, window, cx)
                }))
                .on_mouse_down(gpui_kit::MouseButton::Left, {
                    let row_pressed = row_pressed.clone();
                    cx.listener(move |this, _, _, cx| {
                        if !row_pressed.replace(false) {
                            this.tree
                                .update(cx, |tree, cx| tree.set_selected_index(None, cx));
                        }
                    })
                })
                .child(
                    Tree::new(&self.tree, move |_, entry, _, window, cx| {
                        let item = entry.item();
                        let rem = window.rem_size();
                        let is_active = active.as_deref() == Some(item.id.as_ref());
                        let editing =
                            renaming
                                .as_ref()
                                .filter(|(id, _)| *id == item.id)
                                .map(|(_, input)| {
                                    let glow = crate::chrome::sidebar_is_translucent(window)
                                        && input.focus_handle(cx).is_focused(window);
                                    Input::new(input)
                                        .small()
                                        .when(glow, |this| {
                                            this.shadow(crate::chrome::rename_glow(cx))
                                        })
                                        .aria_label("Name")
                                });
                        let chevron = (entry.is_folder() && !entry.is_disabled()).then(|| {
                            if entry.is_expanded() {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            }
                        });
                        let kind_icon = if entry.is_disabled() {
                            None
                        } else if entry.is_folder() {
                            Some(crate::file_icons::for_folder(
                                Path::new(item.id.as_ref()),
                                entry.is_expanded(),
                            ))
                        } else {
                            Some(crate::file_icons::for_path(Path::new(item.id.as_ref())))
                        };
                        let label = match &renamed_label {
                            Some(renamed) if renamed.old_id == item.id => renamed.label.as_ref(),
                            _ => item.label.as_ref(),
                        };
                        let (name, extension) = if !entry.is_folder() && !entry.is_disabled() {
                            split_display_name(label)
                        } else {
                            (label.to_string(), None)
                        };
                        let stem = match &extension {
                            Some(extension) => format!("{name}{extension}"),
                            None => name.clone(),
                        };
                        let guides = tree_guides(entry.depth(), guide);
                        let select_folder = entry.is_disabled().then(|| {
                            let folder = Path::new(item.id.as_ref()).parent().map(|path| {
                                SharedString::from(path.to_string_lossy().into_owned())
                            });
                            let tree = tree.clone();
                            let row_pressed = row_pressed.clone();
                            move |_: &gpui_kit::MouseDownEvent,
                                  _: &mut Window,
                                  cx: &mut gpui_kit::App| {
                                row_pressed.set(true);
                                tree.update(cx, |tree, cx| {
                                    let ix =
                                        folder.as_ref().and_then(|folder| tree.index_of(folder));
                                    tree.set_selected_index(ix, cx);
                                });
                            }
                        });
                        let row_pressed = row_pressed.clone();
                        let is_file = !entry.is_folder() && !entry.is_disabled();
                        let tree_press = tree_press.clone();
                        let open_file = {
                            let workspace = row_workspace.clone();
                            let path = PathBuf::from(item.id.as_ref());
                            move |_: &gpui_kit::ClickEvent,
                                  window: &mut Window,
                                  cx: &mut gpui_kit::App| {
                                workspace
                                    .update(cx, |this, cx| {
                                        this.tree_press.set(false);
                                        this.open_entry(path.clone(), window, cx);
                                    })
                                    .ok();
                            }
                        };
                        let dragged = DraggedFile {
                            path: PathBuf::from(item.id.as_ref()),
                            name: SharedString::from(stem),
                        };
                        let focus_tree = {
                            let tree = tree.clone();
                            move |_: &gpui_kit::MouseDownEvent,
                                  window: &mut Window,
                                  cx: &mut gpui_kit::App| {
                                tree.update(cx, |tree, cx| tree.focus(window, cx));
                            }
                        };
                        ListItem::new(item.id.clone())
                            .on_mouse_down(gpui_kit::MouseButton::Left, {
                                let tree_press = tree_press.clone();
                                move |_, _, _| {
                                    row_pressed.set(true);
                                    tree_press.set(is_file);
                                }
                            })
                            .on_mouse_down(gpui_kit::MouseButton::Right, focus_tree)
                            .when(is_file && editing.is_none(), |this| {
                                this.on_click(open_file).on_drag(dragged, {
                                    let workspace = row_workspace.clone();
                                    move |file, press_offset, _, cx| {
                                        tree_press.set(false);
                                        workspace
                                            .update(cx, |this, cx| {
                                                this.dragging_file.set(file_kind(&file.path));
                                                this.select_open_file_in_tree(false, cx);
                                                cx.notify();
                                            })
                                            .ok();
                                        cx.new(|_| DragLabel {
                                            press_offset,
                                            name: file.name.clone(),
                                        })
                                    }
                                })
                            })
                            .h(row_height)
                            .mx(row_inset)
                            .px_0()
                            .py_0()
                            .pl(rem * 0.25)
                            .pr_2()
                            .rounded(row_radius)
                            .text_size(crate::chrome::label_size())
                            .accessibility_label(item.label.clone())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .w_full()
                                    .min_w_0()
                                    .when_some(select_folder, |this, select_folder| {
                                        this.on_mouse_down(
                                            gpui_kit::MouseButton::Left,
                                            select_folder,
                                        )
                                    })
                                    .children(guides)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_1()
                                            .items_center()
                                            .gap_1()
                                            .min_w_0()
                                            .child(disclosure_slot().text_color(muted).children(
                                                chevron.map(|chevron| {
                                                    gpui_kit::component::Icon::new(chevron).xsmall()
                                                }),
                                            ))
                                            .children(kind_icon.map(|icon| {
                                                icon_slot().child(gpui_kit::img(icon).size_4())
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .when(kind_icon.is_some(), |row| {
                                                        row.pl(rem * 0.125)
                                                    })
                                                    .when(is_active, |row| {
                                                        row.font_weight(FontWeight::MEDIUM)
                                                    })
                                                    .when(entry.is_disabled(), |row| {
                                                        row.text_color(muted)
                                                    })
                                                    .child(match editing {
                                                        Some(input) => div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .on_any_mouse_down(|_, _, cx| {
                                                                cx.stop_propagation()
                                                            })
                                                            .on_action({
                                                                let workspace =
                                                                    row_workspace.clone();
                                                                move |_: &Escape, window, cx| {
                                                                    workspace
                                                                        .update(cx, |this, cx| {
                                                                            this.end_rename(
                                                                                window, cx,
                                                                            );
                                                                        })
                                                                        .ok();
                                                                }
                                                            })
                                                            .child(input)
                                                            .into_any_element(),
                                                        None => div()
                                                            .flex()
                                                            .min_w_0()
                                                            .child(
                                                                div()
                                                                    .min_w_0()
                                                                    .truncate()
                                                                    .child(name.clone()),
                                                            )
                                                            .children(extension.map(|extension| {
                                                                div()
                                                                    .flex_none()
                                                                    .text_color(muted)
                                                                    .child(extension)
                                                            }))
                                                            .into_any_element(),
                                                    }),
                                            ),
                                    ),
                            )
                    })
                    .context_menu(move |_, entry, menu, _, _| {
                        let path = PathBuf::from(entry.item().id.as_ref());
                        let directory = entry_directory(entry);
                        let is_dir = entry.is_folder();
                        menu.item(entry_menu_item("Copy", CopyEntry, &workspace, {
                            let path = path.clone();
                            move |this, _, cx| this.set_copied_entry(path.clone(), cx)
                        }))
                        .item(
                            entry_menu_item(
                                "Paste",
                                PasteEntry,
                                &workspace,
                                move |this, window, cx| {
                                    this.paste_into(directory.clone(), window, cx)
                                },
                            )
                            .disabled(!can_paste),
                        )
                        .item(entry_menu_item("Duplicate", DuplicateEntry, &workspace, {
                            let path = path.clone();
                            move |this, window, cx| this.duplicate(path.clone(), window, cx)
                        }))
                        .item(entry_menu_item("Rename", RenameEntry, &workspace, {
                            let path = path.clone();
                            move |this, window, cx| {
                                this.start_rename(path.clone(), is_dir, window, cx)
                            }
                        }))
                        .separator()
                        .item(entry_menu_item("Copy Path", CopyEntryPath, &workspace, {
                            let path = path.clone();
                            move |_, _, cx| copy_path(&path, cx)
                        }))
                        .when(!is_dir, |menu| {
                            menu.item(entry_menu_item(
                                "Copy Markdown Link",
                                CopyEntryLink,
                                &workspace,
                                {
                                    let path = path.clone();
                                    move |this, window, cx| this.copy_link(&path, window, cx)
                                },
                            ))
                        })
                        .item(entry_menu_item(
                            "Reveal in Finder",
                            RevealEntry,
                            &workspace,
                            {
                                let path = path.clone();
                                move |_, _, cx| cx.reveal_path(&path)
                            },
                        ))
                        .separator()
                        .item(entry_menu_item(
                            "Move to Trash",
                            TrashEntry,
                            &workspace,
                            move |this, window, cx| {
                                this.confirm_trash(path.clone(), is_dir, window, cx)
                            },
                        ))
                    }),
                )
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .text_color(theme.sidebar_foreground)
            .child(controls_row)
            .children(header)
            .child(body)
            .into_any_element()
    }

    fn show_editor(&mut self, _: &ShowEditor, window: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(LayoutMode::Editor, window, cx);
    }

    fn show_split(&mut self, _: &ShowSplit, window: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(LayoutMode::Split, window, cx);
    }

    fn show_preview(&mut self, _: &ShowPreview, window: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(LayoutMode::Preview, window, cx);
    }

    fn show_layout(&mut self, mode: LayoutMode, window: &mut Window, cx: &mut Context<Self>) {
        match mode {
            LayoutMode::Editor => self.show_editor(&ShowEditor, window, cx),
            LayoutMode::Split => self.show_split(&ShowSplit, window, cx),
            LayoutMode::Preview => self.show_preview(&ShowPreview, window, cx),
        }
    }

    pub fn set_layout(&mut self, layout: LayoutMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        let leaving_home = self.home_open;
        self.close_home_quietly(window, cx);
        let current = self.layout();
        if current == layout && !leaving_home {
            return;
        }
        if self.tab().html.is_some() {
            self.tab_mut().html_layout = layout;
        } else {
            self.layout = layout;
        }
        self.sync_previews(cx);
        self.scroll_metrics
            .update(cx, |metrics, cx| metrics.set_layout(layout, cx));
        self.sync_outline_position(cx);
        self.count_selection(cx);
        if layout == LayoutMode::Preview && self.tab().html.is_none() {
            let cursor = self.tab().editor.read(cx).cursor();
            self.tab()
                .preview
                .update(cx, |preview, cx| preview.reveal_offset(cursor, cx));
        }
        self.focus_content(window, cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, _: &ToggleTheme, window: &mut Window, cx: &mut Context<Self>) {
        let appearance = if cx.theme().is_dark() {
            Appearance::Light
        } else {
            Appearance::Dark
        };
        theme::set_appearance(appearance, window, cx);
    }

    fn close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_discard_all(window, cx, |_, window, _| window.remove_window());
    }

    fn quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_discard_all(window, cx, |_, _, cx| cx.quit());
    }

    fn install_close_guard(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(this) = this.upgrade() else {
                return true;
            };
            if this.read(cx).is_busy() {
                return false;
            }
            if !this.read(cx).tabs.iter().any(|tab| tab.document.is_dirty()) {
                return true;
            }
            this.update(cx, |this, cx| {
                this.confirm_discard_all(window, cx, |_, window, _| window.remove_window());
            });
            false
        });
    }

    fn confirm_discard(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.is_busy() {
            return;
        }
        if !self.tab().document.is_dirty() {
            then(self, window, cx);
            return;
        }
        let title = format!(
            "Discard changes to “{}”?",
            self.tab().document.display_name()
        );
        let tab_id = self.tab().id;
        self.ask_to_discard(title.into(), window, cx, move |this, window, cx| {
            if this.return_to_tab(tab_id, window, cx) {
                then(this, window, cx);
            }
        });
    }

    fn confirm_discard_all(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.is_busy() {
            return;
        }
        let edited: Vec<usize> = (0..self.tabs.len())
            .filter(|ix| self.tabs[*ix].document.is_dirty())
            .collect();
        let Some(&first) = edited.first() else {
            then(self, window, cx);
            return;
        };
        self.activate_tab(first, window, cx);
        if edited.len() == 1 {
            self.confirm_discard(window, cx, then);
        } else {
            let title = format!("Discard changes to {} documents?", edited.len());
            self.ask_to_discard(title.into(), window, cx, then);
        }
    }

    fn ask_to_discard(
        &mut self,
        title: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let this = cx.weak_entity();
        let then = Rc::new(then);
        window.open_alert_dialog(cx, move |alert, window, cx| {
            let this = this.clone();
            let then = then.clone();
            let cancel_view = this.clone();
            crate::chrome::style_alert_dialog(alert, window, cx)
                .title(title.clone())
                .description("Unsaved changes will be lost. You can’t undo this.")
                .confirm()
                .ok_text("Discard")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("Cancel")
                .on_cancel(move |_, _, cx| {
                    cancel_view
                        .update(cx, |this, cx| this.sync_tree_selection(cx))
                        .ok();
                    true
                })
                .on_ok(move |_, window, cx| {
                    let then = then.clone();
                    this.update(cx, |this, cx| then(this, window, cx)).ok();
                    true
                })
        });
    }

    fn update_window_title(&self, window: &mut Window) {
        window.set_window_title(&format!("{} — Moonlit", self.tab().document.display_name()));
        window.set_window_edited(self.tabs.iter().any(|tab| tab.document.is_dirty()));
    }

    fn render_title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let leading = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            WINDOW_CONTROLS_END
        } else {
            rem * 0.5
        };
        let closed_toggle = rem
            * motion::spring(
                "home-toggle-width",
                if self.home_open { 4.25 } else { 6. },
                TAB_STRIP_SPRING,
                window,
                cx,
            );
        let width = self.sidebar_width(window, cx);
        let open_toggle = (width - leading).max(closed_toggle);
        let progress = motion::spring(
            "tab-strip-offset",
            sidebar_target(self.sidebar_active()),
            TAB_STRIP_SPRING,
            window,
            cx,
        )
        .clamp(0., 1.);
        let visible_sidebar_width = width * self.sidebar_shown;
        let toggle_area = (closed_toggle + (open_toggle - closed_toggle) * progress)
            .max(visible_sidebar_width - leading);
        let is_dirty = !self.home_open && self.tab().document.is_dirty() && !self.showing_diff();
        let save_label = if self.tab().document.path().is_some() {
            "Save"
        } else {
            "Save…"
        };

        let save_button = is_dirty.then(|| {
            Button::new("save-file")
                .small()
                .outline()
                .label(save_label)
                .tooltip_with_action(save_label, &Save, Some(KEY_CONTEXT))
                .loading(self.save_task.is_some())
                .disabled(self.is_busy())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.save(&Save, window, cx);
                }))
        });
        let theme = cx.theme();
        let segment_radius = (theme.radius - rem * 0.125).max(Pixels::ZERO);
        let segment_active_bg = if theme.is_dark() {
            theme.accent
        } else {
            theme.background
        };
        let segment_track_bg = theme.tab_bar_segmented;
        let active_fg = theme.foreground;

        TitleBar::new()
            .h(rem * TITLE_BAR_REMS)
            .pl(leading)
            .pr(rem * 0.75)
            .bg(gpui_kit::transparent_black())
            .border_b_0()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .w(toggle_area)
                            .overflow_hidden()
                            .child(
                                crate::chrome::icon_button(
                                    "toggle-home",
                                    AssetIcon::House,
                                    "Home",
                                    &ToggleHome,
                                    self.home_open,
                                    cx,
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.toggle_home(&ToggleHome, window, cx);
                                    },
                                )),
                            )
                            .child(
                                crate::chrome::icon_button(
                                    "settings",
                                    IconName::Settings,
                                    "Settings…",
                                    &OpenSettings,
                                    false,
                                    cx,
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_settings(&OpenSettings, window, cx);
                                    },
                                )),
                            )
                            .when(!self.home_open, |this| {
                                this.child(sidebar_toggle(self.sidebar_visible, cx))
                            }),
                    )
                    .child(self.render_tab_strip(window, cx)),
            )
            .when(
                !self.home_open && (save_button.is_some() || self.tab().board.is_none()),
                |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .ml_2()
                            .children(save_button)
                            .when(self.tab().board.is_none(), |this| {
                                this.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_0p5()
                                        .p_0p5()
                                        .rounded(theme.radius)
                                        .bg(segment_track_bg)
                                        .children(LayoutMode::ALL.map(|mode| {
                                            let current =
                                                !self.showing_diff() && mode == self.layout();
                                            crate::chrome::icon_button(
                                                mode.id(),
                                                mode.icon(),
                                                mode.label(),
                                                mode.action(),
                                                current,
                                                cx,
                                            )
                                            .w_7()
                                            .rounded(segment_radius)
                                            .when(current, |this| {
                                                this.bg(segment_active_bg)
                                                    .text_color(active_fg)
                                                    .shadow(crate::chrome::segment_shadow(cx))
                                            })
                                            .toggled(current)
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            })
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.show_layout(mode, window, cx);
                                                }),
                                            )
                                        })),
                                )
                            }),
                    )
                },
            )
    }

    fn sidebar_width(&self, window: &Window, cx: &App) -> Pixels {
        let rem = window.rem_size();
        let min = rem * SIDEBAR_MIN_WIDTH_REMS;
        let max = (rem * SIDEBAR_MAX_WIDTH_REMS).max(min);
        let width = match self.panes.read(cx).sizes().as_slice() {
            &[sidebar, sheet] if sidebar + sheet > Pixels::ZERO => {
                sidebar * (window.viewport_size().width / (sidebar + sheet))
            }
            _ => rem * SIDEBAR_WIDTH_REMS,
        };
        width.max(min).min(max)
    }

    fn sidebar_active(&self) -> bool {
        self.sidebar_visible && !self.home_open
    }

    fn sidebar_sliding(&self) -> bool {
        self.sidebar_shown != sidebar_target(self.sidebar_active())
    }

    // EXTERNAL(gpui-kit): rendering ResizableState with a single panel overwrites the saved two-panel sizes, so the sheet renders outside h_resizable while hidden.
    fn render_panes(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let title_bar_h = window.rem_size() * TITLE_BAR_REMS;
        if self.sidebar_sliding() {
            return self.render_sliding_panes(window, cx);
        }
        if !self.sidebar_active() {
            return self.render_sheet(window, cx);
        }
        h_resizable("workspace-panes")
            .with_state(&self.panes)
            .with_handle_appearance(quiet_resize_handle())
            .child(
                resizable_panel()
                    .size(window.rem_size() * SIDEBAR_WIDTH_REMS)
                    .size_range({
                        let min = window.rem_size() * SIDEBAR_MIN_WIDTH_REMS;
                        min..(window.rem_size() * SIDEBAR_MAX_WIDTH_REMS).max(min)
                    })
                    .child(
                        div().size_full().pt(title_bar_h).child(
                            self.sidebar
                                .clone()
                                .cached(StyleRefinement::default().size_full()),
                        ),
                    ),
            )
            .child(
                resizable_panel()
                    .size_range(window.rem_size() * 20. ..Pixels::MAX)
                    .child(self.render_sheet(window, cx)),
            )
            .into_any_element()
    }

    fn render_sliding_panes(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let title_bar_h = window.rem_size() * TITLE_BAR_REMS;
        let shown = self.sidebar_shown;
        let width = self.sidebar_width(window, cx);
        let drift = window.rem_size() * SIDEBAR_PARALLAX_REMS * (1. - shown);
        let opacity = sidebar_opacity(shown);
        div()
            .flex()
            .size_full()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .w(width * shown)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(-drift)
                            .h_full()
                            .w(width)
                            .pt(title_bar_h)
                            .opacity(opacity)
                            .child(
                                self.sidebar
                                    .clone()
                                    .cached(StyleRefinement::default().size_full()),
                            ),
                    )
                    .when(!self.sidebar_active() || opacity == 0., |this| {
                        this.child(div().absolute().inset_0().occlude())
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_sheet(window, cx)),
            )
            .into_any_element()
    }

    pub(super) fn editor_measure(
        &self,
        chars: f32,
        editor: &Entity<EditorState>,
        window: &Window,
        cx: &gpui_kit::App,
    ) -> Pixels {
        let typography = self.typography.read(cx);
        let font = gpui_kit::font(typography.editor_font(cx));
        let size = window.rem_size() * (typography.editor_size(cx) / 16.);
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font);
        let ch = text_system.ch_width(font_id, size).unwrap_or(size * 0.6);
        let mut measure = ch * chars + EDITOR_TEXT_LEADING + EDITOR_TEXT_TRAILING;
        if self.line_numbers {
            // EXTERNAL(gpui-base): editor line-number gutter width equals one '+' glyph advance per digit.
            let digits = gutter_digits(editor.read(cx).text().lines_len());
            if editor == &self.tab().editor {
                self.gutter_digits.set(digits);
            }
            let digit = text_system
                .advance(font_id, size, '+')
                .map_or(ch, |advance| advance.width);
            measure += digit * digits as f32;
        }
        measure
    }

    fn render_documents(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if !cx.has_active_drag() {
            self.dragging_file.set(None);
            self.dragging_tab.set(None);
            self.dragging_paths.set(false);
        }
        let split_file = match self.dragging_file.get() {
            Some(FileKind::Markdown | FileKind::Html) => true,
            Some(FileKind::Board) => {
                self.tab().board.is_some()
                    && self
                        .other_pane_tab()
                        .is_none_or(|other| other.board.is_some())
            }
            _ => false,
        };
        let split_tab = self
            .dragging_tab
            .get()
            .is_some_and(|id| id != self.tab().id || self.active_split().is_some());
        div()
            .relative()
            .size_full()
            .on_drag_move::<ExternalPaths>(cx.listener(|this, _, _, cx| {
                if !this.dragging_paths.replace(true) {
                    cx.notify();
                }
            }))
            .child(self.render_document_panes(window, cx))
            .when(split_file || split_tab, |el| el.child(self.drop_zone(cx)))
            .into_any_element()
    }

    fn render_document_panes(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let dragged = self.dragging_file.get();
        let attachment = self.dragging_paths.get()
            || dragged.is_some_and(|kind| !matches!(kind, FileKind::Markdown | FileKind::Html));
        let (Some((_, active_side)), Some(other)) = (self.active_split(), self.other_pane_tab())
        else {
            let tab = self.tab();
            return div()
                .relative()
                .size_full()
                .child(self.render_document(tab, Side::Left, window, cx))
                .when(
                    attachment && tab.board.is_none() && tab.html.is_none(),
                    |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .child(self.link_drop_zone(tab.id, cx)),
                        )
                    },
                )
                .into_any_element();
        };
        let stacked = active_side.stacked();
        let (first, second) = if active_side.first() {
            (self.tab(), other)
        } else {
            (other, self.tab())
        };
        let minimum = window.rem_size()
            * if stacked {
                SPLIT_PANE_MIN_HEIGHT_REMS
            } else {
                SPLIT_PANE_MIN_REMS
            };
        let border = cx.theme().border;
        let pane = |tab: &DocumentTab, side: Side, cx: &mut Context<Self>| {
            let focused = side == active_side;
            let board_target = dragged == Some(FileKind::Board)
                && tab.board.is_some()
                && (first.board.is_none() || second.board.is_none());
            div()
                .relative()
                .size_full()
                .min_w_0()
                .min_h_0()
                .when(side == Side::Bottom, |el| {
                    el.border_t_1().border_color(border)
                })
                .when(side == Side::Right, |this| {
                    this.border_l_1().border_color(border)
                })
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_none()
                        .h(gpui_kit::rems(crate::chrome::PANE_HEADER_REMS))
                        .pl_3()
                        .pr_1p5()
                        .gap_1()
                        .when(!focused, |el| {
                            el.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.focus_other_pane(window, cx)
                                }),
                            )
                        })
                        .when(focused, |el| el.font_weight(FontWeight::MEDIUM))
                        .border_b_1()
                        .border_color(border)
                        .text_size(crate::chrome::label_size())
                        .text_color(if focused {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child({
                            let name = tab.document.display_name();
                            let (stem, extension) = split_display_name(&name);
                            let muted = cx.theme().muted_foreground;
                            div()
                                .flex()
                                .min_w_0()
                                .child(div().min_w_0().truncate().child(stem))
                                .when_some(extension, |this, extension| {
                                    this.child(div().flex_none().text_color(muted).child(extension))
                                })
                        })
                        .when(tab.document.is_dirty(), |header| {
                            header.child(
                                div()
                                    .flex_none()
                                    .ml_1p5()
                                    .size_1p5()
                                    .rounded_full()
                                    .bg(cx.theme().primary),
                            )
                        })
                        .child(div().flex_1())
                        .child(self.document_close_button(tab, true, true, cx)),
                )
                .child(
                    div()
                        .when(!focused, |this| {
                            this.capture_any_mouse_down(
                                cx.listener(|this, _, window, cx| {
                                    this.focus_other_pane(window, cx)
                                }),
                            )
                        })
                        .flex_1()
                        .min_h_0()
                        .child(self.render_document(tab, side, window, cx)),
                )
                .when(board_target, |el| {
                    let tint = cx.theme().drop_target;
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .drag_over::<DraggedFile>(move |style, _, _, _| style.bg(tint))
                            .on_drop(cx.listener(move |this, file: &DraggedFile, window, cx| {
                                this.drop_file(file.path.clone(), side, window, cx);
                            })),
                    )
                })
                .when(
                    attachment && tab.board.is_none() && tab.html.is_none(),
                    |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .child(self.link_drop_zone(tab.id, cx)),
                        )
                    },
                )
        };
        let (group, start) = if stacked {
            (
                v_resizable("document-rows").with_state(&self.pane_rows),
                Side::Top,
            )
        } else {
            (
                h_resizable("document-panes").with_state(&self.pane_sizes),
                Side::Left,
            )
        };
        group
            .with_handle_appearance(quiet_resize_handle())
            .child(
                resizable_panel()
                    .size_range(minimum..Pixels::MAX)
                    .child(pane(first, start, cx)),
            )
            .child(
                resizable_panel()
                    .size_range(minimum..Pixels::MAX)
                    .child(pane(second, start.opposite(), cx)),
            )
            .into_any_element()
    }

    fn render_document(
        &self,
        tab: &DocumentTab,
        side: Side,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(view) = &tab.board {
            return view.clone().into_any_element();
        }
        let beside_other = self.other_pane_tab().is_some();
        let min_pane_width = window.rem_size()
            * if beside_other {
                SPLIT_PANE_MIN_REMS / 2.
            } else {
                SINGLE_PANE_MIN_COLUMN_REMS
            };
        let slot = usize::from(!side.first());
        let pane_style = || StyleRefinement::default().size_full();
        let editor = || {
            div()
                .size_full()
                .min_w_0()
                .child(tab.editor_pane.clone().cached(pane_style()))
        };
        let border = cx.theme().border;
        let preview = |divided: bool| {
            let content = if let Some(html) = &tab.html {
                html.clone().into_any_element()
            } else {
                MarkdownPreview::pane(&tab.preview, cx).into_any_element()
            };
            div()
                .size_full()
                .min_w_0()
                .when(divided, |this| this.border_l_1().border_color(border))
                .child(content)
        };
        match self.tab_layout(tab) {
            LayoutMode::Editor if !self.readable_line_length => editor().into_any_element(),
            LayoutMode::Editor => {
                let margin = |id: &'static str| {
                    let editor = tab.editor.clone();
                    div()
                        .id((id, slot))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .on_scroll_wheel(move |event, _, cx| scroll_editor(&editor, event, cx))
                };
                div()
                    .flex()
                    .size_full()
                    .child(margin("editor-leading"))
                    .child(
                        div()
                            .w(self.editor_measure(EDITOR_MEASURE_CHARS, &tab.editor, window, cx))
                            .min_w_0()
                            .h_full()
                            .child(editor()),
                    )
                    .child(margin("editor-trailing"))
                    .into_any_element()
            }
            LayoutMode::Preview => preview(false).into_any_element(),
            LayoutMode::Split => h_resizable(("split", slot))
                .with_state(if beside_other {
                    &self.pane_columns[slot]
                } else {
                    &self.split
                })
                .with_handle_appearance(quiet_resize_handle())
                .child(
                    resizable_panel()
                        .size_range(min_pane_width..Pixels::MAX)
                        .child(editor()),
                )
                .child(
                    resizable_panel()
                        .size_range(min_pane_width..Pixels::MAX)
                        .child(preview(true)),
                )
                .into_any_element(),
        }
    }

    fn render_sheet(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let title_bar_h = window.rem_size() * TITLE_BAR_REMS;
        let sliding_peak = if self.sidebar_sliding() {
            4. * self.sidebar_shown * (1. - self.sidebar_shown)
        } else {
            0.
        };
        let sheet = div()
            .flex()
            .flex_col()
            .size_full()
            .pt(title_bar_h)
            .bg(theme.background)
            .when(self.tabs.len() > self.splits.len() + 1, |sheet| {
                sheet.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(title_bar_h)
                        .bg(theme.tab_bar)
                        .border_b_1()
                        .border_color(crate::chrome::tab_outline(cx)),
                )
            })
            .when(self.sidebar_shown > 0., |this| {
                this.shadow(crate::chrome::plane_shadow(sliding_peak, cx))
            })
            .overflow_hidden();

        let sheet = if self.home_open {
            sheet.child(self.home.clone())
        } else {
            let panes = (!self.showing_diff()).then(|| self.render_documents(window, cx));
            let (header, panes, footer) = match panes {
                Some(panes)
                    if self.tab().board.is_some()
                        || (self.tab().html.is_some() && !self.layout().shows_editor()) =>
                {
                    (None, panes, div().into_any_element())
                }
                Some(panes) => (None, panes, self.render_sheet_footer(cx).into_any_element()),
                None => (
                    Some(self.render_diff_header(window, cx)),
                    self.render_diff_body(cx),
                    self.render_diff_footer(cx),
                ),
            };
            sheet
                .children(header)
                .child(div().flex_1().min_h_0().child(panes))
                .child(footer)
        };

        div().size_full().min_w_0().child(sheet).into_any_element()
    }

    fn render_sheet_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = self.tab().editor_pane.read(cx);
        let position = self
            .tab()
            .editor
            .read(cx)
            .text()
            .offset_to_position(pane.caret_offset(cx));
        let vim = pane.vim_status();
        let theme = cx.theme();

        StatusBar::new()
            .bg(gpui_kit::transparent_black())
            .border_t_0()
            .text_color(theme.muted_foreground)
            .h_6()
            .text_size(crate::chrome::status_size())
            .py_0()
            .px_4()
            .gap_4()
            .font_features(tabular_nums())
            .left(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .when_some(
                        vim.filter(|_| self.layout().shows_editor()),
                        |this, (mode, pending)| {
                            this.child(crate::vim::mode_indicator(mode, pending, cx))
                        },
                    )
                    .when(self.layout().shows_editor(), |this| {
                        this.child(format!(
                            "Ln {}, Col {}",
                            position.line + 1,
                            position.character + 1
                        ))
                    })
                    .when(self.is_loading(), |this| this.child("Opening…"))
                    .when(self.save_task.is_some(), |this| this.child("Saving…")),
            )
            .right(
                div()
                    .flex()
                    .items_center()
                    .child(self.word_count.clone())
                    .child(self.scroll_metrics.clone()),
            )
    }
}

struct WorkspaceSidebar {
    workspace: gpui_kit::WeakEntity<Workspace>,
}

impl Render for WorkspaceSidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.workspace
            .update(cx, |workspace, cx| {
                workspace.render_sidebar(window, cx).into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.outline.read(cx).is_shown() != self.outline_shown() {
            cx.defer_in(window, |this, window, cx| {
                this.sync_outline_shown(window, cx)
            });
        }
        let travel = !self.settings_open;
        let sidebar_active = self.sidebar_active();
        let spring = if sidebar_active {
            SIDEBAR_OPEN_SPRING
        } else {
            SIDEBAR_CLOSE_SPRING
        };
        self.sidebar_shown = motion::spring(
            "sidebar-shown",
            sidebar_target(sidebar_active),
            spring.with_travel(travel),
            window,
            cx,
        )
        .clamp(0., 1.);
        let content = if self.settings_open {
            let width = self.sidebar_width(window, cx);
            self.settings
                .update(cx, |settings, cx| settings.set_sidebar_width(width, cx));
            self.settings.clone().into_any_element()
        } else {
            div()
                .relative()
                .size_full()
                .child(self.render_panes(window, cx))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .occlude()
                        .child(self.render_title_bar(window, cx)),
                )
                .into_any_element()
        };
        let theme = cx.theme();
        let sunken_bg = crate::chrome::sunken_sidebar_bg(window, cx);
        div()
            .id("workspace")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                this.mouse_down = event.button == MouseButton::Left;
                this.clicked_placeholder = None;
            }))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.on_mouse_up(cx)))
            // EXTERNAL(gpui): mouse-up events released outside the window or into a native menu are not delivered, so key-down clears mouse_down.
            .capture_key_down(cx.listener(|this, _, _, _| this.mouse_down = false))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.slash_menu_shown(window, cx) {
                    cx.stop_propagation();
                    this.close_slash_menu(cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.slash_menu_shown(window, cx) {
                    cx.stop_propagation();
                    this.slash_menu.update(cx, |menu, cx| {
                        menu.move_selection(-1);
                        cx.notify();
                    });
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.slash_menu_shown(window, cx) {
                    cx.stop_propagation();
                    this.slash_menu.update(cx, |menu, cx| {
                        menu.move_selection(1);
                        cx.notify();
                    });
                }
            }))
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if this.slash_menu_shown(window, cx) {
                    cx.stop_propagation();
                    this.accept_slash_command(true, window, cx);
                } else if this.on_list_item(window, cx) {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(Indent), cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
                if this.on_list_item(window, cx) {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(Outdent), cx);
                }
            }))
            .capture_action(cx.listener(|this, enter: &Enter, window, cx| {
                if enter.shift || enter.secondary {
                    return;
                }
                if this.slash_menu_shown(window, cx) {
                    cx.stop_propagation();
                    this.accept_slash_command(false, window, cx);
                } else {
                    this.continue_list(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MarkdownBasics, window, cx| {
                this.open_guide(MARKDOWN_BASICS, window, cx);
            }))
            .on_action(cx.listener(|this, _: &UsingMoonlit, window, cx| {
                this.open_guide(USING_MOONLIT, window, cx);
            }))
            .on_action(cx.listener(Self::new_board))
            .on_action(cx.listener(Self::new_file))
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::reopen_closed_tab))
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                this.navigate(navigation::Direction::Back, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                this.navigate(navigation::Direction::Forward, window, cx)
            }))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::split_right))
            .on_action(cx.listener(Self::split_left))
            .on_action(cx.listener(|this, _: &FocusLeftPane, window, cx| {
                this.focus_pane(Side::Left, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusRightPane, window, cx| {
                this.focus_pane(Side::Right, window, cx)
            }))
            .on_action(cx.listener(Self::new_folder))
            .on_action(cx.listener(Self::copy_selected_entry))
            .on_action(cx.listener(Self::paste_entry))
            .on_action(cx.listener(Self::duplicate_selected_entry))
            .on_action(cx.listener(Self::copy_selected_entry_path))
            .on_action(cx.listener(Self::copy_selected_entry_link))
            .on_action(cx.listener(Self::reveal_selected_entry))
            .on_action(cx.listener(Self::view_selected_entry))
            .on_action(cx.listener(Self::rename_selected_entry))
            .on_action(cx.listener(Self::trash_selected_entry))
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::open_linked_file))
            .on_action(cx.listener(Self::open_folder))
            .on_action(cx.listener(Self::quick_open))
            .on_action(cx.listener(Self::switch_folder))
            .on_action(cx.listener(Self::refresh_folder))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::close_settings))
            .on_action(cx.listener(Self::check_for_updates))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_home))
            .on_action(cx.listener(Self::show_files))
            .on_action(cx.listener(Self::show_outline))
            .on_action(cx.listener(Self::show_changes))
            .on_action(cx.listener(Self::show_history))
            .on_action(cx.listener(Self::show_search))
            .on_action(cx.listener(Self::stage_all))
            .on_action(cx.listener(Self::unstage_all))
            .on_action(cx.listener(Self::commit))
            .on_action(cx.listener(Self::push))
            .on_action(cx.listener(Self::toggle_line_numbers))
            .on_action(cx.listener(Self::toggle_relative_line_numbers))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::reset_zoom))
            .on_action(cx.listener(|this, _: &ToggleBold, window, cx| {
                this.toggle_style(Style::Bold, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleItalic, window, cx| {
                this.toggle_style(Style::Italic, window, cx);
            }))
            .on_action(cx.listener(Self::fix_lint_issues))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::save_as))
            .on_action(cx.listener(|this, _: &ExportHtml, window, cx| {
                this.prompt_export(ExportFormat::Html, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExportPdf, window, cx| {
                this.prompt_export(ExportFormat::Pdf, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ExportDocx, window, cx| {
                this.prompt_export(ExportFormat::Docx, window, cx)
            }))
            .on_action(cx.listener(Self::show_editor))
            .on_action(cx.listener(Self::show_split))
            .on_action(cx.listener(Self::show_preview))
            .on_action(cx.listener(Self::toggle_theme))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.home_open {
                    if this.folder.is_some() || !this.has_blank_only_tab(cx) || this.showing_diff()
                    {
                        this.set_home_open(false, window, cx);
                    } else {
                        cx.propagate();
                    }
                } else if this.showing_diff() {
                    this.close_diff(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::quit))
            .relative()
            .size_full()
            .bg(sunken_bg)
            .text_color(theme.foreground)
            .child(content)
            .when(window.is_fullscreen(), |this| {
                this.children(fullscreen_corners())
            })
    }
}

// EXTERNAL(gpui): GPUI clips only to rectangles and caps border-radius at half the box size, so fullscreen rounded corners (where macOS draws the window square) are painted as 4r-wide border arcs positioned 1r outside each corner.
fn fullscreen_corners() -> [gpui_kit::Div; 4] {
    let radius = FULLSCREEN_CORNER_RADIUS;
    let corner = || {
        div()
            .absolute()
            .size(radius * 4.)
            .border_color(gpui_kit::black())
    };
    [
        corner()
            .top(-radius)
            .left(-radius)
            .border_t(radius)
            .border_l(radius)
            .rounded_tl(radius * 2.),
        corner()
            .top(-radius)
            .right(-radius)
            .border_t(radius)
            .border_r(radius)
            .rounded_tr(radius * 2.),
        corner()
            .bottom(-radius)
            .right(-radius)
            .border_b(radius)
            .border_r(radius)
            .rounded_br(radius * 2.),
        corner()
            .bottom(-radius)
            .left(-radius)
            .border_b(radius)
            .border_l(radius)
            .rounded_bl(radius * 2.),
    ]
}

fn sidebar_toggle(sidebar_visible: bool, cx: &Context<Workspace>) -> Button {
    let (icon, label) = if sidebar_visible {
        (IconName::PanelLeftClose, "Hide sidebar")
    } else {
        (IconName::PanelLeftOpen, "Show sidebar")
    };
    crate::chrome::icon_button("toggle-sidebar", icon, label, &ToggleSidebar, false, cx)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.toggle_sidebar(&ToggleSidebar, window, cx);
        }))
}

fn scroll_editor(
    editor: &Entity<EditorState>,
    event: &gpui_kit::ScrollWheelEvent,
    cx: &mut gpui_kit::App,
) {
    editor.update(cx, |editor, cx| {
        let Some(line_height) = editor.line_height() else {
            return;
        };
        let delta = event.delta.pixel_delta(line_height);
        let offset = editor.scroll_offset();
        editor.set_scroll_offset(gpui_kit::point(offset.x, offset.y + delta.y), cx);
    });
}

fn tree_guides(depth: usize, color: gpui_kit::Hsla) -> impl Iterator<Item = gpui_kit::Div> {
    (0..depth).map(move |_| {
        div()
            .flex_none()
            .w_4()
            .h(gpui_kit::rems(crate::chrome::SIDEBAR_ROW_HEIGHT_REMS))
            .pl_1p5()
            .child(div().w_px().h_full().bg(color))
    })
}

fn disclosure_slot() -> gpui_kit::Div {
    div()
        .flex_none()
        .w_3()
        .h_4()
        .flex()
        .items_center()
        .justify_center()
}

fn icon_slot() -> gpui_kit::Div {
    div()
        .flex_none()
        .size_4()
        .flex()
        .items_center()
        .justify_center()
}

fn sidebar_target(visible: bool) -> f32 {
    if visible { 1. } else { 0. }
}

fn sidebar_opacity(shown: f32) -> f32 {
    let t = ((shown - SIDEBAR_FADE_START) / (SIDEBAR_FADE_END - SIDEBAR_FADE_START)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn quiet_resize_handle() -> ResizeHandleRenderer {
    Rc::new(|handle, window, cx| {
        if handle.state() == ResizeHandleState::Idle {
            Some(div().into_any_element())
        } else {
            resize_handle_appearance()(handle, window, cx)
        }
    })
}

fn sidebar_empty_state(
    icon: impl Into<gpui_kit::component::Icon>,
    title: &'static str,
    description: &'static str,
) -> Empty {
    Empty::new()
        .flex_none()
        .justify_start()
        .px_4()
        .pt_10()
        .header(
            EmptyHeader::new()
                .media(
                    EmptyMedia::new()
                        .with_variant(EmptyMediaVariant::Icon)
                        .child(icon.into().small()),
                )
                .title(EmptyTitle::new().child(title))
                .description(EmptyDescription::new().child(description)),
        )
}

fn name_problem(directory: &Path, name: &str) -> Option<SharedString> {
    if let Some(error) = name_error(name, true) {
        return Some(error.into());
    }
    directory
        .join(name)
        .exists()
        .then(|| format!("“{name}” already exists here.").into())
}

fn rename_problem(path: &Path, name: &str, is_dir: bool) -> Option<SharedString> {
    if !is_dir && board::is_board(path) != board::is_board(Path::new(name)) {
        return Some("Keep the original drawing format.".into());
    }
    if let Some(error) = name_error(name, is_dir) {
        return Some(error.into());
    }
    is_taken(path, name).then(|| format!("“{name}” already exists here.").into())
}

fn split_extension(name: &str) -> (String, Option<String>) {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => {
            (stem.to_string(), Some(format!(".{extension}")))
        }
        _ => (name.to_string(), None),
    }
}

fn split_display_name(name: &str) -> (String, Option<String>) {
    match split_extension(name) {
        (stem, Some(_)) if is_markdown(Path::new(name)) => (stem, None),
        other => other,
    }
}

fn entry_directory(entry: &TreeEntry) -> PathBuf {
    let path = Path::new(entry.item().id.as_ref());
    if entry.is_folder() {
        path.to_path_buf()
    } else {
        path.parent().unwrap_or(path).to_path_buf()
    }
}

fn shows_entry(tab: &DocumentTab, path: &Path) -> bool {
    tab.document
        .path()
        .is_some_and(|file| file.starts_with(path))
}

fn copy_path(path: &Path, cx: &mut gpui_kit::App) {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
        path.to_string_lossy().into_owned(),
    ));
}

fn entry_menu_item(
    label: &'static str,
    action: impl gpui_kit::Action,
    workspace: &gpui_kit::WeakEntity<Workspace>,
    run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> PopupMenuItem {
    let workspace = workspace.clone();
    PopupMenuItem::new(label)
        .action(Box::new(action))
        .on_click(move |_, window, cx| {
            workspace.update(cx, |this, cx| run(this, window, cx)).ok();
        })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    static HOME: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    })
    .clone()
}

pub(crate) fn sentence(message: &str) -> String {
    let message = message.trim().trim_end_matches('.');
    let mut chars = message.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

pub(super) fn format_count(count: usize) -> String {
    let digits = count.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (ix, digit) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_counts_with_thousands_separators() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1,000");
        assert_eq!(format_count(1234567), "1,234,567");
    }
}
