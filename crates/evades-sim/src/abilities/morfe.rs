//! Shared measured projectile model. Spawn offset/lifetime remain inferred.
use crate::{
    enemy_motion::{Bounds, SimEntity},
    proto::entity_type,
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
    pub fn step(&mut self, bounds: Bounds) -> Option<[f32; 2]> {
        if self.remaining <= 0. {
            return None;
        }
        let fraction = (self.remaining / (SPEED / HZ)).clamp(0., 1.);
        let (vx, vy) = (self.motion.vx, self.motion.vy);
        self.motion.vx *= fraction;
        self.motion.vy *= fraction;
        self.motion.tick_normal(bounds);
        self.motion.vx = vx.abs().copysign(self.motion.vx);
        self.motion.vy = vy.abs().copysign(self.motion.vy);
        self.remaining = (self.remaining - SPEED / HZ).max(0.);
        Some([self.motion.x, self.motion.y])
    }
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
}
