//! Reference-derived enemy behavior at a fixed 60 Hz. These are local simulation
//! rules, not measured proof of parity with the current official server.
use crate::{
    enemy_motion::SimEntity,
    proto::{effect_type, entity_type as e},
};

// Local identity for the authored Fake Pumpkin prefab, which uses the legacy pumpkin wire type.
pub const LOCAL_FAKE_PUMPKIN: i32 = 10005;
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub position: [f32; 2],
    pub detectable: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Behavior {
    pub kind: i32,
    pub base_speed: f32,
    pub base_radius: f32,
    pub angle: f32,
    age: u32,
    sizing: f32,
    growing: bool,
    pause: u32,
    turn: f32,
    turn_sign: f32,
    phase_speed: f32,
    switch_disabled: bool,
    phase: u32,
    aura_radius: Option<f32>,
    grass_idle: bool,
    grass_timer: u32,
    grass_powered: bool,
    grass_power_timer: u32,
    frost: Option<crate::frost_giant::Emitter>,
    charging: bool,
    ramp_speed: f32,

    shot_interval: f32,
    shot_remaining: f32,
    trail_distance: f32,
    brightness: f32,
    brightness_delta: f32,
    switch_interval: u32,
    switch_remaining: u32,
    quicksand_strength: f32,
    reverse_homing: bool,
    homing_home: f32,
    pub(crate) growth_multiplier: f32,
    pub(crate) orbit_angle: f32,
    orbit_direction: f32,
    radar_ready: bool,
    void_home_range: f32,
    void_turn: f32,
    void_home: f32,
    void_preparing_ms: f32,
    void_lurching_ms: f32,
    burst_left: u8,
    burst_delay: u8,
    jitter_rng: u32,
    drip_phase: u8,
    drip_remaining: u32,
    drip_duration: u32,
    mutating_idle: bool,
    mutating_ms: f32,
    pub(crate) ignore_invulnerability: bool,
    special_phase: u32,
    special_timer: f32,
    special_duration: u32,
    thunder_center: [f32; 2],
}
pub fn kind(name: &str) -> Option<i32> {
    Some(match name {
        "thunderbolt" => e::THUNDERBOLT_ENEMY,
        "static" => e::STATIC_ENEMY,
        "electrical" => e::ELECTRICAL_ENEMY,
        "network_error" => e::NETWORK_ERROR_ENEMY,
        "aibot" => e::AIBOT_ENEMY,
        "wabot" => e::WABOT_ENEMY,
        "eabot" => e::EABOT_ENEMY,
        "fibot" => e::FIBOT_ENEMY,
        "cybot" => e::CYBOT_ENEMY,
        "icbot" => e::ICBOT_ENEMY,
        "elbot" => e::ELBOT_ENEMY,
        "plbot" => e::PLBOT_ENEMY,
        "mebot" => e::MEBOT_ENEMY,
        "libot" => e::LIBOT_ENEMY,
        "dabot" => e::DABOT_ENEMY,
        "ring_sniper" => e::RING_SNIPER_ENEMY,

        "penny" => e::PENNY_ENEMY,
        "penny_switch" => e::PENNY_SWITCH_ENEMY,
        "confectioner" => e::CONFECTIONER_ENEMY,
        "confectioner_switch" => e::CONFECTIONER_SWITCH_ENEMY,
        "slasher" => e::SLASHER_ENEMY,
        "lotus_flower" => e::LOTUS_FLOWER_ENEMY,
        "stalactite" => e::STALACTITE_ENEMY,
        "sparking" => e::SPARKING_ENEMY,
        "enforcing" => e::ENFORCING_ENEMY,
        "summoner" => e::SUMMONER_ENEMY,
        "cycling" => e::CYCLING_ENEMY,

        "dripping" => e::DRIPPING_ENEMY,
        "fake_pumpkin" => LOCAL_FAKE_PUMPKIN,
        "infectious" => e::INFECTIOUS_ENEMY,
        "mutating" => e::MUTATING_ENEMY,
        "crystal_wall" => e::CRYSTAL_WALL_ENEMY,
        "crystal_giant" => e::CRYSTAL_GIANT_ENEMY,
        "crystal_ghost" => e::CRYSTAL_GHOST_ENEMY,
        "lead_sniper" => e::LEAD_SNIPER_ENEMY,
        "force_sniper_a" => e::FORCE_SNIPER_A_ENEMY,
        "force_sniper_b" => e::FORCE_SNIPER_B_ENEMY,
        "ninja_star_sniper" => e::NINJA_STAR_SNIPER_ENEMY,
        "prediction_sniper" => e::PREDICTION_SNIPER_ENEMY,
        "trisniper" => e::TRISNIPER_ENEMY,
        "multisniper" => e::MULTISNIPER_ENEMY,
        "wind_sniper" => e::WIND_SNIPER_ENEMY,
        "wind_ghost" => e::WIND_GHOST_ENEMY,
        "blocking" => e::BLOCKING_ENEMY,
        "star" => e::STAR_ENEMY,
        "sandrock" => e::SANDROCK_ENEMY,
        "mist" => e::MIST_ENEMY,
        "phantom" => e::PHANTOM_ENEMY,
        "glowy" => e::GLOWY_ENEMY,
        "firefly" => e::FIREFLY_ENEMY,
        "quicksand" => e::QUICKSAND_ENEMY,
        "lava" => e::LAVA_ENEMY,
        "wavy_switch" => e::WAVY_SWITCH_ENEMY,
        "spiral_switch" => e::SPIRAL_SWITCH_ENEMY,
        "homing_switch" => e::HOMING_SWITCH_ENEMY,
        "oscillating_switch" => e::OSCILLATING_SWITCH_ENEMY,
        "zigzag_switch" => e::ZIGZAG_SWITCH_ENEMY,
        "zoning_switch" => e::ZONING_SWITCH_ENEMY,
        "void_crawler" => e::VOID_CRAWLER_ENEMY,
        "void_drain" => e::VOID_DRAIN_ENEMY,
        "void_swarm" => e::VOID_SWARM_ENEMY,
        "void_sniper" => e::VOID_SNIPER_ENEMY,
        "cactus" => e::CACTUS_ENEMY,
        "flower" => e::FLOWER_ENEMY,
        "seedling" => e::SEEDLING_ENEMY,
        "radar" => e::RADAR_ENEMY,
        "gravity_ghost" => e::GRAVITY_GHOST_ENEMY,
        "repelling_ghost" => e::REPELLING_GHOST_ENEMY,
        "ice_ghost" => e::ICE_GHOST_ENEMY,
        "disabling_ghost" => e::DISABLING_GHOST_ENEMY,
        "speed_ghost" => e::SPEED_GHOST_ENEMY,
        "regen_ghost" => e::REGEN_GHOST_ENEMY,
        "negative_magnetic_ghost" => e::NEGATIVE_MAGNETIC_GHOST_ENEMY,
        "positive_magnetic_ghost" => e::POSITIVE_MAGNETIC_GHOST_ENEMY,
        "negative_magnetic_sniper" => e::NEGATIVE_MAGNETIC_SNIPER_ENEMY,
        "positive_magnetic_sniper" => e::POSITIVE_MAGNETIC_SNIPER_ENEMY,
        "reducing" => e::REDUCING_ENEMY,
        "fire_trail" => e::FIRE_TRAIL_ENEMY,
        "frost_giant" => e::FROST_GIANT_ENEMY,
        "charging" => e::CHARGING_ENEMY,
        "withering" => e::WITHERING_ENEMY,
        "magnetic_reduction" => e::MAGNETIC_REDUCTION_ENEMY,
        "magnetic_nullification" => e::MAGNETIC_NULLIFICATION_ENEMY,
        "normal" => e::NORMAL_ENEMY,
        "grass" => e::GRASS_ENEMY,
        "growing" => e::GROWING_ENEMY,
        "blind" => e::BLIND_ENEMY,
        "enlarging" => e::ENLARGING_ENEMY,
        "slippery" => e::SLIPPERY_ENEMY,
        "tree" => e::TREE_ENEMY,
        "barrier" => e::BARRIER_ENEMY,
        "experience_drain" => e::EXPERIENCE_DRAIN_ENEMY,
        "poison_ghost" => e::POISON_GHOST_ENEMY,
        "crumbling" => e::CRUMBLING_ENEMY,

        "gravity" => e::GRAVITY_ENEMY,
        "repelling" => e::REPELLING_ENEMY,
        "wall" => e::WALL_ENEMY,
        "slowing" => e::SLOWING_ENEMY,
        "draining" => e::DRAINING_ENEMY,
        "homing" => e::HOMING_ENEMY,
        "dasher" => e::DASHER_ENEMY,
        "immune" => e::IMMUNE_ENEMY,
        "freezing" => e::FREEZING_ENEMY,
        "toxic" => e::TOXIC_ENEMY,
        "sizing" => e::SIZING_ENEMY,
        "turning" => e::TURNING_ENEMY,
        "icicle" => e::ICICLE_ENEMY,
        "spiral" => e::SPIRAL_ENEMY,
        "wavy" => e::WAVY_ENEMY,
        "zigzag" => e::ZIGZAG_ENEMY,
        "zoning" => e::ZONING_ENEMY,
        "oscillating" => e::OSCILLATING_ENEMY,
        "liquid" => e::LIQUID_ENEMY,
        "teleporting" => e::TELEPORTING_ENEMY,
        "switch" => e::SWITCH_ENEMY,
        "snowman" => e::SNOWMAN_ENEMY,
        "sand" => e::SAND_ENEMY,
        "pumpkin" => e::PUMPKIN_ENEMY,
        "lunging" => e::LUNGING_ENEMY,
        "corrosive" => e::CORROSIVE_ENEMY,
        "disabling" => e::DISABLING_ENEMY,
        "sniper" => e::SNIPER_ENEMY,
        "ice_sniper" => e::ICE_SNIPER_ENEMY,
        "poison_sniper" => e::POISON_SNIPER_ENEMY,
        "speed_sniper" => e::SPEED_SNIPER_ENEMY,
        "regen_sniper" => e::REGEN_SNIPER_ENEMY,
        "corrosive_sniper" => e::CORROSIVE_SNIPER_ENEMY,
        "radiating_bullets" => e::RADIATING_BULLETS_ENEMY,
        _ => return None,
    })
}
impl Behavior {
    pub fn new(kind: i32, motion: SimEntity) -> Option<Self> {
        if !matches!(
            kind,
            e::NORMAL_ENEMY
                | e::THUNDERBOLT_ENEMY
                | e::STATIC_ENEMY
                | e::ELECTRICAL_ENEMY
                | e::NETWORK_ERROR_ENEMY
                | e::AIBOT_ENEMY
                | e::WABOT_ENEMY
                | e::EABOT_ENEMY
                | e::FIBOT_ENEMY
                | e::CYBOT_ENEMY
                | e::ICBOT_ENEMY
                | e::ELBOT_ENEMY
                | e::PLBOT_ENEMY
                | e::MEBOT_ENEMY
                | e::LIBOT_ENEMY
                | e::DABOT_ENEMY
                | e::RING_SNIPER_ENEMY
                | e::CYBOT_RING_PROJECTILE
                | e::PENNY_ENEMY
                | e::PENNY_SWITCH_ENEMY
                | e::CONFECTIONER_ENEMY
                | e::CONFECTIONER_SWITCH_ENEMY
                | e::SLASHER_ENEMY
                | e::LOTUS_FLOWER_ENEMY
                | e::STALACTITE_ENEMY
                | e::SPARKING_ENEMY
                | e::ENFORCING_ENEMY
                | e::SUMMONER_ENEMY
                | e::CYCLING_ENEMY
                | e::BLOCKING_ENEMY
                | e::WIND_GHOST_ENEMY
                | e::WIND_SNIPER_ENEMY
                | e::MULTISNIPER_ENEMY
                | e::TRISNIPER_ENEMY
                | e::PREDICTION_SNIPER_ENEMY
                | e::NINJA_STAR_SNIPER_ENEMY
                | e::FORCE_SNIPER_B_ENEMY
                | e::FORCE_SNIPER_A_ENEMY
                | e::LEAD_SNIPER_ENEMY
                | e::CRYSTAL_GHOST_ENEMY
                | e::CRYSTAL_GIANT_ENEMY
                | e::CRYSTAL_WALL_ENEMY
                | e::MUTATING_ENEMY
                | e::INFECTIOUS_ENEMY
                | LOCAL_FAKE_PUMPKIN
                | e::DRIPPING_ENEMY
                | e::VOID_SNIPER_ENEMY
                | e::VOID_SWARM_ENEMY
                | e::VOID_DRAIN_ENEMY
                | e::VOID_CRAWLER_ENEMY
                | e::CACTUS_ENEMY
                | e::RADAR_ENEMY
                | e::SEEDLING_ENEMY
                | e::FLOWER_ENEMY
                | e::STAR_ENEMY
                | e::SANDROCK_ENEMY
                | e::MIST_ENEMY
                | e::PHANTOM_ENEMY
                | e::GLOWY_ENEMY
                | e::FIREFLY_ENEMY
                | e::QUICKSAND_ENEMY
                | e::LAVA_ENEMY
                | e::WAVY_SWITCH_ENEMY
                | e::SPIRAL_SWITCH_ENEMY
                | e::HOMING_SWITCH_ENEMY
                | e::OSCILLATING_SWITCH_ENEMY
                | e::ZIGZAG_SWITCH_ENEMY
                | e::ZONING_SWITCH_ENEMY
                | e::GRAVITY_GHOST_ENEMY
                | e::REPELLING_GHOST_ENEMY
                | e::ICE_GHOST_ENEMY
                | e::DISABLING_GHOST_ENEMY
                | e::SPEED_GHOST_ENEMY
                | e::REGEN_GHOST_ENEMY
                | e::POSITIVE_MAGNETIC_GHOST_ENEMY
                | e::NEGATIVE_MAGNETIC_GHOST_ENEMY
                | e::POSITIVE_MAGNETIC_SNIPER_ENEMY
                | e::NEGATIVE_MAGNETIC_SNIPER_ENEMY
                | e::REDUCING_ENEMY
                | e::FIRE_TRAIL_ENEMY
                | e::FROST_GIANT_ENEMY
                | e::CHARGING_ENEMY
                | e::WITHERING_ENEMY
                | e::MAGNETIC_REDUCTION_ENEMY
                | e::MAGNETIC_NULLIFICATION_ENEMY
                | e::GRASS_ENEMY
                | e::GROWING_ENEMY
                | e::BLIND_ENEMY
                | e::ENLARGING_ENEMY
                | e::SLIPPERY_ENEMY
                | e::TREE_ENEMY
                | e::BARRIER_ENEMY
                | e::EXPERIENCE_DRAIN_ENEMY
                | e::POISON_GHOST_ENEMY
                | e::CRUMBLING_ENEMY
                | e::GRAVITY_ENEMY
                | e::REPELLING_ENEMY
                | e::WALL_ENEMY
                | e::SLOWING_ENEMY
                | e::DRAINING_ENEMY
                | e::HOMING_ENEMY
                | e::DASHER_ENEMY
                | e::IMMUNE_ENEMY
                | e::FREEZING_ENEMY
                | e::TOXIC_ENEMY
                | e::SIZING_ENEMY
                | e::TURNING_ENEMY
                | e::ICICLE_ENEMY
                | e::SPIRAL_ENEMY
                | e::WAVY_ENEMY
                | e::ZIGZAG_ENEMY
                | e::ZONING_ENEMY
                | e::OSCILLATING_ENEMY
                | e::LIQUID_ENEMY
                | e::TELEPORTING_ENEMY
                | e::SWITCH_ENEMY
                | e::SNOWMAN_ENEMY
                | e::SAND_ENEMY
                | e::PUMPKIN_ENEMY
                | e::LUNGING_ENEMY
                | e::CORROSIVE_ENEMY
                | e::DISABLING_ENEMY
                | e::SNIPER_ENEMY
                | e::ICE_SNIPER_ENEMY
                | e::POISON_SNIPER_ENEMY
                | e::SPEED_SNIPER_ENEMY
                | e::REGEN_SNIPER_ENEMY
                | e::CORROSIVE_SNIPER_ENEMY
                | e::RADIATING_BULLETS_ENEMY
        ) {
            return None;
        }
        let base_speed = motion.vx.hypot(motion.vy);
        Some(Self {
            kind,
            base_speed,
            base_radius: motion.radius,
            angle: motion.vy.atan2(motion.vx),
            age: 0,
            sizing: if kind == e::GROWING_ENEMY {
                2. / 3.
            } else {
                1.
            },
            growing: matches!(kind, e::SIZING_ENEMY | e::GROWING_ENEMY),
            pause: 0,
            turn: if kind == e::TURNING_ENEMY {
                base_speed * 2. / 150.
            } else {
                0.15
            },
            turn_sign: 1.,
            phase_speed: base_speed,
            switch_disabled: false,
            phase: 0,
            aura_radius: None,
            grass_idle: true,
            grass_timer: 0,
            grass_powered: false,
            grass_power_timer: 240,
            frost: None,
            charging: false,
            ramp_speed: base_speed,

            shot_interval: 3000.,
            shot_remaining: if kind == e::RADAR_ENEMY { 250. } else { 3000. },
            trail_distance: 0.,
            brightness: 1.,
            brightness_delta: 1.8 / 60.,
            switch_interval: 180,
            switch_remaining: 180,
            quicksand_strength: 105.,
            reverse_homing: false,
            homing_home: motion.vy.atan2(motion.vx),
            growth_multiplier: 1.,
            orbit_angle: motion.vy.atan2(motion.vx),
            orbit_direction: 1.,
            radar_ready: false,
            void_home_range: 200.,
            void_turn: 1.5 / 60.,
            void_home: motion.vy.atan2(motion.vx),
            void_preparing_ms: 0.,
            void_lurching_ms: 0.,
            burst_left: 0,
            burst_delay: 0,
            jitter_rng: 1,
            drip_phase: 0,
            drip_remaining: 1,
            drip_duration: 60,
            mutating_idle: true,
            mutating_ms: 650.,
            ignore_invulnerability: false,
            special_phase: 0,
            special_timer: 0.,
            special_duration: 90,
            thunder_center: [motion.x, motion.y],
        })
    }
    pub fn aura(self) -> Option<(i32, f32)> {
        let (kind, radius) = match self.kind {
            e::BLOCKING_ENEMY => (effect_type::ENEMY_BLOCKING_EFFECT, 150.),
            e::VOID_DRAIN_ENEMY => (effect_type::ENEMY_VOID_DRAIN_EFFECT, 150.),
            e::RADAR_ENEMY => (effect_type::ENEMY_RADAR_EFFECT, 150.),
            e::QUICKSAND_ENEMY => (effect_type::ENEMY_QUICKSAND_EFFECT, 150.),
            e::LAVA_ENEMY => (effect_type::ENEMY_LAVA_EFFECT, 150.),
            e::REDUCING_ENEMY => (effect_type::ENEMY_REDUCING_EFFECT, 140.),
            e::WITHERING_ENEMY => (effect_type::ENEMY_WITHERING_EFFECT, 100.),
            e::MAGNETIC_REDUCTION_ENEMY => (effect_type::ENEMY_MAGNETIC_REDUCTION_EFFECT, 125.),
            e::MAGNETIC_NULLIFICATION_ENEMY => {
                (effect_type::ENEMY_MAGNETIC_NULLIFICATION_EFFECT, 125.)
            }
            e::SLOWING_ENEMY => (effect_type::ENEMY_SLOWING_EFFECT, 150.),
            e::ENLARGING_ENEMY => (effect_type::ENEMY_ENLARGING_EFFECT, 150.),
            e::SLIPPERY_ENEMY => (effect_type::ENEMY_SLIPPERY_EFFECT, 165.),
            e::BARRIER_ENEMY => (effect_type::ENEMY_BARRIER_EFFECT, 100.),
            e::EXPERIENCE_DRAIN_ENEMY => (effect_type::ENEMY_EXPERIENCE_DRAIN_EFFECT, 150.),
            e::GRAVITY_ENEMY => (effect_type::ENEMY_GRAVITY_EFFECT, 150.),
            e::REPELLING_ENEMY => (effect_type::ENEMY_REPELLING_EFFECT, 150.),
            e::DRAINING_ENEMY => (effect_type::ENEMY_DRAINING_EFFECT, 150.),
            e::FREEZING_ENEMY => (effect_type::ENEMY_FREEZING_EFFECT, 100.),
            e::TOXIC_ENEMY => (effect_type::ENEMY_TOXIC_EFFECT, 150.),
            e::DISABLING_ENEMY => (effect_type::ENEMY_DISABLING_EFFECT, 150.),
            _ => return None,
        };
        Some((kind, self.aura_radius.unwrap_or(radius)))
    }
    pub fn configure_authored(
        &mut self,
        spawn: &serde_json::Value,
        random: f32,
    ) -> Result<(), String> {
        if self.kind == e::FROST_GIANT_ENEMY {
            self.frost = Some(crate::frost_giant::Emitter::new(spawn, self.angle)?);
        }
        if matches!(
            self.kind,
            e::NEGATIVE_MAGNETIC_SNIPER_ENEMY | e::POSITIVE_MAGNETIC_SNIPER_ENEMY
        ) {
            self.shot_interval = spawn["release_interval"].as_f64().unwrap_or(3000.) as f32;
            self.shot_remaining = spawn["release_time"]
                .as_f64()
                .map(|v| v as f32)
                .unwrap_or((random * self.shot_interval).floor() + 1.);
            if self.shot_interval <= 0. || self.shot_remaining <= 0. {
                return Err("invalid sniper interval".into());
            }
        }
        if self.kind == e::QUICKSAND_ENEMY {
            self.quicksand_strength = spawn["quicksand_strength"].as_f64().unwrap_or(105.) as f32;
            if !self.quicksand_strength.is_finite() || self.quicksand_strength < 0. {
                return Err("invalid quicksand strength".into());
            }
        }
        if self.kind == e::FIREFLY_ENEMY {
            let start = -0.5 + random * 2.;
            self.brightness = start - start.rem_euclid(self.brightness_delta);
        }
        if self.is_switch() && spawn["authored"].as_bool() == Some(true) {
            let interval = spawn["switch_interval"].as_f64().unwrap_or(3000.);
            if !interval.is_finite() || interval <= 0. {
                return Err("invalid switch interval".into());
            }
            self.switch_interval = (interval * 0.06).ceil().max(1.) as u32;
            self.switch_remaining = if spawn["randomize_state"].as_bool() == Some(false) {
                (spawn["switch_time"].as_f64().unwrap_or(0.) * 0.06)
                    .ceil()
                    .max(0.) as u32
            } else if random < 0.5 {
                0
            } else {
                self.switch_interval
            };
            self.switch_disabled = false;
            self.reverse_homing = spawn["reverse"].as_bool().unwrap_or(false);
        }
        if self.kind == e::FLOWER_ENEMY {
            self.growth_multiplier = spawn["growth_multiplier"]
                .as_f64()
                .filter(|v| v.is_finite() && *v > 0.)
                .unwrap_or(1.) as f32;
        }
        if self.kind == e::SEEDLING_ENEMY {
            self.orbit_angle = (random * 360.).round().to_radians();
            self.orbit_direction = if random < 0.5 { -1. } else { 1. };
        }
        if self.kind == e::VOID_CRAWLER_ENEMY {
            self.void_home_range = spawn["home_range"].as_f64().unwrap_or(200.) as f32;
            self.void_turn = spawn["increment"].as_f64().unwrap_or(1.5) as f32 / 60.;
        }
        if matches!(self.kind, e::VOID_SNIPER_ENEMY | e::VOID_SWARM_ENEMY) {
            self.shot_interval = spawn["release_interval"]
                .as_f64()
                .or_else(|| spawn["recharge"].as_f64())
                .unwrap_or(if self.kind == e::VOID_SWARM_ENEMY {
                    4500.
                } else {
                    3000.
                }) as f32;
            self.shot_remaining = spawn["release_time"]
                .as_f64()
                .map(|v| v as f32)
                .unwrap_or((random * self.shot_interval).floor() + 1.);
            if self.shot_interval <= 0. || self.shot_remaining <= 0. {
                return Err("invalid void projectile interval".into());
            }
            self.jitter_rng = (random * u32::MAX as f32) as u32 | 1;
        }
        if self.kind == e::DRIPPING_ENEMY {
            self.jitter_rng = (random * u32::MAX as f32) as u32 | 1;
            self.drip_remaining = (random * 180.).ceil() as u32;
        }
        match self.kind {
            e::THUNDERBOLT_ENEMY => {
                self.special_timer = 3000.;
                self.jitter_rng = (random * u32::MAX as f32) as u32 | 1;
            }
            e::CONFECTIONER_ENEMY | e::CONFECTIONER_SWITCH_ENEMY => {
                self.shot_remaining = 1. + random * 2999.
            }
            e::SLASHER_ENEMY => {
                self.shot_interval = spawn["recharge"].as_f64().unwrap_or(3000.) as f32;
                self.void_home_range = spawn["slash_radius"].as_f64().unwrap_or(200.) as f32;
                self.special_timer = 1500.;
            }
            e::STALACTITE_ENEMY => {
                self.special_duration =
                    (spawn["projectile_duration"].as_f64().unwrap_or(1500.) * 0.06).ceil() as u32;
                self.jitter_rng = (random * u32::MAX as f32) as u32 | 1;
            }
            e::ENFORCING_ENEMY => {
                self.shot_interval = spawn["release_interval"].as_f64().unwrap_or(1500.) as f32;
                self.shot_remaining = spawn["release_time"].as_f64().unwrap_or(0.) as f32;
                self.orbit_angle = 0.;
            }
            e::SPARKING_ENEMY => self.shot_remaining = 0.,
            _ => {}
        }
        self.ignore_invulnerability = spawn["ignore_invulnerability"].as_bool().unwrap_or(false);
        Ok(())
    }
    pub fn set_aura_radius(&mut self, radius: f32) {
        if radius.is_finite() && radius >= 0. {
            self.aura_radius = Some(radius);
        }
    }
    pub fn configure_spawn(&mut self, index: u64, count: u64, turn_speed: Option<f32>) {
        self.switch_disabled = index >= count / 2;
        self.turn_sign = if index % 2 == 0 { 1. } else { -1. };
        if self.kind == e::SIZING_ENEMY {
            self.growing = true;
        }
        if self.kind == e::TURNING_ENEMY {
            self.turn = turn_speed.unwrap_or(self.base_speed * 2. / 150.);
        }
        if self.motion_kind() == e::WAVY_ENEMY {
            self.angle = 0.;
        }
        if matches!(self.motion_kind(), e::ZONING_ENEMY | e::ZIGZAG_ENEMY) {
            self.angle =
                (self.angle / (std::f32::consts::FRAC_PI_2)).round() * std::f32::consts::FRAC_PI_2;
        }
    }
    pub fn configure_grass(&mut self, powered: bool) {
        self.grass_powered = powered;
    }
    pub fn touch_grass(&mut self) {
        if self.kind == e::GRASS_ENEMY && self.grass_idle && self.grass_timer == 0 {
            self.grass_timer = 60;
        }
    }
    pub fn grass_resets_on_hit(&self) -> bool {
        self.kind == e::GRASS_ENEMY && !self.grass_idle && !self.grass_powered
    }
    pub fn reset_grass(&mut self) {
        if self.kind == e::GRASS_ENEMY {
            self.grass_idle = true;
            self.grass_timer = 0;
        }
    }
    // Grass contact warm-up and powered cycle from enemy_grass_state.lua.
    pub fn advance_grass(&mut self) {
        if self.kind != e::GRASS_ENEMY {
            return;
        }
        if self.grass_timer > 0 {
            self.grass_timer -= 1;
            if self.grass_idle && self.grass_timer == 0 {
                self.grass_idle = false;
            }
        }
        if !self.grass_idle && self.grass_powered {
            self.grass_power_timer = self.grass_power_timer.saturating_sub(1);
            if self.grass_power_timer == 0 {
                self.grass_power_timer = 240;
                self.grass_idle = true;
            }
        }
    }
    fn ghost(&self) -> bool {
        matches!(
            self.kind,
            e::WIND_GHOST_ENEMY
                | e::POISON_GHOST_ENEMY
                | e::GRAVITY_GHOST_ENEMY
                | e::REPELLING_GHOST_ENEMY
                | e::ICE_GHOST_ENEMY
                | e::DISABLING_GHOST_ENEMY
                | e::SPEED_GHOST_ENEMY
                | e::REGEN_GHOST_ENEMY
                | e::POSITIVE_MAGNETIC_GHOST_ENEMY
                | e::NEGATIVE_MAGNETIC_GHOST_ENEMY
        )
    }
    pub(crate) fn compress_cactus(&mut self) {
        if self.kind == e::CACTUS_ENEMY {
            self.sizing = 0.25;
        }
    }
    pub fn quicksand_strength(&self) -> f32 {
        self.quicksand_strength
    }
    pub fn is_switch(&self) -> bool {
        matches!(
            self.kind,
            e::SWITCH_ENEMY
                | e::PENNY_SWITCH_ENEMY
                | e::CONFECTIONER_SWITCH_ENEMY
                | e::WAVY_SWITCH_ENEMY
                | e::SPIRAL_SWITCH_ENEMY
                | e::HOMING_SWITCH_ENEMY
                | e::OSCILLATING_SWITCH_ENEMY
                | e::ZIGZAG_SWITCH_ENEMY
                | e::ZONING_SWITCH_ENEMY
        )
    }
    pub fn void_timers(&self) -> Option<(f32, f32)> {
        (self.kind == e::VOID_CRAWLER_ENEMY)
            .then_some((self.void_preparing_ms, self.void_lurching_ms))
    }
    pub fn alpha(&self) -> Option<f32> {
        matches!(
            self.kind,
            e::MIST_ENEMY
                | e::PHANTOM_ENEMY
                | e::GLOWY_ENEMY
                | e::FIREFLY_ENEMY
                | e::DRIPPING_ENEMY
        )
        .then_some(self.brightness.clamp(0., 1.))
    }
    fn motion_kind(&self) -> i32 {
        match self.kind {
            e::PENNY_SWITCH_ENEMY => e::PENNY_ENEMY,
            e::CONFECTIONER_SWITCH_ENEMY => e::CONFECTIONER_ENEMY,
            e::WAVY_SWITCH_ENEMY => e::WAVY_ENEMY,
            e::SPIRAL_SWITCH_ENEMY => e::SPIRAL_ENEMY,
            e::HOMING_SWITCH_ENEMY => e::HOMING_ENEMY,
            e::OSCILLATING_SWITCH_ENEMY => e::OSCILLATING_ENEMY,
            e::ZIGZAG_SWITCH_ENEMY => e::ZIGZAG_ENEMY,
            e::ZONING_SWITCH_ENEMY => e::ZONING_ENEMY,
            _ => self.kind,
        }
    }
    pub fn harmless(&self) -> bool {
        matches!(self.kind, e::STATIC_ENEMY | e::NETWORK_ERROR_ENEMY)
            || (self.kind == e::THUNDERBOLT_ENEMY && self.special_phase == 0)
            || self.kind == e::SUMMONER_ENEMY
            || (self.kind == e::LOTUS_FLOWER_ENEMY && self.special_phase == 0)
            || self.kind == e::CACTUS_ENEMY
            || self.kind == LOCAL_FAKE_PUMPKIN
            || self.kind == e::CRYSTAL_WALL_ENEMY
            || self.kind == e::CRYSTAL_GHOST_ENEMY
            || (self.kind == e::MUTATING_ENEMY && self.mutating_idle && self.mutating_ms >= 650.)
            || (self.kind == e::DRIPPING_ENEMY && self.drip_phase == 0)
            || self.ghost()
            || (self.is_switch() && self.switch_disabled)
            || (self.kind == e::GRASS_ENEMY && self.grass_idle)
    }
    pub fn immune(&self) -> bool {
        (self.kind == e::THUNDERBOLT_ENEMY && self.special_phase == 0)
            || self.ghost()
            || self.frost.is_some_and(|f| f.immune)
            || matches!(
                self.kind,
                LOCAL_FAKE_PUMPKIN
                    | e::STATIC_ENEMY
                    | e::ELECTRICAL_ENEMY
                    | e::NETWORK_ERROR_ENEMY
                    | e::SUMMONER_ENEMY
                    | e::STALACTITE_ENEMY
                    | e::MUTATING_ENEMY
                    | e::CRYSTAL_WALL_ENEMY
                    | e::CRYSTAL_GHOST_ENEMY
                    | e::WALL_ENEMY
                    | e::IMMUNE_ENEMY
                    | e::BARRIER_ENEMY
                    | e::SEEDLING_ENEMY
                    | e::CACTUS_ENEMY
            )
    }
    pub fn switch_time(&self) -> Option<f32> {
        self.is_switch()
            .then_some(self.switch_remaining as f32 / 60.)
    }
    fn nearest(motion: &SimEntity, targets: &[Target], range: f32) -> Option<(f32, f32)> {
        targets
            .iter()
            .filter(|t| t.detectable)
            .filter_map(|t| {
                let dx = t.position[0] - motion.x;
                let dy = t.position[1] - motion.y;
                let distance = dx.hypot(dy);
                (distance < range).then_some((distance, dy.atan2(dx)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
    fn velocity(&self, motion: &mut SimEntity, speed: f32) {
        motion.vx = self.angle.cos() * speed;
        motion.vy = self.angle.sin() * speed;
    }
    /// Called after wall reflection; retain its new direction during a pause.
    pub fn reflected(&mut self, motion: &SimEntity, old_velocity: [f32; 2], targets: &[Target]) {
        let hit = (old_velocity[0] * motion.vx < 0.) || (old_velocity[1] * motion.vy < 0.);
        if !hit {
            return;
        }
        if self.kind == e::STAR_ENEMY {
            return;
        }
        if self.kind == e::TREE_ENEMY {
            let (sin, cos) = self.angle.sin_cos();
            let new_cos = if old_velocity[0] * motion.vx < 0. {
                -cos
            } else {
                cos
            };
            let new_sin = if old_velocity[1] * motion.vy < 0. {
                -sin
            } else {
                sin
            };
            self.angle = new_sin.atan2(new_cos);
            return;
        }
        self.angle = motion.vy.atan2(motion.vx);
        match self.kind {
            e::HOMING_ENEMY | e::HOMING_SWITCH_ENEMY => self.homing_home = self.angle,
            e::VOID_CRAWLER_ENEMY => self.void_home = self.angle,
            e::STALACTITE_ENEMY => {
                self.angle = old_velocity[1].atan2(old_velocity[0]) + std::f32::consts::PI;
                self.pause = 30;
                self.special_phase = 1;
            }
            e::LOTUS_FLOWER_ENEMY => {
                self.special_phase = 0;
                self.pause = 0;
            }
            e::SANDROCK_ENEMY => self.ramp_speed = self.base_speed,
            e::CHARGING_ENEMY => {
                self.ramp_speed = 0.;
                self.charging = false;
                if let Some((_, angle)) = Self::nearest(motion, targets, 256.) {
                    self.angle = angle;
                    self.ramp_speed = self.base_speed;
                    self.charging = true;
                }
            }
            e::ICICLE_ENEMY => self.pause = 60,
            e::SNOWMAN_ENEMY => {
                self.pause = 90;
                self.phase_speed = self.sizing;
            }
            e::SAND_ENEMY => self.sizing = 0.,
            e::CRUMBLING_ENEMY if self.pause == 0 => self.pause = 181,
            _ => {}
        }
    }
    fn jitter(&mut self) -> f32 {
        let mut x = self.jitter_rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.jitter_rng = x;
        x as f32 / u32::MAX as f32
    }
    pub fn shots(&mut self, motion: &SimEntity, targets: &[Target]) -> Vec<Shot> {
        if let Some(frost) = &mut self.frost {
            return frost.tick([motion.x, motion.y]);
        }
        if self.kind == e::STALACTITE_ENEMY && self.special_phase == 1 && self.pause == 0 {
            self.special_phase = 0;
            let a = self.angle + (self.jitter() * 2. - 1.) * 2. * std::f32::consts::PI / 7.;
            return vec![Shot {
                kind: e::STALACTITE_ENEMY_PROJECTILE,
                position: [motion.x, motion.y],
                angle: a,
                speed: 1.75,
                radius: motion.radius / 2.,
                life: self.special_duration,
            }];
        }
        if matches!(
            self.kind,
            e::CONFECTIONER_ENEMY
                | e::CONFECTIONER_SWITCH_ENEMY
                | e::ENFORCING_ENEMY
                | e::SPARKING_ENEMY
        ) {
            self.shot_remaining -= 1000. / 60.;
            if self.shot_remaining > 0. {
                return vec![];
            }
            let position = [motion.x, motion.y];
            return match self.kind {
                e::CONFECTIONER_ENEMY | e::CONFECTIONER_SWITCH_ENEMY => {
                    self.shot_remaining = 3000.;
                    vec![Shot {
                        kind: e::SOUR_CANDY_ITEM,
                        position,
                        angle: 0.,
                        speed: 0.,
                        radius: 13.,
                        life: 180,
                    }]
                }
                e::ENFORCING_ENEMY => {
                    self.shot_remaining = self.shot_interval;
                    let angle = self.orbit_angle;
                    self.orbit_angle += std::f32::consts::FRAC_PI_4;
                    (0..4)
                        .map(|i| Shot {
                            kind: e::ENFORCING_PROJECTILE,
                            position,
                            angle: angle + i as f32 * std::f32::consts::FRAC_PI_2,
                            speed: 4.,
                            radius: 10.,
                            life: 138,
                        })
                        .collect()
                }
                _ => {
                    self.shot_remaining = 400.;
                    let speed = (self.base_speed * 0.7).max(1. / 60.);
                    [4., 6.]
                        .into_iter()
                        .map(|a| Shot {
                            kind: e::SPARKING_ENEMY_PROJECTILE,
                            position,
                            angle: self.angle + a * std::f32::consts::PI / 5.,
                            speed,
                            radius: (motion.radius / 3.).floor().max(3.),
                            life: (55. / speed).ceil() as u32,
                        })
                        .collect()
                }
            };
        }
        if matches!(self.kind, e::VOID_SWARM_ENEMY | e::VOID_SNIPER_ENEMY) {
            let swarm = self.kind == e::VOID_SWARM_ENEMY;
            if self.burst_left == 0 {
                self.shot_remaining -= 1000. / 60.;
                if self.shot_remaining <= 0. {
                    self.burst_left = if swarm { 6 } else { 1 };
                    self.burst_delay = if swarm { 3 } else { 1 };
                }
                return Vec::new();
            }
            self.burst_delay = self.burst_delay.saturating_sub(1);
            if self.burst_delay > 0 {
                return Vec::new();
            }
            let Some((_, angle)) = Self::nearest(motion, targets, 600.) else {
                return Vec::new();
            };
            self.burst_left -= 1;
            self.burst_delay = 3;
            if self.burst_left == 0 {
                self.shot_remaining = self.shot_interval;
            }
            return (0..if swarm { 3 } else { 1 })
                .map(|_| {
                    let mut position = [motion.x, motion.y];
                    if swarm {
                        for x in &mut position {
                            *x += (0.5 - self.jitter()) * motion.radius / 3.;
                        }
                    }
                    Shot {
                        kind: if swarm {
                            e::VOID_SWARM_PROJECTILE
                        } else {
                            e::VOID_SNIPER_PROJECTILE
                        },
                        position,
                        angle,
                        speed: if swarm { 3.5 } else { 5. },
                        radius: motion.radius / if swarm { 6. } else { 4. },
                        life: if swarm { 270 } else { 208 },
                    }
                })
                .collect();
        }
        if self.kind == e::RADAR_ENEMY {
            if !self.radar_ready {
                self.shot_remaining -= 1000. / 60.;
                self.radar_ready = self.shot_remaining <= 0.;
                return Vec::new();
            }
            let range = self.aura_radius.unwrap_or(150.) * motion.radius / self.base_radius;
            let Some((_, angle)) = Self::nearest(motion, targets, range) else {
                return Vec::new();
            };
            self.shot_remaining = 250.;
            self.radar_ready = false;
            return vec![Shot {
                kind: e::RADAR_PROJECTILE,
                position: [motion.x, motion.y],
                angle,
                speed: self.base_speed + 2.5,
                radius: motion.radius / 3.,
                life: 3600,
            }];
        }
        if self.kind == e::FIRE_TRAIL_ENEMY {
            self.trail_distance += self.base_speed;
            if self.trail_distance > self.base_radius * 2. {
                self.trail_distance = 0.;
                return vec![Shot {
                    kind: e::FIRE_TRAIL_ENEMY,
                    position: [motion.x, motion.y],
                    angle: 0.,
                    speed: 0.,
                    radius: motion.radius,
                    life: 60,
                }];
            }
            return Vec::new();
        }
        if matches!(
            self.kind,
            e::NEGATIVE_MAGNETIC_SNIPER_ENEMY | e::POSITIVE_MAGNETIC_SNIPER_ENEMY
        ) {
            self.shot_remaining -= 1000. / 60.;
            if self.shot_remaining > 0. {
                return Vec::new();
            }
            let Some((_, angle)) = Self::nearest(motion, targets, 600.) else {
                return Vec::new();
            };
            self.shot_remaining = self.shot_interval;
            return vec![Shot {
                kind: if self.kind == e::NEGATIVE_MAGNETIC_SNIPER_ENEMY {
                    e::NEGATIVE_MAGNETIC_SNIPER_PROJECTILE
                } else {
                    e::POSITIVE_MAGNETIC_SNIPER_PROJECTILE
                },
                position: [motion.x, motion.y],
                angle,
                speed: 8.,
                radius: 10.,
                life: 260,
            }];
        }
        let (kind, speed, radius, life) = match self.kind {
            e::SNIPER_ENEMY => (e::SNIPER_PROJECTILE, 5., motion.radius / 2., 420),

            e::TREE_ENEMY => {
                if self.burst_left == 0 {
                    return Vec::new();
                }
                self.burst_left = 0;
                let n = 2 + (self.age / 265) % 7;
                return (0..n)
                    .map(|i| Shot {
                        kind: e::LEAF_PROJECTILE,
                        position: [motion.x, motion.y],
                        angle: i as f32 * std::f32::consts::TAU / n as f32,
                        speed: LEAF_SPEED,
                        radius: LEAF_RADIUS,
                        life: LEAF_LIFETIME_TICKS,
                    })
                    .collect();
            }
            e::CRUMBLING_ENEMY => {
                if self.pause != 181 {
                    return Vec::new();
                }
                return vec![Shot {
                    kind: e::RESIDUE_ENEMY,
                    position: [motion.x, motion.y],
                    angle: (self.age as f32 * 2.3999631).rem_euclid(std::f32::consts::PI),
                    speed: self.base_speed * 0.16,
                    radius: self.base_radius * 0.4,
                    life: 180,
                }];
            }
            e::ICE_SNIPER_ENEMY => (e::ICE_SNIPER_PROJECTILE, 8., 10., 420),
            e::POISON_SNIPER_ENEMY => (e::POISON_SNIPER_PROJECTILE, 8., 10., 420),
            e::SPEED_SNIPER_ENEMY => (e::SPEED_SNIPER_PROJECTILE, 8., 10., 420),
            e::REGEN_SNIPER_ENEMY => (e::REGEN_SNIPER_PROJECTILE, 8., 10., 420),
            e::CORROSIVE_SNIPER_ENEMY => {
                (e::CORROSIVE_SNIPER_PROJECTILE, 5., motion.radius / 2., 90)
            }
            e::RADIATING_BULLETS_ENEMY => {
                if self.age % 240 != 0 {
                    return Vec::new();
                }
                return (0..9)
                    .map(|i| Shot {
                        kind: e::RADIATING_BULLETS_PROJECTILE,
                        position: [motion.x, motion.y],
                        angle: i as f32 * std::f32::consts::FRAC_PI_4,
                        speed: 4.,
                        radius: 8.,
                        life: 180,
                    })
                    .collect();
            }
            _ => return Vec::new(),
        };
        if self.age % 180 != 0 {
            return Vec::new();
        }
        let Some((_, angle)) = Self::nearest(motion, targets, 600.) else {
            return Vec::new();
        };
        vec![Shot {
            kind,
            position: [motion.x, motion.y],
            angle,
            speed,
            radius,
            life,
        }]
    }
    /// Called before motion, after effects/target detection have been resolved.
    /// Direction is retained during a zero-speed phase; collision reflection
    /// feeds back through the base velocity on the next tick.
    pub(crate) fn drip_step(&mut self, motion: &mut SimEntity, b: crate::enemy_motion::Bounds) {
        // Stalling -> growth at the ceiling -> falling -> fade -> repeat.
        if self.drip_phase == 0 || self.drip_phase == 3 {
            self.drip_remaining = self.drip_remaining.saturating_sub(1);
            self.brightness = if self.drip_phase == 3 {
                self.drip_remaining as f32 / 30.
            } else {
                0.
            };
            motion.vx = 0.;
            motion.vy = 0.;
            if self.drip_phase == 0 {
                motion.radius = 0.;
            }
            if self.drip_remaining == 0 {
                self.drip_phase = 1;
                self.drip_duration = 45 + (self.jitter() * 30.).round() as u32;
                self.drip_remaining = self.drip_duration;
                motion.radius = self.base_radius;
                motion.y = b.top + self.base_radius;
                self.brightness = 1.;
            }
        } else if self.drip_phase == 1 {
            self.drip_remaining = self.drip_remaining.saturating_sub(1);
            motion.radius = self.base_radius
                * (1. + 3. * (1. - self.drip_remaining as f32 / self.drip_duration as f32));
            motion.vx = 0.;
            motion.vy = 0.;
            if self.drip_remaining == 0 {
                self.drip_phase = 2;
            }
        } else {
            motion.vx = 0.;
            motion.vy = self.base_speed;
            motion.y += motion.vy;
            if motion.y + motion.radius >= b.bottom {
                motion.y = b.bottom - motion.radius;
                self.drip_phase = 3;
                self.drip_remaining = 30;
                motion.vy = 0.;
            }
        }
    }
    pub(crate) fn mutating_disguise(&self) -> bool {
        self.kind == e::MUTATING_ENEMY && self.mutating_idle && self.mutating_ms >= 650.
    }
    pub fn prepare(&mut self, motion: &mut SimEntity, targets: &[Target]) {
        let movement_kind = self.motion_kind();
        if self.is_switch() {
            self.switch_remaining = self.switch_remaining.saturating_sub(1);
            if self.switch_remaining == 0 {
                self.switch_disabled = !self.switch_disabled;
                self.switch_remaining = self.switch_interval;
            }
        }
        if motion.vx.hypot(motion.vy) > 1e-6
            && !matches!(
                movement_kind,
                e::STAR_ENEMY
                    | e::PUMPKIN_ENEMY
                    | e::LUNGING_ENEMY
                    | e::WAVY_ENEMY
                    | e::TREE_ENEMY
                    | e::CHARGING_ENEMY
            )
        {
            self.angle = motion.vy.atan2(motion.vx);
        }
        match movement_kind {
            e::THUNDERBOLT_ENEMY => {
                if self.special_phase == 0 {
                    self.special_timer -= 1000. / 60. * self.base_speed / 2.5;
                    if self.special_timer <= 0. {
                        self.special_phase = 1;
                        self.special_timer = 1000.;
                    }
                } else {
                    self.special_timer -= 1000. / 60.;
                    if self.special_timer <= 0. && self.base_speed > 0. {
                        self.special_phase = 0;
                        self.special_timer = 3000.;
                        let speed = self.base_speed * 60.;
                        self.thunder_center[0] += self.angle.cos() * speed;
                        self.thunder_center[1] += self.angle.sin() * speed;
                        let a = self.jitter() * std::f32::consts::TAU;
                        let d = self.jitter() * (speed / 30. * 32. + self.base_radius);
                        motion.x = self.thunder_center[0] + a.cos() * d;
                        motion.y = self.thunder_center[1] + a.sin() * d;
                    }
                }
                motion.vx = 0.;
                motion.vy = 0.;
            }
            e::NETWORK_ERROR_ENEMY => {
                motion.vx = 0.;
                motion.vy = 0.;
            }
            e::PENNY_ENEMY => {
                let phase = self.age % 49;
                let scale = if phase < 9 {
                    0.25
                } else if phase < 48 {
                    1. - ((phase - 9) as f32 / 39.).powi(5)
                } else {
                    0.
                };
                self.velocity(motion, self.base_speed * scale);
            }
            e::SLASHER_ENEMY => {
                self.special_timer = (self.special_timer - 1000. / 60.).max(0.);
                if self.special_timer <= 0. {
                    if let Some((_, a)) = Self::nearest(motion, targets, self.void_home_range) {
                        self.angle = a;
                        self.special_timer = self.shot_interval;
                        self.special_phase = 6;
                    }
                }
                self.special_phase = self.special_phase.saturating_sub(1);
                self.velocity(motion, self.base_speed);
            }
            e::LOTUS_FLOWER_ENEMY => {
                if self.special_phase != 2 {
                    if let Some((_, a)) = Self::nearest(motion, targets, 165.) {
                        self.angle = a;
                        if self.special_phase == 0 {
                            self.special_phase = 1;
                            self.pause = 60;
                        }
                    }
                    if self.special_phase == 1 {
                        self.pause = self.pause.saturating_sub(1);
                        if self.pause == 0 {
                            self.special_phase = 2;
                        }
                    }
                }
                self.velocity(
                    motion,
                    if self.special_phase == 2 {
                        self.base_speed
                    } else {
                        0.
                    },
                );
            }
            e::STALACTITE_ENEMY => {
                self.pause = self.pause.saturating_sub(1);
                self.velocity(motion, if self.pause > 0 { 0. } else { self.base_speed });
            }
            LOCAL_FAKE_PUMPKIN => {
                motion.vx = 0.;
                motion.vy = 0.;
            }
            e::MUTATING_ENEMY => {
                self.mutating_ms = (self.mutating_ms
                    + if self.mutating_idle {
                        1000. / 60.
                    } else {
                        -1000. / 60.
                    })
                .clamp(0., 650.);
                let scale = 1. - self.mutating_ms / 650.;
                motion.radius = 8. + (self.base_radius - 8.) * scale;
                self.velocity(motion, self.base_speed * scale * scale);
                let limit = if self.mutating_idle {
                    (200f32.powi(2) + motion.radius.powi(2)).sqrt()
                } else {
                    1000.
                };
                let near = Self::nearest(motion, targets, limit).is_some();
                if self.mutating_idle && near {
                    self.mutating_idle = false;
                    self.mutating_ms = 650.;
                } else if !self.mutating_idle && !near {
                    self.mutating_idle = true;
                }
            }
            e::VOID_CRAWLER_ENEMY => {
                let phase = self.age % VOID_CRAWLER_PERIOD;
                let (scale, preparing_ms, lurching_ms) = void_crawler_cycle(self.base_speed, phase);
                if phase >= 20 {
                    let target = Self::nearest(motion, targets, self.void_home_range)
                        .map(|(_, angle)| angle);
                    self.angle =
                        void_crawler_heading(self.angle, self.void_home, target, self.void_turn);
                }
                self.void_preparing_ms = preparing_ms;
                self.void_lurching_ms = lurching_ms;
                self.velocity(motion, scale);
            }
            e::CACTUS_ENEMY => {
                self.sizing = (self.sizing + 0.0425 / 60. * (21. - self.sizing * 20.)).min(1.);
                motion.radius = self.base_radius * self.sizing;
            }
            e::SEEDLING_ENEMY => {
                self.orbit_angle = (self.orbit_angle
                    + std::f32::consts::PI / 36. * self.orbit_direction)
                    .rem_euclid(std::f32::consts::TAU);
            }
            e::STAR_ENEMY => {
                let jump = self.base_speed > 0. && (self.age + 1) % 21 == 0;
                if jump {
                    self.angle += std::f32::consts::PI;
                }
                self.velocity(motion, if jump { self.base_speed * 84. } else { 0. });
            }
            e::SANDROCK_ENEMY => {
                self.ramp_speed =
                    (self.ramp_speed - self.base_speed * 0.005).max(self.base_speed * 0.1);
                self.velocity(motion, self.ramp_speed);
            }
            e::MIST_ENEMY | e::PHANTOM_ENEMY => {
                let phantom = self.kind == e::PHANTOM_ENEMY;
                let range = 200. + if phantom { self.base_speed * 32. } else { 0. };
                let near = targets.iter().any(|t| {
                    t.detectable
                        && (t.position[0] - motion.x).hypot(t.position[1] - motion.y) < range
                });
                self.brightness = (self.brightness
                    + if near == phantom {
                        1.5 / 60.
                    } else {
                        -1.5 / 60.
                    })
                .clamp(0., 1.);
            }
            e::GLOWY_ENEMY | e::FIREFLY_ENEMY => {
                self.brightness += self.brightness_delta;
                if self.brightness > 1.5 || self.brightness < -0.5 {
                    self.brightness = self.brightness.clamp(-0.5, 1.5);
                    self.brightness_delta = -self.brightness_delta;
                }
            }
            e::CHARGING_ENEMY => {
                let delta = if self.charging { 3. } else { 1.5 };
                self.ramp_speed =
                    (self.ramp_speed + self.base_speed * delta / 60.).min(self.base_speed * 2.5);
                self.velocity(motion, self.ramp_speed);
            }
            e::FROST_GIANT_ENEMY => {
                if let Some(angle) = self.frost.and_then(|f| f.movement_angle()) {
                    self.angle = angle;
                    self.velocity(motion, self.base_speed);
                }
            }
            e::GROWING_ENEMY => {
                // Authored EnemyGrowingState: previous tick's proximity
                // selects the rate, then proximity is sampled for the next tick.
                self.sizing = (self.sizing + if self.growing { 0.6 / 60. } else { -1.2 / 60. })
                    .clamp(2. / 3., 1.5);
                motion.radius = self.base_radius * self.sizing;
                self.growing = targets.iter().any(|t| {
                    t.detectable
                        && (t.position[0] - motion.x).hypot(t.position[1] - motion.y)
                            <= motion.radius + 180.
                });
            }
            e::TREE_ENEMY => {
                let dt_ms = 1000. / 60.;
                self.mutating_ms += dt_ms;
                let shaking = self.special_phase != 0;
                let factor = tree_speed_factor(self.mutating_ms, shaking);
                self.velocity(motion, self.base_speed * factor);
                if shaking {
                    self.special_timer += dt_ms;
                    if self.special_timer >= TREE_SHAKE_DURATION_MS - 1e-3 {
                        self.special_phase = 0;
                        self.special_timer = 0.;
                        self.burst_left = 1;
                    }
                } else {
                    self.special_timer += dt_ms;
                    if self.special_timer > TREE_WAIT_MS + 0.5 {
                        self.special_phase = 1;
                        self.special_timer = 0.;
                    }
                }
            }
            e::CRUMBLING_ENEMY => {
                self.pause = self.pause.saturating_sub(1);
                let scale = if self.pause > 0 { 0.5 } else { 1. };
                motion.radius = self.base_radius * scale;
                self.velocity(motion, self.base_speed * scale);
            }
            e::HOMING_ENEMY => {
                let nearest = targets
                    .iter()
                    .filter(|t| t.detectable)
                    .filter_map(|t| {
                        let dx = t.position[0] - motion.x;
                        let dy = t.position[1] - motion.y;
                        let distance = dx.hypot(dy);
                        (distance < 200.).then_some((distance, dy.atan2(dx)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                self.angle = homing_heading(
                    self.angle,
                    self.homing_home,
                    nearest.map(|(_, angle)| angle),
                    self.reverse_homing,
                );
                motion.vx = self.angle.cos() * self.base_speed;
                motion.vy = self.angle.sin() * self.base_speed;
            }
            e::DASHER_ENEMY => {
                let speed = dasher_speed(self.base_speed, self.age % DASHER_PERIOD);
                motion.vx = self.angle.cos() * speed;
                motion.vy = self.angle.sin() * speed;
            }
            e::TURNING_ENEMY => {
                self.angle += self.turn * (1000. / 60. / 30.);
                motion.vx = self.angle.cos() * self.base_speed;
                motion.vy = self.angle.sin() * self.base_speed;
            }
            e::SIZING_ENEMY => {
                self.sizing += if self.growing { 0.02 } else { -0.02 };
                if self.sizing >= 2.5 {
                    self.growing = false;
                }
                if self.sizing <= 0.4 {
                    self.growing = true;
                }
                motion.radius = self.base_radius * self.sizing;
            }
            e::ICICLE_ENEMY => {
                let speed = if self.pause > 0 {
                    self.pause -= 1;
                    0.
                } else {
                    self.base_speed
                };
                self.velocity(motion, speed);
            }
            e::SPIRAL_ENEMY => {
                if self.turn < 0.001 {
                    self.growing = true;
                } else if self.turn > 0.35 {
                    self.growing = false;
                }
                let step = if self.turn < 0.05 { 0.0011 } else { 0.002 };
                self.turn += if self.growing { step } else { -step };
                self.angle += self.turn
                    * if self.kind == e::SPIRAL_SWITCH_ENEMY {
                        1.
                    } else {
                        0.5
                    }
                    * self.turn_sign;
                self.velocity(motion, self.base_speed);
            }
            e::WAVY_ENEMY => {
                if self.kind == e::WAVY_SWITCH_ENEMY {
                    let interval = (192. / self.base_speed.max(0.001)).ceil() as u32;
                    if self.age > 0 && self.age % interval.saturating_add(1).max(1) == 0 {
                        self.turn_sign = -self.turn_sign;
                    }
                    self.angle += (0.0175 * self.base_speed * 60. * 10000.).round() / 10000. / 60.
                        * self.turn_sign;
                } else {
                    let interval = (192. / self.base_speed.max(0.001)).ceil() as u32;
                    if self.age > 0 && self.age % interval.max(1) == 0 {
                        self.turn_sign = -self.turn_sign;
                    }
                    self.angle += (0.0175 * self.base_speed * 2. * 10000.).round() / 10000.
                        * 0.5
                        * self.turn_sign;
                }
                self.velocity(motion, self.base_speed);
            }
            e::LIQUID_ENEMY => {
                self.velocity(
                    motion,
                    self.base_speed
                        * if Self::nearest(motion, targets, 160.).is_some() {
                            5.
                        } else {
                            1.
                        },
                );
            }
            e::TELEPORTING_ENEMY => {
                let interval = (84. / (self.base_speed * 2.).max(0.001)).ceil() as u32;
                self.velocity(
                    motion,
                    if self.age > 0 && self.age % interval.max(1) == 0 {
                        42.
                    } else {
                        0.
                    },
                );
            }
            e::SNOWMAN_ENEMY => {
                let speed = if self.pause > 0 {
                    self.sizing =
                        (self.phase_speed * ((self.pause as f32 / 90.) * 2. - 1.)).max(1.);
                    self.pause -= 1;
                    0.
                } else {
                    self.sizing = (self.sizing + 0.025).min(3.);
                    self.base_speed
                };
                motion.radius = self.base_radius * self.sizing;
                self.velocity(motion, speed);
            }
            e::SAND_ENEMY => {
                self.sizing = (self.sizing + 1. / 60.).min(3.);
                self.velocity(motion, self.base_speed * self.sizing);
            }
            e::OSCILLATING_ENEMY | e::ZIGZAG_ENEMY | e::ZONING_ENEMY => {
                let zigzag = movement_kind == e::ZIGZAG_ENEMY;
                let interval = if zigzag { 30 } else { 60 };
                let phase = self.age % interval;
                let maximum = self.base_speed * if zigzag { 1.5 } else { 1.4 };
                if phase == 0 && self.age > 0 {
                    let turn = if movement_kind == e::OSCILLATING_ENEMY {
                        std::f32::consts::PI
                    } else {
                        std::f32::consts::FRAC_PI_2 * self.turn_sign
                    };
                    self.angle += turn;
                    if zigzag {
                        self.turn_sign = -self.turn_sign;
                    }
                }
                self.velocity(motion, self.phase_speed);
                let delta = maximum / if zigzag { 14. } else { 28. };
                self.phase_speed = (self.phase_speed
                    + if phase < interval / 2 { delta } else { -delta })
                .clamp(0., maximum);
            }
            e::PUMPKIN_ENEMY => {
                let nearest = Self::nearest(motion, targets, 240.);
                match self.phase {
                    0 => {
                        self.velocity(motion, 0.);
                        if let Some((_, a)) = nearest {
                            self.angle = a;
                            self.phase = 1;
                            self.pause = 60;
                        }
                    }
                    1 => {
                        if let Some((_, a)) = nearest {
                            self.angle = a;
                        }
                        // Deterministic shaking replaces the reference's Math.random.
                        let shake = (self.age as f32 * 2.3999631).sin_cos();
                        motion.vx = shake.1 * 2.;
                        motion.vy = shake.0 * 2.;
                        self.pause = self.pause.saturating_sub(1);
                        if self.pause == 0 {
                            self.phase = 2;
                            self.pause = 120;
                        }
                    }
                    _ => {
                        self.velocity(motion, self.base_speed);
                        self.pause = self.pause.saturating_sub(1);
                        if self.pause == 0 {
                            self.phase = 0;
                        }
                    }
                }
            }
            e::LUNGING_ENEMY => match self.phase {
                0 => {
                    self.velocity(motion, 0.);
                    if let Some((_, a)) = Self::nearest(motion, targets, 250.) {
                        self.angle = a;
                        self.pause += 1;
                        if self.pause >= 90 {
                            self.phase = 1;
                            self.pause = 120;
                        }
                    } else {
                        self.pause = self.pause.saturating_sub(1);
                    }
                }
                1 => {
                    self.velocity(motion, self.base_speed * self.pause as f32 / 120.);
                    self.pause = self.pause.saturating_sub(1);
                    if self.pause == 0 {
                        self.phase = 2;
                        self.pause = 30;
                    }
                }
                _ => {
                    self.velocity(motion, 0.);
                    self.pause = self.pause.saturating_sub(1);
                    if self.pause == 0 {
                        self.phase = 0;
                    }
                }
            },
            _ => {}
        }
        self.age = self.age.wrapping_add(1);
    }
}

/// Tree enemy and leaf projectile constants measured from a manual 60 Hz
/// Haunted Halls Area 1 capture (4044 ticks across 2 trees, 93 full leaf tracks).
pub const TREE_MOVEMENT_DIVISOR_MS: f32 = 200.0;
pub const TREE_SHAKE_DIVISOR_MS: f32 = 20.0;
pub const TREE_WAIT_MS: f32 = 4000.0;
pub const TREE_SHAKE_DURATION_MS: f32 = 400.0;
pub const LEAF_SPEED: f32 = 3.0;
pub const LEAF_RADIUS: f32 = 12.0;
pub const LEAF_TURN: f32 = 0.025;
pub const LEAF_LIFETIME_TICKS: u32 = 101;

/// Speed multiplier for a `TREE_ENEMY` tick evaluated before its phase flip.
pub fn tree_speed_factor(movement_time_ms: f32, shaking: bool) -> f32 {
    if shaking {
        (movement_time_ms / TREE_SHAKE_DIVISOR_MS).sin()
    } else {
        (movement_time_ms / TREE_MOVEMENT_DIVISOR_MS).sin().max(0.0)
    }
}

/// Pure single-tick state machine for `TREE_ENEMY` matching the measured
/// authoritative order: advance `movement_time`, evaluate velocity with the
/// prior `shaking` flag, advance the active timer and flip past its threshold,
/// then move and reflect against `bounds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeState {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub angle: f32,
    pub base_speed: f32,
    pub movement_time_ms: f32,
    pub shaking: bool,
    pub shake_time_ms: f32,
    pub time_since_shake_ms: f32,
    pub vx: f32,
    pub vy: f32,
}

impl TreeState {
    /// Step one tick at `tick_rate` Hz. Returns `true` when shaking ends and
    /// the server releases a burst of leaves (count 2..=8 and start angle are
    /// not determined by this state machine).
    pub fn step(&mut self, tick_rate: f32, bounds: crate::enemy_motion::Bounds) -> bool {
        let dt_ms = 1000.0 / tick_rate;
        self.movement_time_ms += dt_ms;
        let factor = tree_speed_factor(self.movement_time_ms, self.shaking);
        let (sin, cos) = self.angle.sin_cos();
        self.vx = cos * self.base_speed * factor;
        self.vy = sin * self.base_speed * factor;
        let mut released_leaves = false;
        if self.shaking {
            self.shake_time_ms += dt_ms;
            if self.shake_time_ms >= TREE_SHAKE_DURATION_MS - 1e-3 {
                self.shaking = false;
                self.shake_time_ms = 0.0;
                self.time_since_shake_ms = 0.0;
                released_leaves = true;
            }
        } else {
            self.time_since_shake_ms += dt_ms;
            if self.time_since_shake_ms > TREE_WAIT_MS + 0.5 {
                self.shaking = true;
                self.time_since_shake_ms = 0.0;
                self.shake_time_ms = 0.0;
            }
        }
        let old_vx = self.vx;
        let old_vy = self.vy;
        let mut sim = SimEntity::new(self.x, self.y, self.vx, self.vy, self.radius, e::TREE_ENEMY);
        sim.tick_normal(bounds);
        self.x = sim.x;
        self.y = sim.y;
        self.vx = sim.vx;
        self.vy = sim.vy;
        let flip_x = old_vx * sim.vx < 0.0;
        let flip_y = old_vy * sim.vy < 0.0;
        if flip_x || flip_y {
            let new_cos = if flip_x { -cos } else { cos };
            let new_sin = if flip_y { -sin } else { sin };
            self.angle = new_sin.atan2(new_cos);
        }
        released_leaves
    }
}

/// Local reference cycle; not an assertion of live server parity.
pub const DASHER_PERIOD: u32 = 270;
/// Homing measurements from a manual 60 Hz Monumental Migration Area 11
/// capture: fixed 0.025 rad/tick and return toward pre-chase heading.
/// A reflection replaces the resting heading. The captured chase uses an
/// asymmetric deadband: any positive angular difference turns positively,
/// whereas a negative difference must reach one full turn step. Return to
/// the resting heading uses a full-step deadband in both directions.
/// Multiplayer selection and reverse variants remain unverified.
pub const HOMING_TURN: f32 = 0.025;
pub const VOID_CRAWLER_PERIOD: u32 = 37;
/// Matches observed Void Crawler (type 230) 60 Hz cycle (37 server ticks):
/// 18 lurching ticks (16.67..300 ms), 2 zero-speed transition ticks,
/// and 17 preparing ticks (33.33..300 ms at 0.25x base speed).
pub fn void_crawler_cycle(base_speed: f32, phase: u32) -> (f32, f32, f32) {
    let phase = phase % VOID_CRAWLER_PERIOD;
    let dt_ms = 1000. / 60.;
    match phase {
        0 => (base_speed, 0., dt_ms),
        1..=16 => {
            let lurch_ms = (phase + 1) as f32 * dt_ms;
            let scale = 1. - (lurch_ms / 300.).powi(5);
            (base_speed * scale, 0., lurch_ms)
        }
        17 => (0., 0., 300.),
        18 => (0., 0., 0.),
        19 => (0., dt_ms, 0.),
        _ => (base_speed * 0.25, (phase - 18) as f32 * dt_ms, 0.),
    }
}
/// Matches observed Void Crawler steering during preparing phase:
/// homes toward the nearest detectable target, or steps back toward its
/// resting heading (post-reflection) until within one turn increment.
pub fn void_crawler_heading(current: f32, home: f32, target: Option<f32>, turn: f32) -> f32 {
    if let Some(a) = target {
        let delta = (a - current).sin().atan2((a - current).cos());
        current + delta.clamp(-turn, turn)
    } else {
        let delta = (home - current).sin().atan2((home - current).cos());
        if delta.abs() > turn + 1e-6 {
            current + delta.signum() * turn
        } else {
            current
        }
    }
}
pub fn homing_heading(current: f32, home: f32, target: Option<f32>, reverse: bool) -> f32 {
    let desired = target.map_or(home, |a| {
        a + if reverse { std::f32::consts::PI } else { 0. }
    });
    let d = (desired - current).sin().atan2((desired - current).cos());
    let positive_threshold = if target.is_some() {
        1e-6
    } else {
        HOMING_TURN - 1e-6
    };
    if d > positive_threshold {
        current + HOMING_TURN
    } else if d <= -HOMING_TURN + 1e-6 {
        current - HOMING_TURN
    } else {
        current
    }
}
pub fn dasher_speed(base_speed: f32, phase: u32) -> f32 {
    let phase = phase % DASHER_PERIOD;
    if phase < 45 {
        base_speed * 0.2 * (1. - phase as f32 / 45.)
    } else if phase < 225 {
        base_speed * (1. - (phase - 45) as f32 / 180.)
    } else {
        0.
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub kind: i32,
    pub position: [f32; 2],
    pub angle: f32,
    pub speed: f32,
    pub radius: f32,
    pub life: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn homing_ignores_undetectable_target_and_turns_toward_visible_one() {
        let mut motion = SimEntity::new(100., 100., 1., 0., 15., e::HOMING_ENEMY);
        let mut behavior = Behavior::new(e::HOMING_ENEMY, motion).unwrap();
        behavior.prepare(
            &mut motion,
            &[Target {
                position: [100., 150.],
                detectable: false,
            }],
        );
        assert_eq!(motion.vy, 0.);
        behavior.prepare(
            &mut motion,
            &[Target {
                position: [100., 150.],
                detectable: true,
            }],
        );
        assert!(motion.vy > 0.);
        assert!((motion.vx.hypot(motion.vy) - 1.).abs() < 1e-6);
    }
    #[test]
    fn homing_matches_reduced_authoritative_capture() {
        #[derive(serde::Deserialize)]
        struct Capture {
            bounds: [f32; 4],
            radius: f32,
            tick_rate: u32,
            cases: Vec<Case>,
        }
        #[derive(serde::Deserialize)]
        struct Case {
            case: String,
            home_velocity: [f32; 2],
            rows: Vec<[f64; 8]>,
        }
        let capture: Capture =
            serde_json::from_str(include_str!("../fixtures/homing_live_reduced.json")).unwrap();
        assert_eq!(capture.tick_rate, 60);
        let [left, top, right, bottom] = capture.bounds;
        let bounds = crate::enemy_motion::Bounds {
            left,
            top,
            right,
            bottom,
        };
        let wrap = |a: f32| a.sin().atan2(a.cos());
        for case in capture.cases {
            let mut home = case.home_velocity[1].atan2(case.home_velocity[0]);
            let mut max_one = 0_f32;
            let mut max_54 = 0_f32;
            let mut count = 0;
            for start in 0..case.rows.len() - 1 {
                let row = case.rows[start];
                if start > 0 {
                    let prev = case.rows[start - 1];
                    let turn = wrap(
                        (row[4] as f32).atan2(row[3] as f32)
                            - (prev[4] as f32).atan2(prev[3] as f32),
                    );
                    if turn.abs() > HOMING_TURN + 0.001 {
                        home = (row[4] as f32).atan2(row[3] as f32);
                    }
                }
                let mut motion = SimEntity::new(
                    row[1] as f32,
                    row[2] as f32,
                    row[3] as f32,
                    row[4] as f32,
                    capture.radius,
                    e::HOMING_ENEMY,
                );
                let mut behavior = Behavior::new(e::HOMING_ENEMY, motion).unwrap();
                behavior.homing_home = home;
                // Each window begins at an observed state; after that only
                // measured PLAYER coordinates enter the model, not enemy samples.
                for (i, next) in case.rows[start + 1..].iter().take(54).enumerate() {
                    let target = Target {
                        position: [next[5] as f32, next[6] as f32],
                        detectable: next[7] != 0.,
                    };
                    behavior.prepare(&mut motion, &[target]);
                    let v = [motion.vx, motion.vy];
                    motion.tick_normal(bounds);
                    behavior.reflected(&motion, v, &[target]);
                    let err = (motion.x - next[1] as f32).hypot(motion.y - next[2] as f32);
                    if i == 0 {
                        max_one = max_one.max(err);
                        count += 1;
                        let measured = (next[4] as f32).atan2(next[3] as f32);
                        assert!(
                            wrap(motion.vy.atan2(motion.vx) - measured).abs() < 0.001,
                            "{} sample {}: heading differs",
                            case.case,
                            start
                        );
                    }
                    max_54 = max_54.max(err);
                }
            }
            println!(
                "{}: {} one-step samples; max one={max_one:.6}, max 1..54={max_54:.6}",
                case.case, count
            );
            assert!(max_one < 0.012, "{}: {max_one}", case.case);
            assert!(max_54 < 0.15, "{}: {max_54}", case.case);
        }
    }
    #[test]
    fn dasher_has_preparation_dash_and_rest() {
        let mut motion = SimEntity::new(100., 100., 5., 0., 15., e::DASHER_ENEMY);
        let mut behavior = Behavior::new(e::DASHER_ENEMY, motion).unwrap();
        behavior.prepare(&mut motion, &[]);
        assert_eq!(motion.vx, 1.);
        for _ in 0..45 {
            behavior.prepare(&mut motion, &[]);
        }
        assert_eq!(motion.vx, 5.);
        for _ in 0..180 {
            behavior.prepare(&mut motion, &[]);
        }
        assert_eq!(motion.vx, 0.);
    }
}

#[cfg(test)]
mod imported_behavior_tests {
    use super::*;
    #[test]
    fn grass_contact_activates_after_one_second_and_resets() {
        let motion = SimEntity::new(100., 100., 0., 0., 15., e::GRASS_ENEMY);
        let mut b = Behavior::new(e::GRASS_ENEMY, motion).unwrap();
        assert!(b.harmless());
        b.touch_grass();
        for _ in 0..59 {
            b.advance_grass();
        }
        assert!(b.harmless());
        b.advance_grass();
        assert!(!b.harmless());
        assert!(b.grass_resets_on_hit());
        b.reset_grass();
        assert!(b.harmless());
    }
}

#[cfg(test)]
mod authored_cycle_tests {
    use super::*;

    #[test]
    fn star_reverses_and_jumps_on_tick_21() {
        let mut motion = SimEntity::new(100., 100., 2., 0., 15., e::STAR_ENEMY);
        let mut behavior = Behavior::new(e::STAR_ENEMY, motion).unwrap();
        for _ in 0..20 {
            behavior.prepare(&mut motion, &[]);
            assert_eq!(motion.vx, 0.);
        }
        behavior.prepare(&mut motion, &[]);
        assert!((motion.vx + 168.).abs() < 0.001);
        for _ in 0..20 {
            behavior.prepare(&mut motion, &[]);
            assert_eq!(motion.vx, 0.);
        }
        behavior.prepare(&mut motion, &[]);
        assert!((motion.vx - 168.).abs() < 0.001);
    }

    #[test]
    fn sandrock_decelerates_to_one_tenth_and_resets_on_bounce() {
        let mut motion = SimEntity::new(100., 100., 4., 0., 15., e::SANDROCK_ENEMY);
        let mut behavior = Behavior::new(e::SANDROCK_ENEMY, motion).unwrap();
        for _ in 0..100 {
            behavior.prepare(&mut motion, &[]);
        }
        assert!((motion.vx - 2.).abs() < 0.0001);
        for _ in 0..100 {
            behavior.prepare(&mut motion, &[]);
        }
        assert!((motion.vx - 0.4).abs() < 0.0001);
        motion.vx = -motion.vx;
        behavior.reflected(&motion, [0.4, 0.], &[]);
        behavior.prepare(&mut motion, &[]);
        assert!((motion.vx + 3.98).abs() < 0.0001);
    }

    #[test]
    fn authored_switch_phase_respects_interval_and_initial_time() {
        let mut motion = SimEntity::new(100., 100., 3., 0., 15., e::WAVY_SWITCH_ENEMY);
        let mut behavior = Behavior::new(e::WAVY_SWITCH_ENEMY, motion).unwrap();
        behavior.configure_authored(&serde_json::json!({
            "authored":true, "switch_interval":500, "randomize_state":false, "switch_time":100
        }), 0.5).unwrap();
        for _ in 0..5 {
            behavior.prepare(&mut motion, &[]);
            assert!(!behavior.harmless());
        }
        behavior.prepare(&mut motion, &[]);
        assert!(behavior.harmless());
        assert_eq!(behavior.switch_time(), Some(0.5));
        for _ in 0..30 {
            behavior.prepare(&mut motion, &[]);
        }
        assert!(!behavior.harmless());
    }

    #[test]
    fn mist_fades_near_hero_but_remains_harmful() {
        let mut motion = SimEntity::new(100., 100., 1., 0., 15., e::MIST_ENEMY);
        let mut behavior = Behavior::new(e::MIST_ENEMY, motion).unwrap();
        let target = [Target {
            position: [110., 110.],
            detectable: true,
        }];
        for _ in 0..40 {
            behavior.prepare(&mut motion, &target);
        }
        assert!(behavior.alpha().unwrap() < 0.0001);
        assert!(!behavior.harmless());
        for _ in 0..20 {
            behavior.prepare(&mut motion, &[]);
        }
        assert!((behavior.alpha().unwrap() - 0.5).abs() < 0.0001);
    }

    #[test]
    fn tree_behavior_matches_tree_state_and_emits_leaves_after_24_shake_ticks() {
        let bounds = crate::enemy_motion::Bounds {
            left: 2272.,
            top: 1440.,
            right: 4832.,
            bottom: 1920.,
        };
        let angle = 119_f32.to_radians();
        let (sin, cos) = angle.sin_cos();
        let mut motion = SimEntity::new(
            4561.473_6,
            1616.270_3,
            cos * 2.,
            sin * 2.,
            45.,
            e::TREE_ENEMY,
        );
        let mut behavior = Behavior::new(e::TREE_ENEMY, motion).unwrap();
        behavior.angle = angle;
        behavior.mutating_ms = 6050.;
        behavior.special_phase = 1;
        behavior.special_timer = 0.;
        let mut state = TreeState {
            x: motion.x,
            y: motion.y,
            radius: motion.radius,
            angle,
            base_speed: 2.,
            movement_time_ms: 6050.,
            shaking: true,
            shake_time_ms: 0.,
            time_since_shake_ms: 0.,
            vx: 0.,
            vy: 0.,
        };
        for tick in 1..=265 {
            behavior.prepare(&mut motion, &[]);
            let old = [motion.vx, motion.vy];
            motion.tick_normal(bounds);
            behavior.reflected(&motion, old, &[]);
            let shots = behavior.shots(&motion, &[]);
            let released = state.step(60., bounds);
            assert!((motion.x - state.x).abs() < 1e-4, "tick {tick} x");
            assert!((motion.y - state.y).abs() < 1e-4, "tick {tick} y");
            assert!((motion.vx - state.vx).abs() < 1e-5, "tick {tick} vx");
            assert!((motion.vy - state.vy).abs() < 1e-5, "tick {tick} vy");
            assert_eq!(!shots.is_empty(), released, "tick {tick} release");
            if released {
                assert_eq!(tick, 24);
                assert_eq!(shots[0].kind, e::LEAF_PROJECTILE);
                assert_eq!(shots[0].speed, LEAF_SPEED);
                assert_eq!(shots[0].radius, LEAF_RADIUS);
                assert_eq!(shots[0].life, LEAF_LIFETIME_TICKS);
            }
        }
        assert!(state.shaking, "241 non-shake ticks follow shake end");
        // Verify heading is never flipped by negative shake velocity.
        assert!((behavior.angle - angle).abs() < 1e-5);
    }
    #[test]
    fn void_crawler_matches_ancient_abyss_capture_cycle_and_recovery() {
        // Reduced from manual 60 Hz Ancient Abyss area 2 capture (entity 127 & 567).
        let observed_speeds: [f32; 22] = [
            2.500_000_0,
            2.499_957_6,
            2.499_678_5,
            2.498_645_2,
            2.495_865_5,
            2.489_711_8,
            2.477_763_6,
            2.456_646_2,
            2.421_875_1,
            2.367_694_6,
            2.286_920_9,
            2.170_781_9,
            2.008_759_4,
            1.788_429_9,
            1.495_306_1,
            1.112_677_7,
            0.621_452_9,
            0.0,
            0.0,
            0.0,
            0.625,
            0.625,
        ];
        for (phase, &expected) in observed_speeds.iter().enumerate() {
            let (speed, tp, tl) = void_crawler_cycle(2.5, phase as u32);
            assert!(
                (speed - expected).abs() < 2e-6,
                "phase {phase}: speed {speed} != {expected}"
            );
            if phase <= 17 {
                assert_eq!(tp, 0.);
                assert!((tl - (phase + 1) as f32 * 1000. / 60.).abs() < 1e-4);
            } else if phase == 18 {
                assert_eq!((tp, tl), (0., 0.));
            } else {
                assert!((tp - (phase - 18) as f32 * 1000. / 60.).abs() < 1e-4);
                assert_eq!(tl, 0.);
            }
        }
        assert_eq!(void_crawler_cycle(2.5, 36).0, 0.625);
        assert!((void_crawler_cycle(2.5, 36).1 - 300.).abs() < 1e-4);
        assert_eq!(void_crawler_cycle(2.5, 37), void_crawler_cycle(2.5, 0));

        // Crawler 567 post-wall-reflection heading recovery:
        // homed +0.025/tick for 6 ticks, then recovered -0.025/tick for 5 ticks
        // and stopped at home + 0.025 (full turn deadband).
        let home = std::f32::consts::PI - 111_f32.to_radians();
        let mut angle = home;
        for _ in 0..6 {
            angle = void_crawler_heading(angle, home, Some(-2.8_f32), 0.025);
        }
        assert!((angle - (home + 6. * 0.025)).abs() < 1e-5);
        for _ in 0..5 {
            angle = void_crawler_heading(angle, home, None, 0.025);
        }
        assert!((angle - (home + 0.025)).abs() < 1e-5);
        let settled = void_crawler_heading(angle, home, None, 0.025);
        assert!((settled - (home + 0.025)).abs() < 1e-5);
    }
}
