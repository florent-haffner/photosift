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
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

mod embedder;
mod head;
mod model;
mod ollama;

pub use embedder::*;
pub use head::*;
pub use model::*;
pub use ollama::*;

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
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../models/siglip_classes.json")).expect("class bank"));

#[cfg(test)]
mod tests {
    use ndarray::Array2;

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
