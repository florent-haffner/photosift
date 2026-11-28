//! Step 7: final category, decision by policy, period; pairs follow their photo; the library remembers.

use std::collections::HashMap;

use anyhow::Result;
use serde_json::{Value, json};

use crate::db::{Row, RowExt};
use crate::fields;
use crate::xmp;

use super::Ctx;

fn period_of(iso: Option<&str>, group_by: &str) -> String {
    let Some(iso) = iso.filter(|s| s.len() >= 10) else { return "unknown".into() };
    match group_by {
        "year" => iso[..4].to_string(),
        "day" => iso[..10].to_string(),
        _ => iso[..7].to_string(),
    }
}

/// Final category from the local signals and Claude's verdict.
fn combine(r: &Row) -> (String, f64, String) {
    let h_cat = r.opt_s("heur_category").unwrap_or("photo").to_string();
    let h_conf = r.opt_f("heur_conf").unwrap_or(0.5);
    let a_cat = r.opt_s("ai_category").map(str::to_string);
    let a_conf = r.f("ai_conf");
    let (h_reason, a_reason) = (r.s("heur_reason").to_string(), r.s("ai_reason").to_string());
    if r.s("kind") == "video" {
        match a_cat.as_deref() {
            Some("screenshot") if a_conf >= 0.8 => return ("screenshot".into(), a_conf, a_reason),
            // Claude only sees one frame of a video: enough to suspect a mistake, not to delete it.
            Some("accidental") if a_conf >= 0.8 => return ("accidental".into(), 0.55, a_reason),
            _ => {}
        }
        if matches!(h_cat.as_str(), "screenshot" | "accidental") {
            return (h_cat, h_conf, h_reason);
        }
        return ("video".into(), 0.9, if a_reason.is_empty() { h_reason } else { a_reason });
    }
    if h_cat == "duplicate" || h_conf >= 0.95 {
        return (h_cat, h_conf, h_reason);
    }
    if let Some(a) = a_cat {
        if a == "blurry" && h_cat == "photo" && r.f("sharpness") > 400.0 {
            return ("photo".into(), 0.6, a_reason); // Claude saw softness, the pixels say sharp: the user decides
        }
        return (a, a_conf, a_reason);
    }
    if h_conf >= 0.5 {
        return (h_cat, h_conf, h_reason);
    }
    ("photo".into(), 0.5, h_reason)
}

/// The decision the user already made in their photo editor (XMP rating, reject, edits), with its reason.
fn editor_verdict(ctx: &Ctx, r: &Row) -> Option<(&'static str, String)> {
    let facts = xmp::Facts {
        rating: r.opt_i("xmp_rating"),
        label: None,
        edited: r.opt_i("xmp_edited") == Some(1),
        tool: r.opt_s("xmp_tool").map(str::to_string),
    };
    let decision = facts.decision()?;
    let tool = facts.tool.unwrap_or_else(|| ctx.t("your photo editor", &[]));
    let reason = match facts.rating {
        Some(n) if n < 0 => ctx.t("rejected in {tool}", &[("tool", &tool)]),
        Some(n) if n > 0 => ctx.t("rated {n} ★ in {tool}", &[("n", &n), ("tool", &tool)]),
        _ => ctx.t("edited in {tool}", &[("tool", &tool)]),
    };
    Some((decision, reason))
}

pub fn organise(ctx: &Ctx) -> Result<Value> {
    ctx.progress("organise", 0, 1, ctx.t("Sorting by date…", &[]));
    let policy = &ctx.settings.policy;
    let rows = ctx.catalog.query("SELECT * FROM items", &[])?;
    // In a RAW + JPEG pair the editor's metadata usually sits on the RAW: it decides for the pair.
    let from_raw: HashMap<i64, &Row> = rows
        .iter()
        .filter(|r| r.s("kind") == "raw" && editor_verdict(ctx, r).is_some())
        .filter_map(|r| r.opt_i("companion_of").map(|p| (p, r)))
        .collect();
    let mut updates = vec![];
    let mut by_editor = 0;
    for r in &rows {
        let period = period_of(r.opt_s("taken_at"), &ctx.settings.group_by);
        if r.opt_s("error").is_some() {
            updates.push((r.i("id"), fields! {"period" => period, "category" => "photo", "auto_decision" => "keep"}));
            continue;
        }
        let (category, conf, reason) = combine(r);
        let editor =
            editor_verdict(ctx, r).or_else(|| from_raw.get(&r.i("id")).and_then(|raw| editor_verdict(ctx, raw)));
        if let Some((decision, reason)) = editor {
            by_editor += 1;
            updates.push((
                r.i("id"),
                fields! {"period" => period, "category" => category, "auto_decision" => decision, "heur_reason" => reason},
            ));
            continue;
        }
        let mut decision = policy.get(&category).map(String::as_str).unwrap_or("review");
        if decision == "delete" && conf < 0.6 {
            decision = "review";
        }
        let heur_reason =
            if r.opt_s("ai_reason").is_some() || reason.is_empty() { r.s("heur_reason").to_string() } else { reason };
        updates.push((
            r.i("id"),
            fields! {"period" => period, "category" => category, "auto_decision" => decision, "heur_reason" => heur_reason},
        ));
    }
    ctx.catalog.update_many(&updates)?;
    if by_editor > 0 {
        let tool = rows.iter().find_map(|r| r.opt_s("xmp_tool")).map(str::to_string);
        let tool = tool.unwrap_or_else(|| ctx.t("your photo editor", &[]));
        ctx.say(ctx.t(
            "{n} photos already rated, rejected or edited in {tool}: your choice is kept, Claude skips them",
            &[("n", &ctx.n(by_editor as u64)), ("tool", &tool)],
        ));
    }
    // RAW files shot together with a JPEG follow the JPEG's verdict: same photo, same fate.
    ctx.catalog.execute(
        "UPDATE items SET category = p.category, auto_decision = p.auto_decision, heur_reason = p.heur_reason, \
             ai_reason = p.ai_reason, ai_caption = p.ai_caption, period = p.period \
         FROM (SELECT id, category, auto_decision, heur_reason, ai_reason, ai_caption, period FROM items) AS p \
         WHERE items.companion_of = p.id AND items.kind = 'raw' AND items.error IS NULL",
        &[],
    )?;
    // The video half of a Live Photo goes with a deleted still; with a kept still, the live_motion policy decides.
    let live = policy.get("live_motion").cloned().unwrap_or_else(|| "keep".into());
    ctx.catalog.set_meta("live_policy", &json!(live))?;
    ctx.catalog.execute(
        "UPDATE items SET category = 'live_motion', period = p.period, heur_reason = ?, \
             auto_decision = CASE WHEN p.auto_decision = 'keep' THEN ? ELSE p.auto_decision END \
         FROM (SELECT id, auto_decision, period FROM items) AS p \
         WHERE items.companion_of = p.id AND items.kind = 'video' AND items.error IS NULL",
        &[json!(ctx.t("motion part of a Live Photo", &[])), json!(live)],
    )?;
    if ctx.library.is_some() {
        remember(ctx)?;
    }
    let totals = ctx.catalog.totals()?;
    ctx.say(ctx.t(
        "Proposal: keep {keep}, delete {delete}, check {review} (frees {size})",
        &[
            ("keep", &ctx.n(totals.i("keep") as u64)),
            ("delete", &ctx.n(totals.i("del") as u64)),
            ("review", &ctx.n(totals.i("review") as u64)),
            ("size", &ctx.size(totals.i("delete_bytes"))),
        ],
    ));
    Ok(Value::Object(totals))
}

/// Save this run's analyses and verdicts in the library, and restore the user's earlier "keep" choices.
fn remember(ctx: &Ctx) -> Result<()> {
    let lib = ctx.library.as_ref().unwrap();
    let rows = ctx.catalog.query("SELECT * FROM items WHERE analysed=1", &[])?;
    lib.store_analysis(&rows, &ctx.lang, &ctx.thumbs())?;
    lib.store_verdicts(&rows, &ctx.lang)?;
    if !ctx.settings.reuse {
        return Ok(());
    }
    let candidates: Vec<&Row> = rows
        .iter()
        .filter(|r| r.s("auto_decision") != "keep" && r.opt_s("user_decision").is_none() && r.opt_s("sha1").is_some())
        .collect();
    let kept = lib.kept(&candidates.iter().map(|r| r.s("sha1").to_string()).collect::<Vec<_>>())?;
    let ids: Vec<i64> = candidates.iter().filter(|r| kept.contains(r.s("sha1"))).map(|r| r.i("id")).collect();
    if !ids.is_empty() {
        ctx.catalog.set_user_decision(&ids, Some("keep"))?;
        ctx.say(ctx.t("{n} photos you kept last time are kept again", &[("n", &ids.len())]));
    }
    Ok(())
}
