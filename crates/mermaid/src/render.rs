use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use anyhow::{Context as _, Result, anyhow};
use merman::svg::{
    DeterministicTextMeasurer, MeasurementProfileId, TextMeasurementPolicy, TextMeasurementProfile,
    TextMeasurementProfileIdentity, TextStyle,
};
use resvg::usvg;

use crate::MermaidTheme;

const MEASUREMENT_BUDGET: usize = 2 << 20;

pub fn render_to_svg(source: &str, theme: &MermaidTheme) -> Result<String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let diagram_id = format!("merman-{id}");

    let control = merman::OperationControl::new();
    let renderer = merman::Renderer::new().with_presentation_engine(
        merman::MermaidEngine::new().with_site_config(to_merman_config(theme)?),
    );
    let label_measurer = Arc::new(LabelMeasurer {
        font_family: theme.font_family.clone(),
        measurements: Mutex::new(Measurements {
            widths: HashMap::new(),
            remaining_budget: MEASUREMENT_BUDGET,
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
        pipeline: Some(merman::svg::SvgPipeline::resvg_safe()),
        ..merman::SvgRequest::default()
    }
    .with_native_theme(theme.selection()?);

    let output = renderer.render_svg_data(merman::RenderRequest::svg(source, control, request));
    if let Some(error) = label_measurer.error.get() {
        return Err(anyhow!("failed to measure mermaid text: {error}"));
    }
    output
        .context("merman render failed")?
        .context("merman found no diagram")
}

struct LabelMeasurer {
    font_family: String,
    measurements: Mutex<Measurements>,
    error: OnceLock<String>,
    control: merman::OperationControl,
}

#[derive(PartialEq, Eq, Hash)]
struct FontKey {
    family: String,
    size_bits: u32,
    weight: String,
    style: String,
}

struct Measurements {
    widths: HashMap<FontKey, HashMap<String, f64>>,
    remaining_budget: usize,
}

impl LabelMeasurer {
    fn width(&self, text: &str, style: &TextStyle) -> f64 {
        if self.error.get().is_some() {
            return 0.0;
        }
        let family = style
            .font_family
            .as_deref()
            .filter(|family| !family.is_empty())
            .unwrap_or(&self.font_family);
        let size = style.font_size as f32;
        let weight = style.font_weight.as_deref().unwrap_or("normal");
        let font_style = style.font_style.as_deref().unwrap_or("normal");

        let mut measurements = self
            .measurements
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Measurements {
            widths,
            remaining_budget,
        } = &mut *measurements;
        let widths = widths
            .entry(FontKey {
                family: family.to_owned(),
                size_bits: size.to_bits(),
                weight: weight.to_owned(),
                style: font_style.to_owned(),
            })
            .or_default();
        if let Some(width) = widths.get(text) {
            return *width;
        }
        let Some(budget_after_measurement) = remaining_budget.checked_sub(measurement_cost(text))
        else {
            return self.fail("the diagram has too much text".to_string());
        };
        *remaining_budget = budget_after_measurement;
        let width = match measure_text_width(text, family, size, weight, font_style) {
            Ok(width) => f64::from(width),
            Err(error) => return self.fail(error.to_string()),
        };
        widths.insert(text.to_owned(), width);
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

pub(crate) fn usvg_options() -> &'static usvg::Options<'static> {
    static OPTIONS: LazyLock<usvg::Options<'static>> = LazyLock::new(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        let fontdb = Arc::new(db);
        let default_selector = usvg::FontResolver::default_font_selector();
        let select_font = Box::new(
            move |font: &usvg::Font, db: &mut Arc<usvg::fontdb::Database>| {
                if let Some(id) = default_selector(font, db) {
                    return Some(id);
                }
                // fontdb does not resolve CSS system keywords like "system-ui",
                // so fall back to sans-serif and then any available face.
                let sans = usvg::fontdb::Query {
                    families: &[usvg::fontdb::Family::SansSerif],
                    ..Default::default()
                };
                db.query(&sans).or_else(|| db.faces().next().map(|f| f.id))
            },
        );
        usvg::Options {
            fontdb,
            font_resolver: usvg::FontResolver {
                select_font,
                select_fallback: usvg::FontResolver::default_fallback_selector(),
            },
            ..Default::default()
        }
    });
    &OPTIONS
}

fn measure_text_width(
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

fn push_xml_escaped(xml: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\'' => xml.push_str("&apos;"),
            // Strip XML 1.0 illegal control characters.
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
            // resvg can't rasterize HTML `<foreignObject>` labels, so merman's
            // raster-safe pipeline replaces them with wrapped native SVG text.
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
