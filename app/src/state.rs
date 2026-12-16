//! What the screens share: preferences, jobs, thumbnails, what the machine offers, toasts, and where to go next.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use photosift_core::jobs::JobManager;
use photosift_core::{prefilter, vision};
use serde_json::Value;

use crate::prefs::Prefs;
use crate::thumbs::Thumbs;
use crate::updates::Updates;

/// What the machine offers: Claude sign-in, the local model and GPU, ffmpeg.
#[derive(Clone, Debug, Default)]
pub struct System {
    pub claude: Value,
    pub prefilter: Value,
    pub ffmpeg: bool,
}

impl System {
    pub fn claude_ok(&self) -> bool {
        self.claude["ok"].as_bool().unwrap_or(false)
    }
    pub fn model_available(&self) -> bool {
        self.prefilter["available"].as_bool().unwrap_or(false)
    }
    pub fn ollama_models(&self) -> Vec<String> {
        self.prefilter["ollama"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m.as_str().map(str::to_string))
            .collect()
    }
}

/// A screen asked for while drawing; the window builds it at the end of the frame.
pub enum Go {
    Home,
    /// The new-cleanup assistant.
    New,
    /// The cleanup with this id.
    Job(String),
    Settings,
}

/// Everything the screens share.
pub struct Shared {
    pub jobs: Arc<JobManager>,
    pub prefs: Prefs,
    system: Arc<Mutex<Option<System>>>,
    pub thumbs: Thumbs,
    /// A newer release on GitHub, and its download.
    pub updates: Updates,
    /// Message shown at the bottom of the window: text, is an error, since when.
    pub toast: Option<(String, bool, Instant)>,
    /// Navigation asked for while drawing, applied at the end of the frame.
    pub go: Option<Go>,
}

impl Shared {
    pub fn new(jobs: Arc<JobManager>, prefs: Prefs) -> Self {
        Self {
            jobs,
            prefs,
            system: Default::default(),
            thumbs: Thumbs::default(),
            updates: Updates::default(),
            toast: None,
            go: None,
        }
    }

    pub fn system(&self) -> Option<System> {
        self.system.lock().unwrap().clone()
    }

    /// Clear it to show « checking… » until [`Self::refresh_system`] answers.
    pub fn system_slot(&self) -> std::sync::MutexGuard<'_, Option<System>> {
        self.system.lock().unwrap()
    }

    /// Ask Claude's CLI, the model folder and Ollama again (a second or two, in the background).
    pub fn refresh_system(&self, ctx: &egui::Context) {
        let slot = self.system.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let s = System {
                claude: vision::status(),
                prefilter: prefilter::status(),
                ffmpeg: photosift_core::tools::ffmpeg_available(),
            };
            *slot.lock().unwrap() = Some(s);
            ctx.request_repaint();
        });
    }

    pub fn ffmpeg_missing(&self) -> bool {
        self.system().is_some_and(|s| !s.ffmpeg)
    }

    pub fn toast(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), error, Instant::now()));
    }
}
