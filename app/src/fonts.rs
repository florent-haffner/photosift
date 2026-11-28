//! Typography: the platform UI font (SF Pro, Segoe UI Variable, Inter…) in
//! several weights, plus Phosphor icons usable inline in any text.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{FontData, FontDefinitions, FontFamily, FontId, RichText};

/// Weights available through [`FontFamily::Name`].
#[derive(Clone, Copy)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
}

impl Weight {
    const ALL: [Weight; 4] = [Weight::Regular, Weight::Medium, Weight::Semibold, Weight::Bold];

    fn family_name(self) -> &'static str {
        match self {
            Weight::Regular => "w400",
            Weight::Medium => "w500",
            Weight::Semibold => "w600",
            Weight::Bold => "w700",
        }
    }

    fn value(self) -> f32 {
        match self {
            Weight::Regular => 400.0,
            Weight::Medium => 510.0,
            Weight::Semibold => 590.0,
            Weight::Bold => 700.0,
        }
    }

    pub fn family(self) -> FontFamily {
        match self {
            Weight::Regular => FontFamily::Proportional,
            w => FontFamily::Name(w.family_name().into()),
        }
    }
}

pub fn font(size: f32, weight: Weight) -> FontId {
    FontId::new(size, weight.family())
}

/// Text helper: `text("Titre", 15.0, Weight::Semibold)`.
pub fn text(s: impl Into<String>, size: f32, weight: Weight) -> RichText {
    RichText::new(s.into()).size(size).family(weight.family())
}

/// Candidate variable UI fonts, most native first.
fn system_font_candidates() -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        v.push("/System/Library/Fonts/SFNS.ttf".into());
    } else if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        v.push(format!("{windir}\\Fonts\\SegUIVar.ttf").into());
    } else {
        for p in [
            "/usr/share/fonts/opentype/inter/InterVariable.ttf",
            "/usr/share/fonts/truetype/inter/InterVariable.ttf",
            "/usr/share/fonts/inter/InterVariable.ttf",
            "/usr/share/fonts/TTF/InterVariable.ttf",
            "/usr/share/fonts/cantarell/Cantarell-VF.otf",
            "/usr/share/fonts/opentype/cantarell/Cantarell-VF.otf",
            "/usr/share/fonts/truetype/noto/NotoSans[wdth,wght].ttf",
            "/usr/share/fonts/noto/NotoSans[wdth,wght].ttf",
        ] {
            v.push(p.into());
        }
    }
    v
}

/// Fonts with wide symbol coverage (arrows, ⌘, ⌫…), tried after the UI
/// font on Linux, where egui's own fallback lacks them.
const LINUX_SYMBOL_FALLBACKS: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
];

fn load_symbol_fallback() -> Option<FontData> {
    if cfg!(any(target_os = "macos", windows)) {
        return None;
    }
    LINUX_SYMBOL_FALLBACKS.iter().find_map(|p| std::fs::read(p).ok()).map(FontData::from_owned)
}

/// Load the first readable variable font with a `wght` axis.
fn load_system_font() -> Option<FontData> {
    for path in system_font_candidates() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let data = FontData::from_owned(bytes);
        if data.variation_axes().iter().any(|a| a.tag == *b"wght") {
            return Some(data);
        }
    }
    None
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();

    let system = load_system_font();
    let symbols = load_symbol_fallback();
    if let Some(data) = symbols {
        fonts.font_data.insert("symbols".into(), data.into());
    }
    for w in Weight::ALL {
        let mut family = Vec::new();
        if let Some(data) = &system {
            let key = format!("system-{}", w.family_name());
            let tweak = FontTweak { coords: VariationCoords::new([(*b"wght", w.value())]), ..Default::default() };
            fonts.font_data.insert(key.clone(), data.clone().tweak(tweak).into());
            family.push(key);
        }
        // egui's fonts (and emoji) stay as fallbacks.
        family.extend(defaults.iter().cloned());
        if fonts.font_data.contains_key("symbols") {
            family.push("symbols".into());
        }
        fonts.families.insert(w.family(), family);
    }

    // Icons resolve in every weight.
    fonts
        .font_data
        .insert("phosphor".into(), FontData::from_static(egui_phosphor::variants::bytes::regular::FONT).into());
    for w in Weight::ALL {
        if let Some(f) = fonts.families.get_mut(&w.family()) {
            f.insert(1.min(f.len()), "phosphor".into());
        }
    }
    ctx.set_fonts(fonts);
}
