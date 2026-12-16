//! The tabs and the grid of thumbnails, loaded page by page.

use std::path::Path;

use egui::{Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use egui_phosphor::regular as ph;
use photosift_core::review::{self, Item};

use crate::fonts::{Weight, font, text};
use crate::format;
use crate::i18n::{t, tf};
use crate::state::Shared;
use crate::theme::{decision_color, palette};
use crate::thumbs;
use crate::widgets::{caption, overlay_chip, secondary_button};

use super::*;

impl Review {
    pub(super) fn gallery(&mut self, app: &mut Shared, ui: &mut Ui) {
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
}

pub(super) enum TileAction {
    None,
    Open,
    Decide(Option<&'static str>),
}

pub(super) fn tile(app: &mut Shared, ui: &mut Ui, root: &Path, item: &Item) -> TileAction {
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
