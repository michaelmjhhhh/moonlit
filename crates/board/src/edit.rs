use super::*;
pub use quiet_board::board::types::{FillStyle, StrokeStyle};
use quiet_board::board::{
    clipboard, frame, groups, image as assets,
    text::bind_text_to_container,
    types::{FileData, ImageStatus, Roundness},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edit {
    Duplicate,
    Group,
    Ungroup,
    Lock,
    UnlockAll,
    Front,
    Back,
    Forward,
    Backward,
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    DistributeX,
    DistributeY,
    Curve,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Property {
    Stroke(String),
    Background(String),
    Width(f64),
    Pattern(StrokeStyle),
    Fill(FillStyle),
    Opacity(f64),
}
#[derive(Clone, Default)]
pub struct Style(ElementOpts);
impl Style {
    pub fn set(&mut self, prop: &Property) {
        let o = &mut self.0;
        match prop {
            Property::Stroke(c) => o.stroke_color = c.clone(),
            Property::Background(c) => o.background_color = c.clone(),
            Property::Width(v) => o.stroke_width = *v,
            Property::Pattern(v) => o.stroke_style = *v,
            Property::Fill(v) => o.fill_style = *v,
            Property::Opacity(v) => o.opacity = *v,
        }
    }
    pub fn configure(&self, o: &mut ElementOpts) {
        o.stroke_color = self.0.stroke_color.clone();
        o.background_color = self.0.background_color.clone();
        o.stroke_width = self.0.stroke_width;
        o.stroke_style = self.0.stroke_style;
        o.fill_style = self.0.fill_style;
        o.opacity = self.0.opacity;
    }
}

pub struct Picture {
    file: FileData,
    width: f64,
    height: f64,
}
impl Picture {
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        use image::ImageFormat;
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let Some(format) = reader.format() else {
            let mut options = usvg::Options::default();
            options.image_href_resolver.resolve_string = Box::new(|_, _| None);
            let svg = usvg::Tree::from_data(bytes, &options).map_err(|_| "Unknown image format")?;
            let size = svg.size().to_int_size();
            let scale = (3072. / size.width().max(size.height()) as f32).min(1.);
            let mut pixels = tiny_skia::Pixmap::new(
                (size.width() as f32 * scale).ceil() as u32,
                (size.height() as f32 * scale).ceil() as u32,
            )
            .ok_or("Unsupported SVG dimensions")?;
            resvg::render(
                &svg,
                tiny_skia::Transform::from_scale(scale, scale),
                &mut pixels.as_mut(),
            );
            let png = pixels.encode_png().map_err(|e| e.to_string())?;
            return Self::decode(&png);
        };
        let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if w == 0 || h == 0 || w as u64 * h as u64 > 32_000_000 {
            return Err("Unsupported image dimensions".into());
        }
        let mut output = std::io::Cursor::new(Vec::new());
        let (bytes, mime) = match format {
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP => {
                (bytes, format.to_mime_type())
            }
            _ => {
                image::load_from_memory(bytes)
                    .and_then(|i| i.write_to(&mut output, ImageFormat::Png))
                    .map_err(|e| e.to_string())?;
                (output.get_ref().as_slice(), "image/png")
            }
        };
        let k = (560. / w.max(h) as f64).min(1.);
        Ok(Self {
            file: FileData {
                id: assets::generate_id_from_file(bytes),
                mime_type: mime.into(),
                data_url: Some(assets::get_data_url(bytes, mime)),
                created: quiet_board::board::mutate::get_updated_timestamp(),
                path: None,
                last_retrieved: None,
                version: None,
                extra: Default::default(),
            },
            width: w as f64 * k,
            height: h as f64 * k,
        })
    }
}
impl Drawing {
    fn state(&self, ids: &Selection) -> AppState {
        let mut a = AppState::default();
        groups::select_groups_for_selected_elements(ids, None, &self.elements).apply(&mut a);
        a
    }
    pub fn select_all(&self) -> Selection {
        self.select_in([
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        ])
    }
    pub fn group(&self, id: String) -> Selection {
        self.expand_groups(&[self.selection_target(id)].into())
    }
    pub(super) fn expand_groups(&self, selection: &Selection) -> Selection {
        let ids = self.state(selection).selected_element_ids;
        self.elements
            .iter()
            .filter(|e| {
                !e.locked && !e.is_deleted && !e.is_bound_to_container() && ids.contains(&e.id)
            })
            .map(|e| e.id.clone())
            .collect()
    }
    pub fn can_edit(&self, ids: &Selection, op: Edit) -> bool {
        match op {
            Edit::Group => actions::can_group(&self.elements, &self.state(ids)),
            Edit::Ungroup => actions::can_ungroup(&self.state(ids)),
            Edit::UnlockAll => self.elements.iter().any(|e| e.locked && !e.is_deleted),
            Edit::Curve => self
                .elements
                .iter()
                .any(|e| ids.contains(&e.id) && e.is_linear() && !e.is_elbow_arrow()),
            _ => !ids.is_empty(),
        }
    }
    pub fn edit(&mut self, ids: Selection, op: Edit) -> Selection {
        use Edit::*;
        use actions::*;
        let a = self.state(&ids);
        let es = &self.elements;
        let h = &NoBindingHooks;
        if ids.is_empty() && op != UnlockAll {
            return ids;
        }
        let result = match op {
            Duplicate => action_duplicate_selection(es, &a, h),
            Group if can_group(es, &a) => action_group(es, &a),
            Ungroup if can_ungroup(&a) => action_ungroup(es, &a),
            Group | Ungroup => return ids,
            Lock => action_toggle_element_lock(es, &a),
            UnlockAll => action_unlock_all_elements(es, &a),
            Front => action_bring_to_front(es, &a),
            Back => action_send_to_back(es, &a),
            Forward => action_bring_forward(es, &a),
            Backward => action_send_backward(es, &a),
            Curve => {
                let mut next = (**es).clone();
                for e in next
                    .iter_mut()
                    .filter(|e| ids.contains(&e.id) && e.is_linear() && !e.is_elbow_arrow())
                {
                    mutate_element(e, |e| {
                        e.roundness = e.roundness.is_none().then_some(Roundness {
                            kind: 2,
                            value: None,
                        })
                    });
                }
                self.replace(next);
                return ids;
            }
            DistributeX | DistributeY if !distribute_actions_predicate(es, &a) => return ids,
            DistributeX => action_distribute_horizontally(es, &a, h),
            DistributeY => action_distribute_vertically(es, &a, h),
            _ if !align_actions_predicate(es, &a) => return ids,
            Left => action_align_left(es, &a, h),
            Right => action_align_right(es, &a, h),
            Bottom => action_align_bottom(es, &a, h),
            Top => action_align_top(es, &a, h),
            Middle => action_align_vertically_centered(es, &a, h),
            Center => action_align_horizontally_centered(es, &a, h),
        };
        if let Some(mut next) = result.elements {
            if op == Lock {
                for (old, new) in es.iter().zip(&mut next) {
                    new.group_ids.clone_from(&old.group_ids);
                }
            }
            self.replace(next);
        }
        if op == Lock {
            return Selection::new();
        }
        let selected = result.app_state.map_or(ids, |s| s.selected_element_ids);
        self.expand_groups(&selected)
    }
    pub fn style(&mut self, ids: &Selection, prop: &Property) {
        let mut next = (*self.elements).clone();
        for e in next
            .iter_mut()
            .filter(|e| ids.contains(&e.id) && !e.locked && !e.is_deleted)
        {
            mutate_element(e, |e| match prop {
                Property::Stroke(v) => e.stroke_color = v.clone(),
                Property::Background(v) => e.background_color = v.clone(),
                Property::Width(v) => e.stroke_width = *v,
                Property::Pattern(v) => e.stroke_style = *v,
                Property::Fill(v) => e.fill_style = *v,
                Property::Opacity(v) => e.opacity = *v,
            });
        }
        self.replace(next);
    }
    pub fn text_target(&self, id: &str) -> Option<String> {
        let e = self.elements.iter().find(|e| e.id == id)?;
        if e.is_text() {
            return Some(id.into());
        }
        if let Some(text) = e.bound_text_id() {
            return Some(text.into());
        }
        e.is_text_bindable_container(false).then(|| id.into())
    }
    pub fn write_text(
        &mut self,
        id: Option<&str>,
        at: Point,
        value: String,
        style: &Style,
    ) -> Selection {
        let existing = id.is_some_and(|id| self.text(id).is_some());
        if value.trim().is_empty() {
            if let Some(id) = id.filter(|_| existing) {
                self.delete([id.to_owned()].into());
            }
            return Selection::new();
        }
        let text = self.label(id, at, value);
        if !existing {
            let mut scene = Scene::new((*self.elements).clone());
            scene.mutate_element(&text, true, |e| {
                e.stroke_color = style.0.stroke_color.clone();
                e.opacity = style.0.opacity;
            });
            if let Some(parent) = id {
                bind_text_to_container(&mut scene, &text, parent, &Metrics);
            }
            self.replace(scene.into_elements());
            if id.is_none() {
                self.join_frame(&text);
            }
        }
        self.group(text)
    }
    pub fn copy(&self, ids: &Selection) -> String {
        let selected = clipboard::get_elements_to_copy(&self.elements, &self.state(ids));
        clipboard::serialize_as_clipboard_json(&selected, Some(&self.files))
    }
    pub fn paste(&mut self, text: &str, at: Point, style: &Style) -> Selection {
        if let Ok(data) = serde_json::from_str::<Value>(text)
            && data["type"] == "excalidraw/clipboard"
        {
            let mut elements = clipboard::restore_pasted_elements(&data["elements"]);
            elements.retain(|e| !e.is_deleted);
            let files = restore::restore_files(data.get("files"));
            let mut scene = Scene::new((*self.elements).clone());
            let opts = clipboard::PasteOpts {
                scene_point: at,
                grid_size: None,
                retain_seed: true,
                preserve_frame_children_order: true,
                top_layer_frame: None,
                whole: false,
                measure: &Metrics,
                hooks: &NoBindingHooks,
            };
            if let Some(result) = clipboard::add_elements_from_paste_or_library(
                &mut scene,
                Arc::make_mut(&mut self.files),
                &elements,
                Some(&files),
                &AppState::default(),
                &opts,
            ) {
                self.replace(scene.into_elements());
                return result.selection.groups.selected_element_ids;
            }
            return Selection::new();
        }
        self.write_text(None, at, text.to_owned(), style)
    }
    pub fn picture(&mut self, image: Picture, at: Point) -> String {
        let Picture {
            file,
            width,
            height,
        } = image;
        let mut o = ElementOpts::at(at[0] - width / 2., at[1] - height / 2.);
        o.width = width;
        o.height = height;
        let id = file.id.clone();
        Arc::make_mut(&mut self.files)
            .entry(id.clone())
            .or_insert(file);
        let id = self.add(new_image_element(
            o,
            Some(ImageStatus::Saved),
            Some(id),
            None,
            None,
        ));
        self.join_frame(&id);
        id
    }
    pub(super) fn capture_frame(&mut self, id: &str) {
        let Some(bounds) = self.bounds(id) else {
            return;
        };
        let ids: Vec<_> = self
            .elements
            .iter()
            .zip(self.bounds.iter())
            .filter(|(e, b)| {
                !e.is_deleted
                    && !e.locked
                    && !e.is_frame_like()
                    && e.frame_id.is_none()
                    && quiet_board::board::bounds::bounds_contain_bounds(bounds, **b)
            })
            .map(|(e, _)| e.id.clone())
            .collect();
        if !ids.is_empty() {
            let mut next = (*self.elements).clone();
            frame::add_elements_to_frame(&mut next, &ids, id);
            self.replace(next);
        }
    }
    pub(super) fn join_frame(&mut self, id: &str) {
        let Some(bounds) = self.bounds(id) else {
            return;
        };
        if let Some((e, _)) = self
            .elements
            .iter()
            .zip(self.bounds.iter())
            .rev()
            .find(|(e, b)| {
                !e.is_deleted
                    && e.is_frame_like()
                    && !e.locked
                    && quiet_board::board::bounds::bounds_contain_bounds(**b, bounds)
            })
        {
            let mut next = (*self.elements).clone();
            frame::add_elements_to_frame(&mut next, &[id.to_string()], &e.id);
            self.replace(next);
        }
    }
    pub fn drop_into_frame(&mut self, ids: &Selection, point: Point) {
        if !self
            .elements
            .iter()
            .any(|e| !e.is_deleted && e.is_frame_like())
        {
            return;
        }
        let mut app = self.state(ids);
        app.frame_to_highlight = self
            .elements
            .iter()
            .zip(self.bounds.iter())
            .rev()
            .find(|(e, b)| {
                !e.is_deleted
                    && !e.locked
                    && e.is_frame_like()
                    && !ids.contains(&e.id)
                    && point[0] >= b[0]
                    && point[0] <= b[2]
                    && point[1] >= b[1]
                    && point[1] <= b[3]
            })
            .map(|(e, _)| e.id.clone());
        let fs = frame::FrameState::new(&app, true);
        let mut elements = (*self.elements).clone();
        frame::drop_selection_into_frame(&mut elements, fs.frame_to_highlight, &fs);
        self.replace(elements);
    }
    pub fn style_for(&self, ids: &Selection) -> Option<Style> {
        let e = self
            .elements
            .iter()
            .find(|e| ids.contains(&e.id) && !e.is_deleted)?;
        Some(Style(ElementOpts {
            stroke_color: e.stroke_color.clone(),
            background_color: e.background_color.clone(),
            stroke_width: e.stroke_width,
            stroke_style: e.stroke_style,
            fill_style: e.fill_style,
            opacity: e.opacity,
            ..Default::default()
        }))
    }
    pub fn export(&self, svg: bool) -> Result<Vec<u8>, String> {
        let area = self.extent();
        if svg {
            return Ok(self.svg(area, false).into_bytes());
        }
        let w = area[2] - area[0];
        let h = area[3] - area[1];
        let scale = 2f64.min(6144. / w.max(h));
        self.pixmap(
            area,
            scale,
            (w * scale).ceil() as u32,
            (h * scale).ceil() as u32,
            false,
        )
        .ok_or("Unable to render drawing")?
        .encode_png()
        .map_err(|e| e.to_string())
    }
}

impl Drawing {
    pub fn moves_connectors(&self, ids: &Selection) -> bool {
        self.elements.iter().any(|e| {
            ids.contains(&e.id)
                && e.bound_elements.iter().flatten().any(|b| {
                    b.kind == quiet_board::board::types::BoundType::Arrow && !ids.contains(&b.id)
                })
        })
    }

    pub fn drag_layers(&self, ids: &Selection) -> (Self, Self) {
        let mut below = self.clone();
        let mut moving = self.clone();
        let (picked, rest) = self.elements.iter().cloned().partition(|e| {
            ids.contains(&e.id)
                || e.container_id().is_some_and(|id| ids.contains(id))
                || e.frame_id.as_ref().is_some_and(|id| ids.contains(id))
        });
        below.replace(rest);
        moving.replace(picked);
        moving.transparent = true;
        (below, moving)
    }
}

pub const INKS: [&str; 6] = [
    "#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#6741d9", "#f08c00",
];
pub const FILLS: [&str; 6] = [
    "transparent",
    "#ffc9c9",
    "#b2f2bb",
    "#a5d8ff",
    "#d0bfff",
    "#ffec99",
];
impl Style {
    pub fn matches(&self, prop: &Property) -> bool {
        let o = &self.0;
        match prop {
            Property::Stroke(v) => o.stroke_color == *v,
            Property::Background(v) => o.background_color == *v,
            Property::Width(v) => o.stroke_width == *v,
            Property::Pattern(v) => o.stroke_style == *v,
            Property::Fill(v) => o.fill_style == *v,
            Property::Opacity(v) => o.opacity == *v,
        }
    }
}
