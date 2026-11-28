//! Step 6: Claude looks at what is still undecided, in parallel batches.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

use anyhow::Result;
use regex::Regex;
use serde_json::{Value, json};

use crate::catalog::Fields;
use crate::db::{Row, RowExt};
use crate::fields;
use crate::vision::{self, VisionItem};
use crate::xmp;

use super::Ctx;
use super::presort::load_large;

fn vision_candidates(ctx: &Ctx) -> Result<Vec<Row>> {
    let mut sql = String::from(
        "SELECT * FROM items WHERE error IS NULL AND thumb IS NOT NULL AND ai_category IS NULL \
         AND NOT (heur_category='duplicate' AND heur_conf>=0.99) AND heur_category != 'junk' AND companion_of IS NULL",
    );
    // the user already decided in their photo editor, for the photo or for the RAW paired with it
    sql.push_str(&format!(
        " AND NOT {d} AND NOT EXISTS (SELECT 1 FROM items c WHERE c.companion_of = items.id AND c.kind = 'raw' \
         AND {dc})",
        d = xmp::DECIDED_SQL,
        dc = xmp::DECIDED_SQL.replace("xmp_", "c.xmp_")
    ));
    match ctx.settings.vision.as_str() {
        "off" => return Ok(vec![]),
        "uncertain" => sql.push_str(" AND (heur_conf < 0.9 AND NOT (heur_category='photo' AND heur_conf>=0.75))"),
        _ => {}
    }
    ctx.catalog.query(&(sql + " ORDER BY taken_at"), &[])
}

static RECEIVED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)whatsapp|messenger|telegram|signal|received|re[çc]us?\b|\bsent\b").unwrap());

fn hint(r: &Row) -> String {
    let mut bits = vec![format!("file {}", r.s("rel").rsplit('/').next().unwrap_or(""))];
    if r.s("kind") == "video" {
        bits.push(format!("VIDEO key frame, {:.0}s", r.f("duration")));
    }
    bits.push(format!("{}×{}", r.i("width"), r.i("height")));
    bits.push(if r.s("camera").is_empty() {
        "no camera metadata".into()
    } else {
        format!("camera: {}", r.s("camera"))
    });
    if RECEIVED.is_match(r.s("rel")) {
        bits.push("its folder suggests it was received from someone, not taken by the owner".into());
    }
    match r.s("heur_category") {
        "duplicate" => bits.push("hint: near-identical burst shot, a sharper copy exists".into()),
        "photo" | "video" => {}
        other => bits.push(format!("local hint: {other} ({})", r.s("heur_reason"))),
    }
    bits.join(", ")
}

pub fn run_vision(ctx: &Ctx) -> Result<Value> {
    if let Some(lib) = ctx.library.as_ref().filter(|_| ctx.settings.reuse && ctx.settings.vision != "off") {
        let pending =
            ctx.catalog.query("SELECT id, sha1 FROM items WHERE ai_category IS NULL AND sha1 IS NOT NULL", &[])?;
        let known = lib.verdicts(&pending.iter().map(|r| r.s("sha1").to_string()).collect::<Vec<_>>(), &ctx.lang)?;
        if !known.is_empty() {
            let updates: Vec<(i64, Fields)> =
                pending.iter().filter_map(|r| Some((r.i("id"), known.get(r.s("sha1"))?.clone()))).collect();
            ctx.catalog.update_many(&updates)?;
            ctx.say(ctx.t("{n} Claude verdicts reused from earlier cleanups", &[("n", &ctx.n(known.len() as u64))]));
        }
    }
    let todo = vision_candidates(ctx)?;
    if todo.is_empty() {
        if ctx.settings.vision != "off" {
            ctx.say(ctx.t("Claude: nothing left to look at", &[]));
        }
        return Ok(json!({"sent": 0}));
    }
    let status = ctx.claude.status();
    if !status["ok"].as_bool().unwrap_or(false) {
        let reason = ctx.t(status["reason"].as_str().unwrap_or(""), &[]);
        ctx.say(ctx.t("Claude unavailable ({reason}): using local analysis only", &[("reason", &reason)]));
        ctx.catalog.set_meta("vision_error", &json!(reason))?;
        return Ok(json!({"sent": 0, "error": reason}));
    }
    let size = ctx.settings.batch_size.max(1);
    let total = todo.len() as u64;
    let how = if status["subscription"].as_bool().unwrap_or(false) {
        ctx.t("subscription", &[])
    } else if status["method"] == "api" {
        ctx.t("API key", &[])
    } else {
        status["method"].as_str().unwrap_or("CLI").to_string()
    };
    ctx.say(ctx.t(
        "Claude looks at {n} images in batches of {size} ({how})",
        &[("n", &ctx.n(total)), ("size", &size), ("how", &how)],
    ));
    let batches: Vec<Vec<VisionItem>> = todo
        .chunks(size)
        .map(|chunk| {
            chunk
                .iter()
                .filter_map(|r| Some(VisionItem { id: r.i("id"), image: load_large(ctx, r.i("id"))?, hint: hint(r) }))
                .collect::<Vec<_>>()
        })
        .filter(|b| !b.is_empty())
        .collect();
    ctx.progress("vision", 0, total, ctx.t("Claude is looking at the photos…", &[]));
    let done = AtomicUsize::new(0);
    let errors = Mutex::new(vec![]);
    let on_batch = |batch: &[VisionItem], result: Result<Vec<vision::Verdict>, String>| {
        match result {
            Err(e) => {
                if e != "stopped" {
                    let short: String = e.chars().take(120).collect();
                    ctx.say(
                        ctx.t("Claude batch failed ({err}); those photos keep the local verdict", &[("err", &short)]),
                    );
                }
                errors.lock().unwrap().push(e);
            }
            Ok(verdicts) => {
                let updates: Vec<(i64, Fields)> = verdicts
                    .iter()
                    .map(|v| {
                        (
                            v.id,
                            fields! {"ai_category" => v.category, "ai_conf" => v.confidence, "ai_reason" => v.reason,
                            "ai_caption" => v.caption, "verdict_source" => "claude"},
                        )
                    })
                    .collect();
                let _ = ctx.catalog.update_many(&updates);
            }
        }
        let n = done.fetch_add(batch.len(), Ordering::Relaxed) as u64 + batch.len() as u64;
        ctx.progress(
            "vision",
            n,
            total,
            ctx.t("Claude is looking at the photos… {done}/{total}", &[("done", &ctx.n(n)), ("total", &ctx.n(total))]),
        );
    };
    let (calls, cost) = vision::run(
        ctx.claude.as_ref(),
        &vision::Ask { lang: ctx.lang.clone(), model: ctx.settings.model.clone() },
        batches,
        ctx.settings.concurrency,
        &on_batch,
        &|| ctx.cancelled(),
    );
    ctx.check()?;
    let failed = errors.lock().unwrap().len();
    let usage = json!({"calls": calls, "equivalent_usd": (cost * 1000.0).round() / 1000.0, "errors": failed});
    ctx.catalog.set_meta("vision_usage", &usage)?;
    ctx.say(ctx.t(
        "Claude done: {calls} requests on the subscription, {failed} failed",
        &[("calls", &calls), ("failed", &failed)],
    ));
    Ok(json!({"sent": total, "calls": calls, "errors": failed}))
}
