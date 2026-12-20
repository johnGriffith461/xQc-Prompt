// Floating overlay button (scheme D): a white rounded card that starts as a 28 px brand sparkle
// and expands to 92 px with the action label and a style dropdown. The window itself is clipped by
// the host, so this file paints an opaque rounded card with no transparent margin and no glow.
use super::brand::paint_sparkle;
use super::theme::{mix, sb_font, palette};
use eframe::egui::{self, Color32, Pos2, Rounding, Stroke};

/// No transparent margin: the host window is clipped to the button itself.
pub const PILL_PAD: f32 = 0.0;
/// Corner radius of the button card.
pub const PILL_RAD: f32 = 8.0;
/// Width of the collapsed (icon only) button, in logical pixels.
pub const PILL_COLLAPSED_W: f32 = 28.0;
/// Width of the expanded button, in logical pixels.
pub const PILL_EXPANDED_W: f32 = 92.0;
/// The rightmost strip that opens the style dropdown.
pub const PILL_DROPDOWN_W: f32 = 22.0;
/// Deeper violet used for the destructive "stop" hint.
const PILL_STOP: Color32 = Color32::from_rgb(0xC0, 0x3A, 0x4C);

pub struct PillLook {
    /// 0 = resting, 1 = hovered (animated).
    pub hover: f32,
    /// 0 = up, 1 = pointer down (animated).
    pub press: f32,
    /// Busy elapsed seconds; `None` when idle.
    pub busy: Option<f32>,
    /// While busy and hovered, hint that clicking cancels the rewrite.
    pub cancel_hint: bool,
    /// Seconds since start, drives the idle breathing and sheen.
    pub time: f32,
    /// The rewrite just finished: the badge turns mint for a moment.
    pub success: bool,
}

/// Chevron pointing down, drawn as a stroked polyline so it stays crisp at any DPI.
fn chevron(painter: &egui::Painter, c: Pos2, size: f32, color: Color32, width: f32) {
    painter.add(egui::epaint::Shape::line(
        vec![
            Pos2::new(c.x - size, c.y - size * 0.45),
            Pos2::new(c.x, c.y + size * 0.45),
            Pos2::new(c.x + size, c.y - size * 0.45),
        ],
        Stroke::new(width, color),
    ));
}

/// The four-point brand sparkle, or the busy ring / success check that replaces it.
fn paint_badge(painter: &egui::Painter, center: Pos2, radius: f32, look: &PillLook) {
    let colors = palette(painter.ctx());
    if look.success {
        // Mint check inside a soft mint disc.
        painter.circle_filled(center, radius * 0.92, Color32::from_rgba_unmultiplied(0x34, 0xD3, 0x99, 38));
        painter.add(egui::epaint::Shape::line(
            vec![
                Pos2::new(center.x - radius * 0.42, center.y),
                Pos2::new(center.x - radius * 0.08, center.y + radius * 0.34),
                Pos2::new(center.x + radius * 0.46, center.y - radius * 0.38),
            ],
            Stroke::new(1.9f32, Color32::from_rgb(0x1F, 0xA9, 0x76)),
        ));
        return;
    }
    if let Some(secs) = look.busy {
        // Indeterminate ring: a rotating arc, no fake percentage.
        let spin = look.time * 2.4;
        let r = radius * 0.82;
        painter.circle_stroke(center, r, Stroke::new(1.9f32, colors.track));
        let arc = egui::epaint::Shape::line(
            (0..=18)
                .map(|i| {
                    let a = spin + i as f32 / 18.0 * std::f32::consts::TAU * 0.62;
                    Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r)
                })
                .collect(),
            Stroke::new(1.9f32, colors.accent),
        );
        painter.add(arc);
        let _ = secs;
        return;
    }
    paint_sparkle(painter, center, radius * 1.12);
}

/// Paint the floating button inside `base`. The card is opaque and fills the whole rect so no
/// dark pixels can leak through the rounded corners of the host window.
pub fn paint_pill(painter: &egui::Painter, base: egui::Rect, look: PillLook) {
    let colors = palette(painter.ctx());
    let (h, p) = (look.hover.clamp(0.0, 1.0), look.press.clamp(0.0, 1.0));
    let r = base.shrink(p * 0.6);
    let rad = Rounding::same(PILL_RAD);
    let cy = r.center().y;

    // Card: white, with a hairline border that deepens slightly on hover.
    painter.rect_filled(r, rad, colors.card);
    let border = mix(colors.border, colors.border_hi, h);
    painter.rect_stroke(r, rad, Stroke::new(1.0f32, border));

    // Brand badge on the left.
    let badge_r = (r.height() * 0.34).min(9.5);
    let bx = r.left() + 14.0;
    paint_badge(painter, Pos2::new(bx, cy), badge_r, &look);

    // Action label + style dropdown, only while the card is wide enough for them.
    if r.width() < 52.0 {
        return;
    }
    let tx = bx + badge_r + 9.0;
    let drop_w = PILL_DROPDOWN_W.min(r.width() * 0.28);
    let label_max = (r.right() - drop_w - 6.0) - tx;
    if label_max < 16.0 {
        return;
    }
    let (label, color) = if let Some(secs) = look.busy {
        let text = if look.cancel_hint {
            "停止".to_string()
        } else {
            format!("{:.0}s", secs.max(0.0).floor())
        };
        (text, if look.cancel_hint { PILL_STOP } else { colors.fg })
    } else {
        ("改写".to_string(), colors.fg)
    };
    let galley = painter.layout_no_wrap(label, sb_font(13.0), color);
    painter.galley(Pos2::new(tx, cy - galley.size().y / 2.0), galley, color);

    // Dropdown chevron in the rightmost strip; while busy the strip becomes a stop square.
    let cx = r.right() - drop_w / 2.0;
    if look.busy.is_some() {
        let s = 7.0;
        painter.rect_filled(
            egui::Rect::from_center_size(Pos2::new(cx, cy), egui::vec2(s, s)),
            Rounding::same(1.5),
            colors.accent,
        );
    } else {
        chevron(painter, Pos2::new(cx, cy - 1.0), 4.0, colors.hint, 1.6);
    }
}
