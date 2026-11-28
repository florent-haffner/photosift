//! Per-job SQLite catalog of every media file, its signals, Claude's verdict and the user's decision.
//! It also records the step the job reached, so a cleanup resumes where it stopped.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Result, bail};
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use crate::db::{self, Row, RowExt, marks};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS items (
    id INTEGER PRIMARY KEY,
    rel TEXT UNIQUE NOT NULL,
    kind TEXT NOT NULL,
    size INTEGER, mtime REAL, sha1 TEXT,
    width INTEGER, height INTEGER, duration REAL,
    taken_at TEXT, date_source TEXT, period TEXT,
    camera TEXT, software TEXT,
    sharpness REAL, brightness REAL, contrast REAL, dhash TEXT,
    heur_category TEXT, heur_conf REAL, heur_reason TEXT,
    ai_category TEXT, ai_conf REAL, ai_reason TEXT, ai_caption TEXT,
    category TEXT, auto_decision TEXT, user_decision TEXT,
    dup_group INTEGER, best_in_group INTEGER DEFAULT 0,
    thumb TEXT, analysed INTEGER DEFAULT 0, error TEXT,
    applied TEXT, applied_rel TEXT,
    companion_of INTEGER,
    verdict_source TEXT, local_category TEXT, local_conf REAL,
    xmp_rating INTEGER, xmp_label TEXT, xmp_edited INTEGER, xmp_tool TEXT
);
CREATE INDEX IF NOT EXISTS items_period ON items(period);
CREATE INDEX IF NOT EXISTS items_companion ON items(companion_of);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS files (rel TEXT PRIMARY KEY, size INTEGER, mtime REAL);
"#;

const COLUMNS: &[&str] = &[
    "id",
    "rel",
    "kind",
    "size",
    "mtime",
    "sha1",
    "width",
    "height",
    "duration",
    "taken_at",
    "date_source",
    "period",
    "camera",
    "software",
    "sharpness",
    "brightness",
    "contrast",
    "dhash",
    "heur_category",
    "heur_conf",
    "heur_reason",
    "ai_category",
    "ai_conf",
    "ai_reason",
    "ai_caption",
    "category",
    "auto_decision",
    "user_decision",
    "dup_group",
    "best_in_group",
    "thumb",
    "analysed",
    "error",
    "applied",
    "applied_rel",
    "companion_of",
    "verdict_source",
    "local_category",
    "local_conf",
    "xmp_rating",
    "xmp_label",
    "xmp_edited",
    "xmp_tool",
];

pub(crate) const DECISION_SQL: &str = "COALESCE(user_decision, auto_decision, 'review')";

/// Catalogs written by an earlier version lack the newer columns: add them, empty (a resumed job keeps working).
fn add_missing_columns(db: &Connection) -> Result<()> {
    let have: Vec<String> = db
        .prepare("SELECT name FROM pragma_table_info('items')")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let types = SCHEMA.split_once("CREATE TABLE IF NOT EXISTS items (").map(|(_, s)| s).unwrap_or("");
    for col in COLUMNS.iter().filter(|c| !have.iter().any(|h| h == *c)) {
        // the column's declared type, read back from SCHEMA
        let ty = types
            .split([',', '\n'])
            .map(str::trim)
            .find_map(|d| d.strip_prefix(col).filter(|r| r.starts_with(' ')).map(str::trim))
            .unwrap_or("TEXT");
        db.execute_batch(&format!("ALTER TABLE items ADD COLUMN {col} {ty}"))?;
    }
    Ok(())
}

pub struct Catalog {
    db: Mutex<Connection>,
}

pub type Fields = Map<String, Value>;

/// `fields!{"a" => 1, "b" => "x"}` builds a JSON object of column values.
#[macro_export]
macro_rules! fields {
    ($($k:expr => $v:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut m = serde_json::Map::new();
        $( m.insert($k.to_string(), serde_json::json!($v)); )*
        m
    }};
}

impl Catalog {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(SCHEMA)?;
        add_missing_columns(&db)?;
        Ok(Self { db: Mutex::new(db) })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn query(&self, sql: &str, params: &[Value]) -> Result<Vec<Row>> {
        Ok(db::query(&self.conn(), sql, params)?)
    }

    pub fn execute(&self, sql: &str, params: &[Value]) -> Result<usize> {
        Ok(db::execute(&self.conn(), sql, params)?)
    }

    fn scalar(&self, sql: &str, params: &[Value]) -> Result<Value> {
        Ok(self
            .query(sql, params)?
            .into_iter()
            .next()
            .and_then(|r| r.into_iter().next())
            .map(|(_, v)| v)
            .unwrap_or(Value::Null))
    }

    pub fn count(&self, sql: &str, params: &[Value]) -> Result<i64> {
        Ok(self.scalar(sql, params)?.as_i64().unwrap_or(0))
    }

    /// Run `f` inside one transaction.
    pub fn tx<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // --- files and items -----------------------------------------------------------------------------------

    pub fn add_files(&self, batch: &[(String, u64, f64)]) -> Result<()> {
        self.tx(|db| {
            let mut stmt = db.prepare_cached("INSERT OR REPLACE INTO files(rel, size, mtime) VALUES (?,?,?)")?;
            for (rel, size, mtime) in batch {
                stmt.execute(rusqlite::params![rel, *size as i64, mtime])?;
            }
            Ok(())
        })
    }

    pub fn add_entries(&self, rows: &[(String, &str, i64, f64)]) -> Result<()> {
        self.tx(|db| {
            let mut stmt = db.prepare_cached("INSERT OR IGNORE INTO items(rel, kind, size, mtime) VALUES (?,?,?,?)")?;
            for (rel, kind, size, mtime) in rows {
                stmt.execute(rusqlite::params![rel, kind, size, mtime])?;
            }
            Ok(())
        })
    }

    fn update_on(db: &Connection, id: i64, fields: &Fields) -> Result<()> {
        if fields.is_empty() {
            return Ok(());
        }
        if let Some(bad) = fields.keys().find(|k| !COLUMNS.contains(&k.as_str())) {
            bail!("Unknown column: {bad}");
        }
        let sets: Vec<String> = fields.keys().map(|k| format!("{k}=?")).collect();
        let mut params: Vec<Value> = fields.values().cloned().collect();
        params.push(json!(id));
        db::execute(db, &format!("UPDATE items SET {} WHERE id=?", sets.join(", ")), &params)?;
        Ok(())
    }

    pub fn update(&self, id: i64, fields: Fields) -> Result<()> {
        Self::update_on(&self.conn(), id, &fields)
    }

    pub fn update_many(&self, updates: &[(i64, Fields)]) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        self.tx(|db| {
            for (id, fields) in updates {
                Self::update_on(db, *id, fields)?;
            }
            Ok(())
        })
    }

    pub fn item(&self, id: i64) -> Result<Option<Row>> {
        Ok(self
            .query(&format!("SELECT *, {DECISION_SQL} AS decision FROM items WHERE id=?"), &[json!(id)])?
            .into_iter()
            .next())
    }

    pub fn items(&self, filter: &str, params: &[Value], limit: Option<usize>, offset: usize) -> Result<Vec<Row>> {
        let page = limit.map(|l| format!(" LIMIT {l} OFFSET {offset}")).unwrap_or_default();
        self.query(
            &format!("SELECT *, {DECISION_SQL} AS decision FROM items WHERE {filter} ORDER BY taken_at, rel{page}"),
            params,
        )
    }

    /// Set the user's decision on items. A RAW and its JPEG are one photo; a Live Photo's video goes with a
    /// deleted still, and a kept still keeps it only if the policy says so.
    pub fn set_user_decision(&self, ids: &[i64], decision: Option<&str>) -> Result<usize> {
        if !matches!(decision, None | Some("keep" | "delete" | "review")) {
            bail!("Unknown decision: {decision:?}");
        }
        if ids.is_empty() {
            return Ok(0);
        }
        let live_policy = self.get_meta("live_policy").and_then(|v| v.as_str().map(str::to_string));
        let q = marks(ids.len());
        let idv: Vec<Value> = ids.iter().map(|i| json!(i)).collect();
        self.tx(|db| {
            let mut params = vec![json!(decision)];
            for _ in 0..3 {
                params.extend(idv.iter().cloned());
            }
            let mut changed = db::execute(
                db,
                &format!(
                    "UPDATE items SET user_decision=? WHERE id IN ({q}) OR (kind='raw' AND companion_of IN ({q})) \
                     OR id IN (SELECT companion_of FROM items WHERE kind='raw' AND id IN ({q}))"
                ),
                &params,
            )?;
            let live = match decision {
                Some("keep") => Some(live_policy.unwrap_or_else(|| "keep".into())),
                other => other.map(str::to_string),
            };
            let mut params = vec![json!(live)];
            params.extend(idv.iter().cloned());
            params.extend(idv.iter().cloned());
            changed += db::execute(
                db,
                &format!(
                    "UPDATE items SET user_decision=? WHERE kind='video' AND companion_of IN ({q}) AND id NOT IN ({q})"
                ),
                &params,
            )?;
            Ok(changed)
        })
    }

    // --- meta ----------------------------------------------------------------------------------------------

    pub fn set_meta(&self, key: &str, value: &Value) -> Result<()> {
        self.execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?, ?)", &[json!(key), json!(value.to_string())])?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Option<Value> {
        let raw = self.scalar("SELECT value FROM meta WHERE key=?", &[json!(key)]).ok()?;
        raw.as_str().and_then(|s| serde_json::from_str(s).ok()).filter(|v: &Value| !v.is_null())
    }

    // --- summaries -----------------------------------------------------------------------------------------

    pub fn periods(&self) -> Result<Vec<Row>> {
        self.query(
            &format!(
                "SELECT COALESCE(period, 'unknown') AS period, COUNT(*) AS total,
                        SUM({DECISION_SQL}='keep') AS keep, SUM({DECISION_SQL}='delete') AS del,
                        SUM({DECISION_SQL}='review') AS review,
                        SUM(CASE WHEN {DECISION_SQL}='delete' THEN size ELSE 0 END) AS delete_bytes
                 FROM items WHERE error IS NULL GROUP BY 1 ORDER BY 1 DESC"
            ),
            &[],
        )
    }

    pub fn totals(&self) -> Result<Row> {
        let mut row = self
            .query(
                &format!(
                    "SELECT COUNT(*) AS total, COALESCE(SUM(size), 0) AS bytes,
                            COALESCE(SUM({DECISION_SQL}='keep'), 0) AS keep,
                            COALESCE(SUM({DECISION_SQL}='delete'), 0) AS del,
                            COALESCE(SUM({DECISION_SQL}='review'), 0) AS review,
                            COALESCE(SUM(CASE WHEN {DECISION_SQL}='delete' THEN size ELSE 0 END), 0) AS delete_bytes,
                            COALESCE(SUM(error IS NOT NULL), 0) AS errors
                     FROM items"
                ),
                &[],
            )?
            .remove(0);
        let cats: Map<String, Value> = self
            .query(
                "SELECT COALESCE(category, 'pending') AS category, COUNT(*) AS n FROM items WHERE error IS NULL GROUP BY 1",
                &[],
            )?
            .into_iter()
            .map(|r| (r.s("category").to_string(), json!(r.i("n"))))
            .collect();
        row.insert("categories".into(), Value::Object(cats));
        Ok(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_follow_raw_pairs_and_live_photos() {
        let dir = tempfile::tempdir().unwrap();
        let cat = Catalog::open(&dir.path().join("c.sqlite")).unwrap();
        cat.add_entries(&[
            ("a.jpg".into(), "image", 1, 0.0),
            ("a.cr3".into(), "raw", 1, 0.0),
            ("b.heic".into(), "image", 1, 0.0),
            ("b.mov".into(), "video", 1, 0.0),
        ])
        .unwrap();
        cat.execute("UPDATE items SET companion_of=1 WHERE rel='a.cr3'", &[]).unwrap();
        cat.execute("UPDATE items SET companion_of=3 WHERE rel='b.mov'", &[]).unwrap();
        cat.set_meta("live_policy", &json!("delete")).unwrap();
        cat.set_user_decision(&[2], Some("delete")).unwrap();
        assert_eq!(cat.item(1).unwrap().unwrap().s("decision"), "delete", "the JPEG follows its RAW");
        cat.set_user_decision(&[3], Some("keep")).unwrap();
        assert_eq!(cat.item(4).unwrap().unwrap().s("decision"), "delete", "live policy: stills only");
        cat.set_user_decision(&[3], Some("delete")).unwrap();
        assert_eq!(cat.item(4).unwrap().unwrap().s("decision"), "delete");
        cat.set_user_decision(&[3], None).unwrap();
        assert_eq!(cat.item(4).unwrap().unwrap().s("decision"), "review");
        assert!(cat.set_user_decision(&[1], Some("maybe")).is_err());
        let totals = cat.totals().unwrap();
        assert_eq!(totals.i("total"), 4);
    }
}
