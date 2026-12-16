//! Step 3: what Claude and the local models do, and what to remove.

use egui::{Align, Layout, Ui, vec2};
use egui_phosphor::regular as ph;
use photosift_core::config::CATEGORIES;
use photosift_core::prefilter;

use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::state::Shared;
use crate::theme::palette;
use crate::widgets::{caption, card, choice, primary_button, progress_bar, segmented};

use super::*;

impl Wizard {
    pub(super) fn analysis(&mut self, app: &mut Shared, ui: &mut Ui) {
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
    pub(super) fn model_card(&mut self, app: &mut Shared, ui: &mut Ui, s: &crate::state::System) {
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
}
