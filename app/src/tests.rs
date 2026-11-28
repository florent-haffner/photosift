//! The interface end to end, headless (egui_kittest): home, the assistant, a real cleanup with a stand-in for
//! Claude, then decisions in the review. Widgets are found by their accessible labels (French).

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use image::{Rgb, RgbImage};
use photosift_core::config::JobSettings;
use photosift_core::jobs::JobManager;
use photosift_core::vision::{Ask, Runner, Verdict, VisionItem};

use crate::app::{PhotoSift, Screen};
use crate::job::JobView;

struct FakeClaude;

impl Runner for FakeClaude {
    fn classify(&self, batch: &[VisionItem], _ask: &Ask) -> anyhow::Result<(Vec<Verdict>, f64)> {
        Ok((
            batch
                .iter()
                .map(|i| {
                    let shot = i.hint.contains("Screenshot");
                    Verdict {
                        id: i.id,
                        category: if shot { "screenshot" } else { "photo" }.into(),
                        confidence: 0.95,
                        reason: "fake".into(),
                        caption: String::new(),
                    }
                })
                .collect(),
            0.0,
        ))
    }
    fn status(&self) -> serde_json::Value {
        serde_json::json!({"ok": true, "subscription": true})
    }
}

fn library(root: &std::path::Path) {
    let mut rng = 7u32;
    let mut noisy = |w: u32, h: u32| {
        RgbImage::from_fn(w, h, |_, _| {
            rng = rng.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let v = (rng >> 16) as u8;
            Rgb([v, v / 2, 255 - v])
        })
    };
    std::fs::create_dir_all(root.join("DCIM")).unwrap();
    std::fs::create_dir_all(root.join("Screenshots")).unwrap();
    for i in 0..3 {
        let img = noisy(1200, 900);
        std::fs::write(
            root.join(format!("DCIM/IMG_202403{:02}_101010.JPG", i + 1)),
            photosift_core::media::jpeg_bytes(&img, 85).unwrap(),
        )
        .unwrap();
    }
    noisy(1179, 2556).save(root.join("Screenshots/Screenshot 2024-03-05 at 10.00.00.png")).unwrap();
}

fn wait(h: &mut Harness<'_, PhotoSift>, what: &str, done: impl Fn(&mut Harness<'_, PhotoSift>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(h) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run_steps(3);
}

#[test]
fn home_assistant_cleanup_and_review() {
    let home = tempfile::tempdir().unwrap();
    // SAFETY: the only test of this binary; set before any thread reads the environment.
    unsafe { std::env::set_var("PHOTOSIFT_HOME", home.path()) };
    std::fs::write(home.path().join("prefs.json"), r#"{"theme": "light", "lang": "fr"}"#).unwrap();
    let jobs = JobManager::new(Some(home.path()), Arc::new(FakeClaude)).unwrap();

    // home → assistant
    let j = jobs.clone();
    let mut h = Harness::builder().with_size([1360.0, 880.0]).build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        crate::theme::install(&cc.egui_ctx);
        PhotoSift::new(&cc.egui_ctx, j, None)
    });
    h.run_steps(3);
    h.get_by_label("Commencer un tri  →").click();
    h.run_steps(3);
    h.get_by_label_contains("Choisir un dossier…");

    // a real cleanup, shown as it works, then reviewed
    let lib = home.path().join("Photos");
    library(&lib);
    let settings = JobSettings {
        path: lib.to_string_lossy().into(),
        backup: "none".into(),
        prefilter: "off".into(),
        ..Default::default()
    };
    let job = jobs.create(settings, "fr").unwrap();
    let id = job.id.clone();
    let j = jobs.clone();
    let mut h = Harness::builder().with_size([1360.0, 880.0]).build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        crate::theme::install(&cc.egui_ctx);
        PhotoSift::new(&cc.egui_ctx, j, Some(Screen::Job(Box::new(JobView::new(&id)))))
    });
    wait(&mut h, "the review", |h| h.query_by_label("Appliquer…").is_some());
    assert_eq!(job.status(), "review");
    // the screenshot is proposed for deletion; keeping it moves it to the "to keep" tab
    let ctx = jobs.context(&job).unwrap();
    let before = photosift_core::review::totals(&ctx.catalog).unwrap();
    assert_eq!(before.delete, 1, "the screenshot is to delete");
    h.get_by_label("Garder Screenshot 2024-03-05 at 10.00.00.png").click();
    h.run_steps(4);
    let after = photosift_core::review::totals(&ctx.catalog).unwrap();
    assert_eq!(after.delete, 0);
    assert_eq!(after.keep, before.keep + 1);

    // settings: the API key is chosen, pasted, saved readable by the user only, and shown masked
    let j = jobs.clone();
    let mut h = Harness::builder().with_size([1360.0, 880.0]).build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        crate::theme::install(&cc.egui_ctx);
        PhotoSift::new(&cc.egui_ctx, j, None)
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Réglages").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Clé API Anthropic").click();
    h.run_steps(3);
    assert_eq!(photosift_core::vision::Mode::load(), photosift_core::vision::Mode::Api);
    let input = h.get_by_label("Clé API à enregistrer");
    input.focus();
    input.type_text("sk-ant-api03-test-0123456789-a1b2");
    h.run_steps(2);
    h.get_by_label("Enregistrer").click();
    h.run_steps(3);
    assert_eq!(photosift_core::vision::load_key().as_deref(), Some("sk-ant-api03-test-0123456789-a1b2"));
    h.get_by_label_contains("sk-ant-…a1b2");
    h.get_by_label("Supprimer la clé").click();
    h.run_steps(3);
    assert_eq!(photosift_core::vision::load_key(), None);
}
