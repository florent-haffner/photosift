//! Reading media: type detection, capture date, EXIF facts, decoding at working size, thumbnails, video frames.

use std::path::Path;

use crate::camera;

mod dates;
mod images;
mod metadata;
mod video;

pub use dates::*;
pub use images::*;
pub use metadata::*;
pub use video::*;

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
    } else if camera::RAW_FORMATS.iter().any(|(e, _)| *e == ext) {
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

#[cfg(test)]
mod tests {
    use chrono::NaiveDateTime;
    use image::RgbImage;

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
