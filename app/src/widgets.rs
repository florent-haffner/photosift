//! The building blocks of every screen: glass cards, buttons, chips, segmented controls, progress bars.

use egui::{Align2, Color32, CornerRadius, Margin, Rect, Response, Sense, Shadow, Stroke, StrokeKind, Ui, vec2};

use crate::fonts::{Weight, font, text};
use crate::theme::{gradient_rect, palette};

/// Rounded translucent surface used for every block of content.
pub fn card(ui: &Ui) -> egui::Frame {
    let p = palette(ui.ctx());
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(p.glass)
        .stroke(Stroke::new(1.0, if dark { p.highlight } else { p.border }))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(20))
        .shadow(if dark { Shadow::NONE } else { Shadow { offset: [0, 8], blur: 26, spread: 0, color: p.shadow } })
}

/// The main action: a pill filled with the warm gradient.
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let p = palette(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font(14.0, Weight::Semibold), Color32::WHITE);
    let size = vec2(galley.size().x + 40.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hover = ui.ctx().animate_bool_responsive(resp.id, enabled && resp.hovered());
    if enabled {
        crate::theme::gradient_pill(ui.painter(), rect, &p, 1.0 + 0.12 * hover);
    } else {
        ui.painter().rect_filled(rect, CornerRadius::same(19), p.faint.gamma_multiply(0.5));
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

pub fn secondary_button(ui: &mut Ui, glyph: &str, label: &str) -> Response {
    let label = if glyph.is_empty() { label.to_owned() } else { format!("{glyph}  {label}") };
    ui.add(
        egui::Button::new(text(label, 13.5, Weight::Medium))
            .corner_radius(CornerRadius::same(255))
            .min_size(vec2(0.0, 34.0)),
    )
}

pub fn danger_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let p = palette(ui.ctx());
    ui.add_enabled(
        enabled,
        egui::Button::new(text(label, 13.5, Weight::Semibold).color(Color32::WHITE))
            .fill(if enabled { p.delete } else { p.faint })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(255))
            .min_size(vec2(0.0, 34.0)),
    )
}

/// Frameless icon button with a hover background.
pub fn icon_button(ui: &mut Ui, glyph: &str, tooltip: &str) -> Response {
    let p = palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let t = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    if t > 0.0 {
        ui.painter().rect_filled(rect, CornerRadius::same(9), p.surface_hover.gamma_multiply(t));
    }
    let color = if resp.hovered() { p.text } else { p.muted };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, font(17.0, Weight::Regular), color);
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, if tooltip.is_empty() { glyph } else { tooltip })
    });
    if tooltip.is_empty() { resp } else { resp.on_hover_text(tooltip) }
}

/// A small coloured label: a category, a status.
pub fn chip(ui: &mut Ui, label: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font(11.5, Weight::Semibold), color);
    let size = galley.size() + vec2(16.0, 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(255), color.gamma_multiply(0.16));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// The same chip painted at a position (on top of a thumbnail), on a dark translucent pill.
pub fn overlay_chip(painter: &egui::Painter, at: egui::Pos2, label: &str) -> Rect {
    let galley = painter.layout_no_wrap(label.to_owned(), font(11.0, Weight::Semibold), Color32::WHITE);
    let rect = Rect::from_min_size(at, galley.size() + vec2(14.0, 7.0));
    painter.rect_filled(rect, CornerRadius::same(255), Color32::from_black_alpha(140));
    painter.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
    rect
}

/// Segmented control. Returns the index clicked.
pub fn segmented(ui: &mut Ui, labels: &[String], selected: usize) -> Option<usize> {
    let p = palette(ui.ctx());
    let mut clicked = None;
    egui::Frame::new().fill(p.surface_hover).corner_radius(CornerRadius::same(11)).inner_margin(Margin::same(3)).show(
        ui,
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // inside a right-to-left row, add the segments in reverse so they read left to right
            let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
            let order: Vec<usize> = if rtl { (0..labels.len()).rev().collect() } else { (0..labels.len()).collect() };
            ui.horizontal(|ui| {
                for i in order {
                    let label = &labels[i];
                    let on = i == selected;
                    let weight = if on { Weight::Semibold } else { Weight::Medium };
                    let b = egui::Button::new(text(label, 13.0, weight).color(if on { p.text } else { p.muted }))
                        .fill(if on { p.surface } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(9))
                        .min_size(vec2(0.0, 28.0));
                    if ui.add(b).clicked() {
                        clicked = Some(i);
                    }
                }
            });
        },
    );
    clicked
}

/// A large selectable option: title and description, highlighted when chosen.
pub fn choice(ui: &mut Ui, on: bool, enabled: bool, title: &str, description: &str, width: f32) -> Response {
    let p = palette(ui.ctx());
    let stroke = if on { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.border) };
    let fill = if on { p.accent_soft } else { p.surface };
    let inner = egui::Frame::new()
        .fill(fill.gamma_multiply(if enabled { 1.0 } else { 0.5 }))
        .stroke(stroke)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.vertical(|ui| {
                ui.set_min_height(54.0);
                let c = if enabled { p.text } else { p.faint };
                ui.label(text(title, 14.0, Weight::Semibold).color(c));
                ui.add(
                    egui::Label::new(text(description, 12.5, Weight::Regular).color(if enabled {
                        p.muted
                    } else {
                        p.faint
                    }))
                    .wrap(),
                );
            });
        });
    let resp = ui.interact(
        inner.response.rect,
        inner.response.id.with("choice"),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    if enabled && resp.hovered() {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(14),
            Stroke::new(1.0, p.accent.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
    }
    resp
}

/// A thin rounded progress bar; `None` = indeterminate (animated).
pub fn progress_bar(ui: &mut Ui, fraction: Option<f32>, height: f32) {
    let p = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let r = CornerRadius::same((height / 2.0) as u8);
    ui.painter().rect_filled(rect, r, p.surface_hover);
    let fill = match fraction {
        Some(f) => Rect::from_min_size(rect.min, vec2(rect.width() * f.clamp(0.0, 1.0), height)),
        None => {
            let t = (ui.input(|i| i.time) as f32 * 0.6).fract();
            let w = rect.width() * 0.3;
            let x = rect.left() - w + (rect.width() + w) * t;
            ui.ctx().request_repaint();
            Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, height)).intersect(rect)
        }
    };
    if fill.width() > 0.5 {
        let painter = ui.painter().with_clip_rect(fill);
        gradient_rect(&painter, rect, &p, 1.0);
    }
}

/// Figure + label in a small glass tile.
pub fn stat(ui: &mut Ui, value: &str, label: &str, color: Color32, width: f32) {
    let p = palette(ui.ctx());
    card(ui).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(width - 32.0);
        ui.vertical(|ui| {
            ui.label(text(value, 24.0, Weight::Bold).color(color));
            ui.label(text(label, 12.5, Weight::Regular).color(p.muted));
        });
    });
}

pub fn caption(ui: &mut Ui, s: impl Into<String>) -> Response {
    let p = palette(ui.ctx());
    ui.label(text(s, 12.5, Weight::Regular).color(p.muted))
}

/// A thin labelled bar: share of a folder, of a category.
pub fn bar_row(ui: &mut Ui, label: &str, value: &str, fraction: f32) {
    let p = palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(140.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(140.0);
            ui.add(egui::Label::new(text(label, 12.5, Weight::Regular)).truncate());
        });
        let w = (ui.available_width() - 60.0).max(40.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(3), p.surface_hover);
        let fill = Rect::from_min_size(rect.min, vec2(rect.width() * fraction.clamp(0.0, 1.0), rect.height()));
        let painter = ui.painter().with_clip_rect(fill);
        gradient_rect(&painter, rect, &p, 1.0);
        ui.label(text(value, 12.0, Weight::Medium).color(p.muted));
    });
}
