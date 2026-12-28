use super::*;
enum ImageSource {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub(super) struct TextEdit {
    pub field: Entity<TextareaState>,
    pub draft: board::TextDraft,
    pub layout: board::EditorLayout,
    pub dirty: bool,
    target: Option<String>,
    _events: Subscription,
}

pub(super) fn text_ink(layout: &board::EditorLayout, dark: bool) -> gpui_kit::Hsla {
    let [r, g, b, a] = board::TextDraft::ink(layout, dark).map(|v| v as f32 / 255.);
    gpui_kit::Rgba { r, g, b, a }.into()
}

impl BoardView {
    pub(super) fn edit_text(
        &mut self,
        p: XY,
        id: Option<String>,
        end_x: Option<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = id
            .as_deref()
            .and_then(|id| self.drawing.text(id))
            .unwrap_or("")
            .to_owned();
        self.styles_open = false;
        let mut draft =
            self.drawing
                .edit_label(id.as_deref(), p, &self.style, self.size()[0], self.zoom);
        if let Some(end) = end_x {
            draft.set_width(end, self.zoom);
        }
        let Some(layout) = draft.update(&value) else {
            return;
        };
        let caret = (self.tool == Tool::Text && !value.is_empty())
            .then(|| board::TextDraft::caret(&layout, &value, p));
        let ink = text_ink(&layout, self.dark);
        let field = cx.new(|cx| {
            let mut field = TextareaState::new(window, cx)
                .auto_grow(1, 512)
                .soft_wrap(layout.wraps)
                .submit_on_enter(false)
                .default_value(value);
            field.set_text_align(
                match layout.text_align {
                    board::TextAlign::Left => gpui_kit::TextAlign::Left,
                    board::TextAlign::Right => gpui_kit::TextAlign::Right,
                    board::TextAlign::Center => gpui_kit::TextAlign::Center,
                },
                cx,
            );
            field.set_editor_paddings(Default::default());
            field.set_editor_style(gpui_kit::base::input::InputEditorStyle {
                foreground: ink,
                caret: ink,
                selection: cx.theme().selection,
                ..Default::default()
            });
            field
        });
        self.preview = draft.backdrop(&self.drawing);
        if self.preview.is_some() {
            self.refresh(false, cx);
        }
        let events = cx.subscribe_in(
            &field,
            window,
            |v, input, event: &InputEvent, window, cx| {
                if !v.editing.as_ref().is_some_and(|e| e.field == *input) {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        let edit = v.editing.as_mut().unwrap();
                        let old = edit
                            .target
                            .as_deref()
                            .and_then(|id| v.drawing.text(id))
                            .unwrap_or("");
                        let value = input.read(cx).value();
                        let dirty = value.as_ref() != old;
                        if let Some(layout) = edit.draft.update(&value) {
                            if layout.wraps != edit.layout.wraps {
                                input.update(cx, |field, cx| {
                                    field.set_soft_wrap(layout.wraps, window, cx)
                                });
                            }
                            edit.layout = layout;
                        }
                        if edit.dirty != dirty {
                            edit.dirty = dirty;
                            cx.emit(Changed);
                        }
                        if let Some(preview) = edit.draft.backdrop(&v.drawing) {
                            v.preview = Some(preview);
                            v.refresh(false, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::Blur => v.commit_text(cx),
                    _ => {}
                }
            },
        );
        if !self.tool_locked {
            self.tool = Tool::Select;
        }
        self.selected.clear();
        self.editing = Some(TextEdit {
            field: field.clone(),
            target: id,
            draft,
            layout,
            dirty: false,
            _events: events,
        });
        cx.notify();
        cx.defer_in(window, move |v, window, cx| {
            if v.editing.as_ref().is_some_and(|e| e.field == field) {
                field.update(cx, |s, cx| {
                    s.focus(window, cx);
                    if let Some(i) = caret {
                        s.set_selected_range(i..i, cx);
                    } else {
                        s.select_all(window, cx);
                    }
                });
            }
        });
    }

    pub(super) fn indent_text(&self, remove: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.editing else { return };
        edit.field.update(cx, |field, cx| {
            let range = field.selected_range();
            let value = field.value();
            let apply = if remove {
                board::outdent
            } else {
                board::indent
            };
            let (next, start, end) = apply(&value, range.start, range.end);
            if next != value.as_ref() {
                field.replace_all(next, window, cx);
                field.set_selected_range(start..end, cx);
            }
        });
    }

    pub(in crate::workspace) fn document_revision(&self) -> u64 {
        if self.polyline.len() > 1 || self.editing.as_ref().is_some_and(|e| e.dirty) {
            self.next_revision
        } else {
            self.revision
        }
    }
    pub(in crate::workspace) fn commit_text(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(edit) = self.editing.take() else {
            return;
        };
        let previous = self.revision;
        let value = edit.field.read(cx).value().to_string();
        let redraw = self.preview.take().is_some();
        self.change(cx, |d| edit.draft.commit(d, &value));
        if redraw && previous == self.revision {
            self.refresh(false, cx);
        }
        if previous == self.revision && edit.dirty {
            cx.emit(Changed);
        }
        cx.notify()
    }

    pub(super) fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if self.editing.is_some() {
            if key == "escape" {
                self.commit_text(cx);
                self.focus.focus(window, cx);
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }
        if !self.focus.is_focused(window) || m.platform || m.control || m.alt {
            return;
        }
        match key {
            "space" => self.space = true,
            "escape" | "enter" if !self.polyline.is_empty() => self.finish_line(cx),
            "escape" if self.styles_open => self.styles_open = false,
            "escape" => self.cancel(cx),
            "enter" if self.selected.len() == 1 && self.editable() => {
                if let Some(id) = self
                    .selected
                    .first()
                    .and_then(|id| self.drawing.text_target(id))
                {
                    self.edit_text(self.center, Some(id), None, window, cx);
                }
            }
            "delete" | "backspace" => self.delete(cx),
            "pageup" | "pagedown" => {
                let (view, c) = self.camera();
                self.show_view(
                    viewport::page_scroll(view, c, key == "pagedown", m.shift),
                    cx,
                );
            }
            "left" | "right" | "up" | "down" if !self.selected.is_empty() => {
                let delta = match key {
                    "left" => [-1., 0.],
                    "right" => [1., 0.],
                    "up" => [0., -1.],
                    _ => [0., 1.],
                };
                let ids = self.selected.clone();
                if !self.editable() || self.gesture.is_some() {
                    return;
                }
                let repeated = e.is_held
                    && self
                        .nudge_start
                        .as_ref()
                        .is_some_and(|(rev, _, selection)| {
                            *rev == self.revision && selection == &ids
                        });
                let before = if repeated {
                    self.nudge_start.take().unwrap().1
                } else {
                    self.drawing.clone()
                };
                let revision = self.revision;
                self.change_from(cx, repeated.then_some(&before), |d| {
                    d.nudge(&ids, delta, m.shift);
                    ids
                });
                if self.revision != revision {
                    self.nudge_start = Some((self.revision, before, self.selected.clone()));
                }
            }
            _ if !self.editable() || m.shift || e.is_held || self.gesture.is_some() => return,
            "9" => self.choose_images(window, cx),
            "q" => self.tool_locked = !self.tool_locked,
            "w" => self.toggle_wrap(cx),
            _ => {
                let key = TOOL_ALIASES
                    .iter()
                    .find_map(|&(alias, k)| (alias == key).then_some(k))
                    .unwrap_or(key);
                if let Some((tool, ..)) = TOOLS.iter().find(|t| !key.is_empty() && t.3 == key) {
                    self.pick(*tool, cx)
                } else {
                    return;
                }
            }
        }
        cx.stop_propagation();
        cx.notify()
    }
    pub(super) fn toggle_grid(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        self.snap = false;
        let ids = self.selected.clone();
        self.change(cx, |d| {
            d.grid = !d.grid;
            ids
        });
        cx.notify();
    }
    pub(super) fn toggle_snap(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.drawing.grid {
            self.toggle_grid(cx);
        }
        self.snap = !self.snap;
        cx.notify()
    }
    pub(super) fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        let mut memory = std::mem::take(&mut self.wrap_memory);
        let ids = self.selected.clone();
        self.change(cx, |d| d.wrap(ids, &mut memory));
        self.wrap_memory = memory;
    }
    pub(super) fn copy_style(&mut self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.copied_style = Some(Arc::new(self.drawing.copy_style(&self.selected)));
            cx.notify();
        }
    }
    pub(super) fn paste_style(&mut self, cx: &mut Context<Self>) {
        if let Some(style) = self.copied_style.clone() {
            let ids = self.selected.clone();
            self.change(cx, |d| {
                d.paste_style(&ids, &style);
                ids
            });
        }
    }
    pub(super) fn run(&mut self, op: Edit, cx: &mut Context<Self>) {
        let ids = self.selected.clone();
        self.change(cx, |d| d.edit(ids, op))
    }
    pub(super) fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(self.drawing.copy(&self.selected)));
        if cut {
            self.delete(cx)
        }
    }
    pub(super) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_mode(false, window, cx)
    }
    pub(super) fn paste_mode(&mut self, plain: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let at = if self.bounds.contains(&window.mouse_position()) {
            self.world(window.mouse_position())
        } else {
            self.center
        };
        for entry in item.entries().iter().filter(|_| !plain) {
            match entry {
                ClipboardEntry::Image(im) => {
                    self.insert_images(vec![ImageSource::Bytes(im.bytes.clone())], at, window, cx);
                    return;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.drop_images(paths.paths().to_vec(), at, window, cx);
                    return;
                }
                _ => {}
            }
        }
        if let Some(text) = item.text() {
            let style = self.style.clone();
            self.finish_line(cx);
            self.tool = Tool::Select;
            let width = self.size()[0] * 0.8 / self.zoom;
            self.change(cx, |d| d.paste_at(&text, at, &style, plain, width));
        }
    }
    pub(super) fn choose_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Insert image".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update_in(cx, |v, window, cx| {
                    v.drop_images(paths, v.center, window, cx)
                })
                .ok();
            }
        })
        .detach();
    }
    pub(super) fn drop_images(
        &mut self,
        paths: Vec<PathBuf>,
        at: XY,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert_images(
            paths.into_iter().map(ImageSource::File).collect(),
            at,
            window,
            cx,
        )
    }
    fn insert_images(
        &mut self,
        sources: Vec<ImageSource>,
        at: XY,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() {
            return;
        }
        let source = self.drawing.clone();
        let tool = self.tool;
        let selection = self.selected.clone();
        let (height, zoom) = (self.size()[1], self.zoom);
        let load = cx.background_spawn(async move {
            sources
                .into_iter()
                .map(|src| {
                    let bytes = match src {
                        ImageSource::Bytes(b) => b,
                        ImageSource::File(p) => {
                            let metadata = std::fs::metadata(&p).map_err(|e| e.to_string())?;
                            if !metadata.is_file() || metadata.len() > 64 * 1024 * 1024 {
                                return Err("Choose an image up to 64 MB.".into());
                            }
                            std::fs::read(p).map_err(|e| e.to_string())?
                        }
                    };
                    board::Picture::decode(&bytes)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let results = load.await;
            let mut waited = false;
            while let Ok(Some(done)) = this.update(cx, |v, _| {
                let gesture = v.gesture.as_mut()?;
                let (sender, done) = futures::channel::oneshot::channel();
                gesture.waiting_imports.push(sender);
                Some(done)
            }) {
                waited = true;
                let _ = done.await;
            }
            this.update_in(cx, |v, window, cx| {
                let mut images = Vec::new();
                let mut error = None;
                for result in results {
                    match result {
                        Ok(image) => images.push(image),
                        Err(e) => {
                            error.get_or_insert(e);
                        }
                    }
                }
                if !images.is_empty() {
                    if !v.editable() || !v.drawing.same_source(&source) {
                        error.get_or_insert_with(|| {
                            "The drawing changed. Try inserting the image again.".to_string()
                        });
                    } else {
                        let select = !waited
                            && v.drawing.same_snapshot(&source)
                            && v.tool == tool
                            && v.selected == selection
                            && v.polyline.is_empty()
                            && v.editing.is_none();
                        let keep = v.selected.clone();
                        if select {
                            v.tool = Tool::Select;
                        }
                        v.change(cx, |d| {
                            let inserted = d.pictures(images, at, height, zoom);
                            if select { inserted } else { keep }
                        });
                    }
                }
                if let Some(e) = error {
                    window.push_notification(
                        Notification::error(format!("Couldn’t insert image. {e}")),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn export(&mut self, svg: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_edit(cx);
        let ext = if svg { "svg" } else { "png" };
        let path = cx.prompt_for_new_path(
            &home_dir().unwrap_or_default(),
            Some(&format!("Drawing.{ext}")),
        );
        let drawing = self.drawing.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return;
            };
            let exact_path = path
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case(ext));
            if !exact_path {
                let mut name = path.into_os_string();
                name.push(format!(".{ext}"));
                path = name.into();
            }
            let result = cx
                .background_spawn(async move {
                    let bytes = drawing.export(svg)?;
                    export::write_drawing(&path, &bytes, exact_path).map_err(|e| e.to_string())
                })
                .await;
            this.update_in(cx, |_, window, cx| {
                window.push_notification(
                    match result {
                        Ok(()) => Notification::success("Drawing exported."),
                        Err(e) => Notification::error(format!("Export failed. {e}")),
                    },
                    cx,
                )
            })
            .ok();
        })
        .detach()
    }
}
