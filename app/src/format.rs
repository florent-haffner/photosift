//! Numbers, sizes, dates and durations the way each language writes them.

use crate::i18n::is_french;

pub fn num(n: i64) -> String {
    let digits = n.abs().to_string();
    let sep = if is_french() { '\u{202f}' } else { ',' };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn bytes(b: i64) -> String {
    let units = if is_french() { ["o", "Ko", "Mo", "Go", "To"] } else { ["B", "KB", "MB", "GB", "TB"] };
    if b <= 0 {
        return format!("0 {}", units[0]);
    }
    let i = ((b as f64).log(1000.0).floor() as usize).min(4);
    let v = b as f64 / 1000f64.powi(i as i32);
    let s = if i > 1 { format!("{v:.1}") } else { format!("{v:.0}") };
    let s = if is_french() { s.replace('.', ",") } else { s };
    format!("{s} {}", units[i])
}

pub fn duration(s: f64) -> String {
    if s < 60.0 {
        format!("{} s", s.round().max(1.0))
    } else if s < 3600.0 {
        format!("{} min", (s / 60.0).round())
    } else {
        let h = format!("{:.1}", s / 3600.0);
        format!("{} h", if is_french() { h.replace('.', ",") } else { h })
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
