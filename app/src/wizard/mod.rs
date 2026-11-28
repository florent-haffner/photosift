//! A new cleanup in three steps: the library, the backup, how Claude and the local model help.

use std::time::Instant;

use egui::{Align, Layout, Ui};
use egui_phosphor::regular as ph;
use photosift_core::config::JobSettings;

use crate::app::{Screen, Shared};
use crate::fonts::{Weight, text};
use crate::i18n::t;
use crate::job;
use crate::theme::palette;
use crate::widgets::{card, primary_button, secondary_button};

mod analysis;
mod backup;
mod source;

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
