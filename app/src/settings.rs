//! Settings: how PhotoSift reaches Claude (subscription or API key), updates from GitHub, and About. Changes are
//! saved at once.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{Align, Layout, Ui};
use egui_phosphor::regular as ph;
use photosift_core::config::data_dir;
use photosift_core::update::{self, Kind, Release};
use photosift_core::vision::{self, Mode};

use crate::app::{Shared, System};
use crate::fonts::{Weight, text};
use crate::i18n::{self, t, tf};
use crate::theme::palette;
use crate::widgets::{caption, card, chip, choice, danger_button, primary_button, progress_bar, secondary_button};

/// Where an update stands. Shared with the thread that checks, downloads and installs it.
#[derive(Clone, Debug, Default)]
pub enum Job {
    #[default]
    Idle,
    Checking,
    Downloading(f32),
    Installing,
    /// Installed: restart into this.
    Ready(PathBuf),
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct UpdateState {
    /// The newer release found, if any.
    pub release: Option<Release>,
    /// GitHub answered at least once since launch.
    pub checked: bool,
    pub job: Job,
}

/// The update state and the background work behind it.
#[derive(Clone, Default)]
pub struct Updates(Arc<Mutex<UpdateState>>);

impl Updates {
    pub fn get(&self) -> UpdateState {
        self.0.lock().unwrap().clone()
    }

    fn set(&self, f: impl FnOnce(&mut UpdateState)) {
        f(&mut self.0.lock().unwrap());
    }

    /// Ask GitHub, in the background. Local builds are never offered an update.
    pub fn check(&self, ctx: &egui::Context) {
        if !update::is_release_build() || matches!(self.get().job, Job::Checking | Job::Downloading(_)) {
            return;
        }
        self.set(|s| s.job = Job::Checking);
        let (me, ctx) = (self.clone(), ctx.clone());
        std::thread::spawn(move || {
            let answer = update::check();
            me.set(|s| match answer {
                Ok(r) => {
                    s.release = r;
                    s.checked = true;
                    s.job = Job::Idle;
                }
                Err(e) => s.job = Job::Failed(format!("{e:#}")),
            });
            ctx.request_repaint();
        });
    }

    /// Download, verify and install the release found, in the background.
    fn install(&self, ctx: &egui::Context) {
        let Some(release) = self.get().release else { return };
        self.set(|s| s.job = Job::Downloading(0.0));
        let (me, ctx) = (self.clone(), ctx.clone());
        std::thread::spawn(move || {
            let kind = Kind::current();
            let mut progress = |f: f32| {
                me.set(|s| s.job = Job::Downloading(f));
                ctx.request_repaint();
            };
            let done = update::fetch(release.version, &kind, &mut progress).and_then(|file| {
                me.set(|s| s.job = Job::Installing);
                ctx.request_repaint();
                update::install(&file, &kind)
            });
            me.set(|s| s.job = done.map_or_else(|e| Job::Failed(format!("{e:#}")), Job::Ready));
            ctx.request_repaint();
        });
    }
}

/// The settings screen; what is being typed stays here.
#[derive(Default)]
pub struct SettingsView {
    key: String,
    key_error: Option<String>,
}

/// Title of a settings block.
fn block_title(ui: &mut Ui, title: &str) {
    let p = palette(ui.ctx());
    ui.add_space(18.0);
    ui.label(text(title, 11.5, Weight::Semibold).color(p.muted));
    ui.add_space(6.0);
}

/// A setting: label and explanation on the left, its control on the right.
fn row<R>(ui: &mut Ui, label: &str, hint: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.set_max_width((ui.available_width() - 260.0).max(220.0));
            ui.label(text(label, 13.5, Weight::Medium));
            if !hint.is_empty() {
                ui.add(egui::Label::new(text(hint, 12.0, Weight::Regular).color(palette(ui.ctx()).muted)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control).inner
    })
    .inner
}

fn separator(ui: &mut Ui) {
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
}

/// A reason from the core (English), in the interface's language.
fn reason(status: &serde_json::Value) -> String {
    photosift_core::i18n::tr(i18n::lang(), status["reason"].as_str().unwrap_or(""), &[])
}

fn open_url(url: &str) {
    let _ = photosift_core::tools::open(std::path::Path::new(url));
}

impl SettingsView {
    pub fn ui(&mut self, app: &mut Shared, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("settings").auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(820.0));
            ui.add_space(14.0);
            ui.label(text(t("settings"), 30.0, Weight::Bold));
            block_title(ui, &t("set_claude").to_uppercase());
            self.claude(app, ui);
            block_title(ui, &t("set_updates").to_uppercase());
            updates(app, ui);
            block_title(ui, &t("set_about").to_uppercase());
            about(ui);
            ui.add_space(24.0);
        });
    }

    fn claude(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let mode = Mode::load();
        card(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(text(t("claude_how"), 13.5, Weight::Medium));
            caption(ui, t("claude_how_d"));
            ui.add_space(10.0);
            let w = ((ui.available_width() - 12.0) / 2.0).floor();
            let mut picked = None;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (m, title, desc) in
                    [(Mode::Subscription, t("mode_sub"), t("mode_sub_d")), (Mode::Api, t("mode_api"), t("mode_api_d"))]
                {
                    let r = choice(ui, mode == m, true, &title, &desc, w);
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, mode == m, &title));
                    if r.clicked() && mode != m {
                        picked = Some(m);
                    }
                }
            });
            if let Some(m) = picked {
                match m.save() {
                    Ok(()) => app.refresh_system(ui.ctx()),
                    Err(e) => app.toast(format!("{e:#}"), true),
                }
            }
            if mode == Mode::Unset {
                ui.add_space(8.0);
                ui.label(text(format!("{}  {}", ph::INFO, t("mode_unset")), 12.5, Weight::Regular).color(p.review));
                return;
            }
            separator(ui);
            let system = app.system();
            let status = system.as_ref().map(|s: &System| s.claude.clone());
            let (label, color, hint) = match &status {
                None => (t("checking"), p.muted, String::new()),
                Some(s) if s["ok"].as_bool().unwrap_or(false) => {
                    let who = match mode {
                        Mode::Api => tf("key_in_use", &[("key", &s["account"].as_str().unwrap_or(""))]),
                        _ => {
                            let plan = s["plan"].as_str().map(|p| format!(" · {p}")).unwrap_or_default();
                            format!("{}{plan}", s["account"].as_str().unwrap_or(""))
                        }
                    };
                    (t("claude_ok"), p.keep, who)
                }
                Some(s) => (t("claude_off"), p.review, reason(s)),
            };
            row(ui, &t("state"), &hint, |ui| {
                if secondary_button(ui, ph::ARROWS_CLOCKWISE, &t("recheck")).clicked() {
                    *app.system_slot() = None;
                    app.refresh_system(ui.ctx());
                }
                chip(ui, &format!("●  {label}"), color);
            });
            if mode == Mode::Subscription {
                if !status.as_ref().is_some_and(|s| s["ok"].as_bool().unwrap_or(false)) {
                    ui.add_space(4.0);
                    caption(ui, t("cli_help"));
                }
            } else {
                separator(ui);
                self.api_key(app, ui);
            }
        });
    }

    fn api_key(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let saved = vision::load_key();
        let hint = match &saved {
            Some(k) => tf("key_saved", &[("key", &vision::masked(k))]),
            None => t("key_none"),
        };
        row(ui, &t("api_key"), &hint, |ui| {
            if saved.is_some() && danger_button(ui, &t("key_delete"), true).clicked() {
                match vision::delete_key() {
                    Ok(()) => app.toast(t("key_deleted"), false),
                    Err(e) => app.toast(format!("{e:#}"), true),
                }
                app.refresh_system(ui.ctx());
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut self.key)
                .password(true)
                .hint_text(if saved.is_some() { t("key_replace") } else { "sk-ant-…".to_string() })
                .desired_width((ui.available_width() - 150.0).max(200.0));
            let r = ui.add(edit);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t("key_input")));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (primary_button(ui, &t("key_save"), !self.key.trim().is_empty()).clicked() || enter)
                && !self.key.trim().is_empty()
            {
                match vision::save_key(&self.key) {
                    Ok(()) => {
                        self.key.clear();
                        self.key_error = None;
                        app.toast(t("key_saved_toast"), false);
                        *app.system_slot() = None;
                        app.refresh_system(ui.ctx());
                    }
                    Err(e) => self.key_error = Some(photosift_core::i18n::tr(i18n::lang(), &e.to_string(), &[])),
                }
            }
        });
        if let Some(e) = &self.key_error {
            ui.label(text(format!("{}  {e}", ph::WARNING), 12.5, Weight::Regular).color(p.delete));
        }
        ui.add_space(6.0);
        caption(ui, tf("key_where", &[("file", &vision::key_file().display())]));
        caption(ui, tf("key_model", &[("model", &vision::DEFAULT_MODEL)]));
        if ui.link(text(t("key_console"), 12.5, Weight::Medium).color(p.accent)).clicked() {
            open_url("https://console.anthropic.com/settings/keys");
        }
    }
}

fn updates(app: &mut Shared, ui: &mut Ui) {
    let p = palette(ui.ctx());
    card(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let mut on = app.prefs.check_updates;
        row(ui, &t("upd_auto"), &t("upd_auto_d"), |ui| {
            if ui.checkbox(&mut on, "").on_hover_text(t("upd_auto")).changed() {
                app.prefs.check_updates = on;
                app.prefs.save();
            }
        });
        separator(ui);
        let state = app.updates.get();
        let version = tf("upd_installed", &[("v", &update::build_label())]);
        let manual = Kind::current() == Kind::Manual;
        let (label, hint) = match (&state.release, &state.job) {
            (Some(r), Job::Ready(_)) => (tf("upd_ready", &[("v", &r.version)]), t("upd_ready_d")),
            (Some(r), _) if manual => (tf("upd_available", &[("v", &r.version)]), tf("upd_manual", &[("v", &version)])),
            (Some(r), _) => (tf("upd_available", &[("v", &r.version)]), tf("upd_replace", &[("v", &version)])),
            (None, _) if !update::is_release_build() => (t("upd_dev"), tf("upd_dev_d", &[("v", &version)])),
            (None, Job::Checking) => (t("checking"), version),
            (None, _) if state.checked => (t("upd_latest"), version),
            (None, _) => (t("upd_unknown"), version),
        };
        row(ui, &label, &hint, |ui| match (&state.release, &state.job) {
            (Some(_), Job::Ready(launch)) => {
                if primary_button(ui, &format!("{}  {}", ph::ARROW_CLOCKWISE, t("upd_restart")), true).clicked() {
                    match update::relaunch(launch, &Kind::current()) {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => app.toast(format!("{e:#}"), true),
                    }
                }
            }
            (Some(_), Job::Downloading(f)) => {
                ui.spinner();
                ui.label(text(tf("upd_downloading", &[("pct", &format!("{:.0}", f * 100.0))]), 12.5, Weight::Medium));
            }
            (Some(_), Job::Installing) => {
                ui.spinner();
                ui.label(text(t("upd_installing"), 12.5, Weight::Medium));
            }
            (Some(r), _) => {
                if secondary_button(ui, "", &t("upd_notes")).clicked() {
                    open_url(&r.url());
                }
                if !manual
                    && primary_button(ui, &format!("{}  {}", ph::ARROW_CIRCLE_DOWN, t("upd_install")), true).clicked()
                {
                    app.updates.install(ui.ctx());
                }
            }
            (None, Job::Checking) => {
                ui.spinner();
            }
            (None, _) => {
                if update::is_release_build() && secondary_button(ui, ph::ARROWS_CLOCKWISE, &t("upd_check")).clicked() {
                    app.updates.check(ui.ctx());
                }
            }
        });
        if let Job::Downloading(f) = state.job {
            ui.add_space(6.0);
            progress_bar(ui, Some(f), 6.0);
        }
        if let Job::Failed(e) = &state.job {
            ui.add_space(4.0);
            ui.label(text(tf("upd_failed", &[("e", e)]), 12.5, Weight::Regular).color(p.delete));
        }
    });
}

fn about(ui: &mut Ui) {
    let p = palette(ui.ctx());
    card(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        row(ui, &format!("PhotoSift {}", update::build_label()), &t("about_d"), |ui| {
            if secondary_button(ui, ph::GITHUB_LOGO, "GitHub").clicked() {
                open_url(update::REPOSITORY);
            }
        });
        separator(ui);
        let dir = data_dir();
        row(ui, &t("data_dir"), &dir.display().to_string(), |ui| {
            if secondary_button(ui, ph::FOLDER_OPEN, &t("open")).clicked() {
                let _ = photosift_core::tools::open(&dir);
            }
        });
        ui.add_space(4.0);
        ui.label(text(t("license"), 12.0, Weight::Regular).color(p.faint));
    });
}
