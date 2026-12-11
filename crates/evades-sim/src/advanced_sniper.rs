//! Targeted projectile variants from the authored reference.
use crate::{
    enemy_behavior::{Shot, Target},
    enemy_motion::SimEntity,
    proto::entity_type as e,
};
use serde_json::Value;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Emitter {
    kind: i32,
    interval: f32,
    remaining: f32,
    small: bool,
}
pub(crate) fn supports(kind: i32) -> bool {
    matches!(
        kind,
        e::LEAD_SNIPER_ENEMY
            | e::FORCE_SNIPER_A_ENEMY
            | e::FORCE_SNIPER_B_ENEMY
            | e::NINJA_STAR_SNIPER_ENEMY
            | e::PREDICTION_SNIPER_ENEMY
            | e::TRISNIPER_ENEMY
            | e::MULTISNIPER_ENEMY
            | e::WIND_SNIPER_ENEMY
    )
}
impl Emitter {
    pub fn new(kind: i32, v: &Value, random: f32) -> Self {
        let interval = v["release_interval"]
            .as_f64()
            .or_else(|| v["recharge"].as_f64())
            .unwrap_or(if kind == e::NINJA_STAR_SNIPER_ENEMY {
                4500.
            } else {
                3000.
            }) as f32;
        let interval = interval.max(1.);
        let remaining = v["release_time"]
            .as_f64()
            .map_or((random * interval).floor() + 1., |x| x as f32)
            .max(1.);
        Self {
            kind,
            interval,
            remaining,
            small: v["small_bullets"].as_bool().unwrap_or(false),
        }
    }
    pub fn tick(
        &mut self,
        m: &SimEntity,
        targets: &[Target],
        velocities: &[[f32; 2]],
    ) -> Vec<Shot> {
        if self.remaining > 0. {
            self.remaining = (self.remaining - 1000. / 60.).max(0.);
            return vec![];
        }
        let (kind, speed, divisor, range, distance) = match self.kind {
            e::LEAD_SNIPER_ENEMY => (e::LEAD_SNIPER_PROJECTILE, 5., 1.5, 600., 1080.),
            e::FORCE_SNIPER_A_ENEMY => (e::FORCE_SNIPER_A_PROJECTILE, 6., 2., 600., 1080.),
            e::FORCE_SNIPER_B_ENEMY => (e::FORCE_SNIPER_B_PROJECTILE, 6., 2., 600., 1080.),
            e::NINJA_STAR_SNIPER_ENEMY => (
                e::NINJA_STAR_SNIPER_PROJECTILE,
                4.,
                if self.small { 3. } else { 2. },
                600.,
                2080.,
            ),
            e::PREDICTION_SNIPER_ENEMY => (e::PREDICTION_SNIPER_PROJECTILE, 5.5, 2., 600., 2080.),
            e::TRISNIPER_ENEMY => (e::TRISNIPER_PROJECTILE, 5., 2., 600., 1040.),
            e::MULTISNIPER_ENEMY => (e::MULTISNIPER_PROJECTILE, 5., 16. / 7., 400., 600.),
            e::WIND_SNIPER_ENEMY => (e::WIND_SNIPER_PROJECTILE, 3.5, 1.25, 600., 2080.),
            _ => return vec![],
        };
        let mut candidates: Vec<_> = targets
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let d = (t.position[0] - m.x).hypot(t.position[1] - m.y);
                (t.detectable && d <= range).then_some((i, t, d))
            })
            .collect();
        candidates.sort_by(|a, b| a.2.total_cmp(&b.2));
        if self.kind != e::MULTISNIPER_ENEMY {
            candidates.truncate(1);
        }
        let mut result = vec![];
        for (i, t, _) in candidates {
            let mut angle = (t.position[1] - m.y).atan2(t.position[0] - m.x);
            if self.kind == e::PREDICTION_SNIPER_ENEMY {
                let Some(a) = intercept(
                    [m.x, m.y],
                    t.position,
                    velocities.get(i).copied().unwrap_or([0., 0.]),
                    speed,
                ) else {
                    continue;
                };
                angle = a;
            }
            let shot = Shot {
                kind,
                position: [m.x, m.y],
                angle,
                speed,
                radius: m.radius / divisor,
                life: (distance / speed).ceil() as u32,
            };
            result.push(shot);
            if self.kind == e::NINJA_STAR_SNIPER_ENEMY {
                for side in [-1., 1.] {
                    result.push(Shot {
                        angle: angle + side * std::f32::consts::PI / 9.,
                        ..shot
                    });
                }
            }
            if self.kind == e::TRISNIPER_ENEMY {
                for side in [-1., 1.] {
                    let a = angle + side * std::f32::consts::FRAC_PI_2;
                    result.push(Shot {
                        position: [m.x + a.cos() * m.radius / 2., m.y + a.sin() * m.radius / 2.],
                        angle: angle + side * std::f32::consts::PI / 24.,
                        radius: m.radius * 3. / 8.,
                        ..shot
                    });
                }
            }
        }
        if !result.is_empty() {
            self.remaining = self.interval;
        }
        result
    }
}
fn intercept(origin: [f32; 2], mut target: [f32; 2], v: [f32; 2], speed: f32) -> Option<f32> {
    let mut reach = 0.;
    while reach < 2080. {
        let d = (target[0] - origin[0]).hypot(target[1] - origin[1]);
        if d < reach {
            return Some((target[1] - origin[1]).atan2(target[0] - origin[0]));
        }
        reach += speed;
        target[0] += v[0];
        target[1] += v[1];
        if (target[0] - origin[0]).hypot(target[1] - origin[1]) - d > speed {
            return None;
        }
    }
    None
}
#[derive(Default)]
pub(crate) struct LeadDash {
    speed: f64,
    direction: [f64; 2],
    moving: bool,
    accelerating: bool,
    stepped: bool,
}
impl LeadDash {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn tick(&mut self, input: [f64; 2], base: f64) -> [f64; 2] {
        if self.moving {
            if self.accelerating {
                if self.speed < base * 2. {
                    self.speed += 7.5 * base / 60.;
                } else {
                    self.speed = base * 2.;
                    self.accelerating = false;
                }
            } else if self.speed > 0. {
                self.speed = (self.speed - 30. * base / 60.).max(0.);
            } else {
                self.reset();
            }
        }
        if !self.moving && input != [0., 0.] {
            self.moving = true;
            self.direction = input;
            self.accelerating = true;
        }
        let speed = if self.stepped { self.speed } else { base };
        self.stepped = self.moving && speed > 0.;
        [
            self.direction[0] * speed / 60.,
            self.direction[1] * speed / 60.,
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ninja_fires_three_angles() {
        let mut e = Emitter::new(
            e::NINJA_STAR_SNIPER_ENEMY,
            &serde_json::json!({"release_time":1}),
            0.,
        );
        let m = SimEntity::new(0., 0., 0., 0., 30., e::NINJA_STAR_SNIPER_ENEMY);
        let targets = [Target {
            position: [100., 0.],
            detectable: true,
        }];
        assert!(e.tick(&m, &targets, &[]).is_empty());
        let s = e.tick(&m, &targets, &[]);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].angle, 0.);
        assert!((s[1].angle + std::f32::consts::PI / 9.).abs() < 1e-6);
        assert_eq!(s[0].radius, 15.);
    }
    #[test]
    fn prediction_leads_moving_target() {
        let a = intercept([0., 0.], [100., 0.], [0., 2.], 5.5).unwrap();
        assert!(a > 0.3 && a < 0.5);
        assert!(intercept([0., 0.], [100., 0.], [6., 0.], 5.5).is_none());
    }
}
