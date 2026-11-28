//! A small synthetic photo library with every case the pipeline must handle, and a stand-in for Claude.

#![allow(dead_code)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use image::{Rgb, RgbImage};
use photosift_core::media::jpeg_bytes;
use photosift_core::vision::{Runner, Verdict, VisionItem};

/// A JPEG APP1 segment with Make, Model and DateTimeOriginal.
pub fn exif_app1(make: &str, model: &str, date: &str) -> Vec<u8> {
    fn ascii(s: &str) -> Vec<u8> {
        let mut v = s.as_bytes().to_vec();
        v.push(0);
        v
    }
    let (make, model, date) = (ascii(make), ascii(model), ascii(date));
    // layout: header(8) | IFD0: 3 entries (2+36+4=42) | ExifIFD: 1 entry (2+12+4=18) | data
    let ifd0 = 8u32;
    let exif_ifd = ifd0 + 42;
    let data = exif_ifd + 18;
    let mut t = b"II*\0".to_vec();
    t.extend(ifd0.to_le_bytes());
    let entry = |t: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32| {
        t.extend(tag.to_le_bytes());
        t.extend(kind.to_le_bytes());
        t.extend(count.to_le_bytes());
        t.extend(value.to_le_bytes());
    };
    t.extend(3u16.to_le_bytes());
    entry(&mut t, 0x010F, 2, make.len() as u32, data);
    entry(&mut t, 0x0110, 2, model.len() as u32, data + make.len() as u32);
    entry(&mut t, 0x8769, 4, 1, exif_ifd);
    t.extend(0u32.to_le_bytes());
    t.extend(1u16.to_le_bytes());
    entry(&mut t, 0x9003, 2, date.len() as u32, data + (make.len() + model.len()) as u32);
    t.extend(0u32.to_le_bytes());
    t.extend(&make);
    t.extend(&model);
    t.extend(&date);
    let mut seg = vec![0xFF, 0xE1];
    seg.extend(((t.len() + 8) as u16).to_be_bytes());
    seg.extend(b"Exif\0\0");
    seg.extend(t);
    seg
}

pub fn camera_jpeg(img: &RgbImage, date: &str) -> Vec<u8> {
    let plain = jpeg_bytes(img, 88).unwrap();
    let mut out = plain[..2].to_vec();
    out.extend(exif_app1("Apple", "iPhone 15 Pro", date));
    out.extend(&plain[2..]);
    out
}

/// A sharp "photo": random texture with some large shapes, deterministic per seed.
pub fn photo(w: u32, h: u32, seed: u64) -> RgbImage {
    let mut rng = fastrand::Rng::with_seed(seed);
    let (cx, cy) = (rng.u32(0..w), rng.u32(0..h));
    RgbImage::from_fn(w, h, |x, y| {
        let n = rng.u8(..) / 3;
        let inside = (x as i64 - cx as i64).pow(2) + (y as i64 - cy as i64).pow(2) < (w as i64 / 4).pow(2);
        let base = if inside { [200u8, 120, 60] } else { [40, 90, 150] };
        Rgb([base[0].saturating_add(n), base[1].saturating_add(n), base[2].saturating_add(n)])
    })
}

pub fn write(root: &Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

/// rel paths of the library and what a perfect sort says about them.
pub fn build_library(root: &Path) {
    let sharp = photo(1600, 1200, 1);
    write(root, "DCIM/100APPLE/IMG_1000.JPG", &camera_jpeg(&sharp, "2024:03:01 10:00:00"));
    let mut burst = sharp.clone();
    for p in burst.pixels_mut().step_by(97) {
        p[0] = p[0].wrapping_add(3);
    }
    let burst = image::imageops::blur(&burst, 1.2);
    write(root, "DCIM/100APPLE/IMG_1001.JPG", &camera_jpeg(&burst, "2024:03:01 10:00:04"));
    let soft = RgbImage::from_fn(1600, 1200, |x, y| Rgb([(x / 7) as u8, (y / 6) as u8, 120]));
    write(root, "DCIM/100APPLE/IMG_1100.JPG", &camera_jpeg(&soft, "2024:03:05 18:30:00"));
    let black = RgbImage::from_pixel(1600, 1200, Rgb([4, 4, 5]));
    write(root, "DCIM/100APPLE/IMG_1500.JPG", &camera_jpeg(&black, "2024:04:01 09:00:00"));
    let mut png = vec![];
    photo(1179, 2556, 9).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    write(root, "Screenshots/Screenshot 2024-03-02 at 10.11.12.png", &png);
    write(root, "Backup/IMG_1000.JPG", &std::fs::read(root.join("DCIM/100APPLE/IMG_1000.JPG")).unwrap());
    let mut icon = vec![];
    photo(64, 64, 3).write_to(&mut std::io::Cursor::new(&mut icon), image::ImageFormat::Png).unwrap();
    write(root, "Stickers/icon.png", &icon);
    write(root, "DCIM/100APPLE/empty.JPG", b"");
    write(root, "WhatsApp/IMG-20240305-WA0001.jpg", &jpeg_bytes(&photo(1024, 1024, 5), 80).unwrap());
    // a RAW + JPEG pair: a TIFF-like file that embeds a full-size preview
    let shot = photo(1600, 1067, 11);
    write(root, "DCIM/100CANON/IMG_2000.JPG", &camera_jpeg(&shot, "2023:07:14 21:00:00"));
    let mut raw = b"II*\x00\x08\x00\x00\x00".to_vec();
    raw.extend(vec![0u8; 512]);
    raw.extend(jpeg_bytes(&shot, 90).unwrap());
    write(root, "DCIM/100CANON/IMG_2000.CR2", &raw);
    write(root, "notes.txt", b"not a photo");
}

/// Claude stand-in: decides from the file name in the hint, records what it was sent.
#[derive(Default)]
pub struct FakeClaude {
    pub sent: Mutex<Vec<i64>>,
}

impl Runner for FakeClaude {
    fn classify(
        &self,
        batch: &[VisionItem],
        _ask: &photosift_core::vision::Ask,
    ) -> anyhow::Result<(Vec<Verdict>, f64)> {
        let mut out = vec![];
        for item in batch {
            self.sent.lock().unwrap().push(item.id);
            let (category, confidence) = if item.hint.contains("Screenshot") {
                ("screenshot", 0.97)
            } else if item.hint.contains("WA0001") {
                ("meme", 0.9)
            } else if item.hint.contains("IMG_1100") {
                ("blurry", 0.9)
            } else if item.hint.contains("IMG_1500") {
                ("accidental", 0.95)
            } else {
                ("photo", 0.9)
            };
            out.push(Verdict {
                id: item.id,
                category: category.into(),
                confidence,
                reason: format!("fake verdict: {category}"),
                caption: "a test image".into(),
            });
        }
        Ok((out, 0.0))
    }

    fn status(&self) -> serde_json::Value {
        serde_json::json!({"ok": true, "subscription": true})
    }
}

pub fn fake() -> Arc<FakeClaude> {
    Arc::new(FakeClaude::default())
}
