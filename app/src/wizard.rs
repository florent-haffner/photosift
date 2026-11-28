//! A new cleanup in three steps: the library, the backup, how Claude and the local model help.

use std::time::Instant;

use egui::{Align, Layout, RichText, Ui, vec2};
use egui_phosphor::regular as ph;
use photosift_core::config::{CATEGORIES, JobSettings};
use photosift_core::{prefilter, sources};

use crate::app::{Screen, Shared};
use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::job;
use crate::theme::palette;
use crate::widgets::{caption, card, choice, primary_button, progress_bar, secondary_button, segmented};

pub struct Wizard {
    pub step: usize,
    settings: JobSettings,
    network: bool,
    host: String,
    share: String,
    /// A share the system is mounting: where it will appear, since when.
    mounting: Option<(String, Instant)>,
    media_here: Option<(String, usize)>,
    starting: bool,
}

impl Wizard {
    pub fn new(app: &Shared) -> Self {
        let mut settings = app.prefs.last.clone().unwrap_or_default();
        if let Some(s) = app.system() {
            if !s.claude_ok() {
                settings.vision = "off".into();
            }
            if !s.model_available() && settings.prefilter != "off" && app.prefs.last.is_none() {
                settings.prefilter = "embeddings".into();
            }
        }
        Self {
            step: 0,
            settings,
            network: false,
            host: String::new(),
            share: String::new(),
            mounting: None,
            media_here: None,
            starting: false,
        }
    }

    pub fn set_path(&mut self, path: String) {
        self.settings.path = path;
    }

    pub fn ui(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(1100.0);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                for (i, key) in ["step_source", "step_backup", "step_analysis"].iter().enumerate() {
                    let (glyph, color) = if i < self.step {
                        (ph::CHECK_CIRCLE.to_string(), p.accent)
                    } else if i == self.step {
                        (format!("{}", i + 1), p.accent)
                    } else {
                        (format!("{}", i + 1), p.faint)
                    };
                    ui.label(text(glyph, 14.0, Weight::Semibold).color(color));
                    let weight = if i == self.step { Weight::Semibold } else { Weight::Regular };
                    ui.label(text(t(key), 14.0, weight).color(if i <= self.step { p.text } else { p.faint }));
                    ui.add_space(18.0);
                }
            });
            ui.add_space(10.0);
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.step {
                    0 => self.source(app, ui),
                    1 => self.backup(ui),
                    _ => self.analysis(app, ui),
                }
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if secondary_button(ui, ph::ARROW_LEFT, &t("back")).clicked() {
                    if self.step == 0 {
                        app.go = Some(Screen::Home);
                    } else {
                        self.step -= 1;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.step < 2 {
                        let ready = self.step > 0 || (!self.network && !self.settings.path.is_empty());
                        if primary_button(ui, &format!("{}  →", t("next")), ready).clicked() {
                            self.step += 1;
                        }
                    } else if primary_button(ui, &format!("{}  {}", t("launch"), ph::SPARKLE), !self.starting).clicked()
                    {
                        self.launch(app);
                    }
                });
            });
            ui.add_space(24.0);
        });
    }

    fn source(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        ui.label(text(t("where"), 20.0, Weight::Semibold));
        caption(ui, t("where_d"));
        ui.add_space(8.0);
        if let Some(i) = segmented(ui, &[t("this_computer"), t("network")], self.network as usize) {
            self.network = i == 1;
        }
        ui.add_space(10.0);
        if !self.network {
            ui.horizontal(|ui| {
                if primary_button(ui, &format!("{}  {}", ph::FOLDER_OPEN, t("choose_folder")), true).clicked() {
                    let mut dialog = rfd::FileDialog::new().set_title(t("where"));
                    if !self.settings.path.is_empty() {
                        dialog = dialog.set_directory(&self.settings.path);
                    }
                    if let Some(dir) = dialog.pick_folder() {
                        self.settings.path = dir.to_string_lossy().into_owned();
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(text(t("places"), 12.5, Weight::Semibold).color(p.faint));
            ui.horizontal_wrapped(|ui| {
                for place in sources::places() {
                    let v = serde_json::to_value(&place).unwrap_or_default();
                    let (label, path, kind) = (
                        v["label"].as_str().unwrap_or(""),
                        v["path"].as_str().unwrap_or(""),
                        v["kind"].as_str().unwrap_or(""),
                    );
                    let glyph = match kind {
                        "home" => ph::HOUSE,
                        "network" => ph::GLOBE_SIMPLE,
                        "drive" => ph::HARD_DRIVE,
                        _ => ph::FOLDER_SIMPLE,
                    };
                    if secondary_button(ui, glyph, label).clicked() {
                        self.settings.path = path.to_string();
                    }
                }
            });
            if !self.settings.path.is_empty() {
                ui.add_space(10.0);
                if self.media_here.as_ref().map(|(p, _)| p) != Some(&self.settings.path) {
                    let n =
                        sources::list_dir(&self.settings.path).ok().and_then(|v| v["media_here"].as_u64()).unwrap_or(0)
                            as usize;
                    self.media_here = Some((self.settings.path.clone(), n));
                }
                ui.horizontal(|ui| {
                    ui.label(text(format!("{}  {}", ph::CHECK, t("selected")), 13.0, Weight::Semibold).color(p.accent));
                    ui.label(RichText::new(&self.settings.path).monospace());
                });
                if let Some((_, n)) = &self.media_here
                    && *n > 0
                {
                    caption(ui, tf("media_here", &[("n", &format::num(*n as i64))]));
                }
            }
        } else {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(t("smb_host"));
                    ui.add(egui::TextEdit::singleline(&mut self.host).desired_width(260.0).hint_text("nas.local"));
                });
                ui.vertical(|ui| {
                    ui.label(t("smb_share"));
                    ui.add(egui::TextEdit::singleline(&mut self.share).desired_width(220.0).hint_text("photo"));
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let busy = self.mounting.is_some();
                if primary_button(
                    ui,
                    &t("connect"),
                    !busy && !self.host.trim().is_empty() && !self.share.trim().is_empty(),
                )
                .clicked()
                {
                    match sources::mount_share(&self.host, &self.share) {
                        Ok(v) => self.mounting = Some((v["path"].as_str().unwrap_or("").to_string(), Instant::now())),
                        Err(e) => app.toast(format!("{e:#}"), true),
                    }
                }
                caption(ui, if busy { t("connecting") } else { t("connect_d") });
            });
            // the system mounts in the background (it may ask for the password): wait for the folder
            if let Some((path, since)) = &self.mounting {
                if std::path::Path::new(path).is_dir() {
                    self.settings.path = path.clone();
                    self.network = false;
                    self.mounting = None;
                } else if since.elapsed().as_secs() > 90 {
                    app.toast(path.clone(), true);
                    self.mounting = None;
                } else {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(700));
                }
            }
        }
        ui.add_space(8.0);
        caption(ui, t("nfs_hint"));
    }

    fn backup(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        ui.label(text(t("backup_t"), 20.0, Weight::Semibold));
        caption(ui, t("backup_d"));
        ui.add_space(10.0);
        let options = [
            ("zip", ".zip".to_string(), t("zip_d")),
            ("7z", ".7z".into(), t("sevenz_d")),
            ("changes", t("changes_t"), t("changes_d")),
            ("none", t("none_t"), t("none_d")),
        ];
        let w = (ui.available_width() - 3.0 * 10.0) / 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (key, title, desc) in options {
                if choice(ui, self.settings.backup == key, true, &title, &desc, w).clicked() {
                    self.settings.backup = key.into();
                }
            }
        });
        ui.add_space(10.0);
        if self.settings.backup == "none" {
            ui.label(text(format!("{}  {}", ph::WARNING, t("no_backup_warn")), 13.0, Weight::Medium).color(p.review));
        } else {
            ui.label(t("backup_dest"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.backup_dir)
                        .desired_width(ui.available_width() - 140.0)
                        .font(egui::TextStyle::Monospace),
                );
                if secondary_button(ui, ph::FOLDER_OPEN, &t("change")).clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_directory(&self.settings.backup_dir).pick_folder()
                {
                    self.settings.backup_dir = dir.to_string_lossy().into_owned();
                }
            });
        }
    }

    fn analysis(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let system = app.system();
        let claude_ok = system.as_ref().is_some_and(|s| s.claude_ok());
        ui.label(text(t("analysis_t"), 20.0, Weight::Semibold));
        if !claude_ok {
            ui.label(text(format!("{}  {}", ph::WARNING, t("claude_help")), 13.0, Weight::Regular).color(p.review));
        }
        ui.add_space(8.0);
        let w = (ui.available_width() - 2.0 * 10.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (key, title, desc) in [
                ("all", "vision_all", "vision_all_d"),
                ("uncertain", "vision_unc", "vision_unc_d"),
                ("off", "vision_off", "vision_off_d"),
            ] {
                let enabled = key == "off" || claude_ok;
                if choice(ui, self.settings.vision == key, enabled, &t(title), &t(desc), w).clicked() {
                    self.settings.vision = key.into();
                }
            }
        });
        if self.settings.vision != "off"
            && let Some(s) = &system
        {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(text(t("prefilter_t"), 15.0, Weight::Semibold));
                crate::widgets::chip(ui, s.prefilter["device"].as_str().unwrap_or("CPU"), p.accent);
            });
            if s.prefilter["built"].as_bool().unwrap_or(false) && !s.model_available() {
                self.model_card(app, ui, s);
            } else if s.model_available() {
                let models = s.ollama_models();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    for (key, title, desc) in [
                        ("off", "pf_off", "pf_off_d"),
                        ("embeddings", "pf_emb", "pf_emb_d"),
                        ("embeddings+vlm", "pf_vlm", "pf_vlm_d"),
                    ] {
                        let enabled = key != "embeddings+vlm" || !models.is_empty();
                        if choice(ui, self.settings.prefilter == key, enabled, &t(title), &t(desc), w).clicked() {
                            self.settings.prefilter = key.into();
                        }
                    }
                });
                if self.settings.prefilter == "embeddings+vlm" {
                    if !models.contains(&self.settings.local_vlm) {
                        self.settings.local_vlm =
                            models.iter().find(|m| m.contains("qwen")).or(models.first()).cloned().unwrap_or_default();
                    }
                    ui.horizontal(|ui| {
                        ui.label(t("pf_model"));
                        egui::ComboBox::from_id_salt("vlm").selected_text(&self.settings.local_vlm).show_ui(ui, |ui| {
                            for m in &models {
                                ui.selectable_value(&mut self.settings.local_vlm, m.clone(), m);
                            }
                        });
                    });
                }
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(t("group"));
            let keys = ["year", "month", "day"];
            let cur = keys.iter().position(|k| *k == self.settings.group_by).unwrap_or(1);
            if let Some(i) = segmented(ui, &keys.iter().map(|k| t(k)).collect::<Vec<_>>(), cur) {
                self.settings.group_by = keys[i].into();
            }
            ui.add_space(20.0);
            ui.checkbox(&mut self.settings.include_videos, t("videos"));
        });
        ui.add_space(6.0);
        egui::CollapsingHeader::new(text(t("advanced"), 14.0, Weight::Semibold)).show(ui, |ui| {
            egui::Grid::new("advanced").num_columns(2).spacing(vec2(18.0, 10.0)).show(ui, |ui| {
                ui.label(t("model"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.model)
                        .hint_text("claude-opus-5-5")
                        .desired_width(260.0),
                );
                ui.end_row();
                ui.label(t("batch"));
                ui.add(egui::Slider::new(&mut self.settings.batch_size, 1..=20));
                ui.end_row();
                ui.label(t("conc"));
                ui.add(egui::Slider::new(&mut self.settings.concurrency, 1..=8));
                ui.end_row();
                ui.label(t("blur"));
                ui.add(egui::Slider::new(&mut self.settings.blur_sensitivity, 0.5..=2.0).step_by(0.1).suffix("×"));
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.checkbox(&mut self.settings.reuse, t("reuse"));
            caption(ui, t("reuse_d"));
            ui.add_space(10.0);
            ui.label(text(t("policy"), 14.0, Weight::Semibold));
            egui::Grid::new("policy").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                let decisions = ["keep", "review", "delete"];
                let labels: Vec<String> = decisions.iter().map(|d| t(d)).collect();
                for cat in CATEGORIES {
                    ui.label(t(&format!("cat.{cat}")));
                    let cur =
                        self.settings.policy.get(*cat).and_then(|d| decisions.iter().position(|x| x == d)).unwrap_or(1);
                    if let Some(i) = segmented(ui, &labels, cur) {
                        self.settings.policy.insert(cat.to_string(), decisions[i].into());
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// The local model is not on this machine yet: offer to download it, show the progress.
    fn model_card(&mut self, app: &mut Shared, ui: &mut Ui, s: &crate::app::System) {
        let d = prefilter::download_state();
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if d.running {
                let f = if d.total > 0 { d.done as f32 / d.total as f32 } else { 0.0 };
                ui.label(text(tf("pf_getting", &[("p", &format!("{:.0} %", f * 100.0))]), 14.0, Weight::Semibold));
                progress_bar(ui, Some(f), 8.0);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            } else {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(text(t("pf_get"), 14.0, Weight::Semibold));
                        let size = format::bytes(s.prefilter["size"].as_i64().unwrap_or(0));
                        caption(
                            ui,
                            tf(
                                "pf_get_d",
                                &[("size", &size), ("dev", &s.prefilter["device"].as_str().unwrap_or("CPU"))],
                            ),
                        );
                        if let Some(e) = &d.error {
                            ui.label(
                                text(tf("pf_failed", &[("e", e)]), 12.5, Weight::Regular)
                                    .color(palette(ui.ctx()).delete),
                            );
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &format!("{}  {}", ph::DOWNLOAD_SIMPLE, t("pf_get")), true).clicked() {
                            prefilter::start_download();
                        }
                    });
                });
            }
        });
        // the download just finished: read the model status again
        if !d.running && d.done > 0 && d.error.is_none() && prefilter::downloaded() {
            app.refresh_system(ui.ctx());
        }
    }

    fn launch(&mut self, app: &mut Shared) {
        self.starting = true;
        let mut settings = self.settings.clone();
        if let Err(e) = settings.validate() {
            app.toast(format!("{e:#}"), true);
            self.starting = false;
            return;
        }
        app.prefs.last = Some(settings.clone());
        app.prefs.save();
        match app.jobs.create(settings, crate::i18n::lang()) {
            Ok(job) => app.go = Some(Screen::Job(Box::new(job::JobView::new(&job.id)))),
            Err(e) => {
                app.toast(format!("{e:#}"), true);
                self.starting = false;
            }
        }
    }
}
