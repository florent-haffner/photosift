//! Decoding still images (JPEG, PNG, HEIC, RAW previews), orientation, resizing, JPEG output.

use std::io::Cursor;
use std::path::Path;

use anyhow::{Result, anyhow};
use image::{RgbImage, imageops};

use crate::camera::camera_name;
use crate::tools;

use super::*;

/// Decode an image at working size (never below WORKING_SIZE on its longest side when the original is larger),
/// upright, with its metadata. The reported width and height are those of the original.
pub fn read_image(data: &[u8], name: &str, path: Option<&Path>) -> Result<(Option<RgbImage>, MediaInfo)> {
    let ext = ext_of(name);
    let mut info = MediaInfo { orientation: 1, date_source: "mtime", ..Default::default() };
    if let Some(f) = read_exif(data) {
        info.taken_at = f.taken_at;
        if f.taken_at.is_some() {
            info.date_source = "exif";
        }
        info.camera = camera_name(&f.make, &f.model);
        info.software = f.software;
        info.user_comment = f.user_comment;
        info.orientation = f.orientation;
    }
    let is_jpeg = data.starts_with(&[0xFF, 0xD8]);
    let is_heif = matches!(ext.as_str(), "heic" | "heif" | "hif" | "avif") || is_isobmff_image(data);
    let (img, w, h, upright) = if is_jpeg {
        info.fmt = "jpeg".into();
        let (img, w, h) = decode_jpeg(data, WORKING_SIZE)?;
        (Some(img), w, h, false)
    } else if is_heif {
        info.fmt = if ext == "avif" { "avif".into() } else { "heif".into() };
        match decode_heif(data, path) {
            Some((img, w, h, upright)) => (Some(img), w, h, upright),
            None => (None, 0, 0, true),
        }
    } else {
        let format = image::guess_format(data).map_err(|e| anyhow!("unknown image format: {e}"))?;
        info.fmt = format.extensions_str().first().copied().unwrap_or("").to_string();
        if format == image::ImageFormat::Png {
            png_text(data, &mut info);
        }
        let img = image::load_from_memory_with_format(data, format)?;
        let (w, h) = (img.width(), img.height());
        let rgb = flatten_alpha(img);
        (Some(shrink(rgb, WORKING_SIZE)), w, h, false)
    };
    let swap = !upright && (5..=8).contains(&info.orientation);
    (info.width, info.height) = if swap { (h, w) } else { (w, h) };
    let img = img.map(|i| if upright { i } else { orient(i, info.orientation) });
    if let Some(i) = &img
        && info.width == 0
    {
        (info.width, info.height) = (i.width(), i.height());
    }
    Ok((img, info))
}

fn is_isobmff_image(data: &[u8]) -> bool {
    data.len() > 12 && &data[4..8] == b"ftyp" && matches!(&data[8..12], b"heic" | b"heix" | b"mif1" | b"msf1" | b"avif")
}

/// PNG text chunks: macOS screenshots carry "Screenshot" in their XMP, others a Software tag.
fn png_text(data: &[u8], info: &mut MediaInfo) {
    let head = &data[..data.len().min(1 << 20)];
    let text = String::from_utf8_lossy(head);
    if text.contains("XML:com.adobe.xmp") && text.contains("Screenshot") {
        info.user_comment = format!("{} Screenshot", info.user_comment).trim().to_string();
    }
    if info.software.is_empty()
        && let Some(pos) = text.find("Software\0")
    {
        info.software = text[pos + 9..].chars().take_while(|c| !c.is_control()).take(60).collect();
    }
}

fn flatten_alpha(img: image::DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.into_rgb8();
    }
    // transparent areas on white, as an image viewer shows them
    let rgba = img.into_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as u32;
        for c in 0..3 {
            o[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    out
}

/// JPEG decoded directly at reduced scale (DCT scaling 1/2, 1/4, 1/8): several times faster on 12+ MP files.
pub fn decode_jpeg(data: &[u8], target: u32) -> Result<(RgbImage, u32, u32)> {
    let mut dec = jpeg_decoder::Decoder::new(Cursor::new(data));
    dec.read_info()?;
    let meta = dec.info().ok_or_else(|| anyhow!("no JPEG header"))?;
    let (w, h) = (meta.width as u32, meta.height as u32);
    let longest = w.max(h).max(1);
    if longest > target {
        let rw = (target as u64 * w as u64 / longest as u64).max(1) as u16;
        let rh = (target as u64 * h as u64 / longest as u64).max(1) as u16;
        dec.scale(rw, rh)?;
    }
    let pixels = dec.decode()?;
    let meta = dec.info().ok_or_else(|| anyhow!("no JPEG header"))?;
    let (dw, dh) = (meta.width as u32, meta.height as u32);
    let rgb = match meta.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels,
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&g| [g, g, g]).collect(),
        jpeg_decoder::PixelFormat::L16 => pixels.chunks(2).flat_map(|c| [c[0], c[0], c[0]]).collect(),
        jpeg_decoder::PixelFormat::CMYK32 => pixels
            .chunks(4)
            .flat_map(|c| {
                // Adobe JPEGs store inverted CMYK
                let k = c[3] as u32;
                [(c[0] as u32 * k / 255) as u8, (c[1] as u32 * k / 255) as u8, (c[2] as u32 * k / 255) as u8]
            })
            .collect(),
    };
    let img = RgbImage::from_raw(dw, dh, rgb).ok_or_else(|| anyhow!("bad JPEG buffer"))?;
    Ok((shrink(img, target), w, h))
}

/// HEIC / HEIF / AVIF: ImageIO on macOS (hardware decoder), libheif elsewhere when built in, else ffmpeg.
/// Returns (image, original width, original height, already upright).
#[cfg_attr(not(any(target_os = "macos", feature = "heif")), allow(unused_variables))]
fn decode_heif(data: &[u8], path: Option<&Path>) -> Option<(RgbImage, u32, u32, bool)> {
    #[cfg(target_os = "macos")]
    if let Some((img, w, h)) = crate::imageio::decode(data, WORKING_SIZE) {
        return Some((img, w, h, true));
    }
    #[cfg(feature = "heif")]
    if let Some((img, w, h)) = heif_lib(data) {
        return Some((shrink(img, WORKING_SIZE), w, h, true));
    }
    let path = path?;
    let img = heif_convert(path).or_else(|| ffmpeg_still(path))?;
    let (w, h) = (img.width(), img.height());
    Some((shrink(img, WORKING_SIZE), w, h, true))
}

#[cfg(feature = "heif")]
fn heif_lib(data: &[u8]) -> Option<(RgbImage, u32, u32)> {
    use libheif_rs::{ColorSpace, HeifContext, LibHeif, RgbChroma};
    let lib = LibHeif::new();
    let ctx = HeifContext::read_from_bytes(data).ok()?;
    let handle = ctx.primary_image_handle().ok()?;
    let img = lib.decode(&handle, ColorSpace::Rgb(RgbChroma::Rgb), None).ok()?;
    let planes = img.planes();
    let plane = planes.interleaved?;
    let (w, h) = (plane.width, plane.height);
    let mut out = RgbImage::new(w, h);
    for y in 0..h as usize {
        let row = &plane.data[y * plane.stride..y * plane.stride + w as usize * 3];
        out.as_mut()[y * w as usize * 3..(y + 1) * w as usize * 3].copy_from_slice(row);
    }
    Some((out, w, h))
}

/// Rotate / flip to the EXIF orientation.
pub fn orient(img: RgbImage, orientation: u32) -> RgbImage {
    match orientation {
        2 => imageops::flip_horizontal(&img),
        3 => imageops::rotate180(&img),
        4 => imageops::flip_vertical(&img),
        5 => imageops::flip_horizontal(&imageops::rotate90(&img)),
        6 => imageops::rotate90(&img),
        7 => imageops::flip_horizontal(&imageops::rotate270(&img)),
        8 => imageops::rotate270(&img),
        _ => img,
    }
}

/// Resize so the longest side is at most `max` (high-quality Lanczos, SIMD).
pub fn shrink(img: RgbImage, max: u32) -> RgbImage {
    let (w, h) = (img.width(), img.height());
    if w.max(h) <= max {
        return img;
    }
    let scale = max as f64 / w.max(h) as f64;
    let (nw, nh) = (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1));
    resize(&img, nw, nh)
}

pub fn resize(img: &RgbImage, w: u32, h: u32) -> RgbImage {
    resize_with(img, w, h, fast_image_resize::FilterType::Lanczos3)
}

/// Resize to exactly `w`×`h` with `filter` (SIMD), falling back to the `image` crate.
pub fn resize_with(img: &RgbImage, w: u32, h: u32, filter: fast_image_resize::FilterType) -> RgbImage {
    use fast_image_resize as fr;
    let mut dst = RgbImage::new(w, h);
    let opts = fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(filter));
    if fr::Resizer::new().resize(img, &mut dst, &opts).is_err() {
        return imageops::resize(img, w, h, imageops::FilterType::CatmullRom);
    }
    dst
}

pub fn jpeg_bytes(img: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity((img.width() * img.height() / 6) as usize);
    let enc = jpeg_encoder::Encoder::new(&mut out, quality);
    enc.encode(img.as_raw(), img.width() as u16, img.height() as u16, jpeg_encoder::ColorType::Rgb)?;
    Ok(out)
}

pub fn thumbnail_jpeg(img: &RgbImage, size: u32, quality: u8) -> Result<Vec<u8>> {
    jpeg_bytes(&shrink(img.clone(), size), quality)
}

/// `heif-dec` / `heif-convert` from libheif's tools (Linux: package libheif-examples).
fn heif_convert(path: &Path) -> Option<RgbImage> {
    let tool = tools::find("heif-dec").or_else(|| tools::find("heif-convert"))?;
    let out = std::env::temp_dir().join(format!("photosift-{}-{}.jpg", std::process::id(), fastrand::u64(..)));
    let ok = tools::command(&tool).args(["-q", "90"]).arg(path).arg(&out).output().is_ok_and(|o| o.status.success());
    let img = ok.then(|| image::open(&out).ok().map(|i| i.into_rgb8())).flatten();
    let _ = std::fs::remove_file(&out);
    img
}

/// Any still image ffmpeg can read (HEIC fallback on systems without libheif).
fn ffmpeg_still(path: &Path) -> Option<RgbImage> {
    ffmpeg_frame(&[], path, &[])
}

pub fn heif_supported() -> bool {
    cfg!(target_os = "macos")
        || cfg!(feature = "heif")
        || tools::find("heif-dec").is_some()
        || tools::find("heif-convert").is_some()
        || tools::ffmpeg_available()
}
