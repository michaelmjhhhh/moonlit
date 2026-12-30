use std::io::Read as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use image::ImageDecoder as _;

const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) struct LocalImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub width_px: u32,
    pub height_px: u32,
}

pub(crate) fn is_remote(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

pub(crate) fn load(url: &str, base_dir: Option<&Path>) -> Option<LocalImage> {
    let path = resolve_path(url, base_dir)?;
    let bytes = read_local(&path)?;
    let format = image::guess_format(&bytes).ok()?;
    let mime = match format {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Gif => "image/gif",
        image::ImageFormat::WebP => "image/webp",
        _ => return None,
    };
    let (width_px, height_px) =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
            .into_dimensions()
            .ok()
            .filter(|(width, height)| *width > 0 && *height > 0)?;
    Some(LocalImage {
        bytes,
        mime,
        width_px,
        height_px,
    })
}

pub(crate) fn mermaid_image(url: &str, base_dir: Option<&Path>) -> Option<String> {
    let base64 = base64::engine::general_purpose::STANDARD;
    let bytes = if url.starts_with("data:image/") {
        let (_, data) = url.split_once(";base64,")?;
        base64.decode(data.trim()).ok()?
    } else {
        let dir = base_dir?.join(".").canonicalize().ok()?;
        let path = resolve_path(url, Some(&dir))?.canonicalize().ok()?;
        if !path.starts_with(&dir) {
            return None;
        }
        read_local(&path)?
    };
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > 32_000_000 {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64.encode(png.into_inner())
    ))
}

pub(crate) fn read_local(path: &Path) -> Option<Vec<u8>> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(path)
        .ok()?
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= MAX_IMAGE_BYTES).then_some(bytes)
}

impl LocalImage {
    pub(crate) fn into_png(self) -> Option<(Vec<u8>, u32, u32)> {
        let (width_px, height_px) = (self.width_px, self.height_px);
        if self.mime == "image/png" {
            return Some((self.bytes, width_px, height_px));
        }
        let image = image::load_from_memory(&self.bytes).ok()?;
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some((png.into_inner(), width_px, height_px))
    }

    #[cfg(test)]
    pub(crate) fn fitted(&self, max_width: f32) -> (f32, f32) {
        fitted_dimensions(self.width_px, self.height_px, max_width)
    }
}

pub(crate) fn fitted_dimensions(width_px: u32, height_px: u32, max_width: f32) -> (f32, f32) {
    let (width, height) = (width_px as f32, height_px as f32);
    if width <= max_width {
        (width, height)
    } else {
        (max_width, height * max_width / width)
    }
}

pub(crate) fn image_path(url: &str) -> PathBuf {
    let path = url.split(['#', '?']).next().unwrap_or_default();
    PathBuf::from(markdown::percent_decoded(path).as_ref())
}

pub(crate) fn resolve_path(url: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let url = url.strip_prefix("file://").unwrap_or(url);
    if has_scheme(url) || url.starts_with("//") {
        return None;
    }
    let path = image_path(url);
    if path.as_os_str().is_empty() {
        return None;
    }
    if path.is_absolute() {
        Some(path)
    } else {
        base_dir.map(|dir| dir.join(path))
    }
}

fn has_scheme(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn png() -> Vec<u8> {
        let image = image::RgbImage::from_pixel(2, 1, image::Rgb([200, 30, 30]));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn loads_relative_absolute_and_encoded_paths() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("my photo.png"), png()).unwrap();
        let relative = load("my%20photo.png", Some(dir.path())).unwrap();
        assert_eq!(relative.mime, "image/png");
        assert_eq!((relative.width_px, relative.height_px), (2, 1));
        let absolute = dir.path().join("my photo.png");
        assert!(load(absolute.to_str().unwrap(), None).is_some());
        assert!(load("my photo.png", None).is_none());
    }

    #[test]
    fn skips_missing_remote_and_non_image_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), "not an image").unwrap();
        assert!(load("notes.txt", Some(dir.path())).is_none());
        assert!(load("gone.png", Some(dir.path())).is_none());
        assert!(load("https://example.com/a.png", Some(dir.path())).is_none());
        assert!(load("data:image/png;base64,AAAA", Some(dir.path())).is_none());
    }

    #[test]
    fn fits_wide_images_and_keeps_small_ones() {
        let image = LocalImage {
            bytes: Vec::new(),
            mime: "image/png",
            width_px: 1000,
            height_px: 500,
        };
        assert_eq!(image.fitted(400.), (400., 200.));
        assert_eq!(image.fitted(2000.), (1000., 500.));
    }
}
