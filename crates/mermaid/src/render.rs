use std::hash::{BuildHasher as _, Hash as _, Hasher as _};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use anyhow::{Context as _, Result, anyhow};
use foldhash::{HashMap, HashSet};
use merman::svg::{
    DeterministicTextMeasurer, MeasurementProfileId, TextMeasurementPolicy, TextMeasurementProfile,
    TextMeasurementProfileIdentity, TextStyle,
};
use resvg::usvg;

use crate::MermaidTheme;

const MEASUREMENT_BUDGET: usize = 2 << 20;
const GLOBAL_MEASUREMENT_LIMIT: usize = 16_384;
const MAX_CACHED_TEXT_LEN: usize = 256;
const THEME_CACHE_LIMIT: usize = 8;
const RESOLVED_FONT_CACHE_LIMIT: usize = 64;

#[cfg(target_os = "macos")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Apple Color Emoji", ".AppleColorEmojiUI"];

#[cfg(target_os = "windows")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Segoe UI Emoji", "Segoe UI Symbol"];

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const EMOJI_FONT_FAMILIES: &[&str] = &[
    "Noto Color Emoji",
    "Emoji One",
    "Twitter Color Emoji",
    "JoyPixels",
];

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux",
    target_os = "freebsd",
)))]
const EMOJI_FONT_FAMILIES: &[&str] = &[];

#[derive(Debug, Clone)]
pub struct RenderedSvg {
    pub svg: String,
    pub size: Option<(f32, f32)>,
}

#[derive(Clone)]
pub struct CancelHandle {
    control: merman::OperationControl,
    cancelled: Arc<AtomicBool>,
}

impl CancelHandle {
    pub fn new() -> Self {
        Self {
            control: merman::OperationControl::new(),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.control.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Default for CancelHandle {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
struct CompiledTheme {
    config: merman::SourcePresentationConfig,
    selection: merman::theme::ThemeSelection,
}

fn compiled_theme(theme: &MermaidTheme) -> Result<CompiledTheme> {
    static CACHE: LazyLock<Mutex<Vec<(MermaidTheme, CompiledTheme)>>> =
        LazyLock::new(|| Mutex::new(Vec::new()));
    {
        let cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, compiled)) = cache.iter().find(|(cached, _)| cached == theme) {
            return Ok(compiled.clone());
        }
    }
    let compiled = CompiledTheme {
        config: to_merman_config(theme)?,
        selection: theme.selection()?,
    };
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if !cache.iter().any(|(cached, _)| cached == theme) {
        if cache.len() >= THEME_CACHE_LIMIT {
            cache.remove(0);
        }
        cache.push((theme.clone(), compiled.clone()));
    }
    Ok(compiled)
}

pub fn render_to_svg(source: &str, theme: &MermaidTheme) -> Result<RenderedSvg> {
    render_to_svg_cancellable(source, theme, &CancelHandle::new())
}

pub fn render_to_svg_cancellable(
    source: &str,
    theme: &MermaidTheme,
    cancel: &CancelHandle,
) -> Result<RenderedSvg> {
    render_with_pipeline(
        source,
        theme,
        cancel,
        merman::svg::SvgPipeline::resvg_safe(),
    )
}

pub fn render_to_svg_with_images(
    source: &str,
    theme: &MermaidTheme,
    resolve: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) -> Result<RenderedSvg> {
    let pipeline = merman::svg::SvgPipeline::resvg_safe()
        .with_postprocessor(crate::images::InlineImages(resolve));
    render_with_pipeline(source, theme, &CancelHandle::new(), pipeline)
}

fn render_with_pipeline(
    source: &str,
    theme: &MermaidTheme,
    cancel: &CancelHandle,
    pipeline: merman::svg::SvgPipeline,
) -> Result<RenderedSvg> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let diagram_id = format!("merman-{id}");

    let compiled = compiled_theme(theme)?;
    let control = cancel.control.clone();
    let renderer = merman::Renderer::new().with_presentation_engine(
        merman::MermaidEngine::new().with_site_config(compiled.config),
    );
    let label_measurer = Arc::new(LabelMeasurer {
        font_family: theme.font_family.clone(),
        budget: Mutex::new(RenderBudget {
            remaining: MEASUREMENT_BUDGET,
            seen: HashSet::default(),
            oversized: MeasurementTable::default(),
        }),
        error: OnceLock::new(),
        control: control.clone(),
    });
    let text_measurer = DeterministicTextMeasurer::default().with_width_callback({
        let label_measurer = label_measurer.clone();
        move |text, style| label_measurer.width(text, style)
    });
    let measurement_profile = TextMeasurementProfile::new(
        TextMeasurementProfileIdentity::new(MeasurementProfileId::new("moonlit.usvg")?, "1")?,
        text_measurer,
    );
    let request = merman::SvgRequest {
        environment: merman::SvgEnvironment::deterministic()
            .with_text_measurement_policy(TextMeasurementPolicy::uniform(measurement_profile)),
        options: merman::svg::SvgRenderOptions {
            diagram_id: Some(diagram_id),
            ..merman::svg::SvgRenderOptions::default()
        },
        pipeline: Some(pipeline),
        ..merman::SvgRequest::default()
    }
    .with_native_theme(compiled.selection);

    let output = renderer.render_svg_data(merman::RenderRequest::svg(source, control, request));
    if let Some(error) = label_measurer.error.get() {
        return Err(anyhow!("failed to measure mermaid text: {error}"));
    }
    let svg = output
        .context("merman render failed")?
        .context("merman found no diagram")?;
    let size = parse_svg_logical_size(&svg);
    Ok(RenderedSvg { svg, size })
}

struct RenderBudget {
    remaining: usize,
    seen: HashSet<u64>,
    oversized: MeasurementTable,
}

struct LabelMeasurer {
    font_family: String,
    budget: Mutex<RenderBudget>,
    error: OnceLock<String>,
    control: merman::OperationControl,
}

#[derive(PartialEq, Eq)]
struct FontKey {
    family: Box<str>,
    size_bits: u32,
    weight: Box<str>,
    style: Box<str>,
}

impl FontKey {
    fn matches(&self, family: &str, size_bits: u32, weight: &str, style: &str) -> bool {
        self.size_bits == size_bits
            && self.family.as_ref() == family
            && self.weight.as_ref() == weight
            && self.style.as_ref() == style
    }
}

#[derive(Default)]
struct MeasurementTable {
    fonts: Vec<(FontKey, HashMap<Box<str>, f64>)>,
    total_entries: usize,
}

impl MeasurementTable {
    fn get(&self, family: &str, size_bits: u32, weight: &str, style: &str, text: &str) -> Option<f64> {
        self.fonts
            .iter()
            .find(|(key, _)| key.matches(family, size_bits, weight, style))
            .and_then(|(_, widths)| widths.get(text).copied())
    }

    fn insert(
        &mut self,
        family: &str,
        size_bits: u32,
        weight: &str,
        style: &str,
        text: &str,
        width: f64,
        limit: Option<usize>,
    ) {
        if let Some(limit) = limit
            && self.total_entries >= limit
        {
            self.fonts.clear();
            self.total_entries = 0;
        }
        let widths = if let Some(ix) = self
            .fonts
            .iter()
            .position(|(key, _)| key.matches(family, size_bits, weight, style))
        {
            &mut self.fonts[ix].1
        } else {
            self.fonts.push((
                FontKey {
                    family: family.into(),
                    size_bits,
                    weight: weight.into(),
                    style: style.into(),
                },
                HashMap::default(),
            ));
            &mut self.fonts.last_mut().unwrap().1
        };
        if widths.insert(text.into(), width).is_none() {
            self.total_entries += 1;
        }
    }
}

fn global_measurements() -> &'static Mutex<MeasurementTable> {
    static CACHE: LazyLock<Mutex<MeasurementTable>> =
        LazyLock::new(|| Mutex::new(MeasurementTable::default()));
    &CACHE
}

impl LabelMeasurer {
    fn width(&self, text: &str, style: &TextStyle) -> f64 {
        if self.error.get().is_some() {
            return 0.0;
        }
        if text.is_empty() {
            return 0.0;
        }
        let family = style
            .font_family
            .as_deref()
            .filter(|family| !family.is_empty())
            .unwrap_or(&self.font_family);
        let size = style.font_size as f32;
        let size_bits = size.to_bits();
        let weight = style.font_weight.as_deref().unwrap_or("normal");
        let font_style = style.font_style.as_deref().unwrap_or("normal");

        if text.len() > MAX_CACHED_TEXT_LEN {
            {
                let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(width) = budget
                    .oversized
                    .get(family, size_bits, weight, font_style, text)
                {
                    return width;
                }
                let Some(after) = budget.remaining.checked_sub(measurement_cost(text)) else {
                    return self.fail("the diagram has too much text".to_string());
                };
                budget.remaining = after;
            }
            let width = match measure_text_width(text, family, size, weight, font_style) {
                Ok(width) => f64::from(width),
                Err(error) => return self.fail(error.to_string()),
            };
            let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
            budget
                .oversized
                .insert(family, size_bits, weight, font_style, text, width, None);
            return width;
        }

        {
            let mut hasher = foldhash::fast::FixedState::default().build_hasher();
            family.hash(&mut hasher);
            size_bits.hash(&mut hasher);
            weight.hash(&mut hasher);
            font_style.hash(&mut hasher);
            text.hash(&mut hasher);
            let key_hash = hasher.finish();
            let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
            if budget.seen.insert(key_hash) {
                let Some(after) = budget.remaining.checked_sub(measurement_cost(text)) else {
                    return self.fail("the diagram has too much text".to_string());
                };
                budget.remaining = after;
            }
        }
        {
            let cache = global_measurements()
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(width) = cache.get(family, size_bits, weight, font_style, text) {
                return width;
            }
        }
        let width = match measure_text_width(text, family, size, weight, font_style) {
            Ok(width) => f64::from(width),
            Err(error) => return self.fail(error.to_string()),
        };
        {
            let mut cache = global_measurements()
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            cache.insert(
                family,
                size_bits,
                weight,
                font_style,
                text,
                width,
                Some(GLOBAL_MEASUREMENT_LIMIT),
            );
        }
        width
    }

    fn fail(&self, error: String) -> f64 {
        self.error.get_or_init(|| error);
        self.control.cancel();
        0.0
    }
}

fn measurement_cost(text: &str) -> usize {
    let len = text.len();
    64 + len + len.saturating_mul(len) / 4096
}

fn is_emoji_candidate(ch: char) -> bool {
    matches!(
        ch as u32,
        0x231A..=0x231B
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x2600..=0x27BF
            | 0x2B50
            | 0x2B55
            | 0x1F000..=0x1FAFF
    )
}

fn font_has_char(db: &usvg::fontdb::Database, id: usvg::fontdb::ID, ch: char) -> bool {
    static CACHE: LazyLock<Mutex<HashMap<(usvg::fontdb::ID, char), bool>>> =
        LazyLock::new(|| Mutex::new(HashMap::default()));
    {
        let cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(&has) = cache.get(&(id, ch)) {
            return has;
        }
    }
    let has = db
        .with_face_data(id, |font_data, face_index| {
            ttf_parser::Face::parse(font_data, face_index)
                .ok()
                .and_then(|face| face.glyph_index(ch))
                .is_some()
        })
        .unwrap_or(false);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.len() >= 4096 {
        cache.clear();
    }
    cache.insert((id, ch), has);
    has
}

fn select_emoji_font(
    ch: char,
    fonts: &[usvg::fontdb::ID],
    db: &usvg::fontdb::Database,
) -> Option<usvg::fontdb::ID> {
    for family_name in EMOJI_FONT_FAMILIES {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(family_name)],
            weight: usvg::fontdb::Weight(400),
            stretch: usvg::fontdb::Stretch::Normal,
            style: usvg::fontdb::Style::Normal,
        };
        let Some(id) = db.query(&query) else {
            continue;
        };
        if fonts.contains(&id) || !font_has_char(db, id, ch) {
            continue;
        }
        return Some(id);
    }
    None
}

fn fix_generic_font_families(db: &mut usvg::fontdb::Database) {
    use usvg::fontdb::{Family, Query};

    let fallback_sans = db
        .query(&Query {
            families: &[Family::SansSerif],
            ..Default::default()
        })
        .or_else(|| db.faces().next().map(|f| f.id))
        .and_then(|id| db.face(id))
        .and_then(|face| face.families.first().map(|(name, _)| name.clone()));

    let Some(fallback_name) = fallback_sans else {
        return;
    };

    for family in [
        Family::SansSerif,
        Family::Serif,
        Family::Monospace,
        Family::Cursive,
        Family::Fantasy,
    ] {
        if db
            .query(&Query {
                families: &[family],
                ..Default::default()
            })
            .is_none()
        {
            match family {
                Family::SansSerif => db.set_sans_serif_family(&fallback_name),
                Family::Serif => db.set_serif_family(&fallback_name),
                Family::Monospace => db.set_monospace_family(&fallback_name),
                Family::Cursive => db.set_cursive_family(&fallback_name),
                Family::Fantasy => db.set_fantasy_family(&fallback_name),
                _ => {}
            }
        }
    }
}

pub fn usvg_options() -> &'static usvg::Options<'static> {
    static OPTIONS: LazyLock<usvg::Options<'static>> = LazyLock::new(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        fix_generic_font_families(&mut db);
        let fontdb = Arc::new(db);
        let default_selector = usvg::FontResolver::default_font_selector();
        let select_font = Box::new(
            move |font: &usvg::Font, db: &mut Arc<usvg::fontdb::Database>| {
                if let Some(id) = default_selector(font, db) {
                    return Some(id);
                }
                let sans = usvg::fontdb::Query {
                    families: &[usvg::fontdb::Family::SansSerif],
                    ..Default::default()
                };
                db.query(&sans).or_else(|| db.faces().next().map(|f| f.id))
            },
        );
        let default_fallback = usvg::FontResolver::default_fallback_selector();
        let select_fallback = Box::new(
            move |ch: char, fonts: &[usvg::fontdb::ID], db: &mut Arc<usvg::fontdb::Database>| {
                if is_emoji_candidate(ch)
                    && let Some(id) = select_emoji_font(ch, fonts, db.as_ref())
                {
                    return Some(id);
                }
                default_fallback(ch, fonts, db)
            },
        );
        usvg::Options {
            fontdb,
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_string: Box::new(|_, _| None),
                ..Default::default()
            },
            font_resolver: usvg::FontResolver {
                select_font,
                select_fallback,
            },
            ..Default::default()
        }
    });
    &OPTIONS
}

fn parse_font_weight(weight: &str) -> usvg::fontdb::Weight {
    match weight.trim().to_ascii_lowercase().as_str() {
        "100" => usvg::fontdb::Weight(100),
        "200" | "lighter" => usvg::fontdb::Weight(200),
        "300" => usvg::fontdb::Weight(300),
        "500" => usvg::fontdb::Weight(500),
        "600" => usvg::fontdb::Weight(600),
        "700" | "bold" | "bolder" => usvg::fontdb::Weight::BOLD,
        "800" => usvg::fontdb::Weight(800),
        "900" => usvg::fontdb::Weight(900),
        _ => usvg::fontdb::Weight::NORMAL,
    }
}

fn parse_font_style(style: &str) -> usvg::fontdb::Style {
    let trimmed = style.trim();
    if trimmed.eq_ignore_ascii_case("italic") {
        usvg::fontdb::Style::Italic
    } else if trimmed.eq_ignore_ascii_case("oblique") {
        usvg::fontdb::Style::Oblique
    } else {
        usvg::fontdb::Style::Normal
    }
}

fn parse_family_list<'a>(family: &'a str) -> Option<Vec<usvg::fontdb::Family<'a>>> {
    let mut families = Vec::new();
    for raw in family.split(',') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let quote = trimmed.as_bytes()[0];
        if quote == b'"' || quote == b'\'' {
            if trimmed.len() < 2 || trimmed.as_bytes()[trimmed.len() - 1] != quote {
                return None;
            }
            let inner = &trimmed[1..trimmed.len() - 1];
            if inner.as_bytes().contains(&quote) {
                return None;
            }
            if !inner.is_empty() {
                families.push(usvg::fontdb::Family::Name(inner));
            }
        } else {
            if trimmed.contains(['"', '\'']) {
                return None;
            }
            let parsed = match trimmed {
                "serif" => usvg::fontdb::Family::Serif,
                "sans-serif" => usvg::fontdb::Family::SansSerif,
                "monospace" => usvg::fontdb::Family::Monospace,
                "cursive" => usvg::fontdb::Family::Cursive,
                "fantasy" => usvg::fontdb::Family::Fantasy,
                other => usvg::fontdb::Family::Name(other),
            };
            families.push(parsed);
        }
    }
    if families.is_empty() {
        families.push(usvg::fontdb::Family::Name("Times New Roman"));
    }
    families.push(usvg::fontdb::Family::Serif);
    Some(families)
}

fn resolve_primary_face(
    db: &usvg::fontdb::Database,
    family: &str,
    weight: &str,
    style: &str,
) -> Option<usvg::fontdb::ID> {
    static CACHE: LazyLock<Mutex<Vec<(Box<str>, Box<str>, Box<str>, Option<usvg::fontdb::ID>)>>> =
        LazyLock::new(|| Mutex::new(Vec::new()));
    {
        let cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, _, _, id)) = cache
            .iter()
            .find(|(f, w, s, _)| f.as_ref() == family && w.as_ref() == weight && s.as_ref() == style)
        {
            return *id;
        }
    }
    let families = parse_family_list(family)?;
    let parsed_weight = parse_font_weight(weight);
    let parsed_style = parse_font_style(style);
    let id = db
        .query(&usvg::fontdb::Query {
            families: &families,
            weight: parsed_weight,
            stretch: usvg::fontdb::Stretch::Normal,
            style: parsed_style,
        })
        .or_else(|| {
            db.query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::SansSerif],
                weight: parsed_weight,
                stretch: usvg::fontdb::Stretch::Normal,
                style: parsed_style,
            })
        })
        .or_else(|| db.faces().next().map(|f| f.id));

    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.len() >= RESOLVED_FONT_CACHE_LIMIT {
        cache.clear();
    }
    cache.push((family.into(), weight.into(), style.into(), id));
    id
}

fn measure_text_width_fast(
    text: &str,
    family: &str,
    size: f32,
    weight: &str,
    style: &str,
) -> Option<f32> {
    if size <= 0.0 || !size.is_finite() {
        return None;
    }
    if text
        .chars()
        .any(|ch| ch.is_control() || is_emoji_candidate(ch) || !ch.is_ascii())
    {
        return None;
    }
    let db = usvg_options().fontdb.as_ref();
    let id = resolve_primary_face(db, family, weight, style)?;
    db.with_face_data(id, |font_data, face_index| {
        let face = rustybuzz::Face::from_slice(font_data, face_index)?;
        let units_per_em = face.units_per_em();
        if units_per_em == 0 {
            return None;
        }
        if !text.chars().all(|ch| face.glyph_index(ch).is_some()) {
            return None;
        }
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let output = rustybuzz::shape(&face, &[], buffer);
        if output.glyph_infos().iter().any(|info| info.glyph_id == 0) {
            return None;
        }
        let advance: i64 = output
            .glyph_positions()
            .iter()
            .map(|pos| i64::from(pos.x_advance))
            .sum();
        Some(advance as f32 * (size / units_per_em as f32))
    })
    .flatten()
}

fn measure_text_width(
    text: &str,
    family: &str,
    size: f32,
    weight: &str,
    style: &str,
) -> Result<f32, usvg::Error> {
    if let Some(width) = measure_text_width_fast(text, family, size, weight, style) {
        return Ok(width);
    }
    measure_text_width_usvg(text, family, size, weight, style)
}

fn measure_text_width_usvg(
    text: &str,
    family: &str,
    size: f32,
    weight: &str,
    style: &str,
) -> Result<f32, usvg::Error> {
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg"><text xml:space="preserve" text-decoration="underline" font-family=""#,
    );
    push_xml_escaped(&mut svg, family);
    svg.push_str(r#"" font-weight=""#);
    push_xml_escaped(&mut svg, weight);
    svg.push_str(r#"" font-style=""#);
    push_xml_escaped(&mut svg, style);
    svg.push_str(&format!(r#"" font-size="{size}">"#));
    push_xml_escaped(&mut svg, text);
    svg.push_str("</text></svg>");

    let tree = usvg::Tree::from_str(&svg, usvg_options())?;
    Ok(underline_width(tree.root()))
}

fn underline_width(group: &usvg::Group) -> f32 {
    group.children().iter().fold(0.0, |width, node| {
        width
            + match node {
                usvg::Node::Text(text) => text
                    .layouted()
                    .iter()
                    .filter_map(|span| span.underline.as_ref())
                    .fold(0.0, |width, underline| {
                        width + underline.data().bounds().width()
                    }),
                usvg::Node::Group(group) => underline_width(group),
                usvg::Node::Path(_) | usvg::Node::Image(_) => 0.0,
            }
    })
}

fn parse_svg_logical_size(svg: &str) -> Option<(f32, f32)> {
    let start = svg.find("<svg")?;
    let rest = &svg[start..];
    let end = rest.find('>')?;
    let open_tag = &rest[..end];

    let width = extract_attr(open_tag, "width").and_then(parse_svg_length);
    let height = extract_attr(open_tag, "height").and_then(parse_svg_length);
    let view_box = extract_attr(open_tag, "viewBox").and_then(parse_view_box);

    match (width, height, view_box) {
        (Some(w), Some(h), _) => Some((w, h)),
        (Some(w), None, Some((vw, vh))) => Some((w, w * (vh / vw))),
        (None, Some(h), Some((vw, vh))) => Some((h * (vw / vh), h)),
        (None, None, Some((vw, vh))) => Some((vw, vh)),
        _ => None,
    }
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(pos) = rest.find(name) {
        let before_ok = pos == 0
            || rest.as_bytes()[pos - 1].is_ascii_whitespace()
            || rest.as_bytes()[pos - 1] == b'<';
        let after = &rest[pos + name.len()..];
        let trimmed = after.trim_start();
        if before_ok && let Some(after_eq) = trimmed.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            let quote = after_eq.as_bytes().first().copied()?;
            if quote == b'"' || quote == b'\'' {
                let value_rest = &after_eq[1..];
                let end = value_rest.find(quote as char)?;
                return Some(&value_rest[..end]);
            }
        }
        rest = after;
    }
    None
}

fn parse_svg_length(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.ends_with('%') {
        return None;
    }
    let (num, factor) = if let Some(v) = trimmed.strip_suffix("px") {
        (v, 1.0)
    } else if let Some(v) = trimmed.strip_suffix("pt") {
        (v, 96.0 / 72.0)
    } else {
        (trimmed, 1.0)
    };
    let val: f32 = num.trim().parse().ok()?;
    (val.is_finite() && val > 0.0).then_some(val * factor)
}

fn parse_view_box(raw: &str) -> Option<(f32, f32)> {
    let mut parts = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty());
    let _x: f32 = parts.next()?.parse().ok()?;
    let _y: f32 = parts.next()?.parse().ok()?;
    let w: f32 = parts.next()?.parse().ok()?;
    let h: f32 = parts.next()?.parse().ok()?;
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}

fn push_xml_escaped(xml: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\'' => xml.push_str("&apos;"),
            // EXTERNAL(xml): Strip XML 1.0 illegal control characters.
            '\x00'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f' => {}
            _ => xml.push(ch),
        }
    }
}

fn to_merman_config(theme: &MermaidTheme) -> Result<merman::SourcePresentationConfig> {
    let mut secure_keys = merman::default_site_config()
        .as_value()
        .get("secure")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .context("merman has no default secure keys")?;
    secure_keys.extend(["themeVariables", "fontSize"].map(serde_json::Value::from));

    Ok(merman::SourcePresentationConfig::from_value(
        serde_json::json!({
            "look": "classic",
            "secure": secure_keys,
            "fontFamily": theme.font_family,
            "htmlLabels": true,
            "flowchart": {
                "htmlLabels": true,
                "padding": 16,
                "wrappingWidth": 200,
                "minNodeWidth": 0,
            },
            "state": {
                "wrappingWidth": 200,
                "minNodeWidth": 0,
            },
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_text_measurement_matches_usvg() {
        for (text, family, weight, style) in [
            ("Start", "sans-serif", "normal", "normal"),
            ("Decision -> Retry (100%)", "sans-serif", "normal", "normal"),
            ("Bold Heading", "sans-serif", "bold", "normal"),
            ("Italic label", "sans-serif", "normal", "italic"),
            ("Light label", "sans-serif", "lighter", "normal"),
            ("Fallback check", "-apple-system, Georgia, serif", "normal", "normal"),
            ("Unknown family", ".SystemUIFont", "normal", "normal"),
            ("Quoted generic", "\"sans-serif\", serif", "normal", "normal"),
        ] {
            let fast = measure_text_width_fast(text, family, 16.0, weight, style)
                .expect("fast path should handle ASCII");
            let exact = measure_text_width_usvg(text, family, 16.0, weight, style)
                .expect("usvg measurement failed");
            assert!(
                (fast - exact).abs() < 0.5,
                "mismatch for {text:?} ({family}/{weight}/{style}): fast={fast} exact={exact}"
            );
        }
    }

    #[test]
    fn oversized_labels_are_cached_per_render_and_respect_budget() {
        let measurer = LabelMeasurer {
            font_family: "sans-serif".to_string(),
            budget: Mutex::new(RenderBudget {
                remaining: 2_000,
                seen: HashSet::default(),
                oversized: MeasurementTable::default(),
            }),
            error: OnceLock::new(),
            control: merman::OperationControl::new(),
        };
        let style = TextStyle {
            font_family: Some("sans-serif".to_string()),
            font_size: 16.0,
            font_weight: Some("normal".to_string()),
            font_style: Some("normal".to_string()),
        };
        let label = "a".repeat(MAX_CACHED_TEXT_LEN + 64);
        let first = measurer.width(&label, &style);
        assert!(first > 0.0);
        let remaining_after_first = measurer.budget.lock().unwrap().remaining;
        assert_eq!(remaining_after_first, 2_000 - measurement_cost(&label));
        assert_eq!(measurer.budget.lock().unwrap().oversized.total_entries, 1);
        assert!(
            global_measurements()
                .lock()
                .unwrap()
                .get("sans-serif", 16.0_f32.to_bits(), "normal", "normal", &label)
                .is_none()
        );

        let second = measurer.width(&label, &style);
        assert_eq!(first, second);
        assert_eq!(
            measurer.budget.lock().unwrap().remaining,
            remaining_after_first
        );

        for ix in 0..20 {
            let distinct = format!("{ix:04}{}", "b".repeat(MAX_CACHED_TEXT_LEN + 64));
            let _ = measurer.width(&distinct, &style);
            if measurer.error.get().is_some() {
                break;
            }
        }
        assert_eq!(
            measurer.error.get().map(String::as_str),
            Some("the diagram has too much text")
        );
    }
}
