//! What the user already said about a photo in their editor, read from its XMP metadata: a `.xmp` sidecar next to a
//! RAW (Lightroom, Camera Raw, Bridge, Capture One, darktable), or the packet embedded in a JPEG, TIFF, DNG or HEIC.
//!
//! Only the user's own choices are read: the star rating (−1 = rejected), the colour label, and whether Adobe's
//! develop settings differ from an untouched photo. The develop settings themselves are not applied: previews stay
//! the camera's rendering.

use std::sync::LazyLock;

use regex::Regex;

use crate::media;
use crate::sources::Source;

/// How much of a JPEG / DNG / HEIC is searched for an embedded packet (it sits in the first segments).
const HEAD: usize = 512 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// −1 (rejected) to 5; `None` when the file carries no rating.
    pub rating: Option<i64>,
    pub label: Option<String>,
    /// Exposure, tone, colour, crop or local corrections were changed in Lightroom / Camera Raw.
    pub edited: bool,
    /// The editor that wrote the metadata, shortened ("Lightroom", "Capture One"…).
    pub tool: Option<String>,
}

impl Facts {
    pub fn is_empty(&self) -> bool {
        self.rating.is_none() && self.label.is_none() && !self.edited
    }

    /// The user's decision, when their editor already holds one: rejected → delete; rated or edited → keep.
    pub fn decision(&self) -> Option<&'static str> {
        match self.rating {
            Some(r) if r < 0 => Some("delete"),
            Some(r) if r > 0 => Some("keep"),
            _ if self.edited => Some("keep"),
            _ => None,
        }
    }
}

/// SQL for "the editor's metadata decides" (rated, rejected or edited): Claude and the pre-sorting skip those.
pub(crate) const DECIDED_SQL: &str = "(COALESCE(xmp_rating, 0) != 0 OR COALESCE(xmp_edited, 0) = 1)";

/// Adobe develop settings that are 0 on an untouched photo.
const ZERO_SETTINGS: &[&str] = &[
    "Exposure2012",
    "Contrast2012",
    "Highlights2012",
    "Shadows2012",
    "Whites2012",
    "Blacks2012",
    "Texture",
    "Clarity2012",
    "Dehaze",
    "Vibrance",
    "Saturation",
    "IncrementalTemperature",
    "IncrementalTint",
    "PostCropVignetteAmount",
    "GrainAmount",
];

/// Local corrections: their presence alone means the photo was worked on.
const LOCAL_CORRECTIONS: &[&str] = &[
    "crs:RetouchAreas",
    "crs:MaskGroupBasedCorrections",
    "crs:PaintBasedCorrections",
    "crs:GradientBasedCorrections",
    "crs:CircularGradientBasedCorrections",
];

fn value<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    // attribute form `ns:Name="v"` (Adobe) or element form `<ns:Name>v</ns:Name>` (darktable, Capture One)
    let attr = format!("{name}=\"");
    if let Some(i) = xml.find(&attr) {
        let rest = &xml[i + attr.len()..];
        return rest.find('"').map(|j| &rest[..j]);
    }
    let open = format!("<{name}>");
    let i = xml.find(&open)?;
    let rest = &xml[i + open.len()..];
    rest.find('<').map(|j| rest[..j].trim())
}

static PACKET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<x:xmpmeta.*?</x:xmpmeta>").unwrap());

/// The facts of one XMP packet (or any text that contains one).
pub fn parse(xml: &str) -> Facts {
    let num = |k: &str| value(xml, k).and_then(|v| v.trim().parse::<f64>().ok());
    let rating = num("xmp:Rating").map(|r| r.round() as i64).filter(|r| (-1..=5).contains(r));
    let label = value(xml, "xmp:Label").map(str::trim).filter(|l| !l.is_empty()).map(str::to_string);
    let edited = ZERO_SETTINGS.iter().any(|k| num(&format!("crs:{k}")).is_some_and(|v| v != 0.0))
        || value(xml, "crs:HasCrop").is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || value(xml, "crs:WhiteBalance").is_some_and(|v| v != "As Shot")
        || LOCAL_CORRECTIONS.iter().any(|k| xml.contains(&format!("<{k}>")));
    let tool = value(xml, "xmp:CreatorTool").map(short_tool);
    Facts { rating, label, edited, tool }
}

fn short_tool(t: &str) -> String {
    for (needle, name) in [
        ("Lightroom", "Lightroom"),
        ("Camera Raw", "Camera Raw"),
        ("Bridge", "Bridge"),
        ("Capture One", "Capture One"),
        ("darktable", "darktable"),
        ("digiKam", "digiKam"),
        ("Photoshop", "Photoshop"),
    ] {
        if t.contains(needle) {
            return name.to_string();
        }
    }
    t.split(['(', '\u{0}']).next().unwrap_or(t).trim().chars().take(40).collect()
}

/// The sidecar of a media file, as a relative path: `IMG_1.xmp` (Adobe, Capture One) or `IMG_1.NEF.xmp` (darktable).
/// `IMG_1.xmp` is only a RAW's: next to a RAW + JPEG pair it belongs to the RAW (Adobe embeds a JPEG's XMP).
pub fn sidecar(source: &Source, rel: &str) -> Option<String> {
    let (stem, _) = rel.rsplit_once('.')?;
    let mut candidates = vec![format!("{rel}.xmp"), format!("{rel}.XMP")];
    if media::kind_of(rel) == Some("raw") {
        candidates.splice(0..0, [format!("{stem}.xmp"), format!("{stem}.XMP")]);
    }
    candidates.into_iter().find(|c| source.exists(c))
}

/// Where a sidecar goes when its media file moves from `rel` to `new_rel` (keeps its naming style).
pub fn sidecar_dest(rel: &str, sidecar: &str, new_rel: &str) -> String {
    let ext = sidecar.rsplit_once('.').map(|(_, e)| e).unwrap_or("xmp");
    if sidecar.len() > rel.len() && sidecar.starts_with(rel) {
        format!("{new_rel}.{ext}")
    } else {
        let stem = new_rel.rsplit_once('.').map(|(s, _)| s).unwrap_or(new_rel);
        format!("{stem}.{ext}")
    }
}

/// The editor's facts about a media file: its sidecar first, else the packet embedded in the file itself.
pub fn read(source: &Source, rel: &str, kind: &str) -> Facts {
    if let Some(side) = sidecar(source, rel)
        && let Ok(data) = source.read(&side)
    {
        return parse(&String::from_utf8_lossy(&data));
    }
    if kind == "video" {
        return Facts::default();
    }
    let Ok(head) = source.read_head(rel, HEAD) else { return Facts::default() };
    match memchr::memmem::find(&head, b"<x:xmpmeta") {
        Some(start) => {
            let text = String::from_utf8_lossy(&head[start..]);
            PACKET.find(&text).map(|m| parse(m.as_str())).unwrap_or_default()
        }
        None => Facts::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHTROOM: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF><rdf:Description
        xmp:CreatorTool="Adobe Photoshop Lightroom Classic 13.0 (Macintosh)" xmp:Rating="3" xmp:Label="Red"
        crs:WhiteBalance="As Shot" crs:Exposure2012="+0.35" crs:Contrast2012="0" crs:HasCrop="False"/>
        </rdf:RDF></x:xmpmeta>"#;

    #[test]
    fn reads_lightroom_sidecars() {
        let f = parse(LIGHTROOM);
        assert_eq!(f.rating, Some(3));
        assert_eq!(f.label.as_deref(), Some("Red"));
        assert!(f.edited);
        assert_eq!(f.tool.as_deref(), Some("Lightroom"));
        assert_eq!(f.decision(), Some("keep"));
    }

    #[test]
    fn untouched_and_rejected() {
        let untouched =
            parse(r#"crs:WhiteBalance="As Shot" crs:Exposure2012="0.00" crs:HasCrop="False" xmp:Rating="0""#);
        assert!(!untouched.edited);
        assert_eq!(untouched.decision(), None);
        let rejected = parse(r#"<xmp:Rating>-1</xmp:Rating>"#);
        assert_eq!(rejected.decision(), Some("delete"));
        let cropped = parse(r#"crs:HasCrop="True""#);
        assert!(cropped.edited);
    }

    #[test]
    fn sidecars_follow_their_photo() {
        assert_eq!(sidecar_dest("a/DSC_1.NEF", "a/DSC_1.xmp", "T/a/DSC_1 (1).NEF"), "T/a/DSC_1 (1).xmp");
        assert_eq!(
            sidecar_dest("a/DSC_1.NEF", "a/DSC_1.NEF.xmp", "2024/2024-03/DSC_1.NEF"),
            "2024/2024-03/DSC_1.NEF.xmp"
        );
    }

    #[test]
    fn finds_sidecars_and_embedded_packets() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("DSC_1.NEF"), b"raw").unwrap();
        std::fs::write(dir.path().join("DSC_1.xmp"), LIGHTROOM).unwrap();
        let mut jpeg = b"\xff\xd8\xff\xe1\x00\x10http://ns.adobe.com/xap/1.0/\x00".to_vec();
        jpeg.extend_from_slice(br#"<x:xmpmeta><rdf:Description xmp:Rating="-1"/></x:xmpmeta>"#);
        std::fs::write(dir.path().join("IMG_2.jpg"), jpeg).unwrap();
        let src = Source::open(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(read(&src, "DSC_1.NEF", "raw").rating, Some(3));
        assert_eq!(read(&src, "IMG_2.jpg", "image").rating, Some(-1));
        assert!(read(&src, "nothing.jpg", "image").is_empty());
        // the RAW's sidecar is not the JPEG's of the same pair
        std::fs::write(dir.path().join("DSC_1.JPG"), b"jpeg").unwrap();
        assert!(read(&src, "DSC_1.JPG", "image").is_empty());
    }
}
