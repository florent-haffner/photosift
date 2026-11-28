//! Image embeddings with SigLIP through ONNX Runtime, on the GPU when there is one.

// Everything here but `device_name` needs the `siglip` feature.
#![cfg_attr(not(feature = "siglip"), allow(unused_imports))]

use std::path::PathBuf;

use anyhow::Result;
use image::RgbImage;

use super::*;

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
