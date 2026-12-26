use quiet_board::board::{
    actions,
    app_state::AppState,
    binding::NoBindingHooks,
    bounds::get_element_bounds,
    collision::{HitTestArgs, hit_element_itself},
    drag::{DragState, drag_selected_elements},
    export_svg::{SvgExportOpts, export_to_svg},
    json::element_to_value,
    mutate::mutate_element,
    new_element::*,
    restore::{self, RestoreOpts},
    scene::Scene,
    text_measure::{Font, Measure},
    types::{Arrowhead, Element, ElementType},
    utils::array_to_map,
};
use resvg::{tiny_skia, usvg};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, LazyLock},
};
pub const EMPTY: &str = r##"{"type":"excalidraw","version":2,"source":"https://github.com/michaelmjhhhh/moonlit","elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##;
pub fn is_board(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("excalidraw"))
}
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
}
struct Metrics;
impl Measure for Metrics {
    fn line_width(&self, text: &str, font: Font) -> f64 {
        text.chars()
            .map(|c| {
                if unicode_width::UnicodeWidthChar::width(c).unwrap_or(1) >= 2 {
                    1.
                } else {
                    0.55
                }
            })
            .sum::<f64>()
            * font.size
    }
}
struct Source {
    raw: Value,
    original: HashMap<String, Element>,
    files: std::collections::BTreeMap<String, quiet_board::board::types::FileData>,
    background: String,
}
#[derive(Clone)]
pub struct Drawing {
    source: Arc<Source>,
    elements: Arc<Vec<Element>>,
    bounds: Arc<Vec<Rect>>,
    readonly: bool,
}
pub struct Undo {
    len: usize,
    changed: Vec<(usize, Element)>,
}

impl Drawing {
    pub fn changes_since(&self, old: &Self) -> Option<Undo> {
        let changed: Vec<_> = old
            .elements
            .iter()
            .enumerate()
            .filter(|(i, e)| self.elements.get(*i) != Some(*e))
            .map(|(i, e)| (i, e.clone()))
            .collect();
        (old.elements.len() != self.elements.len() || !changed.is_empty()).then_some(Undo {
            len: old.elements.len(),
            changed,
        })
    }
    pub fn apply(&mut self, undo: Undo) -> Undo {
        let old = self.clone();
        let mut elements = (*self.elements).clone();
        elements.truncate(undo.len);
        for (i, e) in undo.changed {
            if i == elements.len() {
                elements.push(e)
            } else {
                elements[i] = e
            }
        }
        self.replace(elements);
        self.changes_since(&old).expect("nonempty drawing edit")
    }
    pub fn can_resize(&self, id: &str) -> bool {
        self.elements.iter().any(|e| {
            e.id == id
                && !e.is_deleted
                && e.angle == 0.
                && e.container_id().is_none()
                && !e.is_linear()
                && e.width > 0.
                && e.height > 0.
        })
    }
    pub fn resize(&mut self, id: &str, delta: Point) {
        use quiet_board::board::{
            handles::HandleType,
            resize::{SingleOpts, resize_single_element},
        };
        let Some(e) = self.elements.iter().find(|e| e.id == id) else {
            return;
        };
        let mut scene = Scene::new((*self.elements).clone());
        resize_single_element(
            (e.width + delta[0]).max(8.),
            (e.height + delta[1]).max(8.),
            id,
            e,
            &array_to_map(&self.elements),
            &mut scene,
            HandleType::Se,
            SingleOpts {
                maintain_aspect_ratio: e.is_text() || e.image().is_some(),
                resize_from_center: false,
            },
            &Metrics,
            &NoBindingHooks,
        );
        self.replace(scene.elements_including_deleted().to_vec());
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
        let original: HashMap<_, _> = elements.iter().map(|e| (e.id.clone(), e.clone())).collect();
        let mut seen = std::collections::HashSet::new();
        let readonly = !matches!(raw["version"].as_u64(), Some(1 | 2))
            || records.len() != original.len()
            || records.iter().any(|r| {
                r["id"]
                    .as_str()
                    .is_none_or(|id| !seen.insert(id) || !original.contains_key(id))
            });
        let files = restore::restore_files(raw.get("files"));
        let background =
            restore::restore_app_state(raw.get("appState"), None).view_background_color;
        let mut d = Self {
            source: Arc::new(Source {
                raw,
                original,
                files,
                background,
            }),
            elements: Default::default(),
            bounds: Default::default(),
            readonly,
        };
        d.replace(elements);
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
        let current = array_to_map(&self.elements);
        let records = raw["elements"].as_array_mut().ok_or("Invalid drawing")?;
        records.retain_mut(|record| {
            let Some(id) = record["id"].as_str() else {
                return true;
            };
            let Some(old) = self.source.original.get(id) else {
                return true;
            };
            let Some(&e) = current.get(id) else {
                return old.is_deleted;
            };
            if e.is_deleted && !old.is_deleted {
                return false;
            }
            if e != old {
                let before = element_to_value(old);
                let after = element_to_value(e);
                for (key, value) in after.as_object().unwrap() {
                    if before.get(key) != Some(value) {
                        record[key] = value.clone();
                    }
                }
            }
            true
        });
        records.extend(
            self.elements
                .iter()
                .filter(|e| !e.is_deleted && !self.source.original.contains_key(&e.id))
                .map(element_to_value),
        );
        serde_json::to_string_pretty(&raw)
            .map(|s| s + "\n")
            .map_err(|e| e.to_string())
    }
    fn replace(&mut self, elements: Vec<Element>) {
        let map = array_to_map(&elements);
        self.bounds = Arc::new(
            elements
                .iter()
                .map(|e| get_element_bounds(e, &map, false))
                .collect(),
        );
        self.elements = Arc::new(elements);
    }
    pub fn extent(&self) -> Rect {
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
            let pad = if e.is_frame_like() { 36. } else { 12. };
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
    pub fn hit(&self, p: Point, t: f64) -> Option<String> {
        let map = array_to_map(&self.elements);
        let mut fallback = None;
        for (e, b) in self.elements.iter().zip(self.bounds.iter()).rev() {
            if e.is_deleted
                || e.locked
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
            if !e.is_linear() && !e.is_frame_like() {
                fallback.get_or_insert_with(|| e.id.clone());
            }
        }
        fallback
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
    pub fn draw(&mut self, kind: Shape, points: &[Point]) -> String {
        let [x, y] = points[0];
        let [a, b] = *points.last().unwrap();
        let mut o = ElementOpts::at(x, y);
        let line = vec![[0., 0.], [a - x, b - y]];
        o.width = (a - x).abs();
        o.height = (b - y).abs();
        let e = match kind {
            Shape::Arrow => new_arrow_element(o, line, None, Some(Arrowhead::Arrow), false, None),
            Shape::Line => new_linear_element(o, line, None),
            Shape::Pen => {
                let pts: Vec<_> = points.iter().map(|p| [p[0] - x, p[1] - y]).collect();
                for i in 0..2 {
                    let (min, max) = pts
                        .iter()
                        .fold((0f64, 0f64), |(l, h), p| (l.min(p[i]), h.max(p[i])));
                    if i == 0 {
                        o.width = max - min
                    } else {
                        o.height = max - min
                    }
                }
                new_free_draw_element(o, pts, vec![], true, None)
            }
            _ => {
                o.x = x.min(a);
                o.y = y.min(b);
                new_element(
                    match kind {
                        Shape::Ellipse => ElementType::Ellipse,
                        Shape::Diamond => ElementType::Diamond,
                        _ => ElementType::Rectangle,
                    },
                    o,
                )
            }
        };
        self.add(e)
    }
    pub fn text(&self, id: &str) -> Option<&str> {
        self.elements
            .iter()
            .find(|e| e.id == id)?
            .text()
            .map(|t| t.original_text.as_str())
    }
    pub fn label(&mut self, id: Option<&str>, [x, y]: Point, text: String) -> String {
        let mut opts = TextOpts {
            text,
            ..Default::default()
        };
        if let Some(i) = self
            .elements
            .iter()
            .position(|e| Some(e.id.as_str()) == id && e.is_text())
        {
            let mut els = (*self.elements).clone();
            let e = &mut els[i];
            let t = e.text().unwrap();
            opts.font_size = Some(t.font_size);
            opts.font_family = Some(t.font_family);
            opts.line_height = Some(t.line_height);
            let measured = new_text_element(opts, ElementOpts::at(x, y), &Metrics);
            mutate_element(e, |e| {
                e.width = measured.width;
                e.height = measured.height;
                let t = e.text_mut().unwrap();
                t.text = measured.text().unwrap().text.clone();
                t.original_text = t.text.clone()
            });
            let id = e.id.clone();
            self.replace(els);
            id
        } else {
            self.add(new_text_element(opts, ElementOpts::at(x, y), &Metrics))
        }
    }
    pub fn translate(&mut self, id: &str, delta: Point) {
        let mut scene = Scene::new((*self.elements).clone());
        let target = scene
            .get_element(id)
            .and_then(|e| e.container_id())
            .unwrap_or(id)
            .to_string();
        drag_selected_elements(
            &DragState::new(&scene),
            &[target],
            delta,
            &mut scene,
            [0., 0.],
            None,
            &NoBindingHooks,
        );
        self.replace(scene.elements_including_deleted().to_vec());
    }
    pub fn delete(&mut self, id: &str) {
        let a = AppState {
            selected_element_ids: [id.to_string()].into(),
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
        let mut pix = tiny_skia::Pixmap::new(w, h)?;
        let visible: Vec<_> = self
            .elements
            .iter()
            .zip(self.bounds.iter())
            .filter(|(e, t)| {
                e.is_frame_like()
                    || e.has_bound_text()
                    || e.container_id().is_some()
                    || t[0] <= r && t[1] <= b && t[2] >= x && t[3] >= y
            })
            .map(|(e, _)| e.clone())
            .collect();
        let svg = export_to_svg(
            &visible,
            &self.source.files,
            &Metrics,
            &SvgExportOpts {
                area: Some(area),
                background: self.source.background.clone(),
                dark,
                ..Default::default()
            },
        );
        static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            db.load_font_data(
                include_bytes!("../../../patches/quiet-board/Excalifont-Regular.ttf").to_vec(),
            );
            db.load_font_data(
                include_bytes!("../../../patches/quiet-board/Virgil-Regular.ttf").to_vec(),
            );
            db.set_sans_serif_family("Arial");
            Arc::new(db)
        });
        let mut opt = usvg::Options {
            fontdb: FONTS.clone(),
            font_family: "Arial".into(),
            ..Default::default()
        };
        opt.image_href_resolver.resolve_string = Box::new(|_, _| None);
        let tree = usvg::Tree::from_str(&svg, &opt).ok()?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(k as f32, k as f32),
            &mut pix.as_mut(),
        );
        let mut data = pix.take();
        for px in data.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        Some(image::Frame::new(image::RgbaImage::from_raw(w, h, data)?))
    }
}
