use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct TileSpan {
    pub(super) clipped: Rect,
    pub(super) first: [i64; 2],
    pub(super) end: [i64; 2],
}
impl TileSpan {
    pub(super) fn new(zone: Rect, visible: Rect) -> Option<Self> {
        let clipped = zone.intersect(visible);
        if !clipped.is_finite() || clipped.width() <= 0. || clipped.height() <= 0. {
            return None;
        }
        Some(Self {
            clipped,
            first: [
                (clipped.min.x / TILE_SIZE).floor() as i64,
                (clipped.min.y / TILE_SIZE).floor() as i64,
            ],
            end: [
                (clipped.max.x / TILE_SIZE).ceil() as i64,
                (clipped.max.y / TILE_SIZE).ceil() as i64,
            ],
        })
    }
    pub(super) fn count(self) -> usize {
        let w = self.end[0].saturating_sub(self.first[0]) as u64;
        let h = self.end[1].saturating_sub(self.first[1]) as u64;
        usize::try_from(w.saturating_mul(h)).unwrap_or(usize::MAX)
    }
    pub(super) fn tile(self, x: i64, y: i64) -> (Rect, Rect) {
        let origin = egui::pos2(x as f32 * TILE_SIZE, y as f32 * TILE_SIZE);
        let dst = Rect::from_min_size(origin, Vec2::splat(TILE_SIZE)).intersect(self.clipped);
        let crop = Rect::from_min_max(
            egui::Pos2::ZERO + (dst.min - origin) / TILE_SIZE,
            egui::Pos2::ZERO + (dst.max - origin) / TILE_SIZE,
        );
        (dst, crop)
    }
}

impl Scene {
    pub(super) fn draw_area(
        &mut self,
        p: &egui::Painter,
        cam: Camera,
        world: &World,
        cat: &Catalog,
        atlas: &Atlas,
        config: &Config,
        options: Options,
    ) {
        let area = &world.area;
        let ar = world_rect(
            area.x as f32,
            area.y as f32,
            area.width as f32,
            area.height as f32,
        );
        if ar.is_positive() {
            p.rect_filled(cam.rect(ar), 0., Color32::from_rgb(24, 26, 32));
            p.rect_stroke(
                cam.rect(ar),
                0.,
                Stroke::new(3. * cam.scale, Color32::from_rgb(70, 76, 92)),
                StrokeKind::Inside,
            );
        }
        let mut budget = MAX_TILE_QUADS;
        for z in &area.zones {
            if z.r#type == zone_type::DUMMY_ZONE {
                continue;
            }
            let rect = world_rect(z.x as f32, z.y as f32, z.width as f32, z.height as f32);
            let Some(span) = TileSpan::new(rect, cam.world_rect()) else {
                continue;
            };
            let base = zone_color(
                z.r#type,
                if z.has(crate::proto::Zone::FIELD_BACKGROUND_COLOR) {
                    z.background_color
                } else {
                    0
                },
            );
            let dark = matches!(options.tile, 2 | 3);
            let fill = if dark {
                Color32::from_rgb(
                    (base.r() as f32 * 0.55) as u8,
                    (base.g() as f32 * 0.55) as u8,
                    (base.b() as f32 * 0.55) as u8,
                )
            } else {
                base
            };
            p.rect_filled(cam.rect(rect), 0., fill);
            let texture = if z.has(crate::proto::Zone::FIELD_TEXTURE) {
                z.texture
            } else {
                texture_type::NORMAL_TEXTURE
            };
            zone_frame_name(&mut self.name_scratch, texture, z.r#type, options.tile);
            let mut textured = false;
            if let (Some(tex), Some(frame)) =
                (&atlas.texture, cat.frames.get(self.name_scratch.as_str()))
            {
                let count = span.count();
                if count <= budget {
                    let mut mesh = Mesh::with_texture(tex.id());
                    mesh.vertices.reserve(count * 4);
                    mesh.indices.reserve(count * 6);
                    for y in span.first[1]..span.end[1] {
                        for x in span.first[0]..span.end[0] {
                            let (tile, crop) = span.tile(x, y);
                            mesh.add_rect_with_uv(
                                cam.rect(tile),
                                frame_uv(*frame, cat.atlas_size, crop, false),
                                Color32::WHITE,
                            );
                        }
                    }
                    budget -= count;
                    p.add(Shape::mesh(mesh));
                    textured = true;
                }
            }
            let wash = match z.r#type {
                zone_type::SAFE_ZONE => Some([70, 200, 130, 26]),
                zone_type::EXIT_ZONE => Some([90, 160, 255, 26]),
                zone_type::TELEPORT_ZONE => Some([170, 110, 255, 26]),
                zone_type::VICTORY_ZONE => Some([255, 210, 90, 26]),
                _ => None,
            };
            if let Some(c) = wash {
                p.rect_filled(cam.rect(rect), 0., assets::rgba(c));
            }
            if !textured && config.show_grid && matches!(options.tile, 0 | 2) {
                draw_grid(p, cam, rect, &mut budget);
            }
            if matches!(
                z.r#type,
                zone_type::SAFE_ZONE | zone_type::EXIT_ZONE | zone_type::VICTORY_ZONE
            ) {
                let rim = Color32::from_rgb(
                    base.r().saturating_add(70),
                    base.g().saturating_add(70),
                    base.b().saturating_add(70),
                );
                p.rect_stroke(
                    cam.rect(rect),
                    0.,
                    Stroke::new(2. * cam.scale, rim),
                    StrokeKind::Inside,
                );
            }
        }
    }
}
pub(super) fn zone_color(kind: i32, background: u32) -> Color32 {
    let rgb = background & 0xffffff;
    if rgb != 0 {
        let c = assets::color(rgb);
        let lum = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
        let mix = |channel: u8| {
            (0.055 * 255. + (lum + (channel as f32 - lum) * 0.42) * 0.30).clamp(0., 255.) as u8
        };
        return Color32::from_rgb(mix(c.r()), mix(c.g()), mix(c.b()));
    }
    match kind {
        zone_type::SAFE_ZONE => Color32::from_rgb(38, 74, 52),
        zone_type::ACTIVE_ZONE => Color32::from_rgb(30, 32, 40),
        zone_type::EXIT_ZONE => Color32::from_rgb(40, 60, 86),
        zone_type::TELEPORT_ZONE => Color32::from_rgb(62, 44, 84),
        zone_type::VICTORY_ZONE => Color32::from_rgb(78, 68, 30),
        zone_type::REMOVAL_ZONE => Color32::from_rgb(70, 34, 34),
        _ => Color32::from_rgb(28, 30, 36),
    }
}
pub(super) fn draw_grid(p: &egui::Painter, cam: Camera, zone: Rect, budget: &mut usize) {
    let clipped = zone.intersect(cam.world_rect());
    if 40. * cam.scale < 4. || !clipped.is_positive() {
        return;
    }
    let first = zone.min
        + egui::vec2(
            ((clipped.min.x - zone.min.x) / 40.).ceil() * 40.,
            ((clipped.min.y - zone.min.y) / 40.).ceil() * 40.,
        );
    let nx = ((clipped.max.x - first.x) / 40.).floor().max(-1.) as i64 + 1;
    let ny = ((clipped.max.y - first.y) / 40.).floor().max(-1.) as i64 + 1;
    let stroke = Stroke::new(
        1. / p.ctx().pixels_per_point(),
        Color32::from_white_alpha(10),
    );
    for i in 0..nx.min(*budget as i64) {
        let x = first.x + i as f32 * 40.;
        p.line_segment(
            [
                cam.screen(egui::pos2(x, clipped.min.y)),
                cam.screen(egui::pos2(x, clipped.max.y)),
            ],
            stroke,
        );
        *budget -= 1;
    }
    for i in 0..ny.min(*budget as i64) {
        let y = first.y + i as f32 * 40.;
        p.line_segment(
            [
                cam.screen(egui::pos2(clipped.min.x, y)),
                cam.screen(egui::pos2(clipped.max.x, y)),
            ],
            stroke,
        );
        *budget -= 1;
    }
}
pub(super) fn zone_frame_name(out: &mut String, texture: i32, zone: i32, mode: i32) {
    out.clear();
    let suffix = match zone {
        zone_type::SAFE_ZONE => "Safe",
        zone_type::EXIT_ZONE => "Exit",
        zone_type::TELEPORT_ZONE => "Teleport",
        zone_type::REMOVAL_ZONE => "Removal",
        _ => "Active",
    };
    let shade = if matches!(mode, 2 | 3) {
        "Dark"
    } else {
        "Light"
    };
    match texture {
        texture_type::NORMAL_TEXTURE => {
            let tiled = if matches!(mode, 0 | 2) {
                "Tiles"
            } else {
                "NoTiles"
            };
            let _ = write!(out, "maps/{tiled}/{shade}/Normal{suffix}");
        }
        texture_type::LEAVES_TEXTURE => {
            let _ = write!(out, "maps/{shade}/Leaves{suffix}");
        }
        texture_type::ICE_TEXTURE => {
            let _ = write!(out, "maps/{shade}/Ice");
        }
        texture_type::WOODEN_TEXTURE => {
            let _ = write!(out, "maps/Wooden{suffix}");
        }
        texture_type::BAGUETTE_TEXTURE => {
            let _ = write!(out, "maps/Baguette{suffix}");
        }
        texture_type::ELECTRIC_FIELD_TEXTURE => out.push_str("maps/ElectricField"),
        _ => {}
    }
}
pub(super) fn animated_frame(
    cat: &Catalog,
    scratch: &mut String,
    folder: &str,
    name: &str,
    time: f64,
) -> Option<[u32; 4]> {
    scratch.clear();
    let _ = write!(scratch, "{folder}/{name}");
    if let Some(frame) = cat.frames.get(scratch.as_str()) {
        return Some(*frame);
    }
    let prefix = scratch.len();
    let mut frames = [[0; 4]; 12];
    let mut count = 0;
    for i in 1..=12 {
        scratch.truncate(prefix);
        let _ = write!(scratch, "-{i}");
        let Some(frame) = cat.frames.get(scratch.as_str()) else {
            break;
        };
        frames[count] = *frame;
        count += 1;
    }
    if count == 0 {
        None
    } else {
        let phase = if time.is_finite() {
            (time * 8.).floor().rem_euclid(count as f64) as usize
        } else {
            0
        };
        Some(frames[phase.min(count - 1)])
    }
}
