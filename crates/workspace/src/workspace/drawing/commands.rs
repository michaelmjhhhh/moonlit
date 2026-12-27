use super::*;
enum ImageSource {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub(super) struct TextEdit {
    pub field: Entity<TextareaState>,
    pub at: XY,
    pub dirty: bool,
    target: Option<String>,
    _events: Subscription,
}

impl BoardView {
    pub(super) fn edit_text(
        &mut self,
        p: XY,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = id
            .as_deref()
            .and_then(|id| self.drawing.text(id))
            .unwrap_or("")
            .to_owned();
        let at = id
            .as_deref()
            .and_then(|id| self.drawing.bounds(id))
            .map_or(p, |b| [b[0], b[1]]);
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 10)
                .submit_on_enter(true)
                .default_value(value)
        });
        let events = cx.subscribe_in(
            &field,
            window,
            |v, input, event: &InputEvent, window, cx| {
                if !v.editing.as_ref().is_some_and(|e| e.field == *input) {
                    return;
                }
                match event {
                    InputEvent::PressEnter { shift: false, .. } => {
                        v.commit_text(cx);
                        v.focus.focus(window, cx);
                    }
                    InputEvent::Change => {
                        let edit = v.editing.as_mut().unwrap();
                        let old = edit
                            .target
                            .as_deref()
                            .and_then(|id| v.drawing.text(id))
                            .unwrap_or("");
                        let dirty = input.read(cx).value().as_ref() != old;
                        if edit.dirty != dirty {
                            edit.dirty = dirty;
                            cx.emit(Changed);
                        }
                    }
                    InputEvent::Blur => v.commit_text(cx),
                    _ => {}
                }
            },
        );
        self.tool = Tool::Select;
        self.selected.clear();
        self.editing = Some(TextEdit {
            field: field.clone(),
            target: id,
            at,
            dirty: false,
            _events: events,
        });
        cx.notify();
        cx.defer_in(window, move |_, window, cx| {
            field.update(cx, |s, cx| s.focus(window, cx))
        });
    }

    pub(in crate::workspace) fn document_revision(&self) -> u64 {
        if self.editing.as_ref().is_some_and(|e| e.dirty) {
            self.next_revision
        } else {
            self.revision
        }
    }
    pub(in crate::workspace) fn commit_text(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.editing.take() else {
            return;
        };
        let previous = self.revision;
        let value = edit.field.read(cx).value().to_string();
        let style = self.style.clone();
        self.change(cx, |d| {
            d.write_text(edit.target.as_deref(), edit.at, value, &style)
        });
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
                self.editing = None;
                cx.emit(Changed);
                self.focus.focus(window, cx);
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }
        if m.platform || m.control || m.alt {
            return;
        }
        match key {
            "space" => self.space = true,
            "escape" => self.cancel(cx),
            "delete" | "backspace" => self.delete(cx),
            "0" => self.fit(cx),
            "left" | "right" | "up" | "down" if !self.selected.is_empty() => {
                let n = if m.shift { 10. } else { 1. };
                let delta = match key {
                    "left" => [-n, 0.],
                    "right" => [n, 0.],
                    "up" => [0., -n],
                    _ => [0., n],
                };
                let ids = self.selected.clone();
                self.change(cx, |d| {
                    d.translate(&ids, delta);
                    ids
                })
            }
            "i" if self.editable() => self.choose_images(window, cx),
            _ => {
                if let Some((tool, ..)) = TOOLS.iter().find(|t| t.3 == key) {
                    self.pick(*tool, cx)
                } else {
                    return;
                }
            }
        }
        cx.stop_propagation();
        cx.notify()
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
        for entry in item.entries() {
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
            self.tool = Tool::Select;
            self.change(cx, |d| d.paste(&text, at, &style));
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
                .collect::<Result<Vec<_>, String>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = load.await;
            this.update_in(cx, |v, window, cx| match result {
                Ok(images) => {
                    v.tool = Tool::Select;
                    v.change(cx, |d| {
                        images
                            .into_iter()
                            .enumerate()
                            .map(|(i, image)| {
                                let offset = i as f64 * 24.;
                                d.picture(image, [at[0] + offset, at[1] + offset])
                            })
                            .collect()
                    });
                    v.focus.focus(window, cx)
                }
                Err(e) => window.push_notification(
                    Notification::error(format!("Couldn’t insert image. {e}")),
                    cx,
                ),
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn export(&self, svg: bool, window: &mut Window, cx: &mut Context<Self>) {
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
            if !path
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case(ext))
            {
                let mut name = path.into_os_string();
                name.push(format!(".{ext}"));
                path = name.into();
            }
            let result = cx
                .background_spawn(async move {
                    let bytes = drawing.export(svg)?;
                    std::fs::write(path, bytes).map_err(|e| e.to_string())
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
