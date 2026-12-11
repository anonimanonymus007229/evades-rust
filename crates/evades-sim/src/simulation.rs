//! Deterministic single-area simulation. Unsupported spawn rules
//! are rejected rather than silently substituted. No transport or wall clock.
use crate::{
    abilities::{morfe, vengeance},
    definitions,
    enemy_behavior::{self, Behavior, Target},
    enemy_motion::{Bounds, SimEntity, zone_bounds},
    movement::{Motion, MovementInput, MovementPhysics},
    progression,
    proto::{
        Area, ClientPayload, Effect, Entity, Frame, ability_type, effect_type, entity_type,
        key_event, key_type, zone_type,
    },
    regions::Region,
    world::World,
};
use std::collections::BTreeMap;

pub const TICK_RATE: u32 = 60;
pub const MAX_ENTITIES: usize = 16_384;
pub type EntityId = i32;
/// One interface for the network server and deterministic in-process tests.
pub trait Game {
    fn tick(&self) -> u64;
    fn default_spawn(&self) -> [f32; 2];
    fn spawn_player(
        &mut self,
        hero: i32,
        name: &str,
        position: [f32; 2],
    ) -> Result<EntityId, String>;
    fn remove_player(&mut self, id: EntityId);
    fn apply_input(&mut self, id: EntityId, command: &ClientPayload) -> Result<(), String>;
    fn snapshot(&self, viewer: EntityId) -> Frame;
    fn advance(&mut self) -> Result<(), String>;
    fn warp(&mut self, _id: EntityId, _region: &str) -> Result<String, String> {
        Err("Region warps are unavailable in this simulation".into())
    }
    fn stop_input(&mut self, _id: EntityId) {}
    fn map(&self, _viewer: EntityId) -> Option<&crate::proto::BinaryMap> {
        None
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Cast(EntityId, i32),
    Downed(EntityId, EntityId),
    Hit(EntityId, EntityId),
    Pellet(EntityId, EntityId),
    Revived(EntityId, EntityId),
    Respawned(EntityId),
    Upgrade(EntityId, i32),
}

pub(crate) struct Player {
    pub(crate) state: Entity,
    pub(crate) motion: Motion,
    input: MovementInput,
    facing: f32,
    sequence: u32,
    casts: [bool; 2],
    flow: bool,
    harden: bool,
    paralysis: bool,
    barrier: bool,
    burn_ticks: u32,
    sticky_ticks: u32,
    magnetic_polarity: f64,
    reduced_radius: f32,
    lava_burn_ticks: u32,
    knockback: [f64; 2],
    knockback_ticks: u32,
    knockback_multiplier: f64,
    pub(crate) void_ticks: u32,
    pub(crate) void_exiled: bool,
    pub(crate) void_pending: bool,
    void_drain_ticks: u32,
}
impl Player {
    fn sync_void(&mut self) {
        self.state.void_time = self.void_ticks as f32 * 1000. / 60.;
        self.state.void_locked = self.void_pending;
        self.state.void_drain_time_left = self.void_drain_ticks as f32 * 1000. / 60.;
        for f in [
            Entity::FIELD_VOID_TIME,
            Entity::FIELD_VOID_LOCKED,
            Entity::FIELD_VOID_DRAIN_TIME_LEFT,
        ] {
            self.state.set(f);
        }
    }
    fn start_void(&mut self) {
        if self.void_ticks == 0 && !self.void_pending {
            self.void_ticks = 600;
            self.flow = false;
            self.harden = false;
            self.paralysis = false;
            self.casts = [false; 2];
            self.sync_void();
        }
    }
    pub(crate) fn clear_void(&mut self) {
        self.void_ticks = 0;
        self.void_pending = false;
        self.void_exiled = false;
        self.void_drain_ticks = 150;
        self.sync_void();
    }
}
fn void_enemy(kind: i32) -> bool {
    matches!(
        kind,
        entity_type::VOID_CRAWLER_ENEMY
            | entity_type::VOID_DRAIN_ENEMY
            | entity_type::VOID_SWARM_ENEMY
            | entity_type::VOID_SNIPER_ENEMY
            | entity_type::VOID_SWARM_PROJECTILE
            | entity_type::VOID_SNIPER_PROJECTILE
    )
}
struct Enemy {
    state: Entity,
    motion: SimEntity,
    previous: [f32; 2],
    behavior: Behavior,
    bounds: Bounds,
    reverse_ticks: u32,
    minimize_ticks: u32,
    slow_ticks: u32,
    freeze_ticks: u32,
    paralysis_ticks: u32,
    night_harmless_ticks: u32,
}
enum Ball {
    Morfe(morfe::Spell, morfe::Projectile, Bounds),
    Vengeance(vengeance::Projectile, vengeance::Rect),
}
struct Projectile {
    id: EntityId,
    owner: EntityId,
    ball: Ball,
    hit_out: Vec<EntityId>,
    hit_return: Vec<EntityId>,
}
struct EnemyShot {
    state: Entity,
    velocity: [f32; 2],
    bounds: Bounds,
    life: u32,
    initial_radius: f32,
}
pub struct Simulation {
    area: Area,
    pub(crate) tick: u64,
    rng: u64,
    next_id: EntityId,
    pub(crate) players: BTreeMap<EntityId, Player>,
    enemies: BTreeMap<EntityId, Enemy>,
    static_entities: Vec<Entity>,
    walls: Vec<crate::movement::MovementRect>,
    pellets: BTreeMap<EntityId, Entity>,
    pellet_zones: Vec<Bounds>,
    pellet_multiplier: f32,
    magnetism: bool,
    partial_magnetism: bool,
    void_returning: Option<bool>,
    projectiles: Vec<Projectile>,
    enemy_shots: Vec<EnemyShot>,
    garden: Vec<crate::garden::Attachment>,
    events: Vec<Event>,
    pending_events: Vec<Event>,
}
fn base_entity(id: EntityId, kind: i32, x: f32, y: f32, radius: f32) -> Entity {
    let mut e = Entity::default();
    e.id = id;
    e.entity_type = kind;
    e.x = x;
    e.y = y;
    e.radius = radius;
    for f in [
        Entity::FIELD_ID,
        Entity::FIELD_ENTITY_TYPE,
        Entity::FIELD_X,
        Entity::FIELD_Y,
        Entity::FIELD_RADIUS,
    ] {
        e.set(f);
    }
    e
}
fn effect(kind: i32, radius: f32) -> Effect {
    let mut e = Effect::default();
    e.id = kind;
    e.effect_type = kind;
    e.radius = radius;
    for f in [
        Effect::FIELD_ID,
        Effect::FIELD_EFFECT_TYPE,
        Effect::FIELD_RADIUS,
        Effect::FIELD_REMOVED,
    ] {
        e.set(f);
    }
    e
}
fn contains(z: &crate::proto::Zone, x: f32, y: f32) -> bool {
    x >= z.x as f32
        && x < (z.x as f32 + z.width as f32)
        && y >= z.y as f32
        && y < (z.y as f32 + z.height as f32)
}
fn bounds(area: &Area) -> Bounds {
    Bounds {
        left: area.x as f32,
        top: area.y as f32,
        right: area.x as f32 + area.width as f32,
        bottom: area.y as f32 + area.height as f32,
    }
}
impl Simulation {
    pub fn new(area: Area, seed: u64) -> Result<Self, String> {
        if !bounds(&area).is_valid() {
            return Err("invalid arena bounds".into());
        }
        Ok(Self {
            area,
            tick: 0,
            rng: seed.max(1),
            next_id: 1,
            players: BTreeMap::new(),
            enemies: BTreeMap::new(),
            static_entities: Vec::new(),
            walls: Vec::new(),
            pellets: BTreeMap::new(),
            pellet_zones: Vec::new(),
            pellet_multiplier: 1.,
            magnetism: false,
            partial_magnetism: false,
            void_returning: None,
            projectiles: Vec::new(),
            enemy_shots: Vec::new(),
            garden: Vec::new(),
            events: Vec::new(),
            pending_events: Vec::new(),
        })
    }
    pub fn from_region(region: &Region, index: usize, seed: u64) -> Result<Self, String> {
        let area = region.protocol_area(index)?;
        let definition = &region.areas[index];
        let mut sim = Self::new(area, seed)?;
        for asset in &definition.assets {
            let id = sim.id()?;
            let (entity, wall) = crate::arena_assets::decode(definition, asset, id)?;
            sim.static_entities.push(entity);
            sim.walls.extend(wall);
        }
        sim.magnetism = definition.properties["magnetism"]
            .as_bool()
            .unwrap_or(false);
        sim.partial_magnetism = definition.properties["partial_magnetism"]
            .as_bool()
            .unwrap_or(false);
        sim.void_returning = definition.properties["void_destination"]["returning"].as_bool();
        let mut previous_spawn = None;
        for zone in &definition.zones {
            let [x, y, w, h] = zone.rect.map(|v| v as f32);
            let b = Bounds {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            for spawn in &zone.spawner {
                let types = spawn["types"].as_array().ok_or("missing enemy types")?;
                let count = spawn["count"].as_u64().unwrap_or(1);
                if count == 0 {
                    continue;
                }
                let radius = spawn["radius"].as_f64().ok_or("missing enemy radius")? as f32;
                // Ravel velocity is per legacy 30Hz tick.
                let speed = spawn["speed"].as_f64().ok_or("missing enemy speed")? as f32 * 0.5;
                if types.is_empty()
                    || types
                        .iter()
                        .any(|t| t.as_str().and_then(enemy_behavior::kind).is_none())
                {
                    return Err(format!(
                        "unsupported enemy spawner in {} area {}: {}",
                        region.name,
                        index + 1,
                        spawn["types"]
                    ));
                }
                if spawn.get("x").is_some()
                    || spawn.get("y").is_some()
                    || spawn.get("angle").is_some()
                {
                    return Err("scripted enemy spawn not implemented".into());
                }
                if count > MAX_ENTITIES as u64
                    || !b.is_valid()
                    || radius < 0.
                    || (radius == 0.
                        && (speed != 0. || types.iter().any(|t| t.as_str() != Some("repelling"))))
                    || !radius.is_finite()
                    || speed < 0.
                    || !speed.is_finite()
                    || w < radius * 2.
                    || h < radius * 2.
                {
                    return Err("invalid enemy spawn".into());
                }
                for spawn_index in 0..count {
                    let t = types[(sim.random() * types.len() as f64) as usize]
                        .as_str()
                        .unwrap();
                    let kind = enemy_behavior::kind(t).unwrap();
                    let mut angle = (sim.random() * std::f64::consts::TAU) as f32;
                    if t == "icicle" {
                        let direction = if sim.random() < 0.5 {
                            0.
                        } else {
                            std::f32::consts::PI
                        };
                        angle = direction
                            + if spawn["horizontal"].as_bool().unwrap_or(false) {
                                0.
                            } else {
                                std::f32::consts::FRAC_PI_2
                            };
                    }
                    if let Some(heading) = spawn["heading"].as_object() {
                        match heading
                            .get("mode")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Random")
                        {
                            "Random" => {}
                            "Fixed" => {
                                angle = heading["angle"]
                                    .as_f64()
                                    .ok_or("missing heading")?
                                    .to_radians() as f32
                            }
                            "OneOf" => {
                                let values = heading["choices"]
                                    .as_array()
                                    .filter(|v| !v.is_empty())
                                    .ok_or("empty heading choices")?;
                                angle = values[(sim.random() * values.len() as f64) as usize]
                                    .as_f64()
                                    .ok_or("invalid heading")?
                                    .to_radians() as f32;
                            }
                            _ => return Err("unsupported heading mode".into()),
                        }
                    }
                    let px = sim.spawn_coordinate(
                        &spawn["position_x"],
                        x + radius,
                        x + w - radius,
                        previous_spawn.map(|p: [f32; 2]| p[0]),
                    )?;
                    let py = sim.spawn_coordinate(
                        &spawn["position_y"],
                        y + radius,
                        y + h - radius,
                        previous_spawn.map(|p| p[1]),
                    )?;
                    let (mut px, mut py, vx, vy) = if t == "wall" {
                        // Evenly spaced along the inset perimeter, as in Ravel.
                        let clockwise = spawn["move_clockwise"].as_bool().unwrap_or(true);
                        let mut wall = SimEntity::new(
                            x + w / 2.,
                            y + radius,
                            if clockwise { speed } else { -speed },
                            0.,
                            radius,
                            kind,
                        );
                        let perimeter = 2. * (w + h - 4. * radius);
                        wall.wall_speed = perimeter * spawn_index as f32 / count.max(1) as f32;
                        wall.tick_wall(b);
                        let (vx, vy) = match wall.wall_dir {
                            0 => (0., -speed),
                            1 => (speed, 0.),
                            2 => (0., speed),
                            _ => (-speed, 0.),
                        };
                        (wall.x, wall.y, vx, vy)
                    } else {
                        (px, py, angle.cos() * speed, angle.sin() * speed)
                    };
                    // Random positions in authored zones may land inside a wall.
                    // Resolve their circle against solid geometry before admission.
                    let mut position = Motion {
                        x: f64::from(px),
                        y: f64::from(py),
                        ..Motion::default()
                    };
                    crate::movement::resolve(&mut position, f64::from(radius), &sim.walls);
                    px = (position.x as f32).clamp(b.left + radius, b.right - radius);
                    py = (position.y as f32).clamp(b.top + radius, b.bottom - radius);
                    if sim.walls.iter().any(|&wall| {
                        crate::movement::overlap(
                            f64::from(px),
                            f64::from(py),
                            f64::from(radius),
                            wall,
                        )
                    }) {
                        // Rejection sampling for random spawns only. A conflicting
                        // explicitly authored placement remains an error.
                        if t == "wall"
                            || !spawn["position_x"].is_null()
                            || !spawn["position_y"].is_null()
                        {
                            return Err("authored spawn overlaps wall".into());
                        }
                        let mut found = false;
                        for _ in 0..128 {
                            px = x + radius + (w - 2. * radius) * sim.random() as f32;
                            py = y + radius + (h - 2. * radius) * sim.random() as f32;
                            if !sim.walls.iter().any(|&wall| {
                                crate::movement::overlap(
                                    f64::from(px),
                                    f64::from(py),
                                    f64::from(radius),
                                    wall,
                                )
                            }) {
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            return Err("no free enemy spawn".into());
                        }
                    }
                    let id = sim.spawn_enemy(kind, [px, py], [vx, vy], radius, b)?;
                    previous_spawn = Some([px, py]);
                    let random = if matches!(
                        kind,
                        entity_type::NEGATIVE_MAGNETIC_SNIPER_ENEMY
                            | entity_type::POSITIVE_MAGNETIC_SNIPER_ENEMY
                            | entity_type::VOID_SWARM_ENEMY
                            | entity_type::VOID_SNIPER_ENEMY
                            | entity_type::SEEDLING_ENEMY
                            | entity_type::FIREFLY_ENEMY
                            | entity_type::SWITCH_ENEMY
                            | entity_type::WAVY_SWITCH_ENEMY
                            | entity_type::SPIRAL_SWITCH_ENEMY
                            | entity_type::HOMING_SWITCH_ENEMY
                            | entity_type::OSCILLATING_SWITCH_ENEMY
                            | entity_type::ZIGZAG_SWITCH_ENEMY
                            | entity_type::ZONING_SWITCH_ENEMY
                    ) {
                        sim.random() as f32
                    } else {
                        0.
                    };
                    let enemy = sim.enemies.get_mut(&id).unwrap();
                    enemy.behavior.configure_spawn(
                        spawn_index,
                        count,
                        spawn["turn_speed"].as_f64().map(|v| v as f32),
                    );
                    enemy
                        .behavior
                        .configure_grass(spawn["powered"].as_bool().unwrap_or(false));
                    enemy.behavior.configure_authored(spawn, random)?;
                    if let Some(radius) = spawn["effect_radius"].as_f64() {
                        enemy.behavior.set_aura_radius(radius as f32);
                        if let Some((_, radius)) = enemy.behavior.aura() {
                            if let Some(effect) = enemy.state.effects.first_mut() {
                                effect.radius = radius;
                            }
                        }
                    }
                }
            }
        }
        let explicit = definition
            .zones
            .iter()
            .any(|z| z.properties["spawns_pellets"].as_bool() == Some(true));
        for z in &definition.zones {
            let enabled = if explicit {
                z.properties["spawns_pellets"].as_bool() == Some(true)
            } else {
                matches!(z.kind.as_deref(), Some("active" | "victory"))
                    && z.properties["spawns_pellets"].as_bool() != Some(false)
            };
            let [x, y, w, h] = z.rect.map(|v| v as f32);
            if enabled && w > 20. && h > 20. {
                sim.pellet_zones.push(Bounds {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                });
            }
        }
        sim.pellet_multiplier = definition.properties["pellet_multiplier"]
            .as_f64()
            .or_else(|| region.properties["pellet_multiplier"].as_f64())
            .unwrap_or(1.) as f32
            * definition.properties["map_exp_multiplier"]
                .as_f64()
                .unwrap_or(1.) as f32;
        let count = definition.properties["pellet_count"]
            .as_u64()
            .or_else(|| region.properties["pellet_count"].as_u64())
            .unwrap_or(25);
        let count = if sim.area.victory_area && count == 25 {
            if definition.properties["authored"].as_bool() == Some(true) {
                250
            } else {
                200
            }
        } else {
            count
        };
        if count > MAX_ENTITIES as u64 {
            return Err("too many pellets".into());
        }
        if !sim.pellet_zones.is_empty() {
            for _ in 0..count {
                let pos = sim.random_pellet_position();
                let id = sim.id()?;
                sim.pellets
                    .insert(id, base_entity(id, entity_type::PELLET, pos[0], pos[1], 8.));
            }
        }
        Ok(sim)
    }
    fn spawn_coordinate(
        &mut self,
        placement: &serde_json::Value,
        lo: f32,
        hi: f32,
        previous: Option<f32>,
    ) -> Result<f32, String> {
        let num = |key: &str| {
            placement[key]
                .as_f64()
                .map(|x| x as f32)
                .ok_or_else(|| format!("invalid spawn {key}"))
        };
        let value = match placement["mode"].as_str().unwrap_or("Anywhere") {
            "Anywhere" => lo + (hi - lo) * self.random() as f32,
            "At" => num("at")?,
            "Between" => {
                let from = num("from")?;
                from + (num("to")? - from) * self.random() as f32
            }
            "AfterPrevious" => previous.ok_or("missing previous spawn")? + num("offset")?,
            "OneOf" => {
                let values = placement["choices"]
                    .as_array()
                    .filter(|v| !v.is_empty())
                    .ok_or("empty spawn choices")?;
                values[(self.random() * values.len() as f64) as usize]
                    .as_f64()
                    .ok_or("invalid spawn choice")? as f32
            }
            _ => return Err("unsupported spawn placement".into()),
        };
        if !value.is_finite() {
            return Err("invalid spawn coordinate".into());
        }
        Ok(value.clamp(lo, hi))
    }
    fn random(&mut self) -> f64 {
        // Stable xorshift64; deterministic independent of the host clock.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        ((self.rng >> 11) as f64) / (1u64 << 53) as f64
    }
    fn id(&mut self) -> Result<EntityId, String> {
        if self.players.len()
            + self.enemies.len()
            + self.static_entities.len()
            + self.projectiles.len()
            + self.pellets.len()
            + self.enemy_shots.len()
            + self.garden.len()
            >= MAX_ENTITIES
        {
            return Err("entity limit reached".into());
        }
        let id = self.next_id;
        if id >= crate::region_simulation::PLAYER_ID_START {
            return Err("arena entity ID space exhausted".into());
        }
        self.next_id = self.next_id.checked_add(1).ok_or("entity ID exhausted")?;
        Ok(id)
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    fn random_pellet_position(&mut self) -> [f32; 2] {
        let weight = |b: &Bounds| f64::from(b.right - b.left) * f64::from(b.bottom - b.top);
        let total = self.pellet_zones.iter().map(weight).sum::<f64>();
        let mut choice = self.random() * total;
        let b = *self
            .pellet_zones
            .iter()
            .find(|b| {
                choice -= weight(b);
                choice < 0.
            })
            .unwrap_or_else(|| self.pellet_zones.last().unwrap());
        let mut pos = [
            b.left + 10. + (b.right - b.left - 20.) * self.random() as f32,
            b.top + 10. + (b.bottom - b.top - 20.) * self.random() as f32,
        ];
        for _ in 0..128 {
            if !self.walls.iter().any(|&wall| {
                crate::movement::overlap(f64::from(pos[0]), f64::from(pos[1]), 5., wall)
            }) {
                break;
            }
            pos = [
                b.left + 10. + (b.right - b.left - 20.) * self.random() as f32,
                b.top + 10. + (b.bottom - b.top - 20.) * self.random() as f32,
            ];
        }
        pos
    }
    pub fn area(&self) -> &Area {
        &self.area
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    pub fn default_spawn(&self) -> [f32; 2] {
        self.area
            .zones
            .iter()
            .find(|z| z.r#type == zone_type::SAFE_ZONE && z.width >= 30 && z.height >= 30)
            .map_or(
                [
                    self.area.x as f32 + self.area.width as f32 / 2.,
                    self.area.y as f32 + self.area.height as f32 / 2.,
                ],
                |z| {
                    [
                        z.x as f32 + z.width as f32 / 2.,
                        z.y as f32 + z.height as f32 / 2.,
                    ]
                },
            )
    }
    pub fn spawn_player(
        &mut self,
        hero: i32,
        name: &str,
        position: [f32; 2],
    ) -> Result<EntityId, String> {
        if !supported_hero(hero) || !position.iter().all(|v| v.is_finite()) {
            return Err("unsupported hero or invalid player position".into());
        }
        let b = bounds(&self.area);
        if position[0] < b.left + 15.
            || position[0] > b.right - 15.
            || position[1] < b.top + 15.
            || position[1] > b.bottom - 15.
        {
            return Err("player spawn outside arena".into());
        }
        let id = self.id()?;
        let mut state = base_entity(id, entity_type::PLAYER, position[0], position[1], 15.);
        state.hero_type = hero;
        state.name = name.chars().take(32).collect();
        definitions::initialize_player(&mut state, hero)?;
        state.death_timer_total = 10.;
        for f in [
            Entity::FIELD_HERO_TYPE,
            Entity::FIELD_NAME,
            Entity::FIELD_SPEED,
            Entity::FIELD_LEVEL,
            Entity::FIELD_EXPERIENCE,
            Entity::FIELD_PREVIOUS_LEVEL_EXPERIENCE,
            Entity::FIELD_UPGRADE_POINTS,
            Entity::FIELD_RESCUED_COUNT,
            Entity::FIELD_DEATH_TIMER_TOTAL,
            Entity::FIELD_EFFECTS,
            Entity::FIELD_ENERGY,
            Entity::FIELD_MAX_ENERGY,
            Entity::FIELD_ENERGY_REGEN,
            Entity::FIELD_DEATH_TIMER,
            Entity::FIELD_NEXT_LEVEL_EXPERIENCE,
            Entity::FIELD_ABILITY_ONE,
            Entity::FIELD_ABILITY_TWO,
            Entity::FIELD_NIGHT_ACTIVATED,
            Entity::FIELD_NIGHT_TIME,
        ] {
            state.set(f);
        }
        self.players.insert(
            id,
            Player {
                state,
                motion: Motion {
                    x: position[0] as f64,
                    y: position[1] as f64,
                    ..Default::default()
                },
                input: MovementInput::default(),
                facing: 0.,
                sequence: 0,
                casts: [false; 2],
                flow: false,
                harden: false,
                paralysis: false,
                barrier: false,
                burn_ticks: 0,
                sticky_ticks: 0,
                magnetic_polarity: 1.,
                reduced_radius: 0.,
                lava_burn_ticks: 0,
                knockback: [0.; 2],
                knockback_ticks: 0,
                knockback_multiplier: 0.,
                void_ticks: 0,
                void_exiled: false,
                void_pending: false,
                void_drain_ticks: 150,
            },
        );
        Ok(id)
    }
    pub fn spawn_enemy(
        &mut self,
        kind: i32,
        position: [f32; 2],
        velocity: [f32; 2],
        radius: f32,
        b: Bounds,
    ) -> Result<EntityId, String> {
        let motion = SimEntity::new(
            position[0],
            position[1],
            velocity[0],
            velocity[1],
            radius,
            kind,
        );
        let behavior = Behavior::new(kind, motion).ok_or("unsupported enemy")?;
        if !motion.is_valid()
            || !b.is_valid()
            || radius < 0.
            || (radius == 0. && (kind != entity_type::REPELLING_ENEMY || velocity != [0., 0.]))
            || position[0] < b.left + radius
            || position[0] > b.right - radius
            || position[1] < b.top + radius
            || position[1] > b.bottom - radius
        {
            return Err("invalid enemy geometry".into());
        }
        let id = self.id()?;
        let mut state = base_entity(id, kind, position[0], position[1], radius);
        state.speed = velocity[0].hypot(velocity[1]) * TICK_RATE as f32;
        state.set(Entity::FIELD_SPEED);
        if let Some((kind, radius)) = behavior.aura() {
            let mut effect = Effect::default();
            effect.id = 1;
            effect.effect_type = kind;
            effect.radius = radius;
            for field in [
                Effect::FIELD_ID,
                Effect::FIELD_EFFECT_TYPE,
                Effect::FIELD_RADIUS,
                Effect::FIELD_REMOVED,
            ] {
                effect.set(field);
            }
            state.effects.push(effect);
            state.set(Entity::FIELD_EFFECTS);
        }
        self.enemies.insert(
            id,
            Enemy {
                state,
                motion,
                previous: position,
                behavior,
                bounds: b,
                reverse_ticks: 0,
                minimize_ticks: 0,
                slow_ticks: 0,
                freeze_ticks: 0,
                paralysis_ticks: 0,
                night_harmless_ticks: 0,
            },
        );
        let count = match kind {
            entity_type::FLOWER_ENEMY => 5,
            entity_type::SEEDLING_ENEMY => 1,
            _ => 0,
        };
        for i in 0..count {
            let attachment_id = match self.id() {
                Ok(id) => id,
                Err(error) => {
                    self.enemies.remove(&id);
                    self.garden.retain(|p| p.state.source_entity_id != id);
                    return Err(error);
                }
            };
            let (projectile, angle) = if kind == entity_type::FLOWER_ENEMY {
                (
                    entity_type::FLOWER_PROJECTILE,
                    (126.0 + i as f32 * 72.).to_radians(),
                )
            } else {
                (entity_type::SEEDLING_PROJECTILE, behavior.orbit_angle)
            };
            let mut attachment =
                crate::garden::Attachment::new(attachment_id, id, projectile, angle, radius);
            attachment.state.x = position[0] + angle.cos() * radius;
            attachment.state.y = position[1] + angle.sin() * radius;
            attachment.state.alpha = 1.;
            self.garden.push(attachment);
        }
        Ok(id)
    }
    pub fn remove_player(&mut self, id: EntityId) {
        self.players.remove(&id);
        self.projectiles.retain(|p| p.owner != id);
    }
    pub(crate) fn take_player(&mut self, id: EntityId) -> Option<Player> {
        self.projectiles.retain(|p| p.owner != id);
        self.players.remove(&id)
    }
    pub(crate) fn insert_player(&mut self, id: EntityId, mut player: Player, position: [f32; 2]) {
        player.state.id = id;
        player.state.x = position[0];
        player.state.y = position[1];
        player.motion = Motion {
            x: position[0] as f64,
            y: position[1] as f64,
            ..Default::default()
        };
        self.players.insert(id, player);
    }
    pub(crate) fn stop_input(&mut self, id: EntityId) {
        if let Some(p) = self.players.get_mut(&id) {
            p.input = MovementInput::default();
            p.casts = [false; 2];
            p.motion.vx = 0.;
            p.motion.vy = 0.;
        }
    }
    pub fn player(&self, id: EntityId) -> Option<&Entity> {
        self.players.get(&id).map(|p| &p.state)
    }
    pub fn is_alive(&self, id: EntityId) -> bool {
        self.player(id).is_some_and(|p| p.death_timer < 0.)
    }
    pub fn set_ability_level(
        &mut self,
        id: EntityId,
        slot: usize,
        level: i32,
    ) -> Result<(), String> {
        if !(0..=5).contains(&level) {
            return Err("invalid ability level".into());
        }
        let p = self.players.get_mut(&id).ok_or("unknown player")?;
        let ability = match slot {
            0 => p.state.ability_one.as_mut(),
            1 => p.state.ability_two.as_mut(),
            _ => None,
        }
        .ok_or("unknown ability")?;
        if definitions::configure_level(ability, level) {
            Ok(())
        } else {
            Err("invalid ability level".into())
        }
    }
    pub fn apply_input(&mut self, id: EntityId, command: &ClientPayload) -> Result<(), String> {
        let p = self.players.get_mut(&id).ok_or("unknown player")?;
        if command.has(ClientPayload::FIELD_SEQUENCE) && command.sequence != 0 {
            let sequence = command.sequence as u32;
            if sequence == p.sequence || sequence.wrapping_sub(p.sequence) >= 1u32 << 31 {
                return Ok(());
            }
            p.sequence = sequence;
        }
        if command.keys.len() > 64 {
            return Err("too many input keys".into());
        }
        let mut held = BTreeMap::new();
        for k in &command.keys {
            let was_down = *held.get(&k.key_type).unwrap_or(&p.input.down(k.key_type));
            let down = k.key_event == key_event::KEY_DOWN;
            held.insert(k.key_type, down);
            if down && !was_down {
                match k.key_type {
                    key_type::ABILITY_ONE_KEY => p.casts[0] = true,
                    key_type::ABILITY_TWO_KEY => p.casts[1] = true,
                    _ => {
                        if progression::upgrade(&mut p.state, k.key_type) {
                            self.pending_events.push(Event::Upgrade(id, k.key_type));
                        }
                    }
                }
            }
        }
        p.input.apply(command);
        Ok(())
    }
    pub fn snapshot(&self, viewer: EntityId) -> Frame {
        let mut entities: Vec<_> = self
            .players
            .values()
            .map(|p| p.state.clone())
            .chain(self.enemies.values().map(|e| e.state.clone()))
            .chain(self.static_entities.iter().cloned())
            .chain(self.pellets.values().cloned())
            .chain(self.enemy_shots.iter().map(|p| p.state.clone()))
            .chain(self.garden.iter().map(|p| p.state.clone()))
            .collect();
        for p in &self.projectiles {
            let (kind, x, y, r) = match &p.ball {
                Ball::Morfe(spell, p, _) => {
                    (spell.entity_type(), p.motion.x, p.motion.y, p.motion.radius)
                }
                Ball::Vengeance(p, _) => (
                    entity_type::VENGEANCE_PROJECTILE,
                    p.position[0] as f32,
                    p.position[1] as f32,
                    p.radius as f32,
                ),
            };
            let mut e = base_entity(p.id, kind, x, y, r);
            e.source_entity_id = p.owner;
            e.set(Entity::FIELD_SOURCE_ENTITY_ID);
            entities.push(e);
        }
        Frame {
            complete: true,
            has_self_id: self.players.contains_key(&viewer),
            self_id: viewer as u32,
            sequence: self.players.get(&viewer).map_or(0, |p| p.sequence),
            has_tick_rate: true,
            tick_rate: TICK_RATE as f32,
            has_server_time: true,
            server_time: ((self.tick as u128 * 1000 / TICK_RATE as u128) & u32::MAX as u128) as u32,
            has_area: true,
            area: self.area.clone(),
            entities,
            ..Default::default()
        }
    }
    /// Per-client observation, not mutable access to hidden RNG or velocities.
    pub fn view(&self, id: EntityId) -> World {
        let mut w = World::default();
        w.apply(&mut self.snapshot(id));
        w
    }
    pub fn step(&mut self) {
        self.tick = self.tick.saturating_add(1);
        self.events.clear();
        self.events.append(&mut self.pending_events);
        // One shared observation for movement physics, never cloned per player.
        let world = self.view(0);
        let mut casts = Vec::new();
        let spawn = self.default_spawn();
        for (&id, p) in &mut self.players {
            p.state.iced_time_left = (p.state.iced_time_left - 1000. / 60.).max(0.);
            p.state.poisoned_time_left = (p.state.poisoned_time_left - 1000. / 60.).max(0.);
            p.state.is_iced = p.state.iced_time_left > 0.;
            p.state.is_poisoned = p.state.poisoned_time_left > 0.;
            for f in [
                Entity::FIELD_IS_ICED,
                Entity::FIELD_ICED_TIME_LEFT,
                Entity::FIELD_IS_POISONED,
                Entity::FIELD_POISONED_TIME_LEFT,
            ] {
                p.state.set(f);
            }
            if p.void_pending {
                continue;
            }
            if p.void_exiled && p.state.death_timer >= 0. && self.void_returning == Some(true) {
                p.void_pending = true;
                p.sync_void();
                continue;
            }
            if p.void_ticks > 0 {
                let active = self.area.zones.iter().any(|z| {
                    z.r#type == zone_type::ACTIVE_ZONE && contains(z, p.state.x, p.state.y)
                });
                if self.void_returning != Some(false) {
                    p.void_ticks = 0;
                    p.state.death_timer = 10.;
                    if p.void_exiled && self.void_returning == Some(true) {
                        p.void_pending = true;
                    }
                    p.sync_void();
                    continue;
                } else if !active {
                    p.void_ticks = 0;
                } else {
                    p.void_ticks = p.void_ticks.saturating_sub(1);
                    if p.input.down(key_type::ACTION_KEY) {
                        p.void_ticks = 0;
                    }
                    if p.void_ticks == 0 {
                        p.void_pending = true;
                        p.sync_void();
                        continue;
                    }
                }
                p.sync_void();
            }
            if p.state.death_timer >= 0. {
                p.casts = [false; 2];
                p.state.death_timer = (p.state.death_timer - 1. / TICK_RATE as f32).max(0.);
                if p.state.death_timer == 0. {
                    p.state.death_timer = -1.;
                    p.state.x = spawn[0];
                    p.state.y = spawn[1];
                    p.motion = Motion {
                        x: spawn[0] as f64,
                        y: spawn[1] as f64,
                        ..Default::default()
                    };
                    p.state.energy = p.state.max_energy as f32;
                    p.magnetic_polarity = 1.;
                    p.reduced_radius = 0.;
                    p.lava_burn_ticks = 0;
                    p.knockback_ticks = 0;
                    p.clear_void();
                    p.flow = false;
                    p.harden = false;
                    p.paralysis = false;
                    p.state.effects.clear();
                    p.state.night_time = 0.;
                    p.state.night_activated = false;
                    self.events.push(Event::Respawned(id));
                }
                continue;
            }
            p.state.energy = (p.state.energy + p.state.energy_regen / TICK_RATE as f32)
                .min(p.state.max_energy as f32);
            p.state.night_time = (p.state.night_time - 1000. / TICK_RATE as f32).max(0.);
            p.state.night_activated = p.state.night_time > 0.;
            // Continuous abilities are charged in game time, not per input.
            let cost = if p.harden {
                12.
            } else if p.flow {
                1.5
            } else {
                0.
            };
            p.state.energy = (p.state.energy - cost / TICK_RATE as f32).max(0.);
            if p.state.energy == 0. {
                p.harden = false;
                p.flow = false;
            }
            p.state.effects.clear();
            if p.flow {
                p.state.effects.push(effect(effect_type::FLOW_EFFECT, 0.));
            }
            if p.harden {
                p.state.effects.push(effect(effect_type::HARDEN_EFFECT, 0.));
            }
            if p.paralysis {
                let level = p.state.ability_two.as_ref().map_or(0, |a| a.level);
                if let Some(r) = definitions::ability_value("Paralysis", level, "radius") {
                    p.state
                        .effects
                        .push(effect(effect_type::PARALYSIS_EFFECT, r));
                }
            }
            let active =
                self.area.zones.iter().any(|z| {
                    z.r#type == zone_type::ACTIVE_ZONE && contains(z, p.state.x, p.state.y)
                });
            p.barrier = false;
            p.sticky_ticks = p.sticky_ticks.saturating_sub(1);
            let mut burning = false;
            let mut disabled = !p.harden
                && self.enemies.values().any(|enemy| {
                    enemy.state.entity_type == entity_type::DISABLING_GHOST_ENEMY
                        && (p.state.x - enemy.state.x).hypot(p.state.y - enemy.state.y)
                            < p.state.radius + enemy.state.radius
                });
            let mut enlarged = false;
            let mut withering = false;
            let mut reducing = false;
            let mut void_drain = false;
            let mut lava = false;
            let mut quicksand = None;
            let mut magnetic_multiplier: f64 = 1.;
            let mut slippery = false;
            let mut force = [0.0f64; 2];
            if active {
                let mut drain = false;
                for enemy in self.enemies.values() {
                    if enemy.freeze_ticks > 0 || enemy.paralysis_ticks > 0 {
                        continue;
                    }
                    if enemy.behavior.kind == enemy_behavior::LOCAL_BURNING
                        && (p.state.x - enemy.state.x).hypot(p.state.y - enemy.state.y)
                            < 120. + p.state.radius
                    {
                        burning = true;
                    }
                    if let Some((kind, radius)) = enemy.behavior.aura() {
                        if (p.state.x - enemy.state.x).hypot(p.state.y - enemy.state.y)
                            < radius + p.state.radius
                        {
                            if !p.harden
                                && !p.state.night_activated
                                && matches!(
                                    kind,
                                    effect_type::ENEMY_GRAVITY_EFFECT
                                        | effect_type::ENEMY_REPELLING_EFFECT
                                )
                            {
                                let dx = f64::from(p.state.x - enemy.state.x);
                                let dy = f64::from(p.state.y - enemy.state.y);
                                let d = dx.hypot(dy);
                                if d > 0. {
                                    // Ravel: six legacy units/tick, decaying by half every 100 units.
                                    let a = 3.
                                        * 2.0f64.powf(-d / 100.)
                                        * if kind == effect_type::ENEMY_GRAVITY_EFFECT {
                                            -1.
                                        } else {
                                            1.
                                        };
                                    force[0] += a * dx / d;
                                    force[1] += a * dy / d;
                                }
                            }
                            if kind == effect_type::ENEMY_VOID_DRAIN_EFFECT
                                && !p.harden
                                && !p.barrier
                                && !p.state.night_activated
                                && p.void_ticks == 0
                            {
                                void_drain = true;
                            }
                            if kind == effect_type::ENEMY_QUICKSAND_EFFECT
                                && !p.harden
                                && !p.state.night_activated
                            {
                                quicksand = Some(f64::from(enemy.behavior.quicksand_strength()));
                            }
                            if kind == effect_type::ENEMY_LAVA_EFFECT
                                && !p.harden
                                && !p.state.night_activated
                            {
                                lava = true;
                            }
                            if kind == effect_type::ENEMY_BARRIER_EFFECT {
                                p.barrier = true;
                            }
                            if kind == effect_type::ENEMY_EXPERIENCE_DRAIN_EFFECT {
                                p.state.experience =
                                    (p.state.experience - 2. * p.state.level as f32 / 60.).max(0.);
                            }
                            if !p.harden && !p.state.night_activated {
                                enlarged |= kind == effect_type::ENEMY_ENLARGING_EFFECT;
                                slippery |= kind == effect_type::ENEMY_SLIPPERY_EFFECT;
                                reducing |= kind == effect_type::ENEMY_REDUCING_EFFECT;
                            }
                            if kind == effect_type::ENEMY_DISABLING_EFFECT {
                                disabled = true;
                            }
                            if kind == effect_type::ENEMY_WITHERING_EFFECT {
                                withering = true;
                            }
                            if kind == effect_type::ENEMY_MAGNETIC_REDUCTION_EFFECT {
                                magnetic_multiplier = magnetic_multiplier.min(0.5);
                            }
                            if kind == effect_type::ENEMY_MAGNETIC_NULLIFICATION_EFFECT {
                                magnetic_multiplier = 0.;
                            }
                            if kind == effect_type::ENEMY_DRAINING_EFFECT {
                                drain = true;
                            }
                            if kind == effect_type::ENEMY_TOXIC_EFFECT {
                                p.state.energy =
                                    p.state.energy.min(p.state.max_energy as f32 * 0.7);
                            }
                        }
                    }
                }
                if withering {
                    p.state.energy = (p.state.energy - 12. / 60.).max(0.);
                }
                if drain {
                    p.state.energy = (p.state.energy - 15. / TICK_RATE as f32).max(0.);
                }
            }
            p.burn_ticks = if burning {
                p.burn_ticks.saturating_add(1)
            } else {
                p.burn_ticks.saturating_sub(1)
            };
            if p.burn_ticks > 60 && !p.barrier && !p.harden {
                p.state.death_timer = 10.;
                p.burn_ticks = 0;
                p.flow = false;
                p.harden = false;
                p.paralysis = false;
                p.state.effects.clear();
                continue;
            }
            if void_drain && !p.barrier {
                p.void_drain_ticks = p.void_drain_ticks.saturating_sub(1);
                if p.void_drain_ticks == 0 {
                    p.start_void();
                }
                p.sync_void();
            } else if p.void_drain_ticks != 150 {
                p.void_drain_ticks = 150;
                p.sync_void();
            }
            disabled |= p.void_ticks > 0;
            if disabled {
                p.flow = false;
                p.harden = false;
                p.paralysis = false;
                p.state.effects.clear();
            }
            for a in [&mut p.state.ability_one, &mut p.state.ability_two]
                .into_iter()
                .flatten()
            {
                a.disabled = disabled;
                a.set(crate::proto::Ability::FIELD_DISABLED);
            }
            let reducing = reducing && !enlarged;
            p.reduced_radius =
                (p.reduced_radius + if reducing { 0.5 / 60. } else { -0.5 / 60. }).clamp(0., 1.);
            if p.reduced_radius >= 1. - 1e-6 && !p.harden && !p.barrier && !p.state.night_activated
            {
                p.reduced_radius = 0.;
                p.state.death_timer = 10.;
                p.flow = false;
                p.harden = false;
                p.paralysis = false;
                p.state.effects.clear();
                continue;
            }
            p.state.reduced = reducing;
            p.state.set(Entity::FIELD_REDUCED);
            p.state.radius = definitions::player_defaults()["radius"]
                .as_f64()
                .unwrap_or(15.) as f32
                * (1. - p.reduced_radius)
                + if enlarged { 10. } else { 0. };
            p.state.is_enlarging = enlarged;
            p.state.set(Entity::FIELD_IS_ENLARGING);
            if lava {
                if p.state.energy >= p.state.max_energy as f32 {
                    p.state.energy = 0.;
                    p.lava_burn_ticks = 90;
                } else {
                    p.state.energy = (p.state.energy + 8. / 60.).min(p.state.max_energy as f32);
                }
            }
            p.state.is_burning = p.lava_burn_ticks > 0;
            p.state.is_burning_time = p.lava_burn_ticks as f32 * 1000. / 60.;
            p.state.lava_gaining_energy = lava;
            p.state.set(Entity::FIELD_IS_BURNING);
            p.state.set(Entity::FIELD_IS_BURNING_TIME);
            p.state.set(Entity::FIELD_LAVA_GAINING_ENERGY);
            p.lava_burn_ticks = p.lava_burn_ticks.saturating_sub(1);
            let mut movement_state = p.state.clone();
            movement_state.is_enlarging = false;
            if p.void_ticks > 0 {
                movement_state.void_time = 0.;
                movement_state.speed *= ((p.void_ticks as f32 - 588.) / 12.).clamp(0., 1.);
                p.motion.vx = 0.;
                p.motion.vy = 0.;
            }

            if p.sticky_ticks > 0 {
                movement_state.speed *= 0.7;
            }
            let physics = MovementPhysics::authoritative(&world, &movement_state);
            let mut next = physics.step(p.motion, &p.input, 0., 1.);
            if p.void_ticks > 0 && p.void_ticks <= 588 {
                next = Motion {
                    x: p.motion.x,
                    y: p.motion.y,
                    ..Motion::default()
                };
            }
            if slippery && !next.unsupported && p.motion.vx.hypot(p.motion.vy) > 1e-6 {
                let heading = [p.facing.cos() as f64, p.facing.sin() as f64];
                let speed = f64::from(movement_state.speed) / 60.;
                if speed > 1e-6 {
                    next = physics.resolve_position(
                        p.motion.x + heading[0] * speed,
                        p.motion.y + heading[1] * speed,
                    );
                    next.vx = heading[0] * speed;
                    next.vy = heading[1] * speed;
                }
            }
            if !next.unsupported {
                if active
                    && !p.harden
                    && !p.state.is_iced
                    && (self.magnetism || self.partial_magnetism)
                {
                    let speed_multiplier = if withering { 0.8 } else { 1. };
                    let magnetic = (if self.magnetism { 300. } else { 0. })
                        + if self.partial_magnetism {
                            f64::from(p.state.speed) / 2.
                        } else {
                            0.
                        };
                    if self.magnetism {
                        next.y = p.motion.y;
                        next.vy = 0.;
                    }
                    force[1] +=
                        magnetic * magnetic_multiplier * p.magnetic_polarity * speed_multiplier
                            / 60.;
                }
                if let Some(quicksand) = quicksand {
                    let heading = p.input.heading();
                    force = [heading[0] * quicksand / 60., heading[1] * quicksand / 60.];
                    next.x = p.motion.x;
                    next.y = p.motion.y;
                    next.vx = force[0];
                    next.vy = force[1];
                }
                if p.knockback_ticks > 0 {
                    force[0] += p.knockback[0] * p.knockback_multiplier;
                    force[1] += p.knockback[1] * p.knockback_multiplier;
                    p.knockback_ticks -= 1;
                    p.knockback_multiplier = (p.knockback_multiplier - 5.1 / 60.).max(0.);
                }
                if force != [0., 0.] {
                    let shifted = physics.resolve_position(next.x + force[0], next.y + force[1]);
                    next.x = shifted.x;
                    next.y = shifted.y;
                }
                let dx = next.x - p.motion.x;
                let dy = next.y - p.motion.y;
                if dx.hypot(dy) > 1e-6 {
                    p.facing = dy.atan2(dx) as f32;
                }
                p.motion = next;
                p.state.x = next.x as f32;
                p.state.y = next.y as f32;
            }
            for (i, a) in [&mut p.state.ability_one, &mut p.state.ability_two]
                .into_iter()
                .enumerate()
            {
                if let Some(a) = a.as_mut() {
                    a.cooldown = (a.cooldown - 1. / TICK_RATE as f32).max(0.);
                    let toggle = matches!(
                        a.ability_type,
                        ability_type::FLOW | ability_type::HARDEN | ability_type::PARALYSIS
                    );
                    let cost = if toggle {
                        if a.ability_type == ability_type::PARALYSIS && p.paralysis {
                            a.energy_cost
                        } else {
                            0.
                        }
                    } else {
                        a.energy_cost
                    };
                    if p.casts[i]
                        && a.level > 0
                        && !a.locked
                        && !a.disabled
                        && a.cooldown == 0.
                        && p.state.energy >= cost
                    {
                        p.state.energy -= cost;
                        if !toggle {
                            a.cooldown = a.total_cooldown;
                        }
                        casts.push((
                            id,
                            a.ability_type,
                            a.level,
                            p.facing,
                            [p.state.x, p.state.y],
                        ));
                    }
                }
            }
            p.casts = [false; 2];
        }
        for (owner, kind, level, angle, origin) in casts {
            self.events.push(Event::Cast(owner, kind));
            if kind == ability_type::NIGHT {
                let p = self.players.get_mut(&owner).unwrap();
                p.state.night_activated = true;
                p.state.night_time = 7000.;
                continue;
            }
            if kind == ability_type::FLOW || kind == ability_type::HARDEN {
                let p = self.players.get_mut(&owner).unwrap();
                let was_harden = p.harden;
                if kind == ability_type::FLOW {
                    p.flow = !p.flow;
                    if p.flow {
                        p.harden = false;
                    }
                } else {
                    p.harden = !p.harden;
                    if p.harden {
                        p.flow = false;
                    }
                }
                if was_harden && !p.harden {
                    if let Some(a) = p.state.ability_two.as_mut() {
                        a.cooldown = a.total_cooldown;
                    }
                }
                // Contact protection takes effect on the cast tick.
                p.state.effects.clear();
                if p.flow {
                    p.state.effects.push(effect(effect_type::FLOW_EFFECT, 0.));
                }
                if p.harden {
                    p.state.effects.push(effect(effect_type::HARDEN_EFFECT, 0.));
                }
                continue;
            }
            if kind == ability_type::WARP {
                let p = self.players.get_mut(&owner).unwrap();
                let distance =
                    definitions::ability_value("Warp", level, "distance").unwrap_or(0.) as f64;
                let target = MovementPhysics::authoritative(&world, &p.state).resolve_position(
                    p.motion.x + f64::from(angle).cos() * distance,
                    p.motion.y + f64::from(angle).sin() * distance,
                );
                p.motion = target;
                p.state.x = target.x as f32;
                p.state.y = target.y as f32;
                continue;
            }
            if kind == ability_type::PARALYSIS {
                let p = self.players.get_mut(&owner).unwrap();
                p.paralysis = !p.paralysis;
                let radius = definitions::ability_value("Paralysis", level, "radius").unwrap_or(0.);
                p.state
                    .effects
                    .retain(|e| e.effect_type != effect_type::PARALYSIS_EFFECT);
                if p.paralysis {
                    p.state
                        .effects
                        .push(effect(effect_type::PARALYSIS_EFFECT, radius));
                } else {
                    for e in self.enemies.values_mut() {
                        if !e.behavior.immune()
                            && (origin[0] - e.state.x).hypot(origin[1] - e.state.y)
                                < radius + e.state.radius
                        {
                            e.paralysis_ticks = 120;
                        }
                    }
                    if let Some(a) = p.state.ability_two.as_mut() {
                        a.cooldown = a.total_cooldown;
                    }
                }
                continue;
            }
            let mut balls = Vec::new();
            if kind == ability_type::VENGEANCE {
                if let Some(radius) = vengeance::radius(level) {
                    let b = bounds(&self.area);
                    let rect = vengeance::Rect {
                        lo: [b.left as f64 + radius, b.top as f64 + radius],
                        hi: [b.right as f64 - radius, b.bottom as f64 - radius],
                    };
                    if let Some(p) =
                        vengeance::Projectile::new(origin.map(f64::from), angle, radius)
                    {
                        balls.push(Ball::Vengeance(p, rect));
                    }
                }
            } else {
                let spell = if kind == ability_type::REVERSE {
                    morfe::Spell::Reverse
                } else {
                    morfe::Spell::Minimize
                };
                let b = zone_bounds(&world);
                for offset in morfe::offsets(level as u32).unwrap_or_default() {
                    if let Some(p) = morfe::Projectile::new(origin, angle + offset, spell, b) {
                        balls.push(Ball::Morfe(spell, p, b));
                    }
                }
            }
            for ball in balls {
                if let Ok(id) = self.id() {
                    self.projectiles.push(Projectile {
                        id,
                        owner,
                        ball,
                        hit_out: Vec::new(),
                        hit_return: Vec::new(),
                    });
                }
            }
        }
        let targets: Vec<_> = self
            .players
            .values()
            .map(|p| Target {
                position: [p.state.x, p.state.y],
                detectable: p.state.death_timer < 0.
                    && p.void_ticks == 0
                    && !p.void_pending
                    && !p.state.night_activated
                    && self.area.zones.iter().any(|z| {
                        z.r#type == zone_type::ACTIVE_ZONE && contains(z, p.state.x, p.state.y)
                    }),
            })
            .collect();
        let visible_targets: Vec<_> = self
            .players
            .values()
            .map(|p| Target {
                position: [p.state.x, p.state.y],
                detectable: !p.state.night_activated,
            })
            .collect();
        let radar_targets: Vec<_> = self
            .players
            .values()
            .map(|p| Target {
                position: [p.state.x, p.state.y],
                detectable: p.state.death_timer < 0.
                    && p.void_ticks == 0
                    && !p.void_pending
                    && !p.state.night_activated
                    && p.input.heading() != [0., 0.]
                    && !p.harden
                    && self.area.zones.iter().any(|z| {
                        z.r#type == zone_type::ACTIVE_ZONE && contains(z, p.state.x, p.state.y)
                    }),
            })
            .collect();
        let mut enemy_shots = Vec::new();
        for enemy in self.enemies.values_mut() {
            enemy.previous = [enemy.state.x, enemy.state.y];
            enemy.reverse_ticks = enemy.reverse_ticks.saturating_sub(1);
            enemy.minimize_ticks = enemy.minimize_ticks.saturating_sub(1);
            enemy.slow_ticks = enemy.slow_ticks.saturating_sub(1);
            enemy.freeze_ticks = enemy.freeze_ticks.saturating_sub(1);
            enemy.night_harmless_ticks = enemy.night_harmless_ticks.saturating_sub(1);
            enemy.paralysis_ticks = enemy.paralysis_ticks.saturating_sub(1);
            enemy.behavior.advance_grass();
            let frozen = enemy.freeze_ticks > 0 || enemy.paralysis_ticks > 0;
            if !frozen {
                enemy.behavior.prepare(
                    &mut enemy.motion,
                    if enemy.state.entity_type == entity_type::PHANTOM_ENEMY {
                        &visible_targets
                    } else {
                        &targets
                    },
                );
            }
            let mut motion = enemy.motion;
            // Keep base velocity, including the reflected sign. Apply speed
            // and radius modifiers only to the current tick.
            let scale = if enemy.slow_ticks > 0 || enemy.minimize_ticks > 0 {
                0.25
            } else {
                1.
            };
            if !frozen {
                motion.vx *= scale;
                motion.vy *= scale;
                motion.wall_speed *= scale;
                if enemy.minimize_ticks > 0 {
                    motion.radius *= 0.25;
                }
                let old = [motion.vx, motion.vy];
                if enemy.state.entity_type == entity_type::STAR_ENEMY {
                    let b = enemy.bounds;
                    motion.x = (motion.x + motion.vx)
                        .clamp(b.left + motion.radius, b.right - motion.radius);
                    motion.y = (motion.y + motion.vy)
                        .clamp(b.top + motion.radius, b.bottom - motion.radius);
                } else {
                    motion.predict(1, enemy.bounds);
                }
                if !self.walls.is_empty() {
                    let mut position = Motion {
                        x: f64::from(motion.x),
                        y: f64::from(motion.y),
                        ..Motion::default()
                    };
                    crate::movement::resolve(&mut position, f64::from(motion.radius), &self.walls);
                    if position.hit_x {
                        motion.vx = -motion.vx;
                    }
                    if position.hit_y {
                        motion.vy = -motion.vy;
                    }
                    motion.x = position.x as f32;
                    motion.y = position.y as f32;
                }
                enemy.behavior.reflected(&motion, old, &targets);
                for shot in enemy.behavior.shots(
                    &motion,
                    if enemy.state.entity_type == entity_type::RADAR_ENEMY {
                        &radar_targets
                    } else {
                        &targets
                    },
                ) {
                    enemy_shots.push((enemy.state.id, enemy.bounds, shot));
                }
                enemy.motion.x = motion.x;
                enemy.motion.y = motion.y;
                enemy.motion.vx = motion.vx / scale;
                enemy.motion.vy = motion.vy / scale;
                enemy.motion.wall_dir = motion.wall_dir;
                if enemy.state.entity_type == entity_type::STAR_ENEMY {
                    enemy.motion.vx = 0.;
                    enemy.motion.vy = 0.;
                }
            }
            if let Some(alpha) = enemy.behavior.alpha() {
                enemy.state.alpha = alpha;
                enemy.state.set(Entity::FIELD_ALPHA);
            }
            enemy.state.x = enemy.motion.x;
            enemy.state.y = enemy.motion.y;
            enemy.state.radius = if enemy.minimize_ticks > 0 {
                enemy.motion.radius * 0.25
            } else {
                enemy.motion.radius
            };
            enemy.state.speed = if frozen {
                0.
            } else {
                (if enemy.motion.is_wall {
                    enemy.motion.wall_speed
                } else {
                    enemy.motion.vx.hypot(enemy.motion.vy)
                }) * scale
                    * TICK_RATE as f32
            };
        }
        for (source, bounds, shot) in enemy_shots {
            if let Ok(id) = self.id() {
                let mut state = base_entity(
                    id,
                    shot.kind,
                    shot.position[0],
                    shot.position[1],
                    shot.radius,
                );
                state.source_entity_id = source;
                state.set(Entity::FIELD_SOURCE_ENTITY_ID);
                state.speed = shot.speed * 60.;
                state.set(Entity::FIELD_SPEED);
                state.is_harmless = matches!(
                    shot.kind,
                    entity_type::POISON_SNIPER_PROJECTILE
                        | entity_type::SPEED_SNIPER_PROJECTILE
                        | entity_type::REGEN_SNIPER_PROJECTILE
                        | entity_type::ICE_SNIPER_PROJECTILE
                        | entity_type::NEGATIVE_MAGNETIC_SNIPER_PROJECTILE
                        | entity_type::POSITIVE_MAGNETIC_SNIPER_PROJECTILE
                        | enemy_behavior::LOCAL_STICKY_SHOT
                        | enemy_behavior::LOCAL_STICKY_TRAIL
                );
                state.set(Entity::FIELD_IS_HARMLESS);
                self.enemy_shots.push(EnemyShot {
                    state,
                    velocity: [shot.angle.cos() * shot.speed, shot.angle.sin() * shot.speed],
                    bounds,
                    life: shot.life,
                    initial_radius: shot.radius,
                });
            }
        }
        let trails: Vec<_> = self
            .players
            .values()
            .filter(|p| {
                p.sticky_ticks > 0
                    && p.sticky_ticks % 15 == 0
                    && p.state.death_timer < 0.
                    && self.area.zones.iter().any(|z| {
                        z.r#type == zone_type::ACTIVE_ZONE && contains(z, p.state.x, p.state.y)
                    })
            })
            .map(|p| [p.state.x, p.state.y])
            .collect();
        for pos in trails {
            if let Ok(id) = self.id() {
                let mut state =
                    base_entity(id, enemy_behavior::LOCAL_STICKY_TRAIL, pos[0], pos[1], 8.);
                state.is_harmless = true;
                state.set(Entity::FIELD_IS_HARMLESS);
                self.enemy_shots.push(EnemyShot {
                    state,
                    velocity: [0., 0.],
                    bounds: bounds(&self.area),
                    life: 300,
                    initial_radius: 8.,
                });
            }
        }
        self.enemy_shots.retain_mut(|shot| {
            if shot.life == 0 {
                return false;
            }
            shot.life -= 1;
            if shot.state.entity_type == entity_type::FIRE_TRAIL_ENEMY {
                shot.state.alpha = (shot.life as f32 / 30. + 0.2).min(1.);
                shot.state.set(Entity::FIELD_ALPHA);
            }
            let previous = [shot.state.x, shot.state.y];
            if shot.state.entity_type == entity_type::VOID_SNIPER_PROJECTILE {
                shot.state.radius = (shot.state.radius + 0.5).min(shot.initial_radius * 6.);
            }
            if shot.state.entity_type == entity_type::VOID_SWARM_PROJECTILE {
                let target = targets
                    .iter()
                    .filter(|t| t.detectable)
                    .filter_map(|t| {
                        let dx = t.position[0] - previous[0];
                        let dy = t.position[1] - previous[1];
                        let d = dx.hypot(dy);
                        (d < 300.).then_some((d, dy.atan2(dx)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, angle)) = target {
                    let a = shot.velocity[1].atan2(shot.velocity[0]);
                    let diff = (angle - a).sin().atan2((angle - a).cos());
                    let a = a + diff.clamp(-0.025, 0.025);
                    let speed = shot.velocity[0].hypot(shot.velocity[1]);
                    shot.velocity = [a.cos() * speed, a.sin() * speed];
                }
            }
            if shot.state.entity_type == entity_type::LEAF_PROJECTILE {
                let a = shot.velocity[1].atan2(shot.velocity[0]) + 0.02;
                let speed = shot.velocity[0].hypot(shot.velocity[1]);
                shot.velocity = [a.cos() * speed, a.sin() * speed];
            }
            if shot.state.entity_type == enemy_behavior::LOCAL_STICKY_TRAIL {
                shot.state.radius = (300 - shot.life).min(150) as f32 / 3.;
            }
            shot.state.x += shot.velocity[0];
            shot.state.y += shot.velocity[1];
            let r = shot.state.radius;
            if shot.state.entity_type == entity_type::RADAR_PROJECTILE {
                let Some(source) = self.enemies.get(&shot.state.source_entity_id) else {
                    return false;
                };
                let range = source.behavior.aura().map_or(150., |(_, r)| r);
                if (shot.state.x - source.state.x).hypot(shot.state.y - source.state.y) > range {
                    return false;
                }
            }
            if self.walls.iter().any(|&wall| {
                crate::movement::overlap(
                    f64::from(shot.state.x),
                    f64::from(shot.state.y),
                    f64::from(r),
                    wall,
                )
            }) {
                return false;
            }
            if shot.state.x - r < shot.bounds.left
                || shot.state.x + r > shot.bounds.right
                || shot.state.y - r < shot.bounds.top
                || shot.state.y + r > shot.bounds.bottom
            {
                return false;
            }
            for (&id, p) in &mut self.players {
                if p.state.death_timer >= 0.
                    || p.void_ticks > 0
                    || p.void_pending
                    || self.area.zones.iter().any(|z| {
                        shot.state.entity_type != entity_type::FROST_GIANT_ICE_PROJECTILE
                            && shot.state.entity_type != entity_type::RADAR_PROJECTILE
                            && matches!(z.r#type, zone_type::SAFE_ZONE | zone_type::VICTORY_ZONE)
                            && contains(z, p.state.x, p.state.y)
                    })
                {
                    continue;
                }
                if (p.harden || p.barrier)
                    && shot.state.entity_type != entity_type::CORROSIVE_SNIPER_PROJECTILE
                {
                    continue;
                }
                if morfe::circle_contact(
                    [previous[0] - p.state.x, previous[1] - p.state.y],
                    [shot.state.x - p.state.x, shot.state.y - p.state.y],
                    r + p.state.radius,
                )
                .is_none()
                {
                    continue;
                }
                if void_enemy(shot.state.entity_type) {
                    if p.state.night_activated {
                        p.state.night_activated = false;
                        p.state.night_time = 0.;
                    } else {
                        p.start_void();
                    }
                    continue;
                }
                match shot.state.entity_type {
                    enemy_behavior::LOCAL_STICKY_SHOT => {
                        p.sticky_ticks = 60;
                    }
                    enemy_behavior::LOCAL_STICKY_TRAIL => {
                        p.sticky_ticks = p.sticky_ticks.max(2);
                        continue;
                    }
                    entity_type::NEGATIVE_MAGNETIC_SNIPER_PROJECTILE => {
                        p.magnetic_polarity = 1.;
                    }
                    entity_type::POSITIVE_MAGNETIC_SNIPER_PROJECTILE => {
                        p.magnetic_polarity = -1.;
                    }

                    entity_type::ICE_SNIPER_PROJECTILE => {
                        p.state.is_iced = true;
                        p.state.iced_time_left = 1000.;
                    }
                    entity_type::POISON_SNIPER_PROJECTILE => {
                        p.state.is_poisoned = true;
                        p.state.poisoned_time_left = 1000.;
                    }
                    entity_type::SPEED_SNIPER_PROJECTILE => {
                        p.state.speed = (p.state.speed - 30.).max(150.);
                    }
                    entity_type::REGEN_SNIPER_PROJECTILE => {
                        p.state.energy_regen = (p.state.energy_regen - 0.4).max(1.);
                    }
                    _ => {
                        if p.state.night_activated
                            && shot.state.entity_type != entity_type::CORROSIVE_SNIPER_PROJECTILE
                        {
                            p.state.night_activated = false;
                            p.state.night_time = 0.;
                        } else {
                            p.state.death_timer = 10.;
                            p.flow = false;
                            p.harden = false;
                            p.paralysis = false;
                            p.state.effects.clear();
                            self.events.push(Event::Downed(id, shot.state.id));
                        }
                    }
                }
                self.events.push(Event::Hit(shot.state.id, id));
                if shot.state.entity_type == entity_type::RADAR_PROJECTILE {
                    continue;
                }
                return false;
            }
            true
        });
        self.garden.retain_mut(|attachment| {
            let Some(source) = self.enemies.get(&attachment.state.source_entity_id) else {
                return false;
            };
            let radius = source.state.radius;
            let pos = [source.state.x, source.state.y];
            let near = self.players.values().any(|p| {
                p.state.death_timer < 0.
                    && !p.state.night_activated
                    && self.area.zones.iter().any(|z| {
                        z.r#type == zone_type::ACTIVE_ZONE && contains(z, p.state.x, p.state.y)
                    })
                    && (p.state.x - pos[0]).hypot(p.state.y - pos[1])
                        < 85. + radius * 2.5 + p.state.radius
            });
            let suppressed = source.freeze_ticks > 0 || source.paralysis_ticks > 0;
            let harmless = suppressed
                || source.reverse_ticks > 0
                || source.night_harmless_ticks > 0
                || source.behavior.harmless()
                || radius < 1.;
            attachment.advance(
                pos,
                radius,
                source.behavior.orbit_angle,
                near,
                source.behavior.growth_multiplier,
                suppressed,
                harmless,
            );
            true
        });
        // Attached projectiles may hit multiple players and remain attached.
        for attachment in &self.garden {
            let shot = &attachment.state;
            if shot.radius <= 0. || shot.is_harmless {
                continue;
            }
            for (&id, p) in &mut self.players {
                if p.state.death_timer >= 0.
                    || p.harden
                    || p.barrier
                    || p.void_ticks > 0
                    || p.void_pending
                {
                    continue;
                }
                if (p.state.x - shot.x).hypot(p.state.y - shot.y) >= p.state.radius + shot.radius {
                    continue;
                }
                if p.state.night_activated {
                    p.state.night_activated = false;
                    p.state.night_time = 0.;
                } else {
                    p.state.death_timer = 10.;
                    p.flow = false;
                    p.harden = false;
                    p.paralysis = false;
                    p.state.effects.clear();
                    self.events.push(Event::Downed(id, shot.id));
                }
            }
        }
        self.projectiles.retain_mut(|p| {
            let Some(owner) = self.players.get(&p.owner) else {
                return false;
            };
            let (position, previous, radius, returning, spell) = match &mut p.ball {
                Ball::Morfe(spell, ball, b) => {
                    let previous = [ball.motion.x, ball.motion.y];
                    let Some(x) = ball.step(*b) else { return false };
                    (x, previous, ball.motion.radius, false, Some(*spell))
                }
                Ball::Vengeance(ball, b) => {
                    let returning = ball.tick >= vengeance::OUT_TICKS;
                    let Some(x) = ball.step([owner.state.x as f64, owner.state.y as f64], *b)
                    else {
                        return false;
                    };
                    let x = x.map(|v| v as f32);
                    (x, x, ball.radius as f32, returning, None)
                }
            };
            for (&id, e) in &mut self.enemies {
                if e.behavior.immune() {
                    continue;
                }
                let hit = if returning {
                    &mut p.hit_return
                } else {
                    &mut p.hit_out
                };
                let contact = if spell.is_some() {
                    morfe::circle_contact(
                        [previous[0] - e.previous[0], previous[1] - e.previous[1]],
                        [position[0] - e.state.x, position[1] - e.state.y],
                        radius + e.state.radius,
                    )
                    .is_some()
                } else {
                    (position[0] - e.state.x).hypot(position[1] - e.state.y)
                        <= radius + e.state.radius
                };
                if hit.contains(&id) || !contact {
                    continue;
                }
                hit.push(id);
                self.events.push(Event::Hit(p.id, id));
                match spell {
                    Some(morfe::Spell::Reverse) => {
                        if e.reverse_ticks == 0 {
                            e.motion.vx = -e.motion.vx;
                            e.motion.vy = -e.motion.vy;
                        }
                        e.reverse_ticks = 240;
                    }
                    Some(morfe::Spell::Minimize) => e.minimize_ticks = 240,
                    None if returning => e.freeze_ticks = 360,
                    None => e.slow_ticks = 360,
                }
            }
            true
        });
        let mut reset_grass = false;
        for (&id, p) in &mut self.players {
            if p.state.death_timer >= 0.
                || p.void_ticks > 0
                || p.void_pending
                || self.area.zones.iter().any(|z| {
                    matches!(z.r#type, zone_type::SAFE_ZONE | zone_type::VICTORY_ZONE)
                        && contains(z, p.state.x, p.state.y)
                })
            {
                continue;
            }
            for (&enemy_id, e) in &mut self.enemies {
                if e.state.radius == 0. {
                    continue;
                }
                if (e.state.x - p.state.x).hypot(e.state.y - p.state.y)
                    > e.state.radius + p.state.radius
                {
                    continue;
                }
                if e.state.entity_type == entity_type::BLIND_ENEMY
                    && p.motion.vx.hypot(p.motion.vy) <= 1e-6
                {
                    continue;
                }
                if (p.harden || p.barrier) && e.state.entity_type != entity_type::CORROSIVE_ENEMY {
                    continue;
                }
                match e.state.entity_type {
                    entity_type::CACTUS_ENEMY => {
                        if !p.state.night_activated {
                            let dx = f64::from(p.state.x - e.state.x);
                            let dy = f64::from(p.state.y - e.state.y);
                            let distance = dx.hypot(dy) - f64::from(p.state.radius);
                            let step = (f64::from(e.state.radius) * 4. + 50. - distance) / 12.;
                            let angle = dy.atan2(dx);
                            p.knockback = [angle.cos() * step, angle.sin() * step];
                            p.knockback_ticks = 12;
                            p.knockback_multiplier = 1.;
                            e.behavior.compress_cactus();
                        }
                        continue;
                    }
                    entity_type::POISON_GHOST_ENEMY => {
                        if p.state.poisoned_time_left <= 0. {
                            p.state.is_poisoned = true;
                            p.state.poisoned_time_left = 150.;
                        }
                        continue;
                    }
                    entity_type::ICE_GHOST_ENEMY => {
                        if p.state.iced_time_left <= 0. {
                            p.state.is_iced = true;
                            p.state.iced_time_left = 150.;
                        }
                        continue;
                    }
                    entity_type::SPEED_GHOST_ENEMY => {
                        p.state.speed = (p.state.speed - 225. / 60.).max(p.state.speed.min(150.));
                        continue;
                    }
                    entity_type::REGEN_GHOST_ENEMY => {
                        p.state.energy_regen = (p.state.energy_regen - 3. / 60.).max(1.);
                        continue;
                    }
                    entity_type::NEGATIVE_MAGNETIC_GHOST_ENEMY => {
                        p.magnetic_polarity = 1.;
                        continue;
                    }
                    entity_type::POSITIVE_MAGNETIC_GHOST_ENEMY => {
                        p.magnetic_polarity = -1.;
                        continue;
                    }
                    entity_type::GRAVITY_GHOST_ENEMY | entity_type::REPELLING_GHOST_ENEMY => {
                        let dx = f64::from(e.state.x - p.state.x);
                        let dy = f64::from(e.state.y - p.state.y);
                        let d = dx.hypot(dy);
                        if d > 0. {
                            let displacement =
                                if e.state.entity_type == entity_type::GRAVITY_GHOST_ENEMY {
                                    d.min(3.)
                                } else {
                                    -3.
                                };
                            let physics = MovementPhysics::authoritative(&world, &p.state);
                            let shifted = physics.resolve_position(
                                p.motion.x + dx / d * displacement,
                                p.motion.y + dy / d * displacement,
                            );
                            p.motion.x = shifted.x;
                            p.motion.y = shifted.y;
                            p.state.x = shifted.x as f32;
                            p.state.y = shifted.y as f32;
                        }
                        continue;
                    }
                    _ => {}
                }
                if e.state.entity_type == entity_type::GRASS_ENEMY {
                    if reset_grass {
                        e.behavior.reset_grass();
                    }
                    if !p.state.night_activated {
                        e.behavior.touch_grass();
                    }
                }
                if e.behavior.harmless()
                    || e.reverse_ticks > 0
                    || e.freeze_ticks > 0
                    || e.paralysis_ticks > 0
                    || e.night_harmless_ticks > 0
                {
                    continue;
                }
                if p.state.night_activated && e.state.entity_type != entity_type::CORROSIVE_ENEMY {
                    p.state.night_activated = false;
                    p.state.night_time = 0.;
                    e.night_harmless_ticks = 120;
                    continue;
                }
                if void_enemy(e.state.entity_type) {
                    p.start_void();
                    break;
                }
                p.state.death_timer = 10.;
                p.flow = false;
                p.harden = false;
                p.paralysis = false;
                p.state.effects.clear();
                reset_grass |= e.behavior.grass_resets_on_hit();
                self.events.push(Event::Downed(id, enemy_id));
                break;
            }
        }
        if reset_grass {
            for e in self.enemies.values_mut() {
                e.behavior.reset_grass();
            }
        }
        let living: Vec<_> = self
            .players
            .iter()
            .filter(|(_, p)| p.state.death_timer < 0. && p.void_ticks == 0 && !p.void_pending)
            .map(|(&id, p)| (id, p.state.x, p.state.y, p.state.radius))
            .collect();
        for (&id, p) in &mut self.players {
            if p.void_ticks > 0
                && living.iter().any(|&(other, x, y, r)| {
                    id != other && (x - p.state.x).hypot(y - p.state.y) <= r + p.state.radius
                })
            {
                p.void_ticks = 0;
                p.sync_void();
            }
            if p.void_exiled && p.state.death_timer >= 0. && self.void_returning == Some(true) {
                p.void_pending = true;
                p.sync_void();
            }
        }
        // Resolve rescue from a stable list of surviving allies (no revival
        // chains within a single tick). Reversed enemies can revive too.
        let survivors: Vec<_> = self
            .players
            .iter()
            .filter(|(_, p)| p.state.death_timer < 0.)
            .map(|(&id, p)| (id, p.state.x, p.state.y, p.state.radius))
            .collect();
        let mut rescued = Vec::new();
        for (&id, p) in &mut self.players {
            if p.state.death_timer < 0. || p.void_pending {
                continue;
            }
            let ally = survivors
                .iter()
                .find(|(_, x, y, r)| (p.state.x - *x).hypot(p.state.y - *y) < p.state.radius + *r)
                .map(|(id, _, _, _)| *id);
            let reversed = self
                .enemies
                .values()
                .find(|e| {
                    e.reverse_ticks > 0
                        && (p.state.x - e.state.x).hypot(p.state.y - e.state.y)
                            < p.state.radius + e.state.radius
                })
                .map(|e| e.state.id);
            if let Some(source) = ally.or(reversed) {
                p.state.death_timer = -1.;
                self.events.push(Event::Revived(id, source));
                if let Some(ally) = ally {
                    rescued.push(ally);
                }
            }
        }
        for id in rescued {
            if let Some(p) = self.players.get_mut(&id) {
                p.state.rescued_count = p.state.rescued_count.saturating_add(1);
            }
        }
        let mut collected = Vec::new();
        for (&pellet_id, pellet) in &self.pellets {
            if let Some((&id, p)) = self.players.iter_mut().find(|(_, p)| {
                p.state.death_timer < 0.
                    && (p.state.x - pellet.x).hypot(p.state.y - pellet.y)
                        < p.state.radius + pellet.radius
            }) {
                progression::grant_experience(
                    &mut p.state,
                    ((self.area.index + 3) / 3).max(1) as f32 * self.pellet_multiplier,
                );
                self.events.push(Event::Pellet(id, pellet_id));
                collected.push(pellet_id);
            }
        }
        for id in collected {
            let position = self.random_pellet_position();
            let pellet = self.pellets.get_mut(&id).unwrap();
            pellet.x = position[0];
            pellet.y = position[1];
        }
        for e in self.enemies.values_mut() {
            let harmless = e
                .reverse_ticks
                .max(e.freeze_ticks)
                .max(e.paralysis_ticks)
                .max(e.night_harmless_ticks);
            e.state.is_harmless = harmless > 0 || e.behavior.harmless();
            e.state.harmless_time = (harmless as f32 / 60.).max(if e.behavior.harmless() {
                e.behavior.switch_time().unwrap_or(0.)
            } else {
                0.
            });
            if let Some(time) = e.behavior.switch_time() {
                e.state.switch_time = time;
                e.state.switched_harmless = e.behavior.harmless();
                e.state.set(Entity::FIELD_SWITCH_TIME);
                e.state.set(Entity::FIELD_SWITCHED_HARMLESS);
            }
            e.state.reduced = e.minimize_ticks > 0;
            e.state.vengeance_frozen = e.freeze_ticks > 0;
            e.state.vengeance_time_left = e.freeze_ticks.max(e.slow_ticks) as f32 * 1000. / 60.;
            e.state.frozen_time_left = e.paralysis_ticks as f32 * 1000. / 60.;
            for effect in &mut e.state.effects {
                effect.removed = e.freeze_ticks > 0 || e.paralysis_ticks > 0;
            }
            for f in [
                Entity::FIELD_IS_HARMLESS,
                Entity::FIELD_HARMLESS_TIME,
                Entity::FIELD_REDUCED,
                Entity::FIELD_VENGEANCE_FROZEN,
                Entity::FIELD_VENGEANCE_TIME_LEFT,
                Entity::FIELD_FROZEN_TIME_LEFT,
            ] {
                e.state.set(f);
            }
        }
    }
}

/// Initial supported roster. No claim of full ability/hero parity.
pub fn supported_hero(hero: i32) -> bool {
    definitions::supported_slots(hero).is_some()
}

impl Game for Simulation {
    fn stop_input(&mut self, id: EntityId) {
        self.stop_input(id);
    }
    fn tick(&self) -> u64 {
        self.tick()
    }
    fn default_spawn(&self) -> [f32; 2] {
        self.default_spawn()
    }
    fn spawn_player(
        &mut self,
        hero: i32,
        name: &str,
        position: [f32; 2],
    ) -> Result<EntityId, String> {
        self.spawn_player(hero, name, position)
    }
    fn remove_player(&mut self, id: EntityId) {
        self.remove_player(id);
    }
    fn apply_input(&mut self, id: EntityId, command: &ClientPayload) -> Result<(), String> {
        self.apply_input(id, command)
    }
    fn snapshot(&self, viewer: EntityId) -> Frame {
        self.snapshot(viewer)
    }
    fn advance(&mut self) -> Result<(), String> {
        self.step();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        proto::{Key, MouseDown, hero_type},
        regions::Catalog,
    };
    fn empty_arena() -> (Simulation, Bounds) {
        let mut area = Area::default();
        area.width = 2000;
        area.height = 2000;
        area.set(Area::FIELD_WIDTH);
        area.set(Area::FIELD_HEIGHT);
        (
            Simulation::new(area, 42).unwrap(),
            Bounds {
                left: 0.,
                top: 0.,
                right: 2000.,
                bottom: 2000.,
            },
        )
    }
    fn key(sim: &mut Simulation, id: EntityId, kind: i32, pressed: bool) {
        let mut p = ClientPayload::default();
        let mut k = Key::default();
        k.key_type = kind;
        k.key_event = if pressed {
            key_event::KEY_DOWN
        } else {
            key_event::KEY_UP
        };
        k.set(Key::FIELD_KEY_TYPE);
        k.set(Key::FIELD_KEY_EVENT);
        p.keys.push(k);
        p.set(ClientPayload::FIELD_KEYS);
        sim.apply_input(id, &p).unwrap();
    }
    #[test]
    fn void_contact_is_affliction_and_living_ally_cancels_it() {
        let (mut s, b) = empty_arena();
        let mut z = crate::proto::Zone::default();
        z.width = 2000;
        z.height = 2000;
        z.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(z);
        s.void_returning = Some(false);
        s.spawn_enemy(
            entity_type::VOID_CRAWLER_ENEMY,
            [500., 500.],
            [0., 0.],
            15.,
            b,
        )
        .unwrap();
        let id = s
            .spawn_player(hero_type::MAGMAX, "p", [520., 500.])
            .unwrap();
        s.step();
        assert!(s.is_alive(id));
        assert_eq!(s.players[&id].void_ticks, 600);
        s.enemies.clear();
        for _ in 0..12 {
            s.step();
        }
        assert_eq!(s.players[&id].void_ticks, 588);
        s.spawn_player(hero_type::MAGMAX, "ally", [520., 500.])
            .unwrap();
        s.step();
        assert_eq!(s.players[&id].void_ticks, 0);
        assert!(s.is_alive(id));
    }

    #[test]
    fn void_drain_requires_continuous_exposure_for_150_ticks() {
        let (mut s, b) = empty_arena();
        let mut z = crate::proto::Zone::default();
        z.width = 2000;
        z.height = 2000;
        z.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(z);
        s.void_returning = Some(false);
        let source = s
            .spawn_enemy(
                entity_type::VOID_DRAIN_ENEMY,
                [500., 500.],
                [0., 0.],
                15.,
                b,
            )
            .unwrap();
        let id = s
            .spawn_player(hero_type::MAGMAX, "p", [600., 500.])
            .unwrap();
        for _ in 0..149 {
            s.step();
        }
        assert_eq!(s.players[&id].void_drain_ticks, 1);
        assert_eq!(s.players[&id].void_ticks, 0);
        s.step();
        assert_eq!(s.players[&id].void_ticks, 600);
        assert!(s.is_alive(id));
        assert_eq!(
            s.enemies[&source].state.entity_type,
            entity_type::VOID_DRAIN_ENEMY
        );
    }

    #[test]
    fn garden_projectiles_follow_source_and_retain_identity() {
        let (mut s, b) = empty_arena();
        let source = s
            .spawn_enemy(entity_type::FLOWER_ENEMY, [1000., 1000.], [1., 0.], 20., b)
            .unwrap();
        let seed = s
            .spawn_enemy(entity_type::SEEDLING_ENEMY, [500., 500.], [0., 0.], 20., b)
            .unwrap();
        let initial = s.snapshot(0).entities;
        let petal_ids: Vec<_> = initial
            .iter()
            .filter(|e| e.entity_type == entity_type::FLOWER_PROJECTILE)
            .map(|e| e.id)
            .collect();
        assert_eq!(petal_ids.len(), 5);
        let satellite = initial
            .iter()
            .find(|e| e.entity_type == entity_type::SEEDLING_PROJECTILE)
            .unwrap()
            .id;
        for _ in 0..18 {
            s.step();
        }
        let snapshot = s.snapshot(0);
        let parent = &s.enemies[&source].state;
        assert_eq!(parent.x, 1018.);
        for id in petal_ids {
            let p = snapshot.entities.iter().find(|e| e.id == id).unwrap();
            assert_eq!(p.source_entity_id, source);
            assert!(((p.x - parent.x).hypot(p.y - parent.y) - 20.).abs() < 0.001);
        }
        let p = snapshot
            .entities
            .iter()
            .find(|e| e.id == satellite)
            .unwrap();
        assert_eq!(p.source_entity_id, seed);
        assert!((p.x - 500.).abs() < 0.001);
        assert!((p.y - 530.).abs() < 0.001);
        s.enemies.remove(&source);
        s.step();
        assert_eq!(s.garden.len(), 1);
    }

    #[test]
    fn radar_requires_moving_target_and_shot_expires_at_range() {
        let (mut s, b) = empty_arena();
        let mut z = crate::proto::Zone::default();
        z.width = 2000;
        z.height = 2000;
        z.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(z);
        let source = s
            .spawn_enemy(entity_type::RADAR_ENEMY, [500., 500.], [0., 0.], 15., b)
            .unwrap();
        let id = s
            .spawn_player(hero_type::MAGMAX, "p", [600., 500.])
            .unwrap();
        for _ in 0..40 {
            s.step();
        }
        assert!(s.enemy_shots.is_empty());
        key(&mut s, id, key_type::D_KEY, true);
        s.step();
        assert_eq!(s.enemy_shots.len(), 1);
        assert_eq!(s.enemy_shots[0].state.source_entity_id, source);
        assert_eq!(s.enemy_shots[0].state.radius, 5.);
        assert_eq!(s.enemy_shots[0].velocity, [2.5, 0.]);
        s.remove_player(id);
        for _ in 0..61 {
            s.step();
        }
        assert!(s.enemy_shots.is_empty());
    }

    #[test]
    fn cactus_contact_shrinks_source_and_knocks_back_without_damage() {
        let (mut s, b) = empty_arena();
        let mut z = crate::proto::Zone::default();
        z.width = 2000;
        z.height = 2000;
        z.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(z);
        let cactus = s
            .spawn_enemy(entity_type::CACTUS_ENEMY, [500., 500.], [0., 0.], 20., b)
            .unwrap();
        let id = s
            .spawn_player(hero_type::MAGMAX, "p", [526., 500.])
            .unwrap();
        s.step();
        assert!(s.is_alive(id));
        assert!(s.enemies[&cactus].behavior.immune());
        assert_eq!(s.players[&id].knockback_ticks, 12);
        s.step();
        assert!(s.enemies[&cactus].state.radius > 5. && s.enemies[&cactus].state.radius < 6.);
        assert!(s.players[&id].state.x > 530.);
        assert_eq!(s.players[&id].knockback_ticks, 11);
        assert!(s.is_alive(id));
    }

    #[test]
    fn quicksand_uses_input_direction_and_lava_overflow_burns() {
        let (mut s, b) = empty_arena();
        let mut z = crate::proto::Zone::default();
        z.width = 2000;
        z.height = 2000;
        z.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(z);
        let id = s
            .spawn_player(hero_type::MAGMAX, "target", [500., 500.])
            .unwrap();
        s.spawn_enemy(entity_type::QUICKSAND_ENEMY, [600., 500.], [0., 0.], 15., b)
            .unwrap();
        key(&mut s, id, key_type::D_KEY, true);
        s.step();
        assert!((s.players[&id].state.x - 501.75).abs() < 0.001);
        key(&mut s, id, key_type::D_KEY, false);
        s.step();
        assert!((s.players[&id].state.x - 501.75).abs() < 0.001);

        s.enemies.clear();
        s.spawn_enemy(entity_type::LAVA_ENEMY, [600., 500.], [0., 0.], 15., b)
            .unwrap();
        let p = s.players.get_mut(&id).unwrap();
        p.state.energy = p.state.max_energy as f32;
        s.step();
        assert_eq!(s.players[&id].state.energy, 0.);
        assert!(s.players[&id].state.is_burning);
        assert_eq!(s.players[&id].lava_burn_ticks, 89);
        s.enemies.clear();
        for _ in 0..90 {
            s.step();
        }
        assert!(!s.players[&id].state.is_burning);
        assert!(s.is_alive(id));
    }

    #[test]
    fn magnetic_ghost_switches_polarity_and_speed_ghost_reduces_stat() {
        let (mut s, b) = empty_arena();
        let mut z = crate::proto::Zone::default();
        z.width = 2000;
        z.height = 2000;
        z.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(z);
        let id = s
            .spawn_player(hero_type::MAGMAX, "p", [500., 500.])
            .unwrap();
        s.players.get_mut(&id).unwrap().state.speed = 180.;
        s.spawn_enemy(
            entity_type::POSITIVE_MAGNETIC_GHOST_ENEMY,
            [500., 500.],
            [0., 0.],
            15.,
            b,
        )
        .unwrap();
        s.spawn_enemy(
            entity_type::SPEED_GHOST_ENEMY,
            [500., 500.],
            [0., 0.],
            15.,
            b,
        )
        .unwrap();
        s.step();
        assert!(s.is_alive(id));
        assert_eq!(s.players[&id].magnetic_polarity, -1.);
        assert_eq!(s.players[&id].state.speed, 176.25);
    }
    #[test]
    fn authored_wall_is_replicated_and_reflects_enemy() {
        let (mut s, b) = empty_arena();
        let mut definition = crate::regions::AreaDefinition {
            rect: [0., 0., 2000., 2000.],
            origin: [0., 0.],
            zones: vec![],
            name: None,
            boss: false,
            properties: serde_json::Value::Null,
            assets: vec![],
        };
        let asset = serde_json::json!({"rect":[500,100,40,1000],"components":{"WallAsset":{"texture_name":"Ice"}}});
        let id = s.id().unwrap();
        let (wall, rect) = crate::arena_assets::decode(&definition, &asset, id).unwrap();
        s.static_entities.push(wall);
        s.walls.extend(rect);
        let enemy = s
            .spawn_enemy(entity_type::NORMAL_ENEMY, [480., 500.], [10., 0.], 15., b)
            .unwrap();
        s.step();
        assert_eq!(s.enemies[&enemy].motion.x, 485.);
        assert_eq!(s.enemies[&enemy].motion.vx, -10.);
        assert!(
            s.snapshot(0)
                .entities
                .iter()
                .any(|e| e.entity_type == entity_type::WALL && e.width == 40.)
        );
        definition.origin = [3000., 0.];
        let (_, rect) = crate::arena_assets::decode(
            &definition,
            &serde_json::json!({"type":"wall","x":50,"y":0,"width":32,"height":32}),
            id,
        )
        .unwrap();
        assert_eq!(rect.unwrap().x, 3050.);
    }
    #[test]
    fn gravity_and_repelling_move_players_in_opposite_directions() {
        for (kind, sign) in [
            (entity_type::GRAVITY_ENEMY, -1.),
            (entity_type::REPELLING_ENEMY, 1.),
        ] {
            let (mut s, b) = empty_arena();
            let mut z = crate::proto::Zone::default();
            z.width = 2000;
            z.height = 2000;
            z.r#type = zone_type::ACTIVE_ZONE;
            s.area.zones.push(z);
            let id = s
                .spawn_player(hero_type::MAGMAX, "target", [600., 500.])
                .unwrap();
            s.spawn_enemy(kind, [500., 500.], [0., 0.], 15., b).unwrap();
            s.step();
            assert!((s.player(id).unwrap().x - 600. - sign * 1.5).abs() < 0.001);
        }
    }
    #[test]
    fn hostile_projectile_uses_real_contact_and_expires() {
        let (mut s, b) = empty_arena();
        let id = s
            .spawn_player(hero_type::MAGMAX, "target", [600., 500.])
            .unwrap();
        let mut state = base_entity(700, entity_type::ICE_SNIPER_PROJECTILE, 550., 500., 10.);
        state.set(Entity::FIELD_SOURCE_ENTITY_ID);
        s.enemy_shots.push(EnemyShot {
            state,
            velocity: [8., 0.],
            bounds: b,
            life: 60,
            initial_radius: 10.,
        });
        for _ in 0..4 {
            s.step();
        }
        assert!(s.player(id).unwrap().is_iced);
        assert!(s.is_alive(id));
        assert!(s.enemy_shots.is_empty());
        for _ in 0..62 {
            s.step();
        }
        assert!(!s.player(id).unwrap().is_iced);
    }
    #[test]
    fn sniper_creates_projectile_from_its_own_position() {
        let (mut s, b) = empty_arena();
        let mut zone = crate::proto::Zone::default();
        zone.width = 2000;
        zone.height = 2000;
        zone.r#type = zone_type::ACTIVE_ZONE;
        s.area.zones.push(zone);
        s.spawn_player(hero_type::MAGMAX, "target", [900., 500.])
            .unwrap();
        let enemy = s
            .spawn_enemy(entity_type::SNIPER_ENEMY, [500., 500.], [0., 0.], 15., b)
            .unwrap();
        for _ in 0..180 {
            s.step();
        }
        assert_eq!(s.enemy_shots.len(), 1);
        let shot = &s.enemy_shots[0];
        assert_eq!(shot.state.source_entity_id, enemy);
        assert_eq!(shot.state.entity_type, entity_type::SNIPER_PROJECTILE);
        assert!(shot.state.x > 500.);
    }
    #[test]
    fn rime_toggle_freezes_nearby_enemy_without_freezing_owner() {
        let (mut s, b) = empty_arena();
        let id = s
            .spawn_player(hero_type::RIME, "rime", [500., 500.])
            .unwrap();
        s.set_ability_level(id, 1, 1).unwrap();
        let enemy = s
            .spawn_enemy(entity_type::NORMAL_ENEMY, [590., 500.], [0.5, 0.], 10., b)
            .unwrap();
        key(&mut s, id, key_type::ABILITY_TWO_KEY, true);
        s.step();
        assert!(s.players[&id].paralysis);
        key(&mut s, id, key_type::ABILITY_TWO_KEY, false);
        s.step();
        key(&mut s, id, key_type::ABILITY_TWO_KEY, true);
        s.step();
        assert!(!s.players[&id].paralysis);
        assert!(s.enemies[&enemy].paralysis_ticks > 0);
        assert!(s.enemies[&enemy].state.is_harmless);
        let x = s.enemies[&enemy].state.x;
        s.step();
        assert_eq!(s.enemies[&enemy].state.x, x);
        assert!(s.is_alive(id));
    }
    #[test]
    fn harden_protects_until_disabled_and_corrosive_bypasses_it() {
        let (mut s, b) = empty_arena();
        let id = s
            .spawn_player(hero_type::MAGMAX, "magmax", [500., 500.])
            .unwrap();
        s.set_ability_level(id, 1, 1).unwrap();
        key(&mut s, id, key_type::ABILITY_TWO_KEY, true);
        s.step();
        assert!(s.players[&id].harden);
        s.spawn_enemy(entity_type::NORMAL_ENEMY, [500., 500.], [0., 0.], 10., b)
            .unwrap();
        s.step();
        assert!(s.is_alive(id));
        s.spawn_enemy(entity_type::CORROSIVE_ENEMY, [500., 500.], [0., 0.], 10., b)
            .unwrap();
        s.step();
        assert!(!s.is_alive(id));
    }
    #[test]
    fn deterministic_multi_player_and_world_view() {
        let catalog = Catalog::load().unwrap();
        let region = catalog.region("Central Core").unwrap();
        let mut a = Simulation::from_region(region, 0, 42).unwrap();
        let mut b = Simulation::from_region(region, 0, 42).unwrap();
        let run = |s: &mut Simulation| {
            let spawn = s.default_spawn();
            let id = s.spawn_player(hero_type::SHADE, "shade", spawn).unwrap();
            s.set_ability_level(id, 1, 1).unwrap();
            let other = s.spawn_player(hero_type::MORFE, "morfe", spawn).unwrap();
            let mut input = ClientPayload::default();
            input.sequence = 1;
            input.set(ClientPayload::FIELD_SEQUENCE);
            let mut mouse = MouseDown::default();
            mouse.updated = true;
            mouse.x = 150;
            mouse.set(MouseDown::FIELD_UPDATED);
            mouse.set(MouseDown::FIELD_X);
            input.mouse_down = Some(Box::new(mouse));
            input.set(ClientPayload::FIELD_MOUSE_DOWN);
            let mut k = Key::default();
            k.key_type = key_type::ABILITY_TWO_KEY;
            k.key_event = key_event::KEY_DOWN;
            k.set(Key::FIELD_KEY_TYPE);
            k.set(Key::FIELD_KEY_EVENT);
            input.keys.push(k);
            input.set(ClientPayload::FIELD_KEYS);
            s.apply_input(id, &input).unwrap();
            s.step();
            assert!(
                s.events()
                    .contains(&Event::Cast(id, ability_type::VENGEANCE))
            );
            assert!(
                s.snapshot(id)
                    .entities
                    .iter()
                    .any(|e| e.entity_type == entity_type::VENGEANCE_PROJECTILE)
            );
            for _ in 0..90 {
                s.step();
            }
            assert_eq!(s.view(id).own().unwrap().state.id, id);
            assert_eq!(s.view(other).own().unwrap().state.id, other);
            s.snapshot(id)
        };
        assert_eq!(run(&mut a), run(&mut b));
    }
}
