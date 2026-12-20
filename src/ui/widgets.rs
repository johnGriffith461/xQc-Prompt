// Reusable painted controls shared by the settings window: cards, form rows, framed inputs,
// drag fields, toggles, buttons, segmented pickers, option rows, tags, banners and nav items.
use super::icons::{paint_nav_icon, paint_status_glyph, NavIcon, Tone};
use super::theme::{accent_ink, display_font, mix, sb_font, tone as alpha, palette};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Layout, Margin, Pos2, Response, RichText, Rounding, Sense,
    Stroke, UiBuilder,
};

fn body_font() -> FontId {
    FontId::new(13.4, FontFamily::Proportional)
}

/// Elevated grouped surface with a hairline border; children stretch to the card width.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let colors = palette(ui.ctx());
    egui::Frame::none()
        .fill(colors.card)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0f32, colors.border))
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Card heading: semibold title plus an optional one-line explanation.
pub fn card_title(ui: &mut egui::Ui, title: &str, desc: &str) {
    let colors = palette(ui.ctx());
    ui.label(RichText::new(title).family(FontFamily::Name(super::theme::SB.into())).size(14.2).color(colors.fg));
    if !desc.is_empty() {
        ui.add_space(2.0);
        ui.label(RichText::new(desc).size(12.0).color(colors.hint));
    }
    ui.add_space(12.0);
}

/// Fixed-width label column (title + quiet description) and a control column. Both columns share
/// the same baseline grid, so every row's control starts at the same x position.
pub fn form_row(ui: &mut egui::Ui, label: &str, desc: &str, add: impl FnOnce(&mut egui::Ui)) {
    let colors = palette(ui.ctx());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.allocate_ui_with_layout(egui::vec2(132.0, 20.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(132.0);
            ui.add_space(5.0);
            ui.label(RichText::new(label).family(FontFamily::Name(super::theme::SB.into())).size(13.0).color(colors.fg));
            if !desc.is_empty() {
                ui.add_space(2.0);
                ui.label(RichText::new(desc).size(11.6).color(colors.muted));
            }
        });
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    });
    ui.add_space(6.0);
}

fn paint_box(painter: &egui::Painter, rect: egui::Rect, focused: bool, hovered: bool) {
    let colors = palette(painter.ctx());
    painter.rect_filled(rect, Rounding::same(9.0), colors.field);
    let border = if focused { colors.accent } else if hovered { colors.border_hi } else { colors.border };
    painter.rect_stroke(rect, Rounding::same(9.0), Stroke::new(1.0f32, border));
    if focused {
        painter.rect_stroke(rect.expand(2.0), Rounding::same(11.0), Stroke::new(1.0f32, alpha(colors.accent, 48)));
    }
}

/// Framed single-line input (38 px tall) with hover/focus border and an optional password mask.
pub fn text_field(ui: &mut egui::Ui, id_salt: &str, value: &mut String, hint: &str, width: f32, password: bool) -> Response {
    let colors = palette(ui.ctx());
    let id = ui.make_persistent_id((id_salt, "text"));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 38.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    paint_box(ui.painter(), rect, focused, hovered);
    let mut te = egui::TextEdit::singleline(value)
        .id(id)
        .frame(false)
        .margin(Margin::symmetric(0.0, 0.0))
        .desired_width(f32::INFINITY)
        .text_color(colors.fg)
        .hint_text(RichText::new(hint).color(colors.muted))
        .font(body_font());
    if password {
        te = te.password(true);
    }
    ui.allocate_new_ui(
        UiBuilder::new().max_rect(rect.shrink2(egui::vec2(12.0, 2.0))).layout(Layout::left_to_right(Align::Center)),
        |ui| ui.add_sized([ui.available_width(), 22.0], te),
    )
    .inner
}

/// Framed multi-line editor (monospace) with the same hover/focus treatment.
pub fn area_field(ui: &mut egui::Ui, id_salt: &str, value: &mut String, width: f32, height: f32) -> Response {
    let colors = palette(ui.ctx());
    let id = ui.make_persistent_id((id_salt, "area"));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    paint_box(ui.painter(), rect, focused, hovered);
    let te = egui::TextEdit::multiline(value)
        .id(id)
        .frame(false)
        .margin(Margin::symmetric(0.0, 0.0))
        .desired_width(f32::INFINITY)
        .text_color(colors.fg)
        .font(FontId::new(12.8, FontFamily::Monospace));
    ui.allocate_new_ui(
        UiBuilder::new().max_rect(rect.shrink2(egui::vec2(12.0, 10.0))).layout(Layout::top_down(Align::LEFT)),
        |ui| ui.add_sized([ui.available_width(), ui.available_height()], te),
    )
    .inner
}

fn drag_box(ui: &mut egui::Ui, id: egui::Id, label: &str, suffix: &str, width: f32) -> Response {
    let colors = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 38.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
    let focused = ui.memory(|m| m.has_focus(id));
    paint_box(ui.painter(), rect, focused, resp.hovered() || resp.dragged());
    let p = ui.painter();
    p.text(Pos2::new(rect.left() + 13.0, rect.center().y), Align2::LEFT_CENTER, label, body_font(), colors.fg);
    if !suffix.is_empty() {
        p.text(
            Pos2::new(rect.right() - 13.0, rect.center().y),
            Align2::RIGHT_CENTER,
            suffix,
            FontId::new(12.0, FontFamily::Proportional),
            colors.muted,
        );
    }
    resp
}

/// Integer field: drag horizontally to change (Shift = fine), clamped to `min..=max`.
pub fn drag_int(ui: &mut egui::Ui, id_salt: &str, value: &mut i64, min: i64, max: i64, step: f32, width: f32, suffix: &str) -> Response {
    let id = ui.make_persistent_id((id_salt, "drag_i"));
    let resp = drag_box(ui, id, &value.to_string(), suffix, width);
    if resp.dragged() {
        let k = if ui.input(|i| i.modifiers.shift) { 0.05 } else { 1.0 };
        let raw = *value as f64 + resp.drag_delta().x as f64 * step as f64 * k;
        *value = (raw.round() as i64).clamp(min, max);
    }
    resp
}

/// Decimal field with the same drag interaction (Shift = 1/10 speed).
pub fn drag_float(ui: &mut egui::Ui, id_salt: &str, value: &mut f64, min: f64, max: f64, speed: f64, decimals: usize, width: f32, suffix: &str) -> Response {
    let id = ui.make_persistent_id((id_salt, "drag_f"));
    let label = format!("{value:.decimals$}");
    let resp = drag_box(ui, id, &label, suffix, width);
    if resp.dragged() {
        let k = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
        *value = (*value + resp.drag_delta().x as f64 * speed as f64 * k).clamp(min, max);
    }
    resp
}

/// Animated switch (40 x 23). Returns the click response; the value flips on click.
pub fn toggle(ui: &mut egui::Ui, id_salt: &str, on: &mut bool) -> Response {
    let colors = palette(ui.ctx());
    let id = ui.make_persistent_id((id_salt, "toggle"));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 23.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(id.with("t"), *on, 0.14);
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(11.5), mix(colors.track, colors.accent, t));
    p.rect_stroke(
        rect,
        Rounding::same(11.5),
        Stroke::new(1.0f32, if *on { alpha(colors.accent, 0) } else { mix(colors.border, colors.border_hi, 0.5) }),
    );
    let cx = rect.left() + 11.5 + t * (rect.width() - 23.0);
    p.circle_filled(Pos2::new(cx, rect.center().y), 8.5, mix(Color32::WHITE, Color32::WHITE, t));
    p.circle_stroke(Pos2::new(cx, rect.center().y), 8.5, Stroke::new(1.0f32, mix(colors.border, alpha(colors.accent, 90), t)));
    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Painted button with animated hover/press states. `width == 0` hugs the label plus padding.
pub fn button(ui: &mut egui::Ui, id_salt: &str, label: &str, kind: Btn, width: f32, height: f32) -> Response {
    let colors = palette(ui.ctx());
    let font = sb_font(13.2);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let w = if width > 0.0 { width } else { galley.size().x + 32.0 };
    let id = ui.make_persistent_id((id_salt, "btn"));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, height), Sense::hover());
    let enabled = ui.is_enabled();
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(if enabled { CursorIcon::PointingHand } else { CursorIcon::Default });
    let h = ui.ctx().animate_bool_with_time(id.with("h"), enabled && resp.hovered(), 0.09);
    let down = enabled && resp.is_pointer_button_down_on();
    let r = rect.translate(egui::vec2(0.0, if down { 1.0 } else { 0.0 }));
    let p = ui.painter();
    let (fill, stroke, ink): (Color32, Color32, Color32) = match kind {
        Btn::Primary => (
            mix(super::theme::ACCENT, Color32::from_rgb(0x8A, 0x79, 0xF2), h),
            mix(super::theme::ACCENT, Color32::from_rgb(0xB6, 0xAA, 0xFA), 0.4 * h),
            accent_ink(),
        ),
        Btn::Secondary => (
            mix(colors.card, colors.card_hi, 0.6 + 0.4 * h),
            mix(colors.border, colors.border_hi, h),
            colors.fg,
        ),
        Btn::Ghost => (
            mix(Color32::TRANSPARENT, colors.card_hi, 0.9 * h),
            mix(Color32::TRANSPARENT, colors.border, h),
            mix(colors.hint, colors.fg, h),
        ),
        Btn::Danger => (
            mix(colors.card, super::theme::DANGER, 0.08 + h * 0.08),
            mix(colors.border, super::theme::DANGER, 0.35),
            mix(super::theme::DANGER, colors.fg, 0.25),
        ),
    };
    if !enabled {
        p.rect_filled(r, Rounding::same(9.0), mix(colors.card, colors.bg, 0.5));
        p.rect_stroke(r, Rounding::same(9.0), Stroke::new(1.0f32, colors.border));
        p.text(r.center(), Align2::CENTER_CENTER, label, font, colors.muted);
        return resp;
    }
    p.rect_filled(r, Rounding::same(9.0), fill);
    p.rect_stroke(r, Rounding::same(9.0), Stroke::new(1.0f32, stroke));
    p.text(r.center(), Align2::CENTER_CENTER, label, font, ink);
    resp
}

/// Horizontal segmented picker; returns true when the selection changed.
pub fn segmented(ui: &mut egui::Ui, id_salt: &str, options: &[(&str, &str)], selected: &mut String) -> bool {
    let colors = palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, (value, label)) in options.iter().enumerate() {
            let w = ui.painter().layout_no_wrap((*label).to_string(), sb_font(12.6), Color32::WHITE).size().x + 28.0;
            let id = ui.make_persistent_id((id_salt, "seg", i));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 32.0), Sense::hover());
            let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let sel = selected.as_str() == *value;
            if resp.clicked() && !sel {
                *selected = (*value).to_string();
                changed = true;
            }
            let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.09);
            let p = ui.painter();
            if sel {
                p.rect_filled(rect, Rounding::same(8.0), super::theme::ACCENT);
                p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0f32, alpha(colors.accent, 0)));
            } else {
                p.rect_filled(rect, Rounding::same(8.0), mix(colors.card_hi, colors.sel_bg, h));
                p.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0f32, mix(colors.border, colors.border_hi, h)));
            }
            let ink = if sel { accent_ink() } else { mix(colors.hint, colors.fg, h) };
            p.text(rect.center(), Align2::CENTER_CENTER, *label, sb_font(12.6), ink);
        }
    });
    changed
}

/// Vertical radio rows for longer option labels; returns true when the selection changed.
pub fn option_rows(ui: &mut egui::Ui, id_salt: &str, options: &[(&str, &str)], selected: &mut String) -> bool {
    let colors = palette(ui.ctx());
    let mut changed = false;
    for (i, (value, label)) in options.iter().enumerate() {
        let id = ui.make_persistent_id((id_salt, "opt", i));
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 38.0), Sense::hover());
        let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let sel = selected.as_str() == *value;
        if resp.clicked() && !sel {
            *selected = (*value).to_string();
            changed = true;
        }
        let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.09);
        let p = ui.painter();
        let fill = if sel { colors.sel_bg } else { mix(Color32::TRANSPARENT, colors.card_hi, 0.7 * h) };
        p.rect_filled(rect, Rounding::same(9.0), fill);
        let border = if sel { alpha(colors.sel_border, 190) } else { mix(colors.border, colors.border_hi, h) };
        p.rect_stroke(rect, Rounding::same(9.0), Stroke::new(1.0f32, border));
        let c = Pos2::new(rect.left() + 18.0, rect.center().y);
        p.circle_stroke(c, 6.5, Stroke::new(1.6f32, if sel { colors.accent } else { mix(colors.hint, colors.fg, h) }));
        if sel {
            p.circle_filled(c, 3.2, colors.accent);
        }
        p.text(
            Pos2::new(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            *label,
            body_font(),
            if sel { colors.fg } else { mix(colors.hint, colors.fg, h) },
        );
        ui.add_space(6.0);
    }
    changed
}

/// Compact tinted pill label (custom/default marker, counters).
pub fn tag(ui: &mut egui::Ui, label: &str, tone: Color32) {
    let colors = palette(ui.ctx());
    let w = ui.painter().layout_no_wrap(label.to_string(), sb_font(11.4), Color32::WHITE).size().x + 18.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 21.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(6.0), alpha(tone, 26));
    p.rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0f32, alpha(tone, 80)));
    p.text(rect.center(), Align2::CENTER_CENTER, label, sb_font(11.4), mix(tone, colors.fg, 0.25));
}

/// Arc spinner for busy inline states ("testing", "fetching").
pub fn spinner(p: &egui::Painter, c: Pos2, radius: f32, time: f32, color: Color32) {
    p.circle_stroke(c, radius, Stroke::new(2.0f32, alpha(color, 40)));
    let start = time * 4.6 - std::f32::consts::FRAC_PI_2;
    let sweep = std::f32::consts::TAU * 0.68;
    let n = 32;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| c + egui::vec2((start + sweep * i as f32 / n as f32).cos(), (start + sweep * i as f32 / n as f32).sin()) * radius)
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(2.0f32, color)));
}

/// Inline status banner: tinted card, status glyph tile and wrapped copy.
pub fn status_banner(ui: &mut egui::Ui, text: &str, kind: Color32) {
    let colors = palette(ui.ctx());
    if text.trim().is_empty() {
        return;
    }
    let tone = Tone::of(kind).color();
    egui::Frame::none()
        .fill(mix(colors.card, tone, 0.06))
        .rounding(Rounding::same(10.0))
        .stroke(Stroke::new(1.0f32, alpha(tone, 70)))
        .inner_margin(Margin::symmetric(13.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
                let c = r.center();
                let p = ui.painter();
                p.circle_filled(c, 11.0, alpha(tone, 30));
                p.circle_stroke(c, 11.0, Stroke::new(1.0f32, alpha(tone, 70)));
                paint_status_glyph(p, c, 0.6, Tone::of(kind));
                ui.add(egui::Label::new(RichText::new(text).size(12.8).color(colors.fg)).wrap());
            });
        });
}

/// Sidebar nav row: icon above a short label, violet marker when active.
pub fn nav_item(ui: &mut egui::Ui, id_salt: &str, icon: NavIcon, title: &str, selected: bool) -> bool {
    let colors = palette(ui.ctx());
    let id = ui.make_persistent_id((id_salt, "nav"));
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 62.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.1);
    let p = ui.painter();
    let fill = if selected { colors.sel_bg } else { mix(Color32::TRANSPARENT, colors.card_hi, 0.7 * t) };
    p.rect_filled(rect, Rounding::same(11.0), fill);
    if selected {
        p.rect_stroke(rect, Rounding::same(11.0), Stroke::new(1.0f32, alpha(colors.sel_border, 150)));
    }
    let icon_c = Pos2::new(rect.center().x, rect.top() + 21.0);
    paint_nav_icon(p, icon_c, icon, if selected { colors.accent } else { mix(colors.hint, colors.fg, t) });
    p.text(
        Pos2::new(rect.center().x, rect.top() + 43.0),
        Align2::CENTER_CENTER,
        title,
        sb_font(12.0),
        if selected { colors.accent } else { mix(colors.hint, colors.fg, t) },
    );
    resp.clicked()
}

/// Big display title used for page headers.
pub fn page_title(ui: &mut egui::Ui, text: &str) {
    let colors = palette(ui.ctx());
    ui.label(RichText::new(text).font(display_font(23.0)).color(colors.fg));
}

/// The wordmark next to the sidebar brand tile.
pub fn wordmark(ui: &mut egui::Ui) {
    let colors = palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new("xQc").family(FontFamily::Name(super::theme::DISPLAY.into())).size(18.0).color(colors.fg));
        ui.label(RichText::new("提示词助手").family(FontFamily::Name(super::theme::DISPLAY.into())).size(18.0).color(colors.accent));
    });
}

/// Left-aligned helper line under a form control.
pub fn note(ui: &mut egui::Ui, text: &str) {
    let colors = palette(ui.ctx());
    ui.label(RichText::new(text).size(11.6).color(colors.muted));
}

/// A small pill-shaped preview of the floating button, used on the appearance page.
pub fn pill_preview(ui: &mut egui::Ui, label: &str, desc: &str, selected: bool) -> bool {
    let colors = palette(ui.ctx());
    let id = ui.make_persistent_id(("pill_preview", label));
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 76.0), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.1);
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(11.0), if selected { colors.sel_bg } else { mix(colors.card, colors.card_hi, t) });
    p.rect_stroke(
        rect,
        Rounding::same(11.0),
        Stroke::new(1.0f32, if selected { alpha(colors.sel_border, 180) } else { mix(colors.border, colors.border_hi, t) }),
    );
    let badge = egui::Rect::from_center_size(Pos2::new(rect.left() + 36.0, rect.center().y), egui::vec2(26.0, 26.0));
    super::brand::paint_sparkle(p, badge.center(), badge.width() * 0.5);
    p.text(
        Pos2::new(rect.left() + 60.0, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        label,
        sb_font(13.2),
        if selected { colors.accent } else { colors.fg },
    );
    p.text(
        Pos2::new(rect.left() + 60.0, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        desc,
        FontId::new(11.6, FontFamily::Proportional),
        colors.muted,
    );
    resp.clicked()
}
