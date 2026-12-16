//! Step 1: which library, on this computer, a drive or a network share.

use std::time::Instant;

use egui::{RichText, Ui};
use egui_phosphor::regular as ph;
use photosift_core::places;

use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::state::Shared;
use crate::theme::palette;
use crate::widgets::{caption, primary_button, secondary_button, segmented};

use super::*;

impl Wizard {
    pub(super) fn source(&mut self, app: &mut Shared, ui: &mut Ui) {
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
                for place in places::places() {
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
                        places::list_dir(&self.settings.path).ok().and_then(|v| v["media_here"].as_u64()).unwrap_or(0)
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
                    match places::mount_share(&self.host, &self.share) {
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
}
