use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context as _, Result, ensure};
use markdown::MarkdownEvent;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Tag, TagEnd};
use resvg::{tiny_skia, usvg};

use crate::{Document, ExportFormat, ExportSource, ExportStyle, images};

const CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_PNG_SIDE: f32 = 4096.;
const PNG_SCALE: f32 = 3.;

#[derive(Default, Debug)]
pub struct ExportWarnings {
    mermaid: bool,
    drawing: bool,
    partial: bool,
}

impl ExportWarnings {
    pub fn message(&self) -> Option<String> {
        let mut messages = Vec::new();
        if self.mermaid {
            messages.push("Some Mermaid diagrams appear as source code.");
        }
        if self.drawing {
            messages.push("Some drawings couldn’t be included. Check their files.");
        }
        if self.partial {
            messages.push("Read-only drawings may omit unsupported elements.");
        }
        (!messages.is_empty()).then(|| messages.join(" "))
    }
}

pub(crate) enum Item<'a> {
    Markdown(MarkdownEvent<'a>),
    Image {
        url: CowStr<'a>,
        title: CowStr<'a>,
        alt: String,
    },
    Diagram(Diagram),
    MermaidSource(String),
    MissingDrawing(String),
}

#[derive(Clone)]
pub(crate) struct Diagram {
    pub bytes: Rc<Vec<u8>>,
    pub alt: String,
    pub title: String,
    pub width: Option<u16>,
    pub block: bool,
    size: usvg::Size,
    partial: bool,
}

impl Diagram {
    fn drawing(
        drawing: &board::Drawing,
        title: &str,
        format: ExportFormat,
        target_width: Option<u16>,
    ) -> Result<Self> {
        let tree = drawing.export_tree().map_err(anyhow::Error::msg)?;
        let view = tree
            .size()
            .to_rect(0., 0.)
            .context("Invalid drawing size")?;
        let mut diagram = Self::encode(tree, format, target_width, view)?;
        diagram.alt = title.to_owned();
        diagram.partial = drawing.readonly();
        Ok(diagram)
    }

    fn mermaid(
        source: &str,
        style: &ExportStyle,
        format: ExportFormat,
        base_dir: Option<&Path>,
    ) -> Result<Self> {
        let base = base_dir.map(Path::to_owned);
        let svg = mermaid::render_to_svg_with_images(source, &style.mermaid_theme, move |url| {
            images::mermaid_image(url, base.as_deref())
        })?;
        let xml = usvg::roxmltree::Document::parse(&svg.svg)?;
        let label = |tag: &str| {
            xml.root_element()
                .children()
                .find(|node| node.has_tag_name(tag))
                .and_then(|node| node.text())
                .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|text| !text.is_empty())
        };
        let tree = usvg::Tree::from_xmltree(&xml, mermaid::usvg_options())?;
        let view = mermaid_viewport(&tree).context("Invalid diagram size")?;
        let mut diagram = Self::encode(tree, format, None, view)?;
        let title = label("title");
        diagram.alt = label("desc")
            .or_else(|| title.clone())
            .unwrap_or_else(|| "Mermaid diagram".into());
        diagram.title = title.unwrap_or_default();
        Ok(diagram)
    }

    pub fn dimensions(&self) -> (f32, f32) {
        let width = self.width.map(f32::from).unwrap_or(self.size.width());
        (width, width * (self.size.height() / self.size.width()))
    }

    fn encode(
        tree: usvg::Tree,
        format: ExportFormat,
        target_width: Option<u16>,
        view: usvg::Rect,
    ) -> Result<Self> {
        let viewport = tree
            .size()
            .to_rect(0., 0.)
            .context("Invalid diagram size")?;
        ensure!(
            has_artwork(tree.root(), viewport),
            "This diagram has no visible elements."
        );
        let (width, height) = (view.width(), view.height());
        let size = usvg::Size::from_wh(width, height).context("Invalid diagram size")?;
        ensure!(
            (width / height).is_normal() && (height / width).is_normal(),
            "Invalid diagram size."
        );
        let bytes = match format {
            ExportFormat::Html | ExportFormat::Pdf => encode_svg(&tree, view)?,
            ExportFormat::Docx => {
                let requested = target_width.map(f32::from).unwrap_or(width);
                let scale = (PNG_SCALE * requested / width).min(MAX_PNG_SIDE / width.max(height));
                let w = (width * scale).ceil() as u32;
                let h = (height * scale).ceil() as u32;
                let mut pixmap =
                    tiny_skia::Pixmap::new(w, h).context("Invalid diagram dimensions")?;
                resvg::render(
                    &tree,
                    tiny_skia::Transform::from_scale(scale, scale)
                        .pre_translate(-view.left(), -view.top()),
                    &mut pixmap.as_mut(),
                );
                pixmap.encode_png()?
            }
        };
        Ok(Self {
            bytes: Rc::new(bytes),
            size,
            alt: String::new(),
            title: String::new(),
            width: None,
            block: true,
            partial: false,
        })
    }
}

// EXTERNAL(svg): Labels can overflow the chart, while a Gantt date marker far outside the timeline is intentionally clipped.
fn mermaid_viewport(tree: &usvg::Tree) -> Option<usvg::Rect> {
    fn include_ink(group: &usvg::Group, canvas: usvg::Rect, padding: &mut [f32; 4]) {
        for node in group.children() {
            if let usvg::Node::Group(child) = node {
                if child.clip_path().is_none() && child.opacity().get() > 0. {
                    include_ink(child, canvas, padding);
                }
                continue;
            }
            let bounds = node.abs_stroke_bounding_box();
            if !matches!(node, usvg::Node::Text(_)) && bounds.intersect(&canvas).is_none() {
                continue;
            }
            let overflow = [
                -bounds.left(),
                -bounds.top(),
                bounds.right() - canvas.width(),
                bounds.bottom() - canvas.height(),
            ];
            for (pad, amount) in padding.iter_mut().zip(overflow) {
                if amount > 0. {
                    *pad = pad.max(amount + 4.);
                }
            }
        }
    }
    let canvas = tree.size().to_rect(0., 0.)?;
    let mut padding = [0.; 4];
    include_ink(tree.root(), canvas, &mut padding);
    let [left, top, right, bottom] = padding;
    usvg::Rect::from_ltrb(
        0. - left,
        0. - top,
        canvas.width() + right,
        canvas.height() + bottom,
    )
}

// EXTERNAL(svg): The usvg writer expands every image reference. Bound the temporary encoding before allocating it.
fn check_image_budget(group: &usvg::Group, remaining: &mut usize) -> Result<()> {
    for node in group.children() {
        match node {
            usvg::Node::Group(child) => check_image_budget(child, remaining)?,
            usvg::Node::Image(image) => {
                let bytes = match image.kind() {
                    usvg::ImageKind::PNG(data)
                    | usvg::ImageKind::JPEG(data)
                    | usvg::ImageKind::GIF(data)
                    | usvg::ImageKind::WEBP(data) => data.len(),
                    usvg::ImageKind::SVG(tree) => tree.to_string(&Default::default()).len(),
                };
                *remaining = remaining
                    .checked_sub(bytes)
                    .context("This diagram contains too much image data to export.")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn encode_svg(tree: &usvg::Tree, view: usvg::Rect) -> Result<Vec<u8>> {
    let mut budget = 64 * 1024 * 1024;
    check_image_budget(tree.root(), &mut budget)?;
    let mut svg = tree.to_string(&usvg::WriteOptions {
        indent: usvg::Indent::None,
        id_prefix: Some("d-".into()),
        ..Default::default()
    });
    // EXTERNAL(svg): Restore the flattened viewport so the SVG and Word use the same origin and aspect ratio.
    let header = svg.find('>').context("Missing SVG root")?;
    let (x, y, w, h) = (view.left(), view.top(), view.width(), view.height());
    svg.replace_range(..header, &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}" viewBox="{x} {y} {w} {h}""#));
    if svg.matches("<image ").nth(1).is_none() {
        return Ok(svg.into_bytes());
    }

    let xml = roxmltree::Document::parse(&svg)?;
    let mut seen = HashMap::new();
    let mut out = String::new();
    let mut start = 0;
    for node in xml
        .descendants()
        .filter(|n| n.has_tag_name("image") && !n.has_attribute("id"))
    {
        let range = node.range();
        let tag = &svg[range.clone()];
        out.push_str(&svg[start..range.start]);
        let id = seen.len();
        if let Some(original) = seen.get(tag) {
            write!(out, r##"<use xlink:href="#image-{original}"/>"##)?;
        } else {
            seen.insert(tag, id);
            write!(out, r#"<image id="image-{id}"{}"#, &tag["<image".len()..])?;
        }
        start = range.end;
    }
    out.push_str(&svg[start..]);
    Ok(out.into_bytes())
}

// EXTERNAL(svg): An empty scene can still contain a full-size canvas rectangle and empty groups.
fn has_artwork(group: &usvg::Group, viewport: usvg::Rect) -> bool {
    group.opacity().get() > 0.
        && group.children().iter().any(|node| match node {
            usvg::Node::Group(child) => has_artwork(child, viewport),
            usvg::Node::Text(text) => has_artwork(text.flattened(), viewport),
            usvg::Node::Image(image) => image.is_visible(),
            usvg::Node::Path(path) => {
                let canvas = path.abs_bounding_box() == viewport && path.data().points().len() == 4;
                let stroked = path.stroke().is_some_and(|s| s.opacity().get() > 0.);
                let filled = path.fill().is_some_and(|f| f.opacity().get() > 0.);
                path.is_visible() && (stroked || (filled && !canvas))
            }
        })
}

#[derive(Clone, Hash, Eq, PartialEq)]
enum Key {
    Mermaid(Rc<str>),
    Drawing(PathBuf, Option<u16>),
}

pub(crate) struct Items<'a> {
    inner: std::vec::IntoIter<MarkdownEvent<'a>>,
    standalone: Option<Diagram>,
    pub title: &'a str,
    pub base_dir: Option<&'a Path>,
    pub style: &'a ExportStyle,
    pub outline: markdown::Outline,
    format: ExportFormat,
    cache: HashMap<Key, Option<Diagram>>,
    cache_bytes: usize,
    pub warnings: ExportWarnings,
}

impl<'a> Items<'a> {
    fn empty(title: &'a str, style: &'a ExportStyle, format: ExportFormat) -> Self {
        Self {
            inner: Vec::new().into_iter(),
            standalone: None,
            title,
            base_dir: None,
            style,
            outline: Default::default(),
            format,
            cache: HashMap::new(),
            cache_bytes: 0,
            warnings: ExportWarnings::default(),
        }
    }

    pub fn markdown(
        source: &ExportSource<'a>,
        style: &'a ExportStyle,
        format: ExportFormat,
    ) -> Self {
        let (events, outline) = markdown::events_with_outline(source.markdown);
        Self {
            inner: events.into_iter(),
            base_dir: source.base_dir,
            outline,
            ..Self::empty(source.title, style, format)
        }
    }

    pub fn new(
        document: Document<'a>,
        style: &'a ExportStyle,
        format: ExportFormat,
    ) -> Result<Self> {
        match document {
            Document::Markdown(source) => Ok(Self::markdown(&source, style, format)),
            Document::Drawing { drawing, title } => {
                let mut items = Self::empty(title, style, format);
                items.standalone = Some(Diagram::drawing(drawing, title, format, None)?);
                items.warnings.partial = drawing.readonly();
                Ok(items)
            }
        }
    }

    fn render(&self, key: &Key) -> Result<Diagram> {
        match key {
            Key::Mermaid(source) => {
                Diagram::mermaid(source, self.style, self.format, self.base_dir)
            }
            Key::Drawing(path, width) => {
                let bytes = images::read_local(path).context("Couldn’t open the drawing")?;
                let drawing = board::Drawing::parse(std::str::from_utf8(&bytes)?)
                    .map_err(anyhow::Error::msg)?;
                Diagram::drawing(&drawing, "", self.format, *width)
            }
        }
    }

    fn cached(&mut self, key: &Key) -> Option<Diagram> {
        if let Some(cached) = self.cache.get(key) {
            return cached.clone();
        }
        let art = self.render(key).ok();
        let cost = std::mem::size_of::<(Key, Option<Diagram>)>()
            + art
                .as_ref()
                .map_or(0, |a| a.bytes.len() + a.alt.len() + a.title.len())
            + match key {
                Key::Mermaid(source) => source.len(),
                Key::Drawing(path, _) => path.as_os_str().len(),
            };
        if self.cache_bytes.saturating_add(cost) <= CACHE_BYTES {
            self.cache_bytes += cost;
            self.cache.insert(key.clone(), art.clone());
        }
        art
    }

    fn mermaid(&mut self) -> Item<'a> {
        let mut source = String::new();
        for event in &mut self.inner {
            match event {
                MarkdownEvent::Event(Event::End(TagEnd::CodeBlock)) => break,
                MarkdownEvent::Event(Event::Text(text)) => source.push_str(&text),
                _ => {}
            }
        }
        let source: Rc<str> = source.into();
        if let Some(diagram) = self.cached(&Key::Mermaid(source.clone())) {
            Item::Diagram(diagram)
        } else {
            self.warnings.mermaid = true;
            Item::MermaidSource(source.to_string())
        }
    }

    fn image(&mut self, url: CowStr<'a>, title: CowStr<'a>) -> Item<'a> {
        let alt = collect_alt(&mut self.inner);
        let path = images::image_path(&url);
        if !board::is_board(&path) {
            return Item::Image { url, title, alt };
        }
        let (label, width) = markdown::drawing_alt(&alt);
        let alt = if label.trim().is_empty() {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            label.to_owned()
        };
        let raster_width = width
            .filter(|_| self.format == ExportFormat::Docx)
            .map(|w| w.min((self.style.content_width_pt() / crate::CSS_PX_TO_PT).ceil() as u16));
        let Some(mut diagram) = images::resolve_path(&url, self.base_dir)
            .and_then(|path| self.cached(&Key::Drawing(path, raster_width)))
        else {
            self.warnings.drawing = true;
            return Item::MissingDrawing(alt);
        };
        self.warnings.partial |= diagram.partial;
        diagram.alt = alt;
        diagram.title = title.into_string();
        diagram.width = width;
        diagram.block = false;
        Item::Diagram(diagram)
    }
}

impl<'a> Iterator for Items<'a> {
    type Item = Item<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(diagram) = self.standalone.take() {
            return Some(Item::Diagram(diagram));
        }
        Some(match self.inner.next()? {
            MarkdownEvent::Event(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))))
                if markdown::fence_language(&info)
                    .is_some_and(|s| s.eq_ignore_ascii_case("mermaid")) =>
            {
                self.mermaid()
            }
            MarkdownEvent::Event(Event::Start(Tag::Image {
                dest_url, title, ..
            })) => self.image(dest_url, title),
            event => Item::Markdown(event),
        })
    }
}

fn collect_alt<'a>(events: &mut impl Iterator<Item = MarkdownEvent<'a>>) -> String {
    let mut alt = String::new();
    let mut depth = 1usize;
    for event in events {
        let MarkdownEvent::Event(event) = event else {
            continue;
        };
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}
