use super::*;

#[derive(Clone, Copy)]
pub(super) struct Particle {
    pub(super) pos: Pos2,
    pub(super) velocity: Vec2,
    pub(super) life: f32,
    pub(super) total: f32,
    pub(super) size: f32,
    pub(super) color: Color32,
}
pub(super) struct CastWatch {
    pub(super) cooldowns: [f32; 3],
    pub(super) epoch: u64,
}

impl Scene {
    pub(super) fn draw_auras(
        &self,
        p: &egui::Painter,
        cam: Camera,
        world: &World,
        cat: &Catalog,
        config: &Config,
        options: Options,
    ) {
        for &index in &self.effect_sources {
            let e = &world.entities[index];
            let pos = world.entity_pos(e, config.interpolate);
            let center = egui::pos2(pos[0], pos[1]);
            for ef in &e.state.effects {
                if ef.removed || !ef.has(Effect::FIELD_EFFECT_TYPE) {
                    continue;
                }
                let Some(v) = usize::try_from(ef.effect_type)
                    .ok()
                    .and_then(|i| cat.effects.get(i))
                else {
                    continue;
                };
                if v.internal || v.fill[3] == 0 {
                    continue;
                }
                if v.name == "Flashlight" {
                    let color = effect_color(v.fill, options.additive);
                    if !ef.has(Effect::FIELD_INPUT_ANGLE) || !ef.input_angle.is_finite() {
                        continue;
                    }
                    let distance = if ef.has(Effect::FIELD_RADIUS) && ef.radius > 0. {
                        finite(ef.radius, v.end)
                    } else {
                        v.end
                    };
                    if !cam.visible_circle(center, distance) {
                        continue;
                    }
                    let half = v.start.to_radians() * 0.5;
                    let mut points = Vec::with_capacity(22);
                    points.push(cam.screen(center));
                    for i in 0..=20 {
                        let angle = ef.input_angle - half + i as f32 / 20. * half * 2.;
                        points.push(cam.screen(center + Vec2::angled(angle) * distance));
                    }
                    p.add(Shape::convex_polygon(points, color, Stroke::NONE));
                } else if ef.has(Effect::FIELD_RADIUS)
                    && ef.radius > 0.
                    && cam.visible_circle(center, ef.radius)
                {
                    // C++ circles use alpha-blended mask textures even when the
                    // surrounding geometry pass is additive. Keep the catalog's
                    // opacity instead of adding the aura color to the ground.
                    circle(p, cam, center, ef.radius, assets::rgba(v.fill));
                    if v.outline && v.stroke[3] > 0 {
                        ring(p, cam, center, ef.radius, 2., assets::rgba(v.stroke));
                    }
                }
            }
        }
    }
    pub(super) fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng & 0xffffff) as f32 / 0x1000000 as f32
    }
    pub(super) fn detect_casts(
        &mut self,
        world: &World,
        e: &WorldEntity,
        cat: &Catalog,
        interpolate: bool,
    ) {
        let s = &e.state;
        let watch = self.casts.entry(s.id).or_insert(CastWatch {
            cooldowns: [0.; 3],
            epoch: self.epoch,
        });
        watch.epoch = self.epoch;
        let mut bursts = 0;
        for (i, slot) in [&s.ability_one, &s.ability_two, &s.ability_three]
            .iter()
            .enumerate()
        {
            if let Some(ab) = slot.as_deref()
                && ab.has(crate::proto::Ability::FIELD_COOLDOWN)
            {
                let now = finite(ab.cooldown, 0.);
                if now > watch.cooldowns[i] + 0.15 {
                    bursts += 1;
                }
                watch.cooldowns[i] = now;
            }
        }
        if bursts == 0 {
            return;
        }
        let pos = world.entity_pos(e, interpolate);
        let center = egui::pos2(pos[0], pos[1]);
        let radius = if pos[2] > 0. {
            finite(pos[2], 15.)
        } else {
            15.
        };
        let color = cat
            .hero(s.hero_type)
            .map_or(assets::color(0xe05a5a), |h| assets::color(h.fill));
        for _ in 0..bursts {
            for i in 0..14 {
                let angle = i as f32 / 14. * TAU + self.random() * 0.5;
                let speed = radius * 7. * (0.55 + self.random() * 0.65);
                let life = 0.55 * (0.7 + self.random() * 0.6);
                let size = 2. + self.random() * 2.5;
                self.add_particle(Particle {
                    pos: center,
                    velocity: Vec2::angled(angle) * speed,
                    life,
                    total: life,
                    size,
                    color,
                });
            }
        }
    }
    pub(super) fn add_particle(&mut self, particle: Particle) {
        if self.particles.len() < MAX_PARTICLES {
            self.particles.push(particle);
        } else {
            self.particles[self.next_particle] = particle;
            self.next_particle = (self.next_particle + 1) % MAX_PARTICLES;
        }
    }
    pub(super) fn update_particles(&mut self, dt: f32) {
        for p in &mut self.particles {
            p.life -= dt;
            p.pos += p.velocity * dt;
            p.velocity.y += 220. * dt * 0.35;
            p.velocity.x *= 1. - (dt * 2.6).min(1.);
            p.velocity.y *= 1. - (dt * 1.6).min(1.);
        }
        self.particles.retain(|p| p.life > 0.);
        if self.next_particle >= self.particles.len() {
            self.next_particle = 0;
        }
    }
}
