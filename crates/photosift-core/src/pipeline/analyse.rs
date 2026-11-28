//! Step 3: dates, previews and local signals for every photo and video, on every core.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use anyhow::Result;
use image::RgbImage;
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::catalog::Fields;
use crate::db::{Row, RowExt};
use crate::fields;
use crate::heuristics::{self};
use crate::library::hex_sha1;
use crate::media::{self, from_timestamp};
use crate::raw;
use crate::xmp;

use super::{Ctx, ISO, thumb_file};

const SHORT_VIDEO_S: f64 = 1.5;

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
                cached.extend(editor_facts(ctx, row));
                return Some((id, cached));
            }
        }
        let mut out = analyse_one(ctx, row).unwrap_or_else(|e| {
            let msg: String = format!("{e:#}").chars().take(300).collect();
            fields! {"analysed" => 1, "error" => msg, "category" => "photo", "auto_decision" => "keep"}
        });
        out.extend(editor_facts(ctx, row));
        Some((id, out))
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

/// Rating, label and edits from the photo's XMP (sidecar or embedded). Read on every run, never from the library's
/// memory: the user may have rated or edited the photo since.
fn editor_facts(ctx: &Ctx, row: &Row) -> Fields {
    let f = xmp::read(&ctx.source, row.s("rel"), row.s("kind"));
    if f.is_empty() {
        return Fields::new();
    }
    fields! {"xmp_rating" => f.rating, "xmp_label" => f.label, "xmp_edited" => f.edited as i64, "xmp_tool" => f.tool}
}

fn analyse_one(ctx: &Ctx, row: &Row) -> Result<Fields> {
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
        std::fs::write(thumb_file(&ctx.dir, id, false), media::thumbnail_jpeg(img, 360, 82)?)?;
        std::fs::write(thumb_file(&ctx.dir, id, true), media::thumbnail_jpeg(img, 1280, 85)?)?;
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
