use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::sync::Arc;

use image::{GenericImageView as _, ImageDecoder as _};
use quiet_board::board::bounds::get_containing_frame;
use resvg::usvg;

use super::{Drawing, MAX_IMAGE_PIXELS, Rect, SvgExportOpts, array_to_map, fonts};

const MISSING_IMAGE: &str = "An image in the drawing is missing or unreadable.";

impl Drawing {
    pub fn export_tree(&self) -> Result<usvg::Tree, String> {
        let mut options = fonts::svg_options();
        let mut assets = HashMap::new();
        let mut hidden = HashSet::new();
        let mut images = 0;
        let map = array_to_map(&self.elements);
        for element in self.elements.iter().filter(|e| !e.is_deleted) {
            if element.opacity <= 0.
                || get_containing_frame(element, &map).is_some_and(|f| f.opacity <= 0.)
            {
                hidden.insert(element.id.as_str());
                continue;
            }
            let Some(image) = element.image() else {
                continue;
            };
            let id = image.file_id.as_ref().ok_or(MISSING_IMAGE)?;
            let asset = match assets.entry(id.clone()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let file = self
                        .files
                        .get(id)
                        .filter(|f| f.id == *id)
                        .ok_or(MISSING_IMAGE)?;
                    let url = file.data_url.as_deref().ok_or(MISSING_IMAGE)?;
                    entry.insert(decode_image(url, &options)?)
                }
            };
            if asset.is_none() {
                hidden.insert(element.id.as_str());
            } else {
                images += 1;
            }
        }

        let mut scene = self.clone();
        if !hidden.is_empty() {
            scene.replace(
                self.elements
                    .iter()
                    .filter(|e| !hidden.contains(e.id.as_str()))
                    .cloned()
                    .collect(),
            );
        }
        if scene.is_empty() {
            return Err("This drawing has no visible elements.".into());
        }

        // EXTERNAL(svg): Resolve only prevalidated scene assets, including repeated and cropped copies.
        options.image_href_resolver.resolve_string =
            Box::new(move |href, _| assets.get(href.strip_prefix("asset:")?)?.clone());
        let render = |area: Rect| {
            if !area.into_iter().all(f64::is_finite) || area[2] <= area[0] || area[3] <= area[1] {
                return Err("The drawing has invalid dimensions.".to_string());
            }
            let svg = scene.svg(
                area,
                SvgExportOpts {
                    inline_fonts: false,
                    image_href: Some(&|file| Some(format!("asset:{}", file.id))),
                    ..Default::default()
                },
            );
            usvg::Tree::from_str(&svg, &options).map_err(|e| e.to_string())
        };
        let area = scene.extent();
        let tree = render(area)?;
        let mut overflow = [0.; 4];
        if inspect(tree.root(), tree.size(), &mut overflow) < images {
            return Err(MISSING_IMAGE.into());
        }
        if overflow == [0.; 4] {
            return Ok(tree);
        }
        let [x, y, r, b] = area;
        let [left, top, right, bottom] = overflow;
        render([x - left, y - top, r + right, b + bottom])
    }
}

// EXTERNAL(svg): usvg accepts truncated raster headers. Validate each unique image before embedding it.
fn decode_image(
    url: &str,
    options: &usvg::Options,
) -> Result<Option<usvg::ImageKind>, &'static str> {
    let url = data_url::DataUrl::process(url).map_err(|_| MISSING_IMAGE)?;
    let (data, _) = url.decode_to_vec().map_err(|_| MISSING_IMAGE)?;
    let resolve = usvg::ImageHrefResolver::default_data_resolver();
    if let Ok(format) = image::guess_format(&data) {
        let decoder = image::ImageReader::with_format(std::io::Cursor::new(&data), format)
            .into_decoder()
            .map_err(|_| MISSING_IMAGE)?;
        let (w, h) = decoder.dimensions();
        if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
            return Err(MISSING_IMAGE);
        }
        let image = image::DynamicImage::from_decoder(decoder).map_err(|_| MISSING_IMAGE)?;
        if image.has_alpha() && image.pixels().all(|(_, _, pixel)| pixel[3] == 0) {
            return Ok(None);
        }
        return resolve(format.to_mime_type(), Arc::new(data), options)
            .map(Some)
            .ok_or(MISSING_IMAGE);
    }
    let Some(usvg::ImageKind::SVG(tree)) = resolve("image/svg+xml", Arc::new(data), options) else {
        return Err(MISSING_IMAGE);
    };
    let pixels = super::render_svg_image(&tree)?;
    let visible = pixels.pixels().iter().any(|p| p.alpha() > 0);
    Ok(visible.then_some(usvg::ImageKind::SVG(tree)))
}

// EXTERNAL(svg): Font substitution can push glyphs past the saved bounds. Include stroke outlines but keep frame clips and image crops.
fn inspect(group: &usvg::Group, size: usvg::Size, overflow: &mut Rect) -> usize {
    let mut images = 0;
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => {
                if g.clip_path().is_some() {
                    images += inspect(g, size, &mut [0.; 4]);
                } else {
                    images += inspect(g, size, overflow);
                }
            }
            usvg::Node::Image(_) => images += 1,
            usvg::Node::Text(_) | usvg::Node::Path(_) => {
                let bounds = node.abs_stroke_bounding_box();
                let exceeds = [
                    -bounds.left(),
                    -bounds.top(),
                    bounds.right() - size.width(),
                    bounds.bottom() - size.height(),
                ];
                for (pad, amount) in overflow.iter_mut().zip(exceeds) {
                    if amount > 0. {
                        *pad = pad.max(amount as f64 + 12.);
                    }
                }
            }
        }
    }
    images
}
