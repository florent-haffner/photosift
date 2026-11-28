//! Step 2: how the library is backed up before anything changes.

use egui::Ui;
use egui_phosphor::regular as ph;

use crate::fonts::{Weight, text};
use crate::i18n::t;
use crate::theme::palette;
use crate::widgets::{caption, choice, secondary_button};

use super::*;

impl Wizard {
    pub(super) fn backup(&mut self, ui: &mut Ui) {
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
}
