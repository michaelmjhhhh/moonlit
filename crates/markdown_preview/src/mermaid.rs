use std::sync::Arc;
use std::time::Duration;

use foldhash::{HashMap, HashSet};
use gpui_kit::component::Theme;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Hsla, ImageId, ParsedSvg, Pixels, RenderImage, Rgba,
    SMOOTH_SVG_SCALE_FACTOR, ScrollDelta, ScrollHandle, Size, Task, WeakEntity, px, size,
};
use markdown::{BlockKind, CodeBlock, MarkdownDocument};
use mermaid::{CancelHandle, MermaidColor, MermaidTheme};

use crate::MarkdownPreview;
use crate::rows::PreviewRows;

pub(crate) const MERMAID_ZOOM_STEP: f32 = 0.1;
const PIXELS_PER_ZOOM_TICK: f32 = 20.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const ZOOM_SNAP_EPSILON: f32 = 0.05;
const ZOOM_RERASTERIZE_DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DiagramKey {
    pub(crate) block_id: u64,
    pub(crate) index: usize,
}

pub(crate) enum DiagramView {
    Ready {
        image: Arc<RenderImage>,
        base_size: Size<Pixels>,
    },
    Pending {
        fallback: Option<(Arc<RenderImage>, Size<Pixels>)>,
    },
    Failed,
}

struct CachedDiagram {
    generation: u64,
    render_image: Option<anyhow::Result<Arc<RenderImage>>>,
    parsed_svg: Option<Arc<ParsedSvg>>,
    logical_size: Option<Size<Pixels>>,
    fallback_image: Option<(Arc<RenderImage>, Size<Pixels>)>,
    rasterized_scale: f32,
    cancel: Option<CancelHandle>,
    _task: Task<()>,
}

impl Drop for CachedDiagram {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
    }
}

impl CachedDiagram {
    fn take_images(&mut self, out: &mut Vec<Arc<RenderImage>>) {
        if let Some(Ok(image)) = self.render_image.take() {
            out.push(image);
        }
        if let Some((fallback, _)) = self.fallback_image.take() {
            out.push(fallback);
        }
    }

    fn current_display(&self) -> Option<(Arc<RenderImage>, Size<Pixels>)> {
        if let Some(Ok(image)) = &self.render_image {
            let base = self
                .logical_size
                .unwrap_or_else(|| fallback_base_size(image, self.rasterized_scale));
            return Some((image.clone(), base));
        }
        self.fallback_image.clone()
    }
}

pub(crate) struct MermaidDiagrams {
    preview: WeakEntity<MarkdownPreview>,
    theme: Option<MermaidTheme>,
    next_generation: u64,
    cache: HashMap<Arc<str>, CachedDiagram>,
    image_refs: HashMap<ImageId, usize>,
    order: Vec<(DiagramKey, Arc<str>)>,
    mermaid_rows: Vec<usize>,
    source_rows: HashMap<Arc<str>, Vec<usize>>,
    source_keys: HashMap<Arc<str>, Vec<DiagramKey>>,
    key_row: HashMap<DiagramKey, usize>,
    row_start_indices: HashMap<u64, usize>,
    zoom_levels: HashMap<DiagramKey, f32>,
    scroll_handles: HashMap<DiagramKey, ScrollHandle>,
    zoom_debounce: HashMap<DiagramKey, Task<()>>,
}

impl MermaidDiagrams {
    pub(crate) fn new(preview: WeakEntity<MarkdownPreview>, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self {
            preview,
            theme: None,
            next_generation: 1,
            cache: HashMap::default(),
            image_refs: HashMap::default(),
            order: Vec::new(),
            mermaid_rows: Vec::new(),
            source_rows: HashMap::default(),
            source_keys: HashMap::default(),
            key_row: HashMap::default(),
            row_start_indices: HashMap::default(),
            zoom_levels: HashMap::default(),
            scroll_handles: HashMap::default(),
            zoom_debounce: HashMap::default(),
        });
        cx.observe_release(&entity, |diagrams, cx| diagrams.clear(cx))
            .detach();
        entity
    }

    fn allocate_generation(&mut self) -> u64 {
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        generation
    }

    fn retain_image(&mut self, image: &Arc<RenderImage>) {
        *self.image_refs.entry(image.id).or_default() += 1;
    }

    fn release_image(&mut self, image: Arc<RenderImage>, to_drop: &mut Vec<Arc<RenderImage>>) {
        let Some(count) = self.image_refs.get_mut(&image.id) else {
            to_drop.push(image);
            return;
        };
        if *count <= 1 {
            self.image_refs.remove(&image.id);
            to_drop.push(image);
        } else {
            *count -= 1;
        }
    }

    fn release_images(
        &mut self,
        images: Vec<Arc<RenderImage>>,
        to_drop: &mut Vec<Arc<RenderImage>>,
    ) {
        for image in images {
            self.release_image(image, to_drop);
        }
    }

    pub(crate) fn has_any(&self) -> bool {
        !self.cache.is_empty() || !self.order.is_empty()
    }

    pub(crate) fn shift_rows(&mut self, from_row: usize, delta: isize) {
        if delta == 0 || !self.has_any() {
            return;
        }
        for row in &mut self.mermaid_rows {
            if *row >= from_row {
                *row = (*row as isize + delta) as usize;
            }
        }
        for rows in self.source_rows.values_mut() {
            for row in rows {
                if *row >= from_row {
                    *row = (*row as isize + delta) as usize;
                }
            }
        }
        for row in self.key_row.values_mut() {
            if *row >= from_row {
                *row = (*row as isize + delta) as usize;
            }
        }
    }

    pub(crate) fn clear(&mut self, cx: &mut App) {
        let mut released = Vec::new();
        for mut cached in std::mem::take(&mut self.cache).into_values() {
            cached.take_images(&mut released);
        }
        let mut to_drop = Vec::new();
        self.release_images(released, &mut to_drop);
        self.image_refs.clear();
        self.theme = None;
        self.order.clear();
        self.mermaid_rows.clear();
        self.source_rows.clear();
        self.source_keys.clear();
        self.key_row.clear();
        self.row_start_indices.clear();
        self.zoom_levels.clear();
        self.scroll_handles.clear();
        self.zoom_debounce.clear();
        defer_drop_images(to_drop, cx);
    }

    pub(crate) fn sync(
        &mut self,
        document: &MarkdownDocument,
        rows: &PreviewRows,
        theme: MermaidTheme,
        cx: &mut Context<Self>,
    ) -> Vec<usize> {
        let MermaidLayout {
            order: new_order,
            mermaid_rows,
            source_rows,
            source_keys,
            key_row,
            row_start_indices,
        } = collect_mermaid_layout(document, rows);
        let theme_changed = self.theme.as_ref() != Some(&theme);
        self.mermaid_rows = mermaid_rows;
        self.source_rows = source_rows;
        self.source_keys = source_keys;
        self.key_row = key_row;
        self.row_start_indices = row_start_indices;

        if new_order.is_empty() {
            if !self.cache.is_empty() || !self.order.is_empty() {
                let mut released = Vec::new();
                for mut cached in std::mem::take(&mut self.cache).into_values() {
                    cached.take_images(&mut released);
                }
                let mut to_drop = Vec::new();
                self.release_images(released, &mut to_drop);
                self.order.clear();
                self.zoom_levels.clear();
                self.scroll_handles.clear();
                self.zoom_debounce.clear();
                defer_drop_images(to_drop, cx);
            }
            self.theme = Some(theme);
            return Vec::new();
        }

        let old_order = std::mem::replace(&mut self.order, new_order);
        let in_place_edit = single_source_edit(&old_order, &self.order);
        let view_state_changed = self.reconcile_view_state(&old_order, in_place_edit.is_some());
        self.ensure_scroll_handles();

        let max_scales = compute_max_scales(&self.source_keys, &self.zoom_levels);
        let mut to_drop = Vec::new();
        if theme_changed {
            let old_cache = std::mem::take(&mut self.cache);
            let order_snapshot = self.order.clone();
            for (idx, (_, source)) in order_snapshot.iter().enumerate() {
                if self.cache.contains_key(source) {
                    continue;
                }
                let fallback = old_cache
                    .get(source)
                    .and_then(CachedDiagram::current_display)
                    .or_else(|| {
                        in_place_edit
                            .as_ref()
                            .filter(|edit| edit.index == idx)
                            .and_then(|edit| old_cache.get(&edit.old_source))
                            .and_then(CachedDiagram::current_display)
                    });
                let scale = max_scales.get(source).copied().unwrap_or(1.0);
                let cached =
                    self.spawn_initial_render(source.clone(), theme.clone(), scale, fallback, cx);
                self.cache.insert(source.clone(), cached);
            }
            let mut released = Vec::new();
            for mut cached in old_cache.into_values() {
                cached.take_images(&mut released);
            }
            self.release_images(released, &mut to_drop);
            self.theme = Some(theme);
            defer_drop_images(to_drop, cx);
            return if view_state_changed {
                self.mermaid_rows.clone()
            } else {
                Vec::new()
            };
        }

        let order_snapshot = self.order.clone();
        for (idx, (_, source)) in order_snapshot.iter().enumerate() {
            if self.cache.contains_key(source) {
                continue;
            }
            let fallback = in_place_edit
                .as_ref()
                .filter(|edit| edit.index == idx)
                .and_then(|edit| self.cache.get(&edit.old_source))
                .and_then(CachedDiagram::current_display);
            let scale = max_scales.get(source).copied().unwrap_or(1.0);
            let cached =
                self.spawn_initial_render(source.clone(), theme.clone(), scale, fallback, cx);
            self.cache.insert(source.clone(), cached);
        }

        let new_sources: HashSet<&Arc<str>> = order_snapshot.iter().map(|(_, s)| s).collect();
        let mut released = Vec::new();
        self.cache.retain(|source, cached| {
            let keep = new_sources.contains(source);
            if !keep {
                cached.take_images(&mut released);
            }
            keep
        });
        self.release_images(released, &mut to_drop);
        defer_drop_images(to_drop, cx);

        for (source, target) in &max_scales {
            if self.cache.get(source).is_some_and(|c| {
                c.parsed_svg.is_some() && (c.rasterized_scale - *target).abs() >= 0.001
            }) {
                self.rerasterize_at(source, *target, cx);
            }
        }

        if view_state_changed {
            self.mermaid_rows.clone()
        } else {
            Vec::new()
        }
    }

    fn spawn_initial_render(
        &mut self,
        source: Arc<str>,
        theme: MermaidTheme,
        scale: f32,
        fallback_image: Option<(Arc<RenderImage>, Size<Pixels>)>,
        cx: &mut Context<Self>,
    ) -> CachedDiagram {
        if let Some((fallback, _)) = &fallback_image {
            self.retain_image(fallback);
        }
        let generation = self.allocate_generation();
        let svg_renderer = cx.svg_renderer();
        let preview = self.preview.clone();
        let source_for_task = source.clone();

        let cancel = CancelHandle::new();
        let cancel_for_task = cancel.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if cancel_for_task.is_cancelled() {
                        anyhow::bail!("cancelled");
                    }
                    let rendered = mermaid::render_to_svg_cancellable(
                        &source_for_task,
                        &theme,
                        &cancel_for_task,
                    )?;
                    if cancel_for_task.is_cancelled() {
                        anyhow::bail!("cancelled");
                    }
                    let tree = svg_renderer
                        .parse_svg(rendered.svg.as_bytes())
                        .map_err(|error| anyhow::anyhow!("{error}"))?;
                    if cancel_for_task.is_cancelled() {
                        anyhow::bail!("cancelled");
                    }
                    let tree = Arc::new(tree);
                    let image = svg_renderer
                        .render_parsed(&tree, scale)
                        .map_err(|error| anyhow::anyhow!("{error}"))?;
                    let logical_size = rendered
                        .size
                        .map(|(w, h)| size(px(w), px(h)))
                        .unwrap_or_else(|| fallback_base_size(&image, scale));
                    anyhow::Ok((tree, image, logical_size))
                })
                .await;
            let affected_rows = this
                .update(cx, |diagrams, cx| {
                    diagrams.finish_initial_render(&source, generation, result, cx)
                })
                .ok()
                .flatten();
            // EXTERNAL(gpui): Entity reads are forbidden while the same entity is leased; notify preview after `this.update` returns.
            if let Some(rows) = affected_rows {
                preview
                    .update(cx, |preview, cx| preview.on_mermaid_rows_updated(&rows, cx))
                    .ok();
            }
        });

        CachedDiagram {
            generation,
            render_image: None,
            parsed_svg: None,
            logical_size: None,
            fallback_image,
            rasterized_scale: scale,
            cancel: Some(cancel),
            _task: task,
        }
    }

    fn finish_initial_render(
        &mut self,
        source: &str,
        generation: u64,
        result: anyhow::Result<(Arc<ParsedSvg>, Arc<RenderImage>, Size<Pixels>)>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<usize>> {
        let matches = self
            .cache
            .get(source)
            .is_some_and(|cached| cached.generation == generation);
        if !matches {
            if let Ok((_, image, _)) = result {
                defer_drop_images(vec![image], cx);
            }
            return None;
        }
        let mut to_drop = Vec::new();
        let (old_fallback, rendered_scale, new_image) = {
            let cached = self.cache.get_mut(source)?;
            let old_fallback = cached.fallback_image.take().map(|(img, _)| img);
            let rendered_scale = cached.rasterized_scale;
            let new_image = match result {
                Ok((tree, image, logical_size)) => {
                    let retained = image.clone();
                    cached.parsed_svg = Some(tree);
                    cached.logical_size = Some(logical_size);
                    cached.render_image = Some(Ok(image));
                    Some(retained)
                }
                Err(error) => {
                    cached.render_image = Some(Err(error));
                    None
                }
            };
            (old_fallback, rendered_scale, new_image)
        };
        let succeeded = new_image.is_some();
        if let Some(image) = new_image {
            self.retain_image(&image);
        }
        if let Some(old_fallback) = old_fallback {
            self.release_image(old_fallback, &mut to_drop);
        }
        defer_drop_images(to_drop, cx);
        if succeeded {
            let target = self.target_scale(source);
            if (rendered_scale - target).abs() >= 0.001 {
                self.rerasterize_at(source, target, cx);
            }
        }
        Some(self.source_rows.get(source).cloned().unwrap_or_default())
    }

    fn finish_rerasterize(
        &mut self,
        source: &str,
        generation: u64,
        result: anyhow::Result<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<usize>> {
        let matches = self
            .cache
            .get(source)
            .is_some_and(|cached| cached.generation == generation);
        if !matches {
            if let Ok(image) = result {
                defer_drop_images(vec![image], cx);
            }
            return None;
        }
        let mut to_drop = Vec::new();
        let (old_fallback, new_image) = {
            let cached = self.cache.get_mut(source)?;
            let old_fallback = cached.fallback_image.take().map(|(img, _)| img);
            let new_image = result.as_ref().ok().cloned();
            cached.render_image = Some(result);
            (old_fallback, new_image)
        };
        if let Some(image) = new_image {
            self.retain_image(&image);
        }
        if let Some(old_fallback) = old_fallback {
            self.release_image(old_fallback, &mut to_drop);
        }
        defer_drop_images(to_drop, cx);
        Some(self.source_rows.get(source).cloned().unwrap_or_default())
    }

    fn reconcile_view_state(
        &mut self,
        old_order: &[(DiagramKey, Arc<str>)],
        is_single_source_edit: bool,
    ) -> bool {
        if is_single_source_edit {
            let mut changed = false;
            let mut next_zooms = HashMap::default();
            let mut next_scrolls = HashMap::default();
            let mut next_debounces = HashMap::default();
            for ((old_key, _), (new_key, _)) in old_order.iter().zip(self.order.iter()) {
                if let Some(zoom) = self.zoom_levels.remove(old_key) {
                    if old_key != new_key {
                        changed = true;
                    }
                    next_zooms.insert(*new_key, zoom);
                }
                if let Some(handle) = self.scroll_handles.remove(old_key) {
                    next_scrolls.insert(*new_key, handle);
                }
                if let Some(task) = self.zoom_debounce.remove(old_key) {
                    next_debounces.insert(*new_key, task);
                }
            }
            if !self.zoom_levels.is_empty() {
                changed = true;
            }
            self.zoom_levels = next_zooms;
            self.scroll_handles = next_scrolls;
            self.zoom_debounce = next_debounces;
            return changed;
        }

        let mut old_counts: HashMap<&Arc<str>, usize> = HashMap::default();
        for (_, source) in old_order {
            *old_counts.entry(source).or_default() += 1;
        }
        let mut ambiguous_keys = HashSet::default();
        for (source, keys) in &self.source_keys {
            let old_count = old_counts.get(source).copied().unwrap_or(0);
            if old_count > 0 && keys.len() != old_count && (old_count > 1 || keys.len() > 1) {
                ambiguous_keys.extend(keys.iter().copied());
            }
        }

        let active_keys: HashSet<DiagramKey> = self.order.iter().map(|(key, _)| *key).collect();
        let prev_zooms = self.zoom_levels.len();
        self.zoom_levels
            .retain(|key, _| active_keys.contains(key) && !ambiguous_keys.contains(key));
        self.scroll_handles
            .retain(|key, _| active_keys.contains(key) && !ambiguous_keys.contains(key));
        self.zoom_debounce
            .retain(|key, _| active_keys.contains(key) && !ambiguous_keys.contains(key));
        self.zoom_levels.len() != prev_zooms
    }

    fn ensure_scroll_handles(&mut self) {
        for (key, _) in &self.order {
            self.scroll_handles.entry(*key).or_default();
        }
    }

    fn target_scale(&self, source: &str) -> f32 {
        self.source_keys
            .get(source)
            .into_iter()
            .flatten()
            .map(|key| self.zoom_level(*key))
            .fold(0.0_f32, f32::max)
            .max(MIN_ZOOM)
    }

    pub(crate) fn row_for_key(&self, key: DiagramKey) -> Option<usize> {
        self.key_row.get(&key).copied()
    }

    pub(crate) fn row_start_index(&self, row_id: u64) -> usize {
        self.row_start_indices.get(&row_id).copied().unwrap_or(0)
    }

    pub(crate) fn view(&self, source: &str) -> DiagramView {
        let Some(cached) = self.cache.get(source) else {
            return DiagramView::Pending { fallback: None };
        };
        match &cached.render_image {
            Some(Ok(image)) => DiagramView::Ready {
                image: image.clone(),
                base_size: cached
                    .logical_size
                    .unwrap_or_else(|| fallback_base_size(image, cached.rasterized_scale)),
            },
            Some(Err(_)) => DiagramView::Failed,
            None => DiagramView::Pending {
                fallback: cached.fallback_image.clone(),
            },
        }
    }

    pub(crate) fn zoom_level(&self, key: DiagramKey) -> f32 {
        self.zoom_levels.get(&key).copied().unwrap_or(1.0)
    }

    pub(crate) fn scroll_handle(&self, key: DiagramKey) -> Option<ScrollHandle> {
        self.scroll_handles.get(&key).cloned()
    }

    pub(crate) fn set_zoom_level(
        &mut self,
        key: DiagramKey,
        source: Arc<str>,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.zoom_level(key);
        let mut clamped = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let moving_toward_one = (clamped - 1.0).abs() < (previous - 1.0).abs();
        let crossed_one = (previous < 1.0 && clamped > 1.0) || (previous > 1.0 && clamped < 1.0);
        if (crossed_one || moving_toward_one) && (clamped - 1.0).abs() < ZOOM_SNAP_EPSILON {
            clamped = 1.0;
        }
        if (clamped - previous).abs() < 0.001 {
            return false;
        }
        if clamped == 1.0 {
            self.zoom_levels.remove(&key);
        } else {
            self.zoom_levels.insert(key, clamped);
        }

        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(ZOOM_RERASTERIZE_DEBOUNCE)
                .await;
            this.update(cx, |diagrams, cx| {
                diagrams.zoom_debounce.remove(&key);
                let target = diagrams.target_scale(&source);
                diagrams.rerasterize_at(&source, target, cx);
            })
            .ok();
        });
        self.zoom_debounce.insert(key, task);
        true
    }

    fn rerasterize_at(&mut self, source: &str, target_scale: f32, cx: &mut Context<Self>) {
        let (parsed_svg, logical_size, new_fallback, released) = {
            let Some(cached) = self.cache.get_mut(source) else {
                return;
            };
            let Some(parsed_svg) = cached.parsed_svg.clone() else {
                return;
            };
            if (cached.rasterized_scale - target_scale).abs() < 0.001 {
                return;
            }
            let logical_size = cached.logical_size;
            let mut released = Vec::new();
            let new_fallback = match cached.render_image.take() {
                Some(Ok(image)) => {
                    if let Some((old_fallback, _)) = cached.fallback_image.take() {
                        released.push(old_fallback);
                    }
                    let base = logical_size
                        .unwrap_or_else(|| fallback_base_size(&image, cached.rasterized_scale));
                    Some((image, base))
                }
                _ => cached.fallback_image.take(),
            };
            (parsed_svg, logical_size, new_fallback, released)
        };

        let generation = self.allocate_generation();
        let svg_renderer = cx.svg_renderer();
        let preview = self.preview.clone();
        let source_owned: Arc<str> = Arc::from(source);
        let parsed_for_task = parsed_svg.clone();
        let source_for_task = source_owned.clone();

        let cancel = CancelHandle::new();
        let cancel_for_task = cancel.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if cancel_for_task.is_cancelled() {
                        anyhow::bail!("cancelled");
                    }
                    svg_renderer
                        .render_parsed(&parsed_for_task, target_scale)
                        .map_err(|error| anyhow::anyhow!("{error}"))
                })
                .await;
            let affected_rows = this
                .update(cx, |diagrams, cx| {
                    diagrams.finish_rerasterize(&source_for_task, generation, result, cx)
                })
                .ok()
                .flatten();
            // EXTERNAL(gpui): Entity reads are forbidden while the same entity is leased; notify preview after `this.update` returns.
            if let Some(rows) = affected_rows {
                preview
                    .update(cx, |preview, cx| preview.on_mermaid_rows_updated(&rows, cx))
                    .ok();
            }
        });

        self.cache.insert(
            source_owned,
            CachedDiagram {
                generation,
                render_image: None,
                parsed_svg: Some(parsed_svg),
                logical_size,
                fallback_image: new_fallback,
                rasterized_scale: target_scale,
                cancel: Some(cancel),
                _task: task,
            },
        );
        if !released.is_empty() {
            let mut to_drop = Vec::new();
            self.release_images(released, &mut to_drop);
            defer_drop_images(to_drop, cx);
        }
    }
}

struct InPlaceEdit {
    index: usize,
    old_source: Arc<str>,
}

fn single_source_edit(
    old_order: &[(DiagramKey, Arc<str>)],
    new_order: &[(DiagramKey, Arc<str>)],
) -> Option<InPlaceEdit> {
    if old_order.len() != new_order.len() {
        return None;
    }
    let mut found: Option<InPlaceEdit> = None;
    for (index, ((_, old_source), (_, new_source))) in
        old_order.iter().zip(new_order.iter()).enumerate()
    {
        if old_source != new_source {
            if found.is_some() {
                return None;
            }
            found = Some(InPlaceEdit {
                index,
                old_source: old_source.clone(),
            });
        }
    }
    found
}

fn compute_max_scales(
    source_keys: &HashMap<Arc<str>, Vec<DiagramKey>>,
    zoom_levels: &HashMap<DiagramKey, f32>,
) -> HashMap<Arc<str>, f32> {
    let mut max_scales: HashMap<Arc<str>, f32> = HashMap::default();
    for (source, keys) in source_keys {
        let max_zoom = keys
            .iter()
            .map(|key| zoom_levels.get(key).copied().unwrap_or(1.0))
            .fold(0.0_f32, f32::max)
            .max(MIN_ZOOM);
        max_scales.insert(source.clone(), max_zoom);
    }
    max_scales
}

fn defer_drop_images(to_drop: Vec<Arc<RenderImage>>, cx: &mut App) {
    // EXTERNAL(gpui): `drop_image` may run while a window is borrowed; defer so every window frees GPU tiles.
    if !to_drop.is_empty() {
        cx.defer(move |cx| {
            for image in to_drop {
                cx.drop_image(image, None);
            }
        });
    }
}

pub(crate) fn is_mermaid_code(code: &CodeBlock) -> bool {
    code.language()
        .is_some_and(|language| language.eq_ignore_ascii_case("mermaid"))
}

struct MermaidLayout {
    order: Vec<(DiagramKey, Arc<str>)>,
    mermaid_rows: Vec<usize>,
    source_rows: HashMap<Arc<str>, Vec<usize>>,
    source_keys: HashMap<Arc<str>, Vec<DiagramKey>>,
    key_row: HashMap<DiagramKey, usize>,
    row_start_indices: HashMap<u64, usize>,
}

fn collect_mermaid_layout(document: &MarkdownDocument, rows: &PreviewRows) -> MermaidLayout {
    let mut order = Vec::new();
    let mut mermaid_rows = Vec::new();
    let mut source_rows: HashMap<Arc<str>, Vec<usize>> = HashMap::default();
    let mut source_keys: HashMap<Arc<str>, Vec<DiagramKey>> = HashMap::default();
    let mut key_row: HashMap<DiagramKey, usize> = HashMap::default();
    let mut row_start_indices = HashMap::default();

    let row_count = rows.len(document);
    let mut last_block_ix: Option<usize> = None;
    let mut block_diagram_index = 0usize;

    for row_ix in 0..row_count {
        let block_ix = rows.block_ix(row_ix);
        if last_block_ix != Some(block_ix) {
            last_block_ix = Some(block_ix);
            block_diagram_index = 0;
        }
        let block = &document.blocks()[block_ix];
        let block_id = block.id().as_u64();
        let start_index = block_diagram_index;
        let before = order.len();

        match (block.kind(), rows.list_items(row_ix)) {
            (BlockKind::List(list), Some(items)) => {
                for item in &list.items()[items] {
                    for child in item.children() {
                        collect_mermaid_in_kind(
                            child,
                            block_id,
                            &mut block_diagram_index,
                            &mut order,
                        );
                    }
                }
            }
            (kind, _) => {
                collect_mermaid_in_kind(kind, block_id, &mut block_diagram_index, &mut order);
            }
        }

        if order.len() > before {
            mermaid_rows.push(row_ix);
            if start_index > 0 {
                row_start_indices.insert(rows.id(row_ix, document), start_index);
            }
            for (key, source) in &order[before..] {
                key_row.insert(*key, row_ix);
                source_keys.entry(source.clone()).or_default().push(*key);
                let rows_for_source = source_rows.entry(source.clone()).or_default();
                if rows_for_source.last().copied() != Some(row_ix) {
                    rows_for_source.push(row_ix);
                }
            }
        }
    }

    MermaidLayout {
        order,
        mermaid_rows,
        source_rows,
        source_keys,
        key_row,
        row_start_indices,
    }
}

fn collect_mermaid_in_kind(
    kind: &BlockKind,
    block_id: u64,
    index: &mut usize,
    out: &mut Vec<(DiagramKey, Arc<str>)>,
) {
    match kind {
        BlockKind::Code(code) if is_mermaid_code(code) => {
            let key = DiagramKey {
                block_id,
                index: *index,
            };
            *index += 1;
            out.push((key, code.code().clone()));
        }
        BlockKind::Quote(children) => {
            for child in children {
                collect_mermaid_in_kind(child, block_id, index, out);
            }
        }
        BlockKind::Footnote(note) => {
            for child in note.children() {
                collect_mermaid_in_kind(child, block_id, index, out);
            }
        }
        BlockKind::Callout(callout) => {
            for child in callout.children() {
                collect_mermaid_in_kind(child, block_id, index, out);
            }
        }
        BlockKind::List(list) => {
            for item in list.items() {
                for child in item.children() {
                    collect_mermaid_in_kind(child, block_id, index, out);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn mermaid_zoom_ticks(delta: ScrollDelta) -> f32 {
    match delta {
        ScrollDelta::Lines(lines) => lines.y,
        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / PIXELS_PER_ZOOM_TICK,
    }
    .clamp(-1.0, 1.0)
}

fn fallback_base_size(image: &RenderImage, rasterized_scale: f32) -> Size<Pixels> {
    let device_size = image.size(0);
    let device_scale = SMOOTH_SVG_SCALE_FACTOR * rasterized_scale;
    size(
        px(device_size.width.0 as f32 / device_scale),
        px(device_size.height.0 as f32 / device_scale),
    )
}

pub fn build_mermaid_theme(font_family: &str, theme: &Theme) -> MermaidTheme {
    let font_family = match font_family {
        ".AppleSystemUIFontMonospaced" => "monospace",
        other if other.starts_with('.') => "sans-serif",
        other => other,
    };
    MermaidTheme {
        dark_mode: theme.is_dark(),
        font_family: font_family.to_string(),
        background: hsla_to_color(theme.background),
        surface: hsla_to_color(theme.secondary),
        container: hsla_to_color(theme.muted),
        border: hsla_to_color(theme.border),
        text: hsla_to_color(theme.foreground),
        warning: hsla_to_color(theme.warning),
        error: hsla_to_color(theme.danger),
        accents: [
            theme.chart_1,
            theme.chart_2,
            theme.chart_3,
            theme.chart_4,
            theme.chart_5,
            theme.info,
            theme.success,
            theme.warning,
        ]
        .map(hsla_to_color),
    }
}

fn hsla_to_color(color: Hsla) -> MermaidColor {
    let rgba = Rgba::from(color);
    MermaidColor::from_rgba_f32(rgba.r, rgba.g, rgba.b, rgba.a)
}
