//! Step 5: local pre-sorting (SigLIP on the GPU, then an optional Ollama model) before Claude.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Result, anyhow};
use image::RgbImage;
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::db::{Row, RowExt};
use crate::fields;
use crate::media::{self};
use crate::prefilter as pf;
use crate::xmp;

use super::{Ctx, thumb_file};

/// Photos level 1 may look at: not flagged by the local analysis, no verdict yet, not the RAW of a pair.
#[cfg_attr(not(feature = "siglip"), allow(dead_code))]
fn prefilter_candidates(ctx: &Ctx) -> Result<Vec<Row>> {
    ctx.catalog.query(
        &format!(
            "SELECT id, rel, sha1, heur_category, heur_conf FROM items WHERE error IS NULL AND thumb IS NOT NULL \
         AND sha1 IS NOT NULL AND ai_category IS NULL AND companion_of IS NULL AND kind IN ('image', 'raw') \
         AND (heur_category = 'photo' OR (heur_category = 'screenshot' AND heur_conf < 0.95)) \
         AND NOT {decided} ORDER BY id",
            decided = xmp::DECIDED_SQL
        ),
        &[],
    )
}

#[cfg_attr(not(feature = "siglip"), allow(dead_code))]
struct HeadState {
    head: Option<pf::Head>,
    thresholds: std::collections::BTreeMap<String, f64>,
    metrics: Value,
}

/// Train the head on this library's Claude verdicts when there are enough of them; else zero-shot.
fn refresh_head(ctx: &Ctx, force: bool) -> Result<HeadState> {
    let zero = |n: usize| HeadState {
        head: None,
        thresholds: pf::default_thresholds(),
        metrics: json!({"mode": "zero-shot", "verdicts": n}),
    };
    let Some(lib) = &ctx.library else { return Ok(zero(0)) };
    let (sha1s, cats) = lib.training_set(pf::MODEL_ID)?;
    if sha1s.len() < pf::MIN_TRAINING {
        return Ok(zero(sha1s.len()));
    }
    if !force
        && let Some(saved) = lib.get_meta("prefilter_head")
        && saved["n"].as_u64() == Some(sha1s.len() as u64)
        && let Some(head) = pf::Head::from_json(&saved["head"])
    {
        let thresholds =
            serde_json::from_value(saved["thresholds"].clone()).unwrap_or_else(|_| pf::default_thresholds());
        return Ok(HeadState { head: Some(head), thresholds, metrics: saved["metrics"].clone() });
    }
    let vectors = lib.embeddings(&sha1s, pf::MODEL_ID)?;
    let emb = pf::to_matrix(&sha1s.iter().map(|s| vectors[s].clone()).collect::<Vec<_>>());
    let labels: Vec<usize> = cats.iter().map(|c| pf::label_of(c)).collect();
    let oof = pf::cross_validate(&emb, &labels, 5, 400);
    let thresholds = pf::calibrate_thresholds(&oof, &labels, pf::TARGET_PRECISION);
    let metrics = pf::head_metrics(&oof, &labels, &thresholds, "learnt");
    let head = pf::train_head(&emb, &labels, 400);
    lib.set_meta(
        "prefilter_head",
        &json!({"n": sha1s.len(), "head": head.to_json(), "thresholds": thresholds, "metrics": metrics}),
    )?;
    ctx.say(ctx.t("Local pre-sorting retrained on {n} Claude verdicts", &[("n", &sha1s.len())]));
    Ok(HeadState { head: Some(head), thresholds, metrics })
}

pub(super) fn load_large(ctx: &Ctx, id: i64) -> Option<RgbImage> {
    let data = std::fs::read(thumb_file(&ctx.dir, id, true)).ok()?;
    media::decode_jpeg(&data, 4096).ok().map(|(img, _, _)| img)
}

pub fn run_prefilter(ctx: &Ctx) -> Result<Value> {
    let mode = ctx.settings.prefilter.as_str();
    if mode == "off" || ctx.settings.vision == "off" {
        return Ok(json!({"skipped": true}));
    }
    let status = pf::status();
    if !status["available"].as_bool().unwrap_or(false) {
        let why = ctx.t(status["reason"].as_str().unwrap_or(""), &[]);
        ctx.say(ctx.t("Local pre-sorting unavailable ({why}): Claude looks at everything", &[("why", &why)]));
        return Ok(json!({"skipped": true, "reason": why}));
    }
    #[cfg(feature = "siglip")]
    {
        prefilter_with_model(ctx, mode)
    }
    #[cfg(not(feature = "siglip"))]
    unreachable!()
}

#[cfg(feature = "siglip")]
fn prefilter_with_model(ctx: &Ctx, mode: &str) -> Result<Value> {
    let rows = prefilter_candidates(ctx)?;
    if rows.is_empty() {
        return Ok(json!({"candidates": 0}));
    }
    let total = rows.len() as u64;
    let embedder = pf::embedder()?;
    let msg = ctx.t("Local pre-sorting on {dev}…", &[("dev", &embedder.device)]);
    ctx.progress("prefilter", 0, total, msg.clone());

    // Embeddings: from the library when known, else computed from the 1280 px previews, in batches.
    let sha1s: Vec<String> = rows.iter().map(|r| r.s("sha1").to_string()).collect();
    let mut known = match &ctx.library {
        Some(lib) => lib.embeddings(&sha1s, pf::MODEL_ID)?,
        None => HashMap::new(),
    };
    let todo: Vec<&Row> = rows.iter().filter(|r| !known.contains_key(r.s("sha1"))).collect();
    let mut done = (rows.len() - todo.len()) as u64;
    for chunk in todo.chunks(128) {
        ctx.check()?;
        let loaded: Vec<(&Row, RgbImage)> =
            chunk.par_iter().filter_map(|r| Some((*r, load_large(ctx, r.i("id"))?))).collect();
        let imgs: Vec<&RgbImage> = loaded.iter().map(|(_, i)| i).collect();
        let vecs = embedder.images(&imgs)?;
        let fresh: HashMap<String, Vec<f32>> =
            loaded.iter().zip(vecs).map(|((r, _), v)| (r.s("sha1").to_string(), v)).collect();
        if let Some(lib) = &ctx.library {
            lib.store_embeddings(&fresh, pf::MODEL_ID)?;
        }
        known.extend(fresh);
        done += chunk.len() as u64;
        ctx.progress("prefilter", done.min(total), total, msg.clone());
    }
    let rows: Vec<&Row> = rows.iter().filter(|r| known.contains_key(r.s("sha1"))).collect();
    let emb = pf::to_matrix(&rows.iter().map(|r| known[r.s("sha1")].clone()).collect::<Vec<_>>());
    let state = refresh_head(ctx, false)?;
    let proba = match &state.head {
        Some(h) => h.proba(&emb),
        None => pf::zero_shot(&emb),
    };
    let mut thresholds = state.thresholds.clone();
    if mode == "measure" {
        thresholds.values_mut().for_each(|t| *t = 1.01); // compute everything, decide nothing
    }
    let (mut updates, mut undecided) = (vec![], vec![]);
    for (r, p) in rows.iter().zip(proba.rows()) {
        let (top, conf) = pf::top_class(p);
        let mut f = fields! {"local_category" => top, "local_conf" => (conf * 1e4).round() / 1e4};
        if pf::DECIDE_ALONE.contains(&top) && conf >= *thresholds.get(top).unwrap_or(&1.01) {
            let p = format!("{conf:.2}");
            f.extend(fields! {
                "ai_category" => top, "ai_conf" => (conf * 1e3).round() / 1e3,
                "ai_reason" => ctx.t("Local pre-sorting: {cat} ({p})", &[("cat", &ctx.t(top, &[])), ("p", &p)]),
                "ai_caption" => "", "verdict_source" => "local",
            });
        } else {
            undecided.push((*r, top));
        }
        updates.push((r.i("id"), f));
    }
    ctx.catalog.update_many(&updates)?;
    let level1 = rows.len() - undecided.len();
    let level2 = if mode == "embeddings+vlm" && !undecided.is_empty() { run_local_vlm(ctx, &undecided)? } else { 0 };
    let how = ctx.t(if state.head.is_some() { "learnt on your verdicts" } else { "without training yet" }, &[]);
    let rest = undecided.len() - level2;
    if mode == "embeddings+vlm" {
        ctx.say(ctx.t(
            "Local pre-sorting ({how}): {l1} decided by SigLIP, {l2} by {vlm}, {rest} left for Claude",
            &[("how", &how), ("l1", &level1), ("l2", &level2), ("vlm", &ctx.settings.local_vlm), ("rest", &rest)],
        ));
    } else {
        ctx.say(ctx.t(
            "Local pre-sorting ({how}): {l1} decided by SigLIP, {rest} left for Claude",
            &[("how", &how), ("l1", &level1), ("rest", &rest)],
        ));
    }
    let result = json!({"candidates": total, "level1": level1, "level2": level2, "metrics": state.metrics, "device": embedder.device});
    ctx.catalog.set_meta("prefilter", &result)?;
    Ok(result)
}

/// Level 2: the local vision model settles a photo only when it agrees with level 1's best guess.
#[cfg_attr(not(feature = "siglip"), allow(dead_code))]
fn run_local_vlm(ctx: &Ctx, undecided: &[(&Row, &'static str)]) -> Result<usize> {
    let model = &ctx.settings.local_vlm;
    if !pf::ollama_models(pf::OLLAMA).contains(model) {
        ctx.say(ctx.t("Local vision model {m} not found in Ollama: skipped", &[("m", model)]));
        return Ok(0);
    }
    let total = undecided.len() as u64;
    let done = AtomicUsize::new(0);
    let decided = AtomicUsize::new(0);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    pool.install(|| {
        undecided.par_iter().for_each(|(r, top)| {
            if ctx.cancelled() {
                return;
            }
            if let Some(img) = load_large(ctx, r.i("id"))
                && let Some(answer) = pf::ask_vlm(&img, model, pf::OLLAMA)
                && answer == *top
                && pf::CLASSES.contains(&answer.as_str())
            {
                let reason = ctx.t("Local pre-sorting: SigLIP and {m} agree ({cat})", &[("m", model), ("cat", &ctx.t(&answer, &[]))]);
                let _ = ctx.catalog.update(
                    r.i("id"),
                    fields! {"ai_category" => answer, "ai_conf" => 0.8, "ai_reason" => reason, "ai_caption" => "", "verdict_source" => "local_vlm"},
                );
                decided.fetch_add(1, Ordering::Relaxed);
            }
            let n = done.fetch_add(1, Ordering::Relaxed) as u64 + 1;
            ctx.progress("prefilter", n, total, ctx.t("Local vision model on doubtful photos…", &[]));
        })
    });
    ctx.check()?;
    Ok(decided.into_inner())
}

/// Compare level 1 with Claude on this library's verdicts: zero-shot as shipped, and the learnt head.
pub fn calibration_report(ctx: &Ctx) -> Result<Value> {
    let lib = ctx.library.as_ref().ok_or_else(|| anyhow!("no library"))?;
    let (sha1s, cats) = lib.training_set(pf::MODEL_ID)?;
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for c in &cats {
        *counts.entry(c).or_default() += 1;
    }
    let mut report = json!({"verdicts": sha1s.len(), "claude_categories": counts});
    if sha1s.len() < 30 {
        report["note"] = json!("not enough Claude verdicts with embeddings");
        return Ok(report);
    }
    let vectors = lib.embeddings(&sha1s, pf::MODEL_ID)?;
    let emb = pf::to_matrix(&sha1s.iter().map(|s| vectors[s].clone()).collect::<Vec<_>>());
    let labels: Vec<usize> = cats.iter().map(|c| pf::label_of(c)).collect();
    report["zero_shot"] = pf::head_metrics(&pf::zero_shot(&emb), &labels, &pf::default_thresholds(), "zero-shot");
    report["learnt"] = if sha1s.len() >= pf::MIN_TRAINING {
        refresh_head(ctx, true)?.metrics
    } else {
        json!({"note": format!("needs {} Claude verdicts, has {}", pf::MIN_TRAINING, sha1s.len())})
    };
    Ok(report)
}
