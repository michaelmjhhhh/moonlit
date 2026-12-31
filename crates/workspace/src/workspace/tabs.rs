use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::{Tab, Tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::EditorState;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, Sizable as _};
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, PathBuilder, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, canvas, div, fill,
    point, prelude::FluentBuilder as _, px, relative,
};
use markdown_preview::{MarkdownPreview, MarkdownPreviewEvent};

use super::panes::{DragLabel, DraggedTab};
use super::{
    CloseTab, NewTab, NoteTarget, ReopenClosedTab, Workspace, copy_path, file_name, home_dir,
    split_display_name,
};
use crate::document_file::DocumentFile;
use crate::editor_pane::{EditorPane, PasteHandler, VimChanged};
use crate::slash_commands::SlashMenu;
use crate::typography::Typography;

const MAX_CLOSED_TABS: usize = 20;

#[derive(Default)]
pub(super) struct ClosedTabs {
    paths: Vec<PathBuf>,
}

impl ClosedTabs {
    pub(super) fn push(&mut self, path: PathBuf) {
        self.paths.retain(|existing| existing != &path);
        self.paths.push(path);
        if self.paths.len() > MAX_CLOSED_TABS {
            let overflow = self.paths.len() - MAX_CLOSED_TABS;
            self.paths.drain(..overflow);
        }
    }

    pub(super) fn pop_next(&mut self, mut accept: impl FnMut(&Path) -> bool) -> Option<PathBuf> {
        while let Some(path) = self.paths.pop() {
            if accept(&path) {
                return Some(path);
            }
        }
        None
    }

    pub(super) fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

pub(super) struct DocumentTab {
    pub(super) id: u64,
    pub(super) document: DocumentFile,
    pub(super) board: Option<Entity<super::drawing::BoardView>>,
    pub(super) html: Option<Entity<super::html::HtmlView>>,
    pub(super) html_focus: Option<Subscription>,
    pub(super) html_layout: super::LayoutMode,
    pub(super) editor: Entity<EditorState>,
    pub(super) editor_pane: Entity<EditorPane>,
    pub(super) preview: Entity<MarkdownPreview>,
    pub(super) revealed_cursor: Option<usize>,
    pub(super) text_version: u64,
    pub(super) linted_version: Option<u64>,
    pub(super) lint_task: Option<Task<()>>,
    pub(super) noticed_change: Option<crate::document_file::DiskStamp>,
    pub(super) take_in: Option<Task<()>>,
    pub(super) external_edit: Option<usize>,
    _subscriptions: [Subscription; 8],
}

impl DocumentTab {
    pub(super) fn new(
        id: u64,
        line_numbers: bool,
        readable_line_length: bool,
        slash_menu: &Entity<SlashMenu>,
        typography: &Entity<Typography>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language("markdown")
                .line_number(line_numbers)
                .indent_guides(false)
                .searchable(false)
                .placeholder("Start writing…");
            editor.set_highlighter_factory(crate::highlighter::factory(), cx);
            editor
        });
        let preview = cx.new(MarkdownPreview::new);
        let state = typography.read(cx);
        let (font, scale) = (state.preview_font(cx), state.preview_size(cx) / 16.);
        preview.update(cx, |preview, cx| {
            preview.set_typography(font, scale, cx);
            preview.set_readable_line_length(readable_line_length, cx);
        });
        let on_paste: PasteHandler = {
            let workspace = cx.weak_entity();
            Rc::new(move |item, window, cx| {
                workspace
                    .update(cx, |this, cx| this.paste_into_note(id, item, window, cx))
                    .unwrap_or(false)
            })
        };
        let editor_pane = cx.new(|cx| {
            EditorPane::new(
                editor.clone(),
                preview.clone(),
                typography.clone(),
                slash_menu.clone(),
                on_paste,
                window,
                cx,
            )
        });
        let vim = crate::settings_file::vim_mode(cx);
        editor_pane.update(cx, |pane, cx| pane.set_vim(vim, window, cx));
        let editor_focus = editor.read(cx).focus_handle(cx);
        let preview_focus = preview.read(cx).focus_handle(cx);
        let subscriptions = [
            cx.subscribe_in(&editor, window, Workspace::on_editor_event),
            cx.observe_in(&editor, window, Workspace::on_editor_notified),
            cx.on_focus_in(&editor_focus, window, move |this, window, cx| {
                this.on_pane_focused(id, window, cx)
            }),
            cx.on_focus_in(&preview_focus, window, move |this, window, cx| {
                this.on_pane_focused(id, window, cx)
            }),
            cx.on_blur(&editor_focus, window, |this, _, cx| {
                this.close_slash_menu(cx)
            }),
            cx.subscribe(&editor_pane, move |this, _, _: &VimChanged, cx| {
                if let Some(tab) = this.tabs.iter().find(|tab| tab.id == id) {
                    this.sync_tab_relative_line_numbers(tab, cx);
                }
                cx.notify();
            }),
            cx.subscribe(
                &editor_pane,
                move |this, _, _: &crate::editor_pane::EditorLayoutChanged, cx| {
                    if this.tab().id == id {
                        this.sync_outline_position(cx);
                    }
                },
            ),
            cx.subscribe_in(
                &preview,
                window,
                move |this, preview, event: &MarkdownPreviewEvent, window, cx| match event {
                    MarkdownPreviewEvent::DocumentChanged => {
                        if this.tab().id == id {
                            let preview_ref = preview.read(cx);
                            let outline = preview_ref.document().outline().clone();
                            let still_parsing = preview_ref.is_parsing();
                            this.outline.update(cx, |view, cx| {
                                view.apply_from_preview(outline, false, still_parsing, cx)
                            });
                            this.sync_outline_position(cx);
                        }
                    }
                    MarkdownPreviewEvent::Scrolled => {
                        if this.tab().id == id {
                            this.sync_outline_position(cx);
                        }
                    }
                    MarkdownPreviewEvent::ToggleTask { marker, checked } => {
                        this.toggle_task(id, marker.clone(), *checked, window, cx);
                    }
                },
            ),
        ];
        Self {
            id,
            document: DocumentFile::default(),
            board: None,
            html: None,
            html_focus: None,
            html_layout: super::LayoutMode::Preview,
            editor,
            editor_pane,
            preview,
            revealed_cursor: None,
            text_version: 0,
            linted_version: None,
            lint_task: None,
            noticed_change: None,
            take_in: None,
            external_edit: None,
            _subscriptions: subscriptions,
        }
    }
}

impl Workspace {
    pub(super) fn tab(&self) -> &DocumentTab {
        &self.tabs[self.active_tab]
    }

    pub(super) fn tab_mut(&mut self) -> &mut DocumentTab {
        &mut self.tabs[self.active_tab]
    }

    pub(super) fn toggle_task(
        &mut self,
        tab_id: u64,
        marker: std::ops::Range<usize>,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_loading() {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        if tab.preview.read(cx).is_parsing() {
            return;
        }
        let editor = tab.editor.clone();
        editor.update(cx, |editor, cx| {
            let text = editor.text();
            if marker.start > marker.end
                || marker.end > text.len()
                || !text.is_char_boundary(marker.start)
                || !text.is_char_boundary(marker.end)
            {
                return;
            }
            let current = text.slice(marker.clone()).to_string();
            let replacement = match (checked, current.as_str()) {
                (true, "[x]" | "[X]") => "[ ]",
                (false, "[ ]") => "[x]",
                _ => return,
            };
            let selection = editor.selected_range();
            let scroll = editor.scroll_offset();
            editor.set_selected_range(marker, cx);
            editor.replace(replacement, window, cx);
            editor.set_selected_range(selection, cx);
            // EXTERNAL(gpui-kit): set_selected_range and replace scroll the editor to the edited range; restore the prior scroll offset.
            editor.set_scroll_offset(scroll, cx);
        });
    }

    pub(super) fn tab_index_of_editor(&self, editor: &Entity<EditorState>) -> Option<usize> {
        self.tabs.iter().position(|tab| &tab.editor == editor)
    }

    pub(super) fn tab_index_of_path(&self, path: &Path) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.document.path() == Some(path))
    }

    pub fn has_open_file(&self, path: &Path) -> bool {
        self.tab_index_of_path(path).is_some()
    }

    pub fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        if self.home_open && self.has_blank_only_tab(cx) {
            self.set_settings_open(false, window, cx);
            self.set_home_open(false, window, cx);
            return;
        }
        let ix = self.push_tab(window, cx);
        self.activate_tab(ix, window, cx);
        self.set_settings_open(false, window, cx);
        self.set_home_open(false, window, cx);
    }

    pub(super) fn push_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        self.next_tab_id += 1;
        let tab = DocumentTab::new(
            self.next_tab_id,
            self.line_numbers,
            self.readable_line_length,
            &self.slash_menu,
            &self.typography,
            window,
            cx,
        );
        self.sync_tab_relative_line_numbers(&tab, cx);
        self.tabs.push(tab);
        self.tabs.len() - 1
    }

    pub fn activate_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() || self.is_busy() {
            return;
        }
        if ix == self.active_tab {
            if self.home_open {
                self.set_home_open(false, window, cx);
            }
            return;
        }
        let same_pair = !self.home_open
            && !self.settings_open
            && !self.showing_diff()
            && self
                .other_pane_tab()
                .is_some_and(|tab| tab.id == self.tabs[ix].id);
        self.close_home_quietly(window, cx);
        self.active_tab = ix;
        self.refresh_active_tab(same_pair, window, cx);
    }

    pub(super) fn tab_entries(&self) -> Vec<Vec<usize>> {
        let mut entries: Vec<Vec<usize>> = Vec::new();
        for (ix, tab) in self.tabs.iter().enumerate() {
            let joins_previous = ix > 0
                && self
                    .splits
                    .iter()
                    .any(|split| split.second == tab.id && split.first == self.tabs[ix - 1].id);
            match entries.last_mut() {
                Some(entry) if joins_previous => entry.push(ix),
                _ => entries.push(vec![ix]),
            }
        }
        entries
    }

    fn activate_entry(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        let id = match self.split_index_of(id) {
            Some(ix) => self.splits[ix].id(self.splits[ix].focused),
            None => id,
        };
        if let Some(ix) = self.tabs.iter().position(|tab| tab.id == id) {
            self.activate_tab(ix, window, cx);
        }
    }

    fn step_entry(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.tab_entries();
        let count = entries.len() as isize;
        let current = entries
            .iter()
            .position(|entry| entry.contains(&self.active_tab))
            .unwrap_or_default() as isize;
        let next = &entries[(current + step).rem_euclid(count) as usize];
        self.activate_entry(self.tabs[next[0]].id, window, cx);
    }

    pub(super) fn return_to_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        self.activate_tab(ix, window, cx);
        self.active_tab == ix
    }

    pub(super) fn show_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_active_tab(false, window, cx);
    }

    fn refresh_active_tab(&mut self, same_pair: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_restore_pending = false;
        self.close_slash_menu(cx);
        let tab = self.tab();
        let (id, editor, editor_pane, preview) = (
            tab.id,
            tab.editor.clone(),
            tab.editor_pane.clone(),
            tab.preview.clone(),
        );
        if let Some(ix) = self.split_index_of(id)
            && let Some(side) = self.splits[ix].side_of(id)
        {
            self.splits[ix].focused = side;
        }
        if !same_pair {
            self.sync_previews(cx);
        }
        let source = editor.read(cx).text().clone();
        self.word_count
            .update(cx, |count, cx| count.set_source(source, cx));
        self.update_outline(true, cx);
        self.sync_outline_position(cx);
        self.count_selection(cx);
        let layout = self.layout();
        self.scroll_metrics.update(cx, |metrics, cx| {
            metrics.set_layout(layout, cx);
            metrics.set_panes(editor, editor_pane, preview, cx);
        });
        if !same_pair
            && let Some(entry) = self
                .tab_entries()
                .iter()
                .position(|entry| entry.contains(&self.active_tab))
        {
            self.tab_scroll.scroll_to_item(entry);
        }
        self.record_visit();
        self.remember_session(cx);
        self.sync_tree_selection(cx);
        self.update_window_title(window);
        self.focus_content(window, cx);
        self.lint_visible_tabs(cx);
        cx.notify();
    }

    pub(super) fn next_tab(
        &mut self,
        _: &super::NextTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_entry(1, window, cx);
    }

    pub(super) fn previous_tab(
        &mut self,
        _: &super::PreviousTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_entry(-1, window, cx);
    }

    pub(super) fn reopen_closed_tab(
        &mut self,
        _: &ReopenClosedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let open_paths: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|tab| tab.document.path().map(Path::to_path_buf))
            .collect();
        let next = self
            .closed_tabs
            .pop_next(|path| !open_paths.iter().any(|open| open == path) && path.is_file());
        if let Some(path) = next {
            self.set_settings_open(false, window, cx);
            if self.showing_diff() {
                self.close_diff(window, cx);
            }
            self.open_note(path, NoteTarget::Tab, window, cx);
        }
    }

    pub(super) fn close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab_at(self.active_tab, window, cx);
    }

    fn record_closed_tab(&mut self, ix: usize) {
        if let Some(path) = self.tabs.get(ix).and_then(|tab| tab.document.path()) {
            self.closed_tabs.push(path.to_path_buf());
        }
    }

    fn reset_to_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        while self.tabs.len() > 1 {
            let last = self.tabs.len() - 1;
            self.record_closed_tab(last);
            self.remove_tab(last, window, cx);
        }
        self.record_closed_tab(0);
        self.splits.clear();
        self.show_document(DocumentFile::default(), "", window, cx);
        self.set_home_open(true, window, cx);
    }

    fn close_tab_ids(
        &mut self,
        ids: Vec<u64>,
        keep_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() || self.is_busy() {
            return;
        }
        let original_active = self.tab().id;
        let dirty: Vec<usize> = ids
            .iter()
            .filter_map(|id| self.tabs.iter().position(|tab| tab.id == *id))
            .filter(|ix| self.tabs[*ix].document.is_dirty())
            .collect();
        let close = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let shown_before = this.tabs.get(this.active_tab).map(|tab| tab.id);
            let mut removed_any = false;
            for id in &ids {
                if this.tabs.len() < 2 {
                    break;
                }
                if let Some(ix) = this.tabs.iter().position(|tab| tab.id == *id) {
                    this.record_closed_tab(ix);
                    this.unpair(*id);
                    this.tabs.remove(ix);
                    removed_any = true;
                }
            }
            if !removed_any {
                return;
            }
            let target_id = if this.tabs.iter().any(|tab| tab.id == original_active) {
                original_active
            } else {
                match this.split_index_of(keep_id) {
                    Some(ix) => this.splits[ix].id(this.splits[ix].focused),
                    None => keep_id,
                }
            };
            let next_active = this
                .tabs
                .iter()
                .position(|tab| tab.id == target_id)
                .unwrap_or(0);
            let active_changed = Some(this.tabs[next_active].id) != shown_before;
            this.active_tab = next_active;
            this.watch_open_files(window, cx);
            if active_changed {
                this.show_active_tab(window, cx);
            } else {
                this.remember_session(cx);
                this.update_window_title(window);
                cx.notify();
            }
        };
        match dirty.as_slice() {
            [] => close(self, window, cx),
            [ix] => {
                self.activate_tab(*ix, window, cx);
                self.confirm_discard(window, cx, close);
            }
            many => {
                self.activate_tab(many[0], window, cx);
                let title = format!("Discard changes to {} documents?", many.len()).into();
                self.ask_to_discard(title, window, cx, close);
            }
        }
    }

    pub(super) fn close_other_entries(
        &mut self,
        keep_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.tab_entries();
        let Some(keep_pos) = entries
            .iter()
            .position(|entry| entry.iter().any(|ix| self.tabs[*ix].id == keep_id))
        else {
            return;
        };
        let ids: Vec<u64> = entries
            .iter()
            .enumerate()
            .filter(|(pos, _)| *pos != keep_pos)
            .flat_map(|(_, entry)| entry.iter().map(|ix| self.tabs[*ix].id))
            .collect();
        self.close_tab_ids(ids, keep_id, window, cx);
    }

    pub(super) fn close_entries_to_right(
        &mut self,
        after_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.tab_entries();
        let Some(pos) = entries
            .iter()
            .position(|entry| entry.iter().any(|ix| self.tabs[*ix].id == after_id))
        else {
            return;
        };
        let ids: Vec<u64> = entries
            .iter()
            .skip(pos + 1)
            .flat_map(|entry| entry.iter().map(|ix| self.tabs[*ix].id))
            .collect();
        self.close_tab_ids(ids, after_id, window, cx);
    }

    pub fn close_tab_at(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() || self.is_busy() {
            return;
        }
        if self.tabs.len() == 1 {
            if self.home_open && self.has_blank_only_tab(cx) {
                self.close_window(&super::CloseWindow, window, cx);
                return;
            }
            if !self.tabs[ix].document.is_dirty() {
                self.reset_to_home(window, cx);
                return;
            }
            self.activate_tab(ix, window, cx);
            self.confirm_discard(window, cx, |this, window, cx| {
                this.reset_to_home(window, cx);
            });
            return;
        }
        if !self.tabs[ix].document.is_dirty() {
            self.record_closed_tab(ix);
            self.remove_tab(ix, window, cx);
            return;
        }
        self.activate_tab(ix, window, cx);
        self.confirm_discard(window, cx, |this, window, cx| {
            this.record_closed_tab(this.active_tab);
            this.remove_tab(this.active_tab, window, cx);
        });
    }

    pub(super) fn close_entry_at(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.tabs.get(ix).map(|tab| tab.id) else {
            return;
        };
        let Some(split) = self.split_index_of(id).map(|ix| self.splits[ix]) else {
            self.close_tab_at(ix, window, cx);
            return;
        };
        if self.is_busy() {
            return;
        }
        let ids = [split.first, split.second];
        let to_home = self.tabs.len() == 2;
        let close = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if to_home {
                this.reset_to_home(window, cx);
                return;
            }
            for id in ids {
                if let Some(ix) = this.tabs.iter().position(|tab| tab.id == id) {
                    this.record_closed_tab(ix);
                    this.remove_tab(ix, window, cx);
                }
            }
        };
        let dirty: Vec<usize> = ids
            .iter()
            .filter_map(|id| self.tabs.iter().position(|tab| tab.id == *id))
            .filter(|ix| self.tabs[*ix].document.is_dirty())
            .collect();
        match dirty.as_slice() {
            [] => close(self, window, cx),
            [ix] => {
                self.activate_tab(*ix, window, cx);
                self.confirm_discard(window, cx, close);
            }
            _ => {
                self.activate_entry(id, window, cx);
                let title = "Discard changes to 2 documents?".into();
                self.ask_to_discard(title, window, cx, close);
            }
        }
    }

    pub(super) fn remove_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() < 2 || ix >= self.tabs.len() {
            return;
        }
        let was_active = ix == self.active_tab;
        let removed = self.tabs[ix].id;
        let partner = self.split_index_of(removed).and_then(|split| {
            let split = self.splits[split];
            Some(split.id(split.side_of(removed)?.opposite()))
        });
        self.unpair(removed);
        self.tabs.remove(ix);
        self.watch_open_files(window, cx);
        if let Some(ix) = partner
            .filter(|_| was_active)
            .and_then(|id| self.tabs.iter().position(|tab| tab.id == id))
        {
            self.active_tab = ix;
        } else if ix < self.active_tab || self.active_tab == self.tabs.len() {
            self.active_tab -= 1;
        }
        if was_active {
            self.show_active_tab(window, cx);
        } else {
            self.update_window_title(window);
            cx.notify();
        }
    }

    pub(super) fn document_close_button(
        &self,
        tab: &DocumentTab,
        header: bool,
        tabbable: bool,
        cx: &Context<Self>,
    ) -> Button {
        let id = tab.id;
        let name = tab.document.display_name();
        Button::new((if header { "close-pane" } else { "close-tab" }, id))
            .xsmall()
            .ghost()
            .tab_stop(tabbable)
            .icon(IconName::Close)
            .accessibility_label(format!("Close “{name}”"))
            .tooltip(format!("Close “{name}”"))
            .disabled(self.is_busy())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if let Some(ix) = this.tabs.iter().position(|tab| tab.id == id) {
                    this.close_tab_at(ix, window, cx);
                }
            }))
    }

    pub(super) fn render_tab_strip(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let rem = window.rem_size();
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        for tab in &self.tabs {
            if tab.document.path().is_some() {
                let (stem, extension) = split_display_name(&tab.document.display_name());
                let shown = match extension {
                    Some(extension) => format!("{stem}{extension}"),
                    None => stem,
                };
                *name_counts.entry(shown).or_default() += 1;
            }
        }

        let hide_pristine_tab = self.home_open && self.has_blank_only_tab(cx);
        let entries = if hide_pristine_tab {
            Vec::new()
        } else {
            self.tab_entries()
        };
        let count = entries.len();
        let active_entry = (!self.showing_diff() && !self.home_open)
            .then(|| {
                entries
                    .iter()
                    .position(|entry| entry.contains(&self.active_tab))
            })
            .flatten();
        let tab_divider = theme.input;
        let curve = rem * 0.375;
        let home = home_dir();
        let can_reopen = !self.closed_tabs.is_empty();
        let workspace = cx.weak_entity();
        let tabs = entries.iter().enumerate().map(|(position, entry)| {
            let is_active = active_entry == Some(position);
            let quiet_single = count == 1 && is_active;
            let show_leading_divider =
                position > 0 && !is_active && active_entry != Some(position - 1);
            let is_dirty = entry.iter().any(|ix| self.tabs[*ix].document.is_dirty());
            let is_split = entry.len() > 1;
            let single_path = (!is_split)
                .then(|| self.tabs[entry[0]].document.path().map(Path::to_path_buf))
                .flatten();
            let has_others = count > 1;
            let has_right = position + 1 < count;
            let names: Vec<String> = entry
                .iter()
                .map(|ix| self.tabs[*ix].document.display_name())
                .collect();
            let id = self.tabs[entry[0]].id;
            let group = SharedString::from(format!("document-tab-{id}"));
            let label = names.join(" and ");
            let label = if is_dirty {
                format!("{label}, edited")
            } else {
                label
            };

            let documents = entry.iter().enumerate().map(|(n, ix)| {
                let tab = &self.tabs[*ix];
                let name = &names[n];
                let location = tab.document.path().map(|path| {
                    match home
                        .as_deref()
                        .and_then(|home| path.strip_prefix(home).ok())
                    {
                        Some(relative) => format!("~/{}", relative.display()),
                        None => path.display().to_string(),
                    }
                });
                let location = if tab.document.is_dirty() {
                    Some(format!("{} (unsaved)", location.as_deref().unwrap_or(name)))
                } else {
                    location
                };
                let (stem, extension) = split_display_name(name);
                let shown = match &extension {
                    Some(extension) => format!("{stem}{extension}"),
                    None => stem.clone(),
                };
                let parent = tab
                    .document
                    .path()
                    .filter(|_| name_counts.get(&shown).copied().unwrap_or_default() > 1)
                    .and_then(Path::parent)
                    .map(file_name);
                let focused = is_active && *ix == self.active_tab;

                let id = tab.id;
                let group = SharedString::from(format!("document-label-{id}"));
                let workspace = workspace.clone();
                let is_dirty = tab.document.is_dirty();
                let close_always_shown = is_active && !is_dirty && (is_split || !quiet_single);
                let close = self.document_close_button(tab, false, close_always_shown, cx);
                let trailing = div()
                    .relative()
                    .flex_none()
                    .size_5()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .when(!close_always_shown, |this| {
                                this.opacity(0.)
                                    .group_hover(group.clone(), |style| style.opacity(1.))
                            })
                            .child(close),
                    )
                    .when(is_dirty, |this| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .group_hover(group.clone(), |style| style.opacity(0.))
                                .child(div().size_1p5().rounded_full().bg(theme.primary)),
                        )
                    });

                let name = SharedString::from(name.clone());
                div()
                    .id(("document-label", id))
                    .group(group)
                    .when_some(location, |el, location| {
                        let location = SharedString::from(location);
                        el.tooltip(move |window, cx| {
                            Tooltip::new(location.clone()).build(window, cx)
                        })
                    })
                    .on_drag(DraggedTab(id), move |_, press_offset, _, cx| {
                        workspace
                            .update(cx, |this, cx| {
                                this.dragging_tab.set(Some(id));
                                cx.notify();
                            })
                            .ok();
                        cx.new(|_| DragLabel {
                            name: name.clone(),
                            press_offset,
                        })
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if this.showing_diff() {
                            this.close_diff(window, cx);
                        }
                        this.return_to_tab(id, window, cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if let Some(ix) = this.tabs.iter().position(|tab| tab.id == id) {
                                this.close_tab_at(ix, window, cx);
                            }
                        }),
                    )
                    .h_full()
                    .when(count > 1, |el| el.flex_1().pb_0p5())
                    .when(n == 0, |el| if count > 1 { el.pl_4() } else { el.pl_3() })
                    .when(n + 1 == entry.len(), |el| {
                        if count > 1 {
                            el.pr_3()
                        } else {
                            el.pr_1p5().flex_grow(1.)
                        }
                    })
                    .flex()
                    .items_center()
                    .min_w_0()
                    .when(n > 0, |this| {
                        this.pl_2()
                            .child(div().flex_none().w_px().h_3().mr_2().bg(theme.border))
                    })
                    .when(is_split && is_active && !focused, |this| {
                        this.text_color(theme.muted_foreground)
                    })
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .when(count > 1, |el| el.flex_1())
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(focused, |this| this.font_weight(FontWeight::MEDIUM))
                                    .child(stem),
                            )
                            .when_some(extension, |this, extension| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .text_color(theme.muted_foreground)
                                        .child(extension),
                                )
                            })
                            .when_some(parent, |this, parent| {
                                this.child(
                                    div()
                                        .min_w_0()
                                        .flex_shrink(8.)
                                        .truncate()
                                        .ml_1p5()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(parent),
                                )
                            }),
                    )
                    .child(trailing)
            });

            Tab::new(group.clone())
                .relative()
                .group(group.clone())
                .selected(is_active)
                .accessibility_label(label)
                .set_position(position + 1, count)
                .justify_start()
                .gap_1()
                .h(rem * crate::chrome::TAB_HEIGHT_REMS)
                .min_w(rem * if is_split { 12. } else { 6. })
                .max_w(rem * if is_split { 24. } else { 14. })
                .when(count > 1, |tab| {
                    tab.w(rem * if is_split { 18. } else { 11.5 })
                        .min_w(rem * if is_split { 12. } else { 6.75 })
                })
                .text_size(crate::chrome::label_size())
                .line_height(relative(1.4))
                .text_color(theme.tab_foreground)
                .when(show_leading_divider, |this| {
                    this.child(
                        div()
                            .absolute()
                            .left(-px(1.5))
                            .top_2()
                            .bottom_2p5()
                            .w_px()
                            .bg(tab_divider)
                            .group_hover(group.clone(), |style| style.opacity(0.)),
                    )
                })
                .map(|this| {
                    if quiet_single {
                        this.rounded(theme.radius)
                            .text_color(theme.tab_active_foreground)
                            .hover(|style| style.bg(theme.list_hover))
                    } else if is_active {
                        this.text_color(theme.tab_active_foreground)
                            .child(active_tab_outline(curve))
                    } else {
                        this.hover(|style| style.text_color(theme.foreground))
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .bottom_1()
                                    .rounded(theme.radius)
                                    .group_hover(group.clone(), |style| style.bg(theme.list_hover)),
                            )
                    }
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.activate_entry(id, window, cx);
                }))
                .child(div().flex().flex_1().h_full().min_w_0().children(documents))
                .context_menu({
                    let workspace = workspace.clone();
                    let close_label = if is_split {
                        "Close Both Panes"
                    } else {
                        "Close Tab"
                    };
                    move |menu, _, _| {
                        let ws_close = workspace.clone();
                        let ws_others = workspace.clone();
                        let ws_right = workspace.clone();
                        let ws_reopen = workspace.clone();
                        let menu = menu
                            .item(
                                PopupMenuItem::new(close_label).on_click(move |_, window, cx| {
                                    ws_close
                                        .update(cx, |this, cx| {
                                            if let Some(ix) =
                                                this.tabs.iter().position(|tab| tab.id == id)
                                            {
                                                this.close_entry_at(ix, window, cx);
                                            }
                                        })
                                        .ok();
                                }),
                            )
                            .item(
                                PopupMenuItem::new("Close Other Tabs")
                                    .disabled(!has_others)
                                    .on_click(move |_, window, cx| {
                                        ws_others
                                            .update(cx, |this, cx| {
                                                this.close_other_entries(id, window, cx);
                                            })
                                            .ok();
                                    }),
                            )
                            .item(
                                PopupMenuItem::new("Close Tabs to the Right")
                                    .disabled(!has_right)
                                    .on_click(move |_, window, cx| {
                                        ws_right
                                            .update(cx, |this, cx| {
                                                this.close_entries_to_right(id, window, cx);
                                            })
                                            .ok();
                                    }),
                            )
                            .separator()
                            .item(
                                PopupMenuItem::new("Reopen Closed Tab")
                                    .disabled(!can_reopen)
                                    .on_click(move |_, window, cx| {
                                        ws_reopen
                                            .update(cx, |this, cx| {
                                                this.reopen_closed_tab(
                                                    &ReopenClosedTab,
                                                    window,
                                                    cx,
                                                );
                                            })
                                            .ok();
                                    }),
                            );
                        if let Some(path) = single_path.clone() {
                            let reveal_path = path.clone();
                            menu.separator()
                                .item(
                                    PopupMenuItem::new("Copy Path")
                                        .on_click(move |_, _, cx| copy_path(&path, cx)),
                                )
                                .item(
                                    PopupMenuItem::new("Reveal in Finder")
                                        .on_click(move |_, _, cx| cx.reveal_path(&reveal_path)),
                                )
                        } else {
                            menu
                        }
                    }
                })
        });

        // EXTERNAL(taffy): flex_1 uses a 0% basis that falls back to content width during intrinsic sizing; flex_grow(1) + w_0 forces the strip to shrink and scroll.
        div()
            .flex()
            .flex_grow(1.)
            .w_0()
            .overflow_hidden()
            .h(rem * super::TITLE_BAR_REMS)
            .pl_1()
            .pr_1()
            .items_center()
            .gap_1()
            .min_w_0()
            .child(
                Tabs::new("document-tabs")
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .when(count > 1, |tabs| tabs.self_end())
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.tab_scroll)
                    .children(tabs),
            )
            .when(!hide_pristine_tab, |this| {
                this.child(
                    crate::chrome::icon_button(
                        "new-tab",
                        IconName::Plus,
                        "New tab",
                        &NewTab,
                        false,
                        cx,
                    )
                    .when(count > 1, |button| button.mt_1())
                    .disabled(self.is_busy())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.new_tab(&NewTab, window, cx);
                    })),
                )
            })
    }
}

fn active_tab_outline(curve: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let half = px(0.5);
            let top = bounds.top() + half;
            let bottom = bounds.bottom() - half;
            let left = bounds.left() + curve;
            let right = bounds.right() - curve;
            let radius = window.rem_size() * 0.625;

            let mut line = PathBuilder::stroke(px(1.));
            line.move_to(point(bounds.left(), bottom));
            line.curve_to(point(left, bottom - curve), point(left, bottom));
            line.line_to(point(left, top + radius));
            line.curve_to(point(left + radius, top), point(left, top));
            line.line_to(point(right - radius, top));
            line.curve_to(point(right, top + radius), point(right, top));
            line.line_to(point(right, bottom - curve));
            line.curve_to(point(bounds.right(), bottom), point(right, bottom));
            if let Ok(path) = line.build() {
                let mut base = bounds;
                base.origin.y = bounds.bottom() - px(1.);
                base.size.height = px(1.);
                window.paint_quad(fill(base, cx.theme().tab_active));
                window.paint_path(path, crate::chrome::tab_outline(cx));
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_tabs_dedupes_caps_and_skips_unacceptable_paths() {
        let dir = tempfile::tempdir().unwrap();
        let mut closed = ClosedTabs::default();
        for ix in 0..=MAX_CLOSED_TABS + 2 {
            closed.push(dir.path().join(format!("note-{ix}.md")));
        }
        assert_eq!(closed.paths.len(), MAX_CLOSED_TABS);

        let kept = dir.path().join("kept.md");
        std::fs::write(&kept, "# Kept\n").unwrap();
        let missing = dir.path().join("missing.md");
        closed.push(kept.clone());
        closed.push(missing.clone());
        closed.push(kept.clone());

        let occurrences = closed.paths.iter().filter(|path| **path == kept).count();
        assert_eq!(occurrences, 1);

        let first = closed.pop_next(|path| path.is_file());
        assert_eq!(first.as_deref(), Some(kept.as_path()));

        let skipped_missing = closed.pop_next(|path| path.is_file());
        assert_eq!(skipped_missing, None);
        assert!(closed.is_empty());
    }
}
