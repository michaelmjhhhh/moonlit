use anyhow::anyhow;
use collections::{HashMap, HashSet};
use core_foundation::{
    array::{CFArray, CFArrayRef},
    attributed_string::CFMutableAttributedString,
    base::{CFRange, TCFType},
    number::CFNumber,
    string::CFString,
};
use core_graphics::{
    base::{CGFloat, CGGlyph, kCGImageAlphaPremultipliedLast},
    color_space::CGColorSpace,
    context::{CGContext, CGLineJoin, CGTextDrawingMode},
    geometry::{CGAffineTransform, CGPoint},
};
use core_text::{
    font::CTFont,
    font_collection::CTFontCollectionRef,
    font_descriptor::{
        CTFontDescriptor, kCTFontSlantTrait, kCTFontSymbolicTrait, kCTFontWeightTrait,
        kCTFontWidthTrait,
    },
    line::CTLine,
    string_attributes::kCTFontAttributeName,
};
use font_kit::{
    font::Font as FontKitFont,
    handle::Handle,
    hinting::HintingOptions,
    metrics::Metrics,
    outline::OutlineBuilder,
    properties::{Properties, Style as FontkitStyle, Weight as FontkitWeight},
    source::SystemSource,
    sources::mem::MemSource,
};
use gpui::{
    Bounds, DevicePixels, Font, FontFallbacks, FontFeatures, FontId, FontMetrics, FontRun,
    FontStyle, FontWeight, GlyphId, LineLayout, Pixels, PlatformTextSystem, RenderGlyphParams,
    Result, SUBPIXEL_VARIANTS_X, ShapedGlyph, ShapedRun, SharedString, Size, TextRenderingMode,
    point, px, size, swap_rgba_pa_to_bgra,
};
use parking_lot::{RwLock, RwLockUpgradableReadGuard};
use pathfinder_geometry::{
    rect::{RectF, RectI},
    transform2d::Transform2F,
    vector::Vector2F,
};
use smallvec::SmallVec;
use std::{borrow::Cow, char, convert::TryFrom, sync::Arc};

#[cfg(target_os = "macos")]
use {
    core_foundation::base::CFType,
    gpui::{Hsla, Rgba},
    std::sync::OnceLock,
};

use crate::open_type::apply_features_and_fallbacks;

#[allow(non_upper_case_globals)]
const kCGImageAlphaOnly: u32 = 7;

/// Apple text system using CoreText for font shaping.
pub struct AppleTextSystem(RwLock<AppleTextSystemState>);

#[derive(Clone, PartialEq, Eq, Hash)]
struct FontKey {
    font_family: SharedString,
    font_features: FontFeatures,
    font_fallbacks: Option<FontFallbacks>,
}

const MAX_SIZED_FONTS: usize = 256;
const MAX_GLYPH_VARIANTS: usize = 16_384;
const OBLIQUE_SKEW: f32 = 0.2493;

// Adapted from quiet-md patch 0110 (see LICENSE-quiet-md).
// CoreText returns the underlying face after shaping. Keep the requested
// emphasis separate from what we need to draw for each resolved face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Emphasis {
    weight: u16,
    italic: bool,
    same_weight_face: bool,
    same_style_face: bool,
}

// Some distinct faces share outlines for part of the character set.
#[derive(Clone, Copy)]
struct Comparison {
    unbold: Option<FontId>,
    upright: Option<FontId>,
}

fn blank_glyph(font: &FontKitFont, ch: char) -> bool {
    font.glyph_for_char(ch)
        .and_then(|id| font.typographic_bounds(id).ok())
        .is_some_and(|bounds| bounds.width() == 0.0 && bounds.height() == 0.0)
}

// A medium face used as regular can already fall back to a bold face.
// Compare the actual fallback instead of inferring it from its weight.
fn shares_fallback(regular: &FontKitFont, resolved: &FontKitFont, ch: char) -> bool {
    let mut string = CFMutableAttributedString::new();
    string.replace_str(&CFString::new(&ch.to_string()), CFRange::init(0, 0));
    let range = CFRange::init(0, string.char_len());
    unsafe { string.set_attribute(range, kCTFontAttributeName, &regular.native_font()) };
    let line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());
    let runs = line.glyph_runs();
    let Some(run) = runs.get(0) else { return false };
    let Some(attrs) = run.attributes() else {
        return false;
    };
    attrs
        .find(unsafe { kCTFontAttributeName })
        .and_then(|v| v.downcast::<CTFont>())
        .is_some_and(|f| Some(f.postscript_name()) == resolved.postscript_name())
}

fn same_outline(font: &FontKitFont, glyph: u32, other: &FontKitFont, ch: char) -> bool {
    let Some(regular) = other.glyph_for_char(ch) else {
        return false;
    };
    if font.typographic_bounds(glyph).ok() != other.typographic_bounds(regular).ok() {
        return false;
    }
    let mut a = OutlineBuilder::new();
    let mut b = OutlineBuilder::new();
    if font.outline(glyph, HintingOptions::None, &mut a).is_err()
        || other
            .outline(regular, HintingOptions::None, &mut b)
            .is_err()
    {
        return false;
    }
    let a = a.into_outline();
    !a.contours.is_empty() && a == b.into_outline()
}

#[derive(Clone)]
struct Face {
    font: FontKitFont,
    metrics: Metrics,
    properties: Option<Properties>,
    emoji: bool,
    check_blank_han: bool,
    base: FontId,
    emphasis: Emphasis,
    compare: Option<Comparison>,
    stroke: f32,
    skew: f32,
}

impl Face {
    fn replace_blank_han(
        &self,
        string: &mut CFMutableAttributedString,
        range: CFRange,
        text: &str,
        font_size: Pixels,
    ) {
        // CoreText can discard a BOM. Never write outside this run.
        if range.length as usize != text.encode_utf16().count() {
            return;
        }
        let mut fallback = None;
        let mut offset = range.location;
        for ch in text.chars() {
            if matches!(ch as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff) && blank_glyph(&self.font, ch)
            {
                let system = fallback.get_or_insert_with(|| {
                    core_text::font::new_ui_font_for_language(
                        core_text::font::kCTFontSystemFontType,
                        font_size.into(),
                        None,
                    )
                });
                unsafe {
                    string.set_attribute(CFRange::init(offset, 1), kCTFontAttributeName, system)
                };
            }
            offset += ch.len_utf16() as isize;
        }
    }

    fn apply(&mut self, emphasis: Emphasis) {
        self.emphasis = emphasis;
        let Some(properties) = self.properties else {
            return;
        };
        let gap = f32::from(emphasis.weight) - properties.weight.0;
        // Preserve a distinct native Semibold for Bold. For families with
        // only a heavy face, use a lighter stroke to keep counters open.
        if gap > 150.0 || emphasis.same_weight_face {
            // Very thin strokes can disappear under grayscale antialiasing.
            let minimum = if properties.weight.0 >= 800.0 {
                0.55
            } else {
                0.75
            };
            self.stroke = (gap / 300.0).clamp(minimum, 1.15);
        }
        if emphasis.italic {
            self.skew = if properties.style == FontkitStyle::Normal {
                OBLIQUE_SKEW
            } else if emphasis.same_style_face {
                OBLIQUE_SKEW * 0.75
            } else {
                0.0
            };
        }
    }
}

// font-kit unwraps the CoreText traits. Fallback fonts can lack them.
fn face_properties(font: &FontKitFont) -> Option<Properties> {
    let traits = font.native_font().all_traits();
    let keys = unsafe {
        [
            kCTFontSymbolicTrait,
            kCTFontWidthTrait,
            kCTFontWeightTrait,
            kCTFontSlantTrait,
        ]
    };
    for key in keys {
        traits.find(key)?.downcast::<CFNumber>()?;
    }
    Some(font.properties())
}

fn bold_stroke(size: Pixels) -> CGFloat {
    let size = f32::from(size);
    let t = ((size - 9.0) / 27.0).clamp(0.0, 1.0);
    (size * ((1.0 - t) / 24.0 + t / 32.0)) as CGFloat
}

struct AppleTextSystemState {
    memory_source: MemSource,
    system_source: SystemSource,
    fonts: Vec<Face>,
    font_selections: HashMap<Font, FontId>,
    font_ids_by_postscript_name: HashMap<String, FontId>,
    font_ids_by_font_key: HashMap<FontKey, SmallVec<[FontId; 4]>>,
    variants: HashMap<(FontId, Emphasis), FontId>,
    glyph_variants: HashMap<(FontId, FontId, CGGlyph, char), FontId>,
    sized_fonts: HashMap<(FontId, u32), CTFont>,
}

impl AppleTextSystem {
    /// Create a new AppleTextSystem.
    pub fn new() -> Self {
        Self(RwLock::new(AppleTextSystemState {
            memory_source: MemSource::empty(),
            system_source: SystemSource::new(),
            fonts: Vec::new(),
            font_selections: HashMap::default(),
            font_ids_by_postscript_name: HashMap::default(),
            font_ids_by_font_key: HashMap::default(),
            variants: HashMap::default(),
            glyph_variants: HashMap::default(),
            sized_fonts: HashMap::default(),
        }))
    }
}

impl Default for AppleTextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformTextSystem for AppleTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.0.write().add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        let collection = core_text::font_collection::create_for_all_families();
        // NOTE: We intentionally avoid using `collection.get_descriptors()` here because
        // it has a memory leak bug in core-text v21.0.0. The upstream code uses
        // `wrap_under_get_rule` but `CTFontCollectionCreateMatchingFontDescriptors`
        // follows the Create Rule (caller owns the result), so it should use
        // `wrap_under_create_rule`. We call the function directly with correct memory management.
        unsafe extern "C" {
            fn CTFontCollectionCreateMatchingFontDescriptors(
                collection: CTFontCollectionRef,
            ) -> CFArrayRef;
        }
        let descriptors: Option<CFArray<CTFontDescriptor>> = unsafe {
            let array_ref =
                CTFontCollectionCreateMatchingFontDescriptors(collection.as_concrete_TypeRef());
            if array_ref.is_null() {
                None
            } else {
                Some(CFArray::wrap_under_create_rule(array_ref))
            }
        };
        let Some(descriptors) = descriptors else {
            return names;
        };
        for descriptor in descriptors.into_iter() {
            names.extend(lenient_font_attributes::family_name(&descriptor));
        }
        if let Ok(fonts_in_memory) = self.0.read().memory_source.all_families() {
            names.extend(fonts_in_memory);
        }
        names
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        let lock = self.0.upgradable_read();
        if let Some(font_id) = lock.font_selections.get(font) {
            Ok(*font_id)
        } else {
            let mut lock = RwLockUpgradableReadGuard::upgrade(lock);
            let font_key = FontKey {
                font_family: font.family.clone(),
                font_features: font.features.clone(),
                font_fallbacks: font.fallbacks.clone(),
            };
            let candidates = if let Some(font_ids) = lock.font_ids_by_font_key.get(&font_key) {
                font_ids.as_slice()
            } else {
                let font_ids =
                    lock.load_family(&font.family, &font.features, font.fallbacks.as_ref())?;
                lock.font_ids_by_font_key.insert(font_key.clone(), font_ids);
                lock.font_ids_by_font_key[&font_key].as_ref()
            };

            let candidate_properties = candidates
                .iter()
                .map(|font_id| {
                    lock.fonts[font_id.0]
                        .properties
                        .expect("validated family face")
                })
                .collect::<SmallVec<[_; 4]>>();

            let select = |weight, style| {
                font_kit::matching::find_best_match(
                    &candidate_properties,
                    &Properties {
                        style: fontkit_style(style),
                        weight: fontkit_weight(weight),
                        stretch: Default::default(),
                    },
                )
            };
            let ix = select(font.weight, font.style)?;
            let base = candidates[ix];
            let italic = font.style != FontStyle::Normal;
            let bold = font.weight >= FontWeight::SEMIBOLD;
            // A naturally heavy or slanted face can also be the family's
            // regular choice. Compare one axis at a time for bold italic.
            let unbold = (font.weight >= FontWeight::BOLD)
                .then(|| select(FontWeight::NORMAL, font.style))
                .transpose()?
                .map(|i| candidates[i]);
            let upright = italic
                .then(|| select(font.weight, FontStyle::Normal))
                .transpose()?
                .map(|i| candidates[i]);
            let emphasis = Emphasis {
                weight: if bold {
                    font.weight.0.round().clamp(600., 1000.) as u16
                } else {
                    0
                },
                italic,
                same_weight_face: unbold == Some(base),
                same_style_face: upright == Some(base),
            };
            let font_id = lock.variant(base, emphasis);
            let face = &mut lock.fonts[font_id.0];
            let unbold = unbold.filter(|&id| id != base && face.stroke == 0.);
            let upright = upright.filter(|&id| id != base && face.skew == 0.);
            if !face.emoji && (unbold.is_some() || upright.is_some()) {
                face.compare = Some(Comparison { unbold, upright });
            }
            lock.font_selections.insert(font.clone(), font_id);
            Ok(font_id)
        }
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        font_kit_metrics_to_metrics(self.0.read().fonts[font_id.0].metrics)
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>> {
        Ok(bounds_from_rect(
            self.0.read().fonts[font_id.0]
                .font
                .typographic_bounds(glyph_id.0)?,
        ))
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        self.0.read().advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.0.read().glyph_for_char(font_id, ch)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.read().raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        glyph_id: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.read().rasterize_glyph(glyph_id, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, font_runs: &[FontRun]) -> LineLayout {
        self.0.write().layout_line(text, font_size, font_runs)
    }

    fn recommended_rendering_mode(
        &self,
        _font_id: FontId,
        _font_size: Pixels,
    ) -> TextRenderingMode {
        TextRenderingMode::Grayscale
    }

    #[cfg(target_os = "macos")]
    fn glyph_dilation_for_color(&self, color: Hsla) -> u8 {
        // When font smoothing is enabled, CoreGraphics thickens glyph strokes by an amount that
        // depends on the foreground color's luminance. We replicate the logic used by CoreGraphics
        // to select between the different levels of dilation.
        if !font_smoothing_allowed_by_user() {
            return 0;
        }
        let rgba: Rgba = color.into();
        let luminance = 0.2126 * rgba.r + 0.7152 * rgba.g + 0.0722 * rgba.b;
        let level = ((4.0 * luminance) + 0.5).floor() as i32;
        level.clamp(0, 4) as u8
    }
}

#[cfg(target_os = "macos")]
fn font_smoothing_allowed_by_user() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    *ALLOWED.get_or_init(|| {
        use core_foundation_sys::preferences::{
            CFPreferencesCopyAppValue, kCFPreferencesCurrentApplication,
        };

        let key = CFString::new("AppleFontSmoothing");
        let value_ref = unsafe {
            CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), kCFPreferencesCurrentApplication)
        };
        if value_ref.is_null() {
            return true;
        }
        let value = unsafe { CFType::wrap_under_create_rule(value_ref) };
        let Some(number) = value.downcast_into::<CFNumber>() else {
            return true;
        };
        // Only an explicit value of `0` means that font smoothing is disabled.
        number.to_i64() != Some(0)
    })
}

impl AppleTextSystemState {
    fn add_fonts(&mut self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        let fonts = fonts
            .into_iter()
            .map(|bytes| match bytes {
                Cow::Borrowed(embedded_font) => {
                    let data_provider = unsafe {
                        core_graphics::data_provider::CGDataProvider::from_slice(embedded_font)
                    };
                    let font = core_graphics::font::CGFont::from_data_provider(data_provider)
                        .map_err(|()| anyhow!("Could not load an embedded font."))?;
                    let font = font_kit::loaders::core_text::Font::from_core_graphics_font(font);
                    Ok(Handle::from_native(&font))
                }
                Cow::Owned(bytes) => Ok(Handle::from_memory(Arc::new(bytes), 0)),
            })
            .collect::<Result<Vec<_>>>()?;
        self.memory_source.add_fonts(fonts.into_iter())?;
        Ok(())
    }

    fn load_family(
        &mut self,
        name: &str,
        features: &FontFeatures,
        fallbacks: Option<&FontFallbacks>,
    ) -> Result<SmallVec<[FontId; 4]>> {
        let name = gpui::font_name_with_fallbacks(name, ".AppleSystemUIFont");

        let mut font_ids = SmallVec::new();
        let mut postscript_names_seen = HashSet::default();
        let family = self
            .memory_source
            .select_family_by_name(name)
            .or_else(|_| self.system_source.select_family_by_name(name))?;
        for font in family.fonts() {
            let mut font = font.load()?;

            apply_features_and_fallbacks(&mut font, features, fallbacks)?;
            // This block contains a precautionary fix to guard against loading fonts
            // that might cause panics due to `.unwrap()`s up the chain.
            {
                // We use the 'm' character for text measurements in various spots
                // (e.g., the editor). However, at time of writing some of those usages
                // will panic if the font has no 'm' glyph.
                //
                // Therefore, we check up front that the font has the necessary glyph.
                let has_m_glyph = font.glyph_for_char('m').is_some();

                // HACK: The 'Segoe Fluent Icons' font does not have an 'm' glyph,
                // but we need to be able to load it for rendering Windows icons in
                // the Storybook (on macOS).
                let is_segoe_fluent_icons = font.full_name() == "Segoe Fluent Icons";

                if !has_m_glyph && !is_segoe_fluent_icons {
                    // I spent far too long trying to track down why a font missing the 'm'
                    // character wasn't loading. This log statement will hopefully save
                    // someone else from suffering the same fate.
                    log::warn!(
                        "font '{}' has no 'm' character and was not loaded",
                        font.full_name()
                    );
                    continue;
                }
            }

            let Some(properties) = face_properties(&font) else {
                log::error!(
                    "Failed to read traits for font {:?} (PostScript name {:?})",
                    font.full_name(),
                    font.postscript_name(),
                );
                continue;
            };

            let Some(postscript_name) = font.postscript_name() else {
                log::warn!(
                    "font {:?} in family {:?} has no PostScript name; skipping",
                    font.full_name(),
                    name,
                );
                continue;
            };
            // Dedup is scoped to this single `load_family` call (issue #55472).
            // The same family can be reloaded later under a different `FontKey`
            // (different features/fallbacks); a global check against
            // `font_ids_by_postscript_name` would skip every already-registered
            // font and leave the second call's `font_ids` empty.
            if !postscript_names_seen.insert(postscript_name.clone()) {
                log::warn!(
                    "skipping duplicate font {:?} with PostScript name {:?} \
                     in family {:?}",
                    font.full_name(),
                    postscript_name,
                    name,
                );
                continue;
            }
            font_ids.push(self.register_face(font, postscript_name, Some(properties)));
        }
        Ok(font_ids)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        Ok(size_from_vector2f(
            self.fonts[font_id.0].font.advance(glyph_id.0)?,
        ))
    }

    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId> {
        self.fonts[font_id.0].font.glyph_for_char(ch).map(GlyphId)
    }

    fn id_for_native_font(&mut self, requested_font: CTFont) -> FontId {
        let postscript_name = requested_font.postscript_name();
        if let Some(font_id) = self.font_ids_by_postscript_name.get(&postscript_name) {
            *font_id
        } else {
            let font = FontKitFont::from_core_graphics_font(requested_font.copy_to_CGFont());
            let properties = face_properties(&font);
            self.register_face(font, postscript_name, properties)
        }
    }

    fn register_face(
        &mut self,
        font: FontKitFont,
        name: String,
        properties: Option<Properties>,
    ) -> FontId {
        let base = FontId(self.fonts.len());
        let emoji = matches!(name.as_str(), "AppleColorEmoji" | ".AppleColorEmojiUI");
        self.font_ids_by_postscript_name.insert(name, base);
        self.fonts.push(Face {
            // Some fonts map Han characters to empty, nonzero-advance glyphs.
            // Probe once so normal fonts never need a per-character bounds check.
            check_blank_han: blank_glyph(&font, '一'),
            metrics: font.metrics(),
            font,
            properties,
            emoji,
            base,
            emphasis: Emphasis::default(),
            compare: None,
            stroke: 0.,
            skew: 0.,
        });
        base
    }

    fn variant(&mut self, base: FontId, emphasis: Emphasis) -> FontId {
        if emphasis == Emphasis::default() || self.fonts[base.0].emoji {
            return base;
        }
        *self.variants.entry((base, emphasis)).or_insert_with(|| {
            let mut face = self.fonts[base.0].clone();
            face.apply(emphasis);
            let id = FontId(self.fonts.len());
            self.fonts.push(face);
            id
        })
    }

    fn resolve_emphasis(
        &mut self,
        resolved: FontId,
        requested: FontId,
    ) -> (FontId, Option<Comparison>) {
        let face = &self.fonts[requested.0];
        if face.base == resolved {
            return (requested, face.compare);
        }
        // A medium face used as regular can trigger the same fallback as
        // bold. Avoid shaping a second time for ordinary regular faces.
        let regular = face.compare.and_then(|pair| pair.unbold).filter(|id| {
            self.fonts[id.0]
                .properties
                .is_some_and(|p| p.weight.0 > FontWeight::NORMAL.0)
        });
        let variant = self.variant(resolved, face.emphasis);
        let compare = regular
            .filter(|_| self.fonts[variant.0].stroke == 0.)
            .map(|id| Comparison {
                unbold: Some(id),
                upright: None,
            });
        (variant, compare)
    }

    fn glyph_variant(
        &mut self,
        id: FontId,
        source: FontId,
        glyph: CGGlyph,
        compare: Comparison,
        text: &str,
    ) -> FontId {
        let Some(ch) = text.chars().next() else {
            return id;
        };
        // Ligatures and alternate forms can share a glyph across characters.
        let key = (id, source, glyph, ch);
        if let Some(&cached) = self.glyph_variants.get(&key) {
            return cached;
        }
        let face = &self.fonts[id.0];
        let mut emphasis = face.emphasis;
        if !ch.is_whitespace() && face.font.glyph_for_char(ch) == Some(glyph.into()) {
            let identical = |other: FontId| {
                let peer = &self.fonts[other.0].font;
                if source != id {
                    shares_fallback(peer, &face.font, ch)
                } else {
                    same_outline(&face.font, glyph.into(), peer, ch)
                }
            };
            emphasis.same_weight_face |= compare.unbold.is_some_and(identical);
            emphasis.same_style_face |= compare.upright.is_some_and(identical);
        }
        let variant = if face.emphasis == emphasis {
            id
        } else {
            self.variant(face.base, emphasis)
        };
        if self.glyph_variants.len() >= MAX_GLYPH_VARIANTS {
            self.glyph_variants.clear();
        }
        self.glyph_variants.insert(key, variant);
        variant
    }

    fn sized_font(&mut self, font_id: FontId, font_size: Pixels) -> CTFont {
        let font_id = self.fonts[font_id.0].base;
        let key = (font_id, f32::from(font_size).to_bits());
        if let Some(font) = self.sized_fonts.get(&key) {
            return font.clone();
        }
        if self.sized_fonts.len() >= MAX_SIZED_FONTS {
            self.sized_fonts.clear();
        }
        let font = self.fonts[font_id.0]
            .font
            .native_font()
            .clone_with_font_size(font_size.into());
        self.sized_fonts.insert(key, font.clone());
        font
    }

    fn raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        let face = &self.fonts[params.font_id.0];
        let font = &face.font;
        let scale = Transform2F::from_scale(params.scale_factor);
        let mut bounds: Bounds<DevicePixels> = bounds_from_rect_i(font.raster_bounds(
            params.glyph_id.0,
            params.font_size.into(),
            scale,
            HintingOptions::None,
            font_kit::canvas::RasterizationOptions::GrayscaleAa,
        )?);
        if face.skew != 0.0 && bounds.size.width.0 > 0 && bounds.size.height.0 > 0 {
            let y_bottom = -(bounds.origin.y.0 + bounds.size.height.0) as f32;
            let y_top = -bounds.origin.y.0 as f32;
            let x0 = (bounds.origin.x.0 as f32 + face.skew * y_bottom).floor() as i32;
            let x1 = ((bounds.origin.x.0 + bounds.size.width.0) as f32 + face.skew * y_top).ceil()
                as i32;
            bounds.origin.x = DevicePixels(x0);
            bounds.size.width = DevicePixels((x1 - x0).max(0));
        }

        if face.stroke > 0.0 {
            let radius = bold_stroke(params.font_size)
                * face.stroke as CGFloat
                * params.scale_factor as CGFloat
                / 2.0;
            bounds = bounds.dilate(DevicePixels(radius.ceil() as i32));
        }

        // Expand the bounds by 1 pixel on each side to give CG room for anti-aliasing.
        Ok(bounds.dilate(DevicePixels(1)))
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        glyph_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        if glyph_bounds.size.width.0 == 0 || glyph_bounds.size.height.0 == 0 {
            anyhow::bail!("glyph bounds are empty");
        } else {
            // Add an extra pixel when the subpixel variant isn't zero to make room for anti-aliasing.
            let mut bitmap_size = glyph_bounds.size;
            if params.subpixel_variant.x > 0 {
                bitmap_size.width += DevicePixels(1);
            }
            if params.subpixel_variant.y > 0 {
                bitmap_size.height += DevicePixels(1);
            }
            let bitmap_size = bitmap_size;

            let mut bytes;
            let cx;
            if params.is_emoji {
                bytes = vec![0; bitmap_size.width.0 as usize * 4 * bitmap_size.height.0 as usize];
                cx = CGContext::create_bitmap_context(
                    Some(bytes.as_mut_ptr() as *mut _),
                    bitmap_size.width.0 as usize,
                    bitmap_size.height.0 as usize,
                    8,
                    bitmap_size.width.0 as usize * 4,
                    &CGColorSpace::create_device_rgb(),
                    kCGImageAlphaPremultipliedLast,
                );
            } else {
                bytes = vec![0; bitmap_size.width.0 as usize * bitmap_size.height.0 as usize];
                cx = CGContext::create_bitmap_context(
                    Some(bytes.as_mut_ptr() as *mut _),
                    bitmap_size.width.0 as usize,
                    bitmap_size.height.0 as usize,
                    8,
                    bitmap_size.width.0 as usize,
                    &CGColorSpace::create_device_gray(),
                    kCGImageAlphaOnly,
                );
            }

            // Move the origin to bottom left and account for scaling, this
            // makes drawing text consistent with the font-kit's raster_bounds.
            cx.translate(
                -glyph_bounds.origin.x.0 as CGFloat,
                (glyph_bounds.origin.y.0 + glyph_bounds.size.height.0) as CGFloat,
            );
            cx.scale(
                params.scale_factor as CGFloat,
                params.scale_factor as CGFloat,
            );

            let subpixel_shift = params
                .subpixel_variant
                .map(|v| v as f32 / SUBPIXEL_VARIANTS_X as f32);
            cx.set_text_drawing_mode(CGTextDrawingMode::CGTextFill);
            cx.set_allows_antialiasing(true);
            cx.set_should_antialias(true);
            cx.set_allows_font_subpixel_positioning(true);
            cx.set_should_subpixel_position_fonts(true);
            cx.set_allows_font_subpixel_quantization(false);
            cx.set_should_subpixel_quantize_fonts(false);

            if cfg!(target_os = "macos") && params.dilation > 0 {
                let luminance = params.dilation as f64 * 0.25;
                cx.set_should_smooth_fonts(true);
                cx.set_gray_fill_color(luminance, 1.0);
            } else {
                cx.set_gray_fill_color(0.0, 1.0);
            }
            let face = &self.fonts[params.font_id.0];
            if face.stroke > 0.0 {
                cx.set_text_drawing_mode(CGTextDrawingMode::CGTextFillStroke);
                cx.set_rgb_stroke_color(0.0, 0.0, 0.0, 1.0);
                cx.set_line_width(bold_stroke(params.font_size) * face.stroke as CGFloat);
                cx.set_line_join(CGLineJoin::CGLineJoinRound);
            }
            if face.skew != 0.0 {
                cx.concat_ctm(CGAffineTransform::new(
                    1.0,
                    0.0,
                    face.skew as CGFloat,
                    1.0,
                    0.0,
                    0.0,
                ));
            }
            face.font
                .native_font()
                .clone_with_font_size(f32::from(params.font_size) as CGFloat)
                .draw_glyphs(
                    &[params.glyph_id.0 as CGGlyph],
                    &[CGPoint::new(
                        (subpixel_shift.x / params.scale_factor) as CGFloat,
                        (subpixel_shift.y / params.scale_factor) as CGFloat,
                    )],
                    cx,
                );

            if params.is_emoji {
                // Convert from RGBA with premultiplied alpha to BGRA with straight alpha.
                for pixel in bytes.chunks_exact_mut(4) {
                    swap_rgba_pa_to_bgra(pixel);
                }
            }

            Ok((bitmap_size, bytes))
        }
    }

    fn layout_line(&mut self, text: &str, font_size: Pixels, font_runs: &[FontRun]) -> LineLayout {
        let mut styled: SmallVec<[(isize, isize, FontId); 4]> = SmallVec::new();
        // Construct the attributed string, converting UTF8 ranges to UTF16 ranges.
        let mut string = CFMutableAttributedString::new();
        let mut max_ascent = 0.0f32;
        let mut max_descent = 0.0f32;

        {
            let mut text = text;
            let mut break_ligature = true;
            for run in font_runs {
                let text_run;
                (text_run, text) = text.split_at(run.len);

                let utf16_start = string.char_len(); // insert at end of string
                // note: replace_str may silently ignore codepoints it dislikes (e.g., BOM at start of string)
                string.replace_str(&CFString::new(text_run), CFRange::init(utf16_start, 0));
                let utf16_end = string.char_len();

                let length = utf16_end - utf16_start;
                let cf_range = CFRange::init(utf16_start, length);
                let face = &self.fonts[run.font_id.0];
                if length > 0 && face.emphasis != Emphasis::default() {
                    styled.push((utf16_start, utf16_end, run.font_id));
                }
                let font_metrics = face.metrics;
                let font_scale = f32::from(font_size) / font_metrics.units_per_em as f32;
                max_ascent = max_ascent.max(font_metrics.ascent * font_scale);
                max_descent = max_descent.max(-font_metrics.descent * font_scale);

                let font_size = if break_ligature {
                    px(f32::from(font_size).next_up())
                } else {
                    font_size
                };
                let sized = self.sized_font(run.font_id, font_size);
                unsafe {
                    string.set_attribute(cf_range, kCTFontAttributeName, &sized);
                }
                let face = &self.fonts[run.font_id.0];
                if face.check_blank_han {
                    face.replace_blank_han(&mut string, cf_range, text_run, font_size);
                }
                break_ligature = !break_ligature;
            }
        }
        // Retrieve the glyphs from the shaped line, converting UTF16 offsets to UTF8 offsets.
        let line = CTLine::new_with_attributed_string(string.as_concrete_TypeRef());
        let glyph_runs = line.glyph_runs();
        let mut runs = <Vec<ShapedRun>>::with_capacity(glyph_runs.len() as usize);
        let mut ix_converter = StringIndexConverter::new(text);
        for run in glyph_runs.into_iter() {
            let attributes = run.attributes().unwrap();
            let font = unsafe {
                attributes
                    .get(kCTFontAttributeName)
                    .downcast::<CTFont>()
                    .unwrap()
            };
            let mut font_id = self.id_for_native_font(font);
            let is_emoji = self.fonts[font_id.0].emoji;
            let mut source = font_id;
            let mut compare = None;
            if !styled.is_empty() && !is_emoji {
                let first = run.string_indices().first().copied().unwrap_or(-1);
                let ix = styled.partition_point(|&(_, end, _)| end <= first);
                if let Some(&(start, _, requested)) = styled.get(ix)
                    && start <= first
                {
                    source = requested;
                    (font_id, compare) = self.resolve_emphasis(font_id, requested);
                }
            }

            let mut active = font_id;
            let mut glyphs = match runs.last_mut() {
                Some(previous) if previous.font_id == active => &mut previous.glyphs,
                _ => {
                    runs.push(ShapedRun {
                        font_id: active,
                        glyphs: Vec::with_capacity(run.glyph_count().try_into().unwrap_or(0)),
                    });
                    &mut runs.last_mut().unwrap().glyphs
                }
            };
            for ((&glyph_id, position), &glyph_utf16_ix) in run
                .glyphs()
                .iter()
                .zip(run.positions().iter())
                .zip(run.string_indices().iter())
            {
                let glyph_utf16_ix = usize::try_from(glyph_utf16_ix).unwrap();
                if ix_converter.utf16_ix > glyph_utf16_ix {
                    // We cannot reuse current index converter, as it can only seek forward. Restart the search.
                    ix_converter = StringIndexConverter::new(text);
                }
                ix_converter.advance_to_utf16_ix(glyph_utf16_ix);
                if let Some(pair) = compare {
                    let next = self.glyph_variant(
                        font_id,
                        source,
                        glyph_id,
                        pair,
                        &text[ix_converter.utf8_ix..],
                    );
                    if next != active {
                        active = next;
                        if glyphs.is_empty() {
                            runs.last_mut().unwrap().font_id = active;
                        } else {
                            runs.push(ShapedRun {
                                font_id: active,
                                glyphs: Vec::new(),
                            });
                        }
                        glyphs = &mut runs.last_mut().unwrap().glyphs;
                    }
                }
                glyphs.push(ShapedGlyph {
                    id: GlyphId(glyph_id as u32),
                    position: point(position.x as f32, position.y as f32).map(px),
                    index: ix_converter.utf8_ix,
                    is_emoji,
                });
            }
        }
        let typographic_bounds = line.get_typographic_bounds();
        LineLayout {
            runs,
            font_size,
            width: typographic_bounds.width.into(),
            ascent: max_ascent.into(),
            descent: max_descent.into(),
            len: text.len(),
        }
    }
}

#[derive(Debug, Clone)]
struct StringIndexConverter<'a> {
    text: &'a str,
    /// Index in UTF-8 bytes
    utf8_ix: usize,
    /// Index in UTF-16 code units
    utf16_ix: usize,
}

impl<'a> StringIndexConverter<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            utf8_ix: 0,
            utf16_ix: 0,
        }
    }

    fn advance_to_utf16_ix(&mut self, utf16_target: usize) {
        for (ix, c) in self.text[self.utf8_ix..].char_indices() {
            if self.utf16_ix >= utf16_target {
                self.utf8_ix += ix;
                return;
            }
            self.utf16_ix += c.len_utf16();
        }
        self.utf8_ix = self.text.len();
    }
}

fn font_kit_metrics_to_metrics(metrics: Metrics) -> FontMetrics {
    FontMetrics {
        units_per_em: metrics.units_per_em,
        ascent: metrics.ascent,
        descent: metrics.descent,
        line_gap: metrics.line_gap,
        underline_position: metrics.underline_position,
        underline_thickness: metrics.underline_thickness,
        cap_height: metrics.cap_height,
        x_height: metrics.x_height,
        bounding_box: bounds_from_rect(metrics.bounding_box),
    }
}

fn bounds_from_rect(rect: RectF) -> Bounds<f32> {
    Bounds {
        origin: point(rect.origin_x(), rect.origin_y()),
        size: size(rect.width(), rect.height()),
    }
}

fn bounds_from_rect_i(rect: RectI) -> Bounds<DevicePixels> {
    Bounds {
        origin: point(DevicePixels(rect.origin_x()), DevicePixels(rect.origin_y())),
        size: size(DevicePixels(rect.width()), DevicePixels(rect.height())),
    }
}

// impl From<Vector2I> for Size<DevicePixels> {
//     fn from(value: Vector2I) -> Self {
//         size(value.x().into(), value.y().into())
//     }
// }

// impl From<RectI> for Bounds<i32> {
//     fn from(rect: RectI) -> Self {
//         Bounds {
//             origin: point(rect.origin_x(), rect.origin_y()),
//             size: size(rect.width(), rect.height()),
//         }
//     }
// }

// impl From<Point<u32>> for Vector2I {
//     fn from(size: Point<u32>) -> Self {
//         Vector2I::new(size.x as i32, size.y as i32)
//     }
// }

fn size_from_vector2f(vec: Vector2F) -> Size<f32> {
    size(vec.x(), vec.y())
}

fn fontkit_weight(value: FontWeight) -> FontkitWeight {
    FontkitWeight(value.0)
}

fn fontkit_style(style: FontStyle) -> FontkitStyle {
    match style {
        FontStyle::Normal => FontkitStyle::Normal,
        FontStyle::Italic => FontkitStyle::Italic,
        FontStyle::Oblique => FontkitStyle::Oblique,
    }
}

// Some fonts may have no attributes despite `core_text` requiring them (and panicking).
// This is the same version as `core_text` has without `expect` calls.
mod lenient_font_attributes {
    use core_foundation::{
        base::{CFRetain, CFType, TCFType},
        string::{CFString, CFStringRef},
    };
    use core_text::font_descriptor::{
        CTFontDescriptor, CTFontDescriptorCopyAttribute, kCTFontFamilyNameAttribute,
    };

    pub fn family_name(descriptor: &CTFontDescriptor) -> Option<String> {
        unsafe { get_string_attribute(descriptor, kCTFontFamilyNameAttribute) }
    }

    fn get_string_attribute(
        descriptor: &CTFontDescriptor,
        attribute: CFStringRef,
    ) -> Option<String> {
        unsafe {
            let value = CTFontDescriptorCopyAttribute(descriptor.as_concrete_TypeRef(), attribute);
            if value.is_null() {
                return None;
            }

            let value = CFType::wrap_under_create_rule(value);
            assert!(value.instance_of::<CFString>());
            let s = wrap_under_get_rule(value.as_CFTypeRef() as CFStringRef);
            Some(s.to_string())
        }
    }

    unsafe fn wrap_under_get_rule(reference: CFStringRef) -> CFString {
        unsafe {
            assert!(!reference.is_null(), "Attempted to create a NULL object.");
            let reference = CFRetain(reference as *const ::std::os::raw::c_void) as CFStringRef;
            TCFType::wrap_under_create_rule(reference)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::AppleTextSystem;
    use gpui::{FontFallbacks, FontFeatures, FontRun, GlyphId, PlatformTextSystem, font, px};
    use std::sync::Arc;

    #[test]
    fn test_reload_family_with_features_and_fallbacks() {
        let fonts = AppleTextSystem::new();
        let mut font = font("Helvetica");
        let original_id = fonts.font_id(&font).unwrap();
        font.features = FontFeatures::disable_ligatures();
        font.fallbacks = Some(FontFallbacks(Arc::new(vec!["Times".into()])));
        let configured_id = fonts.font_id(&font).unwrap();
        assert_ne!(original_id, configured_id);
        assert_eq!(fonts.font_id(&font).unwrap(), configured_id);
        assert!(fonts.glyph_for_char(configured_id, 'm').is_some());
        let layout = fonts.layout_line(
            "office",
            px(16.),
            &[FontRun {
                font_id: configured_id,
                len: 6,
            }],
        );
        assert_eq!(layout.len, 6);
        assert!(!layout.runs.is_empty());
    }

    #[test]
    fn test_layout_line_bom_char() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();
        let line = "\u{feff}";
        let mut style = FontRun {
            font_id,
            len: line.len(),
        };

        let layout = fonts.layout_line(line, px(16.), &[style]);
        assert_eq!(layout.len, line.len());
        assert!(layout.runs.is_empty());

        let line = "a\u{feff}b";
        style.len = line.len();
        let layout = fonts.layout_line(line, px(16.), &[style]);
        assert_eq!(layout.len, line.len());
        assert_eq!(layout.runs.len(), 1);
        assert_eq!(layout.runs[0].glyphs.len(), 2);
        assert_eq!(layout.runs[0].glyphs[0].id, GlyphId(68u32)); // a
        // There's no glyph for \u{feff}
        assert_eq!(layout.runs[0].glyphs[1].id, GlyphId(69u32)); // b

        let line = "\u{feff}ab";
        let font_runs = &[
            FontRun {
                len: "\u{feff}".len(),
                font_id,
            },
            FontRun {
                len: "ab".len(),
                font_id,
            },
        ];
        let layout = fonts.layout_line(line, px(16.), font_runs);
        assert_eq!(layout.len, line.len());
        assert_eq!(layout.runs.len(), 1);
        assert_eq!(layout.runs[0].glyphs.len(), 2);
        // There's no glyph for \u{feff}
        assert_eq!(layout.runs[0].glyphs[0].id, GlyphId(68u32)); // a
        assert_eq!(layout.runs[0].glyphs[1].id, GlyphId(69u32)); // b
    }

    #[test]
    fn test_layout_line_zwnj_insertion() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();

        let text = "hello world";
        let font_runs = &[
            FontRun { font_id, len: 5 }, // "hello"
            FontRun { font_id, len: 6 }, // " world"
        ];

        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, text.len());

        for run in &layout.runs {
            for glyph in &run.glyphs {
                assert!(
                    glyph.index < text.len(),
                    "Glyph index {} is out of bounds for text length {}",
                    glyph.index,
                    text.len()
                );
            }
        }

        // Test with different font runs - should not insert ZWNJ
        let font_id2 = fonts.font_id(&font("Times")).unwrap_or(font_id);
        let font_runs_different = &[
            FontRun { font_id, len: 5 }, // "hello"
            // " world"
            FontRun {
                font_id: font_id2,
                len: 6,
            },
        ];

        let layout2 = fonts.layout_line(text, px(16.), font_runs_different);
        assert_eq!(layout2.len, text.len());

        for run in &layout2.runs {
            for glyph in &run.glyphs {
                assert!(
                    glyph.index < text.len(),
                    "Glyph index {} is out of bounds for text length {}",
                    glyph.index,
                    text.len()
                );
            }
        }
    }

    #[test]
    fn test_layout_line_zwnj_edge_cases() {
        let fonts = AppleTextSystem::new();
        let font_id = fonts.font_id(&font("Helvetica")).unwrap();

        let text = "hello";
        let font_runs = &[FontRun { font_id, len: 5 }];
        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, text.len());

        let text = "abc";
        let font_runs = &[
            FontRun { font_id, len: 1 }, // "a"
            FontRun { font_id, len: 1 }, // "b"
            FontRun { font_id, len: 1 }, // "c"
        ];
        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, text.len());

        for run in &layout.runs {
            for glyph in &run.glyphs {
                assert!(
                    glyph.index < text.len(),
                    "Glyph index {} is out of bounds for text length {}",
                    glyph.index,
                    text.len()
                );
            }
        }

        // Test with empty text
        let text = "";
        let font_runs = &[];
        let layout = fonts.layout_line(text, px(16.), font_runs);
        assert_eq!(layout.len, 0);
        assert!(layout.runs.is_empty());
    }

    #[test]
    fn test_sized_font_cache_preserves_shaping_and_context_fallbacks() {
        use gpui::FontWeight;

        let fonts = AppleTextSystem::new();
        let regular = fonts.font_id(&font("Charter")).unwrap();
        let mut bold_font = font("Charter");
        bold_font.weight = FontWeight::BOLD;
        let bold = fonts.font_id(&bold_font).unwrap();

        let line = "Moonlit 预览中文与 English 混排，标点：逗号、句号。";
        for font_id in [regular, bold] {
            let runs = &[FontRun {
                font_id,
                len: line.len(),
            }];
            let cold = fonts.layout_line(line, px(17.), runs);
            let warm = fonts.layout_line(line, px(17.), runs);

            assert_eq!(cold.runs.len(), warm.runs.len());
            assert_eq!(cold.width, warm.width);
            for (a, b) in cold.runs.iter().zip(&warm.runs) {
                assert_eq!(a.font_id, b.font_id);
                assert_eq!(a.glyphs.len(), b.glyphs.len());
                for (ga, gb) in a.glyphs.iter().zip(&b.glyphs) {
                    assert_eq!(ga.id, gb.id);
                    assert_eq!(ga.index, gb.index);
                    assert_eq!(ga.position, gb.position);
                }
            }
        }
        assert!(!fonts.0.read().sized_fonts.is_empty());

        let fresh = AppleTextSystem::new();
        let fresh_charter = fresh.font_id(&font("Charter")).unwrap();
        for sample in ["가。", "か\u{3099}", "\u{feff}中😀"] {
            let cached = fonts.layout_line(
                sample,
                px(17.),
                &[FontRun {
                    font_id: regular,
                    len: sample.len(),
                }],
            );
            let baseline = fresh.layout_line(
                sample,
                px(17.),
                &[FontRun {
                    font_id: fresh_charter,
                    len: sample.len(),
                }],
            );
            assert_eq!(cached.width, baseline.width);
            assert_eq!(cached.runs.len(), baseline.runs.len());
            for (a, b) in cached.runs.iter().zip(&baseline.runs) {
                assert_eq!(a.glyphs.len(), b.glyphs.len());
                for (ga, gb) in a.glyphs.iter().zip(&b.glyphs) {
                    assert_eq!(ga.id, gb.id);
                    assert_eq!(ga.position, gb.position);
                }
            }
        }
    }

    #[test]
    fn test_synthetic_italic_slants_cjk_and_skips_emoji() {
        use gpui::{FontStyle, RenderGlyphParams, point};

        let fonts = AppleTextSystem::new();
        let pingfang_upright = fonts.font_id(&font("PingFang SC")).unwrap();
        let mut pingfang_italic_font = font("PingFang SC");
        pingfang_italic_font.style = FontStyle::Italic;
        let pingfang_italic = fonts.font_id(&pingfang_italic_font).unwrap();
        assert_ne!(pingfang_upright, pingfang_italic);
        assert!(fonts.0.read().fonts[pingfang_italic.0].skew != 0.0);

        let mut charter_italic_font = font("Charter");
        charter_italic_font.style = FontStyle::Italic;
        let charter_italic = fonts.font_id(&charter_italic_font).unwrap();
        let mixed = "永😀";
        let layout = fonts.layout_line(
            mixed,
            px(32.),
            &[FontRun {
                font_id: charter_italic,
                len: mixed.len(),
            }],
        );
        let cjk_run = layout
            .runs
            .iter()
            .find(|run| run.glyphs.iter().any(|g| g.index == 0))
            .expect("CJK glyph run");
        assert!(fonts.0.read().fonts[cjk_run.font_id.0].skew != 0.0);

        let emoji_offset = '永'.len_utf8();
        let emoji_run = layout
            .runs
            .iter()
            .find(|run| run.glyphs.iter().any(|g| g.index == emoji_offset))
            .expect("emoji glyph run");
        assert!(fonts.0.read().fonts[emoji_run.font_id.0].skew == 0.0);

        let glyph_id = fonts.glyph_for_char(pingfang_upright, '永').unwrap();
        let slant_delta = |font_id| {
            let params = RenderGlyphParams {
                font_id,
                glyph_id,
                font_size: px(32.),
                subpixel_variant: point(0, 0),
                scale_factor: 2.0,
                is_emoji: false,
                subpixel_rendering: false,
                dilation: 0,
            };
            let bounds = fonts.glyph_raster_bounds(&params).unwrap();
            let (size, pixels) = fonts.rasterize_glyph(&params, bounds).unwrap();
            let w = size.width.0 as usize;
            let h = size.height.0 as usize;
            let band_mean_x = |rows: std::ops::Range<usize>| {
                let mut sum_x = 0.0f64;
                let mut sum_w = 0.0f64;
                for y in rows {
                    for x in 0..w {
                        let ink = pixels[y * w + x] as f64;
                        sum_x += (bounds.origin.x.0 as f64 + x as f64) * ink;
                        sum_w += ink;
                    }
                }
                sum_x / sum_w
            };
            let third = (h / 3).max(1);
            band_mean_x(0..third) - band_mean_x(h - third..h)
        };
        let upright_delta = slant_delta(pingfang_upright);
        let oblique_delta = slant_delta(pingfang_italic);
        assert!(
            oblique_delta - upright_delta > 3.0,
            "expected synthetic italic top ink to shift right (upright={upright_delta:.2}, oblique={oblique_delta:.2})"
        );
    }
}
