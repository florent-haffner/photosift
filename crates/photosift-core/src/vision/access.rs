//! How PhotoSift reaches Claude, as the user chose it in the settings: their Claude subscription (the Claude Code
//! CLI) or their own Anthropic API key. Nothing is chosen until they do; Claude is then unavailable and the cleanup
//! sorts with the local analysis only.
//!
//! Both live in PhotoSift's data folder, never in a library or a job: `claude.json` holds the choice, `api-key` the
//! key alone, readable by the user only (0600 on macOS and Linux; the folder is the user's own on Windows). The key
//! is never logged nor shown again in full: the settings show [`masked`].

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::data_dir;

/// The reason Claude is unavailable until the user chose how to reach it (translated by the app and the logs).
pub const NOT_CHOSEN: &str = "Choose in the settings how PhotoSift reaches Claude";
/// The reason Claude is unavailable in API mode without a key.
pub const NO_KEY: &str = "No API key saved";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Not chosen yet.
    #[default]
    Unset,
    /// The Claude Code CLI, signed in with the user's Claude plan: the subscription pays.
    Subscription,
    /// The Anthropic API with the user's key: billed per token on their Console account.
    Api,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    mode: Mode,
}

fn mode_file() -> PathBuf {
    data_dir().join("claude.json")
}

pub fn key_file() -> PathBuf {
    data_dir().join("api-key")
}

impl Mode {
    pub fn load() -> Self {
        std::fs::read_to_string(mode_file())
            .ok()
            .and_then(|s| serde_json::from_str::<Stored>(&s).ok())
            .map(|s| s.mode)
            .unwrap_or_default()
    }

    pub fn save(self) -> Result<()> {
        let file = mode_file();
        std::fs::write(&file, serde_json::to_string_pretty(&Stored { mode: self })?)
            .with_context(|| format!("write {}", file.display()))
    }
}

/// The saved key, if any.
pub fn load_key() -> Option<String> {
    let key = std::fs::read_to_string(key_file()).ok()?;
    let key = key.trim();
    (!key.is_empty()).then(|| key.to_string())
}

/// Checks the shape of a pasted key (`sk-ant-…`, no spaces) and saves it, readable by the user only.
pub fn save_key(key: &str) -> Result<()> {
    let key = key.trim();
    if !key.starts_with("sk-ant-") || key.len() < 20 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        bail!("This does not look like an Anthropic API key (sk-ant-…)");
    }
    let file = key_file();
    let tmp = file.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    write_private(&tmp, key.as_bytes()).with_context(|| format!("write {}", tmp.display()))?;
    std::fs::rename(&tmp, &file).with_context(|| format!("write {}", file.display()))
}

pub fn delete_key() -> Result<()> {
    match std::fs::remove_file(key_file()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, data)
}

/// `sk-ant-…a1b2`: enough to recognise a key, not to use it.
pub fn masked(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("sk-ant-…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test touches `PHOTOSIFT_HOME`: tests run in parallel threads of one process.
    #[test]
    fn the_choice_and_the_key_stay_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: the other tests of this crate do not depend on the data folder.
        unsafe { std::env::set_var("PHOTOSIFT_HOME", dir.path()) };
        assert_eq!(Mode::load(), Mode::Unset);
        Mode::Api.save().unwrap();
        assert_eq!(Mode::load(), Mode::Api);
        assert!(std::fs::read_to_string(dir.path().join("claude.json")).unwrap().contains("\"api\""));

        assert!(save_key("not a key").is_err());
        assert!(save_key("sk-ant-short").is_err());
        assert_eq!(load_key(), None);
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz-a1b2";
        save_key(&format!("  {key}\n")).unwrap();
        assert_eq!(load_key().as_deref(), Some(key));
        assert_eq!(masked(key), "sk-ant-…a1b2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join("api-key")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        save_key("sk-ant-api03-zyxwvutsrqponmlkjihgfedcba-c3d4").unwrap();
        assert_eq!(masked(&load_key().unwrap()), "sk-ant-…c3d4");
        delete_key().unwrap();
        delete_key().unwrap();
        assert_eq!(load_key(), None);
        unsafe { std::env::remove_var("PHOTOSIFT_HOME") };
    }
}
