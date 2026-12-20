// Brand mark: a violet four-point sparkle with a hollow centre (scheme D). The mark is rendered
// once at startup as a 128 px RGBA texture with mipmaps; the settings sidebar and the floating
// pill both reuse it, so the identity stays identical at every size.
use eframe::egui::{self, Color32, Pos2};

/// Outer radius of the mark inside the texture. The texture coordinates run from -1 to 1 across
/// the image, so 0.94 leaves a hairline of transparency around the tips.
const R: f32 = 0.94;
/// The hollow centre is this fraction of the outer radius.
const H: f32 = 0.39;

// Rounded tips and concave sides, with a sharper diamond cutout in the centre.
fn profile(theta: f32) -> f32 {
    let t = (2.0 * theta).sin();
    (1.0 + 3.25 * (t * t).powf(1.24)).sqrt().recip()
}

fn hole_profile(theta: f32) -> f32 {
    (1.0 + 1.8 * (2.0 * theta).sin().abs()).sqrt().recip()
}

/// Diagonal violet ramp of the mark: light lavender in the top-left, deeper violet bottom-right.
fn ramp(t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix8 = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * t;
    Color32::from_rgb(mix8(0xBC, 0x80) as u8, mix8(0xA2, 0x61) as u8, mix8(0xFF, 0xFA) as u8)
}

/// The brand mark as an RGBA texture: transparent outside the sparkle, a hollow centre, and a
/// diagonal violet gradient inside the band.
pub fn badge_texture() -> egui::ColorImage {
    const S: usize = 128;
    const SS: usize = 3; // supersampling factor per axis
    let mut px = vec![Color32::TRANSPARENT; S * S];
    for py in 0..S {
        for pxx in 0..S {
            let (mut sr, mut sg, mut sb, mut sa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (pxx as f32 + (sx as f32 + 0.5) / SS as f32) / S as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / S as f32;
                    let dx = (x - 0.5) * 2.0;
                    let dy = (y - 0.5) * 2.0;
                    let r = (dx * dx + dy * dy).sqrt() / R;
                    if r > 1.6 {
                        continue;
                    }
                    let theta = dy.atan2(dx);
                    if r > profile(theta) || r < H * hole_profile(theta) {
                        continue;
                    }
                    let c = ramp((x + y) * 0.5);
                    sr += c.r() as f32;
                    sg += c.g() as f32;
                    sb += c.b() as f32;
                    sa += 1.0;
                }
            }
            if sa <= 0.0 {
                continue;
            }
            let q = |v: f32| (v / sa).round().clamp(0.0, 255.0) as u8;
            let alpha = (sa / (SS * SS) as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
            // egui stores premultiplied colour: scale the channels by the coverage.
            let a = alpha as f32 / 255.0;
            px[py * S + pxx] = Color32::from_rgba_premultiplied(
                (q(sr) as f32 * a).round() as u8,
                (q(sg) as f32 * a).round() as u8,
                (q(sb) as f32 * a).round() as u8,
                alpha,
            );
        }
    }
    egui::ColorImage { size: [S, S], pixels: px }
}

pub fn paint_sparkle(painter: &egui::Painter, center: Pos2, radius: f32) {
    let texture = painter.ctx().data_mut(|data| {
        data.get_temp::<egui::TextureHandle>(egui::Id::new("star_texture"))
    });
    if let Some(texture) = texture {
        painter.image(texture.id(), egui::Rect::from_center_size(center, egui::Vec2::splat(radius * 2.0)),
            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
}
