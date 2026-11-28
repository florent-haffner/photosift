//! Reading media: type detection, capture date, EXIF facts, decoding at working size, thumbnails, video frames.

use std::io::Cursor;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Result, anyhow};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use image::{RgbImage, imageops};
use regex::Regex;

use crate::raw;
use crate::tools;

const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "bmp", "tif", "tiff", "avif", "hif"];
const VIDEO_EXT: &[&str] = &["mp4", "mov", "m4v", "avi", "mkv", "3gp", "mts", "m2ts", "webm", "wmv"];

/// Largest preview we ever need (the 1280 px viewer image, also what Claude and SigLIP see).
pub const WORKING_SIZE: u32 = 1280;

pub fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn kind_of(name: &str) -> Option<&'static str> {
    let ext = ext_of(name);
    if IMAGE_EXT.contains(&ext.as_str()) {
        Some("image")
    } else if raw::RAW_FORMATS.iter().any(|(e, _)| *e == ext) {
        Some("raw")
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        Some("video")
    } else {
        None
    }
}

pub fn is_media(name: &str) -> bool {
    kind_of(name).is_some()
}

// --- dates -------------------------------------------------------------------------------------------------

// IMG_20230514_181530, VID-20230514-WA0001, PXL_20230514_181530123, Screenshot_2023-05-14-18-15-30
static NAME_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:^|\D)((?:19|20)\d{2})[-_.]?(0[1-9]|1[0-2])[-_.]?(0[1-9]|[12]\d|3[01])(?:[-_ T.]?([01]\d|2[0-3])[-_.h:]?([0-5]\d)[-_.m:]?([0-5]\d)\d{0,3})?(?:\D|$)",
    )
    .unwrap()
});

pub fn date_from_name(name: &str) -> Option<NaiveDateTime> {
    let stem = Path::new(name).file_stem()?.to_string_lossy().into_owned();
    let mut start = 0;
    while let Some(c) = NAME_DATE.captures_at(&stem, start) {
        let n = |i: usize| c.get(i).map(|m| m.as_str().parse::<u32>().unwrap_or(0)).unwrap_or(0);
        let whole = c.get(0).unwrap();
        start = whole.start() + 1;
        let Some(day) = NaiveDate::from_ymd_opt(n(1) as i32, n(2), n(3)) else { continue };
        let Some(dt) = day.and_hms_opt(n(4), n(5), n(6)) else { continue };
        let max_year = Local::now().format("%Y").to_string().parse::<i32>().unwrap_or(2100) + 1;
        if (1990..=max_year).contains(&(n(1) as i32)) {
            return Some(dt);
        }
    }
    None
}

fn parse_exif_date(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim_matches(|c: char| c == '\0' || c == '"' || c.is_whitespace());
    let text = text.get(..19).unwrap_or(text);
    for fmt in ["%Y:%m:%d %H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(text, fmt)
            && dt.format("%Y").to_string().parse::<i32>().unwrap_or(0) >= 1980
        {
            return Some(dt);
        }
    }
    None
}

pub fn from_timestamp(ts: f64) -> NaiveDateTime {
    DateTime::from_timestamp(ts as i64, 0).map(|d| d.with_timezone(&Local).naive_local()).unwrap_or_default()
}

// --- metadata ----------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    pub taken_at: Option<NaiveDateTime>,
    pub date_source: &'static str, // exif | video | name | mtime
    pub camera: String,
    pub software: String,
    pub user_comment: String,
    pub duration: f64,
    pub fmt: String,
    pub orientation: u32,
}

/// What we read from an EXIF block (JPEG, HEIC, TIFF-based RAW…).
#[derive(Default, Debug)]
pub struct ExifFacts {
    pub taken_at: Option<NaiveDateTime>,
    pub make: String,
    pub model: String,
    pub software: String,
    pub user_comment: String,
    pub orientation: u32,
}

fn ascii(exif: &exif::Exif, tag: exif::Tag) -> String {
    let field = exif.get_field(tag, exif::In::PRIMARY).or_else(|| exif.fields().find(|f| f.tag == tag));
    match field.map(|f| &f.value) {
        Some(exif::Value::Ascii(parts)) => parts
            .iter()
            .map(|p| String::from_utf8_lossy(p).trim_matches(['\0', ' ']).to_string())
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_string(),
        _ => String::new(),
    }
}

pub fn exif_facts(exif: &exif::Exif) -> ExifFacts {
    use exif::Tag;
    let taken_at = [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime]
        .into_iter()
        .find_map(|t| parse_exif_date(&ascii(exif, t)));
    let user_comment = exif
        .fields()
        .find(|f| f.tag == Tag::UserComment)
        .and_then(|f| match &f.value {
            exif::Value::Undefined(b, _) => Some(String::from_utf8_lossy(b).replace('\0', "").replace("ASCII", "")),
            _ => None,
        })
        .unwrap_or_default()
        .trim()
        .to_string();
    let orientation =
        exif.get_field(Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)).unwrap_or(1);
    ExifFacts {
        taken_at,
        make: ascii(exif, Tag::Make),
        model: ascii(exif, Tag::Model),
        software: ascii(exif, Tag::Software),
        user_comment,
        orientation,
    }
}

fn read_exif(data: &[u8]) -> Option<ExifFacts> {
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(data)).ok()?;
    Some(exif_facts(&exif))
}

// --- images ------------------------------------------------------------------------------------------------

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
        info.camera = raw::camera_name(&f.make, &f.model);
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

// --- videos ------------------------------------------------------------------------------------------------

pub fn probe_video(path: &Path) -> MediaInfo {
    let mut info = MediaInfo { date_source: "mtime", orientation: 1, ..Default::default() };
    let Some(ffprobe) = tools::find("ffprobe") else { return info };
    let out = tools::command(&ffprobe)
        .args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output();
    let Ok(out) = out else { return info };
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let fmt = &meta["format"];
    info.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let mut tags: std::collections::HashMap<String, String> = fmt["tags"]
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or("").to_string())).collect())
        .unwrap_or_default();
    if let Some(stream) = meta["streams"].as_array().and_then(|s| s.iter().find(|s| s["codec_type"] == "video")) {
        info.width = stream["width"].as_u64().unwrap_or(0) as u32;
        info.height = stream["height"].as_u64().unwrap_or(0) as u32;
        let mut rotation = stream["tags"]["rotate"].as_str().unwrap_or("").to_string();
        for side in stream["side_data_list"].as_array().into_iter().flatten() {
            if let Some(r) = side["rotation"].as_i64() {
                rotation = r.to_string();
            }
        }
        if matches!(rotation.trim_start_matches('-'), "90" | "270") {
            std::mem::swap(&mut info.width, &mut info.height);
        }
        for (k, v) in stream["tags"].as_object().into_iter().flatten() {
            tags.entry(k.to_lowercase()).or_insert_with(|| v.as_str().unwrap_or("").to_string());
        }
    }
    let created = tags.get("com.apple.quicktime.creationdate").or_else(|| tags.get("creation_time"));
    if let Some(dt) = created.and_then(|c| DateTime::parse_from_rfc3339(c).ok()) {
        let local = dt.with_timezone(&Local).naive_local();
        if local.format("%Y").to_string().parse::<i32>().unwrap_or(0) >= 1990 {
            info.taken_at = Some(local);
            info.date_source = "video";
        }
    }
    let tag = |k: &str| tags.get(k).cloned().unwrap_or_default();
    info.camera = Some(tag("com.apple.quicktime.model")).filter(|s| !s.is_empty()).unwrap_or_else(|| tag("model"));
    info.software =
        Some(tag("com.apple.quicktime.software")).filter(|s| !s.is_empty()).unwrap_or_else(|| tag("encoder"));
    info.fmt = fmt["format_name"].as_str().unwrap_or("").split(',').next().unwrap_or("").to_string();
    info
}

/// A representative frame (10 % in, at most 3 s) for thumbnails and for Claude to look at.
pub fn video_frame(path: &Path, duration: f64) -> Option<RgbImage> {
    let at = if duration > 0.0 { (duration * 0.1).min(3.0) } else { 0.0 };
    ffmpeg_frame(&["-ss", &format!("{at:.2}")], path, &["-vf", "scale='min(1280,iw)':-2"])
}

/// One frame of `path` decoded by ffmpeg, piped as JPEG.
fn ffmpeg_frame(before: &[&str], path: &Path, after: &[&str]) -> Option<RgbImage> {
    let ffmpeg = tools::find("ffmpeg")?;
    let out = tools::command(&ffmpeg)
        .args(["-v", "quiet"])
        .args(before)
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1"])
        .args(after)
        .args(["-f", "image2pipe", "-c:v", "mjpeg", "-"])
        .output()
        .ok()?;
    image::load_from_memory(&out.stdout).ok().map(|i| i.into_rgb8())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(s: &str) -> Option<NaiveDateTime> {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok()
    }

    #[test]
    fn dates_from_names() {
        assert_eq!(date_from_name("IMG_20230514_181530.jpg"), dt("2023-05-14 18:15:30"));
        assert_eq!(date_from_name("PXL_20230514_181530123.jpg"), dt("2023-05-14 18:15:30"));
        assert_eq!(date_from_name("Screenshot_2023-05-14-18-15-30.png"), dt("2023-05-14 18:15:30"));
        assert_eq!(date_from_name("VID-20230514-WA0001.mp4"), dt("2023-05-14 00:00:00"));
        assert_eq!(date_from_name("DSC_0001.JPG"), None);
        assert_eq!(date_from_name("1234567890123.jpg"), None);
        assert_eq!(kind_of("a.CR3"), Some("raw"));
        assert_eq!(kind_of("a.HEIC"), Some("image"));
        assert_eq!(kind_of("a.txt"), None);
    }

    #[test]
    fn jpeg_is_decoded_at_reduced_scale_and_oriented() {
        let img = RgbImage::from_fn(4000, 3000, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, 9]));
        let data = jpeg_bytes(&img, 80).unwrap();
        let (small, w, h) = decode_jpeg(&data, WORKING_SIZE).unwrap();
        assert_eq!((w, h), (4000, 3000));
        assert_eq!(small.width(), WORKING_SIZE);
        let turned = orient(small, 6);
        assert!(turned.height() > turned.width());
    }
}
