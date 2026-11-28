//! Step 8: carry out the decisions (trash or delete, optional re-filing), and undo.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

use crate::backup;
use crate::db::{Row, RowExt};
use crate::fields;
use crate::sources::{self, Entry, Source, TRASH_DIR};
use crate::xmp;

use super::Ctx;
use super::inventory::{entries, log_backup};

fn decision_for<'a>(r: &'a Row, review_as: &'a str) -> &'a str {
    match r.s("decision") {
        "review" => review_as,
        d => d,
    }
}

/// The XMP sidecar goes wherever its photo goes (moved, or removed with it), so the editor keeps its settings.
/// Best effort: the photo itself has already moved.
fn carry_sidecar(source: &Source, rel: &str, dest: Option<&str>) {
    let Some(side) = xmp::sidecar(source, rel) else { return };
    let _ = match dest {
        Some(dest) => source.move_to(&side, &xmp::sidecar_dest(rel, &side, dest)),
        None => source.remove(&side),
    };
}

fn sidecar_entries(source: &Source, rows: &[Row]) -> Vec<Entry> {
    rows.iter()
        .filter_map(|r| xmp::sidecar(source, r.s("rel")))
        .filter_map(|rel| {
            let meta = std::fs::metadata(source.path(&rel).ok()?).ok()?;
            Some(Entry { size: meta.len(), mtime: sources::mtime(&meta), rel })
        })
        .collect()
}

/// Targeted backup: archive only the files this apply is about to move or delete.
fn backup_changes(ctx: &Ctx, rows: &[Row], reorganise: bool, review_as: &str) -> Result<()> {
    let touched: Vec<Row> =
        rows.iter().filter(|r| decision_for(r, review_as) == "delete" || reorganise).cloned().collect();
    if touched.is_empty() {
        return Ok(());
    }
    ctx.say(ctx.t("Backing up the {n} files about to change", &[("n", &touched.len())]));
    let mut files = entries(&touched);
    files.extend(sidecar_entries(&ctx.source, &touched));
    let result = backup::make_backup(
        &ctx.source,
        &files,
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
                    carry_sidecar(&ctx.source, rel, None);
                    ctx.catalog.update(id, fields! {"applied" => "deleted"})?;
                    deleted += 1;
                } else {
                    let dest = free_name(&ctx.source, &format!("{TRASH_DIR}/{rel}"), &mut taken);
                    ctx.source.move_to(rel, &dest)?;
                    carry_sidecar(&ctx.source, rel, Some(&dest));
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
                    carry_sidecar(&ctx.source, rel, Some(&dest));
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
        "Applied: {moved} moved to {trash}, {deleted} deleted, {filed} filed by date, {size} freed",
        &[
            ("moved", &moved),
            ("trash", &TRASH_DIR),
            ("deleted", &deleted),
            ("filed", &organised),
            ("size", &ctx.size(freed)),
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
                carry_sidecar(&ctx.source, r.s("applied_rel"), Some(r.s("rel")));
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
