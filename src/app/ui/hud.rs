use super::*;

impl App {
    pub(in crate::app) fn hud_hero_bar(&mut self, ctx: &egui::Context) {
        let Some(own) = self.session.world.own() else {
            return;
        };
        let e = &own.state;
        let defaults = hud_player_defaults();
        let abilities = hud_abilities(e);
        let slots = if abilities[2].is_some() { 3 } else { 2 };
        let scale = (0.6 + 0.4 * self.config.number("interface_scale")) / ctx.pixels_per_point();
        let screen = ctx.content_rect();
        let geometry = HudGeometry::new(screen.size() / scale, slots);
        let mut action = None;
        let interactive = !self.settings_open && !self.chat_open && !self.console_open;
        egui::Area::new(egui::Id::unique("hero-bar"))
            .fixed_pos(screen.min + geometry.card.min.to_vec2() * scale)
            .order(egui::Order::Middle)
            .sense(egui::Sense::hover())
            .show(ctx, |ui| {
                ui.set_min_size(geometry.card.size() * scale);
                let h = HudPainter::new(ctx, ui.layer_id(), screen.min, scale);
                let card = geometry.card;
                let x = card.left();
                let y = card.top();
                let lh = HUD_LINE_HEIGHT;
                let hero = self.catalog.hero(e.hero_type);
                let hero_name = hero.map_or("Unknown", |hero| hero.name.as_str());
                let hero_color = hero.map_or(HUD_TEXT, |hero| assets::color(hero.fill));
                let points = if e.has(proto::Entity::FIELD_UPGRADE_POINTS) {
                    e.upgrade_points
                } else {
                    0
                };
                let can_upgrade = points > 0;
                let value =
                    |field, sent: f32, fallback: f32| if e.has(field) { sent } else { fallback };
                let prev = value(
                    proto::Entity::FIELD_PREVIOUS_LEVEL_EXPERIENCE,
                    e.previous_level_experience,
                    defaults.previous_level_experience,
                );
                let next = value(
                    proto::Entity::FIELD_NEXT_LEVEL_EXPERIENCE,
                    e.next_level_experience,
                    defaults.next_level_experience,
                );
                let xp = value(
                    proto::Entity::FIELD_EXPERIENCE,
                    e.experience,
                    defaults.experience,
                );
                let frac = if next > prev {
                    ((xp - prev) / (next - prev)).clamp(0., 1.)
                } else {
                    0.
                };
                let xp_rect = geometry.xp();
                h.fill(xp_rect, hud_rgba(26, 28, 40, 235));
                if frac > 0. {
                    h.fill(
                        hud_rect(xp_rect.left(), xp_rect.top(), xp_rect.width() * frac, 9.),
                        hud_rgba(108, 96, 232, 255),
                    );
                }
                h.edge(xp_rect, 1., hud_rgba(54, 58, 72, 255));
                if can_upgrade {
                    h.text(
                        format!(
                            "{points} upgrade point{}",
                            if points == 1 { "" } else { "s" }
                        ),
                        geometry.card.center().x,
                        xp_rect.top() - lh - 4.,
                        HUD_GOLD,
                        true,
                    );
                }
                h.fill(card, hud_rgba(12, 13, 17, 232));
                h.edge(card, 1., hud_rgba(54, 58, 70, 255));
                let identity_x = x + 68.;
                let identity_top = geometry.stat_top();
                h.text(hero_name, identity_x, identity_top, hero_color, true);
                let token = egui::pos2(identity_x, identity_top + lh + 28.);
                h.circle(token, 18., hero_color, true);
                let level = if e.has(proto::Entity::FIELD_LEVEL) {
                    e.level
                } else {
                    defaults.level
                };
                h.painter.text(
                    h.point(token),
                    Align2::CENTER_CENTER,
                    level.to_string(),
                    h.font.clone(),
                    hud_rgba(18, 18, 22, 255),
                );
                h.fill(
                    hud_rect(x + 136., y + 12., 1., card.height() - 24.),
                    hud_rgba(46, 50, 62, 255),
                );

                let energy = value(proto::Entity::FIELD_ENERGY, e.energy, defaults.energy);
                let max_energy = if e.has(proto::Entity::FIELD_MAX_ENERGY) {
                    e.max_energy
                } else {
                    defaults.max_energy
                };
                let detailed = self.config.flag("detailed_hero_card_stats");
                let legacy = self.config.flag("legacy_speed_units");
                let speed = value(proto::Entity::FIELD_SPEED, e.speed, defaults.speed);
                let regen = value(
                    proto::Entity::FIELD_ENERGY_REGEN,
                    e.energy_regen,
                    defaults.energy_regen,
                );
                let (shown_speed, speed_delta) = hud_stat(
                    speed,
                    e.has(proto::Entity::FIELD_TOTAL_SPEED)
                        .then_some(e.total_speed),
                    detailed,
                    if legacy { 30. } else { 1. },
                );
                let (shown_regen, regen_delta) = hud_stat(
                    regen,
                    e.has(proto::Entity::FIELD_TOTAL_ENERGY_REGEN)
                        .then_some(e.total_energy_regen),
                    detailed,
                    1.,
                );
                let stats = [
                    (
                        "Speed",
                        if legacy {
                            format!("{shown_speed:.2}")
                        } else {
                            stat_value(shown_speed)
                        },
                        speed_delta,
                        18,
                    ),
                    ("Energy", format!("{energy:.0} / {max_energy}"), 0., 17),
                    ("Regen", stat_value(shown_regen), regen_delta, 16),
                ];
                for (i, (label, shown, delta, key)) in stats.iter().enumerate() {
                    let target = geometry.stat(i);
                    let response = ui.interact(
                        h.rect(target),
                        ui.scope_id().with(("hud-stat", i)),
                        if interactive && can_upgrade {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    let hot = h.hot(target);
                    if can_upgrade {
                        h.fill(
                            target,
                            if hot {
                                hud_rgba(46, 42, 22, 235)
                            } else {
                                hud_rgba(26, 27, 34, 190)
                            },
                        );
                        h.edge(
                            target,
                            1.,
                            if hot {
                                HUD_GOLD
                            } else {
                                hud_rgba(78, 70, 42, 255)
                            },
                        );
                    } else if hot {
                        h.fill(target, hud_rgba(26, 27, 34, 170));
                    }
                    if interactive
                        && can_upgrade
                        && response.contains_pointer()
                        && ctx.input(|i| i.pointer.any_pressed())
                    {
                        action = Some(*key);
                    }
                    let mid = target.center().x;
                    let top = geometry.stat_top();
                    if *delta != 0. {
                        let tag = format!(
                            "({}{})",
                            if *delta > 0. { "+" } else { "-" },
                            stat_value(delta.abs())
                        );
                        let left = mid - (h.width(shown) + 4. + h.width(&tag)) * 0.5;
                        h.text(shown, left, top, HUD_TEXT, false);
                        h.text(
                            tag,
                            left + h.width(shown) + 4.,
                            top,
                            if *delta > 0. {
                                hud_rgba(124, 222, 146, 255)
                            } else {
                                hud_rgba(242, 122, 122, 255)
                            },
                            false,
                        );
                    } else {
                        h.text(shown, mid, top, HUD_TEXT, true);
                    }
                    h.text(label, mid, top + lh + 2., HUD_DIM, true);
                    h.text(
                        hud_key_hint(&self.config, *key),
                        mid,
                        top + 2. * (lh + 2.),
                        if can_upgrade { HUD_GOLD } else { HUD_KEY_DIM },
                        true,
                    );
                }
                if detailed {
                    h.text(
                        format!("{xp:.0}/{next:.0}"),
                        x + 290.,
                        card.bottom() - lh - 4.,
                        HUD_DIM,
                        true,
                    );
                }

                let mut hovered = None;
                for (i, ability) in abilities.iter().enumerate().take(slots) {
                    let ability = *ability;
                    let slot = hud_slot(ability, energy, points);
                    let tile = geometry.ability(i);
                    let target = geometry.ability_hit(i);
                    let hot = h.hot(target);
                    if hot && let Some(a) = ability {
                        hovered = Some((a, tile.center().x));
                    }
                    let pip_x = tile.center().x - (slot.max_level - 1) as f32 * 4.;
                    for k in 0..slot.max_level {
                        h.circle(
                            egui::pos2(pip_x + k as f32 * 8., y + 14.),
                            2.8,
                            if k < slot.level {
                                hero_color
                            } else {
                                hud_rgba(92, 98, 112, 255)
                            },
                            k < slot.level,
                        );
                    }
                    let face = if slot.disabled {
                        hud_rgba(58, 32, 32, 255)
                    } else if slot.locked {
                        hud_rgba(24, 26, 32, 255)
                    } else if !slot.affordable {
                        hud_rgba(28, 30, 38, 255)
                    } else {
                        hud_rgba(34, 40, 52, 255)
                    };
                    h.fill(tile, face);
                    if let Some(a) = ability {
                        let icon = format!(
                            "abilities/{}",
                            ability_info(a.ability_type)
                                .0
                                .to_lowercase()
                                .replace(' ', "_")
                        );
                        let tint = Color32::from_white_alpha(if slot.locked { 90 } else { 255 });
                        if !self.atlas.paint(
                            &h.painter,
                            &self.catalog,
                            &icon,
                            h.rect(tile.shrink(3.)),
                            tint,
                        ) {
                            self.atlas.paint(
                                &h.painter,
                                &self.catalog,
                                "abilities/default",
                                h.rect(tile.shrink(3.)),
                                tint,
                            );
                        }
                    }
                    let response = ui.interact(
                        h.rect(target),
                        ui.scope_id().with(("hud-ability", i)),
                        if interactive && slot.upgradable {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    if interactive
                        && slot.upgradable
                        && response.contains_pointer()
                        && ctx.input(|i| i.pointer.any_pressed())
                    {
                        action = Some([13, 15, 14][i]);
                    }
                    let edge = if slot.upgradable {
                        if hot {
                            HUD_GOLD
                        } else {
                            hud_rgba(150, 122, 56, 255)
                        }
                    } else if slot.locked {
                        hud_rgba(44, 46, 54, 255)
                    } else if slot.affordable {
                        hero_color
                    } else {
                        hud_rgba(70, 74, 86, 255)
                    };
                    h.edge(tile, if slot.upgradable { 2. } else { 1. }, edge);
                    if let Some(a) = ability.filter(|a| {
                        a.has(proto::Ability::FIELD_COOLDOWN)
                            && a.has(proto::Ability::FIELD_TOTAL_COOLDOWN)
                            && a.total_cooldown > 0.
                            && a.cooldown > 0.
                    }) {
                        h.fill(tile, hud_rgba(0, 0, 0, 96));
                        h.painter.add(hud_cooldown_mesh(
                            h.point(tile.center()),
                            tile.width() * scale * 0.7072,
                            (a.cooldown / a.total_cooldown).clamp(0., 1.),
                        ));
                        h.text(
                            if a.cooldown < 10. {
                                format!("{:.1}", a.cooldown)
                            } else {
                                format!("{:.0}", a.cooldown)
                            },
                            tile.center().x,
                            tile.center().y - lh * 0.5,
                            HUD_TEXT,
                            true,
                        );
                    }
                    let label = if slot.locked {
                        "Locked"
                    } else {
                        ability.map_or("", hud_ability_title)
                    };
                    h.text(
                        label,
                        tile.center().x,
                        tile.bottom() + 3.,
                        if slot.locked {
                            hud_rgba(110, 112, 120, 255)
                        } else {
                            HUD_TEXT
                        },
                        true,
                    );
                    let cast = hud_key_hint(&self.config, [1, 3, 2][i]);
                    let up = hud_key_hint(&self.config, [13, 15, 14][i]);
                    let hint = hud_ability_hint(&cast, &up, slot.upgradable);
                    h.text(
                        hint,
                        tile.center().x,
                        tile.bottom() + 3. + lh,
                        if slot.upgradable {
                            HUD_GOLD
                        } else {
                            HUD_KEY_DIM
                        },
                        true,
                    );
                }
                if let Some((ability, center)) = hovered {
                    hud_tooltip(
                        &h,
                        ability,
                        center,
                        xp_rect.top() - 6.,
                        screen.width() / scale,
                        legacy,
                    );
                }
            });
        if let Some(key) = action {
            self.input
                .tap(key, self.now(), self.session.world.tick_rate);
        }
    }
    pub(in crate::app) fn hud(&mut self, ctx: &egui::Context) {
        let now = self.now();
        self.hud_hero_bar(ctx);
        egui::Area::new(egui::Id::unique("area-banner"))
            .anchor(Align2::CENTER_TOP, [0., 8.])
            .show(ctx, |ui| {
                let a = &self.session.world.area;
                let color = if a.victory_area {
                    Color32::GOLD
                } else if a.boss_area {
                    Color32::LIGHT_RED
                } else {
                    Color32::WHITE
                };
                let region_color = REGIONS
                    .iter()
                    .find(|(name, _)| *name == a.region_name)
                    .map(|(_, c)| assets::color(*c))
                    .unwrap_or(color);
                ui.colored_label(
                    if a.victory_area || a.boss_area {
                        color
                    } else {
                        region_color
                    },
                    RichText::new(format!("{}: Area {}", a.region_name, a.number)).heading(),
                );
                if self.config.flag("display_timer") {
                    ui.label(format_duration((now - self.run_start).max(0.) as u64));
                }
                if self.session.world.spectating {
                    ui.colored_label(Color32::YELLOW, "Spectating");
                }
            });
        self.minimap(ctx);
        if self.config.flag("display_leaderboard") {
            egui::Window::new(format!("Leaderboard — {}", self.selected_server_label))
                .id(egui::Id::unique("roster"))
                .default_pos([10., 55.])
                .default_width(245.)
                .resizable(false)
                .show(ctx, |ui| {
                    let mut rows: Vec<_> = self
                        .session
                        .world
                        .global_entities
                        .iter()
                        .filter(|e| !e.name.is_empty())
                        .collect();
                    rows.sort_unstable_by(|a, b| {
                        a.region_name
                            .cmp(&b.region_name)
                            .then_with(|| roster_area(b).cmp(&roster_area(a)))
                            .then_with(|| a.name.cmp(&b.name))
                    });
                    egui::ScrollArea::vertical()
                        .max_height(285.)
                        .show(ui, |ui| {
                            let mut region = None;
                            for e in rows.iter().take(500) {
                                if region != Some(e.region_name.as_str()) {
                                    region = Some(e.region_name.as_str());
                                    ui.strong(if e.region_name.is_empty() {
                                        "Unknown region"
                                    } else {
                                        &e.region_name
                                    });
                                }
                                ui.horizontal(|ui| {
                                    if let Some(hero) = self.catalog.hero(e.hero_type) {
                                        match self.config.choice("display_leaderboard_heroes") {
                                            1 => {
                                                let (rect, _) = ui.allocate_exact_size(
                                                    egui::vec2(14., 14.),
                                                    egui::Sense::hover(),
                                                );
                                                paint_hero_token(ui.painter(), rect, hero);
                                            }
                                            2 => {
                                                ui.colored_label(
                                                    assets::color(hero.fill),
                                                    &hero.name,
                                                );
                                            }
                                            _ => {}
                                        }
                                    }
                                    let color = if e.id == self.session.world.self_id {
                                        Color32::YELLOW
                                    } else if e.death_timer > 0. {
                                        Color32::LIGHT_RED
                                    } else {
                                        Color32::WHITE
                                    };
                                    ui.colored_label(
                                        color,
                                        format!("{} — Area {}", e.name, roster_area(e)),
                                    );
                                });
                            }
                        });
                });
        }
        self.chat_ui(ctx);
    }
    pub(in crate::app) fn minimap(&self, ctx: &egui::Context) {
        let a = &self.session.world.area;
        if !self.show_minimap || !self.session.world.has_area() || a.width <= 0 || a.height <= 0 {
            return;
        }
        let scale = (220. / a.width as f32).min(150. / a.height as f32);
        egui::Area::new(egui::Id::unique("minimap"))
            .anchor(Align2::RIGHT_BOTTOM, [-20., -20.])
            .interactable(false)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(a.width as f32 * scale, a.height as f32 * scale),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .rect_filled(rect.expand(4.), 3., Color32::from_black_alpha(200));
                let painter = ui.painter().with_clip_rect(rect);
                let point = |x: f32, y: f32| {
                    rect.min + egui::vec2((x - a.x as f32) * scale, (y - a.y as f32) * scale)
                };
                for z in &a.zones {
                    let color = match z.r#type {
                        proto::zone_type::SAFE_ZONE => Color32::from_rgb(70, 130, 90),
                        proto::zone_type::EXIT_ZONE => Color32::from_rgb(70, 100, 150),
                        _ => continue,
                    };
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            point(z.x as f32, z.y as f32),
                            egui::vec2(z.width as f32 * scale, z.height as f32 * scale),
                        ),
                        0.,
                        color,
                    );
                }
                let dot = 1.5 + self.config.number("minimap_entity_scale").clamp(0., 1.) * 3.5;
                for entity in &self.session.world.entities {
                    let e = &entity.state;
                    let pos = self
                        .session
                        .world
                        .entity_pos(entity, self.config.interpolate);
                    if e.entity_type == proto::entity_type::PLAYER {
                        let color = self
                            .catalog
                            .hero(e.hero_type)
                            .map(|h| assets::color(h.fill))
                            .unwrap_or(Color32::WHITE);
                        let own = e.id == self.session.world.self_id;
                        let p = point(pos[0], pos[1]);
                        painter.circle_filled(p, if own { dot + 1. } else { dot }, color);
                        if own {
                            painter.circle_stroke(
                                p,
                                dot + 1.,
                                egui::Stroke::new(1.5, Color32::WHITE),
                            );
                        }
                    } else if self.config.flag("enemies_on_minimap")
                        && let Some(v) = usize::try_from(e.entity_type)
                            .ok()
                            .and_then(|i| self.catalog.visuals.get(i))
                        && matches!(v.kind.as_str(), "Enemy" | "Sniper" | "Ghost")
                    {
                        painter.circle_filled(
                            point(pos[0], pos[1]),
                            dot * 0.7,
                            assets::color(v.fill),
                        );
                    }
                }
            });
    }
}

pub(in crate::app) const HUD_LINE_HEIGHT: f32 = 20.;
pub(in crate::app) const HUD_TEXT: Color32 = Color32::from_rgb(226, 231, 240);
pub(in crate::app) const HUD_DIM: Color32 = Color32::from_rgb(146, 154, 170);
pub(in crate::app) const HUD_GOLD: Color32 = Color32::from_rgb(255, 206, 96);
pub(in crate::app) const HUD_KEY_DIM: Color32 = Color32::from_rgb(96, 102, 116);
pub(in crate::app) fn hud_rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
pub(in crate::app) fn hud_rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}
#[derive(Clone, Copy)]
pub(in crate::app) struct HudGeometry {
    pub(in crate::app) card: egui::Rect,
}
impl HudGeometry {
    pub(in crate::app) fn new(screen: egui::Vec2, slots: usize) -> Self {
        let abilities_w = slots as f32 * 46. + (slots - 1) as f32 * 8.;
        let w = 16. + 130. + 96. * 3. + 18. + abilities_w + 16.;
        let h = 21. + 46. + 4. + HUD_LINE_HEIGHT * 2. + 10.;
        Self {
            card: hud_rect((screen.x - w) * 0.5, screen.y - h - 12., w, h),
        }
    }
    pub(in crate::app) fn xp(self) -> egui::Rect {
        hud_rect(
            self.card.left(),
            self.card.top() - 13.,
            self.card.width(),
            9.,
        )
    }
    pub(in crate::app) fn stat_top(self) -> f32 {
        self.card.top() + (self.card.height() - (HUD_LINE_HEIGHT * 3. + 6.)) * 0.5 - 2.
    }
    pub(in crate::app) fn stat(self, index: usize) -> egui::Rect {
        hud_rect(
            self.card.left() + 150. + index as f32 * 96.,
            self.stat_top() - 5.,
            88.,
            HUD_LINE_HEIGHT * 3. + 12.,
        )
    }
    pub(in crate::app) fn ability(self, index: usize) -> egui::Rect {
        hud_rect(
            self.card.left() + 452. + index as f32 * 54.,
            self.card.top() + 21.,
            46.,
            46.,
        )
    }
    pub(in crate::app) fn ability_hit(self, index: usize) -> egui::Rect {
        let tile = self.ability(index);
        hud_rect(tile.left(), self.card.top() + 8., 46., 59.)
    }
}
#[derive(serde::Deserialize)]
pub(in crate::app) struct HudPlayerDefaults {
    pub(in crate::app) level: i32,
    pub(in crate::app) experience: f32,
    pub(in crate::app) previous_level_experience: f32,
    pub(in crate::app) next_level_experience: f32,
    pub(in crate::app) speed: f32,
    pub(in crate::app) energy: f32,
    pub(in crate::app) max_energy: i32,
    pub(in crate::app) energy_regen: f32,
}
pub(in crate::app) fn hud_player_defaults() -> &'static HudPlayerDefaults {
    static DEFAULTS: std::sync::OnceLock<HudPlayerDefaults> = std::sync::OnceLock::new();
    DEFAULTS.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct Defaults {
            player: HudPlayerDefaults,
        }
        #[derive(serde::Deserialize)]
        struct Game {
            defaults: Defaults,
        }
        serde_json::from_str::<Game>(include_str!("../../../data/config.json"))
            .expect("embedded player defaults")
            .defaults
            .player
    })
}
pub(in crate::app) fn hud_abilities(e: &proto::Entity) -> [Option<&proto::Ability>; 3] {
    [
        e.ability_one
            .as_deref()
            .filter(|_| e.has(proto::Entity::FIELD_ABILITY_ONE)),
        e.ability_two
            .as_deref()
            .filter(|_| e.has(proto::Entity::FIELD_ABILITY_TWO)),
        e.ability_three.as_deref().filter(|a| {
            e.has(proto::Entity::FIELD_ABILITY_THREE)
                && (1..=proto::Ability::FIELD_IS_PELLET_ABILITY).any(|field| a.has(field))
        }),
    ]
}
pub(in crate::app) struct HudSlot {
    pub(in crate::app) locked: bool,
    pub(in crate::app) disabled: bool,
    pub(in crate::app) level: i32,
    pub(in crate::app) max_level: i32,
    pub(in crate::app) affordable: bool,
    pub(in crate::app) upgradable: bool,
}
pub(in crate::app) fn hud_slot(a: Option<&proto::Ability>, energy: f32, points: i32) -> HudSlot {
    let level = a
        .filter(|a| a.has(proto::Ability::FIELD_LEVEL))
        .map_or(0, |a| a.level);
    let max_level = a
        .filter(|a| a.has(proto::Ability::FIELD_MAX_LEVEL) && a.max_level > 0)
        .map_or(5, |a| a.max_level);
    let cost = a.map_or(0., |a| {
        if a.has(proto::Ability::FIELD_ENERGY_COST) {
            a.energy_cost
        } else {
            ability_info(a.ability_type).2
        }
    });
    HudSlot {
        locked: a.is_none_or(|a| a.has(proto::Ability::FIELD_LOCKED) && a.locked),
        disabled: a.is_some_and(|a| a.has(proto::Ability::FIELD_DISABLED) && a.disabled),
        level,
        max_level,
        affordable: cost <= 0. || energy >= cost,
        // Locked/disabled/energy affect casting, not whether this target can
        // spend a point: this is deliberately the C++ upgradable predicate.
        upgradable: points > 0 && a.is_some() && level < max_level,
    }
}
pub(in crate::app) fn hud_ability_title(a: &proto::Ability) -> &str {
    if a.has(proto::Ability::FIELD_NAME) && !a.name.is_empty() {
        &a.name
    } else {
        ability_info(a.ability_type).0
    }
}
pub(in crate::app) fn hud_ability_hint(cast: &str, upgrade: &str, upgradable: bool) -> String {
    if upgradable && !upgrade.is_empty() {
        format!("{cast}  \u{2191}{upgrade}")
    } else {
        cast.to_owned()
    }
}
pub(in crate::app) fn hud_key_hint(config: &Config, key: i32) -> String {
    let Some((action, _, _)) = ACTIONS.iter().find(|(_, wire, _)| *wire == key) else {
        return String::new();
    };
    config.bindings[config.loadout]
        .get(*action)
        .and_then(|binding| binding.keys.iter().flatten().find(|key| !key.is_empty()))
        .map_or_else(String::new, |key| match key.as_str() {
            "Num0" => "0".into(),
            "Num1" => "1".into(),
            "Num2" => "2".into(),
            "Num3" => "3".into(),
            "Num4" => "4".into(),
            "Num5" => "5".into(),
            "Num6" => "6".into(),
            "Num7" => "7".into(),
            "Num8" => "8".into(),
            "Num9" => "9".into(),
            "ArrowUp" => "Up".into(),
            "ArrowDown" => "Down".into(),
            "ArrowLeft" => "Left".into(),
            "ArrowRight" => "Right".into(),
            "Enter" => "Return".into(),
            "Shift" => "Left Shift".into(),
            "Ctrl" => "Left Ctrl".into(),
            "Alt" => "Left Alt".into(),
            "Minus" => "-".into(),
            "Equals" => "=".into(),
            "OpenBracket" => "[".into(),
            "CloseBracket" => "]".into(),
            "Backslash" => "\\".into(),
            "Semicolon" => ";".into(),
            "Quote" => "'".into(),
            "Backtick" => "`".into(),
            "Comma" => ",".into(),
            "Period" => ".".into(),
            "Slash" => "/".into(),
            _ => key.clone(),
        })
}
pub(in crate::app) struct HudPainter {
    pub(in crate::app) painter: egui::Painter,
    pub(in crate::app) origin: egui::Pos2,
    pub(in crate::app) scale: f32,
    pub(in crate::app) font: FontId,
}
impl HudPainter {
    pub(in crate::app) fn new(
        ctx: &egui::Context,
        layer: egui::LayerId,
        origin: egui::Pos2,
        scale: f32,
    ) -> Self {
        let mut font = assets::reference_font(ctx);
        font.size *= scale;
        Self {
            painter: ctx.layer_painter(layer),
            origin,
            scale,
            font,
        }
    }
    pub(in crate::app) fn point(&self, p: egui::Pos2) -> egui::Pos2 {
        self.origin + p.to_vec2() * self.scale
    }
    pub(in crate::app) fn rect(&self, r: egui::Rect) -> egui::Rect {
        egui::Rect::from_min_max(self.point(r.min), self.point(r.max))
    }
    pub(in crate::app) fn hot(&self, r: egui::Rect) -> bool {
        self.painter.ctx().input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|p| self.rect(r).contains(p))
        })
    }
    pub(in crate::app) fn fill(&self, rect: egui::Rect, color: Color32) {
        assets::reference_rect(&self.painter, self.rect(rect), color);
    }
    pub(in crate::app) fn edge(&self, rect: egui::Rect, width: f32, color: Color32) {
        // Four filled strips, just like Renderer::strokeRectPx (no rounded
        // corners or centered/antialiased egui stroke at the card boundary).
        self.fill(
            hud_rect(rect.left(), rect.top(), rect.width(), width),
            color,
        );
        self.fill(
            hud_rect(rect.left(), rect.bottom() - width, rect.width(), width),
            color,
        );
        self.fill(
            hud_rect(
                rect.left(),
                rect.top() + width,
                width,
                rect.height() - 2. * width,
            ),
            color,
        );
        self.fill(
            hud_rect(
                rect.right() - width,
                rect.top() + width,
                width,
                rect.height() - 2. * width,
            ),
            color,
        );
    }
    pub(in crate::app) fn circle(
        &self,
        center: egui::Pos2,
        radius: f32,
        color: Color32,
        filled: bool,
    ) {
        assets::reference_circle(
            &self.painter,
            self.point(center),
            radius * self.scale,
            color,
            if filled { None } else { Some(self.scale) },
        );
    }
    pub(in crate::app) fn width(&self, text: &str) -> f32 {
        self.painter
            .layout_no_wrap(text.into(), self.font.clone(), HUD_TEXT)
            .size()
            .x
            / self.scale
    }
    pub(in crate::app) fn text(
        &self,
        text: impl AsRef<str>,
        x: f32,
        y: f32,
        color: Color32,
        center: bool,
    ) {
        if !text.as_ref().is_empty() {
            self.painter.text(
                self.point(egui::pos2(x, y)),
                if center {
                    Align2::CENTER_TOP
                } else {
                    Align2::LEFT_TOP
                },
                text.as_ref(),
                self.font.clone(),
                color,
            );
        }
    }
}
pub(in crate::app) fn hud_cooldown_mesh(
    center: egui::Pos2,
    radius: f32,
    fraction: f32,
) -> egui::Mesh {
    let sweep = fraction * std::f32::consts::TAU;
    let segments = (48. * fraction) as usize + 2;
    let segments = segments.max(3);
    let mut mesh = egui::Mesh::default();
    let color = hud_rgba(0, 0, 0, 150);
    mesh.colored_vertex(center, color);
    for i in 0..=segments {
        let angle = -std::f32::consts::FRAC_PI_2 + sweep * i as f32 / segments as f32;
        mesh.colored_vertex(
            center + egui::vec2(angle.cos(), angle.sin()) * radius,
            color,
        );
        if i > 0 {
            mesh.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    mesh
}
pub(in crate::app) fn hud_tooltip(
    h: &HudPainter,
    a: &proto::Ability,
    center: f32,
    bottom: f32,
    screen_width: f32,
    legacy: bool,
) {
    let title = hud_ability_title(a);
    let desc = if a.has(proto::Ability::FIELD_DESCRIPTION) && !a.description.is_empty() {
        a.description.as_str()
    } else {
        ability_info(a.ability_type).1
    };
    if title.is_empty() && desc.is_empty() {
        return;
    }
    let level = if a.has(proto::Ability::FIELD_LEVEL) {
        a.level
    } else {
        0
    };
    let expanded = hud_expand_description(desc, legacy);
    let lines: Vec<_> = expanded
        .split('\n')
        .map(|line| hud_tokenize(line, level))
        .collect();
    let widths: Vec<f32> = lines
        .iter()
        .map(|tokens| tokens.iter().map(|(text, _)| h.width(text)).sum())
        .collect();
    let max_width = widths.iter().copied().fold(h.width(title), f32::max);
    let lh = HUD_LINE_HEIGHT + 2.;
    let w = max_width + 32.;
    let height = 22. + lh * (1. + lines.len() as f32) + 5.;
    let x = (center - w * 0.5).clamp(6., (screen_width - w - 6.).max(6.));
    let y = bottom - height;
    let rect = hud_rect(x, y, w, height);
    h.fill(rect, hud_rgba(22, 24, 30, 240));
    h.edge(rect, 1., hud_rgba(72, 78, 94, 255));
    h.text(title, x + w * 0.5, y + 11., HUD_TEXT, true);
    for (i, (tokens, width)) in lines.iter().zip(widths).enumerate() {
        let mut tx = x + (w - width) * 0.5;
        for (text, color) in tokens {
            h.text(text, tx, y + 11. + lh + 5. + i as f32 * lh, *color, false);
            tx += h.width(text);
        }
    }
}
pub(in crate::app) fn hud_stat(
    base: f32,
    total: Option<f32>,
    detailed: bool,
    scale: f32,
) -> (f32, f32) {
    let live = total.unwrap_or(base);
    let mut delta = if live > 0. && (live - base).abs() >= 0.01 {
        (live - base) / scale
    } else {
        0.
    };
    if delta.abs() < 0.005 {
        delta = 0.;
    }
    ((if detailed { live } else { base }) / scale, delta)
}
pub(in crate::app) fn roster_area(e: &proto::Entity) -> i32 {
    if e.has(proto::Entity::FIELD_AREA_NUMBER) {
        e.area_number
    } else {
        e.region_highest_area_achieved
    }
}
