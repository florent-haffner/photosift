//! The SigLIP model file: where it lives, whether it is there, and its download.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::config::data_dir;

use super::*;

fn model_dir() -> PathBuf {
    data_dir().join("models").join(MODEL_ID)
}

pub(super) fn model_path() -> PathBuf {
    model_dir().join("vision_model_fp16.onnx")
}

pub fn downloaded() -> bool {
    if std::env::var_os("PHOTOSIFT_SIGLIP_ONNX").is_some() {
        return true;
    }
    std::fs::metadata(model_path()).map(|m| m.len() == MODEL_BYTES).unwrap_or(false)
}

/// What the UI shows about the local pre-sorting.
pub fn status() -> Value {
    json!({
        "built": cfg!(feature = "siglip"),
        "downloaded": downloaded(),
        "available": cfg!(feature = "siglip") && downloaded(),
        "model": MODEL_ID,
        "size": MODEL_BYTES,
        "device": device_name(),
        "reason": if !cfg!(feature = "siglip") { "this build has no local model support" }
                  else if !downloaded() { "the local model is not downloaded yet" } else { "" },
        "ollama": ollama_models(OLLAMA),
    })
}

/// Download the image encoder (once, ~190 MB) into the app data folder.
pub fn download(progress: &dyn Fn(u64, u64)) -> Result<PathBuf> {
    let dest = model_path();
    if downloaded() {
        return Ok(dest);
    }
    std::fs::create_dir_all(model_dir())?;
    let part = dest.with_extension("onnx.part");
    let resp = ureq::get(MODEL_URL).timeout(Duration::from_secs(3600)).call().context("download the local model")?;
    let mut body = resp.into_reader();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, MODEL_BYTES);
    }
    out.flush()?;
    drop(out);
    if done != MODEL_BYTES {
        let _ = std::fs::remove_file(&part);
        bail!("download incomplete: {done} of {MODEL_BYTES} bytes");
    }
    std::fs::rename(&part, &dest)?;
    Ok(dest)
}

/// A model download running in the background, for the interface.
#[derive(Clone, Debug, Default)]
pub struct DownloadState {
    pub running: bool,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
}

static DOWNLOAD: std::sync::Mutex<DownloadState> =
    std::sync::Mutex::new(DownloadState { running: false, done: 0, total: 0, error: None });

pub fn download_state() -> DownloadState {
    DOWNLOAD.lock().unwrap().clone()
}

/// Start downloading the model in a background thread (no-op if it is there or already coming).
pub fn start_download() {
    {
        let mut d = DOWNLOAD.lock().unwrap();
        if d.running || downloaded() {
            return;
        }
        *d = DownloadState { running: true, total: MODEL_BYTES, ..Default::default() };
    }
    std::thread::spawn(|| {
        let result = download(&|done, total| {
            let mut d = DOWNLOAD.lock().unwrap();
            (d.done, d.total) = (done, total);
        });
        let mut d = DOWNLOAD.lock().unwrap();
        d.running = false;
        d.error = result.err().map(|e| format!("{e:#}"));
    });
}
