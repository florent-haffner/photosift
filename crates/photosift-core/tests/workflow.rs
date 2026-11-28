//! A whole cleanup on a synthetic library: backup, analysis, Claude (stand-in), review through the API, apply to the
//! trash with re-filing by date, undo. Plus the HTTP guard.

mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use photosift_core::api::{Api, Request};
use photosift_core::config::JobSettings;
use photosift_core::db::RowExt;
use photosift_core::jobs::JobManager;
use serde_json::{Value, json};

fn call(api: &Api, method: &str, path: &str, body: Value) -> Value {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let req = Request {
        method: method.into(),
        path: path.into(),
        query: form_urlencoded::parse(query.as_bytes()).into_owned().collect::<HashMap<_, _>>(),
        body: body.to_string().into_bytes(),
    };
    let resp = api.handle(&req);
    let photosift_core::api::Body::Bytes(bytes) = resp.body else { panic!("expected bytes") };
    assert!(resp.status < 400, "{method} {path}: {} {}", resp.status, String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn settings(library: &Path, backups: &Path, extra: Value) -> JobSettings {
    let mut v = json!({"path": library, "backup": "zip", "backup_dir": backups, "prefilter": "off"});
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    JobSettings::from_json(&v).unwrap()
}

#[test]
fn full_cleanup_review_apply_undo() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("Photos");
    let backups = home.path().join("Backups");
    common::build_library(&library);
    let claude = common::fake();
    let jobs = JobManager::new(Some(home.path()), claude.clone()).unwrap();
    let api = Api::new(jobs.clone());

    let job = jobs.create(settings(&library, &backups, json!({})), "en").unwrap();
    jobs.wait(&job.id).unwrap();
    let summary = jobs.summary(&job);
    assert_eq!(summary["status"], "review", "{:#}", summary);
    assert!(Path::new(summary["backup"]["path"].as_str().unwrap()).exists());
    assert_eq!(summary["structure"]["raw_pairs"], 1);

    let items = call(&api, "GET", &format!("/api/jobs/{}/items", job.id), json!(null));
    let by_rel: HashMap<String, Value> =
        items.as_array().unwrap().iter().map(|i| (i["rel"].as_str().unwrap().to_string(), i.clone())).collect();
    let cat = |rel: &str| by_rel[rel]["category"].as_str().unwrap_or("?").to_string();
    let dec = |rel: &str| by_rel[rel]["decision"].as_str().unwrap_or("?").to_string();
    assert_eq!(cat("DCIM/100APPLE/IMG_1000.JPG"), "photo");
    assert_eq!(dec("DCIM/100APPLE/IMG_1000.JPG"), "keep");
    assert_eq!(cat("Backup/IMG_1000.JPG"), "duplicate", "the copy, not the original, is the duplicate");
    assert_eq!(cat("DCIM/100APPLE/IMG_1001.JPG"), "duplicate");
    assert_eq!(cat("DCIM/100APPLE/IMG_1100.JPG"), "blurry");
    assert_eq!(cat("DCIM/100APPLE/IMG_1500.JPG"), "accidental");
    assert_eq!(cat("Screenshots/Screenshot 2024-03-02 at 10.11.12.png"), "screenshot");
    assert_eq!(cat("Stickers/icon.png"), "junk");
    assert_eq!(cat("DCIM/100APPLE/empty.JPG"), "junk");
    assert_eq!(cat("WhatsApp/IMG-20240305-WA0001.jpg"), "meme");
    assert_eq!(dec("WhatsApp/IMG-20240305-WA0001.jpg"), "review");
    assert_eq!(by_rel["DCIM/100APPLE/IMG_1000.JPG"]["taken_at"], "2024-03-01T10:00:00");
    assert_eq!(by_rel["DCIM/100APPLE/IMG_1000.JPG"]["date_source"], "exif");
    assert_eq!(by_rel["WhatsApp/IMG-20240305-WA0001.jpg"]["date_source"], "name");
    assert!(by_rel["DCIM/100CANON/IMG_2000.JPG"]["has_raw"].as_bool().unwrap());
    assert_eq!(by_rel["DCIM/100CANON/IMG_2000.CR2"]["companion_of"], by_rel["DCIM/100CANON/IMG_2000.JPG"]["id"]);
    let sent = claude.sent.lock().unwrap().clone();
    for rel in ["Stickers/icon.png", "DCIM/100APPLE/empty.JPG", "Backup/IMG_1000.JPG", "DCIM/100CANON/IMG_2000.CR2"] {
        assert!(!sent.contains(&by_rel[rel]["id"].as_i64().unwrap()), "{rel} must not be sent to Claude");
    }

    // review: keep the meme, and deleting the JPEG of the RAW pair takes the RAW along
    let meme = by_rel["WhatsApp/IMG-20240305-WA0001.jpg"]["id"].as_i64().unwrap();
    let pair = by_rel["DCIM/100CANON/IMG_2000.JPG"]["id"].as_i64().unwrap();
    call(&api, "POST", &format!("/api/jobs/{}/decisions", job.id), json!({"ids": [meme], "decision": "keep"}));
    call(&api, "POST", &format!("/api/jobs/{}/decisions", job.id), json!({"ids": [pair], "decision": "delete"}));
    let periods = call(&api, "GET", &format!("/api/jobs/{}/periods", job.id), json!(null));
    assert!(periods["periods"].as_array().unwrap().iter().any(|p| p["period"] == "2024-03"));

    call(&api, "POST", &format!("/api/jobs/{}/apply", job.id), json!({"mode": "trash", "reorganise": true}));
    jobs.wait(&job.id).unwrap();
    let summary = jobs.summary(&job);
    assert_eq!(summary["status"], "done", "{:#}", summary["error"]);
    assert!(library.join("_PhotoSift_Trash/DCIM/100APPLE/IMG_1500.JPG").exists());
    assert!(library.join("_PhotoSift_Trash/DCIM/100CANON/IMG_2000.CR2").exists(), "the RAW followed its JPEG");
    assert!(library.join("2024/2024-03/IMG_1000.JPG").exists(), "kept photos are filed by date");
    assert!(library.join("2024/2024-03/IMG-20240305-WA0001.jpg").exists());
    assert!(library.join("notes.txt").exists(), "other files are not touched");
    assert!(!library.join("DCIM/100APPLE/IMG_1000.JPG").exists());

    let undo = call(&api, "POST", &format!("/api/jobs/{}/undo", job.id), json!(null));
    assert_eq!(undo["failed"], 0);
    for rel in ["DCIM/100APPLE/IMG_1000.JPG", "DCIM/100APPLE/IMG_1500.JPG", "DCIM/100CANON/IMG_2000.CR2"] {
        assert!(library.join(rel).exists(), "{rel} is back");
    }
    assert!(!library.join("_PhotoSift_Trash").exists() && !library.join("2024").exists(), "no empty folders left");

    // a second cleanup of the same library reuses analyses and verdicts, and remembers what was kept
    let before = claude.sent.lock().unwrap().len();
    let again = jobs.create(settings(&library, &backups, json!({"backup": "none"})), "en").unwrap();
    jobs.wait(&again.id).unwrap();
    assert_eq!(claude.sent.lock().unwrap().len(), before, "nothing is sent to Claude twice");
    let ctx = jobs.context(&again).unwrap();
    let rows = ctx.catalog.items("rel = ?", &[json!("WhatsApp/IMG-20240305-WA0001.jpg")], None, 0).unwrap();
    assert_eq!(rows[0].s("decision"), "keep", "a photo kept against the suggestion stays kept");
}

#[test]
fn stopped_job_resumes_where_it_was() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("Photos");
    common::build_library(&library);
    let jobs = JobManager::new(Some(home.path()), common::fake()).unwrap();
    let job = jobs.create(settings(&library, home.path(), json!({"backup": "none"})), "fr").unwrap();
    jobs.cancel(&job.id).unwrap();
    jobs.wait(&job.id).unwrap();
    if job.status() == "cancelled" {
        jobs.resume(&job.id).unwrap();
        jobs.wait(&job.id).unwrap();
    }
    assert_eq!(job.status(), "review");
    // the job list survives a restart of the app
    drop(jobs);
    let reopened = JobManager::new(Some(home.path()), common::fake()).unwrap();
    let job = reopened.get(&job.id).unwrap();
    assert_eq!(job.status(), "review");
    let logs = reopened.summary(&job)["logs"].to_string();
    assert!(logs.contains("Proposition"), "French log: {logs}");
}

#[test]
fn http_guard() {
    let home = tempfile::tempdir().unwrap();
    let jobs = JobManager::new(Some(home.path()), common::fake()).unwrap();
    let key = photosift_core::server::new_key();
    let running = photosift_core::server::serve(Arc::new(Api::new(jobs)), 0, key.clone()).unwrap();
    let base = format!("http://127.0.0.1:{}", running.port);
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).build();
    let status = |r: Result<ureq::Response, ureq::Error>| match r {
        Ok(r) => r.status(),
        Err(ureq::Error::Status(code, _)) => code,
        Err(e) => panic!("{e}"),
    };
    assert_eq!(status(agent.get(&format!("{base}/api/system")).call()), 403, "no key, no API");
    let page = agent.get(&running.url).call().unwrap();
    let cookie = page.header("Set-Cookie").unwrap().split(';').next().unwrap().to_string();
    let with = |r: ureq::Request| r.set("Cookie", &cookie);
    assert_eq!(status(with(agent.get(&format!("{base}/api/jobs"))).call()), 200);
    assert_eq!(status(with(agent.post(&format!("{base}/api/jobs"))).send_string("{}")), 403, "writes need the header");
    assert_eq!(
        status(with(agent.get(&format!("{base}/api/jobs"))).set("Host", "evil.example:80").call()),
        403,
        "DNS rebinding"
    );
    assert_eq!(status(agent.get(&format!("{base}/assets/app.css")).call()), 200, "static assets are public");
}
