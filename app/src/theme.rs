//! Palettes and visuals: anthracite greys lit by warm colours (orange, coral red, violet), in light and dark.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Shadow, Stroke, TextStyle, Theme, Visuals};

#[derive(Clone, Copy)]
pub struct Palette {
    /// Orange: primary actions, selection.
    pub accent: Color32,
    /// Coral red, the middle of the warm gradient.
    pub accent_2: Color32,
    /// Violet, the end of the gradient.
    pub accent_3: Color32,
    pub accent_soft: Color32,
    pub bg: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    /// Translucent fill of cards: the background glow shows through.
    pub glass: Color32,
    pub highlight: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub keep: Color32,
    pub delete: Color32,
    pub review: Color32,
    pub shadow: Color32,
}

pub const DARK: Palette = Palette {
    accent: Color32::from_rgb(255, 138, 76),
    accent_2: Color32::from_rgb(255, 79, 115),
    accent_3: Color32::from_rgb(180, 108, 255),
    accent_soft: Color32::from_rgb(70, 40, 30),
    bg: Color32::from_rgb(20, 20, 22),
    surface: Color32::from_rgb(34, 32, 36),
    surface_hover: Color32::from_rgb(46, 43, 48),
    glass: Color32::from_rgba_premultiplied(30, 28, 32, 200),
    highlight: Color32::from_rgba_premultiplied(40, 38, 38, 40),
    border: Color32::from_rgb(52, 48, 52),
    text: Color32::from_rgb(245, 241, 236),
    muted: Color32::from_rgb(189, 181, 173),
    faint: Color32::from_rgb(133, 125, 119),
    keep: Color32::from_rgb(79, 214, 156),
    delete: Color32::from_rgb(255, 95, 109),
    review: Color32::from_rgb(255, 201, 92),
    shadow: Color32::from_black_alpha(90),
};

pub const LIGHT: Palette = Palette {
    accent: Color32::from_rgb(240, 101, 42),
    accent_2: Color32::from_rgb(232, 54, 93),
    accent_3: Color32::from_rgb(143, 69, 240),
    accent_soft: Color32::from_rgb(253, 232, 220),
    bg: Color32::from_rgb(247, 243, 239),
    surface: Color32::from_rgb(255, 252, 249),
    surface_hover: Color32::from_rgb(242, 236, 230),
    glass: Color32::from_rgba_premultiplied(232, 229, 226, 232),
    highlight: Color32::from_rgba_premultiplied(255, 255, 255, 255),
    border: Color32::from_rgb(230, 222, 214),
    text: Color32::from_rgb(29, 26, 24),
    muted: Color32::from_rgb(92, 84, 78),
    faint: Color32::from_rgb(149, 139, 132),
    keep: Color32::from_rgb(19, 153, 90),
    delete: Color32::from_rgb(220, 53, 69),
    review: Color32::from_rgb(201, 133, 0),
    shadow: Color32::from_black_alpha(16),
};

pub fn palette(ctx: &egui::Context) -> Palette {
    match ctx.theme() {
        Theme::Dark => DARK,
        Theme::Light => LIGHT,
    }
}

/// Colour of a keep / delete / review decision.
pub fn decision_color(p: &Palette, decision: &str) -> Color32 {
    match decision {
        "keep" => p.keep,
        "delete" => p.delete,
        _ => p.review,
    }
}

/// Soft radial glow: a fan of triangles fading from `color` to transparent.
pub fn glow(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    const STEPS: u32 = 64;
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: WHITE_UV, color });
    for i in 0..=STEPS {
        let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        mesh.vertices.push(Vertex {
            pos: center + radius * egui::vec2(a.cos(), a.sin()),
            uv: WHITE_UV,
            color: Color32::TRANSPARENT,
        });
    }
    for i in 0..STEPS {
        mesh.add_triangle(0, i + 1, i + 2);
    }
    painter.add(mesh);
}

/// The window's ambient light: orange, coral and violet glows under the glass cards.
pub fn backdrop(painter: &egui::Painter, rect: Rect, p: &Palette, dark: bool) {
    let strength = if dark { 0.22 } else { 0.16 };
    let r = rect.width().max(rect.height()) * 0.55;
    glow(painter, rect.left_top() + egui::vec2(rect.width() * 0.1, -r * 0.2), r, p.accent.gamma_multiply(strength));
    glow(
        painter,
        rect.right_top() + egui::vec2(-rect.width() * 0.05, rect.height() * 0.35),
        r * 0.8,
        p.accent_2.gamma_multiply(strength * 0.7),
    );
    glow(
        painter,
        rect.left_bottom() + egui::vec2(rect.width() * 0.45, r * 0.3),
        r,
        p.accent_3.gamma_multiply(strength * 0.8),
    );
}

/// A rectangle filled with the warm gradient (orange → coral → violet), left to right.
pub fn gradient_rect(painter: &egui::Painter, rect: Rect, p: &Palette, alpha: f32) {
    let mut mesh = Mesh::default();
    let stops = [p.accent, p.accent_2, p.accent_3];
    for (i, c) in stops.iter().enumerate() {
        let x = egui::lerp(rect.left()..=rect.right(), i as f32 / 2.0);
        let c = c.gamma_multiply(alpha);
        mesh.vertices.push(Vertex { pos: egui::pos2(x, rect.top()), uv: WHITE_UV, color: c });
        mesh.vertices.push(Vertex { pos: egui::pos2(x, rect.bottom()), uv: WHITE_UV, color: c });
    }
    for i in 0..2u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 2, a + 3);
    }
    painter.add(mesh);
}

fn gradient_at(p: &Palette, t: f32) -> Color32 {
    if t < 0.5 {
        p.accent.lerp_to_gamma(p.accent_2, t * 2.0)
    } else {
        p.accent_2.lerp_to_gamma(p.accent_3, t * 2.0 - 1.0)
    }
}

/// A pill (fully rounded rectangle) filled with the warm gradient; `brightness` > 1 lightens it (hover).
pub fn gradient_pill(painter: &egui::Painter, rect: Rect, p: &Palette, brightness: f32) {
    let r = rect.height() / 2.0;
    let mut outline = vec![];
    for i in 0..=16 {
        let a = std::f32::consts::FRAC_PI_2 + i as f32 / 16.0 * std::f32::consts::PI;
        outline.push(egui::pos2(rect.left() + r + r * a.cos(), rect.center().y - r * a.sin()));
    }
    for i in 0..=16 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 16.0 * std::f32::consts::PI;
        outline.push(egui::pos2(rect.right() - r + r * a.cos(), rect.center().y - r * a.sin()));
    }
    let lift = |c: Color32| if brightness > 1.0 { c.lerp_to_gamma(Color32::WHITE, brightness - 1.0) } else { c };
    let color = |x: f32| lift(gradient_at(p, ((x - rect.left()) / rect.width()).clamp(0.0, 1.0)));
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: rect.center(), uv: WHITE_UV, color: color(rect.center().x) });
    for pt in &outline {
        mesh.vertices.push(Vertex { pos: *pt, uv: WHITE_UV, color: color(pt.x) });
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(mesh);
}

fn visuals(p: &Palette, dark: bool) -> Visuals {
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let r = CornerRadius::same(10);
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(18);
    v.window_shadow = Shadow { offset: [0, 14], blur: 44, spread: 0, color: p.shadow.gamma_multiply(2.0) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: p.shadow };
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.surface_hover;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.45 } else { 0.25 });
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.weak_text_color = Some(p.muted);
    let w = &mut v.widgets;
    for state in [&mut w.noninteractive, &mut w.inactive] {
        state.bg_fill = p.surface;
        state.weak_bg_fill = p.surface;
        state.bg_stroke = Stroke::new(1.0, p.border);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = r;
    }
    w.hovered.bg_fill = p.surface_hover;
    w.hovered.weak_bg_fill = p.surface_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border.lerp_to_gamma(p.accent, 0.35));
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.hovered;
    v
}

pub fn install(ctx: &egui::Context) {
    ctx.set_visuals_of(Theme::Light, visuals(&LIGHT, false));
    ctx.set_visuals_of(Theme::Dark, visuals(&DARK, true));
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |s| {
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.button_padding = egui::vec2(14.0, 6.0);
            s.spacing.interact_size.y = 30.0;
            s.text_styles = [
                (TextStyle::Heading, FontId::new(22.0, FontFamily::Proportional)),
                (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
                (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
                (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
                (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
            ]
            .into();
            s.animation_time = 0.16;
        });
    }
}

/// The colour of a job's status chip.
pub fn status_color(p: &Palette, status: &str) -> Color32 {
    match status {
        "review" => decision_color(p, "review"),
        "done" => p.keep,
        "error" => p.delete,
        "cancelled" | "interrupted" => p.faint,
        _ => p.accent,
    }
}
