use std::sync::{Arc, OnceLock};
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

pub(crate) const MERMAID_ZOOM_STEP: f32 = 0.1;
const PIXELS_PER_ZOOM_TICK: f32 = 20.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
const ZOOM_SNAP_EPSILON: f32 = 0.05;
const ZOOM_RERASTERIZE_DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DiagramKey {
    pub(crate) block_start: usize,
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
    render_image: Arc<OnceLock<anyhow::Result<Arc<RenderImage>>>>,
    parsed_svg: Arc<OnceLock<Arc<ParsedSvg>>>,
    fallback_image: Option<(Arc<RenderImage>, f32)>,
    rasterized_scale: f32,
    _task: Task<()>,
}

impl CachedDiagram {
    fn new(
        source: Arc<str>,
        theme: MermaidTheme,
        zoom: f32,
        fallback_image: Option<(Arc<RenderImage>, f32)>,
        preview: WeakEntity<MarkdownPreview>,
        cx: &mut Context<MermaidDiagrams>,
    ) -> Self {
        let render_image = Arc::new(OnceLock::<anyhow::Result<Arc<RenderImage>>>::new());
        let parsed_svg = Arc::new(OnceLock::<Arc<ParsedSvg>>::new());
        let svg_renderer = cx.svg_renderer();

        let task = cx.spawn({
            let render_image = render_image.clone();
            let parsed_svg = parsed_svg.clone();
            let fallback_image = fallback_image.clone();
            async move |_, cx| {
                let value = cx
                    .background_spawn(async move {
                        let svg_string = mermaid::render_to_svg(&source, &theme)?;
                        let tree = svg_renderer
                            .parse_svg(svg_string.as_bytes())
                            .map_err(|error| anyhow::anyhow!("{error}"))?;
                        let tree = Arc::new(tree);
                        let image = svg_renderer
                            .render_parsed(&tree, zoom)
                            .map_err(|error| anyhow::anyhow!("{error}"))?;
                        anyhow::Ok((tree, image))
                    })
                    .await;
                let value = match value {
                    Ok((tree, image)) => {
                        parsed_svg.set(tree).ok();
                        Ok(image)
                    }
                    Err(error) => Err(error),
                };
                render_image.set(value).ok();
                Self::on_render_complete(preview, fallback_image, cx);
            }
        });

        Self {
            render_image,
            parsed_svg,
            fallback_image,
            rasterized_scale: zoom,
            _task: task,
        }
    }

    fn new_from_parsed(
        parsed_svg: Arc<ParsedSvg>,
        rasterized_scale: f32,
        fallback_image: Option<(Arc<RenderImage>, f32)>,
        preview: WeakEntity<MarkdownPreview>,
        cx: &mut Context<MermaidDiagrams>,
    ) -> Self {
        let render_image = Arc::new(OnceLock::<anyhow::Result<Arc<RenderImage>>>::new());
        let parsed_svg_cell = Arc::new(OnceLock::new());
        parsed_svg_cell.set(parsed_svg.clone()).ok();
        let svg_renderer = cx.svg_renderer();

        let task = cx.spawn({
            let render_image = render_image.clone();
            let fallback_image = fallback_image.clone();
            async move |_, cx| {
                let value = cx
                    .background_spawn(async move {
                        svg_renderer
                            .render_parsed(&parsed_svg, rasterized_scale)
                            .map_err(|error| anyhow::anyhow!("{error}"))
                    })
                    .await;
                render_image.set(value).ok();
                Self::on_render_complete(preview, fallback_image, cx);
            }
        });

        Self {
            render_image,
            parsed_svg: parsed_svg_cell,
            fallback_image,
            rasterized_scale,
            _task: task,
        }
    }

    fn on_render_complete(
        preview: WeakEntity<MarkdownPreview>,
        fallback_image: Option<(Arc<RenderImage>, f32)>,
        cx: &mut gpui_kit::AsyncApp,
    ) {
        preview
            .update(cx, |preview, cx| {
                if let Some((fallback_image, _)) = fallback_image {
                    cx.drop_image(fallback_image, None);
                }
                preview.on_mermaid_updated(cx);
            })
            .ok();
    }

    fn collect_images(&self, out: &mut Vec<Arc<RenderImage>>) {
        if let Some(Ok(image)) = self.render_image.get() {
            out.push(image.clone());
        }
        if let Some((fallback, _)) = &self.fallback_image {
            out.push(fallback.clone());
        }
    }
}

pub(crate) struct MermaidDiagrams {
    preview: WeakEntity<MarkdownPreview>,
    theme: Option<MermaidTheme>,
    cache: HashMap<Arc<str>, CachedDiagram>,
    order: Vec<(DiagramKey, Arc<str>)>,
    showing_code: HashSet<DiagramKey>,
    zoom_levels: HashMap<DiagramKey, f32>,
    scroll_handles: HashMap<DiagramKey, ScrollHandle>,
    zoom_debounce: HashMap<DiagramKey, Task<()>>,
}

impl MermaidDiagrams {
    pub(crate) fn new(preview: WeakEntity<MarkdownPreview>, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self {
            preview,
            theme: None,
            cache: HashMap::default(),
            order: Vec::new(),
            showing_code: HashSet::default(),
            zoom_levels: HashMap::default(),
            scroll_handles: HashMap::default(),
            zoom_debounce: HashMap::default(),
        });
        cx.observe_release(&entity, |diagrams, cx| diagrams.clear(cx))
            .detach();
        entity
    }

    pub(crate) fn clear(&mut self, cx: &mut App) {
        let mut images = Vec::new();
        for cached in std::mem::take(&mut self.cache).into_values() {
            cached.collect_images(&mut images);
        }
        self.theme = None;
        self.order.clear();
        self.showing_code.clear();
        self.zoom_levels.clear();
        self.scroll_handles.clear();
        self.zoom_debounce.clear();
        // EXTERNAL(gpui): `drop_image` may run while a window is borrowed; defer so every window frees GPU tiles.
        if !images.is_empty() {
            cx.defer(move |cx| {
                for image in images {
                    cx.drop_image(image, None);
                }
            });
        }
    }

    pub(crate) fn sync(
        &mut self,
        document: &MarkdownDocument,
        theme: MermaidTheme,
        cx: &mut Context<Self>,
    ) {
        let new_order = collect_mermaid_blocks(document);
        let theme_changed = self.theme.as_ref() != Some(&theme);

        if new_order.is_empty() {
            if !self.cache.is_empty() || !self.order.is_empty() {
                self.drop_all_cached(cx);
                self.order.clear();
                self.showing_code.clear();
                self.zoom_levels.clear();
                self.scroll_handles.clear();
                self.zoom_debounce.clear();
            }
            self.theme = Some(theme);
            return;
        }

        if theme_changed {
            let old_cache = std::mem::take(&mut self.cache);
            let old_order = std::mem::take(&mut self.order);
            let mut preserved = HashSet::default();
            for (idx, (key, source)) in new_order.iter().enumerate() {
                if self.cache.contains_key(source) {
                    continue;
                }
                let fallback =
                    fallback_for(idx, &old_order, new_order.len(), &old_cache, &mut preserved);
                let zoom = self.zoom_level(*key);
                let cached = CachedDiagram::new(
                    source.clone(),
                    theme.clone(),
                    zoom,
                    fallback,
                    self.preview.clone(),
                    cx,
                );
                self.cache.insert(source.clone(), cached);
            }
            for cached in old_cache.into_values() {
                drop_unpreserved_images(&cached, &preserved, cx);
            }
            self.theme = Some(theme);
            self.order = new_order;
            self.ensure_scroll_handles();
            self.prune_view_state();
            return;
        }

        let mut preserved = HashSet::default();
        for (idx, (key, source)) in new_order.iter().enumerate() {
            if self.cache.contains_key(source) {
                continue;
            }
            let fallback = fallback_for(
                idx,
                &self.order,
                new_order.len(),
                &self.cache,
                &mut preserved,
            );
            let zoom = self.zoom_level(*key);
            let cached = CachedDiagram::new(
                source.clone(),
                theme.clone(),
                zoom,
                fallback,
                self.preview.clone(),
                cx,
            );
            self.cache.insert(source.clone(), cached);
        }

        let new_sources: HashSet<&Arc<str>> = new_order.iter().map(|(_, s)| s).collect();
        self.cache.retain(|source, cached| {
            let keep = new_sources.contains(source);
            if !keep {
                drop_unpreserved_images(cached, &preserved, cx);
            }
            keep
        });
        self.order = new_order;
        self.ensure_scroll_handles();
        self.prune_view_state();
    }

    fn ensure_scroll_handles(&mut self) {
        for (key, _) in &self.order {
            self.scroll_handles.entry(*key).or_default();
        }
    }

    fn drop_all_cached(&mut self, cx: &mut App) {
        let mut images = Vec::new();
        for cached in std::mem::take(&mut self.cache).into_values() {
            cached.collect_images(&mut images);
        }
        if !images.is_empty() {
            cx.defer(move |cx| {
                for image in images {
                    cx.drop_image(image, None);
                }
            });
        }
    }

    fn prune_view_state(&mut self) {
        let active_keys: HashSet<DiagramKey> = self.order.iter().map(|(key, _)| *key).collect();
        self.showing_code.retain(|key| active_keys.contains(key));
        self.zoom_levels.retain(|key, _| active_keys.contains(key));
        self.scroll_handles
            .retain(|key, _| active_keys.contains(key));
        self.zoom_debounce
            .retain(|key, _| active_keys.contains(key));
    }

    pub(crate) fn view(&self, source: &str) -> DiagramView {
        let Some(cached) = self.cache.get(source) else {
            return DiagramView::Pending { fallback: None };
        };
        match cached.render_image.get() {
            Some(Ok(image)) => DiagramView::Ready {
                image: image.clone(),
                base_size: mermaid_base_size(image, cached.rasterized_scale),
            },
            Some(Err(_)) => DiagramView::Failed,
            None => DiagramView::Pending {
                fallback: cached
                    .fallback_image
                    .as_ref()
                    .map(|(img, scale)| (img.clone(), mermaid_base_size(img, *scale))),
            },
        }
    }

    pub(crate) fn is_showing_code(&self, key: DiagramKey) -> bool {
        self.showing_code.contains(&key)
    }

    pub(crate) fn set_showing_code(&mut self, key: DiagramKey, show_code: bool) -> bool {
        if show_code {
            self.showing_code.insert(key)
        } else {
            self.showing_code.remove(&key)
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
        let mut clamped = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if (clamped - 1.0).abs() < ZOOM_SNAP_EPSILON {
            clamped = 1.0;
        }
        let previous = self.zoom_level(key);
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
                diagrams.rerasterize(&source, clamped, cx);
            })
            .ok();
        });
        self.zoom_debounce.insert(key, task);
        true
    }

    fn rerasterize(&mut self, source: &str, zoom: f32, cx: &mut Context<Self>) {
        let Some(cached) = self.cache.get_mut(source) else {
            return;
        };
        let Some(parsed_svg) = cached.parsed_svg.get().cloned() else {
            return;
        };
        if (cached.rasterized_scale - zoom).abs() < 0.001 {
            return;
        }
        let new_fallback = match cached
            .render_image
            .get()
            .and_then(|result| result.as_ref().ok())
        {
            Some(image) => {
                if let Some((old_fallback, _)) = cached.fallback_image.take() {
                    cx.drop_image(old_fallback, None);
                }
                Some((image.clone(), cached.rasterized_scale))
            }
            None => cached.fallback_image.take(),
        };
        *cached = CachedDiagram::new_from_parsed(
            parsed_svg,
            zoom,
            new_fallback,
            self.preview.clone(),
            cx,
        );
    }
}

fn fallback_for(
    idx: usize,
    old_order: &[(DiagramKey, Arc<str>)],
    new_len: usize,
    old_cache: &HashMap<Arc<str>, CachedDiagram>,
    preserved: &mut HashSet<gpui_kit::ImageId>,
) -> Option<(Arc<RenderImage>, f32)> {
    if old_order.len() != new_len {
        return None;
    }
    let (_, old_source) = old_order.get(idx)?;
    let old_cached = old_cache.get(old_source)?;
    let fallback = old_cached
        .render_image
        .get()
        .and_then(|result| result.as_ref().ok().cloned())
        .map(|image| (image, old_cached.rasterized_scale))
        .or_else(|| old_cached.fallback_image.clone())?;
    preserved.insert(fallback.0.id);
    Some(fallback)
}

fn drop_unpreserved_images(
    cached: &CachedDiagram,
    preserved: &HashSet<gpui_kit::ImageId>,
    cx: &mut App,
) {
    if let Some(Ok(image)) = cached.render_image.get()
        && !preserved.contains(&image.id)
    {
        cx.drop_image(image.clone(), None);
    }
    if let Some((fallback, _)) = &cached.fallback_image
        && !preserved.contains(&fallback.id)
    {
        cx.drop_image(fallback.clone(), None);
    }
}

pub(crate) fn is_mermaid_code(code: &CodeBlock) -> bool {
    code.language()
        .is_some_and(|language| language.eq_ignore_ascii_case("mermaid"))
}

pub(crate) fn count_mermaid_in_kind(kind: &BlockKind) -> usize {
    match kind {
        BlockKind::Code(code) if is_mermaid_code(code) => 1,
        BlockKind::Quote(children) => children.iter().map(count_mermaid_in_kind).sum(),
        BlockKind::Footnote(note) => note.children().iter().map(count_mermaid_in_kind).sum(),
        BlockKind::Callout(callout) => callout.children().iter().map(count_mermaid_in_kind).sum(),
        BlockKind::List(list) => list
            .items()
            .iter()
            .flat_map(|item| item.children())
            .map(count_mermaid_in_kind)
            .sum(),
        _ => 0,
    }
}

pub(crate) fn block_contains_mermaid(kind: &BlockKind) -> bool {
    let mut pending = vec![kind];
    while let Some(kind) = pending.pop() {
        match kind {
            BlockKind::Code(code) if is_mermaid_code(code) => return true,
            BlockKind::Quote(children) => pending.extend(children),
            BlockKind::Footnote(note) => pending.extend(note.children()),
            BlockKind::Callout(callout) => pending.extend(callout.children()),
            BlockKind::List(list) => {
                pending.extend(list.items().iter().flat_map(|item| item.children()))
            }
            _ => {}
        }
    }
    false
}

fn collect_mermaid_blocks(document: &MarkdownDocument) -> Vec<(DiagramKey, Arc<str>)> {
    let mut result = Vec::new();
    for block in document.blocks() {
        let block_start = block.source_range().start;
        let mut index = 0usize;
        collect_mermaid_in_kind(block.kind(), block_start, &mut index, &mut result);
    }
    result
}

fn collect_mermaid_in_kind(
    kind: &BlockKind,
    block_start: usize,
    index: &mut usize,
    out: &mut Vec<(DiagramKey, Arc<str>)>,
) {
    match kind {
        BlockKind::Code(code) if is_mermaid_code(code) => {
            let key = DiagramKey {
                block_start,
                index: *index,
            };
            *index += 1;
            out.push((key, code.code().clone()));
        }
        BlockKind::Quote(children) => {
            for child in children {
                collect_mermaid_in_kind(child, block_start, index, out);
            }
        }
        BlockKind::Footnote(note) => {
            for child in note.children() {
                collect_mermaid_in_kind(child, block_start, index, out);
            }
        }
        BlockKind::Callout(callout) => {
            for child in callout.children() {
                collect_mermaid_in_kind(child, block_start, index, out);
            }
        }
        BlockKind::List(list) => {
            for item in list.items() {
                for child in item.children() {
                    collect_mermaid_in_kind(child, block_start, index, out);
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

fn mermaid_base_size(image: &RenderImage, rasterized_scale: f32) -> Size<Pixels> {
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
