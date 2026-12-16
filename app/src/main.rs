//! PhotoSift, the desktop app: a native egui window around the PhotoSift core.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fonts;
mod format;
mod home;
mod i18n;
mod job;
mod prefs;
mod review;
mod settings;
mod state;
mod theme;
mod thumbs;
mod updates;
mod widgets;
mod wizard;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use photosift_core::jobs::JobManager;
use photosift_core::vision;

fn window_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../icons/icon.png")).expect("icon").into_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("PhotoSift {}", photosift_core::VERSION);
        return Ok(());
    }
    let arg = |name: &str| {
        let args: Vec<String> = std::env::args().collect();
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
    };
    photosift_core::update::clean_previous();
    let runner: vision::SharedRunner = Arc::new(vision::Claude);
    let jobs = match JobManager::new(None, runner) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("PhotoSift: {e:#}");
            std::process::exit(1);
        }
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("PhotoSift")
        .with_app_id("photosift")
        .with_icon(window_icon())
        .with_inner_size([1360.0, 880.0])
        .with_min_inner_size([980.0, 640.0]);
    if cfg!(target_os = "macos") {
        // content under a transparent title bar, like native Mac apps
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "PhotoSift",
        options,
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx);
            theme::install(&cc.egui_ctx);
            let screen = arg("--open-job")
                .map(|id| app::Screen::Job(Box::new(job::JobView::new(&id))))
                .or_else(|| std::env::args().any(|a| a == "--settings").then(|| app::Screen::Settings(Box::default())));
            let mut ps = app::PhotoSift::new(&cc.egui_ctx, jobs, screen);
            if let Some(path) = arg("--start") {
                ps.start(path);
            }
            if let Some(step) = arg("--wizard").and_then(|s| s.parse().ok()) {
                ps.open_wizard(step, arg("--path"));
            }
            if let Some(theme) = arg("--theme") {
                app::apply_theme(&cc.egui_ctx, &theme);
            }
            if let Some(lang) = arg("--lang") {
                i18n::set_french(lang == "fr");
            }
            ps.open_viewer = std::env::args().any(|a| a == "--viewer");
            ps.capture = arg("--screenshot").map(|f| app::Capture { file: f.into(), after: 2.5, asked: false });
            Ok(Box::new(ps))
        }),
    )
}
