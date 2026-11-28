//! PhotoSift desktop app: the core's local server on a random port, shown in a native window.
//!
//! The interface is the same web page as `photosift serve`, served by the core on 127.0.0.1 with a session key;
//! the window opens it with that key, so no other page or program on the machine can drive the API.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use photosift_core::{api::Api, jobs::JobManager, server, vision};
use tauri::{WebviewUrl, WebviewWindowBuilder};

fn main() -> anyhow::Result<()> {
    let runner: vision::SharedRunner = Arc::new(vision::Cli { model: String::new(), lang: "en".into() });
    let api = Arc::new(Api::new(JobManager::new(None, runner)?));
    let running = server::serve(api, 0, server::new_key())?;
    let url: tauri::Url = format!("{}&shell=app", running.url).parse()?;
    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
                .title("PhotoSift")
                .inner_size(1320.0, 880.0)
                .min_inner_size(920.0, 640.0)
                .center()
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
