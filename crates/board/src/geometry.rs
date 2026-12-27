use super::*;
use quiet_board::board::{
    binding::*,
    bounds::*,
    collision::is_point_on_element_outline,
    handles::*,
    lasso::BoxSelectionMode,
    resize::*,
    snapping::*,
    types::{BindMode, StartOrEnd},
};
pub use quiet_board::board::{
    eraser::EraserTrail,
    handles::HandleType,
    lasso::LassoTrail,
    snapping::{SnapCache, SnapLine},
};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grip {
    Size(HandleType),
    Vertex(usize),
    Insert(usize),
}

pub fn constrain(kind: Shape, start: Point, end: Point) -> Point {
    if kind == Shape::Pen {
        return end;
    }
    let (x, y) = (end[0] - start[0], end[1] - start[1]);
    let (x, y) = if matches!(kind, Shape::Arrow | Shape::Line) {
        quiet_board::board::size_helpers::get_perfect_element_size(Some(ElementType::Line), x, y)
    } else {
        let d = x.abs().max(y.abs());
        (x.signum() * d, y.signum() * d)
    };
    [start[0] + x, start[1] + y]
}
impl Drawing {
    pub fn handles(&self, ids: &Selection, zoom: f64) -> Vec<(Grip, Point)> {
        if ids.is_empty() {
            return vec![];
        }
        let map = array_to_map(&self.elements);
        let selected: Vec<_> = self
            .elements
            .iter()
            .filter(|e| ids.contains(&e.id) && !e.is_deleted)
            .collect();
        let h = match selected.as_slice() {
            [] => return vec![],
            [e] if e.is_linear() => {
                let pts = get_points_global_coordinates(e, &map);
                let mut out = Vec::new();
                for (i, p) in pts.iter().enumerate() {
                    if !e.is_elbow_arrow() || i == 0 || i + 1 == pts.len() {
                        out.push((Grip::Vertex(i), *p));
                    }
                    if i > 0 && !e.is_elbow_arrow() {
                        let a = pts[i - 1];
                        if (p[0] - a[0]).hypot(p[1] - a[1]) * zoom > 28. {
                            out.push((Grip::Insert(i), [(p[0] + a[0]) / 2., (p[1] + a[1]) / 2.]));
                        }
                    }
                }
                return out;
            }
            [e] => get_transform_handles(e, zoom, &map, PointerType::Mouse, OmitSides::default()),
            _ => {
                let [x, y, r, b] = get_common_bounds(selected.iter().copied(), &map);
                get_transform_handles_from_coords(
                    [x, y, r, b, (x + r) / 2., (y + b) / 2.],
                    0.,
                    zoom,
                    PointerType::Mouse,
                    OmitSides::default(),
                    4.,
                    0.,
                )
            }
        };
        h.0.into_iter()
            .map(|(kind, [x, y, w, h])| (Grip::Size(kind), [x + w / 2., y + h / 2.]))
            .collect()
    }
    pub fn transform(
        &mut self,
        ids: &Selection,
        grip: Grip,
        from: Point,
        to: Point,
        shift: bool,
        zoom: f64,
    ) {
        let Grip::Size(handle) = grip else {
            if let Some(id) = ids.first() {
                self.vertex(id, grip, to, zoom);
            }
            return;
        };
        let map = array_to_map(&self.elements);
        let selected: Vec<_> = self
            .elements
            .iter()
            .filter(|e| ids.contains(&e.id) && !e.is_deleted)
            .collect();
        if selected.is_empty() {
            return;
        }
        let offset = get_resize_offset_xy(Some(handle), &selected, &map, from[0], from[1]);
        let center = get_center_for_bounds(get_common_bounds(selected.iter().copied(), &map));
        let maintain = shift || selected.iter().any(|e| e.is_image());
        let opts = TransformOpts {
            rotate_with_discrete_angle: shift,
            maintain_aspect_ratio: maintain,
            resize_from_center: false,
        };
        let cursor = if handle == HandleType::Rotation {
            to
        } else {
            [to[0] - offset[0], to[1] - offset[1]]
        };
        let mut scene = Scene::new((*self.elements).clone());
        let targets: Vec<_> = selected.iter().map(|e| e.id.clone()).collect();
        transform_elements(
            &map,
            handle,
            &targets,
            &mut scene,
            opts,
            cursor,
            center,
            &Metrics,
            &NoBindingHooks,
        );
        let mut next = scene.into_elements();
        if let [e] = selected.as_slice()
            && e.is_frame_like()
        {
            let elements = array_to_map(&next);
            if let Some(frame) = elements.get(e.id.as_str()) {
                let groups = quiet_board::board::groups::GroupSelection::default();
                let children: Vec<_> = quiet_board::board::frame::get_elements_in_resizing_frame(
                    &next, frame, &groups, &elements,
                )
                .iter()
                .map(|e| e.id.clone())
                .collect();
                quiet_board::board::frame::replace_all_elements_in_frame(
                    &mut next, &children, &e.id,
                );
            }
        }
        self.replace(next);
    }
    fn vertex(&mut self, id: &str, grip: Grip, to: Point, zoom: f64) {
        let map = array_to_map(&self.elements);
        let Some(&e) = map.get(id) else { return };
        let local = point_from_absolute_coords(e, to, &map);
        let mut es = (*self.elements).clone();
        let mut attach = None;
        match grip {
            Grip::Insert(i) => {
                let mut pts = e.points().unwrap_or_default().to_vec();
                if i >= pts.len() {
                    return;
                }
                pts.insert(i, local);
                update_points(
                    id,
                    &mut es,
                    &pts,
                    [0., 0.],
                    None,
                    &Default::default(),
                    &NoBindingHooks,
                );
            }
            Grip::Vertex(i) => {
                let len = e.points().map_or(0, |ps| ps.len());
                if i >= len {
                    return;
                }
                if e.is_arrow() && (i == 0 || i + 1 == len) {
                    unbind_binding_element(
                        id,
                        if i == 0 {
                            StartOrEnd::Start
                        } else {
                            StartOrEnd::End
                        },
                        &mut es,
                    );
                    attach = Some(i == 0);
                }
                move_points(
                    id,
                    &mut es,
                    &[(
                        i,
                        PointUpdate {
                            point: local,
                            is_dragging: false,
                        },
                    )]
                    .into(),
                    None,
                    &Default::default(),
                    &NoBindingHooks,
                );
            }
            _ => return,
        }
        self.replace(es);
        if let Some(start) = attach {
            self.attach(id, to, start, zoom);
        }
    }
    fn target_at(&self, p: Point, zoom: f64) -> Option<&Element> {
        let map = array_to_map(&self.elements);
        self.elements.iter().rev().find(|e| {
            !e.is_deleted
                && e.is_bindable(false)
                && !e.is_frame_like()
                && (is_point_on_element_outline(p, e, &map, 12. / zoom)
                    || is_point_in_element(p, e, &map))
        })
    }
    pub fn binding_hint(&self, p: Point, zoom: f64) -> Option<Rect> {
        self.bounds(&self.target_at(p, zoom)?.id)
    }
    pub(super) fn attach(&mut self, id: &str, p: Point, start: bool, zoom: f64) {
        let Some(target) = self.target_at(p, zoom) else {
            return;
        };
        let mut scene = Scene::new((*self.elements).clone());
        let end = if start {
            StartOrEnd::Start
        } else {
            StartOrEnd::End
        };
        bind_binding_element(
            id,
            &target.id,
            BindMode::Orbit,
            end,
            &mut scene,
            zoom,
            Some(p),
            true,
            true,
        );
        update_bound_elements(&target.id, &mut scene, &Default::default(), &NoBindingHooks);
        self.replace(scene.into_elements());
    }
    pub fn erase_at(
        &self,
        trail: &mut EraserTrail,
        p: Point,
        zoom: f64,
        restore: bool,
    ) -> Selection {
        trail.add_point_to_path(p[0], p[1], restore, &self.elements, &self.elements, zoom);
        trail.elements_to_erase.iter().cloned().collect()
    }
    pub fn lasso(
        &self,
        trail: &mut LassoTrail,
        p: Point,
        zoom: f64,
        base: &Selection,
    ) -> Selection {
        trail
            .add_point_to_path(
                p[0],
                p[1],
                !base.is_empty(),
                &self.elements,
                &self.elements,
                (0., 0., zoom),
                BoxSelectionMode::Contain,
                base,
                None,
            )
            .selected_element_ids
    }
    pub fn snap(
        &self,
        ids: &Selection,
        delta: Point,
        zoom: f64,
        area: Rect,
        cache: &mut SnapCache,
    ) -> (Point, Vec<SnapLine>) {
        let app = AppState {
            objects_snap_mode_enabled: true,
            zoom,
            scroll_x: -area[0],
            scroll_y: -area[1],
            selected_element_ids: ids.clone(),
            ..Default::default()
        };
        let ctx = SnapCtx {
            app: &app,
            width: (area[2] - area[0]) * zoom,
            height: (area[3] - area[1]) * zoom,
            dragging_selection: true,
        };
        let map = array_to_map(&self.elements);
        let selected: Vec<_> = self
            .elements
            .iter()
            .filter(|e| ids.contains(&e.id))
            .collect();
        cache.maybe_cache_reference_snap_points(&self.elements, &selected, &ctx, &map, None, false);
        if self.elements.len() < 250 {
            cache.maybe_cache_visible_gaps(&self.elements, &selected, &ctx, &map, None, false);
        }
        let snap = snap_dragged_elements(&selected, delta, &ctx, None, &map, cache);
        (
            [
                delta[0] + snap.snap_offset[0],
                delta[1] + snap.snap_offset[1],
            ],
            snap.snap_lines,
        )
    }
}
