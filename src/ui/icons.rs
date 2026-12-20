// Small procedural vector icons: status glyphs shared by the toast, banners and icon tiles, the
// five navigation-rail icons, and the scheme-D star badge. Drawn with plain shapes so they stay
// crisp at every DPI and need no image assets.
use super::theme::{mix, ACCENT, DANGER, HINT, INFO, OKC, WARN, WHITE};
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Info,
    Warn,
    Danger,
    Accent,
    Neutral,
}

impl Tone {
    pub fn of(kind: Color32) -> Tone {
        if kind == OKC {
            Tone::Ok
        } else if kind == INFO {
            Tone::Info
        } else if kind == WARN {
            Tone::Warn
        } else if kind == DANGER {
            Tone::Danger
        } else if kind == HINT {
            Tone::Neutral
        } else {
            Tone::Accent
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Tone::Ok => OKC,
            Tone::Info => INFO,
            Tone::Warn => WARN,
            Tone::Danger => DANGER,
            Tone::Accent => ACCENT,
            Tone::Neutral => HINT,
        }
    }
}

/// Rounded stroke: polyline plus end/joint dots so the caps look round at any angle.
fn round_line(painter: &Painter, pts: &[Pos2], w: f32, color: Color32) {
    painter.add(Shape::line(pts.to_vec(), Stroke::new(w, color)));
    for p in pts {
        painter.circle_filled(*p, w * 0.5, color);
    }
}

/// Status glyph centred on `c`; `u` scales the 26 px icon-tile glyph (1.0 = toast tile size).
pub fn paint_status_glyph(painter: &Painter, c: Pos2, u: f32, tone: Tone) {
    let ink = mix(tone.color(), WHITE, 0.22);
    let w = (2.2 * u).max(1.5);
    match tone {
        Tone::Ok => round_line(
            painter,
            &[
                Pos2::new(c.x - 5.6 * u, c.y + 0.2 * u),
                Pos2::new(c.x - 1.9 * u, c.y + 3.9 * u),
                Pos2::new(c.x + 5.8 * u, c.y - 4.0 * u),
            ],
            w,
            ink,
        ),
        Tone::Info => {
            painter.circle_filled(Pos2::new(c.x, c.y - 5.5 * u), (1.45 * u).max(1.1), ink);
            round_line(painter, &[Pos2::new(c.x, c.y - 0.8 * u), Pos2::new(c.x, c.y + 5.2 * u)], (2.4 * u).max(1.6), ink);
        }
        Tone::Warn => {
            round_line(painter, &[Pos2::new(c.x, c.y - 5.6 * u), Pos2::new(c.x, c.y + 0.6 * u)], (2.4 * u).max(1.6), ink);
            painter.circle_filled(Pos2::new(c.x, c.y + 4.9 * u), (1.45 * u).max(1.1), ink);
        }
        Tone::Danger => {
            round_line(painter, &[Pos2::new(c.x - 4.6 * u, c.y - 4.6 * u), Pos2::new(c.x + 4.6 * u, c.y + 4.6 * u)], w, ink);
            round_line(painter, &[Pos2::new(c.x + 4.6 * u, c.y - 4.6 * u), Pos2::new(c.x - 4.6 * u, c.y + 4.6 * u)], w, ink);
        }
        _ => {
            painter.circle_filled(c, (3.2 * u).max(2.0), ink);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavIcon {
    /// Model connection: a microchip.
    Api,
    /// Rewrite styles: a pen nib.
    Style,
    /// Appearance: a painter's palette.
    Appearance,
    /// Shortcuts: a keyboard.
    Shortcuts,
    /// Advanced: a gear.
    Advanced,
}

/// 18 px navigation glyph centred on `c`.
pub fn paint_nav_icon(painter: &Painter, c: Pos2, icon: NavIcon, color: Color32) {
    let stroke = Stroke::new(1.6f32, color);
    match icon {
        NavIcon::Api => {
            // Microchip: rounded square body, pins on four sides, notch marker.
            let body = Rect::from_center_size(c, egui::vec2(11.0, 11.0));
            painter.rect_stroke(body, egui::Rounding::same(2.6), stroke);
            painter.circle_filled(c, 1.7, color);
            for i in -1..=1 {
                let off = i as f32 * 3.6;
                painter.line_segment([Pos2::new(c.x + off, body.top() - 3.2), Pos2::new(c.x + off, body.top())], stroke);
                painter.line_segment([Pos2::new(c.x + off, body.bottom()), Pos2::new(c.x + off, body.bottom() + 3.2)], stroke);
                painter.line_segment([Pos2::new(body.left() - 3.2, c.y + off), Pos2::new(body.left(), c.y + off)], stroke);
                painter.line_segment([Pos2::new(body.right(), c.y + off), Pos2::new(body.right() + 3.2, c.y + off)], stroke);
            }
        }
        NavIcon::Style => {
            // Pen nib: diagonal barrel, slit and a rounded tip.
            let tip = Pos2::new(c.x - 5.4, c.y + 5.4);
            let top = Pos2::new(c.x + 5.0, c.y - 5.0);
            round_line(painter, &[Pos2::new(tip.x, tip.y), Pos2::new(top.x, top.y)], 1.7, color);
            round_line(painter, &[Pos2::new(tip.x, tip.y), Pos2::new(tip.x + 4.2, tip.y - 4.2)], 1.7, color);
            painter.circle_filled(tip, 1.5, color);
        }
        NavIcon::Appearance => {
            // Palette: rounded blob with a thumb hole and three paint dots.
            let body = Rect::from_center_size(c, egui::vec2(16.0, 13.0));
            painter.rect_stroke(body, egui::Rounding::same(6.0), stroke);
            painter.circle_filled(Pos2::new(c.x + 4.4, c.y - 3.4), 1.5, color);
            painter.circle_filled(Pos2::new(c.x + 0.4, c.y - 4.4), 1.5, color);
            painter.circle_filled(Pos2::new(c.x - 3.6, c.y - 2.8), 1.5, color);
            painter.circle_stroke(Pos2::new(c.x + 4.0, c.y + 3.2), 1.7, Stroke::new(1.4f32, color));
        }
        NavIcon::Shortcuts => {
            // Keyboard: rounded body, a few key marks.
            let body = Rect::from_center_size(c, egui::vec2(17.0, 11.0));
            painter.rect_stroke(body, egui::Rounding::same(2.6), stroke);
            for (dx, dy) in [(-5.4f32, -2.2f32), (-1.8, -2.2), (1.8, -2.2), (5.4, -2.2), (-3.6, 1.6), (0.0, 1.6), (3.6, 1.6)] {
                painter.circle_filled(Pos2::new(c.x + dx, c.y + dy), 0.85, color);
            }
            painter.line_segment([Pos2::new(c.x - 5.4, c.y + 1.6), Pos2::new(c.x + 5.4, c.y + 1.6)], Stroke::new(1.2f32, color));
        }
        NavIcon::Advanced => {
            // Gear: eight teeth around a ring.
            painter.circle_stroke(c, 4.6, Stroke::new(1.6f32, color));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = egui::vec2(a.cos(), a.sin());
                painter.line_segment([c + d * 5.2, c + d * 7.6], Stroke::new(1.7f32, color));
            }
            painter.circle_stroke(c, 1.8, Stroke::new(1.4f32, color));
        }
    }
}
