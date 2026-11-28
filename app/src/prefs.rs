//! What the app remembers between launches: theme, language, update checks, the last cleanup's settings.
//! How Claude is reached is kept by the core (`vision::Mode`): the command line reads it too.

use photosift_core::config::{JobSettings, data_dir};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// system | light | dark
    pub theme: String,
    /// fr | en
    pub lang: String,
    /// Ask GitHub for a newer release at launch.
    pub check_updates: bool,
    pub last: Option<JobSettings>,
}

impl Default for Prefs {
    fn default() -> Self {
        let french = std::env::var("LANG").map(|l| l.starts_with("fr")).unwrap_or(true);
        Self { theme: "system".into(), lang: if french { "fr" } else { "en" }.into(), check_updates: true, last: None }
    }
}

fn path() -> std::path::PathBuf {
    data_dir().join("prefs.json")
}

impl Prefs {
    pub fn load() -> Self {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path(), s);
        }
    }
}
