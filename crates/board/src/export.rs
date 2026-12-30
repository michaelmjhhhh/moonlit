use std::collections::{BTreeMap, HashMap, HashSet, hash_map::Entry};
use std::io::Cursor;
use std::sync::Arc;

use image::{
    DynamicImage, GenericImageView as _, ImageDecoder as _, ImageFormat, metadata::Orientation,
};
use quiet_board::board::{
    bounds::{get_containing_frame, get_element_bounds, is_frame_clippable},
    color::color_or_black,
    consts::FrameStyle,
    types::{Element, FileData, ImageCrop},
    utils::{get_corner_radius, is_invisibly_small_element},
};
use resvg::usvg;

use super::{Drawing, MAX_IMAGE_PIXELS, Rect, SvgExportOpts, array_to_map, export_padding, fonts};

const MISSING_IMAGE: &str = "An image in the drawing is missing or unreadable.";

pub struct VectorImage {
    pub mime: &'static str,
    pub bytes: Arc<Vec<u8>>,
}

impl From<usvg::ImageKind> for VectorImage {
    fn from(kind: usvg::ImageKind) -> Self {
        let (mime, bytes) = match kind {
            usvg::ImageKind::PNG(bytes) => ("image/png", bytes),
            usvg::ImageKind::JPEG(bytes) => ("image/jpeg", bytes),
            usvg::ImageKind::GIF(bytes) => ("image/gif", bytes),
            usvg::ImageKind::WEBP(bytes) => ("image/webp", bytes),
            usvg::ImageKind::SVG(tree) => (
                "image/svg+xml",
                Arc::new(tree.to_string(&Default::default()).into_bytes()),
            ),
        };
        Self { mime, bytes }
    }
}

impl Drawing {
    pub fn export_tree(&self) -> Result<usvg::Tree, String> {
        self.build_export_tree(None)
    }

    // EXTERNAL(svg): usvg expands symbol instances. Lay out unit images and let the SVG writer attach the shared payloads once.
    pub fn export_vector(&self) -> Result<(usvg::Tree, Vec<VectorImage>), String> {
        let mut images = Vec::new();
        let tree = self.build_export_tree(Some(&mut images))?;
        Ok((tree, images))
    }

    fn build_export_tree(
        &self,
        mut output: Option<&mut Vec<VectorImage>>,
    ) -> Result<usvg::Tree, String> {
        let mut options = fonts::svg_options();
        let mut scene = self.clone();
        let mut assets = Vec::new();
        let mut files = BTreeMap::new();
        let mut placements = BTreeMap::<&str, Vec<usize>>::new();
        // EXTERNAL(svg): A partially specified crop restores as no crop. Never embed the full image in that case.
        let malformed_crops: HashSet<_> = self.source.raw["elements"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["type"] == "image" && r["isDeleted"] != true && !r["crop"].is_null())
            .filter(|r| {
                ["x", "y", "width", "height", "naturalWidth", "naturalHeight"]
                    .iter()
                    .any(|k| !r["crop"][*k].is_number())
            })
            .filter_map(|r| {
                let element = (!self.readonly()).then(|| r["id"].as_str()).flatten();
                Some((r["fileId"].as_str()?, element))
            })
            .collect();
        let map = array_to_map(&self.elements);
        let clipped = |element: &Element| {
            get_containing_frame(element, &map)
                .filter(|f| !f.is_deleted && f.is_frame_like() && is_frame_clippable(element, &map))
        };
        let elements = Arc::make_mut(&mut scene.elements);
        for (index, element) in elements
            .iter_mut()
            .enumerate()
            .filter(|(_, e)| !e.is_deleted)
        {
            if element.opacity <= 0.
                || is_invisibly_small_element(element)
                || get_containing_frame(element, &map)
                    .is_some_and(|f| !f.is_deleted && f.opacity <= 0.)
                || (!paints(element) && !element.has_bound_text())
            {
                element.is_deleted = true;
                continue;
            }
            if let Some(image) = self.elements[index].image() {
                if let Some(frame) = clipped(element) {
                    let [x, y, r, b] = self.bounds[index];
                    let [fx, fy, fr, fb] = get_element_bounds(frame, &map, false);
                    if x >= fr || r <= fx || y >= fb || b <= fy {
                        element.is_deleted = true;
                        continue;
                    }
                }
                let id = image.file_id.as_deref().ok_or(MISSING_IMAGE)?;
                if image.crop.is_none()
                    && (malformed_crops.contains(&(id, Some(element.id.as_str())))
                        || malformed_crops.contains(&(id, None)))
                {
                    return Err("An image in the drawing has an incomplete crop.".into());
                }
                placements.entry(id).or_default().push(index);
            }
        }

        // EXTERNAL(svg): One file may have several crops. Decode once, then give each visible crop a distinct SVG-safe id.
        let mut budget = 64usize * 1024 * 1024;
        let mut register = |kind| -> Result<String, &'static str> {
            let key = files.len().to_string();
            if let Some(output) = &mut output {
                let image = VectorImage::from(kind);
                budget = budget
                    .checked_sub(image.bytes.len())
                    .ok_or("This drawing contains too much image data to export.")?;
                output.push(image);
            } else {
                assets.push(kind);
            }
            files.insert(key.clone(), export_file(key.clone()));
            Ok(key)
        };
        let mut images = 0;
        for (id, indices) in placements {
            let file = self
                .files
                .get(id)
                .filter(|f| f.id == id)
                .ok_or(MISSING_IMAGE)?;
            let asset = Asset::decode(file.data_url.as_deref().ok_or(MISSING_IMAGE)?, &options)?;
            let mut variants = HashMap::new();
            for index in indices {
                let source = &self.elements[index];
                let frame = clipped(source);
                let radius = get_corner_radius(source.width.min(source.height), source);
                let element = &mut elements[index];
                let image = element.image_mut().ok_or(MISSING_IMAGE)?;
                let crop = image.crop.take().map(|c| asset.crop_rect(c)).transpose()?;
                // EXTERNAL(svg): Identical local clip geometry cuts out the same pixels, even when a frame is moved.
                let mask = (radius > 0. || frame.is_some()).then(|| {
                    let [sx, sy] = image.scale;
                    let local = [source.width, source.height, sx, sy, radius].map(f64::to_bits);
                    let clip = frame.map(|f| {
                        [
                            source.x - f.x,
                            source.y - f.y,
                            f.width,
                            f.height,
                            f.angle,
                            source.angle,
                        ]
                        .map(f64::to_bits)
                    });
                    (local, clip)
                });
                let key = match variants.entry((crop, mask)) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let variant = asset
                            .visible_image(crop, source, frame, radius)?
                            .map(&mut register)
                            .transpose()?;
                        entry.insert(variant)
                    }
                };
                image.file_id = key.clone();
                element.is_deleted = key.is_none();
                images += usize::from(!element.is_deleted);
            }
        }
        scene.files = Arc::new(files);
        if scene.is_empty() {
            return Err("This drawing has no visible elements.".into());
        }

        let unit = if output.is_some() && !scene.files.is_empty() {
            let tree = usvg::Tree::from_str(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#,
                &options,
            )
            .map_err(|e| e.to_string())?;
            Some(usvg::ImageKind::SVG(tree))
        } else {
            None
        };
        options.image_href_resolver.resolve_string = Box::new(move |href, _| {
            let index = href.strip_prefix("asset:")?.parse::<usize>().ok()?;
            unit.as_ref().or_else(|| assets.get(index)).cloned()
        });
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
        let area =
            scene.padded_bounds(|e| (paints(e) && clipped(e).is_none()).then(|| export_padding(e)));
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

fn paints(element: &Element) -> bool {
    if let Some(text) = element.text() {
        return !text.text.trim().is_empty()
            && !color_or_black(&element.stroke_color).is_transparent();
    }
    element.is_image()
        || element.is_frame_like()
        || element.is_iframe_like()
        || element.is_sticky_note()
        || !color_or_black(&element.stroke_color).is_transparent()
        || (!element.is_arrow() && !color_or_black(&element.background_color).is_transparent())
}

fn export_file(id: String) -> FileData {
    FileData {
        id,
        mime_type: String::new(),
        data_url: None,
        path: None,
        created: 0,
        last_retrieved: None,
        version: None,
        extra: Default::default(),
    }
}

struct Asset {
    pixels: DynamicImage,
    original: Option<usvg::ImageKind>,
}

impl Asset {
    fn decode(url: &str, options: &usvg::Options) -> Result<Self, &'static str> {
        let url = data_url::DataUrl::process(url).map_err(|_| MISSING_IMAGE)?;
        let (data, _) = url.decode_to_vec().map_err(|_| MISSING_IMAGE)?;
        let resolve = usvg::ImageHrefResolver::default_data_resolver();
        let Ok(format) = image::guess_format(&data) else {
            let Some(usvg::ImageKind::SVG(tree)) =
                resolve("image/svg+xml", Arc::new(data), options)
            else {
                return Err(MISSING_IMAGE);
            };
            let pixmap = super::render_svg_image(&tree)?;
            let pixels = image::RgbaImage::from_fn(pixmap.width(), pixmap.height(), |x, y| {
                let color = pixmap.pixel(x, y).unwrap().demultiply();
                image::Rgba([color.red(), color.green(), color.blue(), color.alpha()])
            });
            return Ok(Self {
                pixels: pixels.into(),
                original: Some(usvg::ImageKind::SVG(tree)),
            });
        };
        let mut decoder = image::ImageReader::with_format(Cursor::new(&data), format)
            .into_decoder()
            .map_err(|_| MISSING_IMAGE)?;
        let (w, h) = decoder.dimensions();
        if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
            return Err(MISSING_IMAGE);
        }
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let mut pixels = DynamicImage::from_decoder(decoder).map_err(|_| MISSING_IMAGE)?;
        pixels.apply_orientation(orientation);
        let original = if orientation == Orientation::NoTransforms
            && matches!(
                format,
                ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif
            ) {
            resolve(format.to_mime_type(), Arc::new(data), options)
        } else {
            None
        };
        Ok(Self { pixels, original })
    }

    fn crop_rect(&self, crop: ImageCrop) -> Result<[u32; 4], &'static str> {
        let axis = |start: f64, length: f64, natural: f64, actual: u32| {
            if natural <= 0. || start < 0. || length <= 0. || start + length > natural + 0.001 {
                return Err(MISSING_IMAGE);
            }
            let pixel = |v: f64| (v / natural * f64::from(actual)).round() as u32;
            let first = pixel(start);
            let end = pixel(start + length).min(actual);
            (first < end)
                .then(|| (first, end - first))
                .ok_or(MISSING_IMAGE)
        };
        let (x, w) = axis(crop.x, crop.width, crop.natural_width, self.pixels.width())?;
        let (y, h) = axis(
            crop.y,
            crop.height,
            crop.natural_height,
            self.pixels.height(),
        )?;
        Ok([x, y, w, h])
    }

    // EXTERNAL(svg): A mask hides pixels visually but still embeds the entire source image in HTML and PDF.
    fn visible_image(
        &self,
        crop: Option<[u32; 4]>,
        element: &Element,
        frame: Option<&Element>,
        radius: f64,
    ) -> Result<Option<usvg::ImageKind>, &'static str> {
        let cropped = crop.map(|[x, y, w, h]| self.pixels.crop_imm(x, y, w, h));
        let mut pixels = cropped.as_ref().unwrap_or(&self.pixels);
        let masked;
        let clipped = frame.is_some() || radius > 0.;
        if clipped {
            let mut rgba = pixels.to_rgba8();
            mask_image(&mut rgba, element, frame, radius)?;
            masked = DynamicImage::ImageRgba8(rgba);
            pixels = &masked;
        }
        if pixels.has_alpha() && pixels.pixels().all(|(_, _, pixel)| pixel[3] == 0) {
            return Ok(None);
        }
        if crop.is_none()
            && !clipped
            && let Some(original) = &self.original
        {
            return Ok(Some(original.clone()));
        }
        let mut png = Cursor::new(Vec::new());
        pixels
            .write_to(&mut png, ImageFormat::Png)
            .map_err(|_| MISSING_IMAGE)?;
        Ok(Some(usvg::ImageKind::PNG(Arc::new(png.into_inner()))))
    }
}

// EXTERNAL(svg): Mirror the image around its center, then project its pixels into the rotated frame's coordinates.
fn mask_image(
    pixels: &mut image::RgbaImage,
    element: &Element,
    frame: Option<&Element>,
    radius: f64,
) -> Result<(), &'static str> {
    let [flip_x, flip_y] = element.image().ok_or(MISSING_IMAGE)?.scale;
    let (w, h) = (element.width, element.height);
    let (sx, sy) = (
        w.round() / f64::from(pixels.width()),
        h.round() / f64::from(pixels.height()),
    );
    let frame_clip = frame.map(|frame| {
        let dx = element.x - frame.x + (w - frame.width) / 2.;
        let dy = element.y - frame.y + (h - frame.height) / 2.;
        let (s, c) = frame.angle.sin_cos();
        let (cx, cy) = (c * dx + s * dy, c * dy - s * dx);
        let (s, c) = (element.angle - frame.angle).sin_cos();
        move |x: f64, y: f64| {
            inside(
                frame,
                cx + c * x - s * y,
                cy + s * x + c * y,
                FrameStyle::RADIUS,
            )
        }
    });
    for (col, row, pixel) in pixels.enumerate_pixels_mut() {
        let x = ((f64::from(col) + 0.5) * sx - w / 2.) * flip_x;
        let y = ((f64::from(row) + 0.5) * sy - h / 2.) * flip_y;
        if pixel[3] == 0
            || !inside(element, x, y, radius)
            || frame_clip
                .as_ref()
                .is_some_and(|inside_frame| !inside_frame(x, y))
        {
            *pixel = image::Rgba([0; 4]);
        }
    }
    Ok(())
}

fn inside(element: &Element, x: f64, y: f64, radius: f64) -> bool {
    let (dx, dy) = (
        element.width * 0.5 - x.abs(),
        element.height * 0.5 - y.abs(),
    );
    if dx < 0. || dy < 0. {
        return false;
    }
    let (rx, ry) = (
        radius.min(element.width * 0.5),
        radius.min(element.height * 0.5),
    );
    dx >= rx || dy >= ry || (1. - dx / rx).powi(2) + (1. - dy / ry).powi(2) <= 1.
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
