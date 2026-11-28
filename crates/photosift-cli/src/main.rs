//! `photosift`: headless commands for scripts and calibration (the interface is the desktop app).

use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};
use photosift_core::{VERSION, config::JobSettings, jobs::JobManager, pipeline, prefilter, vision};
use serde_json::json;

#[derive(Parser)]
#[command(name = "photosift", version, about = "Tidy up years of photos: backup, sort, review, apply.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Is Claude signed in, is the local model there, which GPU is used.
    Status,
    /// Download the local image model (SigLIP fp16, ~190 MB) for the pre-sorting.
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
    let runner: vision::SharedRunner = Arc::new(vision::Cli);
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
    match cli.command {
        Command::Status => {
            let status = json!({
                "version": VERSION,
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
