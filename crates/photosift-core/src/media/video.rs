//! Videos through ffprobe and ffmpeg: metadata and a representative frame.

use std::path::Path;

use chrono::{DateTime, Local};
use image::RgbImage;

use crate::tools;

use super::*;

pub fn probe_video(path: &Path) -> MediaInfo {
    let mut info = MediaInfo { date_source: "mtime", orientation: 1, ..Default::default() };
    let Some(ffprobe) = tools::find("ffprobe") else { return info };
    let out = tools::command(&ffprobe)
        .args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output();
    let Ok(out) = out else { return info };
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let fmt = &meta["format"];
    info.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let mut tags: std::collections::HashMap<String, String> = fmt["tags"]
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or("").to_string())).collect())
        .unwrap_or_default();
    if let Some(stream) = meta["streams"].as_array().and_then(|s| s.iter().find(|s| s["codec_type"] == "video")) {
        info.width = stream["width"].as_u64().unwrap_or(0) as u32;
        info.height = stream["height"].as_u64().unwrap_or(0) as u32;
        let mut rotation = stream["tags"]["rotate"].as_str().unwrap_or("").to_string();
        for side in stream["side_data_list"].as_array().into_iter().flatten() {
            if let Some(r) = side["rotation"].as_i64() {
                rotation = r.to_string();
            }
        }
        if matches!(rotation.trim_start_matches('-'), "90" | "270") {
            std::mem::swap(&mut info.width, &mut info.height);
        }
        for (k, v) in stream["tags"].as_object().into_iter().flatten() {
            tags.entry(k.to_lowercase()).or_insert_with(|| v.as_str().unwrap_or("").to_string());
        }
    }
    let created = tags.get("com.apple.quicktime.creationdate").or_else(|| tags.get("creation_time"));
    if let Some(dt) = created.and_then(|c| DateTime::parse_from_rfc3339(c).ok()) {
        let local = dt.with_timezone(&Local).naive_local();
        if local.format("%Y").to_string().parse::<i32>().unwrap_or(0) >= 1990 {
            info.taken_at = Some(local);
            info.date_source = "video";
        }
    }
    let tag = |k: &str| tags.get(k).cloned().unwrap_or_default();
    info.camera = Some(tag("com.apple.quicktime.model")).filter(|s| !s.is_empty()).unwrap_or_else(|| tag("model"));
    info.software =
        Some(tag("com.apple.quicktime.software")).filter(|s| !s.is_empty()).unwrap_or_else(|| tag("encoder"));
    info.fmt = fmt["format_name"].as_str().unwrap_or("").split(',').next().unwrap_or("").to_string();
    info
}

/// A representative frame (10 % in, at most 3 s) for thumbnails and for Claude to look at.
pub fn video_frame(path: &Path, duration: f64) -> Option<RgbImage> {
    let at = if duration > 0.0 { (duration * 0.1).min(3.0) } else { 0.0 };
    ffmpeg_frame(&["-ss", &format!("{at:.2}")], path, &["-vf", "scale='min(1280,iw)':-2"])
}

/// One frame of `path` decoded by ffmpeg, piped as JPEG.
pub(super) fn ffmpeg_frame(before: &[&str], path: &Path, after: &[&str]) -> Option<RgbImage> {
    let ffmpeg = tools::find("ffmpeg")?;
    let out = tools::command(&ffmpeg)
        .args(["-v", "quiet"])
        .args(before)
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1"])
        .args(after)
        .args(["-f", "image2pipe", "-c:v", "mjpeg", "-"])
        .output()
        .ok()?;
    image::load_from_memory(&out.stdout).ok().map(|i| i.into_rgb8())
}
