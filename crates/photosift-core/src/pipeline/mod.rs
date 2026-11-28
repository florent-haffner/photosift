//! The steps of a cleanup, as plain functions over a job context. `jobs.rs` runs them in order and records the
//! step reached, so a job resumes where it stopped (every step is idempotent over the catalog).
//!
//! backup → explore → analyse → duplicates → prefilter → vision → organise → review ⏸ → apply

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;

use crate::catalog::Catalog;
use crate::config::JobSettings;
use crate::i18n::{bytes, num, tr};
use crate::library::Library;
use crate::sources::Source;
use crate::vision::SharedRunner;

mod analyse;
mod apply;
mod claude;
mod duplicates;
mod explore;
mod inventory;
mod organise;
mod presort;

pub use analyse::analyse_all;
pub use apply::{apply, undo};
pub use claude::run_vision;
pub use duplicates::find_duplicates;
pub use explore::explore;
pub use inventory::{inventory, run_backup};
pub use organise::organise;
pub use presort::{calibration_report, run_prefilter};

pub const STEPS: &[&str] =
    &["backup", "explore", "analyse", "duplicates", "prefilter", "vision", "organise", "review", "apply"];

#[derive(Debug)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}
impl std::error::Error for Cancelled {}

pub type Report = Arc<dyn Fn(&str, u64, u64, String) + Send + Sync>;
pub type Log = Arc<dyn Fn(String) + Send + Sync>;

pub struct Ctx {
    pub dir: PathBuf,
    pub settings: JobSettings,
    pub catalog: Catalog,
    pub source: Source,
    pub lang: String,
    pub library: Option<Library>,
    pub report: Report,
    pub log: Log,
    pub cancel: Arc<AtomicBool>,
    pub claude: SharedRunner,
}

pub const ISO: &str = "%Y-%m-%dT%H:%M:%S";

impl Ctx {
    pub fn t(&self, text: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
        tr(&self.lang, text, vars)
    }
    pub fn n(&self, n: impl Into<i128>) -> String {
        num(&self.lang, n)
    }
    /// A file size in the job's language.
    pub fn size(&self, b: i64) -> String {
        bytes(&self.lang, b)
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled() { Err(Cancelled.into()) } else { Ok(()) }
    }
    pub fn thumbs(&self) -> PathBuf {
        let p = self.dir.join("thumbs");
        let _ = std::fs::create_dir_all(&p);
        p
    }
    pub(crate) fn say(&self, msg: String) {
        (self.log)(msg)
    }
    pub(crate) fn progress(&self, step: &str, done: u64, total: u64, msg: String) {
        (self.report)(step, done, total, msg)
    }
}

/// A job's thumbnail of an item: 360 px, or 1280 px when `large` (the viewer, Claude and SigLIP).
pub fn thumb_file(job_dir: &std::path::Path, item: i64, large: bool) -> PathBuf {
    job_dir.join("thumbs").join(if large { format!("{item}_l.jpg") } else { format!("{item}.jpg") })
}
