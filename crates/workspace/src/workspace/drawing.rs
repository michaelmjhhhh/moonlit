use super::*;
use gpui_kit::component::input::{Textarea, TextareaState};
mod commands;
mod controls;
use gpui_kit::component::menu::ContextMenuExt as _;
gpui_kit::actions!(
    drawing,
    [DuplicateDrawing, GroupDrawing, UngroupDrawing, LockDrawing]
);
pub(crate) fn shortcuts() -> impl Iterator<Item = (&'static str, &'static str)> {
    TOOLS
        .into_iter()
        .map(|(_, _, label, key)| (label, key))
        .chain([
            ("Insert image", "i"),
            ("Pan while held", "space"),
            ("Fit drawing", "0"),
        ])
}
use board::{Drawing, Edit, Grip, HandleType, Point as XY, Rect, Selection, Shape, SnapLine};
use gpui_kit::component::Selectable as _;
use gpui_kit::{
    BorderStyle, Bounds, ClipboardEntry, ClipboardItem, EventEmitter, KeyDownEvent, KeyUpEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Point, RenderImage, canvas, outline, point, px,
};

impl Workspace {
    pub(super) fn new_board(&mut self, _: &NewBoard, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let dir = self
            .target_directory(cx)
            .unwrap_or_else(|| self.default_directory());
        let path = cx.prompt_for_new_path(&dir, Some("Untitled.excalidraw"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return;
            };
            if !board::is_board(&path) {
                let mut name = path.into_os_string();
                name.push(".excalidraw");
                path = name.into()
            }
            this.update_in(cx, |this, window, cx| {
                if this.is_busy() {
                    return;
                }
                this.create_file(path, true, window, cx);
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn make_board(
        &mut self,
        drawing: Drawing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<BoardView> {
        let view = cx.new(|cx| BoardView::new(drawing, cx));
        view.update(cx, |v, cx| {
            cx.on_blur(&v.focus, window, |v, _, cx| {
                v.space = false;
                if v.gesture.is_some() {
                    v.cancel(cx);
                }
            })
            .detach();
        });
        cx.subscribe_in(&view, window, |this, view, _: &Changed, window, cx| {
            if let Some(tab) = this
                .tabs
                .iter_mut()
                .find(|tab| tab.board.as_ref() == Some(view))
            {
                tab.document
                    .set_drawing_revision(view.read(cx).document_revision());
                tab.text_version += 1;
                this.update_window_title(window);
                cx.notify();
            }
        })
        .detach();
        view
    }
    pub(super) fn refresh_boards(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if tab.board.is_none() {
                tab.preview
                    .update(cx, |preview, cx| preview.refresh_drawings(cx));
            }
        }
    }
}
struct Changed;
impl EventEmitter<Changed> for BoardView {}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Pan,
    Draw(Shape),
    Text,
    Erase,
    Lasso,
}
const TOOLS: [(Tool, AssetIcon, &str, &str); 13] = [
    (Tool::Select, AssetIcon::MousePointer2, "Select", "v"),
    (Tool::Pan, AssetIcon::Hand, "Pan", "h"),
    (Tool::Draw(Shape::Rect), AssetIcon::Square, "Rectangle", "r"),
    (
        Tool::Draw(Shape::Diamond),
        AssetIcon::Diamond,
        "Diamond",
        "d",
    ),
    (
        Tool::Draw(Shape::Ellipse),
        AssetIcon::Circle,
        "Ellipse",
        "o",
    ),
    (
        Tool::Draw(Shape::Arrow),
        AssetIcon::ArrowUpRight,
        "Arrow",
        "a",
    ),
    (Tool::Draw(Shape::Line), AssetIcon::Minus, "Line", "l"),
    (Tool::Draw(Shape::Pen), AssetIcon::Pencil, "Draw", "p"),
    (Tool::Text, AssetIcon::Type, "Text", "t"),
    (
        Tool::Draw(Shape::Sticky),
        AssetIcon::StickyNote,
        "Sticky note",
        "s",
    ),
    (Tool::Draw(Shape::Frame), AssetIcon::Frame, "Frame", "f"),
    (Tool::Lasso, AssetIcon::Lasso, "Lasso", "q"),
    (Tool::Erase, AssetIcon::Eraser, "Eraser", "e"),
];
struct Tile {
    area: Rect,
    image: Arc<RenderImage>,
}
enum GestureKind {
    Pan,
    Move { connected: bool },
    Transform(Grip),
    Erase(board::EraserTrail),
    Lasso(board::LassoTrail, Selection),
    Marquee(Selection),
    Draw,
}
struct Gesture {
    start: XY,
    current: XY,
    points: Vec<XY>,
    kind: GestureKind,
    cache: board::SnapCache,
    guides: Vec<SnapLine>,
}
pub(super) struct BoardView {
    pub(super) drawing: Drawing,
    pub(super) focus: FocusHandle,
    pub(super) busy: bool,
    tool: Tool,
    space: bool,
    style: board::Style,
    styles_open: bool,
    editing: Option<commands::TextEdit>,
    drag_task: Option<Task<()>>,
    layers: Option<(Tile, Tile)>,
    landed: Option<XY>,
    preview: Option<Drawing>,
    selected: Selection,
    gesture: Option<Gesture>,
    revision: u64,
    next_revision: u64,
    undo: Vec<(u64, board::Undo)>,
    redo: Vec<(u64, board::Undo)>,
    bounds: Bounds<Pixels>,
    center: XY,
    zoom: f64,
    dark: bool,
    tile: Option<Tile>,
    task: Option<Task<()>>,
    failed: bool,
    pending_view: bool,
}
fn pair(p: Point<Pixels>) -> XY {
    [f32::from(p.x) as f64, f32::from(p.y) as f64]
}
fn marquee(a: XY, b: XY) -> Rect {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    ]
}
fn minus(a: XY, b: XY) -> XY {
    [a[0] - b[0], a[1] - b[1]]
}
impl BoardView {
    fn new(drawing: Drawing, cx: &mut Context<Self>) -> Self {
        cx.on_release(|v, cx| {
            v.discard_tile(cx);
            v.clear_drag(cx);
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            drawing,
            busy: false,
            tool: Tool::Select,
            space: false,
            style: Default::default(),
            styles_open: false,
            editing: None,
            drag_task: None,
            layers: None,
            landed: None,
            preview: None,
            selected: Selection::new(),
            gesture: None,
            revision: 0,
            next_revision: 1,
            undo: vec![],
            redo: vec![],
            bounds: Bounds::default(),
            center: [0.; 2],
            zoom: 1.,
            dark: cx.theme().is_dark(),
            tile: None,
            task: None,
            failed: false,
            pending_view: false,
        }
    }
    fn discard_tile(&mut self, cx: &mut App) {
        if let Some(t) = self.tile.take() {
            cx.defer(move |cx| cx.drop_image(t.image, None));
        }
    }
    pub(super) fn reload(&mut self, d: Drawing, cx: &mut Context<Self>) {
        self.task = None;
        self.clear_drag(cx);
        self.editing = None;
        self.drawing = d;
        self.undo.clear();
        self.tool = Tool::Select;
        self.redo.clear();
        self.selected.clear();
        self.gesture = None;
        self.discard_tile(cx);
        self.fit(cx)
    }
    fn size(&self) -> XY {
        pair(point(self.bounds.size.width, self.bounds.size.height))
    }
    fn fit(&mut self, cx: &mut Context<Self>) {
        let [x, y, r, b] = self.drawing.extent();
        let [w, h] = self.size();
        self.center = [(x + r) / 2., (y + b) / 2.];
        self.zoom = ((w - 64.) / (r - x))
            .min((h - 144.) / (b - y))
            .clamp(0.001, 1.);
        self.refresh(false, cx)
    }
    fn screen(&self, p: XY) -> Point<Pixels> {
        let [x, y] = minus(p, self.center);
        self.bounds.center() + point(px((x * self.zoom) as f32), px((y * self.zoom) as f32))
    }
    fn world(&self, p: Point<Pixels>) -> XY {
        let [x, y] = pair(p - self.bounds.center());
        [
            self.center[0] + x / self.zoom,
            self.center[1] + y / self.zoom,
        ]
    }
    fn zoom_by(&mut self, f: f64, p: Point<Pixels>, cx: &mut Context<Self>) {
        let old = self.world(p);
        self.zoom = (self.zoom * f).clamp(0.001, 20.);
        self.center = minus(self.center, minus(self.world(p), old));
        self.refresh(true, cx)
    }
    fn refresh(&mut self, delay: bool, cx: &mut Context<Self>) {
        cx.notify();
        if self.task.is_some() {
            self.pending_view = true;
            return;
        }
        self.pending_view = false;
        self.task = Some(cx.spawn(async move |this, cx| {
            if delay {
                cx.background_executor()
                    .timer(Duration::from_millis(45))
                    .await;
            }
            let Ok((drawing, area, scale, dark, revision)) = this.update(cx, |v, _| {
                v.pending_view = false;
                let [w, h] = v.size();
                let [x, y] = v.center;
                let (dx, dy) = (w * 0.65 / v.zoom, h * 0.65 / v.zoom);
                (
                    v.preview.as_ref().unwrap_or(&v.drawing).clone(),
                    [x - dx, y - dy, x + dx, y + dy],
                    v.zoom * 2.,
                    v.dark,
                    v.revision,
                )
            }) else {
                return;
            };
            let frame = cx
                .background_spawn(async move { drawing.render(area, scale, dark) })
                .await;
            this.update(cx, |v, cx| {
                v.task = None;
                if revision != v.revision || dark != v.dark {
                    v.refresh(false, cx);
                    return;
                }
                if v.landed.is_some() {
                    v.clear_drag(cx);
                }
                v.discard_tile(cx);
                v.failed = frame.is_none();
                v.tile = frame.map(|f| Tile {
                    area,
                    image: Arc::new(RenderImage::new([f])),
                });
                if v.pending_view {
                    v.refresh(v.preview.is_none(), cx)
                }
                cx.notify();
            })
            .ok();
        }));
    }
    fn editable(&self) -> bool {
        !self.busy && !self.drawing.readonly()
    }
    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Drawing) -> Selection) {
        if !self.editable() {
            return;
        }
        self.clear_drag(cx);
        let before = self.drawing.clone();
        self.selected = f(&mut self.drawing);
        self.gesture = None;
        let Some(edit) = self.drawing.changes_since(&before) else {
            cx.notify();
            return;
        };
        if self.undo.len() >= 100 {
            self.undo.remove(0);
        }
        self.undo.push((self.revision, edit));
        self.revision = self.next_revision;
        self.next_revision += 1;
        self.redo.clear();
        cx.emit(Changed);
        self.refresh(false, cx);
    }
    fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        self.clear_drag(cx);
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((revision, next)) = from.pop() {
            to.push((self.revision, self.drawing.apply(next)));
            self.revision = revision;
            self.gesture = None;
            self.selected.clear();
            cx.emit(Changed);
            self.refresh(false, cx)
        }
    }
    fn delete(&mut self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && self.editable() {
            let selected = std::mem::take(&mut self.selected);
            self.change(cx, |d| {
                d.delete(selected);
                Selection::new()
            })
        }
    }
    fn clear_drag(&mut self, cx: &mut App) {
        self.drag_task = None;
        self.landed = None;
        self.preview = None;
        self.gesture = None;
        if let Some((a, b)) = self.layers.take() {
            cx.defer(move |cx| {
                cx.drop_image(a.image, None);
                cx.drop_image(b.image, None);
            });
        }
    }

    fn prepare_drag(&mut self, cx: &mut Context<Self>) {
        let drawing = self.drawing.clone();
        let ids = self.selected.clone();
        let Some(area) = self.tile.as_ref().map(|t| t.area) else {
            return;
        };
        let (zoom, dark) = (self.zoom, self.dark);
        self.drag_task = Some(cx.spawn(async move |this, cx| {
            let layers = cx
                .background_spawn(async move {
                    let (below, moving) = drawing.drag_layers(&ids);
                    let make = |d: Drawing| {
                        Some(Tile {
                            area,
                            image: Arc::new(RenderImage::new([d.render(
                                area,
                                zoom * 1.5,
                                dark,
                            )?])),
                        })
                    };
                    Some((make(below)?, make(moving)?))
                })
                .await;
            this.update(cx, |v, cx| {
                v.layers = layers;
                cx.notify();
            })
            .ok();
        }));
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_text(cx);
        self.focus.focus(window, cx);
        self.clear_drag(cx);
        let p = self.world(e.position);
        let kind = if self.space || self.tool == Tool::Pan || !self.editable() {
            GestureKind::Pan
        } else if matches!(self.tool, Tool::Draw(_)) {
            GestureKind::Draw
        } else if self.tool == Tool::Erase {
            self.selected.clear();
            let mut trail = board::EraserTrail::default();
            trail.start_path(p[0], p[1]);
            GestureKind::Erase(trail)
        } else if self.tool == Tool::Lasso {
            if !e.modifiers.shift {
                self.selected.clear();
            }
            let mut trail = board::LassoTrail::default();
            trail.start_path(p[0], p[1], e.modifiers.shift);
            GestureKind::Lasso(trail, self.selected.clone())
        } else if self.tool == Tool::Select
            && let Some((grip, _)) = self
                .drawing
                .handles(&self.selected, self.zoom)
                .into_iter()
                .find(|(_, pt)| {
                    let [dx, dy] = minus(*pt, p);
                    dx.hypot(dy) * self.zoom <= 8.
                })
        {
            GestureKind::Transform(grip)
        } else {
            let hit = self.drawing.hit(p, 5. / self.zoom);
            if self.tool == Tool::Text || e.click_count == 2 {
                let id = hit.as_deref().and_then(|id| self.drawing.text_target(id));
                if id.is_some() || hit.is_none() || self.tool == Tool::Text {
                    self.edit_text(p, id, window, cx);
                    return;
                }
            }
            if let Some(id) = hit {
                let group = self.drawing.group(id);
                if e.modifiers.shift {
                    if group.is_subset(&self.selected) {
                        self.selected.retain(|id| !group.contains(id));
                    } else {
                        self.selected.extend(group);
                    }
                    cx.notify();
                    return;
                }
                if !group.is_subset(&self.selected) {
                    self.selected = group;
                }
                GestureKind::Move {
                    connected: self.drawing.moves_connectors(&self.selected),
                }
            } else {
                if !e.modifiers.shift {
                    self.selected.clear();
                }
                GestureKind::Marquee(self.selected.clone())
            }
        };
        self.gesture = Some(Gesture {
            start: p,
            current: p,
            points: vec![p],
            kind,
            cache: Default::default(),
            guides: vec![],
        });
        cx.notify()
    }
    fn motion(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.is_none() {
            return;
        }
        if !e.dragging() {
            self.cancel(cx);
            return;
        }
        self.track(
            self.world(e.position),
            e.modifiers.shift,
            e.modifiers.alt,
            cx,
        );
    }
    fn track(&mut self, p: XY, shift: bool, alt: bool, cx: &mut Context<Self>) {
        let tl = self.world(self.bounds.origin);
        let br = self.world(self.bounds.bottom_right());
        let Some(g) = &mut self.gesture else { return };
        g.current = p;
        match &mut g.kind {
            GestureKind::Pan => {
                self.center = minus(self.center, minus(p, g.start));
                self.refresh(true, cx);
                return;
            }
            GestureKind::Draw => {
                if let Tool::Draw(kind) = self.tool {
                    if kind == Shape::Pen {
                        g.points.push(p);
                    } else if shift {
                        g.current = board::constrain(kind, g.start, p);
                    }
                }
            }
            GestureKind::Marquee(base) => {
                self.selected = self.drawing.select_in(marquee(g.start, p));
                self.selected.extend(base.iter().cloned());
            }
            GestureKind::Erase(t) => {
                self.selected = self.drawing.erase_at(t, p, self.zoom, alt);
                g.points.push(p);
            }
            GestureKind::Lasso(t, base) => {
                self.selected = self.drawing.lasso(t, p, self.zoom, base);
                g.points.push(p);
            }
            GestureKind::Transform(grip) => {
                let mut next = self.drawing.clone();
                next.transform(&self.selected, *grip, g.start, p, shift, self.zoom);
                self.preview = Some(next);
                self.refresh(false, cx);
                return;
            }
            GestureKind::Move { connected } => {
                let d = minus(p, g.start);
                if d[0].hypot(d[1]) * self.zoom >= 2. && !alt {
                    let (d, lines) = self.drawing.snap(
                        &self.selected,
                        d,
                        self.zoom,
                        [tl[0], tl[1], br[0], br[1]],
                        &mut g.cache,
                    );
                    g.current = [g.start[0] + d[0], g.start[1] + d[1]];
                    g.guides = lines;
                } else {
                    g.guides.clear();
                }
                if *connected {
                    let mut next = self.drawing.clone();
                    next.translate(&self.selected, minus(g.current, g.start));
                    self.preview = Some(next);
                    self.refresh(false, cx);
                    return;
                }
                if self.drag_task.is_none() {
                    self.prepare_drag(cx);
                }
            }
        }
        cx.notify()
    }
    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let p = self.world(e.position);
        let Some(g) = &self.gesture else { return };
        let [x, y] = minus(p, g.start);
        let moved = x.hypot(y) * self.zoom >= 2.;
        if moved
            || matches!(
                g.kind,
                GestureKind::Marquee(_) | GestureKind::Lasso(..) | GestureKind::Erase(_)
            )
        {
            self.track(p, e.modifiers.shift, e.modifiers.alt, cx);
        }
        let Some(mut g) = self.gesture.take() else {
            return;
        };
        let preview = self.preview.take();
        let layers = if matches!(g.kind, GestureKind::Move { connected: false }) && moved {
            self.layers.take()
        } else {
            None
        };
        self.clear_drag(cx);
        cx.notify();
        let delta = minus(g.current, g.start);
        let selection = self.selected.clone();
        match g.kind {
            GestureKind::Move { .. } if moved => {
                let revision = self.revision;
                self.change(cx, |d| {
                    d.translate(&selection, delta);
                    d.drop_into_frame(&selection, g.current);
                    selection
                });
                if layers.is_some() {
                    self.layers = layers;
                    if revision != self.revision {
                        self.landed = Some(delta);
                    } else {
                        self.clear_drag(cx);
                    }
                }
            }
            GestureKind::Transform(_) if moved => {
                if let Some(next) = preview {
                    self.change(cx, |d| {
                        *d = next;
                        selection
                    });
                }
            }
            GestureKind::Erase(_) => {
                if self.selected.is_empty()
                    && !moved
                    && !e.modifiers.alt
                    && let Some(id) = self.drawing.hit(p, 6. / self.zoom)
                {
                    self.selected = self.drawing.group(id);
                }
                self.delete(cx);
            }
            GestureKind::Lasso(..) => self.tool = Tool::Select,
            GestureKind::Draw => {
                let Tool::Draw(kind) = self.tool else { return };
                if !moved && g.points.len() < 3 {
                    if kind != Shape::Sticky {
                        return;
                    }
                    g.current = [p[0] + 180., p[1] + 180.];
                }
                g.points.push(g.current);
                let style = self.style.clone();
                let zoom = self.zoom;
                self.change(cx, |d| [d.draw_with(kind, &g.points, &style, zoom)].into());
                if kind != Shape::Pen {
                    self.tool = Tool::Select;
                }
            }
            _ => {
                if preview.is_some() {
                    self.refresh(false, cx)
                }
            }
        }
    }
    fn cancel(&mut self, cx: &mut Context<Self>) {
        let redraw = self.preview.is_some();
        self.clear_drag(cx);
        self.selected.clear();
        self.tool = Tool::Select;
        self.styles_open = false;
        if redraw {
            self.refresh(false, cx)
        }
        cx.notify()
    }
    fn pick(&mut self, t: Tool, cx: &mut Context<Self>) {
        let open = self.styles_open;
        self.cancel(cx);
        self.styles_open = open;
        self.tool = t;
    }
    fn paint(&self, window: &mut Window, cx: &App) {
        let rect =
            |[x, y, r, b]: Rect| Bounds::from_corners(self.screen([x, y]), self.screen([r, b]));
        let [r, g, b, a] = self.drawing.background(self.dark).map(|v| v as f32 / 255.);
        window.paint_quad(gpui_kit::fill(self.bounds, gpui_kit::Rgba { r, g, b, a }));
        let tile_at = |w: &mut Window, t: &Tile, d: XY| {
            let mut bounds = rect(t.area);
            bounds.origin += point(px((d[0] * self.zoom) as f32), px((d[1] * self.zoom) as f32));
            let _ = w.paint_image(
                bounds,
                bounds,
                Default::default(),
                t.image.clone(),
                0,
                false,
            );
        };
        let gesture = self.gesture.as_ref();
        let offset = gesture
            .filter(|g| matches!(g.kind, GestureKind::Move { connected: false }))
            .map(|g| minus(g.current, g.start));
        if let (Some((below, moving)), Some(delta)) = (&self.layers, offset.or(self.landed)) {
            tile_at(window, below, [0.; 2]);
            tile_at(window, moving, delta);
        } else if let Some(tile) = &self.tile {
            tile_at(window, tile, [0.; 2]);
        }
        let scene = self.preview.as_ref().unwrap_or(&self.drawing);
        let color = if self.tool == Tool::Erase {
            cx.theme().danger
        } else {
            cx.theme().primary
        };
        let stroke = |w: &mut Window, pts: &[XY], width: f32| {
            if pts.len() < 2 {
                return;
            }
            let mut path = PathBuilder::stroke(px(width));
            path.move_to(self.screen(pts[0]));
            for &p in &pts[1..] {
                path.line_to(self.screen(p));
            }
            if let Ok(p) = path.build() {
                w.paint_path(p, color)
            }
        };
        if let Some(g) = gesture {
            match g.kind {
                GestureKind::Marquee(_) => {
                    let area = rect(marquee(g.start, g.current));
                    window.paint_quad(gpui_kit::fill(area, color.opacity(0.1)));
                    window.paint_quad(outline(area, color, BorderStyle::Solid));
                }
                GestureKind::Lasso(..) => {
                    stroke(window, &g.points, 1.5);
                    stroke(window, &[g.start, g.current], 1.);
                }
                GestureKind::Erase(_) => stroke(window, &g.points, 3.),
                GestureKind::Transform(Grip::Vertex(_)) | GestureKind::Draw
                    if self.tool == Tool::Draw(Shape::Arrow) || self.tool == Tool::Select =>
                {
                    if let Some(b) = self.drawing.binding_hint(g.current, self.zoom) {
                        window.paint_quad(outline(
                            rect(b).dilate(px(6.)),
                            color,
                            BorderStyle::Solid,
                        ));
                    }
                }
                _ => {}
            }
            for guide in &g.guides {
                let pts: &[XY] = match guide {
                    SnapLine::Points(pts) => pts,
                    SnapLine::Gap { points, .. } | SnapLine::Pointer { points, .. } => points,
                };
                stroke(window, pts, 1.);
            }
        }
        if !self.selected.is_empty() {
            let handles = if self.tool == Tool::Select
                && gesture.is_none_or(|g| matches!(g.kind, GestureKind::Transform(_)))
            {
                scene.handles(&self.selected, self.zoom)
            } else {
                Vec::new()
            };
            let handle = |key| {
                handles
                    .iter()
                    .find_map(|(grip, p)| (*grip == Grip::Size(key)).then_some(*p))
            };
            let corners = [
                HandleType::Nw,
                HandleType::Ne,
                HandleType::Se,
                HandleType::Sw,
            ]
            .map(handle);
            let mut outer: Option<Bounds<Pixels>> = None;
            if self.selected.len() > 1 || corners.iter().any(Option::is_none) {
                for mut b in scene.selected_bounds(&self.selected) {
                    if let Some(delta) = offset {
                        for i in 0..4 {
                            b[i] += delta[i % 2];
                        }
                    }
                    let bounds = rect(b).dilate(px(4.));
                    outer = Some(outer.map_or(bounds, |all| all.union(&bounds)));
                    let stroke = if self.selected.len() > 1 {
                        color.opacity(0.5)
                    } else {
                        color
                    };
                    window.paint_quad(outline(bounds, stroke, BorderStyle::Solid));
                }
            }
            if let [Some(a), Some(b), Some(c), Some(d)] = corners {
                stroke(window, &[a, b, c, d, a], 1.);
                if let Some(rotation) = handle(HandleType::Rotation) {
                    stroke(
                        window,
                        &[[(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.], rotation],
                        1.,
                    );
                }
            } else if self.selected.len() > 1
                && let Some(bounds) = outer
            {
                window.paint_quad(outline(bounds, color, BorderStyle::Solid));
            }
            for (kind, at) in handles {
                let radius = px(if matches!(kind, Grip::Insert(_)) {
                    3.
                } else {
                    4.
                });
                let handle = Bounds::new(
                    self.screen(at) - point(radius, radius),
                    gpui_kit::size(radius * 2., radius * 2.),
                );
                let rounding = if matches!(
                    kind,
                    Grip::Size(HandleType::Rotation) | Grip::Vertex(_) | Grip::Insert(_)
                ) {
                    radius
                } else {
                    px(1.)
                };
                window.paint_quad(
                    gpui_kit::fill(handle, cx.theme().background).corner_radii(rounding),
                );
                window
                    .paint_quad(outline(handle, color, BorderStyle::Solid).corner_radii(rounding));
            }
        }
        if let (Some(g), Tool::Draw(kind)) = (&self.gesture, self.tool)
            && matches!(g.kind, GestureKind::Draw)
        {
            let [x, y] = g.start;
            let [r, b] = g.current;
            let pts = match kind {
                Shape::Rect | Shape::Frame | Shape::Sticky => {
                    vec![[x, y], [r, y], [r, b], [x, b], [x, y]]
                }
                Shape::Diamond => vec![
                    [(x + r) / 2., y],
                    [r, (y + b) / 2.],
                    [(x + r) / 2., b],
                    [x, (y + b) / 2.],
                    [(x + r) / 2., y],
                ],
                Shape::Ellipse => (0..=64)
                    .map(|i| {
                        let a = i as f64 * std::f64::consts::TAU / 64.;
                        [
                            (x + r + (r - x) * a.cos()) / 2.,
                            (y + b + (b - y) * a.sin()) / 2.,
                        ]
                    })
                    .collect(),
                Shape::Pen => g.points.clone(),
                _ => vec![g.start, g.current],
            };
            let mut path = PathBuilder::stroke(px(2.));
            path.move_to(self.screen(pts[0]));
            for &p in &pts[1..] {
                path.line_to(self.screen(p))
            }
            if let Ok(p) = path.build() {
                window.paint_path(p, color)
            }
            if kind == Shape::Arrow {
                let [dx, dy] = minus(g.current, g.start);
                let a = dy.atan2(dx);
                let len = (dx.hypot(dy) * 0.35).min(14. / self.zoom);
                let wing = |angle: f64| [r - len * angle.cos(), b - len * angle.sin()];
                stroke(window, &[wing(a - 0.4), g.current, wing(a + 0.4)], 2.);
            }
        }
    }
}
impl Render for BoardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let surface = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let v = view.read(cx);
                let dark = cx.theme().is_dark();
                if v.bounds != bounds || v.dark != dark {
                    let next = view.downgrade();
                    cx.defer(move |cx| {
                        next.update(cx, |v, cx| {
                            let first = v.bounds.size.width == px(0.);
                            let redraw = v.bounds.size != bounds.size || v.dark != dark;
                            v.bounds = bounds;
                            v.dark = dark;
                            if first {
                                v.fit(cx)
                            } else if redraw {
                                v.refresh(true, cx)
                            }
                        })
                        .ok();
                    });
                }
                view.read(cx).paint(window, cx)
            },
        )
        .size_full();
        let options = cx.entity().downgrade();
        let context = options.clone();
        let panel = (self.styles_open && self.editable()).then(|| self.style_panel(cx));
        let theme = cx.theme();
        let bar = || {
            div()
                .occlude()
                .flex()
                .items_center()
                .gap_0p5()
                .p_1()
                .rounded(theme.radius_lg)
                .bg(theme.popover)
                .shadow(crate::chrome::floating_surface_shadow(cx))
        };
        let button = |name: &'static str, icon: AssetIcon| {
            Button::new(name)
                .ghost()
                .small()
                .size_7()
                .icon(Icon::new(icon).small())
                .accessibility_label(name)
                .tooltip(name)
        };
        let tools = bar()
            .max_w_full()
            .flex_wrap()
            .children(TOOLS.into_iter().map(|(tool, icon, name, key)| {
                let selected = tool == self.tool;
                button(name, icon)
                    .tooltip(format!("{name}  {}", key.to_uppercase()))
                    .selected(selected)
                    .when(selected, |b| {
                        b.bg(theme.primary.opacity(0.13)).text_color(theme.primary)
                    })
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.focus.focus(window, cx);
                        v.pick(tool, cx)
                    }))
            }))
            .child(
                button("Insert image", AssetIcon::Image)
                    .tooltip("Insert image  I")
                    .on_click(cx.listener(|v, _, w, cx| v.choose_images(w, cx))),
            )
            .child(
                button("Style", AssetIcon::Palette)
                    .selected(self.styles_open)
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.styles_open = !v.styles_open;
                        v.focus.focus(w, cx);
                        cx.notify()
                    })),
            )
            .child(
                button("Options", AssetIcon::Ellipsis)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, w, cx| {
                        controls::menu(menu, options.clone(), w, cx)
                    }),
            );
        let actions = bar()
            .child(
                button("Undo", AssetIcon::Undo2)
                    .disabled(self.undo.is_empty())
                    .on_click(cx.listener(|v, _, _, cx| v.history(false, cx))),
            )
            .child(
                button("Redo", AssetIcon::Redo2)
                    .disabled(self.redo.is_empty())
                    .on_click(cx.listener(|v, _, _, cx| v.history(true, cx))),
            )
            .child(
                button("Delete", AssetIcon::Trash)
                    .disabled(self.selected.is_empty())
                    .on_click(cx.listener(|v, _, _, cx| v.delete(cx))),
            );
        let zoom = bar()
            .child(
                button("Zoom out", AssetIcon::Minus)
                    .on_click(cx.listener(|v, _, _, cx| v.zoom_by(0.8, v.bounds.center(), cx))),
            )
            .child(
                Button::new("fit")
                    .small()
                    .ghost()
                    .label(format!("{:.0}%", self.zoom * 100.))
                    .tooltip("Fit drawing")
                    .on_click(cx.listener(|v, _, _, cx| v.fit(cx))),
            )
            .child(
                button("Zoom in", AssetIcon::Plus)
                    .on_click(cx.listener(|v, _, _, cx| v.zoom_by(1.25, v.bounds.center(), cx))),
            );
        div()
            .id("drawing")
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("Drawing")
            .on_action(cx.listener(|v, _: &ZoomIn, _, cx| v.zoom_by(1.25, v.bounds.center(), cx)))
            .on_action(cx.listener(|v, _: &ZoomOut, _, cx| v.zoom_by(0.8, v.bounds.center(), cx)))
            .on_action(cx.listener(|v, _: &ResetZoom, _, cx| v.fit(cx)))
            .on_action(cx.listener(|v, _: &input::Undo, _, cx| v.history(false, cx)))
            .on_action(cx.listener(|v, _: &input::Redo, _, cx| v.history(true, cx)))
            .on_action(cx.listener(|v, _: &input::Copy, _, cx| v.copy(false, cx)))
            .on_action(cx.listener(|v, _: &input::Cut, _, cx| v.copy(true, cx)))
            .on_action(cx.listener(|v, _: &input::Paste, w, cx| v.paste(w, cx)))
            .on_action(cx.listener(|v, _: &input::SelectAll, _, cx| {
                v.pick(Tool::Select, cx);
                v.selected = v.drawing.select_all();
                cx.notify()
            }))
            .on_action(cx.listener(|v, _: &DuplicateDrawing, _, cx| v.run(Edit::Duplicate, cx)))
            .on_action(cx.listener(|v, _: &GroupDrawing, _, cx| v.run(Edit::Group, cx)))
            .on_action(cx.listener(|v, _: &UngroupDrawing, _, cx| v.run(Edit::Ungroup, cx)))
            .on_action(cx.listener(|v, _: &LockDrawing, _, cx| v.run(Edit::Lock, cx)))
            .on_key_down(cx.listener(Self::key))
            .on_key_up(cx.listener(|v, e: &KeyUpEvent, _, cx| {
                if e.keystroke.key == "space" {
                    v.space = false;
                    cx.notify()
                }
            }))
            .child(
                div()
                    .id("board-surface")
                    .size_full()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|v, e: &MouseDownEvent, w, cx| {
                            v.commit_text(cx);
                            v.focus.focus(w, cx);
                            if let Some(id) = v.drawing.hit(v.world(e.position), 5. / v.zoom) {
                                let ids = v.drawing.group(id);
                                if !ids.is_subset(&v.selected) {
                                    v.selected = ids;
                                }
                            }
                            cx.notify()
                        }),
                    )
                    .on_drop(cx.listener(|v, file: &DraggedFile, w, cx| {
                        v.drop_images(vec![file.path.clone()], v.world(w.mouse_position()), w, cx)
                    }))
                    .on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                        v.drop_images(paths.paths().to_vec(), v.world(w.mouse_position()), w, cx)
                    }))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
                    .on_mouse_move(cx.listener(Self::motion))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
                    .on_pinch(cx.listener(|v, e: &gpui_kit::PinchEvent, _, cx| {
                        v.zoom_by(1. + e.delta as f64, e.position, cx)
                    }))
                    .on_scroll_wheel(cx.listener(|v, e: &gpui_kit::ScrollWheelEvent, _, cx| {
                        let d = pair(e.delta.pixel_delta(px(24.)));
                        if e.modifiers.platform || e.modifiers.control {
                            v.zoom_by((d[1] * 0.008).exp(), e.position, cx)
                        } else {
                            v.center = minus(v.center, [d[0] / v.zoom, d[1] / v.zoom]);
                            v.refresh(true, cx)
                        }
                    }))
                    .child(surface)
                    .context_menu(move |menu, w, cx| controls::menu(menu, context.clone(), w, cx)),
            )
            .child(
                div()
                    .absolute()
                    .top_3()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .when_else(
                        self.drawing.readonly(),
                        |el| {
                            el.child(
                                bar()
                                    .px_3()
                                    .text_sm()
                                    .child("Read only · Unsupported drawing data"),
                            )
                        },
                        |el| el.child(tools),
                    ),
            )
            .child(div().absolute().bottom_3().left_3().child(zoom))
            .when(self.editable(), |el| {
                el.child(div().absolute().bottom_3().right_3().child(actions))
            })
            .children(panel)
            .when_some(self.editing.as_ref(), |el, edit| {
                let [x, y] = pair(self.screen(edit.at) - self.bounds.origin);
                let [w, h] = self.size();
                el.child(
                    div()
                        .absolute()
                        .left(px(x.clamp(0., (w - 248.).max(0.)) as f32))
                        .top(px(y.clamp(0., (h - 54.).max(0.)) as f32))
                        .w(px(240.))
                        .bg(theme.popover)
                        .rounded(theme.radius)
                        .shadow(crate::chrome::floating_surface_shadow(cx))
                        .occlude()
                        .capture_action(cx.listener(|v, e: &Enter, w, cx| {
                            if !e.shift {
                                cx.stop_propagation();
                                v.commit_text(cx);
                                v.focus.focus(w, cx);
                            }
                        }))
                        .capture_action(cx.listener(|v, _: &Escape, w, cx| {
                            cx.stop_propagation();
                            v.editing = None;
                            cx.emit(Changed);
                            v.focus.focus(w, cx);
                            cx.notify();
                        }))
                        .child(Textarea::new(&edit.field)),
                )
            })
            .when(self.failed, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_16()
                        .left_3()
                        .text_color(theme.danger)
                        .child("Couldn’t render this drawing."),
                )
            })
    }
}
