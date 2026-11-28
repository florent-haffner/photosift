//! `photosift`: the interface in a browser (`serve`), and headless commands for scripts and calibration.

use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};
use photosift_core::{api, config::JobSettings, jobs::JobManager, pipeline, prefilter, server, vision};
use serde_json::json;

#[derive(Parser)]
#[command(name = "photosift", version, about = "Tidy up years of photos: backup, sort, review, apply.")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the interface on 127.0.0.1 and open it in the browser.
    Serve {
        #[arg(long, default_value_t = 8765)]
        port: u16,
        /// Do not open a browser.
        #[arg(long)]
        no_browser: bool,
        /// Session key (default: a random one, printed in the address).
        #[arg(long)]
        key: Option<String>,
    },
    /// Is Claude signed in, is the local model there, which GPU is used.
    Status,
    /// Download the local image model (SigLIP, ~370 MB) for the pre-sorting.
    Model,
    /// Analyse a folder without touching it and print the proposal (no backup).
    Scan {
        path: String,
        /// all | uncertain | off
        #[arg(long, default_value = "off")]
        vision: String,
        #[arg(long, default_value = "en")]
        lang: String,
    },
    /// Measure the local pre-sorting against Claude on a sample of a library (changes nothing in it).
    Calibrate {
        path: String,
        #[arg(long, default_value_t = 1500)]
        sample: usize,
        #[arg(long, default_value = "en")]
        lang: String,
    },
}

fn manager() -> Result<Arc<JobManager>> {
    let runner: vision::SharedRunner = Arc::new(vision::Cli { model: String::new(), lang: "en".into() });
    JobManager::new(None, runner)
}

fn run_job(settings: JobSettings, lang: &str) -> Result<serde_json::Value> {
    let jobs = manager()?;
    let job = jobs.create(settings, lang)?;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let s = jobs.summary(&job);
        let p = &s["progress"];
        eprint!("\r\x1b[2K{} {}", p["step"].as_str().unwrap_or(""), p["message"].as_str().unwrap_or(""));
        if !job.is_working() {
            eprintln!();
            for line in s["logs"].as_array().into_iter().flatten() {
                eprintln!("  {}", line["msg"].as_str().unwrap_or(""));
            }
            return Ok(s);
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve { port: 8765, no_browser: false, key: None }) {
        Command::Serve { port, no_browser, key } => {
            let api = Arc::new(api::Api::new(manager()?));
            let running = server::serve(api, port, key.unwrap_or_else(server::new_key))?;
            println!("PhotoSift {} — {}", api::VERSION, running.url);
            if !no_browser {
                let _ = api::open_path(std::path::Path::new(&running.url));
            }
            for t in running.threads {
                let _ = t.join();
            }
        }
        Command::Status => {
            let status = json!({
                "version": api::VERSION,
                "claude": vision::auth_status(),
                "prefilter": prefilter::status(),
                "tools": pipeline::system_tools(),
            });
            println!("{}", serde_json::to_string_pretty(&status)?);
        }
        Command::Model => {
            let path = prefilter::download(&|done, total| {
                eprint!("\r{:.0} / {:.0} MB", done as f64 / 1e6, total as f64 / 1e6);
            })?;
            eprintln!("\n{}", path.display());
        }
        Command::Scan { path, vision, lang } => {
            let settings = JobSettings { path, backup: "none".into(), vision, ..Default::default() };
            let s = run_job(settings, &lang)?;
            println!("{}", serde_json::to_string_pretty(&s["totals"])?);
        }
        Command::Calibrate { path, sample, lang } => {
            let settings = JobSettings {
                path,
                backup: "none".into(),
                vision: "all".into(),
                prefilter: "measure".into(),
                sample,
                ..Default::default()
            };
            let s = run_job(settings, &lang)?;
            let jobs = manager()?;
            let job = jobs.get(s["id"].as_str().unwrap_or(""))?;
            let report = pipeline::calibration_report(&*jobs.context(&job)?)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
    }
    Ok(())
}
