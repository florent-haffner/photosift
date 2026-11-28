//! What is known about a file: size, camera, software, EXIF facts.

use std::io::Cursor;

use chrono::NaiveDateTime;

use super::*;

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

pub(super) fn read_exif(data: &[u8]) -> Option<ExifFacts> {
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(data)).ok()?;
    Some(exif_facts(&exif))
}
