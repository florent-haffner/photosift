//! Step 1: list the files, then back them up (zip, 7z, targeted at apply time, or none).

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Value, json};

use crate::backup;
use crate::db::{Row, RowExt};
use crate::sources::Entry;

use super::Ctx;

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
        "Found {n} files ({size}) in {src}",
        &[("n", &ctx.n(count)), ("size", &ctx.size(total as i64)), ("src", &ctx.source.label)],
    ));
    Ok(inv)
}

pub(super) fn entries(rows: &[Row]) -> Vec<Entry> {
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

pub(super) fn log_backup(ctx: &Ctx, r: &Value) {
    ctx.say(ctx.t(
        "Backup written and verified: {path} ({size}, {s} s)",
        &[
            ("path", &r["path"].as_str().unwrap_or("")),
            ("size", &ctx.size(r["bytes"].as_i64().unwrap_or(0))),
            ("s", &r["seconds"]),
        ],
    ));
}
