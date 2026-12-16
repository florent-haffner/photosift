//! The review: periods on the left, three tabs (to delete, to check, to keep), a grid of thumbnails, a viewer
//! driven by the keyboard, and the dialog that applies the choices.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align, Layout, Margin, Rect, Sense, Ui};
use egui_phosphor::regular as ph;
use photosift_core::pipeline::Ctx;
use photosift_core::review::{self, Filter, Item, Period, Totals};

use crate::fonts::{Weight, text};
use crate::format;
use crate::i18n::t;
use crate::state::Shared;
use crate::theme::{decision_color, palette};
use crate::widgets::{caption, card, primary_button};

mod apply;
mod gallery;
mod periods;
mod viewer;

use apply::ApplyDialog;

const TABS: [&str; 3] = ["delete", "review", "keep"];
const PAGE: usize = 600;
const TILE: egui::Vec2 = egui::vec2(208.0, 262.0);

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
                            self.apply = Some(ApplyDialog::default());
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
}
