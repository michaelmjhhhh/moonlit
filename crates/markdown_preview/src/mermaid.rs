use std::sync::Arc;
use std::time::Duration;

use foldhash::{HashMap, HashSet};
use gpui_kit::component::Theme;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Hsla, ParsedSvg, Pixels, RenderImage, Rgba,
    SMOOTH_SVG_SCALE_FACTOR, ScrollDelta, ScrollHandle, Size, Task, WeakEntity, px, size,
};
use markdown::{BlockKind, CodeBlock, MarkdownDocument};
use mermaid::{MermaidColor, MermaidTheme};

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
    _task: Task<()>,
}

impl CachedDiagram {
    fn collect_images(&self, out: &mut Vec<Arc<RenderImage>>) {
        if let Some(Ok(image)) = &self.render_image {
            out.push(image.clone());
        }
        if let Some((fallback, _)) = &self.fallback_image {
            out.push(fallback.clone());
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
    order: Vec<(DiagramKey, Arc<str>)>,
    mermaid_rows: Vec<usize>,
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
            order: Vec::new(),
            mermaid_rows: Vec::new(),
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

    pub(crate) fn clear(&mut self, cx: &mut App) {
        let mut images = Vec::new();
        for cached in std::mem::take(&mut self.cache).into_values() {
            cached.collect_images(&mut images);
        }
        self.theme = None;
        self.order.clear();
        self.mermaid_rows.clear();
        self.row_start_indices.clear();
        self.zoom_levels.clear();
        self.scroll_handles.clear();
        self.zoom_debounce.clear();
        drop_unused_images(images, &self.cache, cx);
    }

    pub(crate) fn sync(
        &mut self,
        document: &MarkdownDocument,
        rows: &PreviewRows,
        theme: MermaidTheme,
        cx: &mut Context<Self>,
    ) -> bool {
        let MermaidLayout {
            order: new_order,
            mermaid_rows,
            row_start_indices,
        } = collect_mermaid_layout(document, rows);
        let theme_changed = self.theme.as_ref() != Some(&theme);
        self.mermaid_rows = mermaid_rows;
        self.row_start_indices = row_start_indices;

        if new_order.is_empty() {
            let had_state = !self.cache.is_empty() || !self.order.is_empty();
            if had_state {
                let mut images = Vec::new();
                for cached in std::mem::take(&mut self.cache).into_values() {
                    cached.collect_images(&mut images);
                }
                self.order.clear();
                self.zoom_levels.clear();
                self.scroll_handles.clear();
                self.zoom_debounce.clear();
                drop_unused_images(images, &self.cache, cx);
            }
            self.theme = Some(theme);
            return false;
        }

        let old_order = std::mem::replace(&mut self.order, new_order);
        let view_state_changed = self.reconcile_view_state(&old_order);
        self.ensure_scroll_handles();

        let mut discarded = Vec::new();
        if theme_changed {
            let old_cache = std::mem::take(&mut self.cache);
            let order_snapshot = self.order.clone();
            for (idx, (_, source)) in order_snapshot.iter().enumerate() {
                if self.cache.contains_key(source) {
                    continue;
                }
                let fallback = fallback_for(idx, &old_order, order_snapshot.len(), &old_cache);
                let scale = self.target_scale(source);
                let cached =
                    self.spawn_initial_render(source.clone(), theme.clone(), scale, fallback, cx);
                self.cache.insert(source.clone(), cached);
            }
            for cached in old_cache.into_values() {
                cached.collect_images(&mut discarded);
            }
            self.theme = Some(theme);
            drop_unused_images(discarded, &self.cache, cx);
            return view_state_changed;
        }

        let order_snapshot = self.order.clone();
        for (idx, (_, source)) in order_snapshot.iter().enumerate() {
            if self.cache.contains_key(source) {
                continue;
            }
            let fallback = fallback_for(idx, &old_order, order_snapshot.len(), &self.cache);
            let scale = self.target_scale(source);
            let cached =
                self.spawn_initial_render(source.clone(), theme.clone(), scale, fallback, cx);
            self.cache.insert(source.clone(), cached);
        }

        let new_sources: HashSet<&Arc<str>> = order_snapshot.iter().map(|(_, s)| s).collect();
        self.cache.retain(|source, cached| {
            let keep = new_sources.contains(source);
            if !keep {
                cached.collect_images(&mut discarded);
            }
            keep
        });
        drop_unused_images(discarded, &self.cache, cx);

        // If an occurrence's zoom state changed or a zoomed duplicate was removed,
        // ensure the retained cache entry matches the active maximum zoom scale.
        for source in new_sources {
            let target = self.target_scale(source);
            if self.cache.get(source).is_some_and(|c| {
                c.parsed_svg.is_some() && (c.rasterized_scale - target).abs() >= 0.001
            }) {
                self.rerasterize(source, cx);
            }
        }

        view_state_changed
    }

    fn spawn_initial_render(
        &mut self,
        source: Arc<str>,
        theme: MermaidTheme,
        scale: f32,
        fallback_image: Option<(Arc<RenderImage>, Size<Pixels>)>,
        cx: &mut Context<Self>,
    ) -> CachedDiagram {
        let generation = self.allocate_generation();
        let svg_renderer = cx.svg_renderer();
        let source_for_task = source.clone();

        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let rendered = mermaid::render_to_svg(&source_for_task, &theme)?;
                    let tree = svg_renderer
                        .parse_svg(rendered.svg.as_bytes())
                        .map_err(|error| anyhow::anyhow!("{error}"))?;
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
            this.update(cx, |diagrams, cx| {
                diagrams.finish_initial_render(&source, generation, result, cx);
            })
            .ok();
        });

        CachedDiagram {
            generation,
            render_image: None,
            parsed_svg: None,
            logical_size: None,
            fallback_image,
            rasterized_scale: scale,
            _task: task,
        }
    }

    fn finish_initial_render(
        &mut self,
        source: &str,
        generation: u64,
        result: anyhow::Result<(Arc<ParsedSvg>, Arc<RenderImage>, Size<Pixels>)>,
        cx: &mut Context<Self>,
    ) {
        let Some(cached) = self.cache.get_mut(source) else {
            if let Ok((_, image, _)) = result {
                drop_unused_images(vec![image], &self.cache, cx);
            }
            return;
        };
        if cached.generation != generation {
            if let Ok((_, image, _)) = result {
                drop_unused_images(vec![image], &self.cache, cx);
            }
            return;
        }
        let old_fallback = cached.fallback_image.take().map(|(img, _)| img);
        match result {
            Ok((tree, image, logical_size)) => {
                cached.parsed_svg = Some(tree);
                cached.logical_size = Some(logical_size);
                cached.render_image = Some(Ok(image));
            }
            Err(error) => {
                cached.render_image = Some(Err(error));
            }
        }
        if let Some(old_fallback) = old_fallback {
            drop_unused_images(vec![old_fallback], &self.cache, cx);
        }
        self.notify_preview(cx);
    }

    fn finish_rerasterize(
        &mut self,
        source: &str,
        generation: u64,
        result: anyhow::Result<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let Some(cached) = self.cache.get_mut(source) else {
            if let Ok(image) = result {
                drop_unused_images(vec![image], &self.cache, cx);
            }
            return;
        };
        if cached.generation != generation {
            if let Ok(image) = result {
                drop_unused_images(vec![image], &self.cache, cx);
            }
            return;
        }
        let old_fallback = cached.fallback_image.take().map(|(img, _)| img);
        cached.render_image = Some(result);
        if let Some(old_fallback) = old_fallback {
            drop_unused_images(vec![old_fallback], &self.cache, cx);
        }
        self.notify_preview(cx);
    }

    fn notify_preview(&self, cx: &mut App) {
        let preview = self.preview.clone();
        preview
            .update(cx, |preview, cx| preview.on_mermaid_updated(cx))
            .ok();
    }

    fn reconcile_view_state(&mut self, old_order: &[(DiagramKey, Arc<str>)]) -> bool {
        let mut changed = false;
        let active_keys: HashSet<DiagramKey> = self.order.iter().map(|(key, _)| *key).collect();

        // When a diagram is edited in place, its block fingerprint (and thus BlockId)
        // changes while its position in the document's diagram list stays the same.
        // Migrate its zoom and scroll state only when the diagram count is unchanged
        // and neither key matches another surviving diagram.
        if old_order.len() == self.order.len() {
            let old_keys: HashSet<DiagramKey> = old_order.iter().map(|(key, _)| *key).collect();
            for ((old_key, _), (new_key, _)) in old_order.iter().zip(self.order.iter()) {
                if old_key != new_key
                    && !active_keys.contains(old_key)
                    && !old_keys.contains(new_key)
                {
                    if let Some(zoom) = self.zoom_levels.remove(old_key) {
                        self.zoom_levels.insert(*new_key, zoom);
                        changed = true;
                    }
                    if let Some(handle) = self.scroll_handles.remove(old_key) {
                        self.scroll_handles.insert(*new_key, handle);
                    }
                    if let Some(task) = self.zoom_debounce.remove(old_key) {
                        self.zoom_debounce.insert(*new_key, task);
                    }
                }
            }
        }

        let prev_zooms = self.zoom_levels.len();
        self.zoom_levels.retain(|key, _| active_keys.contains(key));
        if self.zoom_levels.len() != prev_zooms {
            changed = true;
        }
        self.scroll_handles
            .retain(|key, _| active_keys.contains(key));
        self.zoom_debounce
            .retain(|key, _| active_keys.contains(key));
        changed
    }

    fn ensure_scroll_handles(&mut self) {
        for (key, _) in &self.order {
            self.scroll_handles.entry(*key).or_default();
        }
    }

    fn target_scale(&self, source: &str) -> f32 {
        self.order
            .iter()
            .filter(|(_, s)| s.as_ref() == source)
            .map(|(key, _)| self.zoom_level(*key))
            .fold(0.0_f32, f32::max)
            .max(MIN_ZOOM)
    }

    pub(crate) fn mermaid_rows(&self) -> &[usize] {
        &self.mermaid_rows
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
                diagrams.rerasterize(&source, cx);
            })
            .ok();
        });
        self.zoom_debounce.insert(key, task);
        true
    }

    fn rerasterize(&mut self, source: &str, cx: &mut Context<Self>) {
        let target_scale = self.target_scale(source);
        let (parsed_svg, logical_size, new_fallback, discarded) = {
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
            let mut discarded = Vec::new();
            let new_fallback = match cached.render_image.take() {
                Some(Ok(image)) => {
                    if let Some((old_fallback, _)) = cached.fallback_image.take() {
                        discarded.push(old_fallback);
                    }
                    let base = logical_size
                        .unwrap_or_else(|| fallback_base_size(&image, cached.rasterized_scale));
                    Some((image, base))
                }
                _ => cached.fallback_image.take(),
            };
            (parsed_svg, logical_size, new_fallback, discarded)
        };

        let generation = self.allocate_generation();
        let svg_renderer = cx.svg_renderer();
        let source_owned: Arc<str> = Arc::from(source);
        let parsed_for_task = parsed_svg.clone();
        let source_for_task = source_owned.clone();

        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    svg_renderer
                        .render_parsed(&parsed_for_task, target_scale)
                        .map_err(|error| anyhow::anyhow!("{error}"))
                })
                .await;
            this.update(cx, |diagrams, cx| {
                diagrams.finish_rerasterize(&source_for_task, generation, result, cx);
            })
            .ok();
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
                _task: task,
            },
        );
        if !discarded.is_empty() {
            drop_unused_images(discarded, &self.cache, cx);
        }
    }
}

fn fallback_for(
    idx: usize,
    old_order: &[(DiagramKey, Arc<str>)],
    new_len: usize,
    old_cache: &HashMap<Arc<str>, CachedDiagram>,
) -> Option<(Arc<RenderImage>, Size<Pixels>)> {
    if old_order.len() != new_len {
        return None;
    }
    let (_, old_source) = old_order.get(idx)?;
    old_cache.get(old_source)?.current_display()
}

fn drop_unused_images(
    candidates: Vec<Arc<RenderImage>>,
    cache: &HashMap<Arc<str>, CachedDiagram>,
    cx: &mut App,
) {
    if candidates.is_empty() {
        return;
    }
    let mut live = HashSet::default();
    for cached in cache.values() {
        if let Some(Ok(image)) = &cached.render_image {
            live.insert(image.id);
        }
        if let Some((fallback, _)) = &cached.fallback_image {
            live.insert(fallback.id);
        }
    }
    let mut seen = HashSet::default();
    let to_drop: Vec<Arc<RenderImage>> = candidates
        .into_iter()
        .filter(|image| !live.contains(&image.id) && seen.insert(image.id))
        .collect();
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
    row_start_indices: HashMap<u64, usize>,
}

fn collect_mermaid_layout(document: &MarkdownDocument, rows: &PreviewRows) -> MermaidLayout {
    let mut order = Vec::new();
    let mut mermaid_rows = Vec::new();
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
        }
    }

    MermaidLayout {
        order,
        mermaid_rows,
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

pub(crate) fn build_mermaid_theme(font_family: &str, theme: &Theme) -> MermaidTheme {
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
