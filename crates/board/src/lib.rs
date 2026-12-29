use quiet_board::board::{
    actions,
    app_state::AppState,
    bounds::{BBoxMode, OverlapQuery, elements_overlapping_bbox_with_bounds, get_element_bounds},
    collision::{HitTestArgs, hit_element_itself, is_point_in_element},
    drag::{DragState, drag_selected_elements},
    export_svg::{SvgExportOpts, export_to_svg},
    json::element_to_value,
    mutate::mutate_element,
    new_element::*,
    restore::{self, RestoreOpts},
    scene::Scene,
    selection::should_ignore_element_from_selection,
    text_measure::{Font, Measure},
    types::{Arrowhead, Element, ElementType},
    utils::array_to_map,
};
use resvg::{tiny_skia, usvg};
use serde_json::Value;
use std::{collections::HashMap, path::Path, sync::Arc};
mod edit;
mod fonts;
mod geometry;
pub use edit::*;
use fonts::Metrics;
pub use geometry::*;

pub const EMPTY: &str = r##"{"type":"excalidraw","version":2,"source":"https://github.com/michaelmjhhhh/moonlit","elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##;
const MAX_IMAGE_PIXELS: u64 = 32_000_000;
pub fn is_board(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("excalidraw"))
}
pub type Selection = std::collections::BTreeSet<String>;
pub type Point = [f64; 2];
pub type Rect = [f64; 4];
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Sticky,
    Frame,
}

struct Source {
    raw: Value,
    original: Arc<Vec<Element>>,
    positions: HashMap<String, usize>,
    background: String,
}
#[derive(Clone)]
pub struct Drawing {
    source: Arc<Source>,
    files: Arc<std::collections::BTreeMap<String, quiet_board::board::types::FileData>>,
    elements: Arc<Vec<Element>>,
    bounds: Arc<Vec<Rect>>,
    pub grid: bool,
    pub grid_size: f64,
    pub grid_step: f64,
    readonly: bool,
    transparent: bool,
}
pub struct DragPreview {
    drawing: Drawing,
    scene: Scene,
    state: DragState,
    ids: Vec<String>,
}
impl DragPreview {
    pub fn new(drawing: &Drawing, selected: &Selection) -> Self {
        let scene = Scene::new((*drawing.elements).clone());
        Self {
            drawing: drawing.clone(),
            state: DragState::new(&scene),
            scene,
            ids: drawing
                .elements
                .iter()
                .filter(|e| selected.contains(&e.id))
                .map(|e| e.id.clone())
                .collect(),
        }
    }
    pub fn move_to(&mut self, delta: Point) {
        drag_selected_elements(
            &self.state,
            &self.ids,
            delta,
            &mut self.scene,
            [0., 0.],
            None,
            &Metrics,
        );
    }
    pub fn finish(mut self) -> Drawing {
        self.drawing.replace(self.scene.into_elements());
        self.drawing
    }
}
pub enum Undo {
    Reload(Drawing),
    Edit {
        len: usize,
        changed: Vec<(usize, Element)>,
    },
}

impl Drawing {
    pub fn changes_since(&self, old: &Self) -> Option<Undo> {
        let repaired_image = !Arc::ptr_eq(&old.files, &self.files)
            && old
                .elements
                .iter()
                .filter_map(|e| e.image()?.file_id.as_ref())
                .any(|id| {
                    !old.files.get(id).is_some_and(|f| f.has_inline_data())
                        && self.files.get(id).is_some_and(|f| f.has_inline_data())
                });
        if old.grid != self.grid || repaired_image {
            return Some(Undo::Reload(old.clone()));
        }
        let changed: Vec<_> = old
            .elements
            .iter()
            .enumerate()
            .filter(|(i, e)| self.elements.get(*i) != Some(*e))
            .map(|(i, e)| (i, e.clone()))
            .collect();
        (old.elements.len() != self.elements.len() || !changed.is_empty()).then_some(Undo::Edit {
            len: old.elements.len(),
            changed,
        })
    }
    pub fn apply(&mut self, undo: Undo) -> Undo {
        let (len, changed) = match undo {
            Undo::Reload(previous) => return Undo::Reload(std::mem::replace(self, previous)),
            Undo::Edit { len, changed } => (len, changed),
        };
        let old = self.clone();
        let mut elements = (*self.elements).clone();
        elements.truncate(len);
        for (i, e) in changed {
            if i == elements.len() {
                elements.push(e)
            } else {
                elements[i] = e
            }
        }
        self.replace(elements);
        self.changes_since(&old).expect("nonempty drawing edit")
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let records = raw["elements"]
            .as_array()
            .filter(|_| restore::is_valid_excalidraw_data(&raw))
            .ok_or("Invalid Excalidraw scene")?;
        let elements =
            restore::restore_elements(Some(&raw["elements"]), None, &RestoreOpts::load());
        let positions: HashMap<_, _> = elements
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.clone(), i))
            .collect();
        let mut seen = std::collections::HashSet::new();
        let readonly = !matches!(raw["version"].as_u64(), Some(1 | 2))
            || records.len() != positions.len()
            || records.iter().any(|r| {
                r["id"]
                    .as_str()
                    .is_none_or(|id| !seen.insert(id) || !positions.contains_key(id))
            });
        let files = restore::restore_files(raw.get("files"));
        let state = restore::restore_app_state(raw.get("appState"), None);
        let background = state.view_background_color;
        let elements = Arc::new(elements);
        let mut d = Self {
            source: Arc::new(Source {
                raw,
                original: elements.clone(),
                positions,
                background,
            }),
            files: Arc::new(files),
            elements: Default::default(),
            bounds: Default::default(),
            grid: state.grid_mode_enabled,
            grid_size: state.grid_size,
            grid_step: state.grid_step,
            readonly,
            transparent: false,
        };
        d.set_elements(elements);
        Ok(d)
    }
    pub fn readonly(&self) -> bool {
        self.readonly
    }
    pub fn serialize(&self) -> Result<String, String> {
        if self.readonly {
            return Err("Unsupported drawing format".into());
        }
        let mut raw = self.source.raw.clone();
        if raw["appState"]["gridModeEnabled"]
            .as_bool()
            .unwrap_or(false)
            != self.grid
        {
            if !raw["appState"].is_object() {
                raw["appState"] = serde_json::json!({});
            }
            raw["appState"]["gridModeEnabled"] = self.grid.into();
        }
        let mut records: HashMap<_, _> =
            std::mem::take(raw["elements"].as_array_mut().ok_or("Invalid drawing")?)
                .into_iter()
                .filter_map(|record| Some((record["id"].as_str()?.to_owned(), record)))
                .collect();
        let mut ordered = Vec::new();
        for e in self.elements.iter() {
            if let Some(index) = self.source.positions.get(&e.id) {
                let old = &self.source.original[*index];
                if e.is_deleted && !old.is_deleted {
                    continue;
                }
                let mut record = records.remove(&e.id).ok_or("Invalid drawing element")?;
                if e != old {
                    let after = element_to_value(e);
                    patch_record(&mut record, &element_to_value(old), &after);
                    if (old.x, old.y, old.width, old.height, old.points())
                        != (e.x, e.y, e.width, e.height, e.points())
                    {
                        for key in ["x", "y", "width", "height", "points"] {
                            if let Some(value) = after.get(key) {
                                record[key] = value.clone();
                            }
                        }
                    }
                }
                ordered.push(record);
            } else if !e.is_deleted {
                ordered.push(element_to_value(e));
            }
            if !e.is_deleted
                && let Some(id) = e.image().and_then(|im| im.file_id.as_ref())
                && let Some(file) = self.files.get(id)
                && (raw["files"].get(id).is_none()
                    || (file.has_inline_data()
                        && raw["files"][id]["dataURL"]
                            .as_str()
                            .is_none_or(str::is_empty)))
            {
                if !raw["files"].is_object() {
                    raw["files"] = serde_json::json!({});
                }
                if let Some(record) = raw["files"][id].as_object_mut()
                    && let Some(data) = &file.data_url
                {
                    record.insert("dataURL".into(), data.clone().into());
                    record.insert("mimeType".into(), file.mime_type.clone().into());
                } else {
                    raw["files"][id] =
                        serde_json::from_str(&quiet_board::board::json::file_to_json(file))
                            .map_err(|e| e.to_string())?;
                }
            }
        }
        raw["elements"] = Value::Array(ordered);
        serde_json::to_string_pretty(&raw)
            .map(|s| s + "\n")
            .map_err(|e| e.to_string())
    }
    pub fn same_source(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
    }
    pub fn same_snapshot(&self, other: &Self) -> bool {
        self.grid == other.grid && Arc::ptr_eq(&self.elements, &other.elements)
    }
    fn replace(&mut self, elements: Vec<Element>) {
        self.set_elements(Arc::new(elements));
    }
    fn set_elements(&mut self, elements: Arc<Vec<Element>>) {
        let map = array_to_map(&elements);
        self.bounds = Arc::new(
            elements
                .iter()
                .map(|e| get_element_bounds(e, &map, false))
                .collect(),
        );
        self.elements = elements;
    }
    pub fn is_empty(&self) -> bool {
        self.elements.iter().all(|e| e.is_deleted)
    }
    pub fn extent(&self) -> Rect {
        self.padded_bounds(|e| if e.is_frame_like() { 36. } else { 12. })
    }
    pub fn layer_extent(&self) -> Rect {
        self.padded_bounds(paint_padding)
    }
    fn padded_bounds(&self, padding: impl Fn(&Element) -> f64) -> Rect {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for (e, r) in self
            .elements
            .iter()
            .zip(self.bounds.iter())
            .filter(|(e, _)| !e.is_deleted)
        {
            let pad = padding(e);
            for i in 0..2 {
                b[i] = b[i].min(r[i] - pad);
                b[i + 2] = b[i + 2].max(r[i + 2] + pad)
            }
        }
        if b[0].is_finite() {
            b
        } else {
            [-240., -160., 240., 160.]
        }
    }
    pub fn bounds(&self, id: &str) -> Option<Rect> {
        self.elements
            .iter()
            .position(|e| e.id == id && !e.is_deleted)
            .map(|i| self.bounds[i])
    }
    pub fn select_in(&self, bounds: Rect) -> Selection {
        let ignore = |e: &Element| e.is_deleted || should_ignore_element_from_selection(e);
        let query = OverlapQuery {
            bounds,
            mode: BBoxMode::Contain,
            exclude_elements_in_frames: true,
            ignore: Some(&ignore),
            include_stroke: true,
        };
        let selected = elements_overlapping_bbox_with_bounds(
            &self.elements,
            &array_to_map(&self.elements),
            &query,
            &self.bounds,
        )
        .into_iter()
        .map(|e| e.id.clone())
        .collect();
        self.expand_groups(&selected)
    }

    pub fn selected_bounds<'a>(
        &'a self,
        selected: &'a Selection,
    ) -> impl Iterator<Item = Rect> + 'a {
        self.elements
            .iter()
            .zip(self.bounds.iter())
            .filter_map(|(e, b)| (!e.is_deleted && selected.contains(&e.id)).then_some(*b))
    }

    pub fn selection_target(&self, id: String) -> String {
        self.elements
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.container_id())
            .map(str::to_owned)
            .unwrap_or(id)
    }

    pub fn hit(&self, p: Point, t: f64) -> Option<String> {
        let map = array_to_map(&self.elements);
        let mut interior = None;
        for (e, b) in self.elements.iter().zip(self.bounds.iter()).rev() {
            if e.is_deleted
                || e.locked
                || e.container_id()
                    .and_then(|id| map.get(id))
                    .is_some_and(|c| c.locked)
                || p[0] < b[0] - t
                || p[0] > b[2] + t
                || p[1] < b[1] - t
                || p[1] > b[3] + t
            {
                continue;
            }
            if hit_element_itself(&HitTestArgs::new(p, e, t, &map)) {
                return Some(e.id.clone());
            }
            if interior.is_none()
                && matches!(
                    e.ty(),
                    ElementType::Rectangle | ElementType::Ellipse | ElementType::Diamond
                )
                && is_point_in_element(p, e, &map)
            {
                interior = Some(e.id.clone());
            }
        }
        interior
    }
    fn add(&mut self, mut e: Element) -> String {
        let id = e.id.clone();
        let els = Arc::make_mut(&mut self.elements);
        e.index = quiet_board::order_key::generate_key_between(
            els.last().and_then(|e| e.index.as_deref()),
            None,
        )
        .ok();
        Arc::make_mut(&mut self.bounds).push(get_element_bounds(&e, &array_to_map(els), false));
        els.push(e);
        id
    }
    fn add_batch(&mut self, elements: Vec<Element>) -> Selection {
        if elements.is_empty() {
            return Selection::new();
        }
        let mut ids = Selection::new();
        let mut next = (*self.elements).clone();
        for mut element in elements {
            element.index = quiet_board::order_key::generate_key_between(
                next.last().and_then(|e| e.index.as_deref()),
                None,
            )
            .ok();
            ids.insert(element.id.clone());
            next.push(element);
        }
        self.replace(next);
        ids
    }
    pub fn draw(&mut self, kind: Shape, points: &[Point]) -> String {
        self.draw_with(kind, points, &Style::default(), 1.)
    }
    pub fn draw_with(&mut self, kind: Shape, points: &[Point], style: &Style, zoom: f64) -> String {
        let [x, y] = points[0];
        let [a, b] = *points.last().unwrap();
        let mut o = ElementOpts::at(x, y);
        style.configure(&mut o);
        use quiet_board::board::{
            consts::FrameStyle,
            types::{Roundness, roundness},
        };
        if !matches!(kind, Shape::Pen | Shape::Frame) {
            o.roundness = Some(Roundness {
                kind: if kind == Shape::Rect {
                    roundness::ADAPTIVE_RADIUS
                } else {
                    roundness::PROPORTIONAL_RADIUS
                },
                value: None,
            });
        }
        if kind == Shape::Pen {
            o.stroke_width *= 0.5;
        }
        let line: Vec<_> = points.iter().map(|p| [p[0] - x, p[1] - y]).collect();
        (o.width, o.height) = quiet_board::board::utils::get_size_from_points(&line);
        let e = match kind {
            Shape::Arrow => new_arrow_element(o, line, None, Some(Arrowhead::Arrow), false, None),
            Shape::Line => new_linear_element(o, line, None),
            Shape::Pen => new_free_draw_element(o, line, vec![], true, None),
            _ => {
                o.x = x.min(a);
                o.y = y.min(b);
                match kind {
                    Shape::Sticky => new_sticky_note_element(o, None),
                    Shape::Frame => new_frame_element(
                        ElementOpts {
                            stroke_color: FrameStyle::STROKE_COLOR.into(),
                            stroke_width: FrameStyle::STROKE_WIDTH,
                            roughness: 0.,
                            background_color: "transparent".into(),
                            ..o
                        },
                        None,
                    ),
                    _ => new_element(
                        match kind {
                            Shape::Ellipse => ElementType::Ellipse,
                            Shape::Diamond => ElementType::Diamond,
                            _ => ElementType::Rectangle,
                        },
                        o,
                    ),
                }
            }
        };
        let id = self.add(e);
        if kind == Shape::Arrow {
            self.bind_endpoints(&id, &[(true, points[0]), (false, [a, b])], zoom);
        }
        if kind == Shape::Frame {
            self.capture_frame(&id);
        } else {
            self.join_frame(&id);
        }
        id
    }
    pub fn text(&self, id: &str) -> Option<&str> {
        self.elements
            .iter()
            .find(|e| e.id == id)?
            .text()
            .map(|t| t.original_text.as_str())
    }
    pub fn label(&mut self, id: Option<&str>, [x, y]: Point, text: String) -> String {
        use quiet_board::board::text::{redraw_text_bounding_box, refresh_text_dimensions};
        let Some(i) = self
            .elements
            .iter()
            .position(|e| Some(e.id.as_str()) == id && e.is_text() && !e.is_deleted)
        else {
            return self.add(new_text_element(
                TextOpts {
                    text,
                    ..Default::default()
                },
                ElementOpts::at(x, y),
                &Metrics,
            ));
        };
        let old = &self.elements[i];
        let id = old.id.clone();
        if self.text(&id) == Some(&text) {
            return id;
        }
        let mut els = (*self.elements).clone();
        if let Some(container) = old.container_id() {
            mutate_element(&mut els[i], |e| {
                let t = e.text_mut().unwrap();
                t.text = text.clone();
                t.original_text = text;
            });
            let label = els[i].clone();
            redraw_text_bounding_box(&mut els, &label, Some(container), &Metrics);
        } else if let Some(dims) = refresh_text_dimensions(
            old,
            None,
            &array_to_map(&self.elements),
            Some(&text),
            None,
            &Metrics,
        ) {
            mutate_element(&mut els[i], |e| {
                dims.apply(e);
                e.text_mut().unwrap().original_text = text;
            });
        }
        self.replace(els);
        id
    }
    pub fn nudge(&mut self, selected: &Selection, direction: Point, shift: bool) {
        use quiet_board::board::consts::{
            ELEMENT_SHIFT_TRANSLATE_AMOUNT, ELEMENT_TRANSLATE_AMOUNT,
        };
        let step = match (self.grid, shift) {
            (true, false) => self.grid_size,
            (false, true) => ELEMENT_SHIFT_TRANSLATE_AMOUNT,
            _ => ELEMENT_TRANSLATE_AMOUNT,
        };
        let mut scene = Scene::new((*self.elements).clone());
        quiet_board::board::drag::nudge(
            &mut scene,
            selected,
            [direction[0] * step, direction[1] * step],
            &Metrics,
        );
        self.replace(scene.into_elements());
    }
    pub fn translate(&mut self, selected: &Selection, delta: Point) {
        let mut drag = DragPreview::new(self, selected);
        drag.move_to(delta);
        *self = drag.finish();
    }
    pub fn delete(&mut self, selected: Selection) {
        let a = AppState {
            selected_element_ids: selected,
            ..Default::default()
        };
        if let Some(els) = actions::action_delete_selected(&self.elements, &a, false).elements {
            self.replace(els)
        }
    }
    pub fn background(&self, dark: bool) -> [u8; 4] {
        let c = quiet_board::board::display::canvas_color(&self.source.background, dark);
        [c.r, c.g, c.b, c.a]
    }
    pub fn render(&self, area: Rect, scale: f64, dark: bool) -> Option<image::Frame> {
        let [x, y, r, b] = area;
        let longest = (r - x).max(b - y);
        let k = scale.min(3072. / longest);
        let w = ((r - x) * k).ceil() as u32;
        let h = ((b - y) * k).ceil() as u32;
        let pix = self.pixmap(area, k, w, h, dark)?;
        let mut data = pix.take();
        for px in data.as_chunks_mut::<4>().0 {
            let [r, g, b, a] = *px;
            if a != 0
                && a != 255
                && let Some(pixel) = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a)
            {
                let color = pixel.demultiply();
                *px = [color.blue(), color.green(), color.red(), a];
            } else {
                px.swap(0, 2);
            }
        }
        Some(image::Frame::new(image::RgbaImage::from_raw(w, h, data)?))
    }
    pub fn export_tree(&self) -> Result<usvg::Tree, String> {
        if self.is_empty() {
            return Err("This drawing has no visible elements.".into());
        }
        let area = self.extent();
        if !area.into_iter().all(f64::is_finite) || area[2] <= area[0] || area[3] <= area[1] {
            return Err("The drawing has invalid dimensions.".into());
        }
        let svg = self.svg(
            area,
            SvgExportOpts {
                inline_fonts: false,
                ..Default::default()
            },
        );
        let mut options = fonts::svg_options();
        options.image_href_resolver.resolve_data = Box::new(resolve_export_image);
        let tree = usvg::Tree::from_str(&svg, &options).map_err(|e| e.to_string())?;
        let images = self
            .elements
            .iter()
            .filter(|e| !e.is_deleted && e.is_image())
            .count();
        if images > 0 && image_count(tree.root()) < images {
            return Err("An image in the drawing is missing or unreadable.".into());
        }
        Ok(tree)
    }
    fn svg(&self, area: Rect, options: SvgExportOpts<'_>) -> String {
        let [x, y, r, b] = area;
        let visible: Vec<_> = self
            .elements
            .iter()
            .zip(self.bounds.iter())
            .filter(|(e, t)| {
                let pad = paint_padding(e);
                !e.is_deleted
                    && (e.is_frame_like()
                        || e.has_bound_text()
                        || e.container_id().is_some()
                        || t[0] <= r + pad && t[1] <= b + pad && t[2] >= x - pad && t[3] >= y - pad)
            })
            .map(|(e, _)| e.clone())
            .collect();
        export_to_svg(
            visible,
            &self.files,
            &Metrics,
            &SvgExportOpts {
                area: Some(area),
                paint_background: options.paint_background && !self.transparent,
                background: self.source.background.clone(),
                ..options
            },
        )
    }
    fn pixmap(&self, area: Rect, k: f64, w: u32, h: u32, dark: bool) -> Option<tiny_skia::Pixmap> {
        let mut pix = tiny_skia::Pixmap::new(w, h)?;
        if !self.transparent {
            let [r, g, b, a] = self.background(dark);
            pix.fill(tiny_skia::Color::from_rgba8(r, g, b, a));
        }
        let svg = self.svg(
            area,
            SvgExportOpts {
                dark,
                inline_fonts: false,
                paint_background: false,
                ..Default::default()
            },
        );
        let opt = fonts::svg_options();
        let tree = usvg::Tree::from_str(&svg, &opt).ok()?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(k as f32, k as f32),
            &mut pix.as_mut(),
        );
        Some(pix)
    }
}

// EXTERNAL(svg): usvg accepts an image header even when the raster payload is truncated.
fn resolve_export_image(
    mime: &str,
    data: Arc<Vec<u8>>,
    options: &usvg::Options,
) -> Option<usvg::ImageKind> {
    use image::ImageDecoder as _;

    let resolve = usvg::ImageHrefResolver::default_data_resolver();
    let Ok(format) = image::guess_format(&data) else {
        return resolve(mime, data, options).filter(|kind| matches!(kind, usvg::ImageKind::SVG(_)));
    };
    let decoder = image::ImageReader::with_format(std::io::Cursor::new(data.as_slice()), format)
        .into_decoder()
        .ok()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
        return None;
    }
    image::DynamicImage::from_decoder(decoder).ok()?;
    resolve(format.to_mime_type(), data, options)
}

fn image_count(group: &usvg::Group) -> usize {
    group
        .children()
        .iter()
        .map(|node| match node {
            usvg::Node::Image(_) => 1,
            usvg::Node::Group(group) => image_count(group),
            _ => 0,
        })
        .sum()
}

fn paint_padding(element: &Element) -> f64 {
    let margin = match element.ty() {
        ElementType::Rectangle | ElementType::Diamond | ElementType::Ellipse => 12.,
        _ => 36.,
    };
    (element.stroke_width * 2.).max(margin)
}

fn patch_record(record: &mut Value, before: &Value, after: &Value) {
    if before == after {
        return;
    }
    if let (Some(fields), Some(old), Some(new)) = (
        record.as_object_mut(),
        before.as_object(),
        after.as_object(),
    ) {
        for key in old.keys().filter(|key| !new.contains_key(*key)) {
            fields.remove(key);
        }
        for (key, value) in new {
            if old.get(key) == Some(value) {
                continue;
            }
            if let (Some(previous), Some(existing)) = (old.get(key), fields.get_mut(key)) {
                patch_record(existing, previous, value);
            } else {
                fields.insert(key.clone(), value.clone());
            }
        }
    } else if let (Some(existing), Some(items)) = (record.as_array(), after.as_array())
        && !items.is_empty()
        && items.iter().all(|item| item["id"].is_string())
    {
        let mut updated = items.clone();
        for item in &mut updated {
            if let Some(original) = existing.iter().find(|e| e["id"] == item["id"]) {
                let mut combined = original.clone();
                if let Some(fields) = combined.as_object_mut() {
                    fields.extend(item.as_object().unwrap().clone());
                    *item = combined;
                }
            }
        }
        *record = Value::Array(updated);
    } else {
        *record = after.clone();
    }
}
