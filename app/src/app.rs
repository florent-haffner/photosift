//! The window: ambient background, top bar (Claude status, settings, theme, language), the current screen, toasts.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{Align, Align2, Color32, CornerRadius, Layout, Margin, Sense, Stroke, Ui, vec2};
use egui_phosphor::regular as ph;
use photosift_core::jobs::JobManager;
use photosift_core::{prefilter, vision};
use serde_json::Value;

use crate::fonts::{Weight, text};
use crate::i18n::{self, t};
use crate::prefs::Prefs;
use crate::settings::{SettingsView, Updates};
use crate::theme::{self, palette};
use crate::thumbs::Thumbs;
use crate::widgets::{chip, icon_button, segmented};
use crate::{home, job, wizard};

/// Height reserved at the top of the window for the macOS traffic lights (transparent title bar).
pub const TITLEBAR_INSET: f32 = if cfg!(target_os = "macos") { 26.0 } else { 0.0 };

/// What the machine offers: Claude sign-in, the local model and GPU, ffmpeg.
#[derive(Clone, Debug, Default)]
pub struct System {
    pub claude: Value,
    pub prefilter: Value,
    pub ffmpeg: bool,
}

impl System {
    pub fn claude_ok(&self) -> bool {
        self.claude["ok"].as_bool().unwrap_or(false)
    }
    pub fn model_available(&self) -> bool {
        self.prefilter["available"].as_bool().unwrap_or(false)
    }
    pub fn ollama_models(&self) -> Vec<String> {
        self.prefilter["ollama"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m.as_str().map(str::to_string))
            .collect()
    }
}

pub enum Screen {
    Home,
    New(Box<wizard::Wizard>),
    Job(Box<job::JobView>),
    Settings(Box<SettingsView>),
}

/// Everything the screens share.
pub struct Shared {
    pub jobs: Arc<JobManager>,
    pub prefs: Prefs,
    system: Arc<Mutex<Option<System>>>,
    pub thumbs: Thumbs,
    /// A newer release on GitHub, and its download.
    pub updates: Updates,
    toast: Option<(String, bool, Instant)>,
    /// Navigation asked for while drawing, applied at the end of the frame.
    pub go: Option<Screen>,
}

impl Shared {
    pub fn system(&self) -> Option<System> {
        self.system.lock().unwrap().clone()
    }

    /// Clear it to show « checking… » until [`Self::refresh_system`] answers.
    pub fn system_slot(&self) -> std::sync::MutexGuard<'_, Option<System>> {
        self.system.lock().unwrap()
    }

    /// Ask Claude's CLI, the model folder and Ollama again (a second or two, in the background).
    pub fn refresh_system(&self, ctx: &egui::Context) {
        let slot = self.system.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let s = System {
                claude: vision::status(),
                prefilter: prefilter::status(),
                ffmpeg: photosift_core::tools::ffmpeg_available(),
            };
            *slot.lock().unwrap() = Some(s);
            ctx.request_repaint();
        });
    }

    pub fn ffmpeg_missing(&self) -> bool {
        self.system().is_some_and(|s| !s.ffmpeg)
    }

    pub fn toast(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), error, Instant::now()));
    }
}

/// `--screenshot FILE`: capture the window once it has settled, then quit (documentation, tests).
pub struct Capture {
    pub file: std::path::PathBuf,
    pub after: f64,
    pub asked: bool,
}

pub struct PhotoSift {
    shared: Shared,
    screen: Screen,
    logo: Option<egui::TextureHandle>,
    pub capture: Option<Capture>,
    /// Open the viewer on the first item of the review (screenshots).
    pub open_viewer: bool,
}

impl PhotoSift {
    pub fn new(ctx: &egui::Context, jobs: Arc<JobManager>, screen: Option<Screen>) -> Self {
        let prefs = Prefs::load();
        i18n::set_french(prefs.lang == "fr");
        apply_theme(ctx, &prefs.theme);
        let shared = Shared {
            jobs,
            prefs,
            system: Default::default(),
            thumbs: Thumbs::default(),
            updates: Updates::default(),
            toast: None,
            go: None,
        };
        shared.refresh_system(ctx);
        if shared.prefs.check_updates && !photosift_core::update::disabled_by_env() {
            shared.updates.check(ctx);
        }
        Self { shared, screen: screen.unwrap_or(Screen::Home), logo: None, capture: None, open_viewer: false }
    }

    fn logo(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        self.logo
            .get_or_insert_with(|| {
                let img =
                    image::load_from_memory(include_bytes!("../icons/128x128@2x.png")).expect("icon").into_rgba8();
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
            })
            .clone()
    }

    fn topbar(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        // the empty part of the bar moves the window (transparent title bar on macOS)
        let drag = ui.interact(ui.max_rect(), egui::Id::unique("titlebar-drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        let logo = self.logo(ui.ctx());
        ui.horizontal_centered(|ui| {
            let brand = ui
                .horizontal(|ui| {
                    ui.add(egui::Image::new((logo.id(), vec2(26.0, 26.0))).corner_radius(CornerRadius::same(7)));
                    ui.label(text("PhotoSift", 17.0, Weight::Semibold));
                })
                .response
                .interact(Sense::click());
            if brand.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.shared.go = Some(Screen::Home);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let other = if i18n::is_french() { "EN" } else { "FR" };
                if icon_button(ui, other, &t("lang")).clicked() {
                    let fr = !i18n::is_french();
                    i18n::set_french(fr);
                    self.shared.prefs.lang = if fr { "fr" } else { "en" }.into();
                    self.shared.prefs.save();
                }
                let themes = ["light", "dark", "system"];
                let current = themes.iter().position(|t| *t == self.shared.prefs.theme).unwrap_or(2);
                let labels = vec![ph::SUN.to_string(), ph::MOON.to_string(), ph::CIRCLE_HALF.to_string()];
                if let Some(i) = segmented(ui, &labels, current) {
                    self.shared.prefs.theme = themes[i].into();
                    apply_theme(ui.ctx(), themes[i]);
                    self.shared.prefs.save();
                }
                if icon_button(ui, ph::GEAR_SIX, &t("settings")).clicked() {
                    self.shared.go = Some(Screen::Settings(Box::default()));
                }
                if let Some(r) = self.shared.updates.get().release
                    && chip(ui, &format!("{}  {}", ph::ARROW_CIRCLE_UP, r.version), p.accent)
                        .on_hover_text(t("upd_chip"))
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    self.shared.go = Some(Screen::Settings(Box::default()));
                }
                if let Some(s) = self.shared.system() {
                    let (label, color) =
                        if s.claude_ok() { (t("claude_ok"), p.keep) } else { (t("claude_off"), p.review) };
                    let hint = if s.claude_ok() {
                        s.claude["account"].as_str().unwrap_or("").to_string()
                    } else {
                        t("claude_help")
                    };
                    let chip = chip(ui, &format!("●  {label}"), color).on_hover_text(hint).interact(Sense::click());
                    if chip.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.shared.go = Some(Screen::Settings(Box::default()));
                    }
                }
            });
        });
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        const LIFETIME: f32 = 5.0;
        let Some((msg, error, at)) = &self.shared.toast else { return };
        let age = at.elapsed().as_secs_f32();
        if age > LIFETIME {
            self.shared.toast = None;
            return;
        }
        let p = palette(ctx);
        let fade = (age / 0.2).min(1.0) * ((LIFETIME - age) / 0.4).min(1.0);
        egui::Area::new(egui::Id::unique("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0)).show(ctx, |ui| {
            ui.set_opacity(fade);
            egui::Frame::new()
                .fill(Color32::from_rgb(36, 33, 38))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 11))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (g, c) = if *error { (ph::WARNING, p.delete) } else { (ph::CHECK_CIRCLE, p.keep) };
                        ui.label(text(g, 16.0, Weight::Regular).color(c));
                        ui.label(text(msg.as_str(), 13.0, Weight::Medium).color(Color32::WHITE));
                    });
                });
        });
        ctx.request_repaint();
    }
}

pub fn apply_theme(ctx: &egui::Context, theme: &str) {
    ctx.set_theme(match theme {
        "light" => egui::ThemePreference::Light,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    });
}

impl eframe::App for PhotoSift {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shared.thumbs.begin_frame(&ctx);
        let p = palette(&ctx);
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, p.bg);
        theme::backdrop(ui.painter(), screen, &p, ctx.theme() == egui::Theme::Dark);

        egui::Panel::top("topbar")
            .exact_size(54.0 + TITLEBAR_INSET)
            .frame(egui::Frame::new().inner_margin(Margin {
                left: if cfg!(target_os = "macos") { 84 } else { 24 },
                right: 24,
                top: TITLEBAR_INSET as i8,
                bottom: 0,
            }))
            .show(ui, |ui| self.topbar(ui));

        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(Margin::symmetric(32, 8))).show(ui, |ui| {
            let mut screen = std::mem::replace(&mut self.screen, Screen::Home);
            match &mut screen {
                Screen::Home => home::ui(&mut self.shared, ui),
                Screen::New(w) => w.ui(&mut self.shared, ui),
                Screen::Job(j) => j.ui(&mut self.shared, ui),
                Screen::Settings(v) => v.ui(&mut self.shared, ui),
            }
            self.screen = screen;
        });
        if let Some(next) = self.shared.go.take() {
            self.screen = next;
            self.shared.thumbs.clear();
            ctx.request_repaint();
        }
        self.toast_ui(&ctx);
        if self.open_viewer
            && let Screen::Job(j) = &mut self.screen
            && j.open_first_item()
        {
            self.open_viewer = false;
        }
        self.capture_frame(&ctx);
    }
}

impl PhotoSift {
    /// Start a cleanup of `path` with the last settings and show it (screenshots of the progress).
    pub fn start(&mut self, path: String) {
        let mut settings = self.shared.prefs.last.clone().unwrap_or_default();
        settings.path = path;
        settings.backup = "none".into();
        settings.reuse = false;
        match self.shared.jobs.create(settings, i18n::lang()) {
            Ok(job) => self.screen = Screen::Job(Box::new(job::JobView::new(&job.id))),
            Err(e) => self.shared.toast(format!("{e:#}"), true),
        }
    }

    /// Open the new-cleanup assistant at `step` (screenshots).
    pub fn open_wizard(&mut self, step: usize, path: Option<String>) {
        let mut w = wizard::Wizard::new(&self.shared);
        w.step = step;
        if let Some(p) = path {
            w.set_path(p);
        }
        self.screen = Screen::New(Box::new(w));
    }

    fn capture_frame(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.capture else { return };
        if !c.asked && ctx.input(|i| i.time) > c.after {
            c.asked = true;
            let file = c.file.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, rgba) {
                    let _ = buf.save(&file);
                }
                std::process::exit(0);
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
