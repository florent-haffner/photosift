//! The full-size viewer, driven by the keyboard.

use egui::{Align, Color32, CornerRadius, Key, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, vec2};
use egui_phosphor::regular as ph;

use crate::app::Shared;
use crate::fonts::{Weight, font, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::theme::{decision_color, palette};
use crate::thumbs;
use crate::widgets::{caption, secondary_button};

use super::*;

impl Review {
    pub(super) fn viewer_ui(&mut self, app: &mut Shared, ui: &mut Ui) {
        let Some(i) = self.viewer else { return };
        let Some(item) = self.items.get(i).cloned() else {
            self.viewer = None;
            return;
        };
        let p = palette(ui.ctx());
        let (mut close, mut decide) = (false, None);
        let keys = ui.input(|inp| {
            (
                inp.key_pressed(Key::ArrowLeft),
                inp.key_pressed(Key::ArrowRight),
                inp.key_pressed(Key::K),
                inp.key_pressed(Key::D),
                inp.key_pressed(Key::Escape),
            )
        });
        if keys.0 && i > 0 {
            self.viewer = Some(i - 1);
        }
        if keys.1 && i + 1 < self.items.len() {
            self.viewer = Some(i + 1);
        }
        if keys.2 {
            decide = Some(Some("keep"));
        }
        if keys.3 {
            decide = Some(Some("delete"));
        }
        let screen = ui.ctx().content_rect();
        let size = vec2((screen.width() - 80.0).min(1300.0), (screen.height() - 120.0).min(820.0));
        let modal = egui::Modal::new(egui::Id::unique("viewer"))
            .frame(egui::Frame::new().fill(p.surface).corner_radius(CornerRadius::same(18)))
            .show(ui.ctx(), |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                ui.horizontal_top(|ui| {
                    let pic = vec2(size.x - 340.0, size.y);
                    let (rect, _) = ui.allocate_exact_size(pic, Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius { nw: 18, sw: 18, ne: 0, se: 0 }, Color32::BLACK);
                    let tex = app
                        .thumbs
                        .get(ui.ctx(), thumbs::file(&self.root, item.id, true))
                        .or_else(|| app.thumbs.get(ui.ctx(), thumbs::file(&self.root, item.id, false)));
                    if let Some(tex) = tex {
                        let ts = tex.size_vec2();
                        let scale = (rect.width() / ts.x).min(rect.height() / ts.y);
                        let r = Rect::from_center_size(rect.center(), ts * scale);
                        ui.painter().image(
                            tex.id(),
                            r,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else if item.kind == "video" {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            ph::FILM_STRIP,
                            font(60.0, Weight::Regular),
                            Color32::WHITE,
                        );
                    }
                    for (glyph, at, enabled, target) in [
                        (ph::CARET_LEFT, rect.left_center() + vec2(30.0, 0.0), i > 0, i.wrapping_sub(1)),
                        (ph::CARET_RIGHT, rect.right_center() - vec2(30.0, 0.0), i + 1 < self.items.len(), i + 1),
                    ] {
                        if !enabled {
                            continue;
                        }
                        let r = Rect::from_center_size(at, vec2(42.0, 42.0));
                        let resp = ui.interact(r, ui.scope_id().with(("nav", glyph)), Sense::click());
                        ui.painter().circle_filled(
                            at,
                            21.0,
                            Color32::from_white_alpha(if resp.hovered() { 60 } else { 34 }),
                        );
                        ui.painter().text(
                            at,
                            egui::Align2::CENTER_CENTER,
                            glyph,
                            font(20.0, Weight::Regular),
                            Color32::WHITE,
                        );
                        if resp.clicked() {
                            self.viewer = Some(target);
                        }
                    }
                    ui.vertical(|ui| {
                        egui::Frame::new().inner_margin(Margin::same(18)).show(ui, |ui| {
                            ui.set_width(300.0);
                            ui.horizontal(|ui| {
                                crate::widgets::chip(
                                    ui,
                                    &t(&format!("{}_s", item.decision)),
                                    decision_color(&p, &item.decision),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if crate::widgets::icon_button(ui, ph::X, &t("cancel")).clicked() {
                                        close = true;
                                    }
                                });
                            });
                            ui.label(text(t(&format!("cat.{}", item.category)), 20.0, Weight::Semibold));
                            if !item.ai_caption.is_empty() {
                                caption(ui, &item.ai_caption);
                            }
                            if !item.ai_reason.is_empty() {
                                let who = if item.verdict_source.as_deref().is_some_and(|s| s.starts_with("local")) {
                                    t("local_sort")
                                } else {
                                    t("ai_says")
                                };
                                egui::Frame::new()
                                    .fill(p.accent_soft)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(format!("{who} · {}", item.ai_reason)).size(13.0));
                                    });
                            }
                            if !item.heur_reason.is_empty() && item.heur_reason != item.ai_reason {
                                caption(ui, format!("{} · {}", t("local_says"), item.heur_reason));
                            }
                            if item.dup_best_id.is_some() {
                                caption(ui, format!("{}  {} — {}", ph::COPY, t("kept_copy"), t("kept_copy_d")));
                            }
                            if item.has_raw {
                                caption(ui, format!("RAW  {}", t("raw_pair")));
                            }
                            if item.has_live {
                                caption(ui, format!("{}  {}", ph::APERTURE, t("live_pair")));
                            }
                            ui.add_space(8.0);
                            egui::Grid::new("facts").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                                let mut fact = |k: &str, v: String| {
                                    ui.label(RichText::new(t(k)).size(12.5).color(p.faint));
                                    ui.add(egui::Label::new(RichText::new(v).size(12.5)).wrap());
                                    ui.end_row();
                                };
                                fact("file", item.rel.clone());
                                fact("taken", item.taken_at.as_deref().map(format::date).unwrap_or_else(|| "—".into()));
                                fact("date_from", t(&format!("date_src.{}", item.date_source)));
                                fact("size", format!("{}×{} · {}", item.width, item.height, format::bytes(item.size)));
                                if !item.camera.is_empty() {
                                    fact("camera", item.camera.clone());
                                }
                                if let Some(s) = item.sharpness {
                                    fact("sharp", format!("{s:.0}"));
                                }
                                if let Some(editor) = editor_facts(&item) {
                                    let name = item.xmp_tool.clone().unwrap_or_else(|| t("editor"));
                                    ui.label(RichText::new(name).size(12.5).color(p.faint));
                                    ui.add(egui::Label::new(RichText::new(editor).size(12.5)).wrap());
                                    ui.end_row();
                                }
                            });
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                let keep = item.decision == "keep";
                                if ui
                                    .add(decision_button(&format!("{}  {}  K", ph::CHECK, t("keep")), keep, p.keep))
                                    .clicked()
                                {
                                    decide = Some(Some("keep"));
                                }
                                if ui
                                    .add(decision_button(
                                        &format!("{}  {}  D", ph::X, t("delete")),
                                        item.decision == "delete",
                                        p.delete,
                                    ))
                                    .clicked()
                                {
                                    decide = Some(Some("delete"));
                                }
                            });
                            if item.user_decision.is_some() && secondary_button(ui, "", &t("reset")).clicked() {
                                decide = Some(None);
                            }
                            ui.add_space(6.0);
                            if ui.link(format!("{}  {}", ph::ARROW_SQUARE_OUT, t("open_file"))).clicked()
                                && let Ok(path) = self.ctx.source.path(&item.rel)
                            {
                                let _ = photosift_core::tools::open(&path);
                            }
                        });
                    });
                });
            });
        if modal.should_close() || keys.4 {
            close = true;
        }
        if let Some(d) = decide {
            self.decide(app, &[item.id], d);
            // the item leaves this tab: the same position shows the next one
            self.reload();
            if self.items.is_empty() {
                close = true;
            } else {
                self.viewer = Some(i.min(self.items.len() - 1));
            }
        }
        if close {
            self.viewer = None;
        }
    }
}

pub(super) fn decision_button(label: &str, on: bool, color: Color32) -> egui::Button<'static> {
    egui::Button::new(text(label, 13.5, Weight::Semibold).color(if on { Color32::WHITE } else { color }))
        .fill(if on { color } else { color.gamma_multiply(0.12) })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(255))
        .min_size(vec2(0.0, 34.0))
}

/// What the photo editor's XMP says, in one line: stars or "rejected", edited, colour label.
fn editor_facts(item: &Item) -> Option<String> {
    let mut bits = vec![];
    match item.xmp_rating {
        Some(r) if r < 0 => bits.push(t("xmp_rejected")),
        Some(r) if r > 0 => bits.push(ph::STAR.repeat(r as usize)),
        _ => {}
    }
    if item.xmp_edited {
        bits.push(t("xmp_edited"));
    }
    if let Some(label) = &item.xmp_label {
        bits.push(tf("xmp_label", &[("label", label)]));
    }
    (!bits.is_empty()).then(|| bits.join(" · "))
}
