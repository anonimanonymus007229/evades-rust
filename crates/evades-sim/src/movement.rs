//! Ordinary browser movement in world units per tick. Unsupported influences fail closed.
use crate::{proto::*, world::World};

pub const MOVEMENT_KEY_COUNT: usize = key_type::W_KEY as usize + 1;
#[derive(Clone, Debug, PartialEq)]
pub struct MovementInput {
    pub held: [bool; MOVEMENT_KEY_COUNT],
    pub mouse_active: bool,
    pub mouse_x: f32,
    pub mouse_y: f32,
}
impl Default for MovementInput {
    fn default() -> Self {
        Self {
            held: [false; MOVEMENT_KEY_COUNT],
            mouse_active: false,
            mouse_x: 0.0,
            mouse_y: 0.0,
        }
    }
}
impl MovementInput {
    pub fn down(&self, key: i32) -> bool {
        self.held.get(key as usize).copied().unwrap_or(false)
    }
    pub fn keyboard_active(&self) -> bool {
        [
            key_type::W_KEY,
            key_type::UP_KEY,
            key_type::S_KEY,
            key_type::DOWN_KEY,
            key_type::A_KEY,
            key_type::LEFT_KEY,
            key_type::D_KEY,
            key_type::RIGHT_KEY,
        ]
        .iter()
        .any(|&k| self.down(k))
    }
    pub(crate) fn heading(&self) -> [f64; 2] {
        let up = self.down(key_type::W_KEY) || self.down(key_type::UP_KEY);
        let down = self.down(key_type::S_KEY) || self.down(key_type::DOWN_KEY);
        let left = self.down(key_type::A_KEY) || self.down(key_type::LEFT_KEY);
        let right = self.down(key_type::D_KEY) || self.down(key_type::RIGHT_KEY);
        let (x, y) = if up || down || left || right {
            (
                f64::from(i32::from(right) - i32::from(left)),
                f64::from(i32::from(down) - i32::from(up)),
            )
        } else if self.mouse_active {
            (f64::from(self.mouse_x), f64::from(self.mouse_y))
        } else {
            (0., 0.)
        };
        let d = x.hypot(y);
        if d > 0. { [x / d, y / d] } else { [0., 0.] }
    }
    pub fn apply(&mut self, command: &ClientPayload) {
        for key in &command.keys {
            if let Some(held) = self.held.get_mut(key.key_type as usize) {
                *held = key.key_event == key_event::KEY_DOWN;
            }
        }
        let mouse = command
            .mouse_down
            .as_deref()
            .filter(|m| command.has(ClientPayload::FIELD_MOUSE_DOWN) && m.updated);
        self.mouse_active = mouse.is_some();
        self.mouse_x = mouse.map_or(0.0, |m| m.x as f32);
        self.mouse_y = mouse.map_or(0.0, |m| m.y as f32);
    }
}
/// Browser Math.round(screen offset / renderer scale), including negative ties.
pub fn mouse_axis(screen_offset: f32, scale: f32) -> i32 {
    if !screen_offset.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return 0;
    }
    ((screen_offset as f64 / scale as f64 + 0.5).floor()) as i32
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub hit_x: bool,
    pub hit_y: bool,
    pub unsupported: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct MovementRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
fn rect(zone: &Zone) -> MovementRect {
    MovementRect {
        x: zone.x as f64,
        y: zone.y as f64,
        width: zone.width as f64,
        height: zone.height as f64,
    }
}
pub(crate) fn overlap(x: f64, y: f64, radius: f64, r: MovementRect) -> bool {
    let dx = x - x.clamp(r.x, r.x + r.width);
    let dy = y - y.clamp(r.y, r.y + r.height);
    dx * dx + dy * dy < radius * radius
}
fn timed(flag: bool, timer: f32, present: bool, elapsed_ms: f64) -> bool {
    flag && (!present || !timer.is_finite() || timer as f64 > elapsed_ms)
}
fn effect(entity: &Entity, kind: i32) -> bool {
    entity
        .effects
        .iter()
        .any(|f| !f.removed && f.effect_type == kind)
}
fn ability_level(entity: &Entity, kind: i32) -> i32 {
    [
        &entity.ability_one,
        &entity.ability_two,
        &entity.ability_three,
    ]
    .iter()
    .filter_map(|a| a.as_deref())
    .find(|a| a.has(Ability::FIELD_ABILITY_TYPE) && a.ability_type == kind)
    .map_or(0, |a| a.level)
}
fn level_value(level: i32, values: [f64; 5]) -> f64 {
    if level < 1 {
        0.0
    } else {
        values[(level.min(5) - 1) as usize]
    }
}
fn player_defaults() -> (f64, f64) {
    let player = crate::definitions::player_defaults();
    (
        player["radius"].as_f64().expect("player radius"),
        player["speed"].as_f64().expect("player speed"),
    )
}
pub(crate) fn resolve(p: &mut Motion, radius: f64, rects: &[MovementRect]) {
    for _ in 0..rects.len() {
        let mut hit = false;
        for &r in rects {
            let dx = p.x - p.x.clamp(r.x, r.x + r.width);
            let dy = p.y - p.y.clamp(r.y, r.y + r.height);
            let d2 = dx * dx + dy * dy;
            if d2 >= radius * radius {
                continue;
            }
            let (old_x, old_y) = (p.x, p.y);
            if d2 > 1e-8 {
                let d = d2.sqrt();
                let distance = radius - d;
                p.x += dx / d * distance;
                p.y += dy / d * distance;
            } else {
                let left = p.x - r.x;
                let right = r.x + r.width - p.x;
                let top = p.y - r.y;
                let bottom = r.y + r.height - p.y;
                let nearest = left.min(right).min(top).min(bottom);
                if nearest == left {
                    p.x = r.x - radius;
                } else if nearest == right {
                    p.x = r.x + r.width + radius;
                } else if nearest == top {
                    p.y = r.y - radius;
                } else {
                    p.y = r.y + r.height + radius;
                }
            }
            p.hit_x |= (p.x - old_x).abs() > 1e-6;
            p.hit_y |= (p.y - old_y).abs() > 1e-6;
            hit = true;
        }
        if !hit {
            break;
        }
    }
}

pub struct MovementPhysics<'a> {
    world: &'a World,
    own: &'a Entity,
    radius: f64,
    supported: bool,
    authoritative: bool,
    walls: Vec<MovementRect>,
    removals: Vec<MovementRect>,
    slow_sources: Vec<&'a Entity>,
    complex_sources: Vec<(&'a Entity, bool)>,
}
fn ghost_influence(kind: i32) -> bool {
    matches!(
        kind,
        entity_type::GRAVITY_GHOST_ENEMY
            | entity_type::SPEED_GHOST_ENEMY
            | entity_type::REGEN_GHOST_ENEMY
            | entity_type::DISABLING_GHOST_ENEMY
            | entity_type::POSITIVE_MAGNETIC_GHOST_ENEMY
            | entity_type::NEGATIVE_MAGNETIC_GHOST_ENEMY
            | entity_type::REPELLING_GHOST_ENEMY
            | entity_type::WIND_GHOST_ENEMY
            | entity_type::ICE_GHOST_ENEMY
            | entity_type::POISON_GHOST_ENEMY
            | entity_type::WIND_SNIPER_PROJECTILE
            | entity_type::ROBO_SCANNER_WIND_SNIPER_PROJECTILE
    )
}
fn complex_influence(kind: i32) -> bool {
    matches!(
        kind,
        effect_type::ENEMY_SLIPPERY_EFFECT
            | effect_type::ENEMY_GRAVITY_EFFECT
            | effect_type::ENEMY_REPELLING_EFFECT
            | effect_type::ENEMY_QUICKSAND_EFFECT
            | effect_type::ENEMY_ENLARGING_EFFECT
    )
}
impl<'a> MovementPhysics<'a> {
    pub fn new(world: &'a World, own: &'a Entity) -> Self {
        Self::with_mode(world, own, false)
    }
    /// The game engine handles zone transfers separately. The client predictor
    /// must still fail closed at a portal whose destination it cannot predict.
    pub fn authoritative(world: &'a World, own: &'a Entity) -> Self {
        Self::with_mode(world, own, true)
    }
    fn with_mode(world: &'a World, own: &'a Entity, authoritative: bool) -> Self {
        let radius = if own.has(Entity::FIELD_RADIUS) {
            own.radius as f64
        } else {
            player_defaults().0
        };
        let mut supported = world.has_area()
            && world.tick_rate > 0.0
            && world.tick_rate.is_finite()
            && own.x.is_finite()
            && own.y.is_finite()
            && radius.is_finite()
            && radius > 0.0;
        if own.hero_type == hero_type::CENT
            || own.lead_time > 0.0
            || own.has_pollinated
            || own.is_enlarging
            || own.is_wormhole
            || own.void_time != 0.0
            || effect(own, effect_type::ENEMY_SLIPPERY_EFFECT)
        {
            supported = false;
        }
        let mut removals: Vec<_> = world
            .area
            .zones
            .iter()
            .filter(|z| z.r#type == zone_type::REMOVAL_ZONE)
            .map(rect)
            .filter(|r| r.width > 0.0 && r.height > 0.0)
            .collect();
        if removals
            .iter()
            .any(|&r| overlap(own.x as f64, own.y as f64, radius, r))
        {
            removals.clear();
        }
        let mut walls: Vec<_> = world
            .entities
            .iter()
            .map(|w| &w.state)
            .filter(|e| {
                e.entity_type == entity_type::WALL
                    && e.width.is_finite()
                    && e.height.is_finite()
                    && e.x.is_finite()
                    && e.y.is_finite()
                    && e.width > 0.0
                    && e.height > 0.0
                    && (e.has(Entity::FIELD_TEXTURE) || (e.width != 2000.0 && e.height != 2000.0))
            })
            .map(|e| MovementRect {
                x: e.x as f64,
                y: e.y as f64,
                width: e.width as f64,
                height: e.height as f64,
            })
            .collect();
        walls.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        // A prediction can step the same immutable snapshot thousands of times.
        // Index only entities relevant to these equations, preserving wire order.
        let mut slow_sources = Vec::new();
        let mut complex_sources = Vec::new();
        for e in world.entities.iter().map(|w| &w.state) {
            if e.effects.iter().any(|f| {
                !f.removed
                    && f.radius > 0.
                    && matches!(
                        f.effect_type,
                        effect_type::ENEMY_SLOWING_EFFECT
                            | effect_type::ENEMY_FREEZING_EFFECT
                            | effect_type::ENEMY_WITHERING_EFFECT
                    )
            }) {
                slow_sources.push(e);
            }
            if !authoritative && e.id != own.id {
                let ghost = ghost_influence(e.entity_type);
                if ghost
                    || e.effects
                        .iter()
                        .any(|f| !f.removed && f.radius > 0. && complex_influence(f.effect_type))
                {
                    complex_sources.push((e, ghost));
                }
            }
        }
        let mut physics = Self {
            world,
            own,
            radius,
            supported,
            authoritative,
            walls,
            removals,
            slow_sources,
            complex_sources,
        };
        physics.supported &= physics.safe_at(own.x as f64, own.y as f64, 0.0);
        physics
    }
    pub fn supported(&self) -> bool {
        self.supported
    }
    pub fn radius(&self) -> f64 {
        self.radius
    }
    pub fn speed(&self, input: &MovementInput, x: f64, y: f64, offset: f64) -> f64 {
        self.speed_with_auras(input, x, y, offset, |_| None)
    }
    fn speed_with_auras(
        &self,
        input: &MovementInput,
        x: f64,
        y: f64,
        offset: f64,
        aura_position: impl Fn(i32) -> Option<[f32; 2]>,
    ) -> f64 {
        let e = self.own;
        let ms = offset * 1000.0 / self.world.tick_rate as f64;
        if effect(e, effect_type::HARDEN_EFFECT)
            || timed(
                e.is_wormhole,
                e.wormhole_time_left - 500.0,
                e.has(Entity::FIELD_WORMHOLE_TIME_LEFT),
                ms,
            )
            || timed(
                e.mortar_activated,
                e.mortar_time,
                e.has(Entity::FIELD_MORTAR_TIME),
                ms,
            )
            || timed(
                e.electrocuted,
                e.electrocuted_time_left,
                e.has(Entity::FIELD_ELECTROCUTED_TIME_LEFT),
                ms,
            )
            || timed(
                e.is_snowballed,
                e.snowballed_time_left,
                e.has(Entity::FIELD_SNOWBALLED_TIME_LEFT),
                ms,
            )
            || timed(
                e.is_orbiting,
                e.orbiting_time_left,
                e.has(Entity::FIELD_ORBITING_TIME_LEFT),
                ms,
            )
            || timed(
                e.is_iced,
                e.iced_time_left,
                e.has(Entity::FIELD_ICED_TIME_LEFT),
                ms,
            )
            || e.is_freezing
            || e.is_stone
            || e.is_clinging
            || (e.has(Entity::FIELD_DEATH_TIMER) && e.death_timer != -1.0)
            || (e.has(Entity::FIELD_VOID_TIME) && e.void_time != 0.0)
        {
            return 0.0;
        }
        let focus = if input.down(key_type::FOCUS_KEY) {
            0.5
        } else {
            1.0
        };
        if timed(
            e.is_departed,
            e.depart_time_left,
            e.has(Entity::FIELD_DEPART_TIME_LEFT),
            ms,
        ) && e.hero_type != hero_type::GLOB
        {
            return focus
                * level_value(
                    ability_level(e, ability_type::DEPART),
                    [270.0, 285.0, 300.0, 315.0, 330.0],
                );
        }
        let mut base = if e.has(Entity::FIELD_SPEED) {
            e.speed as f64
        } else {
            player_defaults().1
        };
        for z in &self.world.area.zones {
            if x < z.x as f64
                || x > z.x as f64 + z.width as f64
                || y < z.y as f64
                || y > z.y as f64 + z.height as f64
            {
                continue;
            }
            if z.has(Zone::FIELD_MINIMUM_SPEED) && z.minimum_speed.is_finite() {
                base = base.max(z.minimum_speed as f64);
            } else if z.has(Zone::FIELD_MAXIMUM_SPEED) && z.maximum_speed.is_finite() {
                base = base.min(z.maximum_speed as f64);
            }
            break;
        }
        let multiplier = if e.has(Entity::FIELD_EFFECTS_MULTIPLIER) {
            e.effects_multiplier.max(0.0) as f64
        } else {
            1.0
        };
        let mut slow = 1.0;
        let active_zone = self.world.area.zones.iter().any(|z| {
            (z.r#type == zone_type::ACTIVE_ZONE || z.r#type == zone_type::VICTORY_ZONE)
                && overlap(x, y, self.radius, rect(z))
        });
        let mut applied = 0u8;
        if active_zone && multiplier > 0.0 {
            for enemy in self.slow_sources.iter().copied() {
                for f in &enemy.effects {
                    if f.removed || f.radius <= 0.0 {
                        continue;
                    }
                    let (amount, scanner, bit) = match f.effect_type {
                        effect_type::ENEMY_SLOWING_EFFECT => (0.3, 1, 1),
                        effect_type::ENEMY_FREEZING_EFFECT => (0.85, 5, 2),
                        effect_type::ENEMY_WITHERING_EFFECT => (0.2, 49, 4),
                        _ => continue,
                    };
                    if applied & bit != 0 {
                        continue;
                    }
                    if e.has(Entity::FIELD_ROBO_SCANNER_ID)
                        && e.robo_scanner_id == scanner as f32
                        && !e.ability_one.as_deref().is_some_and(|a| a.disabled)
                    {
                        continue;
                    }
                    let center = if self.authoritative {
                        None
                    } else {
                        aura_position(enemy.id).filter(|p| p.iter().all(|v| v.is_finite()))
                    }
                    .unwrap_or([enemy.x, enemy.y]);
                    let dx = x - center[0] as f64;
                    let dy = y - center[1] as f64;
                    let range = f.radius as f64 + self.radius;
                    if dx * dx + dy * dy < range * range {
                        slow *= 1.0 - amount * multiplier;
                        applied |= bit;
                    }
                }
            }
        }
        if timed(
            e.is_burning,
            e.is_burning_time,
            e.has(Entity::FIELD_IS_BURNING_TIME),
            ms,
        ) {
            slow *= 0.05;
        }
        if e.under_dabot_effect {
            slow *= 0.5;
        }
        if e.is_sticky_coat_activated && !e.sticky_coat_disabled && e.sticky_coat_total_players > 0
        {
            slow *= 0.8;
        }
        if timed(
            e.is_bandaging,
            e.bandaging_time_left,
            e.has(Entity::FIELD_BANDAGING_TIME_LEFT),
            ms,
        ) {
            slow *= 0.5;
        }
        if timed(
            e.fusion_activated,
            e.fusion_time,
            e.has(Entity::FIELD_FUSION_TIME),
            ms,
        ) {
            slow *= 0.7;
        }
        if timed(
            e.is_umbreled,
            e.umbreled_time,
            e.has(Entity::FIELD_UMBRELED_TIME),
            ms,
        ) {
            slow *= 0.2;
        }
        if e.in_stream_path {
            slow = 1.0;
        }
        if timed(
            e.is_poisoned,
            e.poisoned_time_left,
            e.has(Entity::FIELD_POISONED_TIME_LEFT),
            ms,
        ) {
            slow *= 3.0;
        }
        let mut boost: f64 = 0.0;
        if effect(e, effect_type::FLOW_EFFECT) {
            boost = level_value(
                ability_level(e, ability_type::FLOW),
                [60.0, 90.0, 120.0, 150.0, 180.0],
            );
        }
        if timed(
            e.night_activated,
            e.night_time,
            e.has(Entity::FIELD_NIGHT_TIME),
            ms,
        ) {
            boost = boost.max(level_value(
                ability_level(e, ability_type::NIGHT),
                [0.0, 37.5, 75.0, 112.5, 150.0],
            ));
        }
        if e.mutatiorb_buff_speed_boost {
            boost = boost.max(if e.hero_type == hero_type::FACTORB {
                90.0
            } else {
                60.0
            });
        }
        if timed(
            e.sweet_tooth_consumed,
            e.sweet_tooth_consumed_time,
            e.has(Entity::FIELD_SWEET_TOOTH_CONSUMED_TIME),
            ms,
        ) {
            boost = boost.max(e.sweet_tooth_stat_boost as f64);
        }
        boost = boost.max(e.stream_path_speed_boost as f64);
        if timed(
            e.sour_candy_consumed,
            e.sour_candy_consumed_time,
            e.has(Entity::FIELD_SOUR_CANDY_CONSUMED_TIME),
            ms,
        ) {
            boost -= 30.0 * e.sour_candy_stat_reduction as f64;
        }
        let result = (base * slow + boost) * focus;
        if result.is_finite() {
            result.max(0.0)
        } else {
            0.0
        }
    }
    pub fn obstacles(&self) -> impl Iterator<Item = &MovementRect> {
        self.walls.iter().chain(self.removals.iter())
    }
    pub fn tick_rate(&self) -> f64 {
        f64::from(self.world.tick_rate)
    }
    pub fn transition_at(&self, x: f64, y: f64) -> bool {
        self.world.area.zones.iter().any(|z| {
            matches!(z.r#type, zone_type::EXIT_ZONE | zone_type::TELEPORT_ZONE)
                && overlap(x, y, self.radius, rect(z))
        })
    }
    pub fn safe_at(&self, x: f64, y: f64, offset: f64) -> bool {
        if !x.is_finite() || !y.is_finite() || (!self.authoritative && self.transition_at(x, y)) {
            return false;
        }
        for &(e, ghost) in &self.complex_sources {
            let enemy_radius = if e.radius > 0.0 {
                e.radius as f64
            } else {
                20.0
            };
            let travel = offset.max(0.0) * e.speed.max(0.0) as f64 / self.world.tick_rate as f64;
            let distance = (x - e.x as f64).hypot(y - e.y as f64);
            if ghost && distance < self.radius + enemy_radius + travel {
                return false;
            }
            for f in &e.effects {
                if f.removed || f.radius <= 0.0 {
                    continue;
                }
                if complex_influence(f.effect_type)
                    && distance < self.radius + f.radius as f64 + travel
                {
                    return false;
                }
            }
        }
        true
    }
    fn clamp(&self, mut p: Motion) -> Motion {
        let a = &self.world.area;
        if self.own.is_departed && self.own.hero_type == hero_type::REAPER {
            return p;
        }
        if a.width as f64 > 2.0 * self.radius && a.height as f64 > 2.0 * self.radius {
            let x = p.x.clamp(
                a.x as f64 + self.radius,
                a.x as f64 + a.width as f64 - self.radius,
            );
            let y = p.y.clamp(
                a.y as f64 + self.radius,
                a.y as f64 + a.height as f64 - self.radius,
            );
            p.hit_x |= x != p.x;
            p.hit_y |= y != p.y;
            p.x = x;
            p.y = y;
        }
        resolve(&mut p, self.radius, &self.walls);
        resolve(&mut p, self.radius, &self.removals);
        p
    }
    /// Resolve a deliberate instantaneous displacement (e.g. Warp) against
    /// the same arena geometry used by ordinary movement.
    pub fn resolve_position(&self, x: f64, y: f64) -> Motion {
        self.clamp(Motion {
            x,
            y,
            ..Default::default()
        })
    }
    /// Retained velocity in the ordinary movement equation. The first
    /// containing zone wins, just as in step().
    pub fn retained_velocity(world: &World, own: &Entity, x: f64, y: f64) -> f64 {
        let mut friction = 0.0;
        for z in &world.area.zones {
            if x >= z.x as f64
                && x <= z.x as f64 + z.width as f64
                && y >= z.y as f64
                && y <= z.y as f64 + z.height as f64
            {
                if z.has(Zone::FIELD_FRICTION) && z.friction.is_finite() {
                    friction = 1.0 - z.friction as f64;
                }
                break;
            }
        }
        if own.has_water_debuff {
            friction *= 1.0
                + 2.5
                    * if own.has(Entity::FIELD_EFFECTS_MULTIPLIER) {
                        own.effects_multiplier.max(0.0) as f64
                    } else {
                        1.0
                    };
        }
        friction
    }
    /// A fraction interpolates a full-tick endpoint, never scaled acceleration.
    pub fn step(&self, p: Motion, input: &MovementInput, offset: f64, fraction: f64) -> Motion {
        self.step_with_auras(p, input, offset, fraction, |_| None)
    }
    /// Client lookahead can supply predicted centers for modeled slowing
    /// auras at the start of this tick. Authoritative movement still reads
    /// the actual world; unsupported effects keep their original guards.
    pub fn step_with_auras(
        &self,
        mut p: Motion,
        input: &MovementInput,
        offset: f64,
        fraction: f64,
        aura_position: impl Fn(i32) -> Option<[f32; 2]>,
    ) -> Motion {
        p.hit_x = false;
        p.hit_y = false;
        if !self.supported || !self.safe_at(p.x, p.y, offset) {
            p.unsupported = true;
            return p;
        }
        let rate = self.world.tick_rate as f64;
        let max_speed = self.speed_with_auras(input, p.x, p.y, offset, aura_position) / rate;
        if max_speed <= 0.0 {
            p.vx = 0.0;
            p.vy = 0.0;
            return p;
        }
        let friction = Self::retained_velocity(self.world, self.own, p.x, p.y);
        let up = input.down(key_type::W_KEY) || input.down(key_type::UP_KEY);
        let down = input.down(key_type::S_KEY) || input.down(key_type::DOWN_KEY);
        let right = input.down(key_type::D_KEY) || input.down(key_type::RIGHT_KEY);
        let left = input.down(key_type::A_KEY) || input.down(key_type::LEFT_KEY);
        let mut dx = p.vx * friction;
        let mut dy = p.vy * friction;
        let mut limit = max_speed;
        if up || down || left || right {
            dx += max_speed
                * if right {
                    1.0
                } else if left {
                    -1.0
                } else {
                    0.0
                };
            dy += max_speed
                * if up {
                    -1.0
                } else if down {
                    1.0
                } else {
                    0.0
                };
        } else if input.mouse_active {
            let length = (input.mouse_x as f64).hypot(input.mouse_y as f64);
            limit *= (length / 150.0).min(1.0);
            if length > 0.0 {
                dx += input.mouse_x as f64 / length * limit;
                dy += input.mouse_y as f64 / length * limit;
            }
        }
        dx = dx.clamp(-limit, limit);
        dy = dy.clamp(-limit, limit);
        if dx.abs() < 0.001 / rate {
            dx = 0.0;
        }
        if dy.abs() < 0.001 / rate {
            dy = 0.0;
        }
        let raw_x = p.x + dx;
        let raw_y = p.y + dy;
        let mut full = self.clamp(Motion {
            x: raw_x,
            y: raw_y,
            vx: dx,
            vy: dy,
            ..Motion::default()
        });
        if !self.safe_at(raw_x, raw_y, offset + 1.0) || !self.safe_at(full.x, full.y, offset + 1.0)
        {
            full.unsupported = true;
            return full;
        }
        full.vx = if full.hit_x { 0.0 } else { dx };
        full.vy = if full.hit_y { 0.0 } else { dy };
        if fraction < 1.0 {
            let partial_x = p.x + (raw_x - p.x) * fraction;
            let partial_y = p.y + (raw_y - p.y) * fraction;
            let mut partial = self.clamp(Motion {
                x: partial_x,
                y: partial_y,
                vx: full.vx,
                vy: full.vy,
                ..Motion::default()
            });
            if partial.hit_x {
                partial.vx = 0.0;
            }
            if partial.hit_y {
                partial.vy = 0.0;
            }
            partial.unsupported = !self.safe_at(partial_x, partial_y, offset + fraction)
                || !self.safe_at(partial.x, partial.y, offset + fraction);
            return partial;
        }
        full
    }
}
