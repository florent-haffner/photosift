//! Local pre-sorting on the GPU, so that only doubtful photos go to Claude.
//!
//! A cascade with explicit rules:
//! 1. **Image embeddings**: SigLIP's image encoder through ONNX Runtime, on the GPU through WebGPU on all three
//!    systems (Metal, Direct3D 12, Vulkan; CUDA or DirectML as opt-in builds), else the CPU. On its own, this level
//!    only decides
//!    "ordinary photo → keep" and "obvious screenshot", above a confidence threshold, and only for photos the
//!    local analysis did not flag already. Without training it compares the image with text descriptions of each
//!    category (zero-shot, text embeddings shipped with the app); once the library holds enough of Claude's
//!    verdicts, a small logistic-regression head learnt on those verdicts takes over. Only Claude's verdicts are
//!    ever used for training.
//! 2. **Local vision-language model** (optional, through Ollama, e.g. Qwen): asked about what level 1 did not
//!    settle. Its answer counts only when it agrees with level 1's best guess.
//! 3. **Claude**: everything still undecided.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use image::RgbImage;
use ndarray::{Array1, Array2, Axis};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::data_dir;

pub const MODEL_ID: &str = "siglip-base-patch16-224";
/// fp16 weights: twice as fast on the GPU and half the download, same embeddings as the reference (cosine 0.9999).
const MODEL_URL: &str =
    "https://huggingface.co/Xenova/siglip-base-patch16-224/resolve/main/onnx/vision_model_fp16.onnx";
pub const MODEL_BYTES: u64 = 186_142_673;
#[cfg(feature = "siglip")]
const INPUT: u32 = 224;

/// Categories levels 1 and 2 know about; "other" = anything that is not theirs to judge (blurry, accidental…).
pub const CLASSES: &[&str] = &["photo", "screenshot", "screen_photo", "document", "ephemeral", "meme"];
const HEAD_CLASSES: &[&str] = &["photo", "screenshot", "screen_photo", "document", "ephemeral", "meme", "other"];
/// Level 1 alone never decides anything else.
pub const DECIDE_ALONE: &[&str] = &["photo", "screenshot"];
/// Claude verdicts needed in a library before the learnt head replaces zero-shot.
pub const MIN_TRAINING: usize = 150;
/// Agreement with Claude required when thresholds are calibrated.
pub const TARGET_PRECISION: f64 = 0.99;

pub fn default_thresholds() -> BTreeMap<String, f64> {
    [("photo".to_string(), 0.95), ("screenshot".to_string(), 0.95)].into()
}

#[derive(Deserialize)]
pub struct ClassBank {
    pub classes: Vec<String>,
    pub logit_scale: f32,
    pub embeddings: Vec<Vec<f32>>,
    #[serde(default)]
    pub check: Option<Value>,
}

/// Text embeddings of the category descriptions (`scripts/siglip_classes.py`).
static BANK: LazyLock<ClassBank> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../models/siglip_classes.json")).expect("class bank"));

fn model_dir() -> PathBuf {
    data_dir().join("models").join(MODEL_ID)
}

fn model_path() -> PathBuf {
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

/// SigLIP input: 224×224 (bicubic, aspect not kept, as the reference processor does), scaled to [-1, 1], CHW.
#[cfg(feature = "siglip")]
fn preprocess(img: &RgbImage, out: &mut Vec<f32>) {
    let dst = crate::media::resize_with(img, INPUT, INPUT, fast_image_resize::FilterType::CatmullRom);
    let plane = (INPUT * INPUT) as usize;
    let start = out.len();
    out.resize(start + 3 * plane, 0.0);
    for (i, px) in dst.pixels().enumerate() {
        for c in 0..3 {
            out[start + c * plane + i] = px[c] as f32 / 127.5 - 1.0;
        }
    }
}

/// The GPU path compiled in, as the interface names it. WebGPU is the one path for the three systems: Metal on
/// macOS, Direct3D 12 on Windows, Vulkan on Linux. CUDA and DirectML stay available as opt-in builds.
pub fn device_name() -> &'static str {
    if cfg!(not(feature = "siglip")) {
        "CPU"
    } else if cfg!(feature = "cuda") {
        "CUDA"
    } else if cfg!(feature = "directml") {
        "DirectML"
    } else if cfg!(feature = "webgpu") {
        if cfg!(target_os = "macos") {
            "GPU (Metal)"
        } else if cfg!(windows) {
            "GPU (Direct3D 12)"
        } else {
            "GPU (Vulkan)"
        }
    } else {
        "CPU"
    }
}

#[cfg(feature = "siglip")]
pub struct Embedder {
    session: std::sync::Mutex<ort::session::Session>,
    _env: ort::environment::Environment,
    pub device: &'static str,
}

#[cfg(feature = "siglip")]
impl Embedder {
    #[allow(clippy::vec_init_then_push)] // one push per GPU backend compiled in
    pub fn new() -> Result<Self> {
        use ort::ep;
        use ort::session::{Session, builder::GraphOptimizationLevel};
        anyhow::ensure!(downloaded(), "the local model is not downloaded yet");
        let e = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow::anyhow!("{e}");
        #[allow(unused_mut)]
        let mut providers: Vec<ep::ExecutionProviderDispatch> = vec![];
        #[cfg(feature = "webgpu")]
        if std::env::var("PHOTOSIFT_GPU").as_deref() != Ok("off") {
            providers.push(ep::WebGPU::default().with_validation_mode(ep::webgpu::ValidationMode::Disabled).build());
        }
        #[cfg(feature = "cuda")]
        providers.push(ep::CUDA::default().build());
        #[cfg(feature = "directml")]
        providers.push(ep::DirectML::default().build());
        let env = ort::init().with_name("photosift").build()?;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let path = std::env::var_os("PHOTOSIFT_SIGLIP_ONNX").map(PathBuf::from).unwrap_or_else(model_path);
        let open = |providers: Vec<ep::ExecutionProviderDispatch>| -> Result<Session> {
            Ok(Session::builder(&env)?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(e)?
                .with_intra_threads(threads)
                .map_err(e)?
                .with_execution_providers(providers)
                .map_err(e)?
                .commit_from_file(&path)?)
        };
        // a GPU backend that fails to take the model must not take the pre-sorting down with it
        let (session, device) = match open(providers.clone()) {
            Ok(s) => (s, if providers.is_empty() { "CPU" } else { device_name() }),
            Err(_) if !providers.is_empty() => (open(vec![])?, "CPU"),
            Err(err) => return Err(err),
        };
        Ok(Self { session: std::sync::Mutex::new(session), _env: env, device })
    }

    /// L2-normalised image embeddings, in batches.
    pub fn images(&self, imgs: &[&RgbImage]) -> Result<Vec<Vec<f32>>> {
        use rayon::prelude::*;
        // Resizing to 224 px costs about as much as the model on a GPU: done on all cores, before the batches.
        let pixels: Vec<Vec<f32>> = imgs
            .par_iter()
            .map(|img| {
                let mut v = Vec::with_capacity(3 * (INPUT * INPUT) as usize);
                preprocess(img, &mut v);
                v
            })
            .collect();
        let mut out = Vec::with_capacity(imgs.len());
        for chunk in pixels.chunks(32) {
            let data = chunk.concat();
            let shape = [chunk.len(), 3, INPUT as usize, INPUT as usize];
            let tensor = ort::value::Tensor::from_array((shape, data))?;
            let mut session = self.session.lock().unwrap();
            let outputs = session.run(ort::inputs!["pixel_values" => tensor])?;
            let (shape, values) = outputs["pooler_output"].try_extract_tensor::<f32>()?;
            let dim = shape[1] as usize;
            for row in values.chunks(dim) {
                let norm = row.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
                out.push(row.iter().map(|x| x / norm).collect());
            }
        }
        Ok(out)
    }
}

#[cfg(feature = "siglip")]
static EMBEDDER: std::sync::Mutex<Option<std::sync::Arc<Embedder>>> = std::sync::Mutex::new(None);

/// One model per process: loading it takes seconds, so jobs share it.
#[cfg(feature = "siglip")]
pub fn embedder() -> Result<std::sync::Arc<Embedder>> {
    let mut slot = EMBEDDER.lock().unwrap();
    if slot.is_none() {
        *slot = Some(std::sync::Arc::new(Embedder::new()?));
    }
    Ok(slot.clone().unwrap())
}

// --- scoring ---------------------------------------------------------------------------------------------------

fn softmax_rows(z: &mut Array2<f32>) {
    for mut row in z.rows_mut() {
        let max = row.fold(f32::MIN, |a, &b| a.max(b));
        row.mapv_inplace(|v| (v - max).exp());
        let sum = row.sum();
        row.mapv_inplace(|v| v / sum);
    }
}

pub fn to_matrix(rows: &[Vec<f32>]) -> Array2<f32> {
    let d = rows.first().map(Vec::len).unwrap_or(0);
    Array2::from_shape_vec((rows.len(), d), rows.concat()).expect("same dimension")
}

/// Zero-shot probabilities over HEAD_CLASSES ("other" is always 0: zero-shot has no such class).
pub fn zero_shot(emb: &Array2<f32>) -> Array2<f32> {
    let classes = to_matrix(&BANK.embeddings);
    let mut z = emb.dot(&classes.t()) * BANK.logit_scale;
    softmax_rows(&mut z);
    let mut out = Array2::zeros((emb.nrows(), HEAD_CLASSES.len()));
    out.slice_mut(ndarray::s![.., ..CLASSES.len()]).assign(&z);
    out
}

pub fn label_of(category: &str) -> usize {
    HEAD_CLASSES.iter().position(|c| *c == category && *c != "other").unwrap_or(HEAD_CLASSES.len() - 1)
}

#[derive(Clone, Debug)]
pub struct Head {
    pub w: Array2<f32>, // (dim, k)
    pub b: Array1<f32>, // (k,)
}

impl Head {
    pub fn proba(&self, emb: &Array2<f32>) -> Array2<f32> {
        let mut z = emb.dot(&self.w) + &self.b;
        softmax_rows(&mut z);
        z
    }

    pub fn to_json(&self) -> Value {
        json!({"w": self.w.outer_iter().map(|r| r.to_vec()).collect::<Vec<_>>(), "b": self.b.to_vec()})
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let rows: Vec<Vec<f32>> = serde_json::from_value(v["w"].clone()).ok()?;
        let b: Vec<f32> = serde_json::from_value(v["b"].clone()).ok()?;
        Some(Self { w: to_matrix(&rows), b: Array1::from(b) })
    }
}

/// Multinomial logistic regression, full-batch gradient descent, class-balanced.
pub fn train_head(emb: &Array2<f32>, labels: &[usize], epochs: usize) -> Head {
    let (n, d) = emb.dim();
    let k = HEAD_CLASSES.len();
    let mut y = Array2::<f32>::zeros((n, k));
    let mut counts = vec![0f32; k];
    for (i, &l) in labels.iter().enumerate() {
        y[[i, l]] = 1.0;
        counts[l] += 1.0;
    }
    let weights = Array1::from_iter(labels.iter().map(|&l| n as f32 / (k as f32 * counts[l].max(1.0))));
    let (lr, l2) = (0.5f32, 1e-3f32);
    let mut w = Array2::<f32>::zeros((d, k));
    let mut b = Array1::<f32>::zeros(k);
    let wcol = weights.insert_axis(Axis(1));
    for _ in 0..epochs {
        let mut p = emb.dot(&w) + &b;
        softmax_rows(&mut p);
        let g = (p - &y) * &wcol / n as f32;
        w = &w - &((emb.t().dot(&g) + &w * l2) * lr);
        b = &b - &(g.sum_axis(Axis(0)) * lr);
    }
    Head { w, b }
}

/// Out-of-fold probabilities, to measure and calibrate the head on verdicts it was not trained on.
pub fn cross_validate(emb: &Array2<f32>, labels: &[usize], folds: usize, epochs: usize) -> Array2<f32> {
    let n = labels.len();
    let mut order: Vec<usize> = (0..n).collect();
    fastrand::Rng::with_seed(0).shuffle(&mut order);
    let mut proba = Array2::<f32>::zeros((n, HEAD_CLASSES.len()));
    for f in 0..folds {
        let test: Vec<usize> = order.iter().copied().skip(f).step_by(folds).collect();
        let mut in_test = vec![false; n];
        test.iter().for_each(|&i| in_test[i] = true);
        let train: Vec<usize> = (0..n).filter(|&i| !in_test[i]).collect();
        let head =
            train_head(&emb.select(Axis(0), &train), &train.iter().map(|&i| labels[i]).collect::<Vec<_>>(), epochs);
        let p = head.proba(&emb.select(Axis(0), &test));
        for (row, &i) in test.iter().enumerate() {
            proba.row_mut(i).assign(&p.row(row));
        }
    }
    proba
}

fn argmax(row: ndarray::ArrayView1<f32>) -> usize {
    row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i).unwrap_or(0)
}

/// Lowest threshold per decide-alone class at which level 1 agrees with Claude at least `target` of the time.
pub fn calibrate_thresholds(proba: &Array2<f32>, labels: &[usize], target: f64) -> BTreeMap<String, f64> {
    let top: Vec<usize> = proba.rows().into_iter().map(argmax).collect();
    let mut out = BTreeMap::new();
    for c in DECIDE_ALONE {
        let i = label_of(c);
        let mut best = None;
        for step in 0..100 {
            let t = 0.5 + step as f64 * (0.495 / 99.0);
            let chosen: Vec<usize> = (0..labels.len()).filter(|&r| top[r] == i && proba[[r, i]] as f64 >= t).collect();
            if chosen.len() < 20 {
                break;
            }
            let agree = chosen.iter().filter(|&&r| labels[r] == i).count() as f64 / chosen.len() as f64;
            if agree >= target {
                best = Some(t);
                break;
            }
        }
        out.insert(c.to_string(), best.unwrap_or(1.01)); // never decide alone if the target is not reachable
    }
    out
}

/// How often level 1 would decide alone, and how often it would then agree with Claude.
pub fn head_metrics(proba: &Array2<f32>, labels: &[usize], thresholds: &BTreeMap<String, f64>, mode: &str) -> Value {
    let top: Vec<usize> = proba.rows().into_iter().map(argmax).collect();
    let decided: Vec<bool> = (0..labels.len())
        .map(|r| thresholds.iter().any(|(c, t)| top[r] == label_of(c) && proba[[r, label_of(c)]] as f64 >= *t))
        .collect();
    let n = labels.len().max(1) as f64;
    let accuracy = (0..labels.len()).filter(|&r| top[r] == labels[r]).count() as f64 / n;
    let nd = decided.iter().filter(|d| **d).count();
    let agree = (0..labels.len()).filter(|&r| decided[r] && top[r] == labels[r]).count();
    let round4 = |x: f64| (x * 1e4).round() / 1e4;
    json!({
        "mode": mode,
        "verdicts": labels.len(),
        "accuracy": round4(accuracy),
        "decided_share": round4(nd as f64 / n),
        "decided_agreement": if nd > 0 { json!(round4(agree as f64 / nd as f64)) } else { Value::Null },
        "thresholds": thresholds,
    })
}

pub fn top_class(row: ndarray::ArrayView1<f32>) -> (&'static str, f64) {
    let i = argmax(row);
    (HEAD_CLASSES[i], row[i] as f64)
}

// --- level 2: local vision-language model (Ollama) ---------------------------------------------------------

pub const OLLAMA: &str = "http://localhost:11434";

const VLM_PROMPT: &str = "Classify this image from a personal photo library. Answer with exactly one word among: \
photo, screenshot, screen_photo, document, ephemeral, meme, other. \
photo = a real photo of the world; screenshot = a capture made by a phone or computer; \
screen_photo = a camera photo of a monitor, TV or phone screen; document = ID, contract, letter worth keeping; \
ephemeral = receipt, label, parking spot, timetable; meme = meme, sticker, illustration; \
other = blurry, black, accidental or anything else.";

pub fn ollama_models(host: &str) -> Vec<String> {
    let host = std::env::var("OLLAMA_HOST").ok().filter(|h| h.starts_with("http")).unwrap_or_else(|| host.to_string());
    let Ok(resp) = ureq::get(&format!("{host}/api/tags")).timeout(Duration::from_secs(2)).call() else {
        return vec![];
    };
    let data: Value = resp.into_json().unwrap_or_default();
    data["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str().map(str::to_string)).collect()
}

pub fn ask_vlm(img: &RgbImage, model: &str, host: &str) -> Option<String> {
    let body = json!({
        "model": model,
        "prompt": VLM_PROMPT,
        "images": [crate::vision::encode(img).ok()?],
        "stream": false,
        "think": false,
        "options": {"temperature": 0},
    });
    let resp = ureq::post(&format!("{host}/api/generate")).timeout(Duration::from_secs(300)).send_json(body).ok()?;
    let data: Value = resp.into_json().ok()?;
    let text = data["response"].as_str()?.trim().to_lowercase();
    let word: String = text.split_whitespace().next()?.trim_matches(|c: char| ".,:;\"'`*".contains(c)).to_string();
    HEAD_CLASSES.contains(&word.as_str()).then_some(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clusters(n: usize, seed: u64, spread: f32) -> (Array2<f32>, Vec<usize>) {
        let mut rng = fastrand::Rng::with_seed(seed);
        let k = HEAD_CLASSES.len();
        let centers: Vec<Vec<f32>> = (0..k).map(|_| (0..32).map(|_| rng.f32() * 2.0 - 1.0).collect()).collect();
        let labels: Vec<usize> = (0..n).map(|_| rng.usize(0..k)).collect();
        let rows: Vec<Vec<f32>> = labels
            .iter()
            .map(|&l| {
                let v: Vec<f32> = centers[l].iter().map(|c| c + (rng.f32() - 0.5) * spread).collect();
                let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                v.iter().map(|x| x / norm).collect()
            })
            .collect();
        (to_matrix(&rows), labels)
    }

    #[test]
    fn head_learns_and_calibrates() {
        let (emb, labels) = clusters(1200, 0, 0.6);
        let oof = cross_validate(&emb, &labels, 5, 300);
        let top: Vec<usize> = oof.rows().into_iter().map(argmax).collect();
        let acc = top.iter().zip(&labels).filter(|(a, b)| a == b).count() as f64 / labels.len() as f64;
        assert!(acc > 0.9, "{acc}");
        let thresholds = calibrate_thresholds(&oof, &labels, TARGET_PRECISION);
        for (c, t) in &thresholds {
            let i = label_of(c);
            let chosen: Vec<usize> = (0..labels.len()).filter(|&r| top[r] == i && oof[[r, i]] as f64 >= *t).collect();
            if *t <= 1.0 {
                let agree = chosen.iter().filter(|&&r| labels[r] == i).count() as f64 / chosen.len() as f64;
                assert!(agree >= TARGET_PRECISION);
            }
        }
        let head = train_head(&emb, &labels, 300);
        let back = Head::from_json(&head.to_json()).unwrap();
        assert_eq!(back.w.dim(), head.w.dim());
    }

    #[test]
    fn unreachable_precision_means_never_alone() {
        let mut rng = fastrand::Rng::with_seed(1);
        let mut noise = Array2::from_shape_fn((400, HEAD_CLASSES.len()), |_| rng.f32());
        softmax_rows(&mut noise);
        let labels: Vec<usize> = (0..400).map(|_| rng.usize(0..HEAD_CLASSES.len())).collect();
        assert!(calibrate_thresholds(&noise, &labels, TARGET_PRECISION).values().all(|t| *t > 1.0));
    }

    #[test]
    fn class_bank_matches_the_classes() {
        assert_eq!(BANK.classes, CLASSES);
        assert!(BANK.embeddings.iter().all(|e| e.len() == BANK.embeddings[0].len()));
    }

    /// Needs the downloaded model: `cargo test -- --ignored siglip`.
    #[cfg(feature = "siglip")]
    #[test]
    #[ignore]
    fn siglip_matches_the_reference_model() {
        let img =
            image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/siglip_check.png")).unwrap().into_rgb8();
        let e = embedder().unwrap();
        let got = &e.images(&[&img]).unwrap()[0];
        let check: Vec<f32> = serde_json::from_value(BANK.check.as_ref().unwrap()["embedding"].clone()).unwrap();
        let cos: f32 = got.iter().zip(&check).map(|(a, b)| a * b).sum();
        assert!(cos > 0.98, "cosine with the reference: {cos}");
        let p = zero_shot(&to_matrix(std::slice::from_ref(got)));
        assert_eq!(top_class(p.row(0)).0, "screenshot");
    }
}
