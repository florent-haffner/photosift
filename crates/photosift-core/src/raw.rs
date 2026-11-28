//! Camera RAW files: metadata and a preview image, without demosaicing.
//!
//! Covers the formats of the last 15 years from the three big brands, plus the other common ones:
//! - Canon: CR2, CR3 (EOS M50 / R and later), CRW
//! - Nikon: NEF (DSLRs and Z mirrorless), NRW
//! - Sony: ARW, SR2, SRF
//! - also DNG, ORF, RW2, RAF, PEF
//!
//! Metadata comes from our own small reader (TIFF structure for CR2/NEF/ARW/…, ISO-BMFF boxes for CR3). The
//! preview is the largest JPEG the camera embeds in the file (full size or close on modern bodies). On macOS,
//! ImageIO decodes what has no usable embedded JPEG.

use std::io::Cursor;

use image::RgbImage;

use crate::media::{self, ExifFacts, MediaInfo};

pub const RAW_FORMATS: &[(&str, &str)] = &[
    ("cr2", "Canon"),
    ("cr3", "Canon"),
    ("crw", "Canon"),
    ("nef", "Nikon"),
    ("nrw", "Nikon"),
    ("arw", "Sony"),
    ("sr2", "Sony"),
    ("srf", "Sony"),
    ("dng", ""),
    ("orf", "Olympus"),
    ("rw2", "Panasonic"),
    ("raf", "Fujifilm"),
    ("pef", "Pentax"),
];

const CANON_UUID: [u8; 16] =
    [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];

/// "NIKON CORPORATION" + "NIKON Z 6_2" → "NIKON Z 6_2"; "Canon" + "Canon EOS R5" → "Canon EOS R5".
pub fn camera_name(make: &str, model: &str) -> String {
    let (make, model) = (make.trim_matches(['\0', ' ']), model.trim_matches(['\0', ' ']));
    if make.is_empty() {
        return model.to_string();
    }
    if model.is_empty() {
        return make.to_string();
    }
    let brand = make.split_whitespace().next().unwrap_or(make);
    if model.to_lowercase().starts_with(&brand.to_lowercase()) {
        model.to_string()
    } else {
        let mut title = brand.to_lowercase();
        if let Some(first) = title.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        format!("{title} {model}")
    }
}

fn tiff_facts(tiff: &[u8]) -> Option<ExifFacts> {
    let exif = exif::Reader::new().read_raw(tiff.to_vec()).ok()?;
    Some(media::exif_facts(&exif))
}

/// Collect the Canon CMT1..CMT4 metadata boxes of a CR3 (ISO base media file).
fn cr3_boxes(data: &[u8], start: usize, end: usize, depth: u32, found: &mut Vec<([u8; 4], (usize, usize))>) {
    let mut pos = start;
    while pos + 8 <= end && depth < 6 {
        let mut size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
        let mut header = 8;
        if size == 1 && pos + 16 <= end {
            size = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().unwrap()) as usize;
            header = 16;
        } else if size == 0 {
            size = end - pos;
        }
        if size < header || pos + size > end {
            break;
        }
        let body = pos + header;
        match &kind {
            b"CMT1" | b"CMT2" | b"CMT3" | b"CMT4" => found.push((kind, (body, pos + size))),
            b"uuid" => {
                if data.get(body..body + 16) == Some(&CANON_UUID[..]) {
                    cr3_boxes(data, body + 16, pos + size, depth + 1, found);
                }
            }
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => cr3_boxes(data, body, pos + size, depth + 1, found),
            _ => {}
        }
        pos += size;
    }
}

/// Make, model, capture date and orientation of a RAW file, from its own metadata.
pub fn read_metadata(data: &[u8]) -> ExifFacts {
    let head = &data[..data.len().min(16 << 20)];
    if head.len() < 12 {
        return ExifFacts { orientation: 1, ..Default::default() };
    }
    let tiff_magic = [&b"II*\0"[..], b"MM\0*", b"IIRO", b"IIU\0"];
    let mut facts = if tiff_magic.contains(&&head[..4]) {
        // TIFF family: CR2, NEF, ARW, DNG, ORF, RW2, PEF…
        let mut tiff = head.to_vec();
        if &tiff[..4] == b"IIRO" || &tiff[..4] == b"IIU\0" {
            tiff[..4].copy_from_slice(b"II*\0");
        }
        tiff_facts(&tiff)
    } else if &head[4..8] == b"ftyp" && matches!(&head[8..12], b"crx " | b"cr3 ") {
        let mut boxes = vec![];
        let end = head.len().min(4 << 20);
        cr3_boxes(head, 0, end, 0, &mut boxes);
        let get = |k: &[u8; 4]| boxes.iter().find(|(n, _)| n == k).map(|(_, (a, b))| &head[*a..*b]);
        let base = get(b"CMT1").and_then(tiff_facts);
        let sub = get(b"CMT2").and_then(|t| exif::Reader::new().read_raw(t.to_vec()).ok());
        base.map(|mut f| {
            if let Some(sub) = sub {
                let s = media::exif_facts(&sub);
                f.taken_at = s.taken_at.or(f.taken_at);
            }
            f
        })
    } else {
        None
    };
    // CMT2 / sub-IFD dates are read by exif_facts when present; also try the EXIF of the embedded JPEG (RAF).
    if facts.as_ref().is_none_or(|f| f.taken_at.is_none())
        && let Some((pos, _, _)) = largest_embedded_jpeg(data)
        && let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(&data[pos..]))
    {
        let j = media::exif_facts(&exif);
        let f = facts.get_or_insert_with(Default::default);
        f.taken_at = f.taken_at.or(j.taken_at);
        if f.make.is_empty() {
            (f.make, f.model) = (j.make, j.model);
        }
    }
    let mut f = facts.unwrap_or_default();
    if f.orientation == 0 {
        f.orientation = 1;
    }
    f
}

/// Size of a baseline or progressive JPEG starting at `pos` (lossless JPEG, used for raw data, is skipped).
fn jpeg_size(data: &[u8], pos: usize) -> Option<(u32, u32)> {
    let mut p = pos + 2;
    for _ in 0..64 {
        if p + 9 > data.len() || data[p] != 0xFF {
            return None;
        }
        let marker = data[p + 1];
        if marker == 0xFF {
            p += 1;
            continue;
        }
        let len = u16::from_be_bytes([data[p + 2], data[p + 3]]) as usize;
        match marker {
            0xC0..=0xC2 => {
                let h = u16::from_be_bytes([data[p + 5], data[p + 6]]) as u32;
                let w = u16::from_be_bytes([data[p + 7], data[p + 8]]) as u32;
                return (w > 0 && h > 0).then_some((w, h));
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xDA | 0xD9 => return None,
            _ => p += 2 + len,
        }
    }
    None
}

/// (offset, width, height) of the largest JPEG embedded in the file.
pub fn largest_embedded_jpeg(data: &[u8]) -> Option<(usize, u32, u32)> {
    let mut best: Option<(usize, u32, u32)> = None;
    let mut pos = 0;
    let mut tries = 0;
    while tries < 64 {
        let Some(found) = memfind(&data[pos..], &[0xFF, 0xD8, 0xFF]) else { break };
        let at = pos + found;
        tries += 1;
        if let Some((w, h)) = jpeg_size(data, at)
            && best.is_none_or(|(_, bw, bh)| (w as u64 * h as u64) > (bw as u64 * bh as u64))
        {
            best = Some((at, w, h));
        }
        pos = at + 3;
    }
    best
}

fn memfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    memchr::memmem::find(hay, needle)
}

/// RAW counterpart of `media::read_image`: preview from the embedded JPEG, metadata from the RAW itself.
pub fn read_raw(data: &[u8]) -> (Option<RgbImage>, MediaInfo) {
    let meta = read_metadata(data);
    let mut info = MediaInfo {
        fmt: "raw".into(),
        camera: camera_name(&meta.make, &meta.model),
        date_source: "mtime",
        orientation: meta.orientation,
        ..Default::default()
    };
    if meta.taken_at.is_some() {
        info.taken_at = meta.taken_at;
        info.date_source = "exif";
    }
    let mut img = None;
    if let Some((pos, _, _)) = largest_embedded_jpeg(data)
        && let Ok((preview, _, _)) = media::decode_jpeg(&data[pos..], media::WORKING_SIZE)
    {
        // Embedded previews often carry no orientation of their own: use the RAW's.
        let own = exif::Reader::new()
            .read_from_container(&mut Cursor::new(&data[pos..data.len().min(pos + 256 * 1024)]))
            .ok()
            .and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)));
        img = Some(media::orient(preview, own.unwrap_or(meta.orientation)));
    }
    #[cfg(target_os = "macos")]
    if img.is_none()
        && let Some((preview, _, _)) = crate::imageio::decode(data, media::WORKING_SIZE)
    {
        img = Some(preview);
    }
    if let Some(i) = &img {
        (info.width, info.height) = (i.width(), i.height());
    }
    (img, info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_names() {
        assert_eq!(camera_name("NIKON CORPORATION", "NIKON Z 6_2"), "NIKON Z 6_2");
        assert_eq!(camera_name("Canon", "Canon EOS R5"), "Canon EOS R5");
        assert_eq!(camera_name("SONY", "ILCE-7M3"), "Sony ILCE-7M3");
        assert_eq!(camera_name("", "X"), "X");
    }

    #[test]
    fn finds_the_largest_embedded_preview() {
        let small = media::jpeg_bytes(&RgbImage::new(160, 120), 70).unwrap();
        let big = media::jpeg_bytes(&RgbImage::from_pixel(1600, 1067, image::Rgb([120, 80, 40])), 70).unwrap();
        let mut file = b"II*\x00\x08\x00\x00\x00".to_vec();
        file.extend_from_slice(&[0; 64]);
        file.extend_from_slice(&small);
        file.extend_from_slice(&[0; 99]);
        let at = file.len();
        file.extend_from_slice(&big);
        assert_eq!(largest_embedded_jpeg(&file), Some((at, 1600, 1067)));
        let (img, info) = read_raw(&file);
        assert_eq!(img.unwrap().width(), 1280);
        assert_eq!(info.fmt, "raw");
    }
}
