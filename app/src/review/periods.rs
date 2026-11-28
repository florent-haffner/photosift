//! The list of periods on the left, with what each one would free.

use egui::{Align, CornerRadius, Layout, Rect, Sense, Ui, vec2};
use egui_phosphor::regular as ph;

use crate::fonts::{Weight, font, text};
use crate::format;
use crate::i18n::t;
use crate::theme::palette;

use super::*;

impl Review {
    pub(super) fn periods_list(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let all = self.period.is_none();
            if period_row(ui, &t("all_periods"), self.totals.total, self.totals.delete, all, 0.0) {
                self.period = None;
                self.stale = true;
            }
            let mut year = String::new();
            for per in self.periods.clone() {
                let y = per.period.get(..4).unwrap_or(&per.period).to_string();
                let nested = per.period.len() > 4 && per.period != "unknown";
                if nested && y != year {
                    year = y.clone();
                    let n: i64 = self.periods.iter().filter(|q| q.period.starts_with(&y)).map(|q| q.total).sum();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(text(&y, 15.0, Weight::Bold));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(text(format::num(n), 12.0, Weight::Medium).color(p.faint));
                        });
                    });
                }
                let on = self.period.as_deref() == Some(per.period.as_str());
                let label = format::period(&per.period);
                if period_row(ui, &label, per.total, per.delete, on, if nested { 8.0 } else { 0.0 }) {
                    self.period = Some(per.period.clone());
                    self.stale = true;
                }
            }
        });
    }
}

pub(super) fn period_row(ui: &mut Ui, label: &str, total: i64, delete: i64, on: bool, indent: f32) -> bool {
    let p = palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if on || resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(9), if on { p.accent_soft } else { p.surface_hover });
    }
    let left = rect.left_center() + vec2(10.0 + indent, -4.0);
    ui.painter().text(
        left,
        egui::Align2::LEFT_CENTER,
        label,
        font(13.5, if on { Weight::Semibold } else { Weight::Regular }),
        p.text,
    );
    let right = if delete > 0 {
        format!("{} {} · {}", format::num(delete), ph::X, format::num(total))
    } else {
        format::num(total)
    };
    ui.painter().text(
        rect.right_center() + vec2(-10.0, -4.0),
        egui::Align2::RIGHT_CENTER,
        right,
        font(11.5, Weight::Medium),
        p.faint,
    );
    // share to delete, as a thin bar under the label
    let bar = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0 + indent, rect.bottom() - 8.0),
        vec2(rect.width() - 20.0 - indent, 3.0),
    );
    ui.painter().rect_filled(bar, CornerRadius::same(2), p.keep.gamma_multiply(0.6));
    if total > 0 && delete > 0 {
        let w = bar.width() * delete as f32 / total as f32;
        ui.painter().rect_filled(
            Rect::from_min_size(egui::pos2(bar.right() - w, bar.top()), vec2(w, 3.0)),
            CornerRadius::same(2),
            p.delete,
        );
    }
    resp.clicked()
}
