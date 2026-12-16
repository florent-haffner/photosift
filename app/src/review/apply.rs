//! The dialog that applies the choices: trash or delete, re-filing, and an explicit confirmation.

use egui::{Align, Layout, RichText, Ui};
use serde_json::json;

use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::state::Shared;
use crate::theme::palette;
use crate::widgets::{danger_button, primary_button, secondary_button};

use super::*;

/// Every option starts off, and nothing happens until "I understand" is ticked.
#[derive(Default)]
pub(super) struct ApplyDialog {
    delete_forever: bool,
    reorganise: bool,
    review_as_delete: bool,
    understood: bool,
}

impl Review {
    pub(super) fn apply_ui(&mut self, app: &mut Shared, ui: &mut Ui, job_id: &str) -> bool {
        let p = palette(ui.ctx());
        let review_left = self.totals.review;
        let d = self.apply.as_mut().unwrap();
        let (mut close, mut started) = (false, false);
        egui::Modal::new(egui::Id::unique("apply")).show(ui.ctx(), |ui| {
            ui.set_width(520.0);
            ui.label(text(t("apply_t"), 20.0, Weight::Semibold));
            ui.add_space(8.0);
            for (forever, title, desc) in
                [(false, "apply_trash", "apply_trash_d"), (true, "apply_delete", "apply_delete_d")]
            {
                if crate::widgets::choice(ui, d.delete_forever == forever, true, &t(title), &t(desc), 520.0).clicked() {
                    d.delete_forever = forever;
                }
                ui.add_space(4.0);
            }
            ui.checkbox(&mut d.reorganise, t("reorg"));
            if review_left > 0 {
                ui.add_space(6.0);
                ui.label(tf("review_left", &[("n", &format::num(review_left))]));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut d.review_as_delete, false, t("keep"));
                    ui.radio_value(&mut d.review_as_delete, true, t("delete"));
                });
            }
            if d.delete_forever {
                ui.add_space(6.0);
                ui.checkbox(&mut d.understood, RichText::new(t("confirm_delete")).color(p.delete));
            }
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = !d.delete_forever || d.understood;
                let go = if d.delete_forever {
                    danger_button(ui, &t("confirm_apply"), ok).clicked()
                } else {
                    primary_button(ui, &t("confirm_apply"), true).clicked()
                };
                if go && ok {
                    let choice = json!({
                        "mode": if d.delete_forever { "delete" } else { "trash" },
                        "reorganise": d.reorganise,
                        "review_as": if d.review_as_delete { "delete" } else { "keep" },
                        "confirm_no_backup": d.understood,
                    });
                    match app.jobs.apply(job_id, &choice) {
                        Ok(()) => started = true,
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
            self.apply = None;
        }
        started
    }
}
