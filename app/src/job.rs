//! One cleanup: its progress while it works, then the review, then the result (with undo).

use std::time::{Duration, Instant};

use egui::{Align, Layout, RichText, Ui};
use egui_phosphor::regular as ph;
use serde_json::Value;

use crate::app::{Screen, Shared};
use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::review::Review;
use crate::theme::palette;
use crate::theme::status_color;
use crate::widgets::{
    bar_row, caption, card, chip, danger_button, primary_button, progress_bar, secondary_button, stat,
};

/// The steps shown on the timeline: the pipeline's, without the review pause.
fn steps() -> impl Iterator<Item = &'static &'static str> {
    photosift_core::pipeline::STEPS.iter().filter(|s| **s != "review")
}

pub struct JobView {
    pub id: String,
    summary: Value,
    polled: Option<Instant>,
    review: Option<Review>,
    confirm_remove: bool,
}

impl JobView {
    pub fn new(id: &str) -> Self {
        Self { id: id.to_string(), summary: Value::Null, polled: None, review: None, confirm_remove: false }
    }

    /// Open the viewer on the first item shown (screenshots). True once done.
    pub fn open_first_item(&mut self) -> bool {
        self.review.as_mut().is_some_and(|r| r.open_first())
    }

    fn status(&self) -> &str {
        self.summary["status"].as_str().unwrap_or("")
    }

    fn working(&self) -> bool {
        matches!(self.status(), "running" | "applying")
    }

    /// Read the job again: every half second while it works, else when asked.
    fn poll(&mut self, app: &Shared, force: bool) {
        let due = self.polled.is_none_or(|t| t.elapsed() > Duration::from_millis(500));
        if !(force || (self.working() && due) || self.polled.is_none()) {
            return;
        }
        if let Ok(job) = app.jobs.get(&self.id) {
            let before = self.status().to_string();
            self.summary = app.jobs.summary(&job);
            if before != self.status() {
                self.review = None;
            }
        }
        self.polled = Some(Instant::now());
    }

    pub fn ui(&mut self, app: &mut Shared, ui: &mut Ui) {
        self.poll(app, false);
        if self.working() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if self.summary.is_null() {
            ui.label(t("err"));
            return;
        }
        self.header(app, ui);
        ui.add_space(10.0);
        match self.status() {
            "review" => {
                if self.review.is_none() {
                    match app.jobs.get(&self.id).and_then(|j| app.jobs.context(&j)) {
                        Ok(ctx) => {
                            self.review = Some(Review::new(
                                ctx,
                                &app.jobs.get(&self.id).map(|j| j.root.clone()).unwrap_or_default(),
                            ))
                        }
                        Err(e) => {
                            ui.label(format!("{e:#}"));
                            return;
                        }
                    }
                }
                let review = self.review.as_mut().unwrap();
                if review.ui(app, ui, &self.id) {
                    self.poll(app, true);
                }
            }
            "done" | "undone" => self.done(app, ui),
            _ => {
                if app.ffmpeg_missing() {
                    ui.label(
                        text(format!("{}  {}", ph::INFO, t("ffmpeg_missing")), 13.0, Weight::Regular)
                            .color(palette(ui.ctx()).review),
                    );
                }
                self.progress(ui)
            }
        }
    }

    fn header(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let label = self.summary["label"].as_str().unwrap_or("").to_string();
        let status = self.status().to_string();
        ui.horizontal(|ui| {
            if crate::widgets::icon_button(ui, ph::ARROW_LEFT, &t("back")).clicked() {
                app.go = Some(Screen::Home);
            }
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(text(format::folder_name(&label), 22.0, Weight::Semibold));
                    chip(ui, &t(&format!("status_{status}")), status_color(&p, &status));
                });
                let when = format::date(self.summary["created"].as_str().unwrap_or(""));
                ui.add(
                    egui::Label::new(RichText::new(format!("{label}  ·  {when}")).size(12.0).color(p.faint)).truncate(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.working() {
                    if secondary_button(ui, ph::STOP, &t("stop")).clicked() {
                        let _ = app.jobs.cancel(&self.id);
                    }
                } else {
                    if secondary_button(ui, ph::TRASH_SIMPLE, &t("remove")).clicked() {
                        self.confirm_remove = true;
                    }
                    if matches!(status.as_str(), "cancelled" | "interrupted" | "error")
                        && primary_button(ui, &format!("{}  {}", ph::ARROW_CLOCKWISE, t("resume")), true).clicked()
                    {
                        match app.jobs.resume(&self.id) {
                            Ok(()) => self.poll(app, true),
                            Err(e) => app.toast(format!("{e:#}"), true),
                        }
                    }
                }
            });
        });
        if self.confirm_remove {
            let mut close = false;
            egui::Modal::new(egui::Id::unique("remove-job")).show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.label(text(t("remove"), 17.0, Weight::Semibold));
                ui.label(t("confirm_remove"));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if danger_button(ui, &t("remove"), true).clicked() {
                        match app.jobs.delete(&self.id) {
                            Ok(()) => {
                                app.toast(t("removed"), false);
                                app.go = Some(Screen::Home);
                            }
                            Err(e) => app.toast(format!("{e:#}"), true),
                        }
                        close = true;
                    }
                    if secondary_button(ui, "", &t("cancel")).clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.confirm_remove = false;
            }
        }
    }

    fn progress(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let s = &self.summary;
        let pr = &s["progress"];
        let step = pr["step"].as_str().unwrap_or("");
        let finished: Vec<&str> =
            s["finished_steps"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let (done, total) = (pr["done"].as_i64().unwrap_or(0), pr["total"].as_i64().unwrap_or(0));
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let n = steps().count() as f32;
                let w = (ui.available_width() - (n - 1.0) * 8.0) / n;
                ui.horizontal(|ui| {
                    for st in steps() {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            let state = if finished.contains(st) {
                                Some(1.0)
                            } else if *st == step {
                                Some(if total > 0 { (done as f32 / total as f32).max(0.05) } else { 0.05 })
                            } else {
                                Some(0.0)
                            };
                            progress_bar(ui, state, 5.0);
                            let c = if finished.contains(st) || *st == step { p.text } else { p.faint };
                            ui.label(text(t(&format!("st_{st}")), 12.5, Weight::Medium).color(c));
                        });
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(text(pr["message"].as_str().unwrap_or("…"), 15.0, Weight::Semibold));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut right = if total > 0 {
                            format!("{} / {}", format::num(done), format::num(total))
                        } else {
                            String::new()
                        };
                        if let Some(eta) = pr["eta_s"].as_f64() {
                            right.push_str(&format!("  ·  {}", tf("eta", &[("t", &format::duration(eta))])));
                        }
                        caption(ui, right);
                    });
                });
                let running = self.working();
                progress_bar(
                    ui,
                    if total > 0 {
                        Some(done as f32 / total as f32)
                    } else if running {
                        None
                    } else {
                        Some(0.0)
                    },
                    8.0,
                );
                if let Some(err) = s["error"].as_str() {
                    ui.add_space(6.0);
                    ui.label(text(format!("{}  {err}", ph::WARNING), 13.0, Weight::Medium).color(p.delete));
                }
            });
            ui.add_space(12.0);
            let half = (ui.available_width() / 2.0 - 22.0).floor();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                card(ui).show(ui, |ui| {
                    ui.set_width(half - 40.0);
                    ui.vertical(|ui| {
                        ui.label(text(t("structure"), 16.0, Weight::Semibold));
                        let st = &s["structure"];
                        if st.is_object() {
                            let k = |n: &str| st["kinds"][n].as_i64().unwrap_or(0);
                            let bytes = s["inventory"]["bytes"].as_i64().unwrap_or(0);
                            let w = (half - 40.0 - 3.0 * 8.0) / 4.0;
                            ui.horizontal(|ui| {
                                stat(ui, &format::num(k("image")), &t("images"), p.text, w);
                                stat(ui, &format::num(k("video")), &t("videos_n"), p.text, w);
                                stat(ui, &format::num(k("raw")), "RAW", p.text, w);
                                stat(ui, &format::bytes(bytes), &t("files"), p.text, w);
                            });
                            ui.horizontal_wrapped(|ui| {
                                for pat in st["patterns"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                                    chip(ui, &t(&format!("patterns.{pat}")), p.accent);
                                }
                            });
                            ui.add_space(4.0);
                            caption(ui, t("folders"));
                            let folders = st["folders"].as_array().cloned().unwrap_or_default();
                            let max = folders.iter().filter_map(|f| f["media"].as_i64()).max().unwrap_or(1).max(1);
                            for f in folders.iter().filter(|f| f["media"].as_i64().unwrap_or(0) > 0).take(8) {
                                let n = f["media"].as_i64().unwrap_or(0);
                                bar_row(ui, f["name"].as_str().unwrap_or(""), &format::num(n), n as f32 / max as f32);
                            }
                        } else {
                            progress_bar(ui, None, 4.0);
                        }
                    });
                });
                card(ui).show(ui, |ui| {
                    ui.set_width(half - 40.0);
                    ui.vertical(|ui| {
                        ui.label(text(t("log"), 16.0, Weight::Semibold));
                        egui::ScrollArea::vertical().max_height(320.0).stick_to_bottom(true).show(ui, |ui| {
                            for line in s["logs"].as_array().into_iter().flatten() {
                                {
                                    let time = line["t"].as_str().unwrap_or("").get(11..19).unwrap_or("");
                                    let mut job = egui::text::LayoutJob::default();
                                    let mono = egui::TextFormat {
                                        font_id: egui::FontId::monospace(11.5),
                                        color: p.faint,
                                        ..Default::default()
                                    };
                                    let body = egui::TextFormat {
                                        font_id: egui::FontId::proportional(12.5),
                                        color: p.text,
                                        ..Default::default()
                                    };
                                    job.append(&format!("{time}  "), 0.0, mono);
                                    job.append(line["msg"].as_str().unwrap_or(""), 0.0, body);
                                    ui.add(egui::Label::new(job).wrap());
                                }
                            }
                        });
                    });
                });
            });
        });
    }

    fn done(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let s = self.summary.clone();
        let r = &s["result"];
        let undone = self.status() == "undone";
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                let glyph = if undone { ph::ARROW_COUNTER_CLOCKWISE } else { ph::SPARKLE };
                ui.label(text(glyph, 44.0, Weight::Regular).color(p.accent));
                ui.label(text(t("done_t"), 28.0, Weight::Bold));
                let n = r["trashed"].as_i64().unwrap_or(0) + r["deleted"].as_i64().unwrap_or(0);
                ui.label(
                    text(
                        if undone {
                            tf("undo_done", &[("n", &s["undo"]["restored"].as_i64().unwrap_or(0))])
                        } else {
                            tf(
                                "done_d",
                                &[
                                    ("n", &format::num(n)),
                                    ("s", &format::bytes(r["freed_bytes"].as_i64().unwrap_or(0))),
                                ],
                            )
                        },
                        16.0,
                        Weight::Regular,
                    )
                    .color(p.muted),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let width = 420.0;
                    ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                    if !undone
                        && r["mode"] == "trash"
                        && secondary_button(ui, ph::ARROW_COUNTER_CLOCKWISE, &t("undo")).clicked()
                    {
                        match app.jobs.undo(&self.id) {
                            Ok(u) => {
                                app.toast(tf("undo_done", &[("n", &u["restored"])]), false);
                                self.poll(app, true);
                            }
                            Err(e) => app.toast(format!("{e:#}"), true),
                        }
                    }
                    if let Some(path) = s["backup"]["path"].as_str()
                        && secondary_button(ui, ph::ARCHIVE, &t("backup_at")).clicked()
                    {
                        let _ = photosift_core::tools::reveal(std::path::Path::new(path));
                    }
                    if primary_button(ui, &t("new_cleanup"), true).clicked() {
                        app.go = Some(Screen::New(Box::new(crate::wizard::Wizard::new(app))));
                    }
                });
            });
            ui.add_space(10.0);
        });
    }
}
