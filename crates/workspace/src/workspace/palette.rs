use super::{
    ExportDocx, ExportHtml, ExportPdf, FixLintIssues, NewFile, NewTab, NoteTarget, OpenFolder,
    OpenSettings, QuickOpen, ReopenClosedTab, ShowChanges, ShowEditor, ShowOutline, ShowPreview,
    ShowSearch, ShowSplit, SwitchFolder, ToggleHome, ToggleSidebar, ToggleTheme, Workspace,
    file_name,
};
use crate::KEY_CONTEXT;
use crate::updater::CheckForUpdates;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::input::{Input, InputEvent, InputState, Rope};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, Theme, WindowExt as _};
use gpui_kit::{
    Action, AppContext as _, Context, Entity, EntityInputHandler as _, Focusable as _, FontWeight,
    HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    ScrollStrategy, SharedString, Styled as _, StyledText, Task, UniformListScrollHandle,
    WeakEntity, Window, div, prelude::FluentBuilder as _, uniform_list,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

gpui_kit::actions!(palette, [Choose, Previous, Next, OpenBeside]);

#[derive(Clone)]
enum CommandIcon {
    Component(IconName),
    Asset(AssetIcon),
}

impl CommandIcon {
    fn into_icon(self) -> Icon {
        match self {
            Self::Component(name) => Icon::new(name),
            Self::Asset(name) => Icon::new(name),
        }
    }
}

#[derive(Clone)]
enum Target {
    File(PathBuf),
    Command(fn() -> Box<dyn Action>, CommandIcon),
    Heading(usize, u8),
}

pub(super) struct Entry {
    name: SharedString,
    detail: SharedString,
    key: String,
    target: Target,
}

impl Entry {
    fn file(path: PathBuf, root: &Path) -> Self {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let name = file_name(&path);
        let detail = relative
            .parent()
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .into_owned();
        Self {
            key: relative.to_string_lossy().to_lowercase(),
            name: name.into(),
            detail: detail.into(),
            target: Target::File(path),
        }
    }
}

pub(super) fn index_files(root: &Path, paths: Vec<PathBuf>) -> Arc<Vec<Entry>> {
    Arc::new(paths.into_iter().map(|p| Entry::file(p, root)).collect())
}

fn commands(is_dark: bool) -> Vec<Entry> {
    let command = |name: &'static str,
                   alias: &'static str,
                   icon: CommandIcon,
                   action: fn() -> Box<dyn Action>| Entry {
        name: name.into(),
        detail: "".into(),
        key: format!("{} {alias}", name.to_lowercase()),
        target: Target::Command(action, icon),
    };
    let toggle_theme = if is_dark {
        command(
            "Switch to Light Mode",
            "toggle dark theme appearance 切换 浅色 深色 暗黑 明亮 主题 外观",
            CommandIcon::Asset(AssetIcon::Palette),
            || Box::new(ToggleTheme),
        )
    } else {
        command(
            "Switch to Dark Mode",
            "toggle light theme appearance 切换 浅色 深色 暗黑 明亮 主题 外观",
            CommandIcon::Asset(AssetIcon::Palette),
            || Box::new(ToggleTheme),
        )
    };
    vec![
        command(
            "New Tab",
            "新建标签",
            CommandIcon::Component(IconName::Plus),
            || Box::new(NewTab),
        ),
        command(
            "Reopen Closed Tab",
            "恢复关闭的标签 重新打开",
            CommandIcon::Asset(AssetIcon::Undo2),
            || Box::new(ReopenClosedTab),
        ),
        command(
            "Go Back",
            "navigation history 后退 返回",
            CommandIcon::Component(IconName::ChevronLeft),
            || Box::new(super::GoBack),
        ),
        command(
            "Go Forward",
            "navigation history 前进",
            CommandIcon::Component(IconName::ChevronRight),
            || Box::new(super::GoForward),
        ),
        command(
            "New File",
            "新建文件",
            CommandIcon::Asset(AssetIcon::FilePlus),
            || Box::new(NewFile),
        ),
        command(
            "New Drawing",
            "new whiteboard excalidraw 新建绘图 新建画板 新建白板",
            CommandIcon::Asset(AssetIcon::Shapes),
            || Box::new(super::NewBoard),
        ),
        command(
            "Home",
            "folders library 首页 主页 文件夹",
            CommandIcon::Asset(AssetIcon::House),
            || Box::new(ToggleHome),
        ),
        command(
            "Open Folder…",
            "打开文件夹",
            CommandIcon::Component(IconName::FolderOpen),
            || Box::new(OpenFolder),
        ),
        command(
            "Switch Folder…",
            "切换文件夹",
            CommandIcon::Component(IconName::Folder),
            || Box::new(SwitchFolder),
        ),
        command(
            "Search in Folder",
            "搜索",
            CommandIcon::Component(IconName::Search),
            || Box::new(ShowSearch),
        ),
        command(
            "Show Outline",
            "目录 大纲",
            CommandIcon::Asset(AssetIcon::TableOfContents),
            || Box::new(ShowOutline),
        ),
        command(
            "Editor",
            "编辑",
            CommandIcon::Asset(AssetIcon::PenLine),
            || Box::new(ShowEditor),
        ),
        command(
            "Split View",
            "分栏",
            CommandIcon::Asset(AssetIcon::Columns2),
            || Box::new(ShowSplit),
        ),
        command(
            "Preview",
            "预览",
            CommandIcon::Asset(AssetIcon::BookOpen),
            || Box::new(ShowPreview),
        ),
        command(
            "Toggle Sidebar",
            "侧边栏",
            CommandIcon::Component(IconName::PanelLeftOpen),
            || Box::new(ToggleSidebar),
        ),
        toggle_theme,
        command(
            "Fix Lint Issues",
            "format 格式化",
            CommandIcon::Component(IconName::Check),
            || Box::new(FixLintIssues),
        ),
        command(
            "Export PDF…",
            "导出",
            CommandIcon::Component(IconName::ExternalLink),
            || Box::new(ExportPdf),
        ),
        command(
            "Export HTML…",
            "导出",
            CommandIcon::Component(IconName::ExternalLink),
            || Box::new(ExportHtml),
        ),
        command(
            "Export Word…",
            "docx 导出",
            CommandIcon::Component(IconName::ExternalLink),
            || Box::new(ExportDocx),
        ),
        command(
            "Show Changes",
            "git 更改",
            CommandIcon::Asset(AssetIcon::GitBranch),
            || Box::new(ShowChanges),
        ),
        command(
            "Check for Updates…",
            "software update updates version 更新 检查更新 软件更新",
            CommandIcon::Asset(AssetIcon::RefreshCw),
            || Box::new(CheckForUpdates),
        ),
        command(
            "Settings…",
            "设置",
            CommandIcon::Component(IconName::Settings),
            || Box::new(OpenSettings),
        ),
    ]
}

fn subsequence(text: &str, query: &str) -> bool {
    if query.len() > text.len() {
        return false;
    }
    if query.is_ascii() {
        let mut rest = text.as_bytes();
        for byte in query.bytes() {
            let Some(at) = memchr::memchr(byte, rest) else {
                return false;
            };
            rest = &rest[at + 1..];
        }
        return true;
    }
    let mut chars = text.chars();
    query.chars().all(|ch| chars.any(|c| c == ch))
}

fn score(entry: &Entry, query: &str) -> Option<u8> {
    let key = &entry.key;
    let name = if matches!(entry.target, Target::File(_)) {
        key.rsplit('/').next().unwrap_or(key)
    } else {
        key
    };
    if name == query {
        Some(0)
    } else if name.starts_with(query) {
        Some(1)
    } else if subsequence(name, query) {
        Some(if name.contains(query) { 2 } else { 3 })
    } else if name != key && subsequence(key, query) {
        Some(4)
    } else {
        None
    }
}

fn search(entries: &[Entry], query: &str, recent: &HashMap<PathBuf, usize>) -> Vec<usize> {
    let Some(&last) = query.as_bytes().last() else {
        return (0..entries.len()).collect();
    };
    let mut ranked = Vec::new();
    for (ix, entry) in entries.iter().enumerate() {
        if memchr::memchr(last, entry.key.as_bytes()).is_none() {
            continue;
        }
        if let Some(rank) = score(entry, query) {
            let recency = match &entry.target {
                Target::File(path) => recent.get(path).copied().unwrap_or(usize::MAX),
                _ => 0,
            };
            ranked.push((rank, recency, ix));
        }
    }
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, _, ix)| ix).collect()
}

struct Palette {
    workspace: WeakEntity<Workspace>,
    input: Entity<InputState>,
    files: Arc<Vec<Entry>>,
    recent: Arc<HashMap<PathBuf, usize>>,
    initial: Arc<Vec<Entry>>,
    is_dark: bool,
    commands: Arc<Vec<Entry>>,
    document: (u64, u64),
    source: Rope,
    outline: Option<Arc<markdown::Outline>>,
    position: usize,
    headings: Arc<OnceLock<Arc<Vec<Entry>>>>,
    entries: Arc<Vec<Entry>>,
    results: Rc<Vec<usize>>,
    query: String,
    selected: usize,
    scroll: UniformListScrollHandle,
    task: Option<Task<()>>,
    pending_step: isize,
    pending_open: Option<bool>,
}

impl Workspace {
    pub(super) fn quick_open(
        &mut self,
        _: &QuickOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) || self.is_busy() || self.folder_task.is_some() {
            return;
        }
        self.close_slash_menu(cx);
        let workspace = cx.weak_entity();
        let root = self.folder.as_deref().unwrap_or(Path::new(""));
        let mut recent = self.recent_files.clone();
        let mut known: HashSet<_> = recent.iter().cloned().collect();
        for tab in &self.tabs {
            if let Some(path) = tab.document.path()
                && known.insert(path.to_owned())
            {
                recent.push(path.to_owned());
            }
        }
        if recent.len() > 1 && recent.first().map(PathBuf::as_path) == self.tab().document.path() {
            recent.rotate_left(1);
        }
        let initial = index_files(root, recent.clone());
        let recent = Arc::new(
            recent
                .into_iter()
                .enumerate()
                .map(|(i, p)| (p, i))
                .collect(),
        );
        let files = if self.folder.is_some() {
            self.quick_files.clone()
        } else {
            initial.clone()
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search files, > commands, # headings")
        });
        let palette = cx.new(|cx| {
            cx.subscribe_in(
                &input,
                window,
                |this: &mut Palette, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.filter(window, cx);
                    }
                },
            )
            .detach();
            cx.observe_global_in::<Theme>(window, |this: &mut Palette, window, cx| {
                let is_dark = cx.theme().is_dark();
                if is_dark == this.is_dark {
                    return;
                }
                this.is_dark = is_dark;
                this.commands = Arc::new(commands(is_dark));
                if this.input.read(cx).value().trim_start().starts_with('>') {
                    this.filter(window, cx);
                }
            })
            .detach();
            let is_dark = cx.theme().is_dark();
            let mut palette = Palette {
                workspace,
                input: input.clone(),
                files,
                recent,
                initial,
                is_dark,
                commands: Arc::new(commands(is_dark)),
                document: (self.tab().id, self.tab().text_version),
                source: self.tab().editor.read(cx).text().clone(),
                outline: self.outline.read(cx).current(),
                position: self.outline_position(cx).unwrap_or_default(),
                headings: Arc::default(),
                entries: Arc::default(),
                results: Rc::default(),
                query: String::new(),
                selected: 0,
                scroll: UniformListScrollHandle::new(),
                task: None,
                pending_step: 0,
                pending_open: None,
            };
            palette.filter(window, cx);
            palette
        });
        window.open_dialog(cx, move |dialog, window, cx| {
            let palette = palette.clone();
            crate::chrome::style_dialog(dialog, cx)
                .close_button(false)
                .p_0()
                .w(window.rem_size() * 36.)
                .content(move |content, _, _| content.child(palette.clone()))
        });
        input.update(cx, |field, cx| field.focus(window, cx));
    }
}

impl Palette {
    fn filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.task = None;
        self.pending_open = None;
        self.pending_step = 0;
        let value = self.input.read(cx).value();
        let raw = value.trim_start();
        let cached = self.headings.get();
        let (items, term) = if let Some(q) = raw.strip_prefix('>') {
            (self.commands.clone(), q)
        } else if let Some(q) = raw.strip_prefix('#') {
            (cached.cloned().unwrap_or_default(), q)
        } else if raw.is_empty() && !self.initial.is_empty() {
            (self.initial.clone(), raw)
        } else {
            (self.files.clone(), raw)
        };
        self.query = term.trim().to_lowercase();
        self.entries = items.clone();
        self.results = Rc::default();
        self.selected = 0;
        cx.notify();
        let parse = raw.starts_with('#') && cached.is_none();
        if !parse && (items.len() < 256 || self.query.is_empty()) {
            let results = search(&items, &self.query, &self.recent);
            self.apply(results, cx);
            return;
        }
        let headings = self.headings.clone();
        let source = self.source.clone();
        let outline = self.outline.clone();
        let recent = self.recent.clone();
        let query = self.query.clone();
        let job = cx.background_spawn(async move {
            let items = if parse {
                headings
                    .get_or_init(|| {
                        let outline = outline.unwrap_or_else(|| {
                            Arc::new(markdown::Outline::parse(&source.to_string()))
                        });
                        Arc::new(
                            outline
                                .headings()
                                .iter()
                                .map(|h| Entry {
                                    name: h.text().clone().into(),
                                    detail: "".into(),
                                    key: h.text().to_lowercase(),
                                    target: Target::Heading(h.source_range().start, h.level()),
                                })
                                .collect(),
                        )
                    })
                    .clone()
            } else {
                items
            };
            let results = search(&items, &query, &recent);
            (items, results)
        });
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (items, results) = job.await;
            this.update_in(cx, |this, window, cx| {
                this.task = None;
                this.entries = items;
                this.apply(results, cx);
                if let Some(beside) = this.pending_open.take()
                    && this.input.read(cx).focus_handle(cx).is_focused(window)
                {
                    this.confirm(beside, window, cx);
                }
            })
            .ok();
        }));
    }

    fn apply(&mut self, results: Vec<usize>, cx: &mut Context<Self>) {
        if self.query.is_empty() && self.input.read(cx).value().trim() == "#" {
            self.selected = results.partition_point(|&i| {
                matches!(self.entries[i].target, Target::Heading(offset, _) if offset <= self.position)
            }).saturating_sub(1);
        }
        if !results.is_empty() {
            self.selected = (self.selected as isize + self.pending_step)
                .rem_euclid(results.len() as isize) as usize;
        }
        self.results = Rc::new(results);
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.task.is_some() {
            self.pending_step += delta;
            return;
        }
        if self.results.is_empty() {
            return;
        }
        self.selected =
            (self.selected as isize + delta).rem_euclid(self.results.len() as isize) as usize;
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn confirm(&mut self, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.update(cx, |input, cx| {
            input.marked_text_range(window, cx).is_some()
        }) {
            return;
        }
        if self.task.is_some() {
            self.pending_open = Some(beside);
            return;
        }
        let Some(&ix) = self.results.get(self.selected) else {
            return;
        };
        let target = self.entries[ix].target.clone();
        window.close_dialog(cx);
        if let Target::Command(action, _) = target {
            window.dispatch_action(action(), cx);
            return;
        }
        self.workspace
            .update(cx, |ws, cx| match target {
                Target::File(path) => {
                    let target = if beside {
                        NoteTarget::Beside
                    } else {
                        NoteTarget::Tab
                    };
                    ws.open_note(path, target, window, cx);
                }
                Target::Heading(offset, _)
                    if self.document == (ws.tab().id, ws.tab().text_version) =>
                {
                    ws.go_to_source_offset(offset, window, cx)
                }
                _ => {}
            })
            .ok();
    }
}

fn highlighted(text: SharedString, query: &str, accent: gpui_kit::Hsla) -> StyledText {
    let mut ranges = Vec::new();
    let mut chars = text.char_indices();
    for expected in query.chars() {
        let Some((i, ch)) = chars.find(|(_, ch)| ch.to_lowercase().next() == Some(expected)) else {
            return StyledText::new(text);
        };
        ranges.push((
            i..i + ch.len_utf8(),
            HighlightStyle {
                color: Some(accent),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        ));
    }
    StyledText::new(text).with_highlights(ranges)
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let muted_bg = theme.muted;
        let primary = theme.primary;
        let border = theme.border;
        let radius = theme.radius;
        let badge_radius = crate::chrome::badge_radius(window, cx);
        let value = self.input.read(cx).value();
        let raw = value.trim_start();
        let in_commands = raw.starts_with('>');
        let in_headings = raw.starts_with('#');
        let mode = if in_commands {
            "Commands"
        } else if in_headings {
            "Headings"
        } else if raw.is_empty() && !self.initial.is_empty() {
            "Recent"
        } else {
            "Files"
        };
        let count = self.results.len();
        let rows = self.results.clone();
        let entries = self.entries.clone();
        let query = self.query.clone();
        let selected = self.selected;
        let palette = cx.weak_entity();
        let list = uniform_list("quick-results", count, move |range, window, cx| {
            range
                .map(|row| {
                    let item = &entries[rows[row]];
                    let palette = palette.clone();
                    let is_selected = row == selected;
                    let icon = match &item.target {
                        Target::File(path) => div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_5()
                            .flex_none()
                            .child(gpui_kit::img(crate::file_icons::for_path(path)).size_4()),
                        Target::Command(_, icon) => div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_5()
                            .flex_none()
                            .text_color(if is_selected {
                                cx.theme().foreground
                            } else {
                                muted
                            })
                            .child(icon.clone().into_icon().small()),
                        Target::Heading(_, level) => div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_6()
                            .h_5()
                            .flex_none()
                            .rounded(badge_radius)
                            .bg(muted_bg)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(muted)
                            .child(format!("H{level}")),
                    };
                    let shortcut = if let Target::Command(action, _) = &item.target {
                        Kbd::binding_for_action(action().as_ref(), Some(KEY_CONTEXT), window)
                            .map(|kbd| crate::chrome::picker_kbd(kbd, cx))
                    } else {
                        None
                    };
                    let result = ListItem::new(("quick-result", row))
                        .h_9()
                        .px_2p5()
                        .py_0()
                        .rounded(radius)
                        .selected(is_selected)
                        .accessibility_label(item.name.clone())
                        .on_click(move |_, window, cx| {
                            palette
                                .update(cx, |this, cx| {
                                    this.selected = row;
                                    this.confirm(false, window, cx)
                                })
                                .ok();
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .w_full()
                                .min_w_0()
                                .child(icon)
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .when(is_selected, |this| {
                                            this.font_weight(FontWeight::MEDIUM)
                                        })
                                        .child(highlighted(item.name.clone(), &query, primary)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(muted)
                                        .overflow_hidden()
                                        .text_ellipsis_start()
                                        .child(highlighted(item.detail.clone(), &query, primary)),
                                )
                                .children(shortcut),
                        );
                    div().px_2().child(result).into_any_element()
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .h(window.rem_size() * 2.25 * count.min(8) as f32);
        let empty = if self.task.is_some() {
            "Searching…"
        } else if in_headings {
            "No matching headings"
        } else if in_commands {
            "No matching commands"
        } else if self.files.is_empty() {
            "Open a folder to search files"
        } else {
            "No matching files"
        };
        let empty_hint = if self.task.is_none() && !in_commands && !in_headings {
            Some("Type > for commands or # for headings.")
        } else {
            None
        };
        let count_label = match (mode, count) {
            ("Commands", 1) => "1 command".to_string(),
            ("Commands", n) => format!("{n} commands"),
            ("Headings", 1) => "1 heading".to_string(),
            ("Headings", n) => format!("{n} headings"),
            ("Recent", 1) => "1 recent file".to_string(),
            ("Recent", n) => format!("{n} recent"),
            (_, 1) => "1 file".to_string(),
            (_, n) => format!("{n} files"),
        };
        let mode_badge = div()
            .flex_none()
            .px_2()
            .py_0p5()
            .rounded(badge_radius)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .map(|pill| {
                if in_commands || in_headings {
                    pill.bg(primary.opacity(if theme.is_dark() { 0.18 } else { 0.11 }))
                        .text_color(primary)
                } else {
                    pill.bg(muted_bg).text_color(muted)
                }
            })
            .child(mode);
        let hints = if in_commands {
            vec![crate::chrome::picker_shortcut_hint("enter", "Run", cx)]
        } else if in_headings {
            vec![crate::chrome::picker_shortcut_hint("enter", "Jump", cx)]
        } else {
            vec![
                crate::chrome::picker_shortcut_hint("enter", "Open", cx),
                crate::chrome::picker_shortcut_hint("secondary-enter", "Open beside", cx),
            ]
        };
        div()
            .key_context("QuickOpen")
            .flex()
            .flex_col()
            .w_full()
            .text_size(crate::chrome::label_size())
            .on_action(cx.listener(|this, _: &Choose, window, cx| this.confirm(false, window, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.step(1, cx)))
            .on_action(
                cx.listener(|this, _: &OpenBeside, window, cx| this.confirm(true, window, cx)),
            )
            .child(
                div()
                    .h_12()
                    .px_3p5()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::Search).small().text_color(muted))
                    .child(
                        Input::new(&self.input)
                            .appearance(false)
                            .flex_1()
                            .min_w_0()
                            .aria_label("Quick Open"),
                    )
                    .child(mode_badge),
            )
            .child(
                div()
                    .py_2()
                    .when(count > 0, |this| this.child(list))
                    .when(count == 0, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_1()
                                .py_6()
                                .text_center()
                                .child(
                                    Icon::new(
                                        if self.files.is_empty() && !in_commands && !in_headings {
                                            IconName::FolderOpen
                                        } else {
                                            IconName::Search
                                        },
                                    )
                                    .small()
                                    .text_color(muted.opacity(0.7)),
                                )
                                .child(div().text_color(theme.foreground).child(empty))
                                .when_some(empty_hint, |this, hint| {
                                    this.child(div().text_xs().text_color(muted).child(hint))
                                }),
                        )
                    }),
            )
            .when(count > 0, |this| {
                this.child(
                    crate::chrome::picker_footer(cx)
                        .justify_between()
                        .child(
                            div()
                                .font_features(super::tabular_nums())
                                .child(count_label),
                        )
                        .child(div().flex().items_center().gap_3().children(hints)),
                )
            })
    }
}
