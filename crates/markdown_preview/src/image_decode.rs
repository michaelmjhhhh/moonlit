use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::metadata::Orientation;
use image::{DynamicImage, Frame, GrayImage, RgbImage, RgbaImage};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const JPEG_MAGIC: [u8; 2] = [0xFF, 0xD8];
const MAX_JPEG_MARKERS: usize = 256;
const JPEG_IDCT_TOLERANCE_PERCENT: u64 = 85;
const MAX_RGBA_BYTES: usize = 64 * 1024 * 1024;
const MAX_PROGRESSIVE_JPEG_PIXELS: u64 = 16_000_000;

pub(crate) fn drawing(path: &Path, max_width: u32, dark: bool) -> Option<Arc<RenderImage>> {
    let scene = board::Drawing::parse(&std::fs::read_to_string(path).ok()?).ok()?;
    let area = scene.extent();
    let scale = (max_width as f64 / (area[2] - area[0]).max(area[3] - area[1])).min(2.);
    Some(Arc::new(RenderImage::new([
        scene.render(area, scale, dark)?
    ])))
}

pub(crate) fn decode_fitted(path: &Path, max_width: u32) -> Option<Arc<RenderImage>> {
    if max_width == 0 {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 8];
    let read = file.read(&mut header).ok()?;
    file.seek(SeekFrom::Start(0)).ok()?;
    if read >= PNG_MAGIC.len() && header == PNG_MAGIC {
        decode_png_fitted(file, max_width)
    } else if read >= JPEG_MAGIC.len() && header[..2] == JPEG_MAGIC {
        decode_jpeg_fitted(file, max_width)
    } else {
        None
    }
}

fn decode_png_fitted(file: File, max_width: u32) -> Option<Arc<RenderImage>> {
    let mut decoder = png::Decoder::new(BufReader::new(file));
    // EXTERNAL(png): Expands palette/sub-8-bit/tRNS and strips 16-bit channels to 8-bit.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if info.interlaced || width == 0 || height == 0 {
        return None;
    }
    let orientation = info
        .exif_metadata
        .as_deref()
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms);
    let (displayed_w, displayed_h) = oriented_dimensions(width, height, orientation);
    if displayed_w <= max_width {
        return None;
    }
    let (target_w, target_h) = fitted_dimensions(displayed_w, displayed_h, max_width)?;
    let (stream_w, stream_h) = oriented_dimensions(target_w, target_h, orientation);
    if stream_w > width || stream_h > height {
        return None;
    }
    let channels = match reader.output_color_type() {
        (png::ColorType::Grayscale, png::BitDepth::Eight) => 1,
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight) => 2,
        (png::ColorType::Rgb, png::BitDepth::Eight) => 3,
        (png::ColorType::Rgba, png::BitDepth::Eight) => 4,
        _ => return None,
    };
    let out_bytes = checked_bgra_len(stream_w, stream_h)?;
    let row_stride = (stream_w as usize).checked_mul(4)?;
    let col_map: Vec<usize> = (0..width)
        .map(|x| ((u64::from(x) * u64::from(stream_w)) / u64::from(width)) as usize)
        .collect();
    let mut accum = vec![[0u64; 5]; stream_w as usize];
    let mut out = vec![0u8; out_bytes];
    let mut out_y = 0usize;

    for y in 0..height {
        let next_y = ((u64::from(y) * u64::from(stream_h)) / u64::from(height)) as usize;
        if next_y != out_y {
            let row_start = out_y * row_stride;
            flush_bgra_row(&mut accum, &mut out[row_start..row_start + row_stride]);
            out_y = next_y;
        }
        let row = reader.next_row().ok()??;
        let pixels = row.data().chunks_exact(channels);
        for (&dst_x, pixel) in col_map.iter().zip(pixels) {
            let (r, g, b, a) = match channels {
                1 => (pixel[0], pixel[0], pixel[0], 255),
                2 => (pixel[0], pixel[0], pixel[0], pixel[1]),
                3 => (pixel[0], pixel[1], pixel[2], 255),
                _ => (pixel[0], pixel[1], pixel[2], pixel[3]),
            };
            let alpha = u64::from(a);
            let slot = &mut accum[dst_x];
            // EXTERNAL(gpui): Store channels directly in BGRA order for RenderImage upload.
            slot[0] += u64::from(b) * alpha;
            slot[1] += u64::from(g) * alpha;
            slot[2] += u64::from(r) * alpha;
            slot[3] += alpha;
            slot[4] += 1;
        }
    }
    if reader.next_row().ok()?.is_some() {
        return None;
    }
    reader.finish().ok()?;
    let last_start = out_y * row_stride;
    flush_bgra_row(&mut accum, &mut out[last_start..last_start + row_stride]);

    let mut buffer = RgbaImage::from_raw(stream_w, stream_h, out)?;
    if orientation != Orientation::NoTransforms {
        let mut dynamic = DynamicImage::ImageRgba8(buffer);
        dynamic.apply_orientation(orientation);
        buffer = dynamic.into_rgba8();
    }
    Some(Arc::new(RenderImage::new([Frame::new(buffer)])))
}

fn flush_bgra_row(accum: &mut [[u64; 5]], out_row: &mut [u8]) {
    for (slot, pixel) in accum.iter_mut().zip(out_row.as_chunks_mut::<4>().0) {
        let alpha_sum = slot[3];
        let count = slot[4];
        if alpha_sum > 0 {
            let half = alpha_sum / 2;
            pixel[0] = ((slot[0] + half) / alpha_sum) as u8;
            pixel[1] = ((slot[1] + half) / alpha_sum) as u8;
            pixel[2] = ((slot[2] + half) / alpha_sum) as u8;
        }
        if let Some(alpha) = (alpha_sum + count / 2).checked_div(count) {
            pixel[3] = alpha as u8;
        }
        *slot = [0; 5];
    }
}

fn decode_jpeg_fitted(mut file: File, max_width: u32) -> Option<Arc<RenderImage>> {
    let orientation = jpeg_orientation(&mut BufReader::new(&mut file))?;
    file.seek(SeekFrom::Start(0)).ok()?;

    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(file));
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    if !matches!(
        info.coding_process,
        jpeg_decoder::CodingProcess::DctSequential | jpeg_decoder::CodingProcess::DctProgressive
    ) || !matches!(
        info.pixel_format,
        jpeg_decoder::PixelFormat::RGB24 | jpeg_decoder::PixelFormat::L8
    ) {
        return None;
    }
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    if width == 0 || height == 0 {
        return None;
    }
    if info.coding_process == jpeg_decoder::CodingProcess::DctProgressive
        && u64::from(width) * u64::from(height) > MAX_PROGRESSIVE_JPEG_PIXELS
    {
        return None;
    }
    let (displayed_w, _) = oriented_dimensions(width, height, orientation);
    if displayed_w <= max_width {
        return None;
    }
    // EXTERNAL(image): IDCT scales by powers of two (1/2, 1/4, 1/8) when either axis meets the target; pass u16::MAX on the secondary axis so wide images scale from displayed width alone.
    let req_width = idct_request(max_width);
    let (req_w, req_h) = if swaps_axes(orientation) {
        (u16::MAX, req_width)
    } else {
        (req_width, u16::MAX)
    };
    let (scaled_w, scaled_h) = decoder.scale(req_w, req_h).ok()?;
    if u32::from(scaled_w) >= width && u32::from(scaled_h) >= height {
        return None;
    }
    checked_bgra_len(u32::from(scaled_w), u32::from(scaled_h))?;

    let pixels = decoder.decode().ok()?;
    let out = decoder.info()?;
    let (out_w, out_h) = (u32::from(out.width), u32::from(out.height));
    let mut image = match out.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            DynamicImage::ImageRgb8(RgbImage::from_raw(out_w, out_h, pixels)?)
        }
        jpeg_decoder::PixelFormat::L8 => {
            DynamicImage::ImageLuma8(GrayImage::from_raw(out_w, out_h, pixels)?)
        }
        _ => return None,
    };
    image.apply_orientation(orientation);
    if image.width() > max_width {
        let (fit_w, fit_h) = fitted_dimensions(image.width(), image.height(), max_width)?;
        image = image.thumbnail_exact(fit_w, fit_h);
    }
    let mut bgra = image.into_rgba8();
    // EXTERNAL(gpui): RenderImage expects BGRA byte order.
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([Frame::new(bgra)])))
}

fn jpeg_orientation<R: Read + Seek>(reader: &mut R) -> Option<Orientation> {
    let mut soi = [0u8; 2];
    reader.read_exact(&mut soi).ok()?;
    if soi != JPEG_MAGIC {
        return None;
    }
    for _ in 0..MAX_JPEG_MARKERS {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte).ok()?;
        if byte[0] != 0xFF {
            return None;
        }
        while byte[0] == 0xFF {
            reader.read_exact(&mut byte).ok()?;
        }
        let marker = byte[0];
        if marker == 0xDA || marker == 0xD9 {
            return Some(Orientation::NoTransforms);
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        let mut len_bytes = [0u8; 2];
        reader.read_exact(&mut len_bytes).ok()?;
        let len = u16::from_be_bytes(len_bytes);
        if len < 2 {
            return None;
        }
        let payload_len = usize::from(len - 2);
        if marker == 0xE1 && payload_len >= 6 {
            let mut prefix = [0u8; 6];
            reader.read_exact(&mut prefix).ok()?;
            let rest = payload_len - 6;
            if &prefix == b"Exif\0\0" {
                let mut tiff = vec![0u8; rest];
                reader.read_exact(&mut tiff).ok()?;
                return Some(
                    Orientation::from_exif_chunk(&tiff).unwrap_or(Orientation::NoTransforms),
                );
            }
            reader.seek(SeekFrom::Current(rest as i64)).ok()?;
        } else {
            reader.seek(SeekFrom::Current(payload_len as i64)).ok()?;
        }
    }
    None
}

fn swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

fn oriented_dimensions(width: u32, height: u32, orientation: Orientation) -> (u32, u32) {
    if swaps_axes(orientation) {
        (height, width)
    } else {
        (width, height)
    }
}

fn fitted_dimensions(width: u32, height: u32, max_width: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || max_width == 0 {
        return None;
    }
    let scaled_h = ((u64::from(height) * u64::from(max_width) + u64::from(width) / 2)
        / u64::from(width))
    .clamp(1, u64::from(u32::MAX)) as u32;
    Some((max_width, scaled_h))
}

fn idct_request(extent: u32) -> u16 {
    (u64::from(extent) * JPEG_IDCT_TOLERANCE_PERCENT)
        .div_ceil(100)
        .clamp(1, u64::from(u16::MAX)) as u16
}

fn checked_bgra_len(width: u32, height: u32) -> Option<usize> {
    let bytes = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    (bytes <= MAX_RGBA_BYTES).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{BufWriter, Cursor};

    use image::codecs::jpeg::JpegEncoder;
    use image::{ImageBuffer, Rgb, Rgba};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn streams_large_png_directly_into_bgra() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("wide.png");
        let image = ImageBuffer::from_fn(2400, 1200, |x, _| {
            if x < 1200 {
                Rgba([200u8, 40, 20, 255])
            } else {
                Rgba([10u8, 180, 240, 128])
            }
        });
        image.save(&path).unwrap();

        let rendered = decode_fitted(&path, 1200).expect("large PNG should stream-decode");
        let size = rendered.size(0);
        assert_eq!(u32::from(size.width), 1200);
        assert_eq!(u32::from(size.height), 600);
        let bytes = rendered.as_bytes(0).unwrap();
        assert_eq!(&bytes[0..4], &[20, 40, 200, 255]);
        let right = (300 * 1200 + 900) * 4;
        assert_eq!(&bytes[right..right + 4], &[240, 180, 10, 128]);
    }

    #[test]
    fn skips_small_interlaced_and_truncated_pngs() {
        let dir = tempdir().unwrap();
        let small = dir.path().join("small.png");
        ImageBuffer::from_pixel(800, 600, Rgb([10u8, 20, 30]))
            .save(&small)
            .unwrap();
        assert!(decode_fitted(&small, 2048).is_none());

        let interlaced = dir.path().join("interlaced.png");
        let file = File::create(&interlaced).unwrap();
        let mut info = png::Info::with_size(64, 32);
        info.color_type = png::ColorType::Rgb;
        info.bit_depth = png::BitDepth::Eight;
        info.interlaced = true;
        let encoder = png::Encoder::with_info(BufWriter::new(file), info).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&vec![128u8; 64 * 32 * 3]).unwrap();
        drop(writer);
        assert!(decode_fitted(&interlaced, 32).is_none());

        let truncated = dir.path().join("truncated.png");
        ImageBuffer::from_pixel(64, 32, Rgb([10u8, 20, 30]))
            .save(&truncated)
            .unwrap();
        let mut bytes = std::fs::read(&truncated).unwrap();
        bytes.truncate(bytes.len() - 12);
        std::fs::write(&truncated, &bytes).unwrap();
        assert!(decode_fitted(&truncated, 32).is_none());
    }

    #[test]
    fn downscales_large_and_extreme_aspect_jpegs_via_idct() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        let image = ImageBuffer::from_pixel(4032, 3024, Rgb([210u8, 60, 30]));
        let mut out = BufWriter::new(File::create(&path).unwrap());
        JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&image)
            .unwrap();
        drop(out);

        let rendered = decode_fitted(&path, 2048).expect("large JPEG should IDCT-downscale");
        let size = rendered.size(0);
        assert_eq!(u32::from(size.width), 2016);
        assert_eq!(u32::from(size.height), 1512);
        let bytes = rendered.as_bytes(0).unwrap();
        let center = (756 * 2016 + 1008) * 4;
        assert!(bytes[center + 2] > 180 && bytes[center] < 60 && bytes[center + 3] == 255);

        let strip = dir.path().join("strip.jpg");
        let wide = ImageBuffer::from_pixel(4096, 1, Rgb([100u8, 120, 140]));
        let mut strip_out = BufWriter::new(File::create(&strip).unwrap());
        JpegEncoder::new_with_quality(&mut strip_out, 85)
            .encode_image(&wide)
            .unwrap();
        drop(strip_out);

        let strip_rendered = decode_fitted(&strip, 2048).expect("wide strip should scale by width");
        let strip_size = strip_rendered.size(0);
        assert_eq!(u32::from(strip_size.width), 2048);
        assert_eq!(u32::from(strip_size.height), 1);
    }

    #[test]
    fn skips_small_jpeg_and_non_images() {
        let dir = tempdir().unwrap();
        let small = dir.path().join("small.jpg");
        let image = ImageBuffer::from_pixel(1024, 768, Rgb([40u8, 50, 60]));
        let mut out = BufWriter::new(File::create(&small).unwrap());
        JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&image)
            .unwrap();
        drop(out);
        assert!(decode_fitted(&small, 2048).is_none());

        let text = dir.path().join("note.txt");
        std::fs::write(&text, b"not an image").unwrap();
        assert!(decode_fitted(&text, 2048).is_none());
    }

    #[test]
    fn scans_exif_orientation_past_large_metadata_segments() {
        let mut bytes = vec![0xFF, 0xD8];
        for _ in 0..6 {
            bytes.extend_from_slice(&[0xFF, 0xE2]);
            bytes.extend_from_slice(&60_002u16.to_be_bytes());
            bytes.extend(std::iter::repeat_n(0u8, 60_000));
        }
        bytes.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x22]);
        bytes.extend_from_slice(b"Exif\0\0");
        bytes.extend_from_slice(b"II*\0");
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&0x0112u16.to_le_bytes());
        bytes.extend_from_slice(&3u16.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&6u16.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&[0xFF, 0xDA]);

        assert_eq!(
            jpeg_orientation(&mut Cursor::new(&bytes)),
            Some(Orientation::Rotate90)
        );
    }
}
