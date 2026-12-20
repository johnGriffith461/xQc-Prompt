// Design tokens (palette, type, spacing), font registration and the egui theme for the
// settings window. Every widget paints from these tokens so the whole UI stays coherent.
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle};

// ---------------------------------------------------------------- palette
/// Brand violet: primary buttons, active nav markers, the badge gradient's dark end.
pub const ACCENT: Color32 = Color32::from_rgb(0x6D, 0x5A, 0xE6);
pub const HINT: Color32 = Color32::from_rgb(0x64, 0x6D, 0x7E);
pub const DANGER: Color32 = Color32::from_rgb(0xD9, 0x4F, 0x5E);
pub const OKC: Color32 = Color32::from_rgb(0x1E, 0xA9, 0x74);
pub const WARN: Color32 = Color32::from_rgb(0xC9, 0x8A, 0x1E);
pub const INFO: Color32 = Color32::from_rgb(0x3D, 0x74, 0xD8);
pub const WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);

pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub field: Color32,
    pub border: Color32,
    pub border_hi: Color32,
    pub sel_bg: Color32,
    pub sel_border: Color32,
    pub track: Color32,
    pub fg: Color32,
    pub hint: Color32,
    pub muted: Color32,
    pub accent: Color32,
}

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF6, 0xF8, 0xFC),
    sidebar: Color32::from_rgb(0xEC, 0xF1, 0xFA),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_hi: Color32::from_rgb(0xF2, 0xF5, 0xFC),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    border: Color32::from_rgb(0xDD, 0xE4, 0xEF),
    border_hi: Color32::from_rgb(0xC2, 0xCC, 0xDE),
    sel_bg: Color32::from_rgb(0xE4, 0xE8, 0xFA),
    sel_border: Color32::from_rgb(0xC2, 0xB8, 0xF2),
    track: Color32::from_rgb(0xD5, 0xDC, 0xE8),
    fg: Color32::from_rgb(0x1F, 0x24, 0x30),
    hint: Color32::from_rgb(0x64, 0x6D, 0x7E),
    muted: Color32::from_rgb(109, 121, 145),
    accent: Color32::from_rgb(0x6D, 0x5A, 0xE6),
};

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x1C, 0x20, 0x2A),
    sidebar: Color32::from_rgb(0x22, 0x27, 0x33),
    card: Color32::from_rgb(0x27, 0x2D, 0x3A),
    card_hi: Color32::from_rgb(0x33, 0x3C, 0x50),
    field: Color32::from_rgb(0x1F, 0x24, 0x30),
    border: Color32::from_rgb(0x39, 0x43, 0x58),
    border_hi: Color32::from_rgb(0x56, 0x62, 0x7B),
    sel_bg: Color32::from_rgb(0x38, 0x37, 0x57),
    sel_border: Color32::from_rgb(0x65, 0x5E, 0xA1),
    track: Color32::from_rgb(0x50, 0x5A, 0x70),
    fg: Color32::from_rgb(0xE9, 0xEE, 0xFC),
    hint: Color32::from_rgb(0xB8, 0xC2, 0xD9),
    muted: Color32::from_rgb(0x9B, 0xA9, 0xC3),
    accent: Color32::from_rgb(0xB4, 0xA8, 0xFF),
};

pub fn palette(ctx: &egui::Context) -> &'static Palette {
    if ctx.theme() == egui::Theme::Dark { &DARK } else { &LIGHT }
}

pub fn apply(ctx: &egui::Context, mode: &str) {
    let preference = match mode {
        "light" => egui::ThemePreference::Light,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    };
    if ctx.options(|o| o.theme_preference) != preference {
        ctx.set_theme(preference);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        ctx.request_repaint();
    }
}

/// Font family for the semibold face: Segoe UI Semibold with Microsoft YaHei fallback.
pub const SB: &str = "sb";
/// Font family for display text (brand wordmark, page titles).
pub const DISPLAY: &str = "display";

pub fn sb_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SB.into()))
}

pub fn display_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Ink used on top of accent-filled controls.
pub fn accent_ink() -> Color32 {
    Color32::WHITE
}

/// Blend two straight (unmultiplied) colours; the alpha channel is interpolated too.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// Same hue, explicit alpha (straight alpha for tinted fills / borders).
pub fn tone(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

// ---------------------------------------------------------------- fonts
/// Register the UI fonts before the first frame. Uses %WINDIR%\Fonts and falls back across the
/// common CJK fonts so non-Chinese Windows installs do not render tofu.
pub fn install_fonts(ctx: &egui::Context) {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into())).join("Fonts");
    let mut fonts = FontDefinitions::default();
    let mut add = |key: &str, names: &[&str]| -> bool {
        for n in names {
            if let Ok(data) = std::fs::read(dir.join(n)) {
                fonts.font_data.insert(key.to_string(), FontData::from_owned(data).into());
                return true;
            }
        }
        false
    };
    // One CJK face only (Microsoft YaHei / fallbacks): adding the bold TTC on top costs ~48 MB of
    // private memory for a barely visible weight change, so Latin semibold comes from Segoe UI Semibold.
    let latin = add("ui", &["segoeui.ttf"]);
    let semi = add("ui_sb", &["seguisb.ttf"]);
    let display = add("display", &["SegUIVar.ttf", "segoeui.ttf"]);
    let cjk = add("cjk", &["msyh.ttc", "msyh.ttf", "simsun.ttc", "simhei.ttf", "msjh.ttc"]);
    let mut prepend = |fam: FontFamily, keys: &[(&str, bool)]| {
        let head: Vec<String> = keys.iter().filter(|(_, ok)| *ok).map(|(k, _)| k.to_string()).collect();
        if let Some(list) = fonts.families.get_mut(&fam) {
            let mut out = head;
            out.append(list);
            *list = out;
        }
    };
    prepend(FontFamily::Proportional, &[("ui", latin), ("cjk", cjk), ("ui_sb", semi)]);
    prepend(FontFamily::Monospace, &[("cjk", cjk), ("ui", latin)]);
    let sb: Vec<String> = [("ui_sb", semi), ("ui", latin), ("cjk", cjk)].iter().filter(|(_, ok)| *ok).map(|(k, _)| k.to_string()).collect();
    if !sb.is_empty() {
        fonts.families.insert(FontFamily::Name(SB.into()), sb);
    }
    let display_list: Vec<String> = [("display", display), ("ui", latin), ("cjk", cjk)]
        .iter()
        .filter(|(_, ok)| *ok)
        .map(|(k, _)| k.to_string())
        .collect();
    if !display_list.is_empty() {
        fonts.families.insert(FontFamily::Name(DISPLAY.into()), display_list);
    }
    ctx.set_fonts(fonts);
}

pub fn install_settings_styles(ctx: &egui::Context) {
    for (theme, colors) in [(egui::Theme::Light, &LIGHT), (egui::Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |style| settings_theme(style, colors));
    }
}

fn settings_theme(s: &mut egui::Style, colors: &Palette) {
    s.spacing.item_spacing = egui::vec2(10.0, 10.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.interact_size.y = 32.0;
    s.spacing.combo_width = 240.0;
    s.text_styles.insert(TextStyle::Body, FontId::new(13.4, FontFamily::Proportional));
    s.text_styles.insert(TextStyle::Button, FontId::new(13.4, FontFamily::Name(SB.into())));
    s.text_styles.insert(TextStyle::Small, FontId::new(11.8, FontFamily::Proportional));
    s.text_styles.insert(TextStyle::Monospace, FontId::new(12.6, FontFamily::Monospace));

    let v = &mut s.visuals;
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.extreme_bg_color = colors.field;
    v.faint_bg_color = colors.card_hi;
    v.panel_fill = colors.bg;
    v.window_fill = colors.bg;
    v.window_stroke = Stroke::new(1.0f32, colors.border);
    v.window_shadow = egui::epaint::Shadow { offset: egui::vec2(0.0, 10.0), blur: 30.0, spread: 0.0, color: Color32::from_black_alpha(46) };
    v.popup_shadow = egui::epaint::Shadow { offset: egui::vec2(0.0, 6.0), blur: 18.0, spread: 0.0, color: Color32::from_black_alpha(38) };
    v.selection.bg_fill = colors.sel_bg;
    v.selection.stroke = Stroke::new(1.0f32, colors.sel_border);
    v.hyperlink_color = colors.accent;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = colors.card;
    w.noninteractive.weak_bg_fill = colors.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0f32, colors.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0f32, colors.fg);
    w.noninteractive.rounding = Rounding::same(9.0);
    for (state, fill, stroke, fg) in [
        (&mut w.inactive, colors.card, colors.border, colors.fg),
        (&mut w.hovered, colors.card_hi, colors.border_hi, colors.fg),
        (&mut w.active, colors.sel_bg, colors.sel_border, colors.fg),
        (&mut w.open, colors.card_hi, colors.border_hi, colors.fg),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0f32, stroke);
        state.fg_stroke = Stroke::new(1.0f32, fg);
        state.rounding = Rounding::same(9.0);
    }
}
