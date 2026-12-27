use super::*;
use board::{Drawing, Point as XY, Rect, Selection, Shape};
use gpui_kit::component::Selectable as _;
use gpui_kit::{
    BorderStyle, Bounds, EventEmitter, KeyDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Point, RenderImage, canvas, outline, point, px,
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
        cx.subscribe_in(&view, window, |this, view, _: &Changed, window, cx| {
            if let Some(tab) = this
                .tabs
                .iter_mut()
                .find(|tab| tab.board.as_ref() == Some(&view))
            {
                tab.document.set_drawing_revision(view.read(cx).revision);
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
}
const TOOLS: [(Tool, AssetIcon, &str, &str); 9] = [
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
];
struct Tile {
    area: Rect,
    image: Arc<RenderImage>,
}
enum GestureKind {
    Pan,
    Move,
    Resize,
    Marquee(Selection),
    Draw,
}
struct Gesture {
    start: XY,
    current: XY,
    points: Vec<XY>,
    kind: GestureKind,
}
pub(super) struct BoardView {
    pub(super) drawing: Drawing,
    pub(super) focus: FocusHandle,
    pub(super) busy: bool,
    tool: Tool,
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
        cx.on_release(|v, cx| v.discard_tile(cx)).detach();
        Self {
            focus: cx.focus_handle(),
            drawing,
            busy: false,
            tool: Tool::Select,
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
                    v.drawing.clone(),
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
                v.discard_tile(cx);
                v.failed = frame.is_none();
                v.tile = frame.map(|f| Tile {
                    area,
                    image: Arc::new(RenderImage::new([f])),
                });
                if v.pending_view {
                    v.refresh(true, cx)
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
    fn single_selected(&self) -> Option<&str> {
        self.selected
            .first()
            .filter(|_| self.selected.len() == 1)
            .map(String::as_str)
    }
    fn edit_text(&self, p: XY, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let value = id
            .as_deref()
            .and_then(|id| self.drawing.text(id))
            .unwrap_or("")
            .to_string();
        let source = self.drawing.clone();
        let field = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let view = cx.weak_entity();
        window.open_dialog(cx, {
            let field = field.clone();
            move |dialog, _, _| {
                let source = source.clone();
                let (input, view, id) = (field.clone(), view.clone(), id.clone());
                dialog
                    .title("Drawing text")
                    .child(Input::new(&field).aria_label("Text"))
                    .footer(
                        DialogFooter::new()
                            .gap_2()
                            .child(
                                DialogClose::new()
                                    .child(Button::new("cancel").label("Cancel").outline()),
                            )
                            .child(
                                DialogAction::new()
                                    .child(Button::new("apply").label("Apply").primary()),
                            ),
                    )
                    .on_ok(move |_, window, cx| {
                        let text = input.read(cx).value().to_string();
                        if text.trim().is_empty() {
                            return false;
                        }
                        if view
                            .upgrade()
                            .is_none_or(|view| !view.read(cx).drawing.same_snapshot(&source))
                        {
                            window.push_notification(
                                Notification::warning(
                                    "Drawing changed. Copy your text and reopen the editor.",
                                ),
                                cx,
                            );
                            return false;
                        }
                        view.update(cx, |v, cx| {
                            v.tool = Tool::Select;
                            v.change(cx, |d| {
                                let label = d.label(id.as_deref(), p, text);
                                [d.selection_target(label)].into()
                            })
                        })
                        .ok();
                        true
                    })
            }
        });
        cx.on_next_frame(window, move |_, window, cx| {
            field.update(cx, |s, cx| s.focus(window, cx))
        });
    }
    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let p = self.world(e.position);
        let kind = if self.tool == Tool::Pan || !self.editable() {
            GestureKind::Pan
        } else if matches!(self.tool, Tool::Draw(_)) {
            GestureKind::Draw
        } else if self.tool == Tool::Select
            && self.single_selected().is_some_and(|id| {
                self.drawing.can_resize(id)
                    && self.drawing.bounds(id).is_some_and(|b| {
                        let [dx, dy] = pair(e.position - self.screen([b[2], b[3]]));
                        (dx - 4.).abs() <= 7. && (dy - 4.).abs() <= 7.
                    })
            })
        {
            GestureKind::Resize
        } else {
            let hit = self.drawing.hit(p, 5. / self.zoom);
            if self.tool == Tool::Text || e.click_count == 2 {
                let id = hit.clone().filter(|id| self.drawing.text(id).is_some());
                if id.is_some() || hit.is_none() || self.tool == Tool::Text {
                    cx.defer_in(window, move |v, window, cx| v.edit_text(p, id, window, cx));
                    return;
                }
            }
            if let Some(id) = hit {
                let id = self.drawing.selection_target(id);
                if e.modifiers.shift {
                    if !self.selected.remove(&id) {
                        self.selected.insert(id);
                    }
                    cx.notify();
                    return;
                }
                if !self.selected.contains(&id) {
                    self.selected = [id].into();
                }
                GestureKind::Move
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
        });
        cx.notify()
    }
    fn motion(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let p = self.world(e.position);
        let Some(g) = &mut self.gesture else { return };
        if !e.dragging() {
            self.gesture = None;
            cx.notify();
            return;
        }
        g.current = p;
        match &g.kind {
            GestureKind::Pan => {
                self.center = minus(self.center, minus(p, g.start));
                self.refresh(true, cx);
                return;
            }
            GestureKind::Marquee(base) => {
                self.selected = self.drawing.select_in(marquee(g.start, p));
                self.selected.extend(base.iter().cloned());
            }
            GestureKind::Draw if self.tool == Tool::Draw(Shape::Pen) => g.points.push(p),
            _ => {}
        }
        cx.notify()
    }
    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(mut g) = self.gesture.take() else {
            return;
        };
        cx.notify();
        let p = self.world(e.position);
        let delta = minus(p, g.start);
        if let GestureKind::Marquee(base) = g.kind {
            self.selected = base;
            self.selected
                .extend(self.drawing.select_in(marquee(g.start, p)));
            return;
        }
        if delta[0].hypot(delta[1]) * self.zoom < 2. && g.points.len() < 3 {
            return;
        }
        match g.kind {
            GestureKind::Resize => {
                if let Some(id) = self.single_selected().map(str::to_owned) {
                    self.change(cx, |d| {
                        d.resize(&id, delta);
                        [id].into()
                    })
                }
            }
            GestureKind::Move => {
                let selected = self.selected.clone();
                self.change(cx, |d| {
                    d.translate(&selected, delta);
                    selected
                })
            }
            GestureKind::Draw => {
                let Tool::Draw(kind) = self.tool else { return };
                g.points.push(p);
                self.change(cx, |d| [d.draw(kind, &g.points)].into());
                if kind != Shape::Pen {
                    self.tool = Tool::Select;
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if m.platform || m.control || m.alt {
            return;
        }
        match key {
            "escape" => {
                self.tool = Tool::Select;
                self.gesture = None;
                self.selected.clear()
            }
            "backspace" | "delete" => self.delete(cx),
            "0" => self.fit(cx),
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
    fn pick(&mut self, t: Tool, cx: &mut Context<Self>) {
        self.tool = t;
        self.selected.clear();
        self.gesture = None;
        cx.notify()
    }
    fn paint(&self, window: &mut Window, cx: &App) {
        let rect =
            |[x, y, r, b]: Rect| Bounds::from_corners(self.screen([x, y]), self.screen([r, b]));
        let [r, g, b, a] = self.drawing.background(self.dark).map(|v| v as f32 / 255.);
        window.paint_quad(gpui_kit::fill(self.bounds, gpui_kit::Rgba { r, g, b, a }));
        if let Some(tile) = &self.tile {
            let b = rect(tile.area);
            let _ = window.paint_image(b, b, Default::default(), tile.image.clone(), 0, false);
        }
        let color = cx.theme().primary;
        let selecting = self
            .gesture
            .as_ref()
            .is_some_and(|g| matches!(g.kind, GestureKind::Marquee(_)));
        if let Some(g) = &self.gesture
            && selecting
        {
            let area = rect(marquee(g.start, g.current));
            window.paint_quad(gpui_kit::fill(area, color.opacity(0.1)));
            window.paint_quad(outline(area, color, BorderStyle::Solid));
        }
        if !self.selected.is_empty() {
            let mut outer: Option<Bounds<Pixels>> = None;
            for mut b in self.drawing.selected_bounds(&self.selected) {
                if let Some(g) = &self.gesture {
                    let d = minus(g.current, g.start);
                    match g.kind {
                        GestureKind::Resize => {
                            b[2] = (b[2] + d[0]).max(b[0] + 8.);
                            b[3] = (b[3] + d[1]).max(b[1] + 8.);
                        }
                        GestureKind::Move => {
                            for i in 0..4 {
                                b[i] += d[i % 2]
                            }
                        }
                        _ => {}
                    }
                }
                let bounds = rect(b).dilate(px(4.));
                outer = Some(outer.map_or(bounds, |all| all.union(&bounds)));
                let stroke = if self.selected.len() > 1 {
                    color.opacity(0.55)
                } else {
                    color
                };
                window.paint_quad(outline(bounds, stroke, BorderStyle::Solid));
            }
            if !selecting && let Some(bounds) = outer {
                if self.selected.len() > 1 {
                    window.paint_quad(outline(bounds.dilate(px(3.)), color, BorderStyle::Solid));
                } else if self
                    .single_selected()
                    .is_some_and(|id| self.drawing.can_resize(id))
                {
                    let handle = Bounds::new(
                        bounds.bottom_right() - point(px(4.), px(4.)),
                        gpui_kit::size(px(8.), px(8.)),
                    );
                    window.paint_quad(gpui_kit::fill(handle, cx.theme().background));
                    window.paint_quad(outline(handle, color, BorderStyle::Solid));
                }
            }
        }
        if let (Some(g), Tool::Draw(kind)) = (&self.gesture, self.tool) {
            let [x, y] = g.start;
            let [r, b] = g.current;
            let pts = match kind {
                Shape::Rect => vec![[x, y], [r, y], [r, b], [x, b], [x, y]],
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
        let theme = cx.theme();
        let bar = || {
            div()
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
        let tools = bar().children(TOOLS.into_iter().map(|(tool, icon, name, key)| {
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
        }));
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
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .id("board-surface")
                    .size_full()
                    .overflow_hidden()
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
                    .child(surface),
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
