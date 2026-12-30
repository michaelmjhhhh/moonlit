use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

fn tabular_nums() -> FontFeatures {
    static TNUM: OnceLock<FontFeatures> = OnceLock::new();
    TNUM.get_or_init(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
        .clone()
}

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _};
use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, ElementId, Entity, FontFeatures, FontStyle, FontWeight,
    HighlightStyle, Hsla, ImageSource, InteractiveElement as _, InteractiveText, IntoElement,
    LineLayout, ObjectFit, ParentElement as _, Pixels, RenderImage, ScrollHandle, SharedString,
    Size, StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, StyledImage as _,
    StyledText, TextAlign, TextLayout, UnderlineStyle, WeakEntity, WrapBoundary, WrappedLineLayout,
    canvas, div, fill, img, point, prelude::FluentBuilder as _, px, quad, relative, rems, size,
};
use markdown::{
    Block, BlockKind, Callout, CalloutTone, CodeBlock, ColumnAlignment, Footnote, Heading, Image,
    InlineStyle, InlineText, MarkdownList, Property, Table, TocEntry,
};

use crate::MarkdownPreview;
use crate::code_highlight::CodeHighlights;
use crate::image_cache::PreviewImageCache;
use crate::mermaid::{
    DiagramKey, DiagramView, MermaidDiagrams, is_mermaid_code, mermaid_zoom_ticks,
};
use crate::preview::MarkdownPreviewEvent;

const MAX_READING_WIDTH_REMS: f32 = 42.;
const BODY_LINE_HEIGHT: f32 = 1.68;
const NOTE_LINE_HEIGHT: f32 = 1.54;
const TABLE_CELL_MIN_REMS: f32 = 6.;
const TOC_INDENT_REMS: f32 = 1.25;

pub(crate) struct BlockLayout {
    pub(crate) font_family: SharedString,
    pub(crate) palette: Palette,
    pub(crate) font_scale: f32,
    pub(crate) readable_line_length: bool,
    pub(crate) side_padding: Pixels,
    pub(crate) code_highlights: Arc<CodeHighlights>,
    pub(crate) mermaid: Entity<MermaidDiagrams>,
    pub(crate) preview: WeakEntity<MarkdownPreview>,
}

pub(crate) fn render_block(
    block: &Block,
    row_id: u64,
    list_items: Option<Range<usize>>,
    base_dir: Option<&Arc<Path>>,
    image_cache: &Entity<PreviewImageCache>,
    layout: &BlockLayout,
    cx: &mut App,
) -> AnyElement {
    let BlockLayout {
        font_family,
        palette,
        font_scale,
        readable_line_length,
        side_padding,
        code_highlights,
        mermaid,
        preview,
    } = layout;
    let font_scale = *font_scale;
    let mermaid_ref = mermaid.read(cx);
    let mut renderer = BlockRenderer::new(
        base_dir,
        image_cache,
        code_highlights,
        mermaid_ref,
        preview,
        palette,
    );
    renderer.block_start = block.source_range().start;
    renderer.block_id = block.id().as_u64();
    renderer.mermaid_index = mermaid_ref.row_start_index(row_id);
    renderer.font_scale = font_scale;
    let (content, continues_list) = match (block.kind(), list_items) {
        (BlockKind::List(list), Some(items)) => {
            let continues = items.end < list.items().len();
            (renderer.render_list_items(list, items), continues)
        }
        (kind, _) => (renderer.render_kind(kind), false),
    };
    let heading_level = match block.kind() {
        BlockKind::Heading(heading) => Some(heading.level()),
        _ => None,
    };
    let is_note = matches!(block.kind(), BlockKind::Footnote(_));

    div()
        .id(("block", row_id))
        .font_family(font_family.clone())
        .text_size(rems(font_scale))
        .w_full()
        .flex()
        .justify_center()
        .px(*side_padding)
        .child(
            div()
                .w_full()
                .when(*readable_line_length, |this| {
                    this.max_w(rems(MAX_READING_WIDTH_REMS * font_scale))
                })
                .map(|this| {
                    if continues_list {
                        this.pb_1()
                    } else if heading_level == Some(1) {
                        this.pb(rems(0.75 * font_scale))
                    } else if heading_level == Some(2) {
                        this.pb(rems(0.45 * font_scale))
                    } else if heading_level == Some(3) {
                        this.pb(rems(0.35 * font_scale))
                    } else if heading_level.is_some() {
                        this.pb(rems(0.3 * font_scale))
                    } else if is_note {
                        this.pb_2()
                    } else {
                        this.pb(rems(0.95 * font_scale))
                    }
                })
                .child(content),
        )
        .into_any_element()
}

pub(crate) struct Palette {
    background: Hsla,
    foreground: Hsla,
    muted: Hsla,
    muted_foreground: Hsla,
    border: Hsla,
    link: Hsla,
    primary: Hsla,
    primary_foreground: Hsla,
    highlight: Hsla,
    highlight_opacity: f32,
    code_chip: Hsla,
    code_chip_border: Hsla,
    info: Hsla,
    success: Hsla,
    warning: Hsla,
    danger: Hsla,
    table_head: Hsla,
    code_background: Hsla,
    quote_border: Hsla,
    quote_text: Hsla,
    radius: Pixels,
    radius_lg: Pixels,
    ui_font_family: SharedString,
    mono_font_family: SharedString,
    note_reference_font_family: SharedString,
}

impl Palette {
    pub(crate) fn from_theme(cx: &App, note_reference_font_family: SharedString) -> Self {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let highlight_opacity = if dark { 0.3 } else { 0.18 };
        Self {
            background: theme.background,
            foreground: theme.foreground,
            muted: theme.muted,
            muted_foreground: theme.muted_foreground,
            border: theme.border,
            link: theme.link,
            primary: theme.primary,
            primary_foreground: theme.primary_foreground,
            highlight: theme.primary.opacity(highlight_opacity),
            highlight_opacity,
            code_chip: theme.foreground.opacity(if dark { 0.075 } else { 0.045 }),
            code_chip_border: theme.foreground.opacity(if dark { 0.10 } else { 0.075 }),
            info: theme.info,
            success: theme.success,
            warning: theme.warning,
            danger: theme.danger,
            table_head: theme.foreground.opacity(if dark { 0.05 } else { 0.035 }),
            code_background: theme.foreground.opacity(if dark { 0.055 } else { 0.03 }),
            quote_border: theme.foreground.opacity(if dark { 0.3 } else { 0.22 }),
            quote_text: theme.foreground.opacity(if dark { 0.78 } else { 0.74 }),
            radius: theme.radius,
            radius_lg: theme.radius_lg,
            ui_font_family: theme.font_family.clone(),
            mono_font_family: theme.mono_font_family.clone(),
            note_reference_font_family,
        }
    }
}

struct BlockRenderer<'a> {
    base_dir: Option<&'a Arc<Path>>,
    image_cache: &'a Entity<PreviewImageCache>,
    code_highlights: &'a CodeHighlights,
    mermaid: &'a MermaidDiagrams,
    preview: &'a WeakEntity<MarkdownPreview>,
    palette: &'a Palette,
    highlight: Hsla,
    next_id: usize,
    block_start: usize,
    block_id: u64,
    mermaid_index: usize,
    font_scale: f32,
    line_height: f32,
}

impl<'a> BlockRenderer<'a> {
    fn new(
        base_dir: Option<&'a Arc<Path>>,
        image_cache: &'a Entity<PreviewImageCache>,
        code_highlights: &'a CodeHighlights,
        mermaid: &'a MermaidDiagrams,
        preview: &'a WeakEntity<MarkdownPreview>,
        palette: &'a Palette,
    ) -> Self {
        Self {
            base_dir,
            image_cache,
            code_highlights,
            mermaid,
            preview,
            palette,
            highlight: palette.highlight,
            next_id: 0,
            block_start: 0,
            block_id: 0,
            mermaid_index: 0,
            font_scale: 1.,
            line_height: BODY_LINE_HEIGHT,
        }
    }

    fn next_id(&mut self, kind: &'static str) -> ElementId {
        self.next_id += 1;
        (kind, self.next_id).into()
    }

    fn render_kind(&mut self, kind: &BlockKind) -> AnyElement {
        match kind {
            BlockKind::Heading(heading) => self.render_heading(heading),
            BlockKind::Paragraph(text) => self.render_paragraph(text),
            BlockKind::Image(image) => self.render_image(image),
            BlockKind::Code(code) => self.render_code(code),
            BlockKind::Quote(children) => self.render_quote(children),
            BlockKind::Callout(callout) => self.render_callout(callout),
            BlockKind::FrontMatter(properties) => self.render_properties(properties),
            BlockKind::List(list) => self.render_list(list),
            BlockKind::Table(table) => self.render_table(table),
            BlockKind::Footnote(note) => self.render_footnote(note),
            BlockKind::Html(html) => self.render_html(html),
            BlockKind::TableOfContents(entries) => self.render_contents(entries),
            BlockKind::Rule => div()
                .w_full()
                .my_5()
                .h_px()
                .bg(self.palette.border)
                .into_any_element(),
        }
    }

    fn render_children(&mut self, children: &[BlockKind]) -> AnyElement {
        let children: Vec<_> = children.iter().map(|kind| self.render_kind(kind)).collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .min_w_0()
            .children(children)
            .into_any_element()
    }

    fn render_item_children(&mut self, children: &[BlockKind]) -> AnyElement {
        let mut column = div().flex().flex_col().min_w_0();
        for (ix, kind) in children.iter().enumerate() {
            let nested_list = matches!(kind, BlockKind::List(_));
            let element = self.render_kind(kind);
            column = column.child(
                div()
                    .when(ix > 0, |this| {
                        if nested_list {
                            this.mt_1()
                        } else {
                            this.mt_3()
                        }
                    })
                    .child(element),
            );
        }
        column.into_any_element()
    }

    fn render_heading(&mut self, heading: &Heading) -> AnyElement {
        let text = self.render_inline(heading.text());
        let level = heading.level();
        let scale = self.font_scale;
        div()
            .font_weight(match level {
                1 => FontWeight::BOLD,
                2..=4 => FontWeight::SEMIBOLD,
                _ => FontWeight::MEDIUM,
            })
            .map(|this| match level {
                1 => this
                    .pt(rems(0.625 * scale))
                    .line_height(relative(1.22))
                    .text_size(rems(1.75 * scale)),
                2 => this
                    .pt(rems(1.35 * scale))
                    .line_height(relative(1.28))
                    .text_size(rems(1.35 * scale)),
                3 => this
                    .pt(rems(1.05 * scale))
                    .line_height(relative(1.34))
                    .text_size(rems(1.15 * scale)),
                4 => this
                    .pt(rems(0.85 * scale))
                    .line_height(relative(1.38))
                    .text_size(rems(1.0625 * scale)),
                5 => this
                    .pt(rems(0.75 * scale))
                    .line_height(relative(1.4))
                    .text_size(rems(scale)),
                _ => this
                    .pt(rems(0.75 * scale))
                    .line_height(relative(1.4))
                    .text_size(rems(0.9375 * scale))
                    .text_color(self.palette.muted_foreground),
            })
            .child(text)
            .into_any_element()
    }

    fn render_paragraph(&mut self, text: &InlineText) -> AnyElement {
        div()
            .line_height(relative(self.line_height))
            .child(self.render_inline(text))
            .into_any_element()
    }

    fn render_inline(&mut self, text: &InlineText) -> AnyElement {
        let palette = &self.palette;
        let highlights = text
            .runs()
            .iter()
            .map(|run| (run.range(), highlight_style(run.style(), palette)));
        let family_overrides = text.runs().iter().filter_map(|run| {
            run.style()
                .contains(InlineStyle::FOOTNOTE)
                .then(|| (run.range(), palette.note_reference_font_family.clone()))
        });
        let styled = StyledText::new(SharedString::from(text.text().clone()))
            .with_highlights(highlights)
            .with_font_family_overrides(family_overrides);
        let backgrounds = run_backgrounds(
            text,
            self.highlight,
            palette.code_chip,
            palette.code_chip_border,
        );
        let layout = styled.layout().clone();

        let element = if text.links().is_empty() {
            styled.into_any_element()
        } else {
            let ranges = text.links().iter().map(|link| link.range()).collect();
            let urls: Vec<Arc<str>> = text.links().iter().map(|link| link.url().clone()).collect();
            let base_dir = self.base_dir.cloned();
            let preview = self.preview.clone();
            InteractiveText::new(self.next_id("inline"), styled)
                .on_click(ranges, move |ix, window, cx| {
                    open_link(&urls[ix], base_dir.as_deref(), &preview, window, cx);
                })
                .into_any_element()
        };
        if backgrounds.is_empty() {
            return element;
        }
        // EXTERNAL(gpui): StyledText run backgrounds are square and fill the line height; paint rounded chips on a canvas behind the text.
        let source = text.text().clone();
        div()
            .relative()
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        paint_run_backgrounds(&layout, &source, &backgrounds, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(element)
            .into_any_element()
    }

    fn render_image(&mut self, image: &Image) -> AnyElement {
        let alt = SharedString::from(image.alt().clone());
        let url = SharedString::from(image.url().clone());
        let palette = &self.palette;
        let (foreground, muted, muted_foreground, border, radius) = (
            palette.foreground,
            palette.muted,
            palette.muted_foreground,
            palette.border,
            palette.radius_lg,
        );
        let font_scale = self.font_scale;
        let fallback = move || {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_3()
                .rounded(radius)
                .border_1()
                .border_color(border)
                .bg(muted.opacity(0.5))
                .text_size(rems(0.875 * font_scale))
                .text_color(muted_foreground)
                .child(
                    Icon::new(AssetIcon::ImageOff)
                        .small()
                        .text_color(muted_foreground),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .when(!alt.is_empty(), |this| {
                            this.child(div().text_color(foreground).child(alt.clone()))
                        })
                        .child(
                            div()
                                .truncate()
                                .child(SharedString::from(format!("Couldn’t load {url}"))),
                        ),
                )
                .into_any_element()
        };
        if !has_scheme(image.url())
            && let Some(path) = resolve_path(image.url(), self.base_dir.map(|dir| &**dir))
            && board::is_board(&path)
        {
            let link = link_path(image.url()).unwrap_or_else(|| path.clone());
            let id = self.next_id("drawing");
            let width = image
                .alt()
                .rsplit_once('|')
                .and_then(|(_, width)| width.trim().parse::<u16>().ok())
                .filter(|width| *width > 0);
            return div()
                .id(id)
                .cursor_pointer()
                .max_w_full()
                .rounded(radius)
                .overflow_hidden()
                .child(
                    img(path.clone())
                        .when_some(width, |img, width| img.w(px(f32::from(width))))
                        .image_cache(self.image_cache)
                        .max_w_full()
                        .object_fit(ObjectFit::ScaleDown)
                        .with_fallback(fallback),
                )
                .on_click(move |_, window, cx| {
                    window.dispatch_action(
                        Box::new(crate::OpenLinkedFile {
                            path: path.clone(),
                            link: link.clone(),
                            heading: None,
                        }),
                        cx,
                    )
                })
                .into_any_element();
        }
        match resolve_image(image.url(), self.base_dir.map(|dir| &**dir)) {
            Some(source) => img(source)
                .image_cache(self.image_cache)
                .max_w_full()
                .object_fit(ObjectFit::ScaleDown)
                .with_fallback(fallback)
                .into_any_element(),
            None => fallback(),
        }
    }

    fn render_code(&mut self, code: &CodeBlock) -> AnyElement {
        if is_mermaid_code(code) {
            let key = DiagramKey {
                block_id: self.block_id,
                index: self.mermaid_index,
            };
            self.mermaid_index += 1;
            return self.render_mermaid(code, key);
        }
        self.render_code_card(code, None)
    }

    fn render_code_card(&mut self, code: &CodeBlock, status: Option<&'static str>) -> AnyElement {
        let scroll_id = self.next_id("code");
        let copy_id = self.next_id("copy-code");
        let group = SharedString::from(format!("code-card-{}-{}", self.block_id, self.next_id));
        let palette = &self.palette;
        let copy = div()
            .flex_none()
            .opacity(0.45)
            .group_hover(group.clone(), |style| style.opacity(1.))
            .child(
                gpui_kit::component::clipboard::Clipboard::new(copy_id)
                    .value(SharedString::from(code.code().clone()))
                    .accessibility_label("Copy code")
                    .tooltip("Copy code")
                    .xsmall(),
            );
        let has_header = code.language().is_some() || status.is_some();
        let card = div()
            .group(group)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .rounded(palette.radius_lg)
            .border_1()
            .border_color(palette.border)
            .bg(palette.code_background)
            .overflow_hidden();
        if has_header {
            card.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_4()
                    .pr_2p5()
                    .pt_2p5()
                    .pb_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(palette.ui_font_family.clone())
                            .font_weight(FontWeight::MEDIUM)
                            .text_xs()
                            .text_color(palette.muted_foreground)
                            .children(
                                code.language()
                                    .map(|language| SharedString::from(language.clone())),
                            ),
                    )
                    .when_some(status, |this, status| {
                        this.child(
                            div()
                                .flex_none()
                                .font_family(palette.ui_font_family.clone())
                                .text_xs()
                                .text_color(palette.muted_foreground)
                                .child(status),
                        )
                    })
                    .child(copy),
            )
            .child(self.render_code_body(code, scroll_id, true))
            .into_any_element()
        } else {
            card.child(
                div()
                    .flex()
                    .items_start()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.render_code_body(code, scroll_id, false)),
                    )
                    .child(div().flex_none().pt_2().pr_2().child(copy)),
            )
            .into_any_element()
        }
    }

    fn render_code_body(
        &self,
        code: &CodeBlock,
        scroll_id: ElementId,
        has_header: bool,
    ) -> AnyElement {
        let palette = &self.palette;
        div()
            .id(scroll_id)
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .pl_4()
            .when(has_header, |this| this.pr_4().pt_1().pb_3p5())
            .when(!has_header, |this| this.pr_2().py_3p5())
            .font_family(palette.mono_font_family.clone())
            .text_size(rems(0.8125 * self.font_scale))
            .line_height(relative(1.62))
            .whitespace_nowrap()
            .child(div().flex_none().child(self.render_code_text(code)))
            .into_any_element()
    }

    fn render_mermaid(&mut self, code: &CodeBlock, key: DiagramKey) -> AnyElement {
        match self.mermaid.view(code.code()) {
            DiagramView::Ready { image, base_size } => {
                self.render_mermaid_card(code, key, image, base_size)
            }
            DiagramView::Pending {
                fallback: Some((image, base_size)),
            } => self.render_mermaid_card(code, key, image, base_size),
            DiagramView::Pending { fallback: None } => {
                self.render_code_card(code, Some("Rendering…"))
            }
            DiagramView::Failed => self.render_code_card(code, None),
        }
    }

    fn render_mermaid_card(
        &mut self,
        code: &CodeBlock,
        key: DiagramKey,
        image: Arc<RenderImage>,
        base_size: Size<Pixels>,
    ) -> AnyElement {
        let zoom = self.mermaid.zoom_level(key);
        let scroll_handle = self.mermaid.scroll_handle(key);
        let zoomed = (zoom - 1.0).abs() > 0.005;

        let group = SharedString::from(format!("mermaid-card-{}-{}", key.block_id, key.index));
        let copy_id = SharedString::from(format!("mermaid-copy-{}-{}", key.block_id, key.index));
        let reset_id = SharedString::from(format!("mermaid-reset-{}-{}", key.block_id, key.index));
        let scroll_id = ElementId::from(SharedString::from(format!(
            "mermaid-body-{}-{}",
            key.block_id, key.index
        )));

        let preview_for_reset = self.preview.clone();
        let source_for_reset = code.code().clone();

        let copy = gpui_kit::component::clipboard::Clipboard::new(copy_id)
            .value(SharedString::from(code.code().clone()))
            .accessibility_label("Copy Mermaid source")
            .tooltip("Copy Mermaid source");

        let palette = &self.palette;
        let copy_pill = div()
            .flex()
            .items_center()
            .p_0p5()
            .rounded(palette.radius)
            .bg(palette.background.opacity(0.85))
            .invisible()
            .group_hover(group.clone(), |style| style.visible())
            .child(copy.xsmall());

        let controls = div()
            .absolute()
            .top_2()
            .right_2()
            .flex()
            .items_center()
            .gap_1()
            .font_family(palette.ui_font_family.clone())
            .child(copy_pill)
            .when(zoomed, |this| {
                let pct = (zoom * 100.0).round() as i32;
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .pl_2()
                        .pr_0p5()
                        .py_0p5()
                        .rounded(palette.radius)
                        .bg(palette.background.opacity(0.85))
                        .child(
                            div()
                                .text_xs()
                                .font_features(tabular_nums())
                                .text_color(palette.muted_foreground)
                                .child(SharedString::from(format!("{pct}%"))),
                        )
                        .child(
                            Button::new(reset_id)
                                .xsmall()
                                .ghost()
                                .icon(Icon::new(AssetIcon::RotateCcw).xsmall())
                                .text_color(palette.muted_foreground)
                                .accessibility_label("Reset zoom")
                                .tooltip("Reset zoom")
                                .on_click(move |_, _, cx| {
                                    preview_for_reset
                                        .update(cx, |preview, cx| {
                                            preview.reset_mermaid_zoom(
                                                key,
                                                source_for_reset.clone(),
                                                cx,
                                            );
                                        })
                                        .ok();
                                }),
                        ),
                )
            });

        let body = self.render_mermaid_body(
            key,
            code.code().clone(),
            image,
            base_size,
            zoom,
            scroll_id,
            scroll_handle,
        );

        div()
            .group(group)
            .relative()
            .min_w_0()
            .rounded(self.palette.radius_lg)
            .border_1()
            .border_color(self.palette.border)
            .bg(self.palette.background)
            .overflow_hidden()
            .child(body)
            .child(controls)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_mermaid_body(
        &self,
        key: DiagramKey,
        source: Arc<str>,
        image: Arc<RenderImage>,
        base_size: Size<Pixels>,
        zoom: f32,
        scroll_id: ElementId,
        scroll_handle: Option<ScrollHandle>,
    ) -> AnyElement {
        let display_width = base_size.width * zoom;
        let display_height = base_size.height * zoom;
        let preview = self.preview.clone();
        let mut container = div()
            .id(scroll_id)
            .flex()
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .on_scroll_wheel(move |event, _, cx| {
                if !(event.modifiers.control || event.modifiers.platform) {
                    return;
                }
                let ticks = mermaid_zoom_ticks(event.delta);
                if ticks != 0.0 {
                    preview
                        .update(cx, |preview, cx| {
                            preview.zoom_mermaid(key, source.clone(), ticks, cx);
                        })
                        .ok();
                }
                cx.stop_propagation();
            });
        if let Some(handle) = scroll_handle {
            container = container.track_scroll(&handle);
        }
        container
            .child(
                div().flex_none().mx_auto().p_4().child(
                    img(ImageSource::Render(image))
                        .w(display_width)
                        .h(display_height),
                ),
            )
            .into_any_element()
    }

    fn render_code_text(&self, code: &CodeBlock) -> AnyElement {
        let text = SharedString::from(code.code().clone());
        match self.code_highlights.get(code) {
            Some(tokens) => StyledText::new(text)
                .with_highlights(tokens.iter().cloned())
                .into_any_element(),
            None => text.into_any_element(),
        }
    }

    fn render_callout(&mut self, callout: &Callout) -> AnyElement {
        let (color, icon) = callout_look(callout.tone(), self.palette);
        let highlight = std::mem::replace(
            &mut self.highlight,
            color.opacity(self.palette.highlight_opacity + 0.1),
        );
        let title = match callout.title() {
            Some(title) => self.render_inline(title),
            None => SharedString::from(capitalized(callout.kind())).into_any_element(),
        };
        let children =
            (!callout.children().is_empty()).then(|| self.render_children(callout.children()));
        self.highlight = highlight;
        let palette = self.palette;
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .px_4()
            .py_3()
            .rounded(palette.radius_lg)
            .border_1()
            .border_color(color.opacity(0.18))
            .bg(color.opacity(0.075))
            .line_height(relative(self.line_height))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(icon.small().text_color(color))
                    .child(div().min_w_0().child(title)),
            )
            .children(children)
            .into_any_element()
    }

    fn render_properties(&mut self, properties: &[Property]) -> AnyElement {
        let palette = &self.palette;
        let rows = properties.iter().map(|property| {
            div()
                .flex()
                .flex_row()
                .w_full()
                .gap_4()
                .child(
                    div()
                        .flex_none()
                        .w(relative(0.3))
                        .max_w(rems(7.))
                        .truncate()
                        .text_color(palette.muted_foreground)
                        .child(SharedString::from(property.key().clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(SharedString::from(property.value().clone())),
                )
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap_1()
            .pb_4()
            .border_b_1()
            .border_color(palette.border)
            .text_size(rems(0.8125 * self.font_scale))
            .line_height(relative(1.5))
            .children(rows)
            .into_any_element()
    }

    fn render_quote(&mut self, children: &[BlockKind]) -> AnyElement {
        let children = self.render_children(children);
        div()
            .flex()
            .flex_row()
            .gap_3p5()
            .py_0p5()
            .text_color(self.palette.quote_text)
            .child(
                div()
                    .flex_none()
                    .w(px(3.))
                    .my_0p5()
                    .rounded_full()
                    .bg(self.palette.quote_border),
            )
            .child(div().flex_1().min_w_0().child(children))
            .into_any_element()
    }

    fn render_list(&mut self, list: &MarkdownList) -> AnyElement {
        self.render_list_items(list, 0..list.items().len())
    }

    fn render_list_items(&mut self, list: &MarkdownList, range: Range<usize>) -> AnyElement {
        let first_item = range.start;
        let lane = match list.start() {
            Some(start) => {
                let last = start.saturating_add(list.items().len().saturating_sub(1) as u64);
                let digits = last.checked_ilog10().unwrap_or(0) + 1;
                (digits as f32 * 0.6 + 0.5) * self.font_scale
            }
            None => self.font_scale,
        }
        .max(1.);
        let items: Vec<_> = list.items()[range]
            .iter()
            .enumerate()
            .map(|(ix, item)| {
                let marker = match (item.task(), list.start()) {
                    (Some(checked), _) => div()
                        .mt(rems((self.line_height * self.font_scale - 1.) / 2.))
                        .child(self.render_task_marker(
                            checked,
                            item.task_marker_range_in(self.block_start),
                        ))
                        .into_any_element(),
                    (None, Some(start)) => div()
                        .text_color(self.palette.muted_foreground)
                        .child(SharedString::from(format!(
                            "{}.",
                            start + (first_item + ix) as u64
                        )))
                        .into_any_element(),
                    (None, None) => div()
                        .text_color(self.palette.muted_foreground)
                        .child("•")
                        .into_any_element(),
                };
                let done = item.task() == Some(true);
                let content = self.render_item_children(item.children());
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .line_height(relative(self.line_height))
                    .when(done, |this| this.text_color(self.palette.muted_foreground))
                    .child(
                        div()
                            .flex_none()
                            .w(rems(lane))
                            .flex()
                            .justify_end()
                            .child(marker),
                    )
                    .child(div().flex_1().min_w_0().child(content))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(items)
            .into_any_element()
    }

    fn render_task_marker(&mut self, checked: bool, marker: Option<Range<usize>>) -> AnyElement {
        let id = self.next_id("task-marker");
        let palette = &self.palette;
        let hover_checked = palette.primary.opacity(0.86);
        let hover_border = palette.primary;
        let marker_element = div()
            .id(id)
            .size_4()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .map(|this| {
                if checked {
                    this.bg(palette.primary)
                        .hover(move |style| style.bg(hover_checked))
                        .child(
                            Icon::new(IconName::Check)
                                .xsmall()
                                .text_color(palette.primary_foreground),
                        )
                } else {
                    this.border_1()
                        .border_color(palette.quote_border)
                        .hover(move |style| style.border_color(hover_border))
                }
            });
        let Some(marker) = marker else {
            return marker_element.into_any_element();
        };
        let preview = self.preview.clone();
        marker_element
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                preview
                    .update(cx, |_, cx| {
                        cx.emit(MarkdownPreviewEvent::ToggleTask {
                            marker: marker.clone(),
                            checked,
                        });
                    })
                    .ok();
            })
            .into_any_element()
    }

    fn render_table(&mut self, table: &Table) -> AnyElement {
        let alignments = table.alignments().to_vec();
        let header = self.render_table_row(table.header(), &alignments, true);
        let rows: Vec<_> = table
            .rows()
            .iter()
            .map(|row| self.render_table_row(row, &alignments, false))
            .collect();
        let min_width = rems(TABLE_CELL_MIN_REMS * alignments.len() as f32);
        div()
            .id(self.next_id("table"))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .rounded(self.palette.radius_lg)
            .border_1()
            .border_color(self.palette.border)
            .text_size(rems(0.9 * self.font_scale))
            .line_height(relative(1.5))
            .child(div().w_full().min_w(min_width).child(header).children(rows))
            .into_any_element()
    }

    fn render_table_row(
        &mut self,
        cells: &[InlineText],
        alignments: &[ColumnAlignment],
        is_header: bool,
    ) -> AnyElement {
        let cells: Vec<_> = alignments
            .iter()
            .enumerate()
            .map(|(ix, alignment)| {
                let content = cells.get(ix).map(|cell| self.render_inline(cell));
                div()
                    .flex_1()
                    .min_w(rems(TABLE_CELL_MIN_REMS))
                    .px_3p5()
                    .py_2()
                    .map(|this| match alignment {
                        ColumnAlignment::Center => this.text_center(),
                        ColumnAlignment::Right => this.text_right().font_features(tabular_nums()),
                        ColumnAlignment::Left | ColumnAlignment::None => this,
                    })
                    .children(content)
            })
            .collect();
        div()
            .flex()
            .flex_row()
            .when(is_header, |this| {
                this.bg(self.palette.table_head)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!is_header, |this| {
                this.border_t_1().border_color(self.palette.border)
            })
            .children(cells)
            .into_any_element()
    }

    fn render_footnote(&mut self, note: &Footnote) -> AnyElement {
        let body_line_height = std::mem::replace(&mut self.line_height, NOTE_LINE_HEIGHT);
        let children = self.render_children(note.children());
        self.line_height = body_line_height;
        let palette = &self.palette;
        let number = div()
            .flex()
            .flex_none()
            .justify_end()
            .min_w(rems(1.5 * self.font_scale))
            .line_height(relative(NOTE_LINE_HEIGHT))
            .text_color(palette.muted_foreground)
            .font_features(tabular_nums())
            .child(SharedString::from(format!("{}.", note.number())));
        let row = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(number)
            .child(div().flex_1().min_w_0().child(children));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(rems(0.875 * self.font_scale))
            .when(note.starts_notes(), |this| {
                this.pt_2().child(
                    div()
                        .w(rems(4. * self.font_scale))
                        .border_t_1()
                        .border_color(palette.border),
                )
            })
            .child(row)
            .into_any_element()
    }

    fn render_contents(&mut self, entries: &[TocEntry]) -> AnyElement {
        let palette = &self.palette;
        let label = div()
            .text_size(rems(0.875 * self.font_scale))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.muted_foreground)
            .child("Contents");
        if entries.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(label)
                .child(
                    div()
                        .text_color(palette.muted_foreground)
                        .child("Headings you add appear here."),
                )
                .into_any_element();
        }
        let depths = markdown::indent_levels(entries.iter().map(TocEntry::level));
        let (link, foreground) = (palette.link, palette.foreground);
        let rows: Vec<_> = entries
            .iter()
            .zip(depths)
            .map(|(entry, depth)| {
                let anchor = entry.anchor().clone();
                let preview = self.preview.clone();
                div()
                    .id(self.next_id("contents-entry"))
                    .pl(rems(TOC_INDENT_REMS * self.font_scale * depth as f32))
                    .text_color(foreground)
                    .cursor_pointer()
                    .hover(move |style| style.text_color(link))
                    .on_click(move |_, _, cx| {
                        preview
                            .update(cx, |preview, cx| preview.reveal_heading(&anchor, cx))
                            .ok();
                    })
                    .child(SharedString::from(entry.text().clone()))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .line_height(relative(self.line_height))
            .child(label)
            .child(div().flex().flex_col().children(rows))
            .into_any_element()
    }

    fn render_html(&mut self, html: &Arc<str>) -> AnyElement {
        div()
            .font_family(self.palette.mono_font_family.clone())
            .text_size(rems(0.875 * self.font_scale))
            .text_color(self.palette.muted_foreground)
            .child(SharedString::from(html.clone()))
            .into_any_element()
    }
}

fn highlight_style(style: InlineStyle, palette: &Palette) -> HighlightStyle {
    let mut highlight = HighlightStyle::default();
    if style.contains(InlineStyle::STRONG) {
        highlight.font_weight = Some(FontWeight::BOLD);
    }
    if style.contains(InlineStyle::EMPHASIS) {
        highlight.font_style = Some(FontStyle::Italic);
    }
    if style.contains(InlineStyle::STRIKETHROUGH) {
        highlight.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(palette.foreground),
        });
    }
    if style.contains(InlineStyle::LINK) {
        highlight.underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(palette.primary),
            wavy: false,
        });
    }
    highlight
}

fn callout_look(tone: CalloutTone, palette: &Palette) -> (Hsla, Icon) {
    match tone {
        CalloutTone::Tip => (palette.success, Icon::new(AssetIcon::Lightbulb)),
        CalloutTone::Success => (palette.success, Icon::new(IconName::CircleCheck)),
        CalloutTone::Question => (palette.warning, Icon::new(AssetIcon::CircleQuestionMark)),
        CalloutTone::Warning => (palette.warning, Icon::new(IconName::TriangleAlert)),
        CalloutTone::Danger => (palette.danger, Icon::new(IconName::CircleX)),
        CalloutTone::Quote => (palette.muted_foreground, Icon::new(AssetIcon::Quote)),
        CalloutTone::Note => (palette.info, Icon::new(IconName::Info)),
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// EXTERNAL(macos): System serif fonts such as Charter lack superscripts ⁴–⁹; Georgia includes all ten.
const NOTE_REFERENCE_ALTERNATES: [&str; 1] = ["Georgia"];

pub(crate) fn note_reference_family(text_family: &SharedString, cx: &App) -> SharedString {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    let text_system = cx.text_system();
    let has_digits = |family: &SharedString, installed: bool| {
        let font_id = text_system.resolve_font(&gpui_kit::font(family.clone()));
        // EXTERNAL(gpui): `resolve_font` returns a fallback font instead of failing for uninstalled families.
        if installed
            && text_system
                .get_font_for_id(font_id)
                .is_none_or(|font| font.family != *family)
        {
            return false;
        }
        DIGITS
            .iter()
            .all(|&digit| text_system.advance(font_id, px(16.), digit).is_ok())
    };
    if has_digits(text_family, false) {
        return text_family.clone();
    }
    NOTE_REFERENCE_ALTERNATES
        .iter()
        .map(|family| SharedString::from(*family))
        .find(|family| has_digits(family, true))
        .unwrap_or_else(|| text_family.clone())
}

fn run_backgrounds(
    text: &InlineText,
    highlight: Hsla,
    code_chip: Hsla,
    code_chip_border: Hsla,
) -> Vec<(Range<usize>, Hsla, Option<Hsla>)> {
    let mut backgrounds: Vec<(Range<usize>, Hsla, Option<Hsla>)> = Vec::new();
    for (flag, tint, border) in [
        (InlineStyle::HIGHLIGHT, highlight, None),
        (InlineStyle::CODE, code_chip, Some(code_chip_border)),
    ] {
        for run in text.runs() {
            if !run.style().contains(flag) {
                continue;
            }
            match backgrounds.last_mut() {
                Some((range, last, last_border))
                    if *last == tint
                        && *last_border == border
                        && range.end == run.range().start =>
                {
                    range.end = run.range().end;
                }
                _ => backgrounds.push((run.range(), tint, border)),
            }
        }
    }
    backgrounds
}

struct LineStart {
    byte_offset: usize,
    visual_row: usize,
}

struct VisualSpan {
    row: usize,
    x_range: Range<Pixels>,
    touch_left: bool,
    touch_right: bool,
}

struct PaintChip {
    layer: u8,
    visual_row: usize,
    x_range: Range<Pixels>,
    pad_left: Pixels,
    pad_right: Pixels,
    height: Pixels,
    inset: Pixels,
    radius: Pixels,
    color: Hsla,
    border: Option<Hsla>,
}

// EXTERNAL(gpui): `TextLayout::position_for_index` omits alignment offsets; compute aligned spans from `WrappedLineLayout`.
fn paint_run_backgrounds(
    layout: &TextLayout,
    text: &str,
    backgrounds: &[(Range<usize>, Hsla, Option<Hsla>)],
    window: &mut gpui_kit::Window,
) {
    let bounds = layout.bounds();
    let line_height = layout.line_height();
    let align = window.text_style().text_align;

    let lines = layout.line_layouts();
    let mut starts = Vec::with_capacity(lines.len());
    let (mut offset, mut row) = (0, 0);
    for line in &lines {
        starts.push(LineStart {
            byte_offset: offset,
            visual_row: row,
        });
        offset += line.len() + 1;
        row += line.wrap_boundaries.len() + 1;
    }

    let mut chips = Vec::with_capacity(backgrounds.len());
    for (range, color, border) in backgrounds {
        let layer = u8::from(border.is_some());
        let first = starts
            .partition_point(|start| start.byte_offset <= range.start)
            .saturating_sub(1);
        for (line, start) in lines.iter().zip(&starts).skip(first) {
            if start.byte_offset >= range.end {
                break;
            }
            let local = range.start.saturating_sub(start.byte_offset)
                ..(range.end - start.byte_offset).min(line.len());
            let Some(line_text) = text.get(start.byte_offset..start.byte_offset + line.len())
            else {
                break;
            };
            let font_size = line.unwrapped_layout.font_size;
            let height = (font_size * 1.22).min(line_height * 0.86);
            let inset = (line_height - height) / 2.;
            let radius = (font_size * 0.32).max(px(4.));
            let roomy_pad = font_size * 0.24;
            let tight_pad = font_size * 0.09;

            let mut collect = |span: VisualSpan| {
                chips.push(PaintChip {
                    layer,
                    visual_row: start.visual_row + span.row,
                    x_range: span.x_range,
                    pad_left: if span.touch_left {
                        tight_pad
                    } else {
                        roomy_pad
                    },
                    pad_right: if span.touch_right {
                        tight_pad
                    } else {
                        roomy_pad
                    },
                    height,
                    inset,
                    radius,
                    color: *color,
                    border: *border,
                });
            };
            line_spans(
                line,
                line_text,
                local,
                bounds.size.width,
                align,
                &mut collect,
            );
        }
    }

    for ix in 0..chips.len() {
        if ix > 0
            && chips[ix - 1].layer == chips[ix].layer
            && chips[ix - 1].visual_row == chips[ix].visual_row
        {
            let gap = (chips[ix].x_range.start - chips[ix - 1].x_range.end).max(Pixels::ZERO);
            let limit = (gap / 2. - px(0.5)).max(Pixels::ZERO);
            chips[ix - 1].pad_right = chips[ix - 1].pad_right.min(limit);
            chips[ix].pad_left = chips[ix].pad_left.min(limit);
        }
    }

    for chip in chips {
        let y = bounds.top() + line_height * chip.visual_row as f32 + chip.inset;
        let width = (chip.x_range.end - chip.x_range.start + chip.pad_left + chip.pad_right)
            .max(Pixels::ZERO);
        let rect = Bounds::new(
            point(bounds.left() + chip.x_range.start - chip.pad_left, y),
            size(width, chip.height),
        );
        let radius = chip
            .radius
            .min(rect.size.width / 2.)
            .min(rect.size.height / 2.);
        if let Some(border_color) = chip.border {
            window.paint_quad(quad(
                rect,
                radius,
                chip.color,
                px(0.5),
                border_color,
                BorderStyle::Solid,
            ));
        } else {
            window.paint_quad(fill(rect, chip.color).corner_radii(radius));
        }
    }
}

fn line_spans(
    line: &WrappedLineLayout,
    text: &str,
    range: Range<usize>,
    width: Pixels,
    align: TextAlign,
    span: &mut impl FnMut(VisualSpan),
) {
    let shaped = &line.unwrapped_layout;
    let glyph = |boundary: &WrapBoundary| &shaped.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
    let boundary = |ix: usize| glyph(&line.wrap_boundaries[ix]);
    let rows = line.wrap_boundaries.len() + 1;
    let row_start = |row: usize| match row {
        0 => (0, Pixels::ZERO),
        row => (boundary(row - 1).index, boundary(row - 1).position.x),
    };
    let row_end = |row: usize| {
        if row + 1 < rows {
            (boundary(row).index, boundary(row).position.x)
        } else {
            (shaped.len, shaped.width)
        }
    };

    let mut row = line
        .wrap_boundaries
        .partition_point(|boundary| glyph(boundary).index <= range.start);
    while row < rows {
        let (start_ix, start_x) = row_start(row);
        let (end_ix, end_x) = row_end(row);
        if start_ix >= range.end {
            break;
        }
        let from = range.start.max(start_ix);
        let mut to = range.end.min(end_ix);
        // EXTERNAL(gpui): Wrapped rows retain the trailing wrap whitespace in their glyph index range.
        if row + 1 < rows
            && to == end_ix
            && from < to
            && let Some(slice) = text.get(from..to)
        {
            to = from + slice.trim_end().len();
        }
        if from < to {
            let left = match align {
                TextAlign::Left => Pixels::ZERO,
                TextAlign::Center => (width - (end_x - start_x)) / 2.,
                TextAlign::Right => width - (end_x - start_x),
            };
            let touch_left = text
                .get(start_ix..from)
                .and_then(|before| before.chars().next_back())
                .is_some_and(|ch| !ch.is_whitespace());
            let touch_right = text
                .get(to..end_ix)
                .and_then(|after| after.chars().next())
                .is_some_and(|ch| !ch.is_whitespace());
            span(VisualSpan {
                row,
                x_range: left + x_for_index(shaped, from) - start_x
                    ..left + x_for_index(shaped, to) - start_x,
                touch_left,
                touch_right,
            });
        }
        row += 1;
    }
}

fn x_for_index(line: &LineLayout, index: usize) -> Pixels {
    let run = line
        .runs
        .partition_point(|run| run.glyphs.last().is_none_or(|glyph| glyph.index < index));
    line.runs
        .get(run)
        .and_then(|run| {
            let glyph = run.glyphs.partition_point(|glyph| glyph.index < index);
            run.glyphs.get(glyph)
        })
        .map_or(line.width, |glyph| glyph.position.x)
}

fn has_scheme(url: &str) -> bool {
    !url.contains(char::is_whitespace)
        && url.split_once(':').is_some_and(|(scheme, _)| {
            scheme.len() > 1
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        })
}

fn link_path(url: &str) -> Option<PathBuf> {
    let path = url
        .split(['#', '?'])
        .next()
        .filter(|path| !path.is_empty())?;
    Some(PathBuf::from(markdown::percent_decoded(path).into_owned()))
}

fn resolve_path(url: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let path = link_path(url)?;
    if path.is_absolute() {
        Some(path)
    } else {
        base_dir.map(|dir| dir.join(path))
    }
}

fn resolve_image(url: &str, base_dir: Option<&Path>) -> Option<gpui_kit::ImageSource> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return Some(SharedString::from(url.to_string()).into());
    }
    if has_scheme(url) {
        return None;
    }
    resolve_path(url, base_dir).map(Into::into)
}

fn open_link(
    url: &str,
    base_dir: Option<&Path>,
    preview: &WeakEntity<MarkdownPreview>,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) {
    if let Some(fragment) = url.strip_prefix('#') {
        let found = preview
            .update(cx, |preview, cx| preview.reveal_heading(fragment, cx))
            .unwrap_or(true);
        if !found && !fragment.is_empty() {
            window.push_notification(
                Notification::info(format!(
                    "This note has no heading “{}”.",
                    markdown::percent_decoded(fragment)
                )),
                cx,
            );
        }
        return;
    }
    if has_scheme(url) {
        cx.open_url(url);
        return;
    }
    let Some(link) = link_path(url) else {
        return;
    };
    if is_markdown_path(&link) || board::is_board(&link) || is_html_path(&link) {
        let path = resolve_path(url, base_dir).unwrap_or_else(|| link.clone());
        let heading = url
            .split_once('#')
            .map(|(_, fragment)| fragment.to_string())
            .filter(|fragment| !fragment.is_empty());
        window.dispatch_action(
            Box::new(crate::OpenLinkedFile {
                path,
                link,
                heading,
            }),
            cx,
        );
    } else if let Some(path) = resolve_path(url, base_dir) {
        cx.open_with_system(&path);
    }
}

fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn is_html_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_url_schemes_but_not_windows_drives_or_paths() {
        assert!(has_scheme("https://example.com"));
        assert!(has_scheme("mailto:me@example.com"));
        assert!(!has_scheme("notes/today.md"));
        assert!(!has_scheme("Re: meeting.md"));
        assert!(!has_scheme("C:\\notes.md"));
    }

    #[test]
    fn resolves_relative_paths_against_the_document() {
        let base = Path::new("/docs");
        assert_eq!(
            resolve_path("img/cat.png", Some(base)),
            Some(PathBuf::from("/docs/img/cat.png"))
        );
        assert_eq!(
            resolve_path("other.md#section", Some(base)),
            Some(PathBuf::from("/docs/other.md"))
        );
        assert_eq!(resolve_path("cat.png", None), None);
        assert_eq!(
            resolve_path("My%20Notes/caf%C3%A9.md", Some(base)),
            Some(PathBuf::from("/docs/My Notes/café.md"))
        );
        assert_eq!(
            resolve_path("100%25%zz.md", Some(base)),
            Some(PathBuf::from("/docs/100%%zz.md"))
        );
        assert_eq!(
            resolve_path("/abs/cat.png", None),
            Some(PathBuf::from("/abs/cat.png"))
        );
    }
}
