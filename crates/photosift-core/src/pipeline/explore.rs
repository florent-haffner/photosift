//! Step 2: how the library is organised; media registered; RAW + JPEG pairs and Live Photos linked.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use anyhow::Result;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::catalog::Catalog;
use crate::db::RowExt;
use crate::fields;
use crate::media::{self};

use super::Ctx;

pub fn explore(ctx: &Ctx) -> Result<Value> {
    ctx.progress("explore", 0, 1, ctx.t("Exploring the folder structure…", &[]));
    let files = ctx.catalog.query("SELECT rel, size, mtime FROM files", &[])?;
    let mut by_kind: HashMap<&str, u64> = HashMap::new();
    let mut by_ext: HashMap<String, u64> = HashMap::new();
    let mut folders: HashMap<String, (u64, u64, u64)> = HashMap::new(); // files, media, bytes
    let mut rows = vec![];
    for f in &files {
        let rel = f.s("rel");
        let parts: Vec<&str> = rel.split('/').collect();
        let top = if parts.len() > 1 { parts[0].to_string() } else { ".".into() };
        let entry = folders.entry(top).or_default();
        entry.0 += 1;
        entry.2 += f.i("size") as u64;
        let kind = media::kind_of(rel);
        match kind {
            Some(k) if k != "video" || ctx.settings.include_videos => {
                entry.1 += 1;
                *by_kind.entry(k).or_default() += 1;
                *by_ext.entry(format!(".{}", media::ext_of(rel))).or_default() += 1;
                rows.push((rel.to_string(), k, f.i("size"), f.f("mtime")));
            }
            _ => *by_kind.entry("other").or_default() += 1,
        }
    }
    if ctx.settings.sample > 0 && rows.len() > ctx.settings.sample {
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        fastrand::Rng::with_seed(42).shuffle(&mut rows);
        rows.truncate(ctx.settings.sample);
    }
    ctx.catalog.add_entries(&rows)?;
    let (raw_pairs, live) = link_companions(&ctx.catalog)?;
    let rels: Vec<&str> = files.iter().map(|f| f.s("rel")).collect();
    let patterns = layout_patterns(&rels);
    let mut exts: Vec<(String, u64)> = by_ext.into_iter().collect();
    exts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut folder_list: Vec<Value> = folders
        .into_iter()
        .map(|(name, (files, media, bytes))| json!({"name": name, "files": files, "media": media, "bytes": bytes}))
        .collect();
    folder_list.sort_by(|a, b| {
        b["media"].as_u64().cmp(&a["media"].as_u64()).then(a["name"].as_str().cmp(&b["name"].as_str()))
    });
    let folder_count = folder_list.len();
    folder_list.truncate(40);
    let depth = rels.iter().map(|r| r.matches('/').count()).max().unwrap_or(0);
    let k = |name: &str| by_kind.get(name).copied().unwrap_or(0);
    let summary = json!({
        "kinds": by_kind,
        "extensions": exts.into_iter().take(12).map(|(k, v)| (k, json!(v))).collect::<Map<String, Value>>(),
        "folders": folder_list,
        "folder_count": folder_count,
        "max_depth": depth,
        "patterns": patterns,
        "raw_pairs": raw_pairs,
        "live_photos": live,
    });
    ctx.catalog.set_meta("structure", &summary)?;
    if raw_pairs > 0 {
        ctx.say(ctx.t("{n} RAW files are paired with their JPEG: they will be judged together", &[("n", &raw_pairs)]));
    }
    if live > 0 {
        ctx.say(ctx.t("{n} Live Photos: their video follows the photo", &[("n", &live)]));
    }
    let shown: Vec<String> = patterns.iter().map(|p| ctx.t(p, &[])).collect();
    let shown = if shown.is_empty() { ctx.t("no particular pattern", &[]) } else { shown.join(", ") };
    ctx.say(ctx.t(
        "Library layout: {patterns}; {img} images, {vid} videos, {raw} RAW, {other} other files",
        &[
            ("patterns", &shown),
            ("img", &ctx.n(k("image"))),
            ("vid", &ctx.n(k("video"))),
            ("raw", &ctx.n(k("raw"))),
            ("other", &ctx.n(k("other"))),
        ],
    ));
    Ok(summary)
}

/// Pair the files a camera writes for one shot (same folder, same name) with their still image:
/// RAW + JPEG/HEIC (one photo in two formats) and HEIC/JPEG + MOV (an iPhone Live Photo).
fn link_companions(catalog: &Catalog) -> Result<(usize, usize)> {
    let mut groups: HashMap<String, HashMap<String, Vec<i64>>> = HashMap::new();
    for r in catalog.query("SELECT id, rel, kind FROM items", &[])? {
        let rel = r.s("rel");
        let stem = match rel.rfind('.') {
            Some(dot) if !rel[dot..].contains('/') => &rel[..dot],
            _ => rel,
        };
        groups.entry(stem.to_lowercase()).or_default().entry(r.s("kind").to_string()).or_default().push(r.i("id"));
    }
    let (mut updates, mut raws, mut lives) = (vec![], 0, 0);
    for kinds in groups.values() {
        let Some(primary) = kinds.get("image").and_then(|v| v.iter().min()) else { continue };
        for id in kinds.get("raw").into_iter().flatten() {
            updates.push((*id, fields! {"companion_of" => primary}));
            raws += 1;
        }
        for id in kinds.get("video").into_iter().flatten() {
            updates.push((*id, fields! {"companion_of" => primary}));
            lives += 1;
        }
    }
    catalog.update_many(&updates)?;
    Ok((raws, lives))
}

static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(19|20)\d{2}$").unwrap());
static DATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(19|20)\d{2}[-_ ]?(0[1-9]|1[0-2])").unwrap());
static ROLL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(IMG|DSC|PXL|DSCN|P\d{3})_?\d{3,}").unwrap());
static SHOTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)screen ?shot|capture d").unwrap());

fn layout_patterns(rels: &[&str]) -> Vec<&'static str> {
    let mut found = vec![];
    let tops: BTreeSet<&str> = rels.iter().filter(|r| r.contains('/')).filter_map(|r| r.split('/').next()).collect();
    if tops.iter().any(|t| YEAR.is_match(t)) {
        found.push("year folders");
    }
    if rels.iter().any(|r| r.rsplit_once('/').is_some_and(|(dir, _)| DATED.is_match(dir))) {
        found.push("dated folders");
    }
    let names: String = rels.iter().take(5000).map(|r| r.rsplit('/').next().unwrap_or(r)).collect::<Vec<_>>().join(" ");
    if tops.iter().any(|t| t.contains("DCIM")) || ROLL.is_match(&names) {
        found.push("camera roll");
    }
    if names.contains("-WA") {
        found.push("WhatsApp media");
    }
    if SHOTS.is_match(&names) {
        found.push("screenshots mixed in");
    }
    if tops.is_empty() {
        found.push("flat folder");
    }
    found
}
