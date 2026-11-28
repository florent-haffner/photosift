//! PhotoSift: maintenance of large photo libraries. Backup, analysis, local GPU pre-sorting, Claude, review and
//! apply, with an undoable trash. The desktop app (`app/`) and the command line (`photosift`) are thin shells
//! around this crate.

pub mod api;
pub mod backup;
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
pub mod prefilter;
pub mod raw;
pub mod server;
pub mod sources;
pub mod tools;
pub mod vision;
