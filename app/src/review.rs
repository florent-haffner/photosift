//! The review: periods on the left, three tabs (to delete, to check, to keep), a grid of thumbnails, a viewer
//! driven by the keyboard, and the dialog that applies the choices.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align, Color32, CornerRadius, Key, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use egui_phosphor::regular as ph;
use photosift_core::pipeline::Ctx;
use photosift_core::review::{self, Filter, Item, Period, Totals};
use serde_json::json;

use crate::app::Shared;
use crate::fonts::{Weight, font, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::theme::{decision_color, palette};
use crate::thumbs;
use crate::widgets::{caption, card, danger_button, overlay_chip, primary_button, secondary_button};

const TABS: [&str; 3] = ["delete", "review", "keep"];
const PAGE: usize = 600;
const TILE: egui::Vec2 = egui::vec2(208.0, 262.0);

struct ApplyDialog {
    delete_forever: bool,
    reorganise: bool,
    review_as_delete: bool,
    understood: bool,
}

pub struct Review {
    ctx: Arc<Ctx>,
    root: PathBuf,
    periods: Vec<Period>,
    totals: Totals,
    period: Option<String>,
    tab: usize,
    counts: [usize; 3],
    items: Vec<Item>,
    stale: bool,
    viewer: Option<usize>,
    apply: Option<ApplyDialog>,
}

impl Review {
    pub fn new(ctx: Arc<Ctx>, root: &Path) -> Self {
        Self {
            ctx,
            root: root.to_path_buf(),
            periods: vec![],
            totals: Totals::default(),
            period: None,
            tab: 0,
            counts: [0; 3],
            items: vec![],
            stale: true,
            viewer: None,
            apply: None,
        }
    }

    pub fn open_first(&mut self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        self.viewer = Some(0);
        true
    }

    fn filter(&self, tab: usize) -> Filter {
        Filter { period: self.period.clone(), decision: Some(TABS[tab].into()) }
    }

    fn reload(&mut self) {
        let cat = &self.ctx.catalog;
        self.periods = review::periods(cat).unwrap_or_default();
        self.totals = review::totals(cat).unwrap_or_default();
        for i in 0..3 {
            self.counts[i] = review::count(cat, &self.filter(i)).unwrap_or(0);
        }
        if self.counts[self.tab] == 0
            && let Some(first) = (0..3).find(|i| self.counts[*i] > 0)
        {
            self.tab = first;
        }
        self.items = review::items(cat, &self.filter(self.tab), PAGE, 0).unwrap_or_default();
        self.stale = false;
    }

    fn decide(&mut self, app: &mut Shared, ids: &[i64], decision: Option<&str>) {
        if let Err(e) = review::decide(&self.ctx.catalog, ids, decision) {
            app.toast(format!("{e:#}"), true);
        }
        self.stale = true;
    }

    /// Returns true when the job changed state (apply started).
    pub fn ui(&mut self, app: &mut Shared, ui: &mut Ui, job_id: &str) -> bool {
        if self.stale {
            self.reload();
        }
        let p = palette(ui.ctx());
        let mut started = false;
        let bar_h = 64.0;
        let full = ui.available_rect_before_wrap();
        let body = Rect::from_min_max(full.min, egui::pos2(full.max.x, full.max.y - bar_h - 8.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                card(ui).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.set_width(220.0);
                    ui.set_height(body.height() - 26.0);
                    ui.vertical(|ui| self.periods_list(ui));
                });
                ui.vertical(|ui| self.gallery(app, ui));
            });
        });
        // bottom bar: totals and the apply button
        let bar = Rect::from_min_max(egui::pos2(full.min.x, full.max.y - bar_h), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
            card(ui).inner_margin(Margin::symmetric(20, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    for (glyph, n, d) in [
                        (ph::CHECK, self.totals.keep, "keep"),
                        (ph::QUESTION, self.totals.review, "review"),
                        (ph::X, self.totals.delete, "delete"),
                    ] {
                        ui.label(
                            text(format!("{glyph} {}", format::num(n)), 15.0, Weight::Semibold)
                                .color(decision_color(&p, d)),
                        );
                        ui.add_space(10.0);
                    }
                    caption(ui, format!("{} : {}", t("to_free"), format::bytes(self.totals.delete_bytes)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &t("apply"), true).clicked() {
                            self.apply = Some(ApplyDialog {
                                delete_forever: false,
                                reorganise: false,
                                review_as_delete: false,
                                understood: false,
                            });
                        }
                    });
                });
            });
        });
        ui.allocate_rect(full, Sense::hover());
        self.viewer_ui(app, ui);
        if self.apply.is_some() {
            started = self.apply_ui(app, ui, job_id);
        }
        started
    }

    fn periods_list(&mut self, ui: &mut Ui) {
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

    fn gallery(&mut self, app: &mut Shared, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let title = self.period.as_deref().map(format::period).unwrap_or_else(|| t("all_periods"));
        ui.horizontal(|ui| {
            ui.label(text(title, 22.0, Weight::Semibold));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.counts[self.tab];
                if n > 0 {
                    let (label, decision) = if TABS[self.tab] == "keep" {
                        (format!("{}  {} ({})", ph::X, t("delete_all"), n), "delete")
                    } else {
                        (format!("{}  {} ({})", ph::CHECK, t("keep_all"), n), "keep")
                    };
                    if secondary_button(ui, "", &label).clicked() {
                        if let Err(e) = review::decide_all(&self.ctx.catalog, &self.filter(self.tab), Some(decision)) {
                            app.toast(format!("{e:#}"), true);
                        }
                        self.stale = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
        let labels = [t("delete_s"), t("review_s"), t("keep_s")];
        ui.horizontal(|ui| {
            for (i, label) in labels.iter().enumerate() {
                let on = i == self.tab;
                let color = if on { decision_color(&p, TABS[i]) } else { p.muted };
                let b = egui::Button::new(
                    text(
                        format!("{label}  {}", format::num(self.counts[i] as i64)),
                        14.0,
                        if on { Weight::Semibold } else { Weight::Medium },
                    )
                    .color(color),
                )
                .fill(if on { decision_color(&p, TABS[i]).gamma_multiply(0.14) } else { Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(255))
                .min_size(vec2(0.0, 34.0));
                if ui.add(b).clicked() && !on {
                    self.tab = i;
                    self.stale = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(t("shortcuts")).size(11.5).color(p.faint));
            });
        });
        ui.add_space(6.0);
        if self.items.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(text(ph::CHECK_CIRCLE, 40.0, Weight::Regular).color(p.faint));
                caption(ui, t("nothing_here"));
            });
            return;
        }
        let gap = 12.0;
        let cols = (((ui.available_width() + gap) / (TILE.x + gap)).floor() as usize).max(1);
        let rows = self.items.len().div_ceil(cols);
        let more = self.counts[self.tab].saturating_sub(self.items.len());
        let mut action: Option<(i64, Option<&str>)> = None;
        let mut open = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            TILE.y + gap,
            rows + usize::from(more > 0),
            |ui, range| {
                for row in range {
                    if row == rows {
                        ui.vertical_centered(|ui| {
                            if secondary_button(ui, "", &tf("load_more", &[("n", &format::num(more as i64))])).clicked()
                            {
                                let next =
                                    review::items(&self.ctx.catalog, &self.filter(self.tab), PAGE, self.items.len())
                                        .unwrap_or_default();
                                self.items.extend(next);
                            }
                        });
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for i in row * cols..((row + 1) * cols).min(self.items.len()) {
                            match tile(app, ui, &self.root, &self.items[i]) {
                                TileAction::Open => open = Some(i),
                                TileAction::Decide(d) => action = Some((self.items[i].id, d)),
                                TileAction::None => {}
                            }
                        }
                    });
                    ui.add_space(gap - 8.0);
                }
            },
        );
        if let Some((id, d)) = action {
            self.decide(app, &[id], d);
        }
        if open.is_some() {
            self.viewer = open;
        }
    }

    fn viewer_ui(&mut self, app: &mut Shared, ui: &mut Ui) {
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

    fn apply_ui(&mut self, app: &mut Shared, ui: &mut Ui, job_id: &str) -> bool {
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

fn decision_button(label: &str, on: bool, color: Color32) -> egui::Button<'static> {
    egui::Button::new(text(label, 13.5, Weight::Semibold).color(if on { Color32::WHITE } else { color }))
        .fill(if on { color } else { color.gamma_multiply(0.12) })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(255))
        .min_size(vec2(0.0, 34.0))
}

fn period_row(ui: &mut Ui, label: &str, total: i64, delete: i64, on: bool, indent: f32) -> bool {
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

enum TileAction {
    None,
    Open,
    Decide(Option<&'static str>),
}

fn tile(app: &mut Shared, ui: &mut Ui, root: &Path, item: &Item) -> TileAction {
    let p = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(TILE, Sense::hover());
    let mut action = TileAction::None;
    ui.painter().rect(rect, CornerRadius::same(14), p.glass, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let pic = Rect::from_min_size(rect.min, vec2(rect.width(), 156.0));
    let pic_resp = ui.interact(pic, ui.scope_id().with(("tile", item.id)), Sense::click());
    if item.has_thumb
        && let Some(tex) = app.thumbs.get(ui.ctx(), thumbs::file(root, item.id, false))
    {
        let ts = tex.size_vec2();
        let (target, source) = (pic.width() / pic.height(), ts.x / ts.y);
        let uv = if source > target {
            let w = target / source;
            Rect::from_min_max(egui::pos2((1.0 - w) / 2.0, 0.0), egui::pos2((1.0 + w) / 2.0, 1.0))
        } else {
            let h = source / target;
            Rect::from_min_max(egui::pos2(0.0, (1.0 - h) / 2.0), egui::pos2(1.0, (1.0 + h) / 2.0))
        };
        ui.put(
            pic,
            egui::Image::new((tex.id(), pic.size())).uv(uv).corner_radius(CornerRadius {
                nw: 14,
                ne: 14,
                sw: 0,
                se: 0,
            }),
        );
    } else {
        ui.painter().rect_filled(pic, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, p.surface_hover);
        let glyph = if item.kind == "video" { ph::FILM_STRIP } else { ph::IMAGE };
        ui.painter().text(pic.center(), egui::Align2::CENTER_CENTER, glyph, font(34.0, Weight::Regular), p.faint);
    }
    if pic_resp.hovered() {
        ui.painter().rect_filled(pic, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, Color32::from_white_alpha(14));
    }
    if pic_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        action = TileAction::Open;
    }
    let painter = ui.painter_at(rect);
    let chip = overlay_chip(&painter, pic.min + vec2(8.0, 8.0), &t(&format!("cat.{}", item.category)));
    let mut x = chip.right() + 6.0;
    for (on, label) in [
        (item.has_raw, "RAW".to_string()),
        (item.has_live, format!("{} Live", ph::APERTURE)),
        (item.kind == "video", format!("{} {:.0} s", ph::PLAY, item.duration)),
    ] {
        if on {
            x = overlay_chip(&painter, egui::pos2(x, pic.top() + 8.0), &label).right() + 6.0;
        }
    }
    let reason = if item.ai_reason.is_empty() { &item.heur_reason } else { &item.ai_reason };
    let galley = ui.painter().layout(reason.clone(), font(12.0, Weight::Regular), p.muted, rect.width() - 20.0);
    let text_rect =
        Rect::from_min_size(egui::pos2(rect.left() + 10.0, pic.bottom() + 8.0), vec2(rect.width() - 20.0, 34.0));
    ui.painter().with_clip_rect(text_rect).galley(text_rect.min, galley, p.muted);
    // keep / delete buttons
    let y = rect.bottom() - 44.0;
    let half = (rect.width() - 30.0) / 2.0;
    for (j, (label, decision, color)) in [
        (format!("{} {}", ph::CHECK, t("keep")), "keep", p.keep),
        (format!("{} {}", ph::X, t("delete")), "delete", p.delete),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(egui::pos2(rect.left() + 10.0 + j as f32 * (half + 10.0), y), vec2(half, 34.0));
        let on = item.decision == decision;
        let resp = ui.interact(r, ui.scope_id().with(("decide", item.id, decision)), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", t(decision), item.name()))
        });
        let fill = if on {
            color.gamma_multiply(0.85)
        } else if resp.hovered() {
            color.gamma_multiply(0.18)
        } else {
            p.surface_hover
        };
        ui.painter().rect_filled(r, CornerRadius::same(10), fill);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font(13.0, Weight::Semibold),
            if on { Color32::WHITE } else { color },
        );
        if resp.clicked() {
            action = TileAction::Decide(if on { None } else { Some(decision) });
        }
    }
    action
}
