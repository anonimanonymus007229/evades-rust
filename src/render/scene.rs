use super::*;

/// Retains index buckets and string scratch across frames; never clones entities.
/// Bucket/watch capacity tracks the local entity/player high-water marks. Spark
/// storage is capped at 1024; tile mesh generation at 4096 quads for the whole
/// frame. Painter owns its per-frame shapes/meshes, so command allocations are
/// not claimed to be zero. Under tile overload an entire zone uses the flat
/// fallback instead of painting a partial texture or growing an unbounded mesh.
pub struct Scene {
    pub(super) layers: [Vec<usize>; 4],
    pub(super) effect_sources: Vec<usize>,
    pub(super) casts: HashMap<i32, CastWatch>,
    pub(super) world_epoch: Option<u64>,
    pub(super) epoch: u64,
    pub(super) particles: Vec<Particle>,
    pub(super) next_particle: usize,
    pub(super) rng: u32,
    pub(super) last_time: Option<f64>,
    pub(super) lighting_alpha: f32,
    pub(super) name_scratch: String,
    pub(super) text_scratch: String,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            layers: std::array::from_fn(|_| Vec::new()),
            effect_sources: Vec::new(),
            casts: HashMap::new(),
            world_epoch: None,
            epoch: 0,
            particles: Vec::with_capacity(MAX_PARTICLES),
            next_particle: 0,
            rng: 0x9e3779b9,
            last_time: None,
            lighting_alpha: 0.,
            name_scratch: String::with_capacity(192),
            text_scratch: String::with_capacity(32),
        }
    }
}
impl Scene {
    /// Clear map/session-local effects when a connection is replaced.
    pub fn clear(&mut self) {
        for layer in &mut self.layers {
            layer.clear();
        }
        self.effect_sources.clear();
        self.casts.clear();
        self.particles.clear();
        self.next_particle = 0;
        self.last_time = None;
        self.lighting_alpha = 0.;
        self.world_epoch = None;
    }
    pub(super) fn sync_world(&mut self, world: &World) {
        let epoch = world.motion_epoch();
        if self.world_epoch != Some(epoch) {
            self.clear();
            self.world_epoch = Some(epoch);
        }
    }
    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        world: &World,
        catalog: &Catalog,
        atlas: &Atlas,
        config: &Config,
        time: f64,
    ) {
        if !rect.is_finite() || !rect.is_positive() {
            return;
        }
        self.sync_world(world);
        let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        let center = world
            .own()
            .map(|e| world.entity_pos(e, config.interpolate))
            .map(|p| [p[0], p[1]])
            .unwrap_or([
                world.area.x as f32 + world.area.width as f32 * 0.5,
                world.area.y as f32 + world.area.height as f32 * 0.5,
            ]);
        let cam = Camera::new(center, rect, config.zoom, painter.ctx().pixels_per_point());
        let options = Options::new(config, catalog);
        let time = if time.is_finite() {
            time
        } else {
            self.last_time.unwrap_or(0.)
        };
        let dt = self
            .last_time
            .map_or(0., |last| (time - last).clamp(0., 0.1) as f32);
        self.last_time = Some(time);
        self.update_particles(dt);
        if !options.particles {
            self.particles.clear();
            self.casts.clear();
        }
        for layer in &mut self.layers {
            layer.clear();
        }
        self.effect_sources.clear();
        self.epoch = self.epoch.wrapping_add(1);
        for (index, entity) in world.entities.iter().enumerate() {
            let s = &entity.state;
            if s.removed {
                continue;
            }
            let v = visual(catalog, s.entity_type);
            let layer = match v.kind.as_str() {
                "Wall" => 0,
                "Region" | "Decor" => 1,
                "Player" => 3,
                _ => 2,
            };
            self.layers[layer].push(index);
            if !s.effects.is_empty() {
                self.effect_sources.push(index);
            }
            if options.particles && v.kind == "Player" {
                self.detect_casts(world, entity, catalog, config.interpolate);
            }
        }
        self.casts.retain(|_, w| w.epoch == self.epoch);
        painter.rect_filled(rect, 0., Color32::from_rgb(9, 10, 13));
        // No global_entities: those coordinates belong to arbitrary other areas.
        for n in 0..self.layers[0].len() {
            let e = &world.entities[self.layers[0][n]];
            self.draw_entity(
                &painter, cam, world, e, catalog, atlas, config, options, time,
            );
        }
        self.draw_area(&painter, cam, world, catalog, atlas, config, options);
        self.draw_auras(&painter, cam, world, catalog, config, options);
        for layer in 1..=3 {
            for n in 0..self.layers[layer].len() {
                let e = &world.entities[self.layers[layer][n]];
                self.draw_entity(
                    &painter, cam, world, e, catalog, atlas, config, options, time,
                );
            }
        }
        for p in &self.particles {
            if cam.visible_circle(p.pos, p.size) {
                let t = (p.life / p.total).clamp(0., 1.);
                circle(
                    &painter,
                    cam,
                    p.pos,
                    p.size * (0.4 + 0.6 * t),
                    tint(p.color, t),
                );
            }
        }
        let target = if world.area.has(crate::proto::Area::FIELD_LIGHTING) {
            let lit = finite(world.area.lighting, 1.).clamp(0., 1.);
            if lit >= 0.999 {
                0.
            } else {
                (1. - lit)
                    * if options.enhanced_lighting {
                        240. / 255.
                    } else {
                        190. / 255.
                    }
            }
        } else {
            0.
        };
        // Same ~500ms settling as the C++ 0.15/frame filter, independent of FPS.
        self.lighting_alpha += (target - self.lighting_alpha) * (1. - 0.85_f32.powf(dt * 60.));
        if self.lighting_alpha > 0.005 {
            painter.rect_filled(
                rect,
                0.,
                Color32::from_black_alpha((self.lighting_alpha * 255.) as u8),
            );
        }
        if config.entity_properties {
            for e in &world.entities {
                let s = &e.state;
                if s.removed
                    || (!config.entity_properties_players
                        && visual(catalog, s.entity_type).kind == "Player")
                {
                    continue;
                }
                let pos = world.entity_pos(e, config.interpolate);
                let center = egui::pos2(pos[0], pos[1]);
                let radius = finite(
                    pos[2],
                    e.collision_radius(visual(catalog, s.entity_type).radius),
                )
                .max(0.);
                if !cam.visible_circle(center, radius) {
                    continue;
                }
                let anchor = cam.screen(center) + Vec2::new(0., radius * cam.scale + 2.);
                let available = rect.bottom() - anchor.y;
                if available <= 0. {
                    continue;
                }
                s.property_text(&mut self.name_scratch);
                if self.name_scratch.is_empty() {
                    continue;
                }
                let font = egui::FontId::monospace(11.);
                let mut galley =
                    painter.layout_no_wrap(self.name_scratch.clone(), font, Color32::WHITE);
                let fit = (available / galley.size().y)
                    .min(rect.width() / galley.size().x)
                    .min(1.);
                if fit < 1. {
                    galley = painter.layout_no_wrap(
                        self.name_scratch.clone(),
                        egui::FontId::monospace(11. * fit),
                        Color32::WHITE,
                    );
                }
                let x = (anchor.x - galley.size().x * 0.5).clamp(
                    rect.left(),
                    (rect.right() - galley.size().x).max(rect.left()),
                );
                painter.galley(egui::pos2(x, anchor.y), galley, Color32::WHITE);
            }
        }
    }
}
