//! The local API the web interface talks to, independent of the HTTP server that carries it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use include_dir::{Dir, include_dir};
use serde_json::{Value, json};

use crate::config::{CATEGORIES, JobSettings, default_backup_dir, default_policy, home};
use crate::db::{RowExt, marks};
use crate::jobs::JobManager;
use crate::{pipeline, prefilter, sources, vision};

pub static WEB: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../web");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub enum Body {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub body: Body,
    pub cache: bool,
}

impl Response {
    pub fn json(status: u16, v: &Value) -> Self {
        Self {
            status,
            content_type: "application/json".into(),
            body: Body::Bytes(v.to_string().into_bytes()),
            cache: false,
        }
    }
    pub fn ok(v: Value) -> Self {
        Self::json(200, &v)
    }
    pub fn error(status: u16, msg: impl std::fmt::Display) -> Self {
        Self::json(status, &json!({"detail": msg.to_string()}))
    }
    fn file(path: PathBuf, content_type: &str) -> Self {
        Self { status: 200, content_type: content_type.into(), body: Body::File(path), cache: true }
    }
}

pub fn content_type(path: &str) -> &'static str {
    match crate::media::ext_of(path).as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "heic" | "heif" => "image/heic",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "json" => "application/json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[derive(Default)]
struct Download {
    running: bool,
    done: u64,
    total: u64,
    error: Option<String>,
}

pub struct Api {
    pub jobs: Arc<JobManager>,
    download: Arc<Mutex<Download>>,
}

const ITEM_FIELDS: &[&str] = &[
    "id",
    "rel",
    "kind",
    "size",
    "width",
    "height",
    "duration",
    "taken_at",
    "date_source",
    "period",
    "camera",
    "sharpness",
    "category",
    "decision",
    "auto_decision",
    "user_decision",
    "heur_reason",
    "ai_category",
    "ai_conf",
    "ai_reason",
    "ai_caption",
    "dup_group",
    "best_in_group",
    "thumb",
    "error",
    "applied",
    "companion_of",
    "verdict_source",
    "local_category",
    "local_conf",
];

impl Api {
    pub fn new(jobs: Arc<JobManager>) -> Self {
        Self { jobs, download: Default::default() }
    }

    pub fn handle(&self, req: &Request) -> Response {
        match self.route(req) {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("{e:#}");
                let status = if msg.starts_with("No such job") { 404 } else { 400 };
                Response::error(status, msg)
            }
        }
    }

    fn body(req: &Request) -> Value {
        serde_json::from_slice(&req.body).unwrap_or(json!({}))
    }

    fn route(&self, req: &Request) -> Result<Response> {
        let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
        let m = req.method.as_str();
        Ok(match (m, parts.as_slice()) {
            ("GET", [""]) | ("GET", ["index.html"]) => self.asset("index.html"),
            ("GET", ["assets", rest @ ..]) => self.asset(&rest.join("/")),
            ("GET", ["api", "system"]) => Response::ok(self.system()),
            ("GET", ["api", "places"]) => Response::ok(json!(sources::places())),
            ("GET", ["api", "browse"]) => {
                match sources::list_dir(req.query.get("path").map(String::as_str).unwrap_or("")) {
                    Ok(v) => Response::ok(v),
                    Err(e) => Response::error(404, e),
                }
            }
            ("POST", ["api", "mount"]) => {
                let b = Self::body(req);
                Response::ok(sources::mount_share(b["host"].as_str().unwrap_or(""), b["share"].as_str().unwrap_or(""))?)
            }
            ("GET", ["api", "models", "siglip"]) => Response::ok(self.model_status()),
            ("POST", ["api", "models", "siglip"]) => Response::ok(self.start_download()),
            ("GET", ["api", "jobs"]) => {
                Response::ok(json!(self.jobs.list().iter().map(|j| self.jobs.brief(j)).collect::<Vec<_>>()))
            }
            ("POST", ["api", "jobs"]) => {
                let b = Self::body(req);
                let settings = JobSettings::from_json(&b["settings"])?;
                let job = self.jobs.create(settings, b["lang"].as_str().unwrap_or("en"))?;
                Response::ok(json!({"id": job.id}))
            }
            ("GET", ["api", "jobs", id]) => Response::ok(self.jobs.summary(&self.jobs.get(id)?)),
            ("DELETE", ["api", "jobs", id]) => {
                self.jobs.delete(id)?;
                Response::ok(json!({"ok": true}))
            }
            ("POST", ["api", "jobs", id, action]) => self.action(id, action, req)?,
            ("POST", ["api", "jobs", id, "open", item]) => {
                let path = self.original_path(id, item.parse()?)?;
                open_path(&path)?;
                Response::ok(json!({"ok": true}))
            }
            ("GET", ["api", "jobs", id, "periods"]) => {
                let ctx = self.jobs.context(&self.jobs.get(id)?)?;
                Response::ok(json!({"periods": ctx.catalog.periods()?, "totals": ctx.catalog.totals()?}))
            }
            ("GET", ["api", "jobs", id, "items"]) => Response::ok(self.items(id, &req.query)?),
            ("GET", ["api", "jobs", id, "thumb", item]) => {
                let job = self.jobs.get(id)?;
                let item: i64 = item.parse()?;
                let large = req.query.get("size").is_some_and(|s| s == "l");
                let path =
                    job.root.join("thumbs").join(if large { format!("{item}_l.jpg") } else { format!("{item}.jpg") });
                if !path.exists() {
                    return Ok(Response::error(404, "no thumbnail"));
                }
                Response::file(path, "image/jpeg")
            }
            ("GET", ["api", "jobs", id, "original", item]) => {
                let path = self.original_path(id, item.parse()?)?;
                let ct = content_type(&path.to_string_lossy());
                Response::file(path, ct)
            }
            _ => Response::error(404, "not found"),
        })
    }

    fn asset(&self, rel: &str) -> Response {
        // PHOTOSIFT_WEB_DIR: serve the interface from disk while working on it (no rebuild)
        if let Some(dir) = std::env::var_os("PHOTOSIFT_WEB_DIR")
            && !rel.contains("..")
            && let Ok(bytes) = std::fs::read(std::path::Path::new(&dir).join(rel))
        {
            return Response {
                status: 200,
                content_type: content_type(rel).into(),
                body: Body::Bytes(bytes),
                cache: false,
            };
        }
        match WEB.get_file(rel) {
            Some(f) => Response {
                status: 200,
                content_type: content_type(rel).into(),
                body: Body::Bytes(f.contents().to_vec()),
                cache: false,
            },
            None => Response::error(404, "not found"),
        }
    }

    fn system(&self) -> Value {
        let tools = pipeline::system_tools();
        json!({
            "version": VERSION,
            "os": std::env::consts::OS,
            "ffmpeg": tools["ffmpeg"],
            "heif": tools["heif"],
            "claude": vision::auth_status(),
            "backup_dir": default_backup_dir().to_string_lossy(),
            "home": home().to_string_lossy(),
            "prefilter": self.model_status(),
            "categories": CATEGORIES,
            "policy": default_policy(),
        })
    }

    fn model_status(&self) -> Value {
        let mut s = prefilter::status();
        let d = self.download.lock().unwrap();
        s["download"] = json!({"running": d.running, "done": d.done, "total": d.total, "error": d.error});
        s
    }

    fn start_download(&self) -> Value {
        {
            let mut d = self.download.lock().unwrap();
            if d.running || prefilter::downloaded() {
                drop(d);
                return self.model_status();
            }
            *d = Download { running: true, total: prefilter::MODEL_BYTES, ..Default::default() };
        }
        let state = self.download.clone();
        std::thread::spawn(move || {
            let progress = {
                let state = state.clone();
                move |done: u64, total: u64| {
                    let mut d = state.lock().unwrap();
                    d.done = done;
                    d.total = total;
                }
            };
            let result = prefilter::download(&progress);
            let mut d = state.lock().unwrap();
            d.running = false;
            d.error = result.err().map(|e| format!("{e:#}"));
        });
        self.model_status()
    }

    fn action(&self, id: &str, action: &str, req: &Request) -> Result<Response> {
        let b = Self::body(req);
        Ok(match action {
            "cancel" => {
                self.jobs.cancel(id)?;
                Response::ok(json!({"ok": true}))
            }
            "resume" => {
                self.jobs.resume(id)?;
                Response::ok(json!({"ok": true}))
            }
            "apply" => {
                self.jobs.apply(id, &b)?;
                Response::ok(json!({"ok": true}))
            }
            "undo" => Response::ok(self.jobs.undo(id)?),
            "decisions" => self.decisions(id, &b)?,
            _ => Response::error(404, "not found"),
        })
    }

    fn original_path(&self, id: &str, item: i64) -> Result<PathBuf> {
        let ctx = self.jobs.context(&self.jobs.get(id)?)?;
        let row = ctx.catalog.item(item)?.ok_or_else(|| anyhow!("no such item"))?;
        let rel = if matches!(row.s("applied"), "trashed" | "moved") { row.s("applied_rel") } else { row.s("rel") };
        ctx.source.path(rel)
    }

    fn items(&self, id: &str, q: &HashMap<String, String>) -> Result<Value> {
        let ctx = self.jobs.context(&self.jobs.get(id)?)?;
        let (mut filter, mut params) = (vec!["1=1".to_string()], vec![]);
        if let Some(p) = q.get("period").filter(|p| !p.is_empty()) {
            filter.push("COALESCE(period,'unknown')=?".into());
            params.push(json!(p));
        }
        if let Some(d) = q.get("decision").filter(|d| !d.is_empty()) {
            filter.push("COALESCE(user_decision, auto_decision, 'review')=?".into());
            params.push(json!(d));
        }
        if let Some(c) = q.get("category").filter(|c| !c.is_empty()) {
            filter.push("category=?".into());
            params.push(json!(c));
        }
        let limit = q.get("limit").and_then(|l| l.parse().ok()).unwrap_or(2000usize).clamp(1, 5000);
        let offset = q.get("offset").and_then(|o| o.parse().ok()).unwrap_or(0usize);
        let rows = ctx.catalog.items(&filter.join(" AND "), &params, Some(limit), offset)?;
        let groups: Vec<Value> = {
            let mut g: Vec<i64> = rows.iter().filter_map(|r| r.opt_i("dup_group")).collect();
            g.sort();
            g.dedup();
            g.into_iter().map(|x| json!(x)).collect()
        };
        let best: HashMap<i64, i64> = if groups.is_empty() {
            HashMap::new()
        } else {
            ctx.catalog
                .query(
                    &format!(
                        "SELECT dup_group, id FROM items WHERE best_in_group=1 AND dup_group IN ({})",
                        marks(groups.len())
                    ),
                    &groups,
                )?
                .iter()
                .map(|r| (r.i("dup_group"), r.i("id")))
                .collect()
        };
        let ids: Vec<Value> = rows.iter().map(|r| json!(r.i("id"))).collect();
        let (mut with_raw, mut with_live) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        for chunk in ids.chunks(900) {
            for r in ctx.catalog.query(
                &format!("SELECT companion_of, kind FROM items WHERE companion_of IN ({})", marks(chunk.len())),
                chunk,
            )? {
                if r.s("kind") == "raw" {
                    with_raw.insert(r.i("companion_of"))
                } else {
                    with_live.insert(r.i("companion_of"))
                };
            }
        }
        let out: Vec<Value> = rows
            .iter()
            .map(|r| {
                let mut item: serde_json::Map<String, Value> =
                    ITEM_FIELDS.iter().map(|k| (k.to_string(), r.get(*k).cloned().unwrap_or(Value::Null))).collect();
                let id = r.i("id");
                let kept = r.opt_i("dup_group").and_then(|g| best.get(&g).copied());
                item.insert("dup_best_id".into(), json!(kept.filter(|k| *k != id)));
                item.insert("has_raw".into(), json!(with_raw.contains(&id)));
                item.insert("has_live".into(), json!(with_live.contains(&id)));
                Value::Object(item)
            })
            .collect();
        Ok(json!(out))
    }

    fn decisions(&self, id: &str, b: &Value) -> Result<Response> {
        let job = self.jobs.get(id)?;
        if job.status() != "review" {
            return Ok(Response::error(409, "Decisions can only change during the review"));
        }
        let ctx = self.jobs.context(&job)?;
        let mut ids: Vec<i64> = b["ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        if let Some(period) = b["period"].as_str() {
            // bulk action on a whole period ("*" = every period)
            let (mut q, mut params) = if period == "*" {
                ("1=1".to_string(), vec![])
            } else {
                ("COALESCE(period,'unknown')=?".to_string(), vec![json!(period)])
            };
            if let Some(from) = b["from_decision"].as_str() {
                q.push_str(" AND COALESCE(user_decision, auto_decision, 'review')=?");
                params.push(json!(from));
            }
            ids.extend(
                ctx.catalog.query(&format!("SELECT id FROM items WHERE {q}"), &params)?.iter().map(|r| r.i("id")),
            );
        }
        let decision = match b["decision"].as_str() {
            Some("auto") | None => None,
            Some(d) => Some(d),
        };
        let changed = ctx.catalog.set_user_decision(&ids, decision)?;
        Ok(Response::ok(json!({"changed": changed, "totals": ctx.catalog.totals()?})))
    }
}

/// Open a file with the default app of the system (Photos / Preview, Explorer, xdg-open).
pub fn open_path(path: &std::path::Path) -> Result<()> {
    let mut cmd = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg("/select,");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(path).spawn()?;
    Ok(())
}
