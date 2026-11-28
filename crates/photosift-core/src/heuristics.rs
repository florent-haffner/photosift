//! Cheap local signals computed before (or instead of) asking Claude: screenshots, blur, accidental shots,
//! near-duplicates. Each gives a category hint and a confidence in [0, 1].

use std::sync::LazyLock;

use image::{GrayImage, RgbImage};
use regex::Regex;

use crate::i18n::tr;
use crate::media::MediaInfo;

static SCREENSHOT_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)screen ?shot|screenshot|screen[ _-]?recording|capture[ _-]?d['’ _-]?[ée]cran|enregistrement[ _-]de[ _-]l.?[ée]cran|bildschirmfoto|schermata|captura[ _-]de[ _-]pantalla|scrnli|snip|截屏|スクリーンショット",
    )
    .unwrap()
});

/// Native screen sizes (portrait and landscape). Matching one exactly, with no camera metadata, is a strong hint.
const SCREEN_SIZES: &[(u32, u32)] = &[
    (640, 1136),
    (750, 1334),
    (828, 1792),
    (1080, 1920),
    (1125, 2436),
    (1170, 2532),
    (1179, 2556),
    (1206, 2622),
    (1242, 2208),
    (1242, 2688),
    (1284, 2778),
    (1290, 2796),
    (1320, 2868),
    (720, 1600),
    (1080, 2280),
    (1080, 2340),
    (1080, 2400),
    (1440, 3040),
    (1440, 3088),
    (1440, 3200),
    (1440, 2960),
    (1366, 768),
    (1440, 900),
    (1536, 864),
    (1680, 1050),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (2560, 1600),
    (2880, 1800),
    (2940, 1912),
    (3024, 1964),
    (3360, 2100),
    (3456, 2234),
    (3840, 2160),
    (5120, 2880),
    (1536, 2048),
    (1620, 2160),
    (1640, 2360),
    (1668, 2224),
    (1668, 2388),
    (2048, 2732),
];

fn screen_size(w: u32, h: u32) -> bool {
    SCREEN_SIZES.iter().any(|&(a, b)| (a, b) == (w, h) || (b, a) == (w, h))
}

/// Longest side in pixels under which an image is an icon, not a photo.
pub const TINY: u32 = 256;

#[derive(Clone, Debug, Default)]
pub struct Signals {
    pub sharpness: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub dhash: String,
    pub category: &'static str,
    pub confidence: f64,
    pub reason: String,
}

/// Grayscale copy no larger than `size` on its longest side.
pub fn gray(img: &RgbImage, size: u32) -> GrayImage {
    let small = crate::media::shrink(img.clone(), size);
    image::DynamicImage::ImageRgb8(small).into_luma8()
}

/// Variance of the Laplacian over the sharpest tiles of a 4×4 grid.
///
/// Taking the best tiles instead of the whole frame keeps portraits with a blurred background (sharp subject)
/// from being flagged as blurry.
pub fn sharpness(g: &GrayImage) -> f64 {
    let (w, h) = (g.width() as usize, g.height() as usize);
    if w < 8 || h < 8 {
        return 0.0;
    }
    let px = g.as_raw();
    let at = |x: usize, y: usize| px[y * w + x] as f64;
    let (lw, lh) = (w - 2, h - 2);
    let mut sums = [[0.0f64; 3]; 16]; // per tile: n, sum, sum of squares
    for y in 0..lh {
        let ty = (y * 4 / lh).min(3);
        for x in 0..lw {
            let (cx, cy) = (x + 1, y + 1);
            let lap = -4.0 * at(cx, cy) + at(cx, cy - 1) + at(cx, cy + 1) + at(cx - 1, cy) + at(cx + 1, cy);
            let t = &mut sums[ty * 4 + (x * 4 / lw).min(3)];
            t[0] += 1.0;
            t[1] += lap;
            t[2] += lap * lap;
        }
    }
    let mut vars: Vec<f64> =
        sums.iter().map(|[n, s, s2]| if *n > 0.0 { s2 / n - (s / n).powi(2) } else { 0.0 }).collect();
    vars.sort_by(|a, b| b.total_cmp(a));
    vars[..3].iter().sum::<f64>() / 3.0
}

/// 64-bit difference hash, as 16 hex digits.
pub fn dhash(img: &RgbImage) -> String {
    let small = image::imageops::resize(
        &image::DynamicImage::ImageRgb8(img.clone()).into_luma8(),
        9,
        8,
        image::imageops::FilterType::Triangle,
    );
    let mut bits: u64 = 0;
    for y in 0..8 {
        for x in 0..8 {
            bits = (bits << 1) | (small.get_pixel(x + 1, y)[0] > small.get_pixel(x, y)[0]) as u64;
        }
    }
    format!("{bits:016x}")
}

pub fn hamming(a: &str, b: &str) -> u32 {
    match (u64::from_str_radix(a, 16), u64::from_str_radix(b, 16)) {
        (Ok(a), Ok(b)) => (a ^ b).count_ones(),
        _ => 64,
    }
}

pub fn screenshot_score(name: &str, info: &MediaInfo, lang: &str) -> (f64, String) {
    if SCREENSHOT_NAME.is_match(name) {
        return (0.97, tr(lang, "file name says screenshot", &[]));
    }
    if info.user_comment.to_lowercase().contains("screenshot") {
        return (0.98, tr(lang, "metadata marks it as a screenshot", &[]));
    }
    let no_camera = info.camera.is_empty();
    if no_camera && screen_size(info.width, info.height) {
        let conf = if info.fmt == "png" { 0.85 } else { 0.7 };
        return (
            conf,
            tr(lang, "exact screen size {w}×{h}, no camera data", &[("w", &info.width), ("h", &info.height)]),
        );
    }
    if no_camera && info.fmt == "png" && info.date_source != "exif" {
        return (0.55, tr(lang, "PNG without camera metadata", &[]));
    }
    (0.0, String::new())
}

pub fn analyse(img: &RgbImage, name: &str, info: &MediaInfo, blur_sensitivity: f64, lang: &str) -> Signals {
    let g = gray(img, 512);
    let n = g.len() as f64;
    let mean = g.iter().map(|&p| p as f64).sum::<f64>() / n;
    let var = g.iter().map(|&p| (p as f64 - mean).powi(2)).sum::<f64>() / n;
    let mut sig = Signals {
        sharpness: sharpness(&g),
        brightness: mean,
        contrast: var.sqrt(),
        dhash: dhash(img),
        ..Default::default()
    };
    let longest = (if info.width > 0 { info.width } else { img.width() }).max(if info.height > 0 {
        info.height
    } else {
        img.height()
    });
    if longest < TINY {
        sig.category = "junk";
        sig.confidence = 0.96;
        sig.reason = tr(
            lang,
            "tiny image ({w}×{h}): icon, sticker or leftover thumbnail",
            &[("w", &img.width()), ("h", &img.height())],
        );
        return sig;
    }
    let (shot, why) = screenshot_score(name, info, lang);
    if shot >= 0.5 {
        (sig.category, sig.confidence, sig.reason) = ("screenshot", shot, why);
        return sig;
    }
    if sig.contrast < 6.0 && (sig.brightness < 25.0 || sig.brightness > 245.0) {
        sig.category = "accidental";
        sig.confidence = 0.85;
        sig.reason = tr(lang, "almost uniform frame (black, white or covered)", &[]);
        return sig;
    }
    // Thresholds measured on 512 px grayscale: real photos sit well above 150, missed-focus shots below 25.
    let (hard, soft) = (18.0 * blur_sensitivity, 45.0 * blur_sensitivity);
    let s = format!("{:.0}", sig.sharpness);
    if sig.sharpness < hard {
        (sig.category, sig.confidence) = ("blurry", 0.85);
        sig.reason = tr(lang, "very low sharpness ({s})", &[("s", &s)]);
    } else if sig.sharpness < soft {
        (sig.category, sig.confidence) = ("blurry", 0.55);
        sig.reason = tr(lang, "low sharpness ({s})", &[("s", &s)]);
    } else {
        let confident = !info.camera.is_empty() && info.date_source == "exif";
        sig.category = "photo";
        sig.confidence = if confident { 0.75 } else { 0.5 };
        sig.reason = tr(lang, if confident { "camera photo, sharp" } else { "no strong signal" }, &[]);
    }
    sig
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(w: u32, h: u32, seed: u64) -> RgbImage {
        let mut rng = fastrand::Rng::with_seed(seed);
        RgbImage::from_fn(w, h, |_, _| {
            let v = rng.u8(..);
            image::Rgb([v, v / 2, 255 - v])
        })
    }

    #[test]
    fn sharp_blurry_and_uniform() {
        let info = MediaInfo {
            width: 1600,
            height: 1200,
            camera: "Canon EOS R5".into(),
            date_source: "exif",
            ..Default::default()
        };
        let sharp = analyse(&noisy(1600, 1200, 1), "IMG_0001.JPG", &info, 1.0, "en");
        assert_eq!(sharp.category, "photo");
        assert!(sharp.sharpness > 150.0, "{}", sharp.sharpness);
        let smooth = RgbImage::from_fn(1600, 1200, |x, _| image::Rgb([(x / 7) as u8, 90, 120]));
        assert_eq!(analyse(&smooth, "IMG_0002.JPG", &info, 1.0, "en").category, "blurry");
        let black = RgbImage::from_pixel(1600, 1200, image::Rgb([3, 3, 3]));
        assert_eq!(analyse(&black, "IMG_0003.JPG", &info, 1.0, "en").category, "accidental");
        let icon = MediaInfo { width: 64, height: 64, ..Default::default() };
        assert_eq!(analyse(&noisy(64, 64, 2), "x.png", &icon, 1.0, "en").category, "junk");
        let shot = MediaInfo { width: 1179, height: 2556, fmt: "png".into(), ..Default::default() };
        assert_eq!(analyse(&noisy(600, 1300, 3), "IMG_1234.PNG", &shot, 1.0, "en").category, "screenshot");
        assert_eq!(analyse(&noisy(800, 600, 3), "Capture d’écran 2024.png", &info, 1.0, "fr").category, "screenshot");
    }

    #[test]
    fn dhash_is_stable_under_resizing() {
        let img = noisy(64, 48, 7);
        let a = dhash(&image::imageops::resize(&img, 640, 480, image::imageops::FilterType::Triangle));
        let b = dhash(&image::imageops::resize(&img, 320, 240, image::imageops::FilterType::Triangle));
        assert!(hamming(&a, &b) <= 6, "{a} {b}");
        assert!(hamming(&a, &dhash(&noisy(64, 48, 8))) > 10);
    }
}
