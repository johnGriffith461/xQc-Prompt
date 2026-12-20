// Floating notification (scheme D): a compact white card with a single status icon and one line
// of copy. The window is clipped by the host, so there is no transparent margin and no shadow —
// that is what produced the black border in the old design.
use super::icons::{paint_status_glyph, Tone};
use super::theme::palette;
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rounding, Stroke};

/// No transparent margin: the host window is clipped to the card itself.
pub const TOAST_PAD: f32 = 0.0;
const TOAST_PADL: f32 = 12.0;
const TOAST_PADR: f32 = 14.0;
const TOAST_ICON: f32 = 18.0;
const TOAST_GAP: f32 = 8.0;
const TOAST_CHROME: f32 = TOAST_PADL + TOAST_ICON + TOAST_GAP + TOAST_PADR;
const TOAST_MIN_W: f32 = 120.0;
const TOAST_MAX_W: f32 = 460.0;
const TOAST_VPAD: f32 = 10.0;
const TOAST_RAD: f32 = 8.0;
pub const TOAST_FONT: f32 = 13.5;

/// Measures the notification with the real egui fonts: one-line messages hug their copy up to the
/// max width, longer ones wrap, and the height comes from the measured galley.
pub fn toast_size(ctx: &egui::Context, text: &str) -> (f32, f32) {
    let colors = palette(ctx);
    ctx.fonts(|f| {
        let font = FontId::new(TOAST_FONT, FontFamily::Proportional);
        let one = f.layout(text.to_string(), font.clone(), colors.fg, f32::INFINITY);
        let natural = one.size().x;
        let raw = (natural + TOAST_CHROME + 2.0).clamp(TOAST_MIN_W, TOAST_MAX_W);
        let card_w = ((raw / 4.0).ceil() * 4.0).min(TOAST_MAX_W);
        let inner = (card_w - TOAST_CHROME).max(40.0);
        let galley = if natural > inner {
            f.layout(text.to_string(), font, colors.fg, inner)
        } else {
            one
        };
        let card_h = (galley.size().y + 2.0 * TOAST_VPAD).max(38.0);
        (card_w + 2.0 * TOAST_PAD, card_h + 2.0 * TOAST_PAD)
    })
}

/// `kind` is one of the semantic colours (OKC / INFO / WARN / DANGER); anything else falls back to
/// a neutral glyph.
pub fn paint_toast(ctx: &egui::Context, text: &str, kind: Color32) {
    let colors = palette(ctx);
    if text.is_empty() {
        return;
    }
    egui::CentralPanel::default().frame(egui::Frame::none().fill(colors.card)).show(ctx, |ui| {
        let painter = ui.painter();
        let r = ui.max_rect().shrink(TOAST_PAD);
        // Opaque card + hairline border: the rounded corners are clipped by the host window, so
 // every pixel outside the rounded shape is already gone.
        painter.rect_filled(r, Rounding::same(TOAST_RAD), colors.card);
        painter.rect_stroke(r, Rounding::same(TOAST_RAD), Stroke::new(1.0f32, colors.border));

        // Status icon: a small tinted disc with a crisp vector glyph.
        let cy = r.center().y;
        let cx = r.left() + TOAST_PADL + TOAST_ICON / 2.0;
        let tile = egui::Rect::from_center_size(Pos2::new(cx, cy), egui::vec2(TOAST_ICON, TOAST_ICON));
        let tint = |a: u8| Color32::from_rgba_unmultiplied(kind.r(), kind.g(), kind.b(), a);
        painter.circle_filled(tile.center(), TOAST_ICON / 2.0, tint(34));
        paint_status_glyph(painter, tile.center(), 0.62, Tone::of(kind));

        let tx = r.left() + TOAST_PADL + TOAST_ICON + TOAST_GAP;
        let wrap = (r.right() - TOAST_PADR - tx).max(40.0);
        let galley = painter.layout(text.to_string(), FontId::new(TOAST_FONT, FontFamily::Proportional), colors.fg, wrap);
        painter.galley(Pos2::new(tx, cy - galley.size().y / 2.0), galley, colors.fg);
    });
}
