//! Cameras: the RAW formats each brand writes, and the camera name shown to the user.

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
}
