//! A whole cleanup on a synthetic library: backup, analysis, Claude (stand-in), review through the API, apply to the
//! trash with re-filing by date, undo. Plus the HTTP guard.

mod common;

use std::collections::HashMap;
use std::path::Path;

use photosift_core::config::JobSettings;
use photosift_core::db::RowExt;
use photosift_core::jobs::JobManager;
use photosift_core::review::{self, Filter};
use serde_json::{Value, json};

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

    let job = jobs.create(settings(&library, &backups, json!({})), "en").unwrap();
    jobs.wait(&job.id).unwrap();
    let summary = jobs.summary(&job);
    assert_eq!(summary["status"], "review", "{:#}", summary);
    assert!(Path::new(summary["backup"]["path"].as_str().unwrap()).exists());
    assert_eq!(summary["structure"]["raw_pairs"], 1);

    let ctx = jobs.context(&job).unwrap();
    let items = review::items(&ctx.catalog, &Filter::default(), 5000, 0).unwrap();
    let by_rel: HashMap<String, review::Item> = items.into_iter().map(|i| (i.rel.clone(), i)).collect();
    let cat = |rel: &str| by_rel[rel].category.clone();
    let dec = |rel: &str| by_rel[rel].decision.clone();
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
    assert_eq!(by_rel["DCIM/100APPLE/IMG_1000.JPG"].taken_at.as_deref(), Some("2024-03-01T10:00:00"));
    assert_eq!(by_rel["DCIM/100APPLE/IMG_1000.JPG"].date_source, "exif");
    assert_eq!(by_rel["WhatsApp/IMG-20240305-WA0001.jpg"].date_source, "name");
    assert!(by_rel["DCIM/100CANON/IMG_2000.JPG"].has_raw);
    assert_eq!(by_rel["DCIM/100APPLE/IMG_1001.JPG"].dup_best_id, Some(by_rel["DCIM/100APPLE/IMG_1000.JPG"].id));
    let sent = claude.sent.lock().unwrap().clone();
    for rel in ["Stickers/icon.png", "DCIM/100APPLE/empty.JPG", "Backup/IMG_1000.JPG", "DCIM/100CANON/IMG_2000.CR2"] {
        assert!(!sent.contains(&by_rel[rel].id), "{rel} must not be sent to Claude");
    }

    // review: keep the meme, and deleting the JPEG of the RAW pair takes the RAW along
    let meme = by_rel["WhatsApp/IMG-20240305-WA0001.jpg"].id;
    let pair = by_rel["DCIM/100CANON/IMG_2000.JPG"].id;
    review::decide(&ctx.catalog, &[meme], Some("keep")).unwrap();
    review::decide(&ctx.catalog, &[pair], Some("delete")).unwrap();
    let periods = review::periods(&ctx.catalog).unwrap();
    assert!(periods.iter().any(|p| p.period == "2024-03"));
    let march = Filter { period: Some("2024-03".into()), decision: Some("delete".into()) };
    assert!(review::count(&ctx.catalog, &march).unwrap() >= 2);

    jobs.apply(&job.id, &json!({"mode": "trash", "reorganise": true})).unwrap();
    jobs.wait(&job.id).unwrap();
    let summary = jobs.summary(&job);
    assert_eq!(summary["status"], "done", "{:#}", summary["error"]);
    assert!(library.join("_PhotoSift_Trash/DCIM/100APPLE/IMG_1500.JPG").exists());
    assert!(library.join("_PhotoSift_Trash/DCIM/100CANON/IMG_2000.CR2").exists(), "the RAW followed its JPEG");
    assert!(library.join("2024/2024-03/IMG_1000.JPG").exists(), "kept photos are filed by date");
    assert!(library.join("2024/2024-03/IMG-20240305-WA0001.jpg").exists());
    assert!(library.join("notes.txt").exists(), "other files are not touched");
    assert!(!library.join("DCIM/100APPLE/IMG_1000.JPG").exists());

    let undo = jobs.undo(&job.id).unwrap();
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
fn choices_made_in_the_photo_editor_come_first() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("Photos");
    common::build_library(&library);
    let xmp = |attrs: &str| format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:Description {attrs}/></x:xmpmeta>"#);
    // a Lightroom sidecar on the RAW of a pair, a darktable-style sidecar, a packet embedded in a JPEG
    common::write(
        &library,
        "DCIM/100CANON/IMG_2000.xmp",
        xmp(r#"xmp:CreatorTool="Adobe Photoshop Lightroom Classic 13.0" xmp:Rating="4""#).as_bytes(),
    );
    common::write(&library, "DCIM/100APPLE/IMG_1000.JPG.xmp", xmp(r#"xmp:Rating="-1""#).as_bytes());
    let packet = xmp(r#"xmp:CreatorTool="Adobe Photoshop Lightroom Classic 13.0" crs:HasCrop="True""#);
    let mut app1 = b"http://ns.adobe.com/xap/1.0/\x00".to_vec();
    app1.extend_from_slice(packet.as_bytes());
    let path = library.join("DCIM/100APPLE/IMG_1500.JPG");
    let jpeg = std::fs::read(&path).unwrap();
    let mut edited = jpeg[..2].to_vec();
    edited.extend_from_slice(&[0xFF, 0xE1]);
    edited.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    edited.extend_from_slice(&app1);
    edited.extend_from_slice(&jpeg[2..]);
    std::fs::write(&path, edited).unwrap();

    let claude = common::fake();
    let jobs = JobManager::new(Some(home.path()), claude.clone()).unwrap();
    let job = jobs.create(settings(&library, home.path(), json!({"backup": "none"})), "en").unwrap();
    jobs.wait(&job.id).unwrap();
    let ctx = jobs.context(&job).unwrap();
    let items = review::items(&ctx.catalog, &Filter::default(), 5000, 0).unwrap();
    let by_rel: HashMap<String, review::Item> = items.into_iter().map(|i| (i.rel.clone(), i)).collect();
    let sent = claude.sent.lock().unwrap().clone();

    let pair = &by_rel["DCIM/100CANON/IMG_2000.JPG"];
    assert_eq!(pair.decision, "keep");
    assert_eq!(pair.heur_reason, "rated 4 ★ in Lightroom", "the RAW's rating decides for its JPEG");
    assert_eq!(by_rel["DCIM/100CANON/IMG_2000.CR2"].xmp_rating, Some(4));
    let rejected = &by_rel["DCIM/100APPLE/IMG_1000.JPG"];
    assert_eq!((rejected.decision.as_str(), rejected.xmp_rating), ("delete", Some(-1)));
    let cropped = &by_rel["DCIM/100APPLE/IMG_1500.JPG"];
    assert_eq!(cropped.decision, "keep", "an edited photo is kept even if it looks accidental");
    assert!(cropped.xmp_edited);
    for item in [pair, rejected, cropped] {
        assert!(!sent.contains(&item.id), "{} was already decided: not sent to Claude", item.rel);
    }

    // the sidecar goes to the trash with its photo, and comes back with it
    jobs.apply(&job.id, &json!({"mode": "trash"})).unwrap();
    jobs.wait(&job.id).unwrap();
    assert!(library.join("_PhotoSift_Trash/DCIM/100APPLE/IMG_1000.JPG.xmp").exists());
    assert!(!library.join("DCIM/100APPLE/IMG_1000.JPG.xmp").exists());
    assert!(library.join("DCIM/100CANON/IMG_2000.xmp").exists(), "a kept photo's sidecar stays");
    jobs.undo(&job.id).unwrap();
    assert!(library.join("DCIM/100APPLE/IMG_1000.JPG.xmp").exists());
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
