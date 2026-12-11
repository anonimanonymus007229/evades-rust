use egui::{Color32, TextureHandle};
use std::collections::BTreeMap;

// The reference uses hard-edged SDL rectangles, not egui's feathered edges.
pub fn reference_rect(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    if rect.width() > 0. && rect.height() > 0. && color.a() > 0 {
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(rect, color);
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn reference_mask(bucket: u16, thickness: u16) -> egui::ColorImage {
    let size = usize::from(bucket) * 2 + 2;
    let center = size as f32 * 0.5;
    let outer = f32::from(bucket);
    let inner = (outer - f32::from(thickness)).max(0.);
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let d = (dx * dx + dy * dy).sqrt();
            let mut alpha = (outer - d + 0.5).clamp(0., 1.);
            if thickness != 0 {
                alpha *= 1. - (inner - d + 0.5).clamp(0., 1.);
            }
            pixels.push(Color32::from_white_alpha((alpha * 255. + 0.5) as u8));
        }
    }
    egui::ColorImage::new([size, size], pixels)
}

pub fn reference_circle(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    color: Color32,
    thickness: Option<f32>,
) {
    let ctx = painter.ctx();
    let physical = radius * ctx.pixels_per_point();
    if physical < if thickness.is_some() { 0.5 } else { 0.35 } || color.a() == 0 {
        return;
    }
    let mut bucket = ((physical + 0.5) as u16).clamp(1, 512);
    if bucket > 64 {
        bucket = ((bucket + 3) & !3).min(512);
    }
    let stroke = thickness.map_or(0, |v| {
        ((v * ctx.pixels_per_point() + 0.5) as u16).clamp(1, 512)
    });
    let key = (bucket, stroke);
    type Masks = BTreeMap<(u16, u16), TextureHandle>;
    let id = egui::Id::unique("reference-circle-masks");
    let cached = ctx.data_mut(|data| data.get_temp_mut_or_default::<Masks>(id).get(&key).cloned());
    let texture = cached.unwrap_or_else(|| {
        let texture = ctx.load_texture(
            "reference-circle",
            reference_mask(bucket, stroke),
            egui::TextureOptions::NEAREST,
        );
        ctx.data_mut(|data| {
            let masks = data.get_temp_mut_or_default::<Masks>(id);
            if masks.len() >= 128
                && let Some(evicted) = masks.keys().next().copied()
            {
                masks.remove(&evicted);
            }
            masks.insert(key, texture.clone());
        });
        texture
    });
    // Preserve the reference's padded mask mapped into a 2r destination.
    painter.image(
        texture.id(),
        egui::Rect::from_center_size(center, egui::Vec2::splat(radius * 2.)),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        color,
    );
}

// Match the native reference's system typeface without redistributing OS fonts.
pub fn install_reference_font(ctx: &egui::Context) {
    use std::io::Read;
    for path in [
        "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ] {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.is_empty()
            || bytes.len() > 4 * 1024 * 1024
        {
            continue;
        }
        let mut fonts = egui::FontDefinitions::default();
        let mut fallback = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.font_data.insert(
            "cpp-reference".into(),
            egui::FontData::from_owned(bytes).into(),
        );
        fallback.insert(0, "cpp-reference".into());
        fonts
            .families
            .insert(egui::FontFamily::Name("cpp-reference".into()), fallback);
        ctx.set_fonts(fonts);
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("cpp-reference-font"), true));
        break;
    }
}

pub fn reference_font(ctx: &egui::Context) -> egui::FontId {
    let installed = ctx.data(|data| {
        data.get_temp::<bool>(egui::Id::unique("cpp-reference-font"))
            .unwrap_or(false)
    });
    egui::FontId::new(
        15.,
        if installed {
            egui::FontFamily::Name("cpp-reference".into())
        } else {
            egui::FontFamily::Proportional
        },
    )
}

#[cfg(test)]
mod reference_font_tests {
    use super::*;

    #[test]
    fn reference_circle_mask_preserves_sdl_padding_and_ring_coverage() {
        let filled = reference_mask(2, 0);
        let ring = reference_mask(2, 1);
        assert_eq!(filled.resolution(), [6, 6]);
        assert_eq!(filled.pixels()[0].a(), 0);
        assert_eq!(filled.pixels()[2 * 6 + 2].a(), 255);
        assert_eq!(ring.pixels()[2 * 6 + 2].a(), 53);
    }

    #[test]
    fn reference_font_falls_back_without_native_registration() {
        let ctx = egui::Context::default();
        assert_eq!(reference_font(&ctx), egui::FontId::proportional(15.));
    }

    #[test]
    fn reference_font_registration_preserves_default_families() {
        let ctx = egui::Context::default();
        install_reference_font(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx();
            let reference = reference_font(ctx);
            let (size, default_size) = ctx.fonts_mut(|fonts| {
                (
                    fonts
                        .layout_no_wrap("Choose your hero".into(), reference, Color32::WHITE)
                        .size(),
                    fonts
                        .layout_no_wrap(
                            "Default UI".into(),
                            egui::FontId::proportional(15.),
                            Color32::WHITE,
                        )
                        .size(),
                )
            });
            assert!(size.x > 0. && size.y > 0. && default_size.x > 0.);
            println!("REFERENCE_FONT_METRICS width={} height={}", size.x, size.y);
        });
        output.textures_delta.clear();
    }
}
