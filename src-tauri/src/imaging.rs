use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits, Rgb, RgbImage};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

fn read_exif_orientation(path: &Path) -> u32 {
    let Ok(file) = File::open(path) else {
        return 1;
    };
    let mut buf = BufReader::new(file);
    let Ok(exif_data) = exif::Reader::new().read_from_container(&mut buf) else {
        return 1;
    };
    exif_data
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1)
}

pub fn apply_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

fn open_oriented_image(path: &Path) -> Result<DynamicImage, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("Gagal membuka file gambar: {}", e))?
        .with_guessed_format()
        .map_err(|e| format!("Format gambar tidak dikenali: {}", e))?;
    let mut reader = reader;
    let mut limits = Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024); // Guard against decompression bombs / OOM FC
    limits.max_image_width = Some(25_000);
    limits.max_image_height = Some(25_000);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| format!("Gambar tidak bisa didekode: {}", e))?;
    let orient = read_exif_orientation(path);
    Ok(apply_orientation(img, orient))
}

fn flatten_to_rgb(img: &DynamicImage) -> RgbImage {
    if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut out = RgbImage::new(w, h);
        for (x, y, px) in rgba.enumerate_pixels() {
            let a = px[3] as u32;
            let inv = 255 - a;
            let r = ((px[0] as u32 * a + 255 * inv) / 255) as u8;
            let g = ((px[1] as u32 * a + 255 * inv) / 255) as u8;
            let b = ((px[2] as u32 * a + 255 * inv) / 255) as u8;
            out.put_pixel(x, y, Rgb([r, g, b]));
        }
        out
    } else {
        img.to_rgb8()
    }
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = flatten_to_rgb(img);
    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode_image(&rgb)
        .map_err(|e| format!("Gagal mengodekan JPEG: {}", e))?;
    Ok(out)
}

pub fn render_resized_jpeg(path: &Path, max_side: u32, quality: u8) -> Result<Vec<u8>, String> {
    let p = path.to_path_buf();
    std::panic::catch_unwind(move || {
        let img = open_oriented_image(&p)?;
        let (w, h) = (img.width(), img.height());
        let resized = if w > max_side || h > max_side {
            let filter = if max_side <= 256 {
                FilterType::Triangle
            } else {
                FilterType::CatmullRom
            };
            img.resize(max_side, max_side, filter)
        } else {
            img
        };
        encode_jpeg(&resized, quality)
    })
    .unwrap_or_else(|_| Err("Gambar tidak bisa diproses (format internal rusak).".to_string()))
}

pub fn convert_to_jpeg_bytes(path: &Path, quality: u8) -> Result<Vec<u8>, String> {
    let p = path.to_path_buf();
    std::panic::catch_unwind(move || {
        let img = open_oriented_image(&p)?;
        encode_jpeg(&img, quality)
    })
    .unwrap_or_else(|_| Err("Gambar tidak bisa dikonversi ke JPG (format internal rusak).".to_string()))
}

pub fn read_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let p = path.to_path_buf();
    std::panic::catch_unwind(move || {
        let reader = ImageReader::open(&p).ok()?.with_guessed_format().ok()?;
        let (w, h) = reader.into_dimensions().ok()?;
        let orient = read_exif_orientation(&p);
        if matches!(orient, 5 | 6 | 7 | 8) {
            Some((h, w))
        } else {
            Some((w, h))
        }
    })
    .ok()
    .flatten()
}

fn hsl_to_rgb(h_deg: f32, s: f32, l: f32) -> [f32; 3] {
    let h = ((h_deg % 360.0) + 360.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [(r1 + m) * 255.0, (g1 + m) * 255.0, (b1 + m) * 255.0]
}

pub fn generate_dummy_portrait_jpeg(_name: &str, hue: f32) -> Vec<u8> {
    let w = 240u32;
    let h = 360u32;
    let mut img = RgbImage::new(w, h);
    let top = hsl_to_rgb(hue, 0.45, 0.72);
    let bot = hsl_to_rgb(hue, 0.45, 0.52);
    let sil = hsl_to_rgb(hue, 0.40, 0.30);

    for y in 0..h {
        let t = y as f32 / (h - 1) as f32;
        let bg = [
            top[0] + (bot[0] - top[0]) * t,
            top[1] + (bot[1] - top[1]) * t,
            top[2] + (bot[2] - top[2]) * t,
        ];
        for x in 0..w {
            let fx = x as f32;
            let fy = y as f32;
            // Head circle at (120, 144), r = 57
            let dx_h = fx - 120.0;
            let dy_h = fy - 144.0;
            let in_head = (dx_h * dx_h + dy_h * dy_h) <= (57.0 * 57.0);
            // Shoulders ellipse at (120, 336), rx = 90, ry = 84
            let dx_s = (fx - 120.0) / 90.0;
            let dy_s = (fy - 336.0) / 84.0;
            let in_shoulders = fy <= 336.0 && (dx_s * dx_s + dy_s * dy_s) <= 1.0;

            let col = if in_head || in_shoulders {
                [
                    bg[0] * 0.45 + sil[0] * 0.55,
                    bg[1] * 0.45 + sil[1] * 0.55,
                    bg[2] * 0.45 + sil[2] * 0.55,
                ]
            } else {
                bg
            };
            img.put_pixel(
                x,
                y,
                Rgb([
                    col[0].clamp(0.0, 255.0) as u8,
                    col[1].clamp(0.0, 255.0) as u8,
                    col[2].clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }

    let mut out = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut out, 82);
    let _ = enc.encode_image(&img);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::fs;
    use tempfile::NamedTempFile;

    #[test]
    fn test_render_resized_jpeg_downscales_and_keeps_aspect_ratio() {
        let img = RgbImage::from_pixel(800, 400, Rgb([40, 120, 200]));
        let tmp = NamedTempFile::with_suffix(".png").unwrap();
        img.save_with_format(tmp.path(), ImageFormat::Png).unwrap();

        let bytes = render_resized_jpeg(tmp.path(), 168, 65).unwrap();
        assert!(bytes.len() > 100);
        assert_eq!(&bytes[0..2], &[0xFF, 0xD8]);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 168);
        assert_eq!(decoded.height(), 84);
    }

    #[test]
    fn test_convert_webp_to_jpeg_bytes() {
        let img = RgbImage::from_pixel(100, 120, Rgb([200, 80, 60]));
        let tmp = NamedTempFile::with_suffix(".webp").unwrap();
        img.save_with_format(tmp.path(), ImageFormat::WebP).unwrap();

        let bytes = convert_to_jpeg_bytes(tmp.path(), 92).unwrap();
        assert_eq!(&bytes[0..2], &[0xFF, 0xD8]);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 100);
        assert_eq!(decoded.height(), 120);
    }

    #[test]
    fn test_apply_exif_orientation_rotates_90_cw() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(80, 40, Rgb([10, 20, 30])));
        let rotated = apply_orientation(img, 6);
        assert_eq!(rotated.width(), 40);
        assert_eq!(rotated.height(), 80);
    }

    #[test]
    fn test_corrupt_or_zero_byte_image_returns_err_without_panic() {
        let tmp = NamedTempFile::with_suffix(".jpg").unwrap();
        fs::write(tmp.path(), b"").unwrap();
        assert!(render_resized_jpeg(tmp.path(), 168, 65).is_err());
        assert!(convert_to_jpeg_bytes(tmp.path(), 92).is_err());
        assert_eq!(read_image_dimensions(tmp.path()), None);
    }
}
