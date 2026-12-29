use super::*;
use quiet_board::board::text_edit;
pub use quiet_board::board::types::{FillStyle, StrokeStyle};
pub use quiet_board::board::{
    actions::WrapMemory,
    app_state::ArrowType,
    consts::{DEFAULT_GRID_SIZE, DEFAULT_GRID_STEP, DEFAULT_STICKY_NOTE_SIZE, DRAGGING_THRESHOLD},
    grid, viewport,
};
use quiet_board::board::{app_state::StrokeWidthKey, consts::*};
use quiet_board::board::{
    clipboard, frame, groups, image as assets,
    text::bind_text_to_container,
    types::{FileData, ImageStatus, Roundness},
};
pub use quiet_board::board::{
    consts::TEXT_AUTOWRAP_THRESHOLD,
    text_edit::{EditorLayout, indent, outdent},
    types::TextAlign,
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
    FlipH,
    FlipV,
    GrowFont,
    ShrinkFont,
    SelectFrameContents,
    RemoveFrameContents,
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
fn width_key(width: f64) -> StrokeWidthKey {
    if width <= 1. {
        StrokeWidthKey::Thin
    } else if width >= 4. {
        StrokeWidthKey::Bold
    } else {
        StrokeWidthKey::Medium
    }
}
pub struct CopiedStyle(Vec<Element>);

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
    fn app(&self) -> AppState {
        let o = &self.0;
        AppState {
            current_item_stroke_color: o.stroke_color.clone(),
            current_item_background_color: o.background_color.clone(),
            current_item_opacity: o.opacity,
            current_item_fill_style: o.fill_style,
            current_item_stroke_style: o.stroke_style,
            current_item_stroke_width_key: width_key(o.stroke_width),
            ..Default::default()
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
        use image::{ImageDecoder as _, ImageFormat};
        let id = assets::generate_id_from_file(bytes);
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let Some(format) = reader.format() else {
            let options = fonts::svg_options();
            let svg = usvg::Tree::from_data(bytes, &options).map_err(|_| "Unknown image format")?;
            let size = svg.size().to_int_size();
            let scale =
                (MAX_IMAGE_WIDTH_OR_HEIGHT as f32 / size.width().max(size.height()) as f32).min(1.);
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
            let mut picture = Self::decode(&png)?;
            picture.file.id = id;
            return Ok(picture);
        };
        let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if w == 0 || h == 0 || w as u64 * h as u64 > super::MAX_IMAGE_PIXELS {
            return Err("Unsupported image dimensions".into());
        }
        let mut output = std::io::Cursor::new(Vec::new());
        let mut size = (w, h);
        let max = MAX_IMAGE_WIDTH_OR_HEIGHT as u32;
        let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
            .into_decoder()
            .map_err(|e| e.to_string())?;
        let orientation = decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let (bytes, mime) = if format == ImageFormat::Gif
            || (orientation == image::metadata::Orientation::NoTransforms
                && w.max(h) <= max
                && matches!(
                    format,
                    ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
                )) {
            (bytes, format.to_mime_type())
        } else {
            let mut im = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
            im.apply_orientation(orientation);
            if w.max(h) > max {
                im = im.resize(max, max, image::imageops::FilterType::Lanczos3);
            }
            size = (im.width(), im.height());
            let mime = if format == ImageFormat::Jpeg {
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 92)
                    .encode_image(&im.to_rgb8())
                    .map_err(|e| e.to_string())?;
                "image/jpeg"
            } else {
                im.write_to(&mut output, ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                "image/png"
            };
            (output.get_ref().as_slice(), mime)
        };
        if bytes.len() > MAX_IMAGE_FILE_SIZE_BYTES {
            return Err("Image exceeds 4 MB after resizing.".into());
        }
        Ok(Self {
            file: FileData {
                id,
                mime_type: mime.into(),
                data_url: Some(assets::get_data_url(bytes, mime)),
                created: quiet_board::board::mutate::get_updated_timestamp(),
                path: None,
                last_retrieved: None,
                version: None,
                extra: Default::default(),
            },
            width: size.0 as f64,
            height: size.1 as f64,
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
        let a = actions::action_select_all(&self.elements, &AppState::default())
            .app_state
            .unwrap_or_default();
        self.expand_groups(&a.selected_element_ids)
    }
    pub fn copy_style(&self, ids: &Selection) -> CopiedStyle {
        CopiedStyle(actions::action_copy_styles(
            &self.elements,
            &self.state(ids),
        ))
    }
    pub fn paste_style(&mut self, ids: &Selection, style: &CopiedStyle) {
        if let Some(next) = actions::action_paste_styles(
            &self.elements,
            &self.state(ids),
            &style.0,
            &Metrics,
            &Metrics,
        )
        .elements
        {
            self.replace(next);
        }
    }
    pub fn wrap(&mut self, ids: Selection, memory: &mut WrapMemory) -> Selection {
        let a = self.state(&ids);
        if !actions::can_toggle_wrap(&self.elements, &a) {
            return ids;
        }
        let r = actions::action_toggle_wrap(&self.elements, &a, memory, &Metrics, &Metrics);
        if let Some(next) = r.elements {
            self.replace(next);
        }
        r.app_state.map_or(ids, |a| a.selected_element_ids)
    }
    pub fn duplicate_at_origin(&mut self, ids: &Selection) -> Selection {
        let result = actions::duplicate_with_offset(&self.elements, &self.state(ids), &Metrics, 0.);
        if let Some(es) = result.elements {
            self.replace(es);
        }
        result
            .app_state
            .map(|a| self.expand_groups(&a.selected_element_ids))
            .unwrap_or_default()
    }
    pub fn fit_view(
        &self,
        selection: &Selection,
        canvas: viewport::Canvas,
        fill: bool,
    ) -> viewport::Viewport {
        let app = self.state(selection);
        let offsets = Some(viewport::Offsets {
            left: 32.,
            right: 32.,
            top: 72.,
            bottom: 72.,
        });
        let result = if selection.is_empty() {
            actions::action_zoom_to_fit(&self.elements, &app, canvas, offsets, None)
        } else if fill {
            actions::action_zoom_to_fit_selection(&self.elements, &app, canvas, offsets, None)
        } else {
            actions::action_zoom_to_fit_selection_in_viewport(
                &self.elements,
                &app,
                canvas,
                offsets,
                None,
            )
        };
        result.app_state.unwrap_or_default().viewport()
    }
    pub fn erase(&mut self, ids: &Selection) {
        let mut scene = Scene::new((*self.elements).clone());
        if quiet_board::board::eraser::erase_elements(&mut scene, &ids.iter().cloned().collect()) {
            self.replace(scene.into_elements());
        }
    }
    pub fn faded(&self, ids: &Selection) -> Self {
        let mut scene = self.clone();
        for e in Arc::make_mut(&mut scene.elements)
            .iter_mut()
            .filter(|e| ids.contains(&e.id))
        {
            e.opacity = ELEMENT_READY_TO_ERASE_OPACITY;
        }
        scene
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
            Edit::SelectFrameContents | Edit::RemoveFrameContents => {
                actions::is_single_frame_selected(&self.elements, &self.state(ids))
            }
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
        let h = &Metrics;
        if ids.is_empty() && op != UnlockAll {
            return ids;
        }
        let result = match op {
            FlipH => action_flip_horizontal(es, &a, &Metrics, h),
            FlipV => action_flip_vertical(es, &a, &Metrics, h),
            GrowFont => action_increase_font_size(es, &a, &Metrics, h),
            ShrinkFont => action_decrease_font_size(es, &a, &Metrics, h),
            SelectFrameContents => action_select_all_elements_in_frame(es, &a),
            RemoveFrameContents => action_remove_all_elements_from_frame(es, &a),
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
        use actions::*;
        let a = self.state(ids);
        let es = &self.elements;
        let result = match prop {
            Property::Stroke(c) => action_change_stroke_color(es, &a, c),
            Property::Background(c) => action_change_background_color(es, &a, c),
            Property::Width(w) => action_change_stroke_width(es, &a, width_key(*w)),
            Property::Fill(v) => action_change_fill_style(es, &a, *v),
            Property::Pattern(v) => action_change_stroke_style(es, &a, *v),
            Property::Opacity(v) => action_change_opacity(es, &a, *v),
        };
        if let Some(next) = result.elements {
            self.replace(next);
        }
    }
    pub fn change_arrow(&mut self, id: &str, kind: ArrowType) {
        let a = self.state(&[id.to_string()].into());
        if let Some(es) = actions::action_change_arrow_type(&self.elements, &a, kind).elements {
            self.replace(es);
        }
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
        self.start_text(id, at, style).commit(self, &value)
    }
    fn start_text(&self, id: Option<&str>, at: Point, style: &Style) -> TextDraft {
        let mut draft = self.clone();
        let existing = id.filter(|id| self.text(id).is_some());
        let text = existing
            .map(str::to_owned)
            .unwrap_or_else(|| draft.label(id, at, String::new()));
        if existing.is_none() {
            let mut scene = Scene::new((*draft.elements).clone());
            scene.mutate_element(&text, true, |e| {
                e.stroke_color = style.0.stroke_color.clone();
                e.opacity = style.0.opacity;
            });
            if let Some(parent) = id {
                bind_text_to_container(&mut scene, &text, parent, &Metrics);
            }
            draft.replace(scene.into_elements());
            if id.is_none() {
                draft.join_frame(&text);
            }
        }
        let scene = Scene::new((*draft.elements).clone());
        let session = text_edit::TextEditSession::new(&scene, &text, existing.is_some());
        TextDraft {
            scene,
            max_width: f64::INFINITY,
            repaint: session.is_existing_element || session.container_id.is_some(),
            session,
        }
    }
    pub fn text_tool_target(&self, id: &str, p: Point, disable_binding: bool) -> Option<String> {
        let e = self.elements.iter().find(|e| e.id == id)?;
        if e.is_text() {
            return Some(id.to_owned());
        }
        if disable_binding || !e.is_text_bindable_container(false) || e.has_bound_text() {
            return None;
        }
        let [x, y] =
            quiet_board::board::text::get_container_center(e, &array_to_map(&self.elements));
        ((p[0] - x).hypot(p[1] - y) < TEXT_TO_CENTER_SNAP_THRESHOLD).then(|| id.to_owned())
    }
    pub fn edit_label(
        &self,
        id: Option<&str>,
        point: Point,
        style: &Style,
        width: f64,
        zoom: f64,
    ) -> TextDraft {
        let at = if id.is_none() {
            text_edit::new_free_text_position(
                point[0],
                point[1],
                DEFAULT_FONT_SIZE,
                quiet_board::board::text_measure::get_line_height(DEFAULT_FONT_FAMILY),
                self.grid.then_some(self.grid_size),
            )
        } else {
            point
        };
        let mut draft = self.start_text(id, at, style);
        draft.max_width = text_edit::get_max_text_width(
            width,
            TEXT_VIEWPORT_PADDING,
            TEXT_VIEWPORT_PADDING,
            zoom,
        );
        draft
    }
    pub fn copy(&self, ids: &Selection) -> String {
        let selected = clipboard::get_elements_to_copy(&self.elements, &self.state(ids));
        clipboard::serialize_as_clipboard_json(&selected, Some(&self.files))
    }
    pub fn paste(&mut self, text: &str, at: Point, style: &Style) -> Selection {
        self.paste_at(text, at, style, false, 800.)
    }
    pub fn paste_at(
        &mut self,
        text: &str,
        at: Point,
        style: &Style,
        plain: bool,
        width: f64,
    ) -> Selection {
        if !plain
            && let Ok(data) = serde_json::from_str::<Value>(text)
            && data["type"] == "excalidraw/clipboard"
        {
            let mut elements = clipboard::restore_pasted_elements(&data["elements"]);
            elements.retain(|e| !e.is_deleted);
            let files = restore::restore_files(data.get("files"));
            let mut scene = Scene::new((*self.elements).clone());
            let frame = self.frame_at(at);
            let opts = clipboard::PasteOpts {
                scene_point: at,
                grid_size: self.grid.then_some(self.grid_size),
                retain_seed: true,
                preserve_frame_children_order: true,
                top_layer_frame: frame.as_deref(),
                whole: false,
                measure: &Metrics,
                hooks: &Metrics,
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
        let pasted = clipboard::text_elements_from_paste(
            text,
            plain,
            at,
            &style.app(),
            width,
            &Metrics,
            &|p| self.frame_at(p),
        );
        self.add_batch(pasted)
    }
    fn frame_at(&self, at: Point) -> Option<String> {
        self.elements
            .iter()
            .zip(self.bounds.iter())
            .rev()
            .find(|(e, b)| {
                !e.is_deleted
                    && !e.locked
                    && e.is_frame_like()
                    && at[0] >= b[0]
                    && at[0] <= b[2]
                    && at[1] >= b[1]
                    && at[1] <= b[3]
            })
            .map(|(e, _)| e.id.clone())
    }
    pub fn picture(&mut self, image: Picture, at: Point) -> String {
        self.pictures(vec![image], at, 1120., 1.)
            .pop_first()
            .unwrap()
    }
    pub fn pictures(
        &mut self,
        images: Vec<Picture>,
        at: Point,
        height: f64,
        zoom: f64,
    ) -> Selection {
        let frame = self.frame_at(at);
        let units: Vec<_> = images
            .into_iter()
            .map(
                |Picture {
                     file,
                     width,
                     height: h,
                 }| {
                    let ph = assets::new_image_placeholder(
                        &AppState::default(),
                        at[0],
                        at[1],
                        None,
                        frame.clone(),
                    );
                    let mut e = assets::initialize_image_element(
                        &ph,
                        &file.id,
                        Some((width, h)),
                        height,
                        zoom,
                    );
                    if let Some(i) = e.image_mut() {
                        i.status = ImageStatus::Saved;
                    }
                    let files = Arc::make_mut(&mut self.files);
                    if !files.get(&file.id).is_some_and(FileData::has_inline_data) {
                        files.insert(file.id.clone(), file);
                    }
                    vec![e]
                },
            )
            .collect();
        self.add_batch(assets::position_elements_on_grid(
            &units,
            at[0],
            at[1],
            50. / zoom,
        ))
    }
    pub(super) fn capture_frame(&mut self, id: &str) {
        let Some(f) = self.elements.iter().find(|e| e.id == id) else {
            return;
        };
        let ids: Vec<_> =
            frame::get_elements_in_new_frame(&self.elements, f, &array_to_map(&self.elements))
                .iter()
                .map(|e| e.id.clone())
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
            stroke_width: actions::get_stroke_width_key_for_element(e)
                .map_or(e.stroke_width, |w| w.stroke_width(false)),
            stroke_style: e.stroke_style,
            fill_style: e.fill_style,
            opacity: e.opacity,
            ..Default::default()
        }))
    }
    pub fn export(&self, svg: bool) -> Result<Vec<u8>, String> {
        let area = self.extent();
        if svg {
            quiet_board::board::text_measure::set_font_source(fonts::bundled);
            return Ok(self.svg(area, SvgExportOpts::default()).into_bytes());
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

pub struct ConnectorPreview {
    drag: DragPreview,
    ids: Vec<String>,
    layer: Drawing,
    delta: Point,
}

impl ConnectorPreview {
    pub fn at(&mut self, delta: Point) -> &Drawing {
        if delta != self.delta {
            self.drag.move_to(delta);
            self.delta = delta;
            self.update_layer();
        }
        &self.layer
    }
    fn update_layer(&mut self) {
        let scene = &self.drag.scene;
        let elements = self
            .ids
            .iter()
            .filter_map(|id| {
                let mut element = scene.get_non_deleted_element(id)?.clone();
                if let Some(frame) = element
                    .frame_id
                    .take()
                    .and_then(|id| scene.get_non_deleted_element(&id))
                {
                    element.opacity *= frame.opacity.clamp(0., 100.) / 100.;
                }
                Some(element)
            })
            .collect();
        self.layer.replace(elements);
    }
}

impl Drawing {
    pub fn drag_layers(&self, ids: &Selection) -> (Self, Self, Option<ConnectorPreview>) {
        let selected = |e: &Element| {
            ids.contains(&e.id) || e.frame_id.as_ref().is_some_and(|id| ids.contains(id))
        };
        let picked: Vec<_> = self
            .elements
            .iter()
            .filter(|e| !e.is_deleted && selected(e))
            .collect();
        let mut arrows = quiet_board::board::binding::get_frame_arrow_ids_to_reattach(&picked);
        for e in &picked {
            for bound in e.bound_elements.iter().flatten() {
                if bound.kind == quiet_board::board::types::BoundType::Arrow
                    && !ids.contains(&bound.id)
                {
                    arrows.insert(bound.id.clone());
                }
            }
        }
        let moved: Selection = picked.iter().map(|e| e.id.clone()).collect();
        let mut rest = Vec::new();
        let mut moving = Vec::new();
        let mut live = Vec::new();
        for e in self.elements.iter().filter(|e| !e.is_deleted) {
            let owner = e.container_id().unwrap_or(&e.id);
            if arrows.contains(owner) {
                live.push(e.id.clone());
            } else if moved.contains(owner) || selected(e) {
                moving.push(e.clone());
            } else {
                rest.push(e.clone());
            }
        }
        let mut below = self.clone();
        below.replace(rest);
        let mut layer = self.clone();
        layer.transparent = true;
        layer.replace(moving);
        let connectors = (!live.is_empty()).then(|| {
            let mut preview = ConnectorPreview {
                drag: DragPreview::new(self, ids),
                ids: live,
                layer: layer.clone(),
                delta: [0., 0.],
            };
            preview.update_layer();
            preview
        });
        (below, layer, connectors)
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

pub fn drawing_fonts() -> impl Iterator<Item = &'static [u8]> {
    [font_family::EXCALIFONT, font_family::VIRGIL]
        .into_iter()
        .filter_map(fonts::bundled)
}

pub struct TextDraft {
    scene: Scene,
    session: text_edit::TextEditSession,
    max_width: f64,
    repaint: bool,
}

impl TextDraft {
    pub fn set_width(&mut self, end_x: f64, zoom: f64) {
        let id = &self.session.element_id;
        let Some(t) = self.scene.get_element(id) else {
            return;
        };
        let x = t.x;
        quiet_board::board::drag::drag_new_text_element(
            &mut self.scene,
            id,
            x,
            0.,
            end_x,
            None,
            zoom,
            &Metrics,
            true,
        );
    }
    pub fn caret(layout: &EditorLayout, value: &str, at: Point) -> usize {
        text_edit::caret_index_at(&Metrics, &layout.text, value, at, layout.wraps)
    }
    pub fn width(&self, layout: &EditorLayout) -> f64 {
        let Some(container) = self
            .session
            .container_id
            .as_deref()
            .and_then(|id| self.scene.get_element(id))
        else {
            return layout.text.width;
        };
        quiet_board::board::text::get_bound_text_max_width(
            container,
            self.scene.get_element(&self.session.element_id),
        )
        .max(layout.text.width)
    }
    pub fn family(layout: &EditorLayout) -> &'static str {
        quiet_board::board::text_measure::font_family_name(layout.font.family).unwrap_or("Arial")
    }
    pub fn ink(layout: &EditorLayout, dark: bool) -> [u8; 4] {
        let c = quiet_board::board::display::theme_color(
            quiet_board::board::color::color_or_black(&layout.color),
            ElementType::Text,
            dark,
        );
        [c.r, c.g, c.b, (c.a as f64 * layout.opacity) as u8]
    }
    pub fn update(&mut self, value: &str) -> Option<EditorLayout> {
        let view = text_edit::EditView {
            viewport: viewport::Viewport {
                scroll_x: 0.,
                scroll_y: 0.,
                zoom: 1.,
            },
            canvas: Default::default(),
        };
        let result =
            self.session
                .on_change(&mut self.scene, &Metrics, value, self.max_width, &view);
        for id in result
            .style
            .resized_containers
            .iter()
            .chain(result.sticky_container.iter())
        {
            self.repaint = true;
            quiet_board::board::binding::update_bound_elements(
                id,
                &mut self.scene,
                &Default::default(),
                &Metrics,
            );
        }
        result.style.layout
    }
    pub fn backdrop(&mut self, drawing: &Drawing) -> Option<Drawing> {
        if !std::mem::take(&mut self.repaint) {
            return None;
        }
        let mut preview = drawing.clone();
        let mut elements = self.scene.elements_including_deleted().to_vec();
        elements[self.scene.get_element_index(&self.session.element_id)?].opacity = 0.;
        preview.replace(elements);
        Some(preview)
    }
    pub fn commit(mut self, drawing: &mut Drawing, value: &str) -> Selection {
        let text = self.session.element_id.clone();
        if value.trim().is_empty() {
            if self.session.is_existing_element {
                drawing.delete([text].into());
            }
            return Selection::new();
        }
        if drawing.text(&text) == Some(value) {
            return drawing.group(text);
        }
        let outcome = self
            .session
            .submit(&mut self.scene, &Metrics, value, true, self.max_width);
        let container = outcome.and_then(|out| out.sticky_container);
        quiet_board::board::binding::update_bound_elements(
            container.as_deref().unwrap_or(&text),
            &mut self.scene,
            &Default::default(),
            &Metrics,
        );
        drawing.replace(self.scene.into_elements());
        drawing.group(text)
    }
}
