// Dev-only offscreen capture helper: consumes `Event::Screenshot` replies and writes BMP files.
use eframe::egui;

static SHOT_SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn save_bmp(image: &egui::ColorImage, path: &std::path::Path) -> bool {
    let [w, h] = image.size;
    if w == 0 || h == 0 {
        return false;
    }
    let mut rows = Vec::with_capacity(w * h * 4);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = image.pixels[y * w + x];
            let a = p.a() as u32;
            let over = |c: u8, b: u32| ((c as u32) + b * (255 - a) / 255).min(255) as u8;
            rows.extend_from_slice(&[over(p.b(), 0x48), over(p.g(), 0x3E), over(p.r(), 0x3A), 255]);
        }
    }
    let mut out = Vec::with_capacity(54 + rows.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + rows.len()) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&rows);
    std::fs::write(path, out).is_ok()
}

/// Consume any `Event::Screenshot` replies for this viewport and write them into `dir`.
pub fn take_screenshot(ctx: &egui::Context, dir: &std::path::Path) {
    let events = ctx.input(|i| i.events.clone());
    for ev in events {
        if let egui::Event::Screenshot { viewport_id, image } = ev {
            let n = SHOT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let tag: String = format!("{viewport_id:?}").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let _ = save_bmp(&image, &dir.join(format!("shot-{n:02}-{tag}.bmp")));
        }
    }
}
