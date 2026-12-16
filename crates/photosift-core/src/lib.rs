//! PhotoSift: maintenance of large photo libraries. Backup, analysis, local GPU pre-sorting, Claude, review and
//! apply, with an undoable trash. The desktop app (`app/`, egui) and the command line (`photosift`) are shells
//! around this crate.

pub mod backup;
pub mod camera;
pub mod catalog;
pub mod config;
pub mod db;
pub mod heuristics;
pub mod i18n;
#[cfg(target_os = "macos")]
pub mod imageio;
pub mod jobs;
pub mod library;
pub mod media;
pub mod pipeline;
pub mod places;
pub mod prefilter;
pub mod raw;
pub mod review;
pub mod sources;
pub mod tools;
pub mod update;
pub mod vision;
pub mod xmp;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
