//! Authored Frost Giant emitter, from the bridge reference's
//! FrostGiantEnemy and frost_giant_projectiles definitions.
use crate::{enemy_behavior::Shot, proto::entity_type};
use serde_json::Value;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pattern {
    None,
    Spiral,
    TwinSpiral,
    QuadSpiral,
    Cone,
    TwinCone,
    ConeEdges,
    Twin,
    SingleBig,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Emitter {
    pattern: Pattern,
    initial_angle: f32,
    angle: f32,
    turn: f32,
    initial_turn: f32,
    acceleration: f32,
    direction: f32,
    cone: f32,
    interval: f32,
    initial_interval: f32,
    cooldown: f32,
    shot_acceleration: f32,
    pause_interval: f32,
    pause_left: f32,
    pause_duration: f32,
    pause_remaining: f32,
    radius: f32,
    speed: f32,
    duration: f32,
    pub immune: bool,
}

impl Emitter {
    pub fn new(spawn: &Value, angle: f32) -> Result<Self, String> {
        let get = |key: &str, default: f32| spawn[key].as_f64().map_or(default, |v| v as f32);
        let pattern = match spawn["pattern"].as_str().unwrap_or("None") {
            "None" => Pattern::None,
            "Spiral" => Pattern::Spiral,
            "TwinSpiral" => Pattern::TwinSpiral,
            "QuadSpiral" => Pattern::QuadSpiral,
            "Cone" => Pattern::Cone,
            "TwinCone" => Pattern::TwinCone,
            "ConeEdges" => Pattern::ConeEdges,
            "Twin" => Pattern::Twin,
            "SingleBig" => Pattern::SingleBig,
            _ => return Err("unsupported Frost Giant pattern".into()),
        };
        let turn = get("turn_speed", 60.).to_radians() / 30.;
        let interval = get("shot_interval", 200.);
        let pause_interval = get("pause_interval", 0.);
        let pause_duration = get("pause_duration", 0.);
        Ok(Self {
            pattern,
            initial_angle: angle,
            angle,
            turn,
            initial_turn: turn,
            acceleration: get("turn_acceleration", 0.).to_radians() / 30.,
            direction: get("direction", 1.),
            cone: get("cone_angle", 45.).to_radians(),
            interval,
            initial_interval: interval,
            cooldown: interval,
            shot_acceleration: get("shot_acceleration", 0.),
            pause_interval,
            pause_left: pause_interval,
            pause_duration,
            pause_remaining: pause_duration,
            radius: get("projectile_radius", 10.),
            speed: get("projectile_speed", 120.),
            duration: get("projectile_duration", 4000.),
            immune: spawn["immune"].as_bool().unwrap_or(true),
        })
    }

    pub fn movement_angle(&self) -> Option<f32> {
        (self.pattern == Pattern::None).then_some((self.angle + self.turn / 60.).rem_euclid(TAU))
    }

    pub fn tick(&mut self, mut position: [f32; 2]) -> Vec<Shot> {
        const MS: f32 = 1000. / 60.;
        self.angle += self.turn * 0.5 * self.direction;
        self.interval -= self.shot_acceleration / 60.;
        self.turn += self.acceleration * 0.5;
        let moved = (self.initial_angle - self.angle + PI).rem_euclid(TAU) - PI;
        if matches!(self.pattern, Pattern::Cone | Pattern::TwinCone) && moved.abs() >= self.cone {
            self.angle = self.initial_angle + self.cone * self.direction;
            self.direction = -self.direction;
        }
        if self.pattern == Pattern::None {
            return Vec::new();
        }
        if self.pause_interval != 0. {
            if self.pause_left <= 0. {
                self.interval = self.initial_interval;
                self.turn = self.initial_turn;
                self.pause_remaining -= MS;
                if self.pause_remaining < 0. {
                    self.pause_left = self.pause_interval;
                    self.pause_remaining = self.pause_duration;
                }
                return Vec::new();
            }
            self.pause_left -= MS;
        }
        self.cooldown -= MS;
        if self.cooldown >= 0. {
            return Vec::new();
        }
        self.cooldown = self.interval;
        let angles = match self.pattern {
            Pattern::None => unreachable!(),
            Pattern::Spiral | Pattern::Cone => vec![self.angle],
            Pattern::TwinSpiral => vec![self.angle, self.angle + PI],
            Pattern::QuadSpiral => (0..4).map(|i| self.angle + i as f32 * PI / 2.).collect(),
            Pattern::TwinCone => vec![self.initial_angle + moved, self.initial_angle - moved],
            Pattern::ConeEdges => vec![self.angle + self.cone, self.angle - self.cone],
            Pattern::Twin => {
                self.direction = -self.direction;
                let a = self.initial_angle + PI / 2. * self.direction;
                position[0] += a.cos() * 15.;
                position[1] += a.sin() * 15.;
                vec![self.initial_angle]
            }
            Pattern::SingleBig => {
                position[0] += self.initial_angle.cos() * 15.;
                position[1] += self.initial_angle.sin() * 15.;
                vec![self.initial_angle]
            }
        };
        angles
            .into_iter()
            .map(|angle| Shot {
                kind: entity_type::FROST_GIANT_ICE_PROJECTILE,
                position,
                angle,
                speed: if self.pattern == Pattern::SingleBig {
                    2.
                } else {
                    self.speed / 60.
                },
                radius: if self.pattern == Pattern::SingleBig {
                    30.
                } else {
                    self.radius
                },
                life: (self.duration / MS).floor().max(1.) as u32,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn quad_spiral_emits_four_perpendicular_projectiles() {
        let mut emitter = Emitter::new(
            &json!({"pattern":"QuadSpiral","turn_speed":0,"shot_interval":50}),
            0.,
        )
        .unwrap();
        for _ in 0..2 {
            assert!(emitter.tick([100., 200.]).is_empty());
        }
        let mut shots = emitter.tick([100., 200.]);
        if shots.is_empty() {
            shots = emitter.tick([100., 200.]);
        }
        assert_eq!(shots.len(), 4);
        for (i, shot) in shots.iter().enumerate() {
            assert_eq!(shot.position, [100., 200.]);
            assert!((shot.angle - i as f32 * PI / 2.).abs() < 1e-5);
            assert_eq!(shot.speed, 2.);
            assert_eq!(shot.radius, 10.);
            assert_eq!(shot.life, 240);
        }
    }
    #[test]
    fn twin_alternates_lateral_spawn_offset() {
        let mut e = Emitter::new(
            &json!({"pattern":"Twin","shot_interval":1,"turn_speed":0}),
            0.,
        )
        .unwrap();
        let a = e.tick([100., 100.]);
        let b = e.tick([100., 100.]);
        assert_eq!(a[0].position, [100., 85.]);
        assert_eq!(b[0].position, [100., 115.]);
    }
}
