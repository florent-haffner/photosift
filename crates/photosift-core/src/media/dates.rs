//! Capture dates from file names, EXIF text and timestamps.

use std::path::Path;
use std::sync::LazyLock;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use regex::Regex;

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

pub(super) fn parse_exif_date(text: &str) -> Option<NaiveDateTime> {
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
