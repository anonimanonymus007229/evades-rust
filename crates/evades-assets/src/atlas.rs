use super::Catalog;
use egui::{Color32, TextureHandle};

// One shared atlas on CPU decode, one GPU texture; decoded pixels are dropped immediately.
pub struct Atlas {
    pub texture: Option<TextureHandle>,
    pub error: Option<String>,
}
impl Atlas {
    pub fn load(ctx: &egui::Context, catalog: &Catalog) -> Self {
        let result = (|| {
            let image = image::load_from_memory(include_bytes!(
                "../../../assets/packed-texture-0.5aaa5840.webp"
            ))
            .map_err(|e| e.to_string())?
            .into_rgba8();
            if [image.width(), image.height()] != catalog.atlas_size {
                return Err("sprite atlas dimensions do not match frame table".into());
            }
            let size = [image.width() as usize, image.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            Ok(ctx.load_texture("evades-atlas", pixels, egui::TextureOptions::LINEAR))
        })();
        match result {
            Ok(t) => Self {
                texture: Some(t),
                error: None,
            },
            Err(e) => Self {
                texture: None,
                error: Some(e),
            },
        }
    }
    pub fn paint(
        &self,
        painter: &egui::Painter,
        catalog: &Catalog,
        name: &str,
        rect: egui::Rect,
        tint: Color32,
    ) -> bool {
        let (Some(texture), Some([x, y, w, h])) = (&self.texture, catalog.frames.get(name)) else {
            return false;
        };
        let size = catalog.atlas_size;
        // Half-texel inset avoids bleeding from neighbouring packed sprites.
        let uv = egui::Rect::from_min_max(
            egui::pos2(
                (*x as f32 + 0.5) / size[0] as f32,
                (*y as f32 + 0.5) / size[1] as f32,
            ),
            egui::pos2(
                (*x as f32 + *w as f32 - 0.5) / size[0] as f32,
                (*y as f32 + *h as f32 - 0.5) / size[1] as f32,
            ),
        );
        painter.image(texture.id(), rect, uv, tint);
        true
    }
}
