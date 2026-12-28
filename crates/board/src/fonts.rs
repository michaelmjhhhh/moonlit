use super::*;
use quiet_board::board::{consts::font_family, text_measure::font_family_name};
use std::sync::LazyLock;
use usvg::fontdb::{Database, Family, Query};

pub(super) fn bundled(family: u32) -> Option<&'static [u8]> {
    match family {
        font_family::EXCALIFONT => Some(include_bytes!(
            "../../../patches/quiet-board/Excalifont-Regular.ttf"
        )),
        font_family::VIRGIL => Some(include_bytes!(
            "../../../patches/quiet-board/Virgil-Regular.ttf"
        )),
        _ => None,
    }
}

static FONTS: LazyLock<Arc<Database>> = LazyLock::new(|| {
    let mut db = Database::new();
    db.load_system_fonts();
    for family in [font_family::EXCALIFONT, font_family::VIRGIL] {
        db.load_font_data(bundled(family).unwrap().to_vec());
    }
    for name in ["Arial", "Liberation Sans", "DejaVu Sans", "Excalifont"] {
        if db
            .query(&Query {
                families: &[Family::Name(name)],
                ..Default::default()
            })
            .is_some()
        {
            db.set_sans_serif_family(name);
            break;
        }
    }
    Arc::new(db)
});

pub(super) fn svg_options() -> usvg::Options<'static> {
    let mut opt = usvg::Options {
        fontdb: FONTS.clone(),
        font_family: FONTS.family_name(&Family::SansSerif).into(),
        ..Default::default()
    };
    opt.image_href_resolver.resolve_string = Box::new(|_, _| None);
    opt
}

pub(super) struct Metrics;
impl quiet_board::board::binding::BindingHooks for Metrics {
    fn handle_bind_text_resize(
        &self,
        arrow_id: &str,
        store: &mut dyn quiet_board::board::binding::BindingStore,
    ) {
        quiet_board::board::text::handle_bind_text_resize(
            store, arrow_id, self, None, false, false, false,
        );
    }
}

impl Measure for Metrics {
    fn line_width(&self, text: &str, font: Font) -> f64 {
        if text.is_empty() {
            return 0.;
        }
        static EXCALIFONT: LazyLock<Option<rustybuzz::Face<'static>>> =
            LazyLock::new(|| rustybuzz::Face::from_slice(bundled(font_family::EXCALIFONT)?, 0));
        static VIRGIL: LazyLock<Option<rustybuzz::Face<'static>>> =
            LazyLock::new(|| rustybuzz::Face::from_slice(bundled(font_family::VIRGIL)?, 0));
        let face = match font.family {
            font_family::EXCALIFONT => EXCALIFONT.as_ref(),
            font_family::VIRGIL => VIRGIL.as_ref(),
            _ => None,
        };
        if let Some(face) = face {
            return advance(face, text, font.size);
        }
        let name = font_family_name(font.family).unwrap_or("Arial");
        let id = FONTS.query(&Query {
            families: &[Family::Name(name), Family::SansSerif],
            ..Default::default()
        });
        id.and_then(|id| {
            FONTS
                .with_face_data(id, |bytes, index| {
                    rustybuzz::Face::from_slice(bytes, index)
                        .map(|face| advance(&face, text, font.size))
                })
                .flatten()
        })
        .unwrap_or_else(|| unicode_width::UnicodeWidthStr::width(text) as f64 * font.size)
    }
}

fn advance(face: &rustybuzz::Face<'_>, text: &str, size: f64) -> f64 {
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let run = rustybuzz::shape(face, &[], buffer);
    let em = face.units_per_em() as f64;
    run.glyph_infos()
        .iter()
        .zip(run.glyph_positions())
        .map(|(info, pos)| {
            if info.glyph_id == 0
                && let Some(c) = text
                    .get(info.cluster as usize..)
                    .and_then(|s| s.chars().next())
            {
                return unicode_width::UnicodeWidthChar::width(c).unwrap_or(1) as f64 / 2.;
            }
            pos.x_advance as f64 / em
        })
        .sum::<f64>()
        * size
}
