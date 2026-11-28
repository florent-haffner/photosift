//! Home: what PhotoSift does, the button to start, the recent cleanups.

use egui::{Align, Color32, CornerRadius, Layout, Margin, RichText, Sense, Ui, vec2};
use egui_phosphor::regular as ph;

use crate::app::{Screen, Shared};
use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::t;
use crate::theme::{decision_color, palette};
use crate::widgets::{caption, card, chip, primary_button};
use crate::{job, wizard};

pub fn status_color(p: &crate::theme::Palette, status: &str) -> Color32 {
    match status {
        "review" => decision_color(p, "review"),
        "done" => p.keep,
        "error" => p.delete,
        "cancelled" | "interrupted" => p.faint,
        _ => p.accent,
    }
}

pub fn ui(app: &mut Shared, ui: &mut Ui) {
    let p = palette(ui.ctx());
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width(1240.0);
        ui.add_space(26.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() * 0.62).max(360.0));
                ui.label(text("PhotoSift", 46.0, Weight::Bold).color(p.accent));
                ui.label(text(t("tagline"), 40.0, Weight::Bold));
                ui.add_space(8.0);
                ui.label(text(t("lead"), 16.0, Weight::Regular).color(p.muted));
                ui.add_space(16.0);
                if primary_button(ui, &format!("{}  →", t("start")), true).clicked() {
                    app.go = Some(Screen::New(Box::new(wizard::Wizard::new(app))));
                }
                if let Some(s) = app.system()
                    && !s.claude_ok()
                {
                    ui.add_space(10.0);
                    ui.label(
                        text(format!("{}  {}", ph::WARNING, t("claude_help")), 13.0, Weight::Regular).color(p.review),
                    );
                }
            });
            hero_art(ui);
        });
        ui.add_space(28.0);
        let steps =
            [("how1", ph::ARCHIVE), ("how2", ph::CALENDAR_DOTS), ("how3", ph::SPARKLE), ("how4", ph::HAND_POINTING)];
        let w = ((ui.available_width() - 3.0 * 14.0) / 4.0).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for (i, (key, glyph)) in steps.iter().enumerate() {
                card(ui).show(ui, |ui| {
                    ui.set_width(w - 40.0);
                    ui.vertical(|ui| {
                        ui.set_min_height(86.0);
                        ui.label(text(format!("{glyph}  0{}", i + 1), 13.0, Weight::Medium).color(p.accent));
                        ui.label(text(t(key), 15.0, Weight::Semibold));
                        caption(ui, t(&format!("{key}d")));
                    });
                });
            }
        });
        ui.add_space(22.0);
        let full = ui.available_width();
        card(ui).show(ui, |ui| {
            ui.set_width(full - 40.0);
            ui.label(text(t("recent"), 19.0, Weight::Semibold));
            ui.add_space(6.0);
            let jobs = app.jobs.list();
            if jobs.is_empty() {
                caption(ui, t("none_yet"));
            }
            for job in jobs {
                let b = app.jobs.brief(&job);
                let label = b["label"].as_str().unwrap_or("").to_string();
                let status = b["status"].as_str().unwrap_or("").to_string();
                let row = egui::Frame::new()
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(full - 64.0);
                        ui.horizontal(|ui| {
                            ui.label(text(ph::FOLDER_SIMPLE, 20.0, Weight::Regular).color(p.accent));
                            ui.vertical(|ui| {
                                ui.label(text(format::folder_name(&label), 15.0, Weight::Semibold));
                                let when = format::date(b["created"].as_str().unwrap_or(""));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{when}   {label}")).size(12.0).color(p.faint),
                                    )
                                    .truncate(),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(text(ph::CARET_RIGHT, 16.0, Weight::Regular).color(p.faint));
                                chip(ui, &t(&format!("status_{status}")), status_color(&p, &status));
                            });
                        });
                    })
                    .response
                    .interact(Sense::click());
                if row.hovered() {
                    ui.painter().rect_filled(row.rect, CornerRadius::same(12), p.surface_hover.gamma_multiply(0.6));
                }
                if row.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    app.go = Some(Screen::Job(Box::new(job::JobView::new(&job.id))));
                }
            }
        });
        ui.add_space(30.0);
    });
}

/// Three tilted "photos" with their verdicts, in the warm palette.
fn hero_art(ui: &mut Ui) {
    let p = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 260.0), Sense::hover());
    let cards = [
        (-0.14, vec2(-120.0, 20.0), [p.accent.gamma_multiply(0.9), p.accent_2], t("cat.screenshot"), p.delete),
        (0.12, vec2(120.0, 26.0), [p.accent_2.gamma_multiply(0.8), p.accent_3], t("cat.blurry"), p.review),
        (0.0, vec2(0.0, 0.0), [p.accent, p.accent_3], t("cat.photo"), p.keep),
    ];
    let mut chips = vec![];
    for (angle, offset, [a, b], label, color) in cards {
        let center = rect.center() + offset;
        let size = vec2(150.0, 190.0);
        let (s, c) = (f32::sin(angle), f32::cos(angle));
        let rot = |v: egui::Vec2| center + vec2(v.x * c - v.y * s, v.x * s + v.y * c);
        let corners = [vec2(-size.x, -size.y), vec2(size.x, -size.y), vec2(size.x, size.y), vec2(-size.x, size.y)]
            .map(|v| rot(v / 2.0));
        let mut mesh = egui::epaint::Mesh::default();
        for (i, pt) in corners.iter().enumerate() {
            let col = if i == 0 || i == 3 { a } else { b };
            mesh.vertices.push(egui::epaint::Vertex { pos: *pt, uv: egui::epaint::WHITE_UV, color: col });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::Path(egui::epaint::PathShape::closed_line(
            corners.iter().map(|c| *c + vec2(0.0, 6.0)).collect(),
            egui::Stroke::new(10.0, Color32::from_black_alpha(18)),
        )));
        ui.painter().add(mesh);
        chips.push((rot(vec2(-size.x / 2.0 + 12.0, size.y / 2.0 - 34.0)), label, color));
    }
    for (at, label, color) in chips {
        let galley = ui.painter().layout_no_wrap(label, crate::fonts::font(12.0, Weight::Semibold), color);
        let r = egui::Rect::from_min_size(at, galley.size() + vec2(16.0, 8.0));
        ui.painter().rect_filled(r, CornerRadius::same(255), Color32::from_white_alpha(230));
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, color);
    }
}
