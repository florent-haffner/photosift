//! Updates from GitHub: whether a newer release exists, and its download and install in the background.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use photosift_core::update::{self, Kind, Release};

/// Where an update stands. Shared with the thread that checks, downloads and installs it.
#[derive(Clone, Debug, Default)]
pub enum Job {
    #[default]
    Idle,
    Checking,
    Downloading(f32),
    Installing,
    /// Installed: restart into this.
    Ready(PathBuf),
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct UpdateState {
    /// The newer release found, if any.
    pub release: Option<Release>,
    /// GitHub answered at least once since launch.
    pub checked: bool,
    pub job: Job,
}

/// The update state and the background work behind it.
#[derive(Clone, Default)]
pub struct Updates(Arc<Mutex<UpdateState>>);

impl Updates {
    pub fn get(&self) -> UpdateState {
        self.0.lock().unwrap().clone()
    }

    fn set(&self, f: impl FnOnce(&mut UpdateState)) {
        f(&mut self.0.lock().unwrap());
    }

    /// Ask GitHub, in the background. Local builds are never offered an update.
    pub fn check(&self, ctx: &egui::Context) {
        if !update::is_release_build() || matches!(self.get().job, Job::Checking | Job::Downloading(_)) {
            return;
        }
        self.set(|s| s.job = Job::Checking);
        let (me, ctx) = (self.clone(), ctx.clone());
        std::thread::spawn(move || {
            let answer = update::check();
            me.set(|s| match answer {
                Ok(r) => {
                    s.release = r;
                    s.checked = true;
                    s.job = Job::Idle;
                }
                Err(e) => s.job = Job::Failed(format!("{e:#}")),
            });
            ctx.request_repaint();
        });
    }

    /// Download, verify and install the release found, in the background.
    pub fn install(&self, ctx: &egui::Context) {
        let Some(release) = self.get().release else { return };
        self.set(|s| s.job = Job::Downloading(0.0));
        let (me, ctx) = (self.clone(), ctx.clone());
        std::thread::spawn(move || {
            let kind = Kind::current();
            let mut progress = |f: f32| {
                me.set(|s| s.job = Job::Downloading(f));
                ctx.request_repaint();
            };
            let done = update::fetch(release.version, &kind, &mut progress).and_then(|file| {
                me.set(|s| s.job = Job::Installing);
                ctx.request_repaint();
                update::install(&file, &kind)
            });
            me.set(|s| s.job = done.map_or_else(|e| Job::Failed(format!("{e:#}")), Job::Ready));
            ctx.request_repaint();
        });
    }
}
