//! Look & feel: design tokens, painted widgets, overlay pill, toast, settings window and
//! offscreen capture helpers. Split by responsibility; this module is the public facade.
pub mod brand;
pub mod icons;
pub mod pill;
pub mod settings;
pub mod shot;
pub mod theme;
pub mod toast;
pub mod widgets;

pub use brand::badge_texture;
pub use pill::{paint_pill, PillLook, PILL_COLLAPSED_W, PILL_DROPDOWN_W, PILL_EXPANDED_W, PILL_PAD};
pub use settings::render_settings;
pub use shot::take_screenshot;
pub use theme::{install_fonts, DANGER, HINT, INFO, OKC, WARN};
pub use toast::{paint_toast, toast_size};

/// Derive native window icons from the same artwork used by the floating control.
pub fn window_icon() -> eframe::egui::IconData {
    let image = badge_texture();
    eframe::egui::IconData {
        width: image.width() as u32,
        height: image.height() as u32,
        rgba: image.pixels.iter().flat_map(|pixel| pixel.to_srgba_unmultiplied()).collect(),
    }
}
