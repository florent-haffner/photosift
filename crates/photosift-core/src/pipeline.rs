//! The steps of a cleanup, as plain functions over a job context. `jobs.rs` runs them in order and records the
//! step reached, so a job resumes where it stopped (every step is idempotent over the catalog).
//!
//! backup → explore → analyse → duplicates → prefilter → vision → organise → review ⏸ → apply

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use anyhow::{Result, anyhow};
use chrono::NaiveDateTime;
use image::RgbImage;
use rayon::prelude::*;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::backup;
use crate::catalog::{Catalog, Fields};
use crate::config::JobSettings;
use crate::db::{Row, RowExt};
use crate::fields;
use crate::heuristics::{self, hamming};
use crate::i18n::{num, tr};
use crate::library::{Library, hex_sha1};
use crate::media::{self, from_timestamp};
use crate::prefilter as pf;
use crate::raw;
use crate::sources::{Entry, Source, TRASH_DIR};
use crate::tools;
use crate::vision::{self, SharedRunner, VisionItem};

pub const STEPS: &[&str] =
    &["backup", "explore", "analyse", "duplicates", "prefilter", "vision", "organise", "review", "apply"];

#[derive(Debug)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}
impl std::error::Error for Cancelled {}

pub type Report = Arc<dyn Fn(&str, u64, u64, String) + Send + Sync>;
pub type Log = Arc<dyn Fn(String) + Send + Sync>;

pub struct Ctx {
    pub job_id: String,
    pub dir: PathBuf,
    pub settings: JobSettings,
    pub catalog: Catalog,
    pub source: Source,
    pub lang: String,
    pub library: Option<Library>,
    pub report: Report,
    pub log: Log,
    pub cancel: Arc<AtomicBool>,
    pub claude: SharedRunner,
}

pub const ISO: &str = "%Y-%m-%dT%H:%M:%S";

impl Ctx {
    pub fn t(&self, text: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
        tr(&self.lang, text, vars)
    }
    pub fn n(&self, n: impl Into<u64>) -> String {
        num(&self.lang, n)
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled() { Err(Cancelled.into()) } else { Ok(()) }
    }
    pub fn thumbs(&self) -> PathBuf {
        let p = self.dir.join("thumbs");
        let _ = std::fs::create_dir_all(&p);
        p
    }
    fn say(&self, msg: String) {
        (self.log)(msg)
    }
    fn progress(&self, step: &str, done: u64, total: u64, msg: String) {
        (self.report)(step, done, total, msg)
    }
}

fn gb(lang: &str, bytes: i64) -> String {
    let s = format!("{:.2}", bytes as f64 / 1e9);
    if lang == "fr" { s.replace('.', ",") } else { s }
}

// --- 1. Inventory + backup ------------------------------------------------------------------------------------

pub fn inventory(ctx: &Ctx) -> Result<Value> {
    ctx.progress("backup", 0, 0, ctx.t("Listing files…", &[]));
    let mut batch = vec![];
    let (mut count, mut total) = (0u64, 0u64);
    ctx.source.walk(|e| {
        count += 1;
        total += e.size;
        batch.push((e.rel, e.size, e.mtime));
        if batch.len() >= 2000 {
            ctx.catalog.add_files(&batch)?;
            batch.clear();
            ctx.progress("backup", 0, 0, ctx.t("Listing files… {n}", &[("n", &ctx.n(count))]));
            ctx.check()?;
        }
        Ok(())
    })?;
    ctx.catalog.add_files(&batch)?;
    let inv = json!({"files": count, "bytes": total});
    ctx.catalog.set_meta("inventory", &inv)?;
    ctx.say(ctx.t(
        "Found {n} files ({gb} GB) in {src}",
        &[("n", &ctx.n(count)), ("gb", &gb(&ctx.lang, total as i64)), ("src", &ctx.source.label)],
    ));
    Ok(inv)
}

fn entries(rows: &[Row]) -> Vec<Entry> {
    rows.iter().map(|r| Entry { rel: r.s("rel").to_string(), size: r.i("size") as u64, mtime: r.f("mtime") }).collect()
}

pub fn run_backup(ctx: &Ctx) -> Result<Value> {
    if ctx.catalog.get_meta("inventory").is_none() {
        inventory(ctx)?;
    }
    if let Some(existing) = ctx.catalog.get_meta("backup")
        && existing["path"].as_str().is_some_and(|p| Path::new(p).exists())
    {
        return Ok(existing);
    }
    let result = match ctx.settings.backup.as_str() {
        "changes" => {
            ctx.say(ctx.t("Targeted backup: the files about to change will be archived right before applying", &[]));
            json!({"deferred": true})
        }
        "none" => {
            ctx.say(ctx.t("Backup skipped (disabled in the settings)", &[]));
            json!({"skipped": true})
        }
        fmt => {
            let files = entries(&ctx.catalog.query("SELECT * FROM files ORDER BY rel", &[])?);
            let dest = PathBuf::from(&ctx.settings.backup_dir);
            ctx.say(ctx.t(
                "Backing up {n} files to {dest} ({fmt})",
                &[("n", &ctx.n(files.len() as u64)), ("dest", &dest.display()), ("fmt", &fmt)],
            ));
            let r = backup::make_backup(
                &ctx.source,
                &files,
                &dest,
                fmt,
                &mut |done, total, current| {
                    let msg = if current == "verifying" {
                        ctx.t("Verifying the archive…", &[])
                    } else {
                        current.to_string()
                    };
                    ctx.progress("backup", done, total, msg);
                },
                &|| ctx.cancelled(),
            )?;
            log_backup(ctx, &r);
            r
        }
    };
    ctx.catalog.set_meta("backup", &result)?;
    Ok(result)
}

fn log_backup(ctx: &Ctx, r: &Value) {
    ctx.say(ctx.t(
        "Backup written and verified: {path} ({gb} GB, {s} s)",
        &[
            ("path", &r["path"].as_str().unwrap_or("")),
            ("gb", &gb(&ctx.lang, r["bytes"].as_i64().unwrap_or(0))),
            ("s", &r["seconds"]),
        ],
    ));
}

// --- 2. Explore -----------------------------------------------------------------------------------------------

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
pub fn link_companions(catalog: &Catalog) -> Result<(usize, usize)> {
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

// --- 3. Analyse -----------------------------------------------------------------------------------------------

pub const SHORT_VIDEO_S: f64 = 1.5;

pub fn analyse_all(ctx: &Ctx) -> Result<Value> {
    let todo = ctx.catalog.query("SELECT id, rel, kind, size, mtime FROM items WHERE analysed=0 ORDER BY rel", &[])?;
    let total = ctx.catalog.count("SELECT COUNT(*) FROM items", &[])? as u64;
    let mut done = total - todo.len() as u64;
    ctx.progress("analyse", done, total, ctx.t("Reading photos…", &[]));
    let reused = AtomicUsize::new(0);
    let thumbs = ctx.thumbs();
    let work = |row: &Row| -> Option<(i64, Fields)> {
        if ctx.cancelled() {
            return None;
        }
        let id = row.i("id");
        if let Some(lib) = ctx.library.as_ref().filter(|_| ctx.settings.reuse)
            && let Some(mut cached) = lib.analysis(row.s("rel"), row.i("size"), row.f("mtime"), &ctx.lang)
        {
            let has_thumb = cached.get("thumb").is_some_and(|t| !t.is_null());
            if !has_thumb || lib.restore_thumbs(cached.get("sha1").and_then(Value::as_str).unwrap_or(""), id, &thumbs) {
                reused.fetch_add(1, Ordering::Relaxed);
                cached.insert("analysed".into(), json!(1));
                cached.insert("thumb".into(), if has_thumb { json!(format!("{id}.jpg")) } else { Value::Null });
                return Some((id, cached));
            }
        }
        Some((
            id,
            analyse_one(ctx, row, &thumbs).unwrap_or_else(|e| {
                let msg: String = format!("{e:#}").chars().take(300).collect();
                fields! {"analysed" => 1, "error" => msg, "category" => "photo", "auto_decision" => "keep"}
            }),
        ))
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let mut pending: Vec<(i64, Fields)> = vec![];
    std::thread::scope(|s| -> Result<()> {
        s.spawn(|| {
            todo.par_iter().for_each_with(tx, |tx, row| {
                if let Some(r) = work(row) {
                    let _ = tx.send(r);
                }
            })
        });
        let mut last = Instant::now();
        for item in rx {
            pending.push(item);
            done += 1;
            if pending.len() >= 64 || last.elapsed().as_millis() > 500 {
                ctx.catalog.update_many(&pending)?;
                pending.clear();
                last = Instant::now();
                ctx.progress(
                    "analyse",
                    done,
                    total,
                    ctx.t("Reading photos… {done}/{total}", &[("done", &ctx.n(done)), ("total", &ctx.n(total))]),
                );
            }
        }
        Ok(())
    })?;
    ctx.catalog.update_many(&pending)?;
    ctx.check()?;
    let reused = reused.into_inner();
    if reused > 0 {
        ctx.say(
            ctx.t("{n} photos already known from an earlier cleanup: not read again", &[("n", &ctx.n(reused as u64))]),
        );
    }
    let errors = ctx.catalog.count("SELECT COUNT(*) FROM items WHERE error IS NOT NULL", &[])?;
    if errors > 0 {
        ctx.say(ctx.t("{n} files could not be read; they are kept untouched", &[("n", &errors)]));
    }
    Ok(json!({"analysed": total, "errors": errors}))
}

pub fn analyse_one(ctx: &Ctx, row: &Row, thumbs: &Path) -> Result<Fields> {
    let (rel, kind, id) = (row.s("rel"), row.s("kind"), row.i("id"));
    let name = Path::new(rel).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = row.i("size");
    if size == 0 {
        return Ok(fields! {
            "analysed" => 1,
            "sha1" => hex_sha1(b""),
            "taken_at" => from_timestamp(row.f("mtime")).format(ISO).to_string(),
            "date_source" => "mtime",
            "heur_category" => "junk",
            "heur_conf" => 0.99,
            "heur_reason" => ctx.t("empty file (0 bytes)", &[]),
        });
    }
    let path = ctx.source.path(rel)?;
    let mut out = fields! {"analysed" => 1};
    let (img, mut info, sha1) = if kind == "video" {
        let info = media::probe_video(&path);
        let img = media::video_frame(&path, info.duration).or_else(|| nas_thumbnail(ctx, rel));
        // the first 8 MB + the size: enough to catch exact copies without reading whole videos
        let mut head = ctx.source.read_head(rel, 8 << 20)?;
        head.extend_from_slice(size.to_string().as_bytes());
        out.insert("duration".into(), json!(info.duration));
        (img, info, hex_sha1(&head))
    } else {
        let data = ctx.source.read(rel)?;
        let sha1 = hex_sha1(&data);
        let (img, info) =
            if kind == "raw" { raw::read_raw(&data) } else { media::read_image(&data, &name, Some(&path))? };
        (img.or_else(|| nas_thumbnail(ctx, rel)), info, sha1)
    };
    if let Some(i) = &img
        && info.width == 0
    {
        (info.width, info.height) = (i.width(), i.height());
    }
    out.insert("camera".into(), json!(info.camera));
    out.insert("software".into(), json!(info.software));
    let (taken, source) = match info.taken_at {
        Some(t) => (t, info.date_source),
        None => match media::date_from_name(&name) {
            Some(t) => (t, "name"),
            None => (from_timestamp(row.f("mtime")), "mtime"),
        },
    };
    out.extend(fields! {
        "sha1" => sha1, "width" => info.width, "height" => info.height,
        "taken_at" => taken.format(ISO).to_string(), "date_source" => source,
    });
    let (category, conf, reason) = if let Some(img) = &img {
        let sig = heuristics::analyse(img, &name, &info, ctx.settings.blur_sensitivity, &ctx.lang);
        out.extend(fields! {
            "sharpness" => (sig.sharpness * 10.0).round() / 10.0,
            "brightness" => (sig.brightness * 10.0).round() / 10.0,
            "contrast" => (sig.contrast * 10.0).round() / 10.0,
            "dhash" => sig.dhash,
        });
        let mut verdict = (sig.category, sig.confidence, sig.reason);
        if kind == "video" && verdict.0 != "screenshot" {
            // A frame says little about a video's blur; screen recordings are caught by their name. What a frame
            // and the duration do say is "started by mistake": proposed for review, never deleted outright.
            let duration = info.duration;
            verdict = if verdict.0 == "accidental" {
                ("accidental", 0.55, ctx.t("video that opens on a black or covered frame", &[]))
            } else if duration > 0.0 && duration < SHORT_VIDEO_S {
                let s = format!("{duration:.1}");
                ("accidental", 0.55, ctx.t("very short video ({s} s), often started by mistake", &[("s", &s)]))
            } else {
                ("video", 0.6, ctx.t("video clip", &[]))
            };
        }
        std::fs::write(thumbs.join(format!("{id}.jpg")), media::thumbnail_jpeg(img, 360, 82)?)?;
        std::fs::write(thumbs.join(format!("{id}_l.jpg")), media::thumbnail_jpeg(img, 1280, 85)?)?;
        out.insert("thumb".into(), json!(format!("{id}.jpg")));
        verdict
    } else if kind == "video" {
        ("video", 0.6, ctx.t("no preview available (ffmpeg missing)", &[]))
    } else {
        ("photo", 0.6, ctx.t("RAW file, kept as is", &[]))
    };
    out.extend(fields! {"heur_category" => category, "heur_conf" => conf, "heur_reason" => reason});
    Ok(out)
}

const NAS_THUMBS: &[&str] = &["SYNOPHOTO_THUMB_XL.jpg", "SYNOPHOTO_THUMB_L.jpg", "SYNOPHOTO_THUMB_M.jpg"];

/// The preview a Synology NAS already made (`@eaDir/<file>/SYNOPHOTO_THUMB_XL.jpg`), if any.
fn nas_thumbnail(ctx: &Ctx, rel: &str) -> Option<RgbImage> {
    let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
    for thumb in NAS_THUMBS {
        let candidate =
            if dir.is_empty() { format!("@eaDir/{name}/{thumb}") } else { format!("{dir}/@eaDir/{name}/{thumb}") };
        if let Ok(data) = ctx.source.read(&candidate)
            && let Ok(img) = image::load_from_memory(&data)
        {
            return Some(img.into_rgb8());
        }
    }
    None
}

// --- 4. Duplicates --------------------------------------------------------------------------------------------

static COPY_WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)backup|sauvegarde|copy|copie|kopie|\(\d+\)|export|old|ancien").unwrap());

/// Which member of a duplicate group to keep: sharpest and largest, then the original rather than a copy.
fn quality(m: &Row) -> (i64, i64, i64, i64) {
    let pixels = (m.i("width").max(1) * m.i("height").max(1)) as f64;
    (
        (m.f("sharpness") * (pixels + 2.0).ln()).round() as i64,
        m.i("size"),
        -(COPY_WORDS.find_iter(m.s("rel")).count() as i64),
        -(m.s("rel").len() as i64),
    )
}

pub fn parse_iso(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s.get(..19).unwrap_or(s), ISO).ok()
}

/// Exact copies (same bytes) anywhere, and near-identical shots taken within a few minutes.
pub fn find_duplicates(ctx: &Ctx) -> Result<Value> {
    ctx.progress("duplicates", 0, 1, ctx.t("Looking for duplicates…", &[]));
    let (max_distance, window_s) = (6, 900i64);
    let rows = ctx.catalog.query(
        "SELECT id, rel, kind, sha1, dhash, taken_at, sharpness, width, height, size, heur_category, heur_conf \
         FROM items WHERE error IS NULL AND sha1 IS NOT NULL AND companion_of IS NULL \
         AND COALESCE(heur_category, '') != 'junk' ORDER BY taken_at",
        &[],
    )?;
    let mut parent: Vec<usize> = (0..rows.len()).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let union = |p: &mut Vec<usize>, a: usize, b: usize| {
        let (ra, rb) = (find(p, a), find(p, b));
        p[ra] = rb;
    };
    let mut exact: HashMap<&str, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        match exact.get(r.s("sha1")) {
            Some(&j) => union(&mut parent, i, j),
            None => {
                exact.insert(r.s("sha1"), i);
            }
        }
    }
    let images: Vec<(usize, i64)> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.opt_s("dhash").is_some() && r.s("kind") != "video")
        .filter_map(|(i, r)| Some((i, parse_iso(r.s("taken_at"))?.and_utc().timestamp())))
        .collect();
    for (a, &(i, ti)) in images.iter().enumerate() {
        for &(j, tj) in &images[a + 1..] {
            if tj - ti > window_s {
                break;
            }
            if hamming(rows[i].s("dhash"), rows[j].s("dhash")) <= max_distance {
                union(&mut parent, i, j);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..rows.len() {
        let root = find(&mut parent, i);
        groups.entry(root).or_default().push(i);
    }
    let (mut updates, mut dup_count, mut group_count) = (vec![], 0, 0);
    for members in groups.values().filter(|m| m.len() > 1) {
        group_count += 1;
        let gid = members.iter().map(|&i| rows[i].i("id")).min().unwrap_or(0);
        let best = *members.iter().max_by_key(|&&i| quality(&rows[i])).unwrap();
        for &i in members {
            let m = &rows[i];
            let is_best = i == best;
            let mut f = fields! {"dup_group" => gid, "best_in_group" => is_best as i64};
            let already_bad = matches!(m.s("heur_category"), "blurry" | "accidental" | "screenshot" | "junk")
                && m.f("heur_conf") >= 0.85;
            if !is_best && !already_bad {
                let same = m.s("sha1") == rows[best].s("sha1");
                let best_name = rows[best].s("rel").rsplit('/').next().unwrap_or("").to_string();
                let text = if same { "exact copy of {name}" } else { "near-identical to a sharper shot: {name}" };
                f.extend(fields! {
                    "heur_category" => "duplicate",
                    "heur_conf" => if same { 0.99 } else { 0.8 },
                    "heur_reason" => ctx.t(text, &[("name", &best_name)]),
                });
                dup_count += 1;
            }
            updates.push((m.i("id"), f));
        }
    }
    ctx.catalog.update_many(&updates)?;
    ctx.say(ctx.t("Duplicates: {n} extra copies in {g} groups", &[("n", &dup_count), ("g", &group_count)]));
    Ok(json!({"duplicates": dup_count}))
}

// --- 5. Local pre-sorting -------------------------------------------------------------------------------------

/// Photos level 1 may look at: not flagged by the local analysis, no verdict yet, not the RAW of a pair.
#[cfg_attr(not(feature = "siglip"), allow(dead_code))]
fn prefilter_candidates(ctx: &Ctx) -> Result<Vec<Row>> {
    ctx.catalog.query(
        "SELECT id, rel, sha1, heur_category, heur_conf FROM items WHERE error IS NULL AND thumb IS NOT NULL \
         AND sha1 IS NOT NULL AND ai_category IS NULL AND companion_of IS NULL AND kind IN ('image', 'raw') \
         AND (heur_category = 'photo' OR (heur_category = 'screenshot' AND heur_conf < 0.95)) ORDER BY id",
        &[],
    )
}

pub struct HeadState {
    pub head: Option<pf::Head>,
    pub thresholds: std::collections::BTreeMap<String, f64>,
    pub metrics: Value,
}

/// Train the head on this library's Claude verdicts when there are enough of them; else zero-shot.
pub fn refresh_head(ctx: &Ctx, force: bool) -> Result<HeadState> {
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

fn load_large(ctx: &Ctx, id: i64) -> Option<RgbImage> {
    let data = std::fs::read(ctx.thumbs().join(format!("{id}_l.jpg"))).ok()?;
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

// --- 6. Claude ------------------------------------------------------------------------------------------------

fn vision_candidates(ctx: &Ctx) -> Result<Vec<Row>> {
    let mut sql = String::from(
        "SELECT * FROM items WHERE error IS NULL AND thumb IS NOT NULL AND ai_category IS NULL \
         AND NOT (heur_category='duplicate' AND heur_conf>=0.99) AND heur_category != 'junk' AND companion_of IS NULL",
    );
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
    let status = vision::auth_status();
    if !status["ok"].as_bool().unwrap_or(false) && std::env::var_os("PHOTOSIFT_FAKE_CLAUDE").is_none() {
        let reason = ctx.t(status["reason"].as_str().unwrap_or(""), &[]);
        ctx.say(ctx.t("Claude unavailable ({reason}): using local analysis only", &[("reason", &reason)]));
        ctx.catalog.set_meta("vision_error", &json!(reason))?;
        return Ok(json!({"sent": 0, "error": reason}));
    }
    let size = ctx.settings.batch_size.max(1);
    let total = todo.len() as u64;
    let how = if status["subscription"].as_bool().unwrap_or(false) {
        ctx.t("subscription", &[])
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

// --- 7. Organise ----------------------------------------------------------------------------------------------

pub fn period_of(iso: Option<&str>, group_by: &str) -> String {
    let Some(iso) = iso.filter(|s| s.len() >= 10) else { return "unknown".into() };
    match group_by {
        "year" => iso[..4].to_string(),
        "day" => iso[..10].to_string(),
        _ => iso[..7].to_string(),
    }
}

/// Final category from the local signals and Claude's verdict.
pub fn combine(r: &Row) -> (String, f64, String) {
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

pub fn organise(ctx: &Ctx) -> Result<Value> {
    ctx.progress("organise", 0, 1, ctx.t("Sorting by date…", &[]));
    let policy = &ctx.settings.policy;
    let rows = ctx.catalog.query("SELECT * FROM items", &[])?;
    let mut updates = vec![];
    for r in &rows {
        let period = period_of(r.opt_s("taken_at"), &ctx.settings.group_by);
        if r.opt_s("error").is_some() {
            updates.push((r.i("id"), fields! {"period" => period, "category" => "photo", "auto_decision" => "keep"}));
            continue;
        }
        let (category, conf, reason) = combine(r);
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
        "Proposal: keep {keep}, delete {delete}, check {review} (frees {gb} GB)",
        &[
            ("keep", &ctx.n(totals.i("keep") as u64)),
            ("delete", &ctx.n(totals.i("del") as u64)),
            ("review", &ctx.n(totals.i("review") as u64)),
            ("gb", &gb(&ctx.lang, totals.i("delete_bytes"))),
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

// --- 8. Apply -------------------------------------------------------------------------------------------------

fn decision_for<'a>(r: &'a Row, review_as: &'a str) -> &'a str {
    match r.s("decision") {
        "review" => review_as,
        d => d,
    }
}

/// Targeted backup: archive only the files this apply is about to move or delete.
fn backup_changes(ctx: &Ctx, rows: &[Row], reorganise: bool, review_as: &str) -> Result<()> {
    let touched: Vec<Row> =
        rows.iter().filter(|r| decision_for(r, review_as) == "delete" || reorganise).cloned().collect();
    if touched.is_empty() {
        return Ok(());
    }
    ctx.say(ctx.t("Backing up the {n} files about to change", &[("n", &touched.len())]));
    let result = backup::make_backup(
        &ctx.source,
        &entries(&touched),
        Path::new(&ctx.settings.backup_dir),
        "zip",
        &mut |d, t, f| {
            let msg = if f == "verifying" { ctx.t("Verifying the archive…", &[]) } else { f.to_string() };
            ctx.progress("apply", d, t, msg)
        },
        &|| ctx.cancelled(),
    )?;
    ctx.catalog.set_meta("backup", &result)?;
    log_backup(ctx, &result);
    Ok(())
}

fn free_name(source: &Source, rel: &str, taken: &mut BTreeSet<String>) -> String {
    let path = Path::new(rel);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let dir = rel.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
    let mut candidate = rel.to_string();
    let mut n = 1;
    while taken.contains(&candidate) || source.exists(&candidate) {
        candidate = format!("{dir}{stem} ({n}){ext}");
        n += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// Carry out the decisions. `mode`: `trash` moves rejects to `_PhotoSift_Trash/` (undoable), `delete` removes.
/// Items still marked "review" are treated as `review_as` (keep by default: nothing is lost by accident).
pub fn apply(ctx: &Ctx, mode: &str, reorganise: bool, review_as: &str) -> Result<Value> {
    let rows = ctx.catalog.items("error IS NULL AND applied IS NULL", &[], None, 0)?;
    if ctx.settings.backup == "changes" && ctx.catalog.get_meta("backup").is_none_or(|b| b["path"].is_null()) {
        backup_changes(ctx, &rows, reorganise, review_as)?;
    }
    let total = rows.len() as u64;
    let (mut moved, mut deleted, mut organised, mut freed) = (0, 0, 0, 0i64);
    let mut taken = BTreeSet::new();
    for (i, r) in rows.iter().enumerate() {
        ctx.check()?;
        let id = r.i("id");
        let rel = r.s("rel");
        let outcome = (|| -> Result<()> {
            if decision_for(r, review_as) == "delete" {
                if mode == "delete" {
                    ctx.source.remove(rel)?;
                    ctx.catalog.update(id, fields! {"applied" => "deleted"})?;
                    deleted += 1;
                } else {
                    let dest = free_name(&ctx.source, &format!("{TRASH_DIR}/{rel}"), &mut taken);
                    ctx.source.move_to(rel, &dest)?;
                    ctx.catalog.update(id, fields! {"applied" => "trashed", "applied_rel" => dest})?;
                    moved += 1;
                }
                freed += r.i("size");
            } else if reorganise && let Some(t) = r.opt_s("taken_at").filter(|t| t.len() >= 7) {
                let name = rel.rsplit('/').next().unwrap_or(rel);
                let dest = format!("{}/{}-{}/{name}", &t[..4], &t[..4], &t[5..7]);
                if dest != rel {
                    let dest = free_name(&ctx.source, &dest, &mut taken);
                    ctx.source.move_to(rel, &dest)?;
                    ctx.catalog.update(id, fields! {"applied" => "moved", "applied_rel" => dest})?;
                    organised += 1;
                } else {
                    ctx.catalog.update(id, fields! {"applied" => "kept"})?;
                }
            } else {
                ctx.catalog.update(id, fields! {"applied" => "kept"})?;
            }
            Ok(())
        })();
        if let Err(e) = outcome {
            let msg: String = format!("apply: {e:#}").chars().take(300).collect();
            ctx.catalog.update(id, fields! {"error" => msg})?;
        }
        if i % 20 == 0 {
            ctx.progress(
                "apply",
                i as u64,
                total,
                ctx.t("Applying… {done}/{total}", &[("done", &ctx.n(i as u64)), ("total", &ctx.n(total))]),
            );
        }
    }
    ctx.progress("apply", total, total, ctx.t("Done", &[]));
    if let Some(lib) = &ctx.library {
        let kept: Vec<Row> =
            rows.iter().filter(|r| r.s("decision") == "keep" && r.s("auto_decision") != "keep").cloned().collect();
        lib.remember_kept(&kept)?;
    }
    let dirs: BTreeSet<String> =
        rows.iter().filter_map(|r| r.s("rel").rsplit_once('/').map(|(d, _)| d.to_string())).collect();
    ctx.source.prune_empty(&dirs);
    let result =
        json!({"trashed": moved, "deleted": deleted, "reorganised": organised, "freed_bytes": freed, "mode": mode});
    ctx.catalog.set_meta("applied", &result)?;
    ctx.say(ctx.t(
        "Applied: {moved} moved to {trash}, {deleted} deleted, {filed} filed by date, {gb} GB freed",
        &[
            ("moved", &moved),
            ("trash", &TRASH_DIR),
            ("deleted", &deleted),
            ("filed", &organised),
            ("gb", &gb(&ctx.lang, freed)),
        ],
    ));
    Ok(result)
}

/// Put trashed and re-filed files back where they were. Permanently deleted files need the backup.
pub fn undo(ctx: &Ctx) -> Result<Value> {
    let rows = ctx.catalog.query("SELECT * FROM items WHERE applied IN ('trashed', 'moved') ORDER BY id DESC", &[])?;
    let (mut restored, mut failed) = (0, 0);
    for r in &rows {
        match ctx.source.move_to(r.s("applied_rel"), r.s("rel")) {
            Ok(()) => {
                ctx.catalog.update(r.i("id"), fields! {"applied" => Value::Null, "applied_rel" => Value::Null})?;
                restored += 1;
            }
            Err(_) => failed += 1,
        }
    }
    ctx.catalog.execute("UPDATE items SET applied=NULL WHERE applied='kept'", &[])?;
    let dirs: BTreeSet<String> =
        rows.iter().filter_map(|r| r.s("applied_rel").rsplit_once('/').map(|(d, _)| d.to_string())).collect();
    ctx.source.prune_empty(&dirs);
    ctx.catalog.set_meta("applied", &Value::Null)?;
    ctx.say(ctx.t(
        "Undo: {restored} files restored, {failed} could not be moved back",
        &[("restored", &restored), ("failed", &failed)],
    ));
    Ok(json!({"restored": restored, "failed": failed}))
}

pub fn system_tools() -> Value {
    json!({"ffmpeg": tools::ffmpeg_available(), "heif": media::heif_supported()})
}
