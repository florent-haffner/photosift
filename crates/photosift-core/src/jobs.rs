//! Jobs: one cleanup of one library. Runs the steps in a background thread, tracks progress, and records the
//! steps finished so that a job interrupted (app closed, error, stop button) resumes at the step it was in.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Result, anyhow, bail};
use chrono::Local;
use serde_json::{Map, Value, json};

use crate::catalog::Catalog;
use crate::config::{JobSettings, data_dir};
use crate::i18n::tr;
use crate::library::Library;
use crate::pipeline::{self, Cancelled, Ctx, STEPS};
use crate::sources::Source;
use crate::vision::SharedRunner;

const ACTIVE: &[&str] = &["running", "applying", "undoing"];

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Progress {
    pub step: String,
    pub done: u64,
    pub total: u64,
    pub message: String,
}

pub struct State {
    pub record: Map<String, Value>,
    pub progress: Progress,
    pub logs: VecDeque<Value>,
    started_at: Instant,
}

pub struct Job {
    pub id: String,
    pub root: PathBuf,
    pub state: Mutex<State>,
    cancel: Arc<AtomicBool>,
    ctx: Mutex<Option<Arc<Ctx>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Job {
    fn new(id: String, root: PathBuf, record: Map<String, Value>) -> Arc<Self> {
        let logs: VecDeque<Value> = record.get("logs").and_then(Value::as_array).cloned().unwrap_or_default().into();
        let step = record.get("step").and_then(Value::as_str).unwrap_or("backup").to_string();
        Arc::new(Self {
            id,
            root,
            state: Mutex::new(State {
                record,
                progress: Progress { step, ..Default::default() },
                logs,
                started_at: Instant::now(),
            }),
            cancel: Arc::new(AtomicBool::new(false)),
            ctx: Mutex::new(None),
            thread: Mutex::new(None),
        })
    }

    fn st(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> String {
        self.st().record.get("status").and_then(Value::as_str).unwrap_or("").to_string()
    }

    pub fn lang(&self) -> String {
        self.st().record.get("lang").and_then(Value::as_str).unwrap_or("en").to_string()
    }

    fn set(&self, key: &str, value: Value) {
        self.st().record.insert(key.into(), value);
    }

    pub fn save(&self) {
        let data = {
            let mut st = self.st();
            let logs: Vec<Value> = st.logs.iter().rev().take(100).rev().cloned().collect();
            st.record.insert("logs".into(), json!(logs));
            let step = st.progress.step.clone();
            st.record.insert("step".into(), json!(step));
            serde_json::to_string_pretty(&st.record).unwrap_or_default()
        };
        let tmp = self.root.join("job.json.tmp");
        if std::fs::write(&tmp, data).is_ok() {
            let _ = std::fs::rename(&tmp, self.root.join("job.json"));
        }
    }

    pub fn log(&self, msg: String) {
        let mut st = self.st();
        st.logs.push_back(json!({"t": Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(), "msg": msg}));
        while st.logs.len() > 300 {
            st.logs.pop_front();
        }
    }

    pub fn report(&self, step: &str, done: u64, total: u64, message: String) {
        let mut st = self.st();
        if st.progress.step != step {
            st.started_at = Instant::now();
        }
        st.progress = Progress { step: step.into(), done, total, message };
    }

    fn finished(&self) -> Vec<String> {
        self.st()
            .record
            .get("finished_steps")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    fn finish_step(&self, step: &str) {
        let mut st = self.st();
        let list = st.record.entry("finished_steps").or_insert_with(|| json!([]));
        if let Some(arr) = list.as_array_mut()
            && !arr.iter().any(|v| v == step)
        {
            arr.push(json!(step));
        }
    }

    pub fn is_working(&self) -> bool {
        self.thread.lock().unwrap().as_ref().is_some_and(|t| !t.is_finished())
    }
}

pub struct JobManager {
    pub root: PathBuf,
    jobs: Mutex<BTreeMap<String, Arc<Job>>>,
    claude: SharedRunner,
    library_root: Option<PathBuf>,
}

impl JobManager {
    /// `root`: where jobs live (default: the app data folder). `claude`: who answers vision requests.
    pub fn new(root: Option<&Path>, claude: SharedRunner) -> Result<Arc<Self>> {
        let base = root.map(Path::to_path_buf).unwrap_or_else(data_dir);
        let jobs_dir = base.join("jobs");
        std::fs::create_dir_all(&jobs_dir)?;
        let mut jobs = BTreeMap::new();
        for entry in std::fs::read_dir(&jobs_dir)?.flatten() {
            let path = entry.path().join("job.json");
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(Value::Object(record)) = serde_json::from_str::<Value>(&text) else { continue };
            let Some(id) = record.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
            let job = Job::new(id.clone(), entry.path(), record);
            if ACTIVE.contains(&job.status().as_str()) {
                job.set("status", json!("interrupted")); // the app stopped while it was working
                job.save();
            }
            jobs.insert(id, job);
        }
        Ok(Arc::new(Self { root: jobs_dir, jobs: Mutex::new(jobs), claude, library_root: root.map(Path::to_path_buf) }))
    }

    pub fn list(&self) -> Vec<Arc<Job>> {
        let mut jobs: Vec<Arc<Job>> = self.jobs.lock().unwrap().values().cloned().collect();
        jobs.sort_by_key(|j| {
            std::cmp::Reverse(j.st().record.get("created").and_then(Value::as_str).unwrap_or("").to_string())
        });
        jobs
    }

    pub fn get(&self, id: &str) -> Result<Arc<Job>> {
        self.jobs.lock().unwrap().get(id).cloned().ok_or_else(|| anyhow!("No such job: {id}"))
    }

    pub fn create(self: &Arc<Self>, settings: JobSettings, lang: &str) -> Result<Arc<Job>> {
        anyhow::ensure!(!settings.path.trim().is_empty(), "Choose a folder first");
        let source = Source::open(&settings.path)?; // fail fast on a wrong path
        let id = format!("{}-{:04x}", Local::now().format("%Y%m%d-%H%M%S"), fastrand::u16(..));
        let root = self.root.join(&id);
        std::fs::create_dir_all(&root)?;
        let mut public = serde_json::to_value(&settings)?;
        public["path"] = json!(source.label);
        let record = json!({
            "id": id, "label": source.label, "created": Local::now().format("%Y-%m-%dT%H:%M:%S%.6f").to_string(),
            "status": "running", "settings": public, "lang": lang, "error": null,
        });
        let Value::Object(record) = record else { unreachable!() };
        let job = Job::new(id.clone(), root, record);
        self.jobs.lock().unwrap().insert(id, job.clone());
        job.save();
        self.spawn(&job, "running", None)?;
        Ok(job)
    }

    /// The runtime context of a job (catalog, source, library), opened on first use.
    pub fn context(&self, job: &Arc<Job>) -> Result<Arc<Ctx>> {
        let mut slot = job.ctx.lock().unwrap();
        if let Some(ctx) = slot.as_ref() {
            return Ok(ctx.clone());
        }
        let settings_json = job.st().record.get("settings").cloned().unwrap_or_default();
        let settings = JobSettings::from_json(&settings_json)?;
        let source = Source::open(&settings.path)?;
        let library = Library::open(&source.label, self.library_root.as_deref()).ok();
        let (j1, j2) = (Arc::downgrade(job), Arc::downgrade(job));
        let ctx = Arc::new(Ctx {
            job_id: job.id.clone(),
            dir: job.root.clone(),
            catalog: Catalog::open(&job.root.join("catalog.sqlite"))?,
            source,
            lang: job.lang(),
            library,
            settings,
            report: Arc::new(move |step, done, total, msg| {
                if let Some(j) = j1.upgrade() {
                    j.report(step, done, total, msg)
                }
            }),
            log: Arc::new(move |msg| {
                if let Some(j) = j2.upgrade() {
                    j.log(msg)
                }
            }),
            cancel: job.cancel.clone(),
            claude: self.claude.clone(),
        });
        *slot = Some(ctx.clone());
        Ok(ctx)
    }

    /// Start the job's thread: the steps not finished yet up to the review, or the apply step with `choice`.
    fn spawn(self: &Arc<Self>, job: &Arc<Job>, status: &str, choice: Option<Value>) -> Result<()> {
        let mut thread = job.thread.lock().unwrap();
        if thread.as_ref().is_some_and(|t| !t.is_finished()) {
            bail!("This job is already working");
        }
        job.cancel.store(false, Ordering::Relaxed);
        job.set("status", json!(status));
        job.set("error", Value::Null);
        job.save();
        let (me, job2) = (self.clone(), job.clone());
        *thread =
            Some(std::thread::Builder::new().name(format!("job-{}", job.id)).spawn(move || me.work(&job2, choice))?);
        Ok(())
    }

    fn work(&self, job: &Arc<Job>, choice: Option<Value>) {
        let lang = job.lang();
        let outcome = (|| -> Result<()> {
            let ctx = self.context(job)?;
            {
                job.st().started_at = Instant::now();
            }
            if let Some(choice) = choice {
                let result = pipeline::apply(
                    &ctx,
                    choice["mode"].as_str().unwrap_or("trash"),
                    choice["reorganise"].as_bool().unwrap_or(false),
                    choice["review_as"].as_str().unwrap_or("keep"),
                )?;
                job.finish_step("apply");
                job.set("status", json!("done"));
                job.set("result", result);
                job.report("done", 1, 1, tr(&lang, "Finished", &[]));
                return Ok(());
            }
            let done = job.finished();
            for step in STEPS.iter().take_while(|s| **s != "review") {
                if done.iter().any(|d| d == step) {
                    continue;
                }
                match *step {
                    "backup" => pipeline::run_backup(&ctx)?,
                    "explore" => pipeline::explore(&ctx)?,
                    "analyse" => pipeline::analyse_all(&ctx)?,
                    "duplicates" => pipeline::find_duplicates(&ctx)?,
                    "prefilter" => pipeline::run_prefilter(&ctx)?,
                    "vision" => pipeline::run_vision(&ctx)?,
                    "organise" => pipeline::organise(&ctx)?,
                    _ => unreachable!(),
                };
                job.finish_step(step);
                job.save();
            }
            job.set("status", json!("review"));
            job.report("review", 0, 0, tr(&lang, "Waiting for your review", &[]));
            Ok(())
        })();
        if let Err(e) = outcome {
            if e.downcast_ref::<Cancelled>().is_some() || job.cancel.load(Ordering::Relaxed) {
                job.set("status", json!("cancelled"));
                job.log(tr(&lang, "Stopped. You can resume this job later; nothing was changed in your library.", &[]));
            } else {
                job.set("status", json!("error"));
                job.set("error", json!(format!("{e:#}")));
                job.log(tr(&lang, "Error: {err}", &[("err", &format!("{e:#}"))]));
                let _ = std::fs::write(job.root.join("error.log"), format!("{e:?}"));
            }
        }
        job.save();
    }

    pub fn resume(self: &Arc<Self>, id: &str) -> Result<()> {
        let job = self.get(id)?;
        let status = job.status();
        if !matches!(status.as_str(), "interrupted" | "cancelled" | "error") {
            bail!("Job is {status}, nothing to resume");
        }
        *job.ctx.lock().unwrap() = None;
        self.spawn(&job, "running", None)
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        self.get(id)?.cancel.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn apply(self: &Arc<Self>, id: &str, choice: &Value) -> Result<()> {
        let job = self.get(id)?;
        if job.status() != "review" {
            bail!("The proposal is not ready to be applied yet");
        }
        let ctx = self.context(&job)?;
        let mode = choice["mode"].as_str().unwrap_or("trash");
        if !matches!(mode, "trash" | "delete") {
            bail!("mode must be trash or delete");
        }
        let skipped = ctx.catalog.get_meta("backup").is_some_and(|b| b["skipped"].as_bool() == Some(true));
        if mode == "delete" && skipped && choice["confirm_no_backup"].as_bool() != Some(true) {
            bail!("Permanent deletion without a backup needs explicit confirmation");
        }
        let choice = json!({
            "mode": mode,
            "reorganise": choice["reorganise"].as_bool().unwrap_or(false),
            "review_as": if choice["review_as"] == "delete" { "delete" } else { "keep" },
        });
        self.spawn(&job, "applying", Some(choice))
    }

    pub fn undo(&self, id: &str) -> Result<Value> {
        let job = self.get(id)?;
        if job.status() != "done" {
            bail!("Only an applied job can be undone");
        }
        let ctx = self.context(&job)?;
        let result = pipeline::undo(&ctx)?;
        job.set("status", json!("undone"));
        job.set("undo", result.clone());
        job.save();
        Ok(result)
    }

    /// Forget a job: its catalog and thumbnails. Backups and the library itself are not touched.
    pub fn delete(&self, id: &str) -> Result<()> {
        let job = self.get(id)?;
        if job.is_working() {
            bail!("Stop the job before removing it");
        }
        *job.ctx.lock().unwrap() = None;
        std::fs::remove_dir_all(&job.root)?;
        self.jobs.lock().unwrap().remove(id);
        Ok(())
    }

    /// Block until the job's thread ends (tests and the command line).
    pub fn wait(&self, id: &str) -> Result<()> {
        let job = self.get(id)?;
        let handle = job.thread.lock().unwrap().take();
        if let Some(h) = handle {
            h.join().map_err(|_| anyhow!("job thread panicked"))?;
        }
        Ok(())
    }

    pub fn brief(&self, job: &Arc<Job>) -> Value {
        let st = job.st();
        let mut out: Map<String, Value> = ["id", "label", "created", "status", "error"]
            .iter()
            .map(|k| (k.to_string(), st.record.get(*k).cloned().unwrap_or(Value::Null)))
            .collect();
        out.insert("progress".into(), json!(st.progress));
        Value::Object(out)
    }

    pub fn summary(&self, job: &Arc<Job>) -> Value {
        let mut data: Map<String, Value> = {
            let st = job.st();
            let mut data: Map<String, Value> =
                ["id", "label", "created", "status", "error", "lang", "result", "finished_steps", "undo", "settings"]
                    .iter()
                    .map(|k| (k.to_string(), st.record.get(*k).cloned().unwrap_or(Value::Null)))
                    .collect();
            let mut progress = json!(st.progress);
            let status = st.record.get("status").and_then(Value::as_str).unwrap_or("");
            if ACTIVE.contains(&status) && st.progress.total > 0 && st.progress.done > 0 {
                let rate = st.progress.done as f64 / st.started_at.elapsed().as_secs_f64().max(0.1);
                progress["eta_s"] = json!(
                    ((st.progress.total - st.progress.done.min(st.progress.total)) as f64 / rate.max(1e-6)).round()
                );
            }
            data.insert("progress".into(), progress);
            let logs: Vec<Value> = st.logs.iter().rev().take(60).rev().cloned().collect();
            data.insert("logs".into(), json!(logs));
            data
        };
        if job.root.join("catalog.sqlite").exists() {
            match self.context(job) {
                Ok(ctx) => {
                    if let Ok(t) = ctx.catalog.totals() {
                        data.insert("totals".into(), Value::Object(t));
                    }
                    for key in
                        ["inventory", "backup", "structure", "prefilter", "vision_usage", "vision_error", "applied"]
                    {
                        data.insert(key.into(), ctx.catalog.get_meta(key).unwrap_or(Value::Null));
                    }
                }
                // a missing external drive or network share must not break the job list
                Err(e) => {
                    data.insert("needs".into(), json!(format!("source_unavailable: {e}")));
                }
            }
        }
        Value::Object(data)
    }
}
