use super::*;

pub(super) fn entity_opacity(s: &Entity, kind: &str, fading: bool) -> f32 {
    let mut opacity = alpha(s);
    if !fading && kind != "Player" && opacity > 0.02 {
        opacity = 1.;
    }
    // Keep harmless enemies at 30% opacity, even with fading disabled.
    if s.is_harmless && matches!(kind, "Enemy" | "Sniper" | "Star") {
        opacity *= 0.3;
    }
    opacity
}

impl Scene {
    pub(super) fn draw_entity(
        &mut self,
        p: &egui::Painter,
        cam: Camera,
        world: &World,
        e: &WorldEntity,
        cat: &Catalog,
        atlas: &Atlas,
        config: &Config,
        options: Options,
        time: f64,
    ) {
        let s = &e.state;
        // Local compound crystal shapes have explicit flattened geometry.
        // Do not interpret the official server's unverified point packing.
        if s.image_name == "local_crystal_wall" {
            for n in s.crystal_wall_nodes.chunks_exact(4).take(20) {
                if n.iter().all(|x| x.is_finite()) {
                    let center = egui::pos2(s.x + n[0], s.y + n[1]);
                    if cam.visible_circle(center, n[2].max(0.)) {
                        circle(
                            p,
                            cam,
                            center,
                            n[2],
                            if n[3] > 0. {
                                Color32::from_rgb(147, 147, 147)
                            } else {
                                Color32::from_rgba_unmultiplied(147, 147, 147, 110)
                            },
                        );
                        ring(p, cam, center, n[2], 2., Color32::from_rgb(88, 78, 106));
                    }
                }
            }
            return;
        }
        if s.image_name == "local_crystal_beam" {
            let points: Vec<_> = s
                .beam_points
                .chunks_exact(2)
                .take(512)
                .filter(|p| p.iter().all(|x| x.is_finite()))
                .map(|p| cam.screen(egui::pos2(p[0], p[1])))
                .collect();
            let width = s.beam_thickness.max(0.) * 2. * cam.scale;
            if points.len() > 1 && width.is_finite() && width > 0. {
                let color = if s.is_harmless {
                    Color32::from_rgba_unmultiplied(192, 41, 122, 100)
                } else {
                    Color32::from_rgb(192, 41, 122)
                };
                p.add(egui::Shape::line(points, Stroke::new(width, color)));
            }
            return;
        }
        let v = visual(cat, s.entity_type);
        let pos = world.entity_pos(e, config.interpolate);
        let center = egui::pos2(pos[0], pos[1]);
        let resolved_radius = e.collision_radius(v.radius);
        let mut radius = if pos[2].is_finite() && pos[2] > 0. {
            pos[2]
        } else {
            finite(resolved_radius, v.radius)
        };
        if v.kind == "Player" && radius <= 0. {
            radius = 15.;
        }
        let mut a = entity_opacity(s, &v.kind, options.fading);
        if s.entity_type == crate::proto::entity_type::PELLET {
            if !options.toggle_pellets {
                return;
            }
            a *= options.pellet_alpha;
        }
        if a <= 0.004 || v.kind == "Invisible" {
            return;
        }
        if matches!(v.kind.as_str(), "Decor" | "Region") && !options.background {
            return;
        }
        let vr = if s.has(Entity::FIELD_VISUAL_RADIUS) && s.visual_radius > 0. {
            finite(s.visual_radius, radius)
        } else {
            radius
        };
        // Named non-player art is the entity, including Region backgrounds.
        // Resolve before archetype fallbacks; cull sprites by their footprint,
        // not by an unrelated rectangle/hitbox dimension.
        let sprite_name = if s.image_name == "torch_upside_down" {
            "torch"
        } else {
            &s.image_name
        };
        if v.kind != "Player"
            && !sprite_name.is_empty()
            && atlas.texture.is_some()
            && animated_frame(cat, &mut self.name_scratch, "entities", sprite_name, time).is_some()
        {
            if cam.visible_circle(center, vr.max(radius).max(24.)) {
                self.sprite(
                    p,
                    cat,
                    atlas,
                    "entities",
                    &s.image_name,
                    cam.rect(Rect::from_center_size(center, Vec2::splat(vr * 2.))),
                    a,
                    time,
                );
                draw_status(p, cam, s, center, vr, a, options.additive, time as f32);
                draw_health(p, cam, s, center, vr, a);
            }
            return;
        }
        if matches!(v.kind.as_str(), "Wall" | "Region") {
            let width = if s.has(Entity::FIELD_WIDTH) {
                s.width
            } else {
                radius * 2.
            };
            let height = if s.has(Entity::FIELD_HEIGHT) {
                s.height
            } else {
                radius * 2.
            };
            let rect = world_rect(center.x, center.y, width, height);
            if !rect.is_finite() || !rect.is_positive() || !rect.intersects(cam.world_rect()) {
                return;
            }
            p.rect_filled(
                cam.rect(rect),
                0.,
                if v.kind == "Wall" {
                    Color32::from_rgb(9, 10, 13)
                } else {
                    tint(assets::color(v.fill), 0.14 * a)
                },
            );
            return;
        }
        if !cam.visible_circle(center, vr.max(radius).max(24.)) {
            return;
        }
        if v.kind == "Player" {
            self.draw_player(
                p,
                cam,
                center,
                radius,
                s,
                s.id == world.self_id,
                cat,
                atlas,
                config,
                options,
                a,
                time,
            );
            return;
        }
        let fill = if s.is_harmless {
            Color32::from_rgb(110, 114, 124)
        } else {
            assets::color(v.fill)
        };
        let outline = assets::color(v.stroke);
        let t = time as f32;
        match v.kind.as_str() {
            "Dome" => {
                circle(p, cam, center, radius, tint(fill, 0.14 * a));
                ring(p, cam, center, radius, 3., tint(fill, 0.85 * a));
            }
            "Item" => {
                if options.additive {
                    glow(
                        p,
                        cam,
                        center,
                        radius * 2.6 * (1. + 0.1 * (t * 3.4).sin()),
                        tint(fill, 0.42 * a),
                        true,
                    );
                }
                circle(p, cam, center, radius, tint(fill, a));
                ring(p, cam, center, radius, 2., tint(Color32::WHITE, 0.75 * a));
            }
            "Ghost" => {
                circle(p, cam, center, radius, tint(fill, 0.2 * a));
                ring(p, cam, center, radius, 2., tint(fill, 0.8 * a));
            }
            "Projectile" => {
                let radius = if radius > 0. { radius } else { 6. };
                circle(p, cam, center, radius, tint(fill, a));
                if options.projectile_outlines && radius > 4. {
                    ring(p, cam, center, radius, 1.5, tint(outline, a));
                }
            }
            "Star" => {
                if options.additive {
                    glow(p, cam, center, radius * 1.9, tint(fill, 0.35 * a), true);
                }
                let points = (0..5)
                    .map(|i| {
                        cam.screen(center + Vec2::angled(t * 1.1 + i as f32 * TAU / 5.) * radius)
                    })
                    .collect();
                p.add(Shape::convex_polygon(points, tint(fill, a), Stroke::NONE));
            }
            "Sniper" => {
                let angle = s
                    .effects
                    .iter()
                    .find(|ef| !ef.removed && ef.has(Effect::FIELD_INPUT_ANGLE))
                    .map_or(t * 0.8, |ef| finite(ef.input_angle, t * 0.8));
                let radius = if radius > 0. { radius } else { 12. };
                p.line_segment(
                    [
                        cam.screen(center),
                        cam.screen(center + Vec2::angled(angle) * radius * 1.9),
                    ],
                    Stroke::new(4. * cam.scale, tint(outline, a)),
                );
                circle(p, cam, center, radius, tint(fill, a));
                ring(p, cam, center, radius, 2., tint(outline, a));
            }
            "Decor" => {
                glow(
                    p,
                    cam,
                    center,
                    radius * 2.4,
                    tint(fill, 0.45 * a),
                    options.additive,
                );
                circle(p, cam, center, radius * 0.6, tint(fill, a));
            }
            _ => {
                let radius = if radius > 0. { radius } else { 12. };
                circle(p, cam, center, radius, tint(fill, a));
                let outline = match options.outlines {
                    0 => None,
                    2 => Some(Color32::from_rgb(12, 12, 16)),
                    3 => Some(Color32::from_rgb(240, 244, 252)),
                    _ => Some(outline),
                };
                if let Some(c) = outline {
                    ring(p, cam, center, radius, 2., tint(c, a));
                }
            }
        }
        draw_status(p, cam, s, center, radius, a, options.additive, t);
        draw_health(p, cam, s, center, radius, a);
    }
    pub(super) fn draw_player(
        &mut self,
        p: &egui::Painter,
        cam: Camera,
        center: Pos2,
        radius: f32,
        s: &Entity,
        own: bool,
        cat: &Catalog,
        atlas: &Atlas,
        config: &Config,
        options: Options,
        a: f32,
        time: f64,
    ) {
        let downed = s.has(Entity::FIELD_DEATH_TIMER) && s.death_timer > 0.;
        let hero = cat.hero(s.hero_type);
        let fill = hero.map_or(assets::color(0xe05a5a), |h| assets::color(h.fill));
        let edge = hero.map_or(assets::color(0x7b3232), |h| assets::color(h.stroke));
        if downed {
            ring(
                p,
                cam,
                center,
                radius,
                3.,
                tint(Color32::from_rgb(120, 120, 130), a),
            );
            if s.has(Entity::FIELD_DEATH_TIMER_TOTAL) && s.death_timer_total > 0. {
                let frac = (s.death_timer / s.death_timer_total).clamp(0., 1.);
                let lit = ((28. * frac) as usize).clamp(1, 28);
                for i in 0..lit {
                    let a0 = -PI * 0.5 + i as f32 / 28. * TAU;
                    let a1 = -PI * 0.5 + (i + 1) as f32 / 28. * TAU;
                    p.line_segment(
                        [
                            cam.screen(center + Vec2::angled(a0) * (radius + 4.)),
                            cam.screen(center + Vec2::angled(a1) * (radius + 4.)),
                        ],
                        Stroke::new(2.5 * cam.scale, tint(assets::rgba([255, 110, 110, 230]), a)),
                    );
                }
            }
            self.text_scratch.clear();
            let _ = write!(
                self.text_scratch,
                "{}",
                finite(s.death_timer, 0.).max(0.).ceil() as i32
            );
            text(
                p,
                cam.screen(center),
                &self.text_scratch,
                tint(Color32::from_rgb(255, 235, 235), a),
            );
        } else {
            if own {
                glow(
                    p,
                    cam,
                    center,
                    radius * 2.4,
                    tint(fill, 0.3 * a),
                    options.additive,
                );
            }
            circle(p, cam, center, radius, tint(fill, a));
            ring(p, cam, center, radius, 2.5, tint(edge, a));
            if options.cosmetics {
                self.cosmetics(p, cam, center, radius, s, cat, atlas, a, time);
            }
            let want_bar = match options.energy_bars {
                0 => true,
                1 => own,
                2 => !own,
                _ => false,
            };
            let energy = if s.has(Entity::FIELD_ENERGY) {
                s.energy
            } else {
                30.
            };
            let max_energy = if s.has(Entity::FIELD_MAX_ENERGY) {
                s.max_energy
            } else {
                30
            };
            if want_bar && max_energy > 0 {
                let height = (radius * 0.28).max(3.);
                let rect = world_rect(
                    center.x - radius * 1.1,
                    center.y - radius - height - 4.,
                    radius * 2.2,
                    height,
                );
                bar(
                    p,
                    cam,
                    rect,
                    energy / max_energy as f32,
                    tint(assets::rgba([18, 20, 26, 200]), a),
                    tint(Color32::from_rgb(60, 90, 255), a),
                );
            }
            draw_status(p, cam, s, center, radius, a, options.additive, time as f32);
        }
        if config.show_names && !s.name.is_empty() {
            text(
                p,
                cam.screen(center - Vec2::new(0., radius + 26.)),
                &s.name,
                tint(Color32::from_rgb(235, 238, 245), a),
            );
        }
    }
    pub(super) fn sprite(
        &mut self,
        p: &egui::Painter,
        cat: &Catalog,
        atlas: &Atlas,
        folder: &str,
        name: &str,
        rect: Rect,
        a: f32,
        time: f64,
    ) -> bool {
        let flip = folder == "entities" && name == "torch_upside_down";
        let name = if flip { "torch" } else { name };
        let Some(frame) = animated_frame(cat, &mut self.name_scratch, folder, name, time) else {
            return false;
        };
        let Some(texture) = &atlas.texture else {
            return false;
        };
        p.image(
            texture.id(),
            rect,
            frame_uv(
                frame,
                cat.atlas_size,
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                flip,
            ),
            tint(Color32::WHITE, a),
        );
        true
    }
    pub(super) fn cosmetics(
        &mut self,
        p: &egui::Painter,
        cam: Camera,
        center: Pos2,
        radius: f32,
        s: &Entity,
        cat: &Catalog,
        atlas: &Atlas,
        a: f32,
        time: f64,
    ) {
        let rect = cam.rect(Rect::from_center_size(
            center,
            Vec2::splat(radius * 10. / 3.),
        ));
        if !s.body_name.is_empty() && !matches!(s.body_name.as_str(), "stick" | "stick-reversed") {
            self.sprite(p, cat, atlas, "cosmetics", &s.body_name, rect, a, time);
        }
        if s.hat_name.is_empty() {
            return;
        }
        self.sprite(p, cat, atlas, "cosmetics", &s.hat_name, rect, a, time);
        if !s.hat_name.ends_with("-crown") {
            return;
        }
        let tier = gem_tier(s);
        if tier > 0 {
            self.name_scratch.clear();
            let _ = write!(self.name_scratch, "accessories/{tier}-gem");
            atlas.paint(p, cat, &self.name_scratch, rect, tint(Color32::WHITE, a));
        }
    }
}
pub(super) fn gem_tier(s: &Entity) -> i32 {
    const TIERS: [i32; 13] = [
        10000, 7500, 5000, 3500, 2500, 2000, 1500, 1000, 750, 500, 250, 100, 50,
    ];
    if !s.gem_name.is_empty() {
        s.gem_name
            .parse()
            .ok()
            .filter(|n| TIERS.contains(n))
            .unwrap_or(0)
    } else {
        TIERS.into_iter().find(|&n| s.win_count >= n).unwrap_or(0)
    }
}
