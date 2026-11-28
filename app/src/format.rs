//! Numbers, sizes, dates and durations the way each language writes them.

use crate::i18n::{is_french, lang};

pub fn num(n: i64) -> String {
    photosift_core::i18n::num(lang(), n)
}

pub fn bytes(b: i64) -> String {
    photosift_core::i18n::bytes(lang(), b)
}

pub fn duration(s: f64) -> String {
    if s < 60.0 {
        format!("{} s", s.round().max(1.0))
    } else if s < 3600.0 {
        format!("{} min", (s / 60.0).round())
    } else {
        format!("{} h", photosift_core::i18n::decimal(lang(), s / 3600.0, 1))
    }
}

const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month(m: usize) -> &'static str {
    let m = m.clamp(1, 12) - 1;
    if is_french() { MONTHS_FR[m] } else { MONTHS_EN[m] }
}

/// "14 mars 2024, 10:00" / "March 14, 2024, 10:00" from an ISO timestamp.
pub fn date(iso: &str) -> String {
    let n = |a: usize, b: usize| iso.get(a..b).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
    if iso.len() < 10 {
        return "—".into();
    }
    let (y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    let time = iso.get(11..16).unwrap_or("");
    let day = if is_french() { format!("{d} {} {y}", month(m)) } else { format!("{} {d}, {y}", month(m)) };
    if time.is_empty() { day } else { format!("{day}, {time}") }
}

/// A review period ("2024", "2024-03", "2024-03-14") as a heading.
pub fn period(p: &str) -> String {
    if p == "unknown" {
        return crate::i18n::t("unknown");
    }
    let parts: Vec<&str> = p.split('-').collect();
    match parts.as_slice() {
        [y, m, d] => {
            let (m, d) = (m.parse().unwrap_or(1), d.trim_start_matches('0'));
            if is_french() { format!("{d} {} {y}", month(m)) } else { format!("{} {d}, {y}", month(m)) }
        }
        [_, m] => {
            let name = month(m.parse().unwrap_or(1));
            let mut c = name.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
        _ => p.to_string(),
    }
}

/// The last component of a path, for titles.
pub fn folder_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(path).to_string()
}
