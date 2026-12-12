//! Shared measured projectile model. Reverse: first published offset 21,
//! 32 full 60 Hz movement steps (including the first), then removal.
//! Minimize: 41 full steps with the same geometry (legacy captures 2026-12-12).
use crate::{
    enemy_motion::{Bounds, SimEntity},
    proto::entity_type,
    world::World,
};

pub const SPEED: f32 = 660.;
pub const HZ: f32 = 60.;
pub const SPAWN: f32 = 10.;
pub const RADIUS: f32 = 11.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spell {
    Reverse,
    Minimize,
}
impl Spell {
    pub fn bounds(self, world: &World) -> Bounds {
        if world.has_area() {
            let a = &world.area;
            Bounds {
                left: a.x as f32,
                top: a.y as f32,
                right: (i64::from(a.x) + i64::from(a.width)) as f32,
                bottom: (i64::from(a.y) + i64::from(a.height)) as f32,
            }
        } else {
            crate::enemy_motion::zone_bounds(world)
        }
    }
    pub fn range(self) -> f32 {
        match self {
            Self::Reverse => 350.,
            Self::Minimize => 450.,
        }
    }
    pub fn entity_type(self) -> i32 {
        match self {
            Self::Reverse => entity_type::REVERSE_PROJECTILE,
            Self::Minimize => entity_type::MINIMIZE_PROJECTILE,
        }
    }
}
pub fn offsets(level: u32) -> Option<Vec<f32>> {
    if !(1..=5).contains(&level) {
        return None;
    }
    let step = if level == 1 {
        0.
    } else {
        (12. + 7.5 / (level - 1) as f32).to_radians()
    };
    Some(
        (0..(2 * level - 1))
            .map(|i| (i as f32 - (level - 1) as f32) * step)
            .collect(),
    )
}
#[derive(Clone, Copy, Debug)]
pub struct Projectile {
    pub motion: SimEntity,
    pub remaining: f32,
}
impl Projectile {
    pub fn new(origin: [f32; 2], angle: f32, spell: Spell, bounds: Bounds) -> Option<Self> {
        if !bounds.is_valid()
            || bounds.right - bounds.left <= 2. * RADIUS
            || bounds.bottom - bounds.top <= 2. * RADIUS
            || !angle.is_finite()
            || !origin.iter().all(|v| v.is_finite())
        {
            return None;
        }
        let (s, c) = angle.sin_cos();
        let motion = SimEntity::new(
            (origin[0] + c * SPAWN).clamp(bounds.left + RADIUS, bounds.right - RADIUS),
            (origin[1] + s * SPAWN).clamp(bounds.top + RADIUS, bounds.bottom - RADIUS),
            c * SPEED / HZ,
            s * SPEED / HZ,
            RADIUS,
            spell.entity_type(),
        );
        Some(Self {
            motion,
            remaining: spell.range(),
        })
    }
    /// Replay starts at the first published point, after the first movement.
    /// No measured point after the seed is used to correct the model.
    #[cfg(test)]
    fn from_first_observation(
        position: [f32; 2],
        angle: f32,
        spell: Spell,
        bounds: Bounds,
    ) -> Option<Self> {
        let mut p = Self::new(position, angle, spell, bounds)?;
        p.motion.x = position[0];
        p.motion.y = position[1];
        p.remaining -= SPEED / HZ;
        Some(p)
    }
    pub fn step(&mut self, bounds: Bounds) -> Option<[f32; 2]> {
        if self.remaining <= 0. {
            return None;
        }
        // Both legacy spells publish the last full movement tick.
        self.motion.tick_normal(bounds);
        self.remaining = (self.remaining - SPEED / HZ).max(0.);
        Some([self.motion.x, self.motion.y])
    }
}

pub const MINIMIZE_TICKS: u32 = 240;
pub const MINIMIZE_RADIUS: f32 = 0.5;
pub const MINIMIZE_SPEED: f32 = 0.25;

/// Measured recovery recurrence (also present in the Playtest source).
pub fn recover_multiplier(m: f32) -> f32 {
    (m + 0.0425 / HZ * (21. - 20. * m)).min(1.)
}

/// Pure effect state for ordinary enemies. Refresh semantics are from Playtest;
/// legacy repeated casts and movement-immune enemies are not measured.
#[derive(Clone, Copy, Debug)]
pub struct Minimized {
    pub ticks: u32,
    pub radius: f32,
    pub speed: f32,
}
impl Default for Minimized {
    fn default() -> Self {
        Self {
            ticks: 0,
            radius: 1.,
            speed: 1.,
        }
    }
}
impl Minimized {
    pub fn apply(&mut self) {
        self.ticks = MINIMIZE_TICKS;
        self.radius = self.radius.min(MINIMIZE_RADIUS);
        self.speed = self.speed.min(MINIMIZE_SPEED);
    }
    pub fn active(&self) -> bool {
        self.ticks > 0 || self.radius < 1. || self.speed < 1.
    }
    pub fn step(&mut self) {
        if self.ticks > 0 {
            self.ticks -= 1;
        } else {
            self.radius = recover_multiplier(self.radius);
            self.speed = recover_multiplier(self.speed);
        }
    }
}

pub fn tick_contact(projectile: [f32; 2], enemy: [f32; 2], radius: f32) -> bool {
    let dx = projectile[0] - enemy[0];
    let dy = projectile[1] - enemy[1];
    let contact = RADIUS + radius;
    radius.is_finite() && radius >= 0. && dx * dx + dy * dy <= contact * contact
}

/// Earliest swept relative-circle contact, shared by simulation and prediction.
pub fn circle_contact(a: [f32; 2], b: [f32; 2], radius: f32) -> Option<f32> {
    if !a.into_iter().chain(b).chain([radius]).all(f32::is_finite) || radius < 0. {
        return None;
    }
    let (x, y) = (f64::from(a[0]), f64::from(a[1]));
    let (dx, dy) = (f64::from(b[0]) - x, f64::from(b[1]) - y);
    let c = x * x + y * y - f64::from(radius).powi(2);
    if c <= 0. {
        return Some(0.);
    }
    let aa = dx * dx + dy * dy;
    let bb = x * dx + y * dy;
    let disc = bb * bb - aa * c;
    if aa == 0. || bb >= 0. || disc < 0. {
        return None;
    }
    let t = c / (-bb + disc.sqrt());
    (0. ..=1.).contains(&t).then_some(t as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measured_first_position_and_reflection() {
        let bounds = Bounds {
            left: 0.,
            top: 0.,
            right: 100.,
            bottom: 100.,
        };
        let mut p = Projectile::new([50., 50.], 0., Spell::Reverse, bounds).unwrap();
        assert_eq!(p.step(bounds), Some([71., 50.]));
        assert_eq!(p.step(bounds), Some([82., 50.]));
        assert_eq!(p.step(bounds), Some([89., 50.]));
        assert_eq!(p.step(bounds), Some([78., 50.]));
        assert_eq!(offsets(5).unwrap().len(), 9);
    }

    #[test]
    fn legacy_reverse_replays_all_four_captured_flights_and_removal() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/morfe_reverse_legacy.json"
        ))
        .unwrap();
        let number = |v: &serde_json::Value| v.as_f64().unwrap() as f32;
        let point = |v: &serde_json::Value| [number(&v[0]), number(&v[1])];
        for case in fixture["cases"].as_array().unwrap() {
            let b = &case["bounds"];
            let bounds = Bounds {
                left: number(&b[0]),
                top: number(&b[1]),
                right: number(&b[2]),
                bottom: number(&b[3]),
            };
            let angle = number(&case["heading_from_first_displacement"]);
            let mut cast = Projectile::new(
                point(&case["owner_at_first"]),
                angle,
                Spell::Reverse,
                bounds,
            )
            .unwrap();
            let samples = case["points"].as_array().unwrap();
            let mut replay = Projectile::from_first_observation(
                point(&samples[0]["xy"]),
                angle,
                Spell::Reverse,
                bounds,
            )
            .unwrap();
            for (i, sample) in samples.iter().enumerate() {
                assert_eq!(sample["tick"].as_u64().unwrap() as usize, i);
                let observed = point(&sample["xy"]);
                let forecast = cast.step(bounds).unwrap();
                let locked = if i == 0 {
                    point(&samples[0]["xy"])
                } else {
                    replay.step(bounds).unwrap()
                };
                for predicted in [forecast, locked] {
                    let error = (predicted[0] - observed[0]).hypot(predicted[1] - observed[1]);
                    assert!(error < 0.02, "{} tick {i}: {error}", case["source"]);
                }
            }
            assert_eq!(
                case["removal_tick"].as_u64().unwrap() as usize,
                samples.len()
            );
            assert!(cast.step(bounds).is_none());
            assert!(replay.step(bounds).is_none());
        }
    }

    #[test]
    fn legacy_minimize_replays_both_flights_and_recovery() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/morfe_minimize_legacy.json"
        ))
        .unwrap();
        let number = |v: &serde_json::Value| v.as_f64().unwrap() as f32;
        let point = |v: &serde_json::Value| [number(&v[0]), number(&v[1])];
        for case in fixture["cases"].as_array().unwrap() {
            let b = &case["bounds"];
            let bounds = Bounds {
                left: number(&b[0]),
                top: number(&b[1]),
                right: number(&b[2]),
                bottom: number(&b[3]),
            };
            let angle = number(&case["heading_from_first_displacement"]);
            let samples = case["points"].as_array().unwrap();
            let mut cast = Projectile::new(
                point(&case["owner_at_first"]),
                angle,
                Spell::Minimize,
                bounds,
            )
            .unwrap();
            let mut replay = Projectile::from_first_observation(
                point(&samples[0]["xy"]),
                angle,
                Spell::Minimize,
                bounds,
            )
            .unwrap();
            for (i, sample) in samples.iter().enumerate() {
                assert_eq!(sample["tick"].as_u64().unwrap() as usize, i);
                let observed = point(&sample["xy"]);
                let locked = if i == 0 {
                    observed
                } else {
                    replay.step(bounds).unwrap()
                };
                for predicted in [cast.step(bounds).unwrap(), locked] {
                    let error = (predicted[0] - observed[0]).hypot(predicted[1] - observed[1]);
                    assert!(error < 0.02, "{} tick {i}: {error}", case["source"]);
                }
            }
            assert_eq!(samples.len(), 41);
            assert_eq!(case["removal_tick"].as_u64().unwrap(), 41);
            assert!(cast.step(bounds).is_none() && replay.step(bounds).is_none());
        }
        let mut effect = Minimized::default();
        effect.apply();
        let mut last_tick = 0;
        for sample in fixture["effect"].as_array().unwrap() {
            let tick = sample["tick"].as_u64().unwrap();
            for _ in last_tick..tick {
                effect.step();
            }
            last_tick = tick;
            assert!(
                (18. * effect.radius - number(&sample["radius"])).abs() < 0.0001,
                "radius tick {tick}"
            );
            if let Some(speed) = sample["speed"].as_f64() {
                // The legacy velocity field leads displacement by one tick during recovery.
                let mut wire = effect;
                wire.step();
                assert!(
                    (2.5 * wire.speed - speed as f32).abs() < 0.0001,
                    "speed tick {tick}"
                );
            }
        }
        for _ in 0..600 {
            effect.step();
        }
        assert!(!effect.active());
    }
}
