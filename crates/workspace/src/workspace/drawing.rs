use super::*;
use board::viewport;
use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::base::input::{Textarea, TextareaState};
mod commands;
mod controls;
use gpui_kit::component::menu::ContextMenuExt as _;
gpui_kit::actions!(
    drawing,
    [
        DuplicateDrawing,
        GroupDrawing,
        UngroupDrawing,
        LockDrawing,
        BoardForward,
        BoardBackward,
        BoardFront,
        BoardBack,
        BoardFlipH,
        BoardFlipV,
        BoardLeft,
        BoardRight,
        BoardTop,
        BoardBottom,
        BoardDistributeX,
        BoardDistributeY,
        BoardGrowFont,
        BoardShrinkFont,
        BoardCopyStyle,
        BoardPasteStyle,
        BoardPlain,
        BoardSnap,
        BoardGrid,
        BoardFit,
        BoardFocus,
        BoardFill,
        BoardReset
    ]
);
const TOOL_ALIASES: [(&str, &str); 10] = [
    ("1", "v"),
    ("2", "r"),
    ("3", "d"),
    ("4", "o"),
    ("5", "a"),
    ("6", "l"),
    ("7", "p"),
    ("x", "p"),
    ("8", "t"),
    ("0", "e"),
];
pub(crate) fn shortcuts() -> impl Iterator<Item = (&'static str, Vec<&'static str>)> {
    TOOLS
        .into_iter()
        .filter(|t| !t.3.is_empty())
        .map(|(_, _, label, key)| {
            (
                label,
                std::iter::once(key)
                    .chain(
                        TOOL_ALIASES
                            .into_iter()
                            .filter_map(|(alias, k)| (k == key).then_some(alias)),
                    )
                    .collect(),
            )
        })
        .chain(
            [
                ("Insert image", "9"),
                ("Pan while held", "space"),
                ("Lock tool", "q"),
                ("Wrap or unwrap", "w"),
            ]
            .map(|(label, key)| (label, vec![key])),
        )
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
                v.nudge_start = None;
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
    pub(super) fn refresh_board(&self, path: &Path, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if tab.board.is_none() {
                tab.preview
                    .update(cx, |preview, cx| preview.refresh_drawing(path, cx));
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
    (Tool::Lasso, AssetIcon::Lasso, "Lasso", ""),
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
        "n",
    ),
    (Tool::Draw(Shape::Frame), AssetIcon::Frame, "Frame", "f"),
    (Tool::Erase, AssetIcon::Eraser, "Eraser", "e"),
];
struct Tile {
    area: Rect,
    image: Arc<RenderImage>,
}
impl Tile {
    fn layer(drawing: &Drawing, viewport: Rect, scale: f64, dark: bool) -> Option<Self> {
        if drawing.is_empty() {
            return None;
        }
        let [x, y, r, b] = drawing.layer_extent();
        let area = [
            x.max(viewport[0]),
            y.max(viewport[1]),
            r.min(viewport[2]),
            b.min(viewport[3]),
        ];
        if area[0] >= area[2] || area[1] >= area[3] {
            return None;
        }
        Self::render(drawing, area, scale, dark)
    }
    fn render(drawing: &Drawing, area: Rect, scale: f64, dark: bool) -> Option<Self> {
        let frame = drawing.render(area, scale, dark)?;
        Some(Self {
            area,
            image: Arc::new(RenderImage::new([frame])),
        })
    }
    fn discard(self, cx: &mut App) {
        cx.defer(move |cx| cx.drop_image(self.image, None));
    }
}
struct DragLayers {
    reuse_canvas: bool,
    below: Option<Tile>,
    moving: Tile,
    links: Option<Tile>,
}
impl DragLayers {
    fn render(
        drawing: &Drawing,
        ids: &Selection,
        area: Rect,
        scale: f64,
        dark: bool,
        reuse_canvas: bool,
    ) -> Option<(Self, Option<board::ConnectorPreview>)> {
        let (below, moving, mut connectors) = drawing.drag_layers(ids);
        let [x, y, r, b] = area;
        let reach = [x - (r - x), y - (b - y), r + (r - x), b + (b - y)];
        let moving = Tile::layer(&moving, reach, scale, dark)?;
        let links = connectors
            .as_mut()
            .and_then(|preview| Tile::layer(preview.at([0., 0.]), area, scale, dark));
        let reuse_canvas = reuse_canvas && !below.is_empty();
        let below = if reuse_canvas {
            let mut patch = moving.area;
            if let Some(tile) = &links {
                for axis in 0..2 {
                    patch[axis] = patch[axis].min(tile.area[axis]);
                    patch[axis + 2] = patch[axis + 2].max(tile.area[axis + 2]);
                }
            }
            let patch = [
                patch[0].max(x),
                patch[1].max(y),
                patch[2].min(r),
                patch[3].min(b),
            ];
            Some(Tile::render(&below, patch, scale, dark)?)
        } else {
            Tile::layer(&below, area, scale, dark)
        };
        let layers = Self {
            reuse_canvas,
            below,
            moving,
            links,
        };
        Some((layers, connectors))
    }

    fn discard(self, cx: &mut App) {
        self.moving.discard(cx);
        for tile in [self.below, self.links].into_iter().flatten() {
            tile.discard(cx);
        }
    }
}
enum GestureKind {
    Text(Option<String>),
    Pan,
    Move,
    Transform(Grip),
    Erase(board::EraserTrail),
    Lasso(board::LassoTrail, Selection),
    Marquee(Selection),
    Draw,
}
struct DragTask {
    wake: mpsc::Sender<()>,
    _worker: Task<()>,
}
struct Gesture {
    start: XY,
    button: MouseButton,
    waiting_imports: Vec<futures::channel::oneshot::Sender<()>>,
    pointer_down: XY,
    shift_down: bool,
    draw_from: XY,
    duplicate: Option<(Drawing, Selection)>,
    drag: Option<DragTask>,
    grid_bounds: Option<Rect>,
    current: XY,
    points: Vec<XY>,
    kind: GestureKind,
    cache: board::SnapCache,
    guides: Vec<SnapLine>,
}
pub(super) struct BoardView {
    pub(super) drawing: Drawing,
    pub(super) focus: FocusHandle,
    busy: bool,
    tool: Tool,
    tool_locked: bool,
    previous_tool: Tool,
    arrow_type: board::ArrowType,
    nudge_start: Option<(u64, Drawing, Selection)>,
    snap: bool,
    wrap_memory: board::WrapMemory,
    copied_style: Option<Arc<board::CopiedStyle>>,
    polyline: Vec<XY>,
    hover_point: Option<XY>,
    space: bool,
    style: board::Style,
    styles_open: bool,
    editing: Option<commands::TextEdit>,
    layers: Option<DragLayers>,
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
            tool_locked: false,
            previous_tool: Tool::Select,
            arrow_type: board::ArrowType::Round,
            nudge_start: None,
            snap: false,
            wrap_memory: Default::default(),
            copied_style: None,
            polyline: Vec::new(),
            hover_point: None,
            space: false,
            style: Default::default(),
            styles_open: false,
            editing: None,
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
            t.discard(cx);
        }
    }
    pub(super) fn set_busy(&mut self, busy: bool, window: &mut Window, cx: &mut Context<Self>) {
        if busy && !self.busy {
            self.finish_input(window, cx);
        }
        self.busy = busy;
        cx.notify();
    }
    pub(super) fn finish_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_edit(cx);
        if self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
    }
    fn finish_edit(&mut self, cx: &mut Context<Self>) {
        self.nudge_start = None;
        self.finish_line(cx);
        self.commit_text(cx);
    }
    pub(super) fn reload(&mut self, d: Drawing, preserve: bool, cx: &mut Context<Self>) -> u64 {
        if preserve {
            self.finish_edit(cx);
            self.push_undo(board::Undo::Reload(self.drawing.clone()));
        } else {
            self.undo.clear();
        }
        self.revision = self.next_revision;
        self.next_revision += 1;
        self.task = None;
        self.clear_drag(cx);
        self.editing = None;
        self.polyline.clear();
        self.hover_point = None;
        self.nudge_start = None;
        self.snap = false;
        self.drawing = d;
        self.tool = Tool::Select;
        self.redo.clear();
        self.selected.clear();
        self.gesture = None;
        self.discard_tile(cx);
        self.fit(cx);
        self.revision
    }
    fn size(&self) -> XY {
        pair(point(self.bounds.size.width, self.bounds.size.height))
    }
    fn camera(&self) -> (viewport::Viewport, viewport::Canvas) {
        let [width, height] = self.size();
        let [left, top] = pair(self.bounds.origin);
        (
            viewport::Viewport {
                scroll_x: width / (2. * self.zoom) - self.center[0],
                scroll_y: height / (2. * self.zoom) - self.center[1],
                zoom: self.zoom,
            },
            viewport::Canvas {
                width,
                height,
                offset_left: left,
                offset_top: top,
            },
        )
    }
    fn show_view(&mut self, v: viewport::Viewport, cx: &mut Context<Self>) {
        let [w, h] = self.size();
        if !v.scroll_x.is_finite() || !v.scroll_y.is_finite() || !v.zoom.is_finite() {
            return;
        }
        self.zoom = v.zoom;
        self.center = [
            w / (2. * v.zoom) - v.scroll_x,
            h / (2. * v.zoom) - v.scroll_y,
        ];
        self.refresh(false, cx)
    }
    fn fit(&mut self, cx: &mut Context<Self>) {
        if self.drawing.is_empty() {
            let [x, y, r, b] = self.drawing.extent();
            self.center = [(x + r) / 2., (y + b) / 2.];
            self.zoom = 1.;
            self.refresh(false, cx);
        } else {
            self.show_view(
                self.drawing
                    .fit_view(&Selection::new(), self.camera().1, false),
                cx,
            )
        }
    }
    fn fit_selected(&mut self, fill: bool, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.fit(cx)
        } else {
            self.show_view(
                self.drawing.fit_view(&self.selected, self.camera().1, fill),
                cx,
            )
        }
    }
    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        let (v, c) = self.camera();
        self.show_view(viewport::reset_zoom(v, c, None, None), cx)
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
    fn step_zoom(&mut self, inward: bool, cx: &mut Context<Self>) {
        let (v, c) = self.camera();
        let f = if inward {
            viewport::zoom_in
        } else {
            viewport::zoom_out
        };
        self.show_view(f(v, c, None, None), cx)
    }
    fn render_area(&self) -> Rect {
        let [w, h] = self.size();
        let [x, y] = self.center;
        let (dx, dy) = (w * 0.65 / self.zoom, h * 0.65 / self.zoom);
        [x - dx, y - dy, x + dx, y + dy]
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
                (
                    v.preview.as_ref().unwrap_or(&v.drawing).clone(),
                    v.render_area(),
                    v.zoom * 2.,
                    v.dark,
                    v.revision,
                )
            }) else {
                return;
            };
            let frame = cx
                .background_spawn(async move { Tile::render(&drawing, area, scale, dark) })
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
                v.tile = frame;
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
        self.change_from(cx, None, f);
    }
    fn change_from(
        &mut self,
        cx: &mut Context<Self>,
        repeat_from: Option<&Drawing>,
        f: impl FnOnce(&mut Drawing) -> Selection,
    ) {
        if !self.editable() {
            return;
        }
        self.commit_text(cx);
        self.clear_drag(cx);
        let before = self.drawing.clone();
        self.selected = f(&mut self.drawing);
        self.gesture = None;
        let Some(edit) = self.drawing.changes_since(&before) else {
            cx.notify();
            return;
        };
        if let Some(start) = repeat_from
            && let Some(last) = self.undo.last_mut()
            && let Some(combined) = self.drawing.changes_since(start)
        {
            last.1 = combined;
        } else {
            self.push_undo(edit);
        }
        self.revision = self.next_revision;
        self.next_revision += 1;
        self.redo.clear();
        cx.emit(Changed);
        self.refresh(false, cx);
    }
    fn push_undo(&mut self, edit: board::Undo) {
        if self.undo.len() >= 100 {
            self.undo.remove(0);
        }
        self.undo.push((self.revision, edit));
    }
    fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        self.nudge_start = None;
        if self.busy {
            return;
        }
        if !self.polyline.is_empty() {
            if !redo {
                self.polyline.pop();
                cx.emit(Changed);
                cx.notify();
            }
            return;
        }
        if self.gesture.is_some() {
            self.cancel(cx);
            return;
        }
        self.commit_text(cx);
        self.clear_drag(cx);
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((revision, next)) = from.pop() {
            to.push((self.revision, self.drawing.apply(next)));
            if self.drawing.grid {
                self.snap = false;
            }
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
        self.landed = None;
        self.preview = None;
        self.gesture = None;
        if let Some(layers) = self.layers.take() {
            layers.discard(cx);
        }
    }

    fn prepare_drag(&mut self, cx: &mut Context<Self>) {
        let area = self.render_area();
        let Some(g) = self.gesture.as_mut() else {
            return;
        };
        let drawing = g
            .duplicate
            .as_ref()
            .map_or(&self.drawing, |(copy, _)| copy)
            .clone();
        let ids = self.selected.clone();
        let (scale, dark) = (self.zoom * 2., self.dark);
        let reuse_canvas = self.task.is_none()
            && self.tile.as_ref().is_some_and(|tile| tile.area == area)
            && drawing.background(dark)[3] == 255;
        let (mut wake, mut changes) = mpsc::channel(0);
        if g.current != g.start {
            let _ = wake.try_send(());
        }
        let worker = cx.spawn(async move |this, cx| {
            let Some((layers, connectors)) = cx
                .background_spawn(async move {
                    DragLayers::render(&drawing, &ids, area, scale, dark, reuse_canvas)
                })
                .await
            else {
                return;
            };
            if this
                .update(cx, |v, cx| {
                    if let Some(old) = v.layers.replace(layers) {
                        old.discard(cx);
                    }
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            let Some(mut preview) = connectors else {
                return;
            };
            let mut last = [0., 0.];
            while changes.next().await.is_some() {
                let Ok(Some(delta)) = this.update(cx, |v, _| {
                    v.gesture.as_ref().map(|g| minus(g.current, g.start))
                }) else {
                    return;
                };
                if delta == last {
                    continue;
                }
                last = delta;
                let (next, tile) = cx
                    .background_spawn(async move {
                        let tile = Tile::layer(preview.at(delta), area, scale, dark);
                        (preview, tile)
                    })
                    .await;
                preview = next;
                if this
                    .update(cx, |v, cx| {
                        if let Some(layers) = &mut v.layers {
                            if let Some(old) = std::mem::replace(&mut layers.links, tile) {
                                old.discard(cx);
                            }
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
        });
        g.drag = Some(DragTask {
            wake,
            _worker: worker,
        });
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_text(cx);
        self.focus.focus(window, cx);
        self.clear_drag(cx);
        self.styles_open = false;
        let pointer_down = self.world(e.position);
        let mut p = pointer_down;
        let kind = if e.button == MouseButton::Middle
            || self.space
            || self.tool == Tool::Pan
            || !self.editable()
        {
            GestureKind::Pan
        } else if matches!(self.tool, Tool::Draw(_)) {
            if self.drawing.grid && !e.modifiers.secondary() && self.tool != Tool::Draw(Shape::Pen)
            {
                p = board::grid_point(p, Some(self.drawing.grid_size));
            }
            if !self.polyline.is_empty() && e.click_count >= 2 {
                self.finish_line(cx);
                return;
            }
            GestureKind::Draw
        } else if self.tool == Tool::Text {
            let id = self.drawing.hit(p, 5. / self.zoom).and_then(|id| {
                self.drawing
                    .text_tool_target(&id, p, e.modifiers.secondary())
            });
            if id.as_deref().and_then(|id| self.drawing.text(id)).is_some() {
                self.edit_text(p, id, None, window, cx);
                return;
            }
            GestureKind::Text(id)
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
            if e.click_count == 2 {
                let id = hit.as_deref().and_then(|id| self.drawing.text_target(id));
                if id.is_some() || hit.is_none() {
                    self.edit_text(p, id, None, window, cx);
                    return;
                }
            }
            if let Some(id) = hit {
                let group = self.drawing.group(id);
                if e.modifiers.shift {
                    if !group.is_subset(&self.selected) {
                        self.selected.extend(group);
                        cx.notify();
                        return;
                    }
                } else if !group.is_subset(&self.selected) {
                    self.selected = group;
                }
                GestureKind::Move
            } else {
                if !e.modifiers.shift {
                    self.selected.clear();
                }
                if e.modifiers.alt {
                    let mut trail = board::LassoTrail::default();
                    trail.start_path(p[0], p[1], e.modifiers.shift);
                    GestureKind::Lasso(trail, self.selected.clone())
                } else {
                    GestureKind::Marquee(self.selected.clone())
                }
            }
        };
        let moving = matches!(kind, GestureKind::Move);
        self.gesture = Some(Gesture {
            start: p,
            button: e.button,
            waiting_imports: Vec::new(),
            pointer_down,
            shift_down: e.modifiers.shift,
            draw_from: p,
            duplicate: None,
            drag: None,
            grid_bounds: None,
            current: p,
            points: vec![p],
            kind,
            cache: Default::default(),
            guides: vec![],
        });
        if moving {
            self.prepare_drag(cx);
        }
        cx.notify()
    }
    fn motion(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.is_none() {
            if !self.polyline.is_empty() {
                self.hover_point = Some(self.world(e.position));
                cx.notify();
            }
            return;
        }
        if e.pressed_button != self.gesture.as_ref().map(|g| g.button) {
            self.cancel(cx);
            return;
        }
        self.track(
            self.world(e.position),
            e.modifiers.shift,
            e.modifiers.alt,
            e.modifiers.secondary(),
            cx,
        );
    }
    fn track(&mut self, p: XY, shift: bool, alt: bool, secondary: bool, cx: &mut Context<Self>) {
        let tl = self.world(self.bounds.origin);
        let br = self.world(self.bounds.bottom_right());
        let Some(g) = &mut self.gesture else { return };
        let grid = (self.drawing.grid && !secondary).then_some(self.drawing.grid_size);
        g.current = p;
        match &mut g.kind {
            GestureKind::Text(_) => {}
            GestureKind::Pan => {
                self.center = minus(self.center, minus(p, g.start));
                self.refresh(true, cx);
                return;
            }
            GestureKind::Draw => {
                if let Tool::Draw(kind) = self.tool {
                    if kind == Shape::Pen {
                        g.points.push(p);
                    } else {
                        let start = self.polyline.last().copied().unwrap_or(g.start);
                        let p = if self.snap != secondary
                            && !self.drawing.grid
                            && !matches!(kind, Shape::Line | Shape::Arrow)
                        {
                            let (at, lines) = self.drawing.snap_pointer(
                                p,
                                self.zoom,
                                [tl[0], tl[1], br[0], br[1]],
                            );
                            g.guides = lines;
                            at
                        } else {
                            g.guides.clear();
                            p
                        };
                        [g.draw_from, g.current] = board::shape_corners(
                            kind,
                            start,
                            board::grid_point(p, grid),
                            board::TransformKeys {
                                shift,
                                alt,
                                zoom: self.zoom,
                            },
                        );
                    }
                }
            }
            GestureKind::Marquee(base) => {
                self.selected = self.drawing.select_in(marquee(g.start, p));
                self.selected.extend(base.iter().cloned());
            }
            GestureKind::Erase(t) => {
                let hits = self.drawing.erase_at(t, p, self.zoom, alt);
                g.points.push(p);
                if self.selected != hits {
                    self.selected = hits;
                    self.preview = Some(self.drawing.faded(&self.selected));
                    self.refresh(false, cx);
                    return;
                }
            }
            GestureKind::Lasso(t, base) => {
                self.selected = self.drawing.lasso(t, p, self.zoom, base);
                g.points.push(p);
            }
            GestureKind::Transform(grip) => {
                let mut next = self.drawing.clone();
                next.transform_from(
                    &self.selected,
                    *grip,
                    g.start,
                    board::grid_point(p, grid),
                    board::TransformKeys {
                        shift,
                        alt,
                        zoom: self.zoom,
                    },
                );
                self.preview = Some(next);
                self.refresh(false, cx);
                return;
            }
            GestureKind::Move => {
                let mut d = minus(p, g.start);
                if shift {
                    if d[0].abs() < d[1].abs() {
                        d[0] = 0.
                    } else if d[1].abs() < d[0].abs() {
                        d[1] = 0.
                    }
                }
                if alt
                    && g.duplicate.is_none()
                    && d[0].hypot(d[1]) * self.zoom >= board::DRAGGING_THRESHOLD
                {
                    let mut copy = self.drawing.clone();
                    let ids = copy.duplicate_at_origin(&self.selected);
                    if ids.is_empty() {
                        return;
                    }
                    g.drag = None;
                    g.duplicate = Some((copy, std::mem::replace(&mut self.selected, ids)));
                    g.cache = Default::default();
                }
                let source = g.duplicate.as_ref().map_or(&self.drawing, |(copy, _)| copy);
                g.current = [g.start[0] + d[0], g.start[1] + d[1]];
                if grid.is_some() {
                    let bounds = g.grid_bounds.get_or_insert_with(|| {
                        source
                            .selected_bounds(&self.selected)
                            .reduce(|a, b| {
                                [
                                    a[0].min(b[0]),
                                    a[1].min(b[1]),
                                    a[2].max(b[2]),
                                    a[3].max(b[3]),
                                ]
                            })
                            .unwrap_or([0.; 4])
                    });
                    let offset = board::calculate_offset(*bounds, d, [0.; 2], grid);
                    g.current = [g.start[0] + offset[0], g.start[1] + offset[1]];
                }
                if d[0].hypot(d[1]) * self.zoom >= 2.
                    && (self.snap != secondary)
                    && !self.drawing.grid
                {
                    let (d, lines) = source.snap(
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
                if shift {
                    let axis = usize::from(d[1] == 0.);
                    g.current[axis] = g.start[axis];
                }
                if let Some(drag) = &mut g.drag {
                    let _ = drag.wake.try_send(());
                } else {
                    self.prepare_drag(cx);
                }
            }
        }
        cx.notify()
    }
    fn up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.world(e.position);
        let Some(g) = &self.gesture else { return };
        if g.button != e.button {
            return;
        }
        let [x, y] = minus(p, g.pointer_down);
        let moved = x.hypot(y) * self.zoom >= 2.;
        if moved
            || matches!(
                g.kind,
                GestureKind::Marquee(_) | GestureKind::Lasso(..) | GestureKind::Erase(_)
            )
        {
            self.track(
                p,
                e.modifiers.shift,
                e.modifiers.alt,
                e.modifiers.secondary(),
                cx,
            );
        }
        let Some(mut g) = self.gesture.take() else {
            return;
        };
        let preview = self.preview.take();
        let layers = if matches!(g.kind, GestureKind::Move) && moved {
            self.layers.take()
        } else {
            None
        };
        self.clear_drag(cx);
        cx.notify();
        if !moved && let Some((_, original)) = g.duplicate.take() {
            self.selected = original;
            return;
        }
        let delta = minus(g.current, g.start);
        let selection = self.selected.clone();
        match g.kind {
            GestureKind::Text(id) if self.editable() => {
                if delta[0].abs() * self.zoom > board::TEXT_AUTOWRAP_THRESHOLD {
                    let mut at = g.start;
                    at[0] = g.start[0].min(p[0]);
                    self.edit_text(at, None, Some(g.start[0].max(p[0])), window, cx);
                } else {
                    self.edit_text(g.start, id, None, window, cx);
                }
            }
            GestureKind::Move if !moved && g.shift_down => {
                if let Some(id) = self.drawing.hit(g.start, 5. / self.zoom) {
                    let group = self.drawing.group(id);
                    self.selected.retain(|id| !group.contains(id));
                }
            }
            GestureKind::Move if moved => {
                let revision = self.revision;
                self.change(cx, |d| {
                    if let Some((source, _)) = g.duplicate {
                        *d = source;
                    }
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
                let ids = std::mem::take(&mut self.selected);
                if !ids.is_empty() {
                    self.change(cx, |d| {
                        d.erase(&ids);
                        Selection::new()
                    })
                } else if preview.is_some() {
                    self.refresh(false, cx)
                }
            }
            GestureKind::Lasso(..) => {}
            GestureKind::Draw if self.editable() => {
                let Tool::Draw(kind) = self.tool else { return };
                if matches!(kind, Shape::Line | Shape::Arrow)
                    && (!moved || !self.polyline.is_empty())
                {
                    if self.polyline.is_empty() {
                        self.polyline.push(g.start);
                    } else if self.polyline.last() != Some(&g.current) {
                        self.polyline.push(g.current);
                        cx.emit(Changed);
                    }
                    self.hover_point = None;
                    cx.notify();
                    return;
                }
                let points = match kind {
                    Shape::Sticky if !moved => board::shape_corners(
                        kind,
                        g.start,
                        g.start,
                        board::TransformKeys {
                            shift: false,
                            alt: false,
                            zoom: self.zoom,
                        },
                    )
                    .to_vec(),
                    Shape::Pen => {
                        if g.points.last() == Some(&g.start) {
                            g.points.push([g.start[0] + 0.0001, g.start[1] + 0.0001]);
                        }
                        g.points
                    }
                    _ if !moved => return,
                    _ => vec![g.draw_from, g.current],
                };
                self.place(kind, &points, cx);
                if kind == Shape::Sticky
                    && !self.tool_locked
                    && let Some(id) = self.selected.first().cloned()
                {
                    self.edit_text(p, Some(id), None, window, cx);
                }
            }
            _ => {
                if preview.is_some() {
                    self.refresh(false, cx)
                }
            }
        }
    }
    fn place(&mut self, kind: Shape, points: &[XY], cx: &mut Context<Self>) {
        if !board::can_place(kind, points) {
            return;
        }
        let (style, zoom, arrow, locked) = (
            self.style.clone(),
            self.zoom,
            self.arrow_type,
            self.tool_locked,
        );
        self.change(cx, |d| {
            let id = d.draw_with(kind, points, &style, zoom);
            if kind == Shape::Arrow && arrow != board::ArrowType::Round {
                d.change_arrow(&id, arrow);
            }
            if locked || kind == Shape::Pen {
                Selection::new()
            } else {
                [id].into()
            }
        });
        if !locked && kind != Shape::Pen {
            self.tool = Tool::Select;
        }
    }
    pub(super) fn finish_line(&mut self, cx: &mut Context<Self>) {
        if self.polyline.is_empty() || !self.editable() {
            return;
        }
        let points = std::mem::take(&mut self.polyline);
        self.hover_point = None;
        if points.len() > 1
            && let Tool::Draw(kind) = self.tool
        {
            self.place(kind, &points, cx);
        }
        cx.notify()
    }
    fn cancel(&mut self, cx: &mut Context<Self>) {
        let dirty_line = self.polyline.len() > 1;
        self.polyline.clear();
        self.hover_point = None;
        if dirty_line {
            cx.emit(Changed);
        }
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
        if !self.polyline.is_empty() && (t != self.tool || t != Tool::Draw(Shape::Arrow)) {
            self.finish_line(cx);
        }
        if t == self.tool && t == Tool::Draw(Shape::Arrow) {
            self.arrow_type = self.arrow_type.next();
            cx.notify();
            return;
        }
        let t = if t == self.tool && matches!(t, Tool::Pan | Tool::Erase) {
            self.previous_tool
        } else {
            self.previous_tool = self.tool;
            t
        };
        self.cancel(cx);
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
            .filter(|g| matches!(g.kind, GestureKind::Move))
            .map(|g| minus(g.current, g.start));
        if let (Some(layers), Some(delta)) = (&self.layers, offset.or(self.landed))
            && (delta != [0., 0.]
                || gesture.is_some_and(|g| g.duplicate.is_some())
                || self.tile.is_none())
        {
            if layers.reuse_canvas
                && let Some(tile) = &self.tile
            {
                tile_at(window, tile, [0.; 2]);
            }
            for tile in [&layers.below, &layers.links].into_iter().flatten() {
                tile_at(window, tile, [0.; 2]);
            }
            tile_at(window, &layers.moving, delta);
        } else if let Some(tile) = &self.tile {
            tile_at(window, tile, [0.; 2]);
        }
        let scene = gesture
            .and_then(|g| g.duplicate.as_ref().map(|(drawing, _)| drawing))
            .or(self.preview.as_ref())
            .unwrap_or(&self.drawing);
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
        if self.drawing.grid {
            let (view, canvas) = self.camera();
            let lines = board::grid::grid_lines(
                self.drawing.grid_size,
                self.drawing.grid_step,
                view.scroll_x,
                view.scroll_y,
                self.zoom,
                canvas.width,
                canvas.height,
                1.,
            );
            for l in lines {
                let at = |a: f64, b: f64| self.bounds.origin + point(px(a as f32), px(b as f32));
                let (a, b) = if l.vertical {
                    (at(l.pos, l.start), at(l.pos + l.width, l.end))
                } else {
                    (at(l.start, l.pos), at(l.end, l.pos + l.width))
                };
                window.paint_quad(gpui_kit::fill(
                    Bounds::from_corners(a, b),
                    cx.theme()
                        .foreground
                        .opacity(if l.bold { 0.14 } else { 0.06 }),
                ));
            }
        }
        if !self.polyline.is_empty() {
            stroke(window, &self.polyline, 2.);
            if let Some(at) = self.hover_point {
                stroke(window, &[*self.polyline.last().unwrap(), at], 1.);
            }
        }
        if let Some(g) = gesture {
            match g.kind {
                GestureKind::Text(_)
                    if (g.current[0] - g.start[0]).abs() * self.zoom
                        > board::TEXT_AUTOWRAP_THRESHOLD =>
                {
                    stroke(window, &[g.start, [g.current[0], g.start[1]]], 1.);
                }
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
        if self.tool != Tool::Erase && !self.selected.is_empty() {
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
            let [x, y] = g.draw_from;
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
                _ => vec![g.draw_from, g.current],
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
fn canvas_action<A: 'static>(
    cx: &Context<BoardView>,
    run: impl Fn(&mut BoardView, &mut Window, &mut Context<BoardView>) + 'static,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    cx.listener(move |view, _, window, cx| {
        if view.focus.is_focused(window) {
            run(view, window, cx);
        }
    })
}

fn canvas_edit<A: 'static>(
    cx: &Context<BoardView>,
    edit: Edit,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    canvas_action(cx, move |v, _, cx| v.run(edit, cx))
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        self.wrap_memory.observe(&self.selected);
        let show_styles = self.styles_open && self.editable() && self.editing.is_none();
        let panel = show_styles.then(|| self.style_panel(window, cx));
        let theme = cx.theme();
        let divider_color = theme.border;
        let divider = || div().flex_none().w_px().h_4().mx_0p5().bg(divider_color);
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
        let tool_button =
            |(tool, icon, name, key): (Tool, AssetIcon, &'static str, &'static str)| {
                let selected = tool == self.tool;
                let hint = if matches!(tool, Tool::Draw(Shape::Arrow)) {
                    format!("Arrow · {}  A", self.arrow_type.as_str())
                } else if tool == Tool::Lasso {
                    "Lasso · Option-drag".to_owned()
                } else {
                    format!("{name}  {}", key.to_uppercase())
                };
                button(name, icon)
                    .tooltip(hint)
                    .selected(selected)
                    .when(selected, |b| {
                        b.bg(theme.primary.opacity(0.13)).text_color(theme.primary)
                    })
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.focus.focus(window, cx);
                        v.pick(tool, cx)
                    }))
            };
        let single_row = self.size()[0] <= 0.
            || self.size()[0] as f32 >= f32::from(window.rem_size()) * 35.5;
        let group = || div().flex().flex_none().items_center().gap_0p5();
        let tools = bar()
            .max_w_full()
            .flex_wrap()
            .when(!single_row, |bar| bar.gap_x_2().gap_y_1())
            .child(
                group()
                    .child(
                        button(
                            "Lock tool",
                            if self.tool_locked {
                                AssetIcon::Lock
                            } else {
                                AssetIcon::LockOpen
                            },
                        )
                        .tooltip("Lock tool  Q")
                        .selected(self.tool_locked)
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.focus.focus(w, cx);
                            v.tool_locked = !v.tool_locked;
                            cx.notify()
                        })),
                    )
                    .child(divider())
                    .children(TOOLS[..3].iter().copied().map(&tool_button)),
            )
            .when(single_row, |bar| bar.child(divider()))
            .child(group().children(TOOLS[3..10].iter().copied().map(&tool_button)))
            .when(single_row, |bar| bar.child(divider()))
            .child(
                group()
                    .children(TOOLS[10..12].iter().copied().map(&tool_button))
                    .child(
                        button("Insert image", AssetIcon::Image)
                            .tooltip("Insert image  9")
                            .on_click(cx.listener(|v, _, w, cx| v.choose_images(w, cx))),
                    )
                    .child(tool_button(TOOLS[12])),
            )
            .when(single_row, |bar| bar.child(divider()))
            .child(
                group()
                    .child(
                        button("Style", AssetIcon::Palette)
                            .selected(show_styles)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.styles_open = !show_styles;
                                v.focus.focus(w, cx);
                                cx.notify()
                            })),
                    )
                    .child(
                        button("Options", AssetIcon::Ellipsis)
                            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, w, cx| {
                                controls::menu(menu, options.clone(), w, cx)
                            }),
                    ),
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
            .when(!self.selected.is_empty(), |bar| {
                bar.child(divider()).child(
                    button("Delete", AssetIcon::Trash)
                        .on_click(cx.listener(|v, _, _, cx| v.delete(cx))),
                )
            });
        let zoom = bar()
            .child(
                button("Zoom out", AssetIcon::Minus)
                    .on_click(cx.listener(|v, _, _, cx| v.step_zoom(false, cx))),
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
                    .on_click(cx.listener(|v, _, _, cx| v.step_zoom(true, cx))),
            );
        div()
            .id("drawing")
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("Drawing")
            .on_action(canvas_action::<ZoomIn>(cx, |v, _, cx| {
                v.step_zoom(true, cx)
            }))
            .on_action(canvas_action::<ZoomOut>(cx, |v, _, cx| {
                v.step_zoom(false, cx)
            }))
            .on_action(canvas_action::<ResetZoom>(cx, |v, _, cx| v.reset_zoom(cx)))
            .on_action(canvas_action::<input::Undo>(cx, |v, _, cx| {
                v.history(false, cx)
            }))
            .on_action(canvas_action::<input::Redo>(cx, |v, _, cx| {
                v.history(true, cx)
            }))
            .on_action(canvas_action::<input::Copy>(cx, |v, _, cx| {
                v.copy(false, cx)
            }))
            .on_action(canvas_action::<input::Cut>(cx, |v, _, cx| v.copy(true, cx)))
            .on_action(canvas_action::<input::Paste>(cx, Self::paste))
            .on_action(canvas_action::<input::SelectAll>(cx, |v, _, cx| {
                v.pick(Tool::Select, cx);
                v.selected = v.drawing.select_all();
                cx.notify()
            }))
            .on_action(canvas_edit::<DuplicateDrawing>(cx, Edit::Duplicate))
            .on_action(canvas_edit::<GroupDrawing>(cx, Edit::Group))
            .on_action(canvas_edit::<UngroupDrawing>(cx, Edit::Ungroup))
            .on_action(canvas_edit::<LockDrawing>(cx, Edit::Lock))
            .on_action(canvas_edit::<BoardForward>(cx, Edit::Forward))
            .on_action(canvas_edit::<BoardBackward>(cx, Edit::Backward))
            .on_action(canvas_edit::<BoardFront>(cx, Edit::Front))
            .on_action(canvas_edit::<BoardBack>(cx, Edit::Back))
            .on_action(canvas_edit::<BoardFlipH>(cx, Edit::FlipH))
            .on_action(canvas_edit::<BoardFlipV>(cx, Edit::FlipV))
            .on_action(canvas_edit::<BoardLeft>(cx, Edit::Left))
            .on_action(canvas_edit::<BoardRight>(cx, Edit::Right))
            .on_action(canvas_edit::<BoardTop>(cx, Edit::Top))
            .on_action(canvas_edit::<BoardBottom>(cx, Edit::Bottom))
            .on_action(canvas_edit::<BoardDistributeX>(cx, Edit::DistributeX))
            .on_action(canvas_edit::<BoardDistributeY>(cx, Edit::DistributeY))
            .on_action(canvas_edit::<BoardGrowFont>(cx, Edit::GrowFont))
            .on_action(canvas_edit::<BoardShrinkFont>(cx, Edit::ShrinkFont))
            .on_action(canvas_action::<BoardCopyStyle>(cx, |v, _, cx| {
                v.copy_style(cx)
            }))
            .on_action(canvas_action::<BoardPasteStyle>(cx, |v, _, cx| {
                v.paste_style(cx)
            }))
            .on_action(canvas_action::<BoardPlain>(cx, |v, w, cx| {
                v.paste_mode(true, w, cx)
            }))
            .on_action(canvas_action::<BoardSnap>(cx, |v, _, cx| v.toggle_snap(cx)))
            .on_action(canvas_action::<BoardGrid>(cx, |v, _, cx| v.toggle_grid(cx)))
            .on_action(canvas_action::<BoardFit>(cx, |v, _, cx| v.fit(cx)))
            .on_action(canvas_action::<BoardFocus>(cx, |v, _, cx| {
                v.fit_selected(false, cx)
            }))
            .on_action(canvas_action::<BoardFill>(cx, |v, _, cx| {
                v.fit_selected(true, cx)
            }))
            .on_action(canvas_action::<BoardReset>(cx, |v, _, cx| v.reset_zoom(cx)))
            .on_key_down(cx.listener(Self::key))
            .on_key_up(cx.listener(|v, e: &KeyUpEvent, _, cx| {
                if matches!(e.keystroke.key.as_str(), "left" | "right" | "up" | "down") {
                    v.nudge_start = None;
                }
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
                            v.styles_open = false;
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
                    .on_mouse_down(MouseButton::Middle, cx.listener(Self::down))
                    .on_mouse_up(MouseButton::Middle, cx.listener(Self::up))
                    .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::up))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
                    .on_mouse_move(cx.listener(Self::motion))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
                    .on_pinch(cx.listener(|v, e: &gpui_kit::PinchEvent, _, cx| {
                        let (view, c) = v.camera();
                        let [x, y] = pair(e.position);
                        v.show_view(viewport::zoom_by_pinch(x, y, e.delta as f64, view, c), cx);
                    }))
                    .on_scroll_wheel(cx.listener(|v, e: &gpui_kit::ScrollWheelEvent, _, cx| {
                        let (view, c) = v.camera();
                        let [dx, dy] = pair(e.delta.pixel_delta(px(40.)));
                        let wheel = viewport::Wheel {
                            dx: -dx,
                            dy: -dy,
                            shift: e.modifiers.shift,
                            zoom_modifier: e.modifiers.platform || e.modifiers.control,
                            panning: v.gesture.is_some(),
                            ..Default::default()
                        };
                        if let Some(next) =
                            viewport::wheel_viewport(wheel, pair(e.position), view, c)
                        {
                            v.show_view(next, cx);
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
                    .children(panel)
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
            .when_some(self.editing.as_ref(), |el, edit| {
                let layout = &edit.layout;
                let [x, y] = pair(self.screen([layout.text.x, layout.text.y]) - self.bounds.origin);
                let zoom = self.zoom;
                let size = layout.font.size * zoom;
                let line = layout.line_height * size;
                const CARET_SPACE: f64 = 14.;
                let width = (edit.draft.width(layout) * zoom).max(size * 0.6) + CARET_SPACE;
                let offset = match layout.text_align {
                    board::TextAlign::Left => 0.,
                    board::TextAlign::Center => 0.5,
                    board::TextAlign::Right => 1.,
                };
                let x = x - (width - layout.text.width * zoom) * offset;
                let height = (layout.height * zoom).max(line) + 2.;
                el.child(
                    div()
                        .absolute()
                        .left(px(x as f32))
                        .top(px(y as f32))
                        .w(px(width as f32))
                        .h(px(height as f32))
                        .text_color(commands::text_ink(layout, self.dark))
                        .font_family(board::TextDraft::family(layout))
                        .text_size(px(size as f32))
                        .line_height(px(line as f32))
                        .occlude()
                        .capture_action(cx.listener(
                            |v, _: &gpui_kit::base::input::IndentInline, w, cx| {
                                cx.stop_propagation();
                                v.indent_text(false, w, cx);
                            },
                        ))
                        .capture_action(cx.listener(
                            |v, _: &gpui_kit::base::input::OutdentInline, w, cx| {
                                cx.stop_propagation();
                                v.indent_text(true, w, cx);
                            },
                        ))
                        .capture_action(cx.listener(|v, e: &Enter, w, cx| {
                            if e.secondary {
                                cx.stop_propagation();
                                v.commit_text(cx);
                                v.focus.focus(w, cx);
                            }
                        }))
                        .capture_action(cx.listener(|v, _: &Escape, w, cx| {
                            cx.stop_propagation();
                            v.commit_text(cx);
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
