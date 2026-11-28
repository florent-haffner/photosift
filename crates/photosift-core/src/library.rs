//! What PhotoSift remembers about a photo library between cleanups.
//!
//! A big library is not sorted once: it is maintained. Each new cleanup of the same location reuses what earlier
//! ones learnt, so only new photos cost time and Claude requests:
//! - local analysis, keyed by file name + size + modification time (survives the Year/Month re-filing), with its
//!   thumbnails;
//! - Claude's verdict, keyed by content hash, so it survives moves and renames;
//! - photos the user chose to keep against the suggestion, so they are not proposed again;
//! - image embeddings for the local pre-sorting, and the head learnt on Claude's verdicts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Result;
use rusqlite::Connection;
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};

use crate::config::data_dir;
use crate::db::{self, Row, RowExt, marks};

pub const ANALYSIS_FIELDS: &[&str] = &[
    "sha1",
    "width",
    "height",
    "duration",
    "taken_at",
    "date_source",
    "camera",
    "software",
    "sharpness",
    "brightness",
    "contrast",
    "dhash",
    "heur_category",
    "heur_conf",
    "heur_reason",
    "thumb",
];
pub const AI_FIELDS: &[&str] = &["ai_category", "ai_conf", "ai_reason", "ai_caption", "verdict_source"];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS analysis (key TEXT PRIMARY KEY, sha1 TEXT, fields TEXT, lang TEXT);
CREATE TABLE IF NOT EXISTS verdicts (sha1 TEXT PRIMARY KEY, fields TEXT, lang TEXT);
CREATE TABLE IF NOT EXISTS kept (sha1 TEXT PRIMARY KEY, rel TEXT, at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS embeddings (sha1 TEXT, model TEXT, vec BLOB, PRIMARY KEY (sha1, model));
";

pub fn hex_sha1(data: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(data);
    format!("{:x}", h.finalize())
}

pub fn library_key(label: &str) -> String {
    hex_sha1(label.trim_end_matches(['/', '\\']).as_bytes())[..16].to_string()
}

pub fn file_key(rel: &str, size: i64, mtime: f64) -> String {
    let name = Path::new(rel).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    format!("{name}|{size}|{}", mtime as i64)
}

pub struct Library {
    pub dir: PathBuf,
    db: Mutex<Connection>,
}

impl Library {
    pub fn open(label: &str, root: Option<&Path>) -> Result<Self> {
        let dir = root.map(Path::to_path_buf).unwrap_or_else(data_dir).join("libraries").join(library_key(label));
        std::fs::create_dir_all(dir.join("thumbs"))?;
        let db = Connection::open(dir.join("library.sqlite"))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.execute_batch(SCHEMA)?;
        db::execute(
            &db,
            "INSERT OR REPLACE INTO meta(key, value) VALUES ('label', ?)",
            &[json!(json!(label).to_string())],
        )?;
        Ok(Self { dir, db: Mutex::new(db) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn in_chunks<T>(keys: &[String], mut f: impl FnMut(&[Value]) -> Result<Vec<T>>) -> Result<Vec<T>> {
        let mut out = vec![];
        for chunk in keys.chunks(500) {
            let params: Vec<Value> = chunk.iter().map(|s| json!(s)).collect();
            out.extend(f(&params)?);
        }
        Ok(out)
    }

    // --- analysis ------------------------------------------------------------------------------------------

    pub fn analysis(&self, rel: &str, size: i64, mtime: f64, lang: &str) -> Option<Map<String, Value>> {
        let rows = db::query(
            &self.conn(),
            "SELECT fields, lang FROM analysis WHERE key=?",
            &[json!(file_key(rel, size, mtime))],
        )
        .ok()?;
        let row = rows.into_iter().next()?;
        if row.s("lang") != lang {
            return None;
        }
        serde_json::from_str(row.s("fields")).ok()
    }

    /// Remember analysed items and link their thumbnails into the library.
    pub fn store_analysis(&self, rows: &[Row], lang: &str, thumbs: &Path) -> Result<usize> {
        let mut stored = 0;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for r in rows {
            if r.opt_s("sha1").is_none() || r.opt_s("error").is_some() {
                continue;
            }
            let fields: Map<String, Value> =
                ANALYSIS_FIELDS.iter().map(|k| (k.to_string(), r.get(*k).cloned().unwrap_or(Value::Null))).collect();
            if r.opt_s("thumb").is_some() {
                for suffix in ["", "_l"] {
                    let src = thumbs.join(format!("{}{suffix}.jpg", r.i("id")));
                    let dst = self.dir.join("thumbs").join(format!("{}{suffix}.jpg", r.s("sha1")));
                    if src.exists() && !dst.exists() {
                        link_or_copy(&src, &dst);
                    }
                }
            }
            db::execute(
                &tx,
                "INSERT OR REPLACE INTO analysis(key, sha1, fields, lang) VALUES (?,?,?,?)",
                &[
                    json!(file_key(r.s("rel"), r.i("size"), r.f("mtime"))),
                    json!(r.s("sha1")),
                    json!(Value::Object(fields).to_string()),
                    json!(lang),
                ],
            )?;
            stored += 1;
        }
        tx.commit()?;
        Ok(stored)
    }

    pub fn restore_thumbs(&self, sha1: &str, item_id: i64, thumbs: &Path) -> bool {
        let mut ok = false;
        for suffix in ["", "_l"] {
            let src = self.dir.join("thumbs").join(format!("{sha1}{suffix}.jpg"));
            if src.exists() {
                link_or_copy(&src, &thumbs.join(format!("{item_id}{suffix}.jpg")));
                ok = true;
            }
        }
        ok
    }

    // --- Claude's verdicts ---------------------------------------------------------------------------------

    pub fn verdicts(&self, sha1s: &[String], lang: &str) -> Result<HashMap<String, Map<String, Value>>> {
        let conn = self.conn();
        let rows = Self::in_chunks(sha1s, |p| {
            Ok(db::query(
                &conn,
                &format!("SELECT sha1, fields, lang FROM verdicts WHERE sha1 IN ({})", marks(p.len())),
                p,
            )?)
        })?;
        Ok(rows
            .into_iter()
            .filter(|r| r.s("lang") == lang)
            .filter_map(|r| Some((r.s("sha1").to_string(), serde_json::from_str(r.s("fields")).ok()?)))
            .collect())
    }

    pub fn store_verdicts(&self, rows: &[Row], lang: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for r in rows {
            if let (Some(sha1), Some(_)) = (r.opt_s("sha1"), r.opt_s("ai_category")) {
                let fields: Map<String, Value> =
                    AI_FIELDS.iter().map(|k| (k.to_string(), r.get(*k).cloned().unwrap_or(Value::Null))).collect();
                db::execute(
                    &tx,
                    "INSERT OR REPLACE INTO verdicts(sha1, fields, lang) VALUES (?,?,?)",
                    &[json!(sha1), json!(Value::Object(fields).to_string()), json!(lang)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    // --- the user's own choices ----------------------------------------------------------------------------

    pub fn remember_kept(&self, rows: &[Row]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for r in rows {
            if let Some(sha1) = r.opt_s("sha1") {
                db::execute(
                    &tx,
                    "INSERT OR REPLACE INTO kept(sha1, rel) VALUES (?,?)",
                    &[json!(sha1), json!(r.s("rel"))],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn kept(&self, sha1s: &[String]) -> Result<HashSet<String>> {
        let conn = self.conn();
        let rows = Self::in_chunks(sha1s, |p| {
            Ok(db::query(&conn, &format!("SELECT sha1 FROM kept WHERE sha1 IN ({})", marks(p.len())), p)?)
        })?;
        Ok(rows.into_iter().map(|r| r.s("sha1").to_string()).collect())
    }

    // --- embeddings and the learnt pre-sorting head --------------------------------------------------------

    pub fn embeddings(&self, sha1s: &[String], model: &str) -> Result<HashMap<String, Vec<f32>>> {
        let conn = self.conn();
        let mut out = HashMap::new();
        for chunk in sha1s.chunks(500) {
            let sql = format!("SELECT sha1, vec FROM embeddings WHERE model=? AND sha1 IN ({})", marks(chunk.len()));
            let mut stmt = conn.prepare_cached(&sql)?;
            let params = std::iter::once(model.to_string()).chain(chunk.iter().cloned());
            let rows = stmt.query_map(rusqlite::params_from_iter(params), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
            })?;
            for row in rows {
                let (sha1, blob) = row?;
                out.insert(
                    sha1,
                    blob.as_chunks::<2>().0.iter().map(|b| half::f16::from_le_bytes(*b).to_f32()).collect(),
                );
            }
        }
        Ok(out)
    }

    pub fn store_embeddings(&self, vectors: &HashMap<String, Vec<f32>>, model: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached("INSERT OR REPLACE INTO embeddings(sha1, model, vec) VALUES (?,?,?)")?;
            for (sha1, v) in vectors {
                let blob: Vec<u8> = v.iter().flat_map(|x| half::f16::from_f32(*x).to_le_bytes()).collect();
                stmt.execute(rusqlite::params![sha1, model, blob])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// (sha1, category) of Claude's own verdicts that have an embedding. Local verdicts are never used.
    pub fn training_set(&self, model: &str) -> Result<(Vec<String>, Vec<String>)> {
        let rows = db::query(
            &self.conn(),
            "SELECT v.sha1, v.fields FROM verdicts v JOIN embeddings e ON e.sha1 = v.sha1 AND e.model = ? ORDER BY v.sha1",
            &[json!(model)],
        )?;
        let (mut sha1s, mut cats) = (vec![], vec![]);
        for r in rows {
            let Ok(data) = serde_json::from_str::<Row>(r.s("fields")) else { continue };
            let source = data.opt_s("verdict_source");
            if matches!(source, None | Some("claude"))
                && let Some(cat) = data.opt_s("ai_category")
            {
                sha1s.push(r.s("sha1").to_string());
                cats.push(cat.to_string());
            }
        }
        Ok((sha1s, cats))
    }

    pub fn get_meta(&self, key: &str) -> Option<Value> {
        let rows = db::query(&self.conn(), "SELECT value FROM meta WHERE key=?", &[json!(key)]).ok()?;
        rows.first().and_then(|r| serde_json::from_str(r.s("value")).ok()).filter(|v: &Value| !v.is_null())
    }

    pub fn set_meta(&self, key: &str, value: &Value) -> Result<()> {
        db::execute(
            &self.conn(),
            "INSERT OR REPLACE INTO meta(key, value) VALUES (?, ?)",
            &[json!(key), json!(value.to_string())],
        )?;
        Ok(())
    }

    pub fn stats(&self) -> Value {
        let conn = self.conn();
        let n = |t: &str| conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        json!({"analysed": n("analysis"), "verdicts": n("verdicts"), "kept": n("kept"), "embeddings": n("embeddings")})
    }
}

fn link_or_copy(src: &Path, dst: &Path) {
    let _ = std::fs::remove_file(dst);
    if std::fs::hard_link(src, dst).is_err() {
        let _ = std::fs::copy(src, dst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn training_set_ignores_local_verdicts() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open("/photos", Some(dir.path())).unwrap();
        let row = |sha: &str, src: Value| -> Row {
            serde_json::from_value(json!({"sha1": sha, "ai_category": "photo", "verdict_source": src})).unwrap()
        };
        lib.store_verdicts(&[row("a", json!("claude")), row("b", json!("local")), row("c", Value::Null)], "fr")
            .unwrap();
        let vecs: HashMap<String, Vec<f32>> = ["a", "b", "c"].iter().map(|s| (s.to_string(), vec![0.5; 4])).collect();
        lib.store_embeddings(&vecs, "m").unwrap();
        let (sha1s, _) = lib.training_set("m").unwrap();
        assert_eq!(sha1s, ["a", "c"]);
        assert_eq!(lib.embeddings(&["a".into()], "m").unwrap()["a"], vec![0.5; 4]);
    }
}
