//! Settings for one cleanup job, the categories and the default policy, and where the app keeps its data.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Categories an item can end up in.
pub const CATEGORIES: &[&str] = &[
    "photo",        // a real photo worth keeping
    "screenshot",   // a capture of a screen made by the device itself
    "screen_photo", // a photo taken of a monitor, TV or phone screen
    "blurry",       // out of focus or motion-blurred beyond use
    "accidental",   // pocket shot, black frame, finger over the lens
    "duplicate",    // near-identical to a better shot of the same moment
    "document",     // paper worth archiving: ID, contract, certificate, prescription, diploma, letter
    "ephemeral",    // throw-away visual note: receipt, parking spot, timetable, label, price tag, whiteboard
    "meme",         // received image, sticker, meme, forwarded graphic
    "video",        // a video clip (judged from a key frame)
    "live_motion",  // the short video half of an iPhone Live Photo, next to its still image
    "junk",         // empty file, icon-sized image: not a photo at all
];

pub fn default_policy() -> BTreeMap<String, String> {
    [
        ("photo", "keep"),
        ("video", "keep"),
        ("screenshot", "delete"),
        ("screen_photo", "delete"),
        ("blurry", "delete"),
        ("accidental", "delete"),
        ("duplicate", "delete"),
        ("document", "review"),
        ("ephemeral", "review"),
        ("meme", "review"),
        ("live_motion", "keep"), // "delete" keeps Live Photos as stills only
        ("junk", "delete"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// Where PhotoSift keeps its catalogs, thumbnails, models and library memory (never inside the user's library).
pub fn data_dir() -> PathBuf {
    let path = match std::env::var_os("PHOTOSIFT_HOME") {
        Some(p) => PathBuf::from(p),
        None => {
            let base = dirs::data_local_dir().unwrap_or_else(|| home().join(".local/share"));
            base.join(if cfg!(target_os = "linux") { "photosift" } else { "PhotoSift" })
        }
    };
    let _ = std::fs::create_dir_all(&path);
    path
}

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_backup_dir() -> PathBuf {
    home().join("PhotoSift Backups")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct JobSettings {
    /// The library: any local path, including mounted NFS/SMB shares and Windows UNC paths.
    pub path: String,
    /// zip / 7z: the whole library first; changes: only the files about to move, at apply time; none.
    pub backup: String,
    pub backup_dir: String,
    pub group_by: String, // year | month | day
    pub include_videos: bool,
    pub vision: String, // all | uncertain | off
    pub model: String,  // empty = the Claude Code default for the signed-in subscription
    pub batch_size: usize,
    pub concurrency: usize,
    pub blur_sensitivity: f64,
    pub reuse: bool,
    /// Local pre-sorting before Claude: off | embeddings | embeddings+vlm | measure
    pub prefilter: String,
    pub local_vlm: String,
    /// Analyse only a random sample of this many media files (calibration); 0 = all.
    pub sample: usize,
    pub policy: BTreeMap<String, String>,
}

impl Default for JobSettings {
    fn default() -> Self {
        Self {
            path: String::new(),
            backup: "zip".into(),
            backup_dir: default_backup_dir().to_string_lossy().into_owned(),
            group_by: "month".into(),
            include_videos: true,
            vision: "all".into(),
            model: String::new(),
            batch_size: 8,
            concurrency: 3,
            blur_sensitivity: 1.0,
            reuse: true,
            prefilter: "embeddings".into(),
            local_vlm: "qwen3.6:27b".into(),
            sample: 0,
            policy: default_policy(),
        }
    }
}

impl JobSettings {
    /// Parse settings sent by the web app, accepting the old `{source: {path}}` shape too.
    pub fn from_json(value: &serde_json::Value) -> anyhow::Result<Self> {
        let mut value = value.clone();
        if let Some(obj) = value.as_object_mut()
            && let Some(path) = obj.get("source").and_then(|s| s.get("path")).cloned()
        {
            obj.entry("path").or_insert(path);
            obj.remove("source");
        }
        let mut s: JobSettings = serde_json::from_value(value)?;
        let mut policy = default_policy();
        policy.extend(std::mem::take(&mut s.policy));
        s.policy = policy;
        s.validate()?;
        Ok(s)
    }

    pub fn validate(&mut self) -> anyhow::Result<()> {
        fn one_of(field: &str, value: &str, allowed: &[&str]) -> anyhow::Result<()> {
            anyhow::ensure!(allowed.contains(&value), "{field} must be one of {allowed:?}");
            Ok(())
        }
        one_of("backup", &self.backup, &["zip", "7z", "changes", "none"])?;
        one_of("group_by", &self.group_by, &["year", "month", "day"])?;
        one_of("vision", &self.vision, &["all", "uncertain", "off"])?;
        one_of("prefilter", &self.prefilter, &["off", "embeddings", "embeddings+vlm", "measure"])?;
        for (cat, decision) in &self.policy {
            one_of(cat, decision, &["keep", "delete", "review"])?;
        }
        self.batch_size = self.batch_size.clamp(1, 20);
        self.concurrency = self.concurrency.clamp(1, 8);
        self.blur_sensitivity = self.blur_sensitivity.clamp(0.2, 5.0);
        Ok(())
    }

    pub fn label(&self) -> String {
        self.path.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_accept_the_old_shape_and_fill_the_policy() {
        let s = JobSettings::from_json(&serde_json::json!({
            "source": {"kind": "local", "path": "/photos"},
            "policy": {"meme": "delete"},
            "batch_size": 99
        }))
        .unwrap();
        assert_eq!(s.path, "/photos");
        assert_eq!(s.policy["meme"], "delete");
        assert_eq!(s.policy["photo"], "keep");
        assert_eq!(s.batch_size, 20);
        assert!(JobSettings::from_json(&serde_json::json!({"vision": "maybe"})).is_err());
    }
}
