//! Cyber Castle encounter state, using authored wave recipes and phase thresholds.
//! Local deterministic implementation; account rewards and exact legacy timing
//! are separate from arena support.
use crate::{
    enemy_behavior::{Shot, Target},
    proto::entity_type as e,
};

#[derive(Clone, Copy)]
pub(crate) struct Child {
    pub kind: i32,
    pub radius: f32,
    pub speed: f32,
    pub aura: Option<f32>,
    pub angle: f32,
    pub offset: [f32; 2],
}
pub(crate) struct Encounter {
    pub kind: i32,
    pub id: u8,
    pub health: f32,
    pub max_health: f32,
    pub home: [f32; 2],
    pub radius: f32,
    pub pinned: bool,
    pub shielded: bool,
    pub phase: u8,
    pub hard: bool,
    pub clear_phase: bool,
    wave: u32,
    wait: u32,
    shield_ticks: u32,
    growing: bool,
    angle: f32,
    shot_wait: u32,
    attack_wait: u32,
    rng: u32,
}
pub(crate) fn is_boss(k: i32) -> bool {
    matches!(
        k,
        e::AIBOT_ENEMY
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
    )
}
impl Encounter {
    pub fn new(kind: i32, home: [f32; 2], hard: bool, seed: u32) -> Self {
        let id = match kind {
            e::AIBOT_ENEMY => 1,
            e::WABOT_ENEMY => 2,
            e::EABOT_ENEMY => 3,
            e::FIBOT_ENEMY => 4,
            e::CYBOT_ENEMY => {
                if hard {
                    12
                } else {
                    5
                }
            }
            e::ICBOT_ENEMY => 6,
            e::ELBOT_ENEMY => 7,
            e::PLBOT_ENEMY => 8,
            e::MEBOT_ENEMY => 9,
            e::LIBOT_ENEMY => 10,
            e::DABOT_ENEMY => 11,
            _ => 0,
        };
        let hp = match id {
            0 => 100.,
            1..=4 => 400.,
            5 | 12 => 900.,
            _ => 500.,
        };
        Self {
            kind,
            id,
            health: hp,
            max_health: hp,
            home,
            radius: if kind == e::CYBOT_ENEMY { 1. } else { 180. },
            pinned: kind == e::CYBOT_ENEMY,
            shielded: hard && kind == e::CYBOT_ENEMY,
            phase: 1,
            hard,
            clear_phase: false,
            wave: 0,
            wait: if kind == e::CYBOT_ENEMY {
                3
            } else if kind == e::LIBOT_ENEMY {
                120
            } else {
                60
            },
            shield_ticks: 1800,
            growing: true,
            angle: 0.,
            shot_wait: 180,
            attack_wait: 180,
            rng: seed | 1,
        }
    }
    fn random(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x as f32 / u32::MAX as f32
    }
    fn child(&mut self, k: i32, r: f32, s: f32, a: Option<f32>) -> Child {
        Child {
            kind: k,
            radius: r,
            speed: s / 60.,
            aura: a,
            angle: self.random() * std::f32::consts::TAU,
            offset: [0., 0.],
        }
    }
    pub fn tick(
        &mut self,
        occupied: bool,
        active: bool,
        near: bool,
        guardians: usize,
    ) -> Vec<Child> {
        let mut out = Vec::new();
        if !occupied || self.health <= 0. {
            return out;
        }
        self.clear_phase = false;
        if self.kind == e::CYBOT_ENEMY {
            let phase = if self.health >= 882. {
                1
            } else if self.health >= 270. {
                2
            } else {
                3
            };
            if phase != self.phase {
                self.phase = phase;
                self.wave = 0;
                self.wait = 3;
                self.clear_phase = true;
            }
            if phase == 1 {
                self.radius = if self.growing {
                    (self.radius + 255. / 60.).min(850.)
                } else {
                    (self.radius - 21. / 60.).max(1.)
                };
                if self.radius >= 850. {
                    self.growing = false;
                } else if self.radius <= 1. {
                    self.growing = true;
                }
                self.shield_ticks = self.shield_ticks.saturating_sub(1);
            } else {
                self.radius = (self.radius + 255. / 60.).min(if phase == 2 { 565. } else { 850. });
            }
            let limit = match (phase, self.hard) {
                (1, _) => 50,
                (2, true) => 17,
                (2, false) => 25,
                (_, true) => 35,
                _ => 18,
            };
            self.pinned = self.wave < limit || phase == 3;
            self.shielded = self.hard
                && ((phase == 1 && self.shield_ticks > 0)
                    || (phase == 2 && (self.wave == 0 || guardians > 0)));
            if phase == 3 && active {
                self.health -= 5.4 / 60.;
            }
            if !self.pinned && !self.shielded && near {
                self.health -= 13.5 / 60.;
            }
            self.wait = self.wait.saturating_sub(1);
            if self.wave >= limit || self.wait > 0 {
                return out;
            }
            let mut add = |k, r, s: f32, a, angle, offset| {
                out.push(Child {
                    kind: k,
                    radius: r,
                    speed: s / 60.,
                    aura: a,
                    angle,
                    offset,
                })
            };
            match phase {
                1 => {
                    add(
                        e::NORMAL_ENEMY,
                        15.,
                        if self.hard { 225. } else { 180. },
                        None,
                        self.angle,
                        [0., 0.],
                    );
                    self.angle += 28.8f32.to_radians();
                }
                2 => {
                    for k in [e::SLOWING_ENEMY, e::DRAINING_ENEMY, e::TOXIC_ENEMY]
                        .into_iter()
                        .take(if self.hard { 3 } else { 2 })
                    {
                        add(
                            k,
                            if self.hard { 5. } else { 4. },
                            300.,
                            Some(50.),
                            self.angle,
                            [0., 0.],
                        );
                        self.angle += 190f32.to_radians();
                    }
                    if self.hard && self.wave == 0 {
                        for offset in [[-528., -528.], [-528., 538.], [528., -528.], [528., 538.]] {
                            add(e::RING_SNIPER_ENEMY, 24., 0., None, 0., offset);
                        }
                    }
                }
                _ => {
                    for k in if self.hard {
                        vec![e::CYBOT_RING_PROJECTILE; 2]
                    } else {
                        vec![e::IMMUNE_ENEMY, e::CORROSIVE_ENEMY, e::INFECTIOUS_ENEMY]
                    } {
                        add(k, 40., 180., None, self.angle, [0., 0.]);
                        self.angle += 130f32.to_radians();
                    }
                }
            }
            self.wave += 1;
            self.wait = if phase == 3 { 12 } else { 3 };
            return out;
        }
        if near {
            self.health -= 13.5 / 60.;
        }
        if self.health <= 0. || self.id == 0 {
            return out;
        }
        self.wait = self.wait.saturating_sub(1);
        let limit = match self.id {
            1 => 4,
            2 => 5,
            3 | 4 => 6,
            6 | 7 | 9 | 10 => 4,
            8 => 8,
            11 => 5,
            _ => 0,
        };
        if self.wave >= limit || self.wait > 0 {
            return out;
        }
        let wave = self.wave;
        let boss_id = self.id;
        let mut add = |k, n, r, s, a| {
            for _ in 0..n {
                out.push(self.child(k, r, s, a));
            }
        };
        match boss_id {
            1 => {
                add(e::WIND_GHOST_ENEMY, 1, 54., 30., None);
                add(e::REPELLING_GHOST_ENEMY, 1, 90., 180., None);
                add(e::DISABLING_GHOST_ENEMY, 1, 72., 195., None);
                add(e::WIND_SNIPER_ENEMY, 1, 30., 600., None);
            }
            2 => {
                add(e::LIQUID_ENEMY, 1, 18., 90., None);
                add(e::FREEZING_ENEMY, 1, 3., 300., None);
                add(e::ICICLE_ENEMY, 1, 30., 360., None);
                add(e::SNOWMAN_ENEMY, 1, 15., 360., None);
            }
            3 => {
                add(e::SAND_ENEMY, 1, 18., 150., None);
                add(e::SANDROCK_ENEMY, 1, 24., 450., None);
                add(e::QUICKSAND_ENEMY, 1, 8., 300., Some(100.));
                add(e::CRUMBLING_ENEMY, 1, 30., 300., None);
            }
            4 => {
                add(e::FIRE_TRAIL_ENEMY, 1, 30., 150., None);
                add(e::LAVA_ENEMY, 1, 12., 120., None);
                add(e::LUNGING_ENEMY, 1, 24., 450., None);
                add(e::SIZING_ENEMY, 1, 18., 360., None);
            }
            6 => {
                add(e::ICE_SNIPER_ENEMY, 1, 18., 90., None);
                add(e::ICE_GHOST_ENEMY, 4, 18., 90., None);
                add(e::FREEZING_ENEMY, 1, 18., 150., Some(120.));
                add(e::SNOWMAN_ENEMY, 4, 6., 180., None);
            }
            7 => {
                add(e::SPARKING_ENEMY, 2, 18., 180., None);
                add(e::THUNDERBOLT_ENEMY, 2, 75., 300., None);
                add(e::STATIC_ENEMY, 5, 24., 90., None);
            }
            8 => {
                if wave < 6 {
                    add(e::FLOWER_ENEMY, 1, 32., 150., None);
                }
                add(e::SEEDLING_ENEMY, 1, 12., 210., None);
                add(
                    e::CORROSIVE_ENEMY,
                    2,
                    if wave % 2 == 0 { 18. } else { 12. },
                    90.,
                    None,
                );
                add(
                    e::CACTUS_ENEMY,
                    1,
                    if wave % 2 == 0 { 40. } else { 60. },
                    0.,
                    None,
                );
                if wave == 7 {
                    add(e::SEEDLING_ENEMY, 1, 36., 210., None);
                }
            }
            9 => {
                if wave == 0 {
                    add(e::SWITCH_ENEMY, 8, 40., 150., None);
                } else {
                    add(e::IMMUNE_ENEMY, 3, 18., 90., None);
                    add(e::IMMUNE_ENEMY, 1, 30., 90., None);
                    add(e::SNIPER_ENEMY, 1, 24., 150., None);
                }
                if wave % 2 == 1 {
                    add(e::RADIATING_BULLETS_ENEMY, 1, 12., 180., None);
                }
            }
            10 => {
                if wave == 3 {
                    add(e::DASHER_ENEMY, 11, 24., 240., None);
                } else {
                    add(e::NORMAL_ENEMY, 4, 12., 180., None);
                    add(
                        e::SLOWING_ENEMY,
                        8,
                        12.,
                        90.,
                        Some(150. + 16. * wave as f32),
                    );
                    add(
                        e::DRAINING_ENEMY,
                        2,
                        12.,
                        120.,
                        Some(150. + 16. * wave as f32),
                    );
                }
            }
            11 => {
                add(e::GRAVITY_ENEMY, 2, 18., 30., None);
                add(e::REPELLING_ENEMY, 2, 18., 30., None);
                if wave == 0 {
                    add(e::TELEPORTING_ENEMY, 10, 18., 68.57143, None);
                }
            }
            _ => {}
        }
        self.wave += 1;
        self.wait = if self.id == 10 { 120 } else { 60 };
        out
    }
    pub fn attack(&mut self, count: usize) -> Option<u8> {
        if !(1..=4).contains(&self.id) || count == 0 {
            return None;
        }
        self.attack_wait = self.attack_wait.saturating_sub(1);
        if self.attack_wait > 0 || self.random() <= 0.75 {
            return None;
        }
        self.attack_wait = (720 / count as u32).max(1);
        Some(self.id)
    }
    pub fn shot(&mut self, p: [f32; 2], targets: &[Target]) -> Option<Shot> {
        let (kind, speed, radius, wait) = match self.id {
            0 => (e::RING_SNIPER_PROJECTILE, 1.5, 24., 300),
            6 => (e::ICE_SNIPER_PROJECTILE, 8., 30., 180),
            7 => (e::ELBOT_PROJECTILE, 12., 30., 120),
            8 => (e::CORROSIVE_SNIPER_PROJECTILE, 5., 36., 180),
            9 => (e::SNIPER_PROJECTILE, 5., 18., 180),
            10 => (e::LIBOT_PROJECTILE, 8., 30., 180),
            11 => (e::DABOT_PROJECTILE, 8., 30., 180),
            _ => return None,
        };
        self.shot_wait = self.shot_wait.saturating_sub(1);
        if self.shot_wait > 0 {
            return None;
        }
        let t = targets.iter().filter(|t| t.detectable).min_by(|a, b| {
            (a.position[0] - p[0])
                .hypot(a.position[1] - p[1])
                .total_cmp(&(b.position[0] - p[0]).hypot(b.position[1] - p[1]))
        })?;
        self.shot_wait = wait;
        Some(Shot {
            kind,
            position: p,
            angle: (t.position[1] - p[1]).atan2(t.position[0] - p[0]),
            speed,
            radius,
            life: 600,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn air_wave_and_proximity_damage() {
        let mut b = Encounter::new(e::AIBOT_ENEMY, [0., 0.], false, 1);
        let mut n = 0;
        for _ in 0..240 {
            n += b.tick(true, true, true, 0).len();
        }
        assert_eq!(n, 16);
        assert!((b.health - 346.).abs() < 0.01);
    }
    #[test]
    fn cybot_pins_until_first_wave_limit() {
        let mut b = Encounter::new(e::CYBOT_ENEMY, [0., 0.], false, 1);
        let mut n = 0;
        for _ in 0..150 {
            n += b.tick(true, true, true, 0).len();
        }
        assert_eq!(n, 50);
        assert_eq!(b.health, 900.);
        b.tick(true, true, true, 0);
        assert!(!b.pinned);
        assert!(b.health < 900.);
    }
}

/// Local run progress gates use the authored boss IDs, not account-wide unlocks.
pub(crate) fn gate(requirement: &str, defeated: u16) -> Option<bool> {
    let (name, positive) = if let Some(n) = requirement.strip_suffix("_not_defeated") {
        (n, false)
    } else {
        (requirement.strip_suffix("_defeated")?, true)
    };
    let id = match name {
        "aibot" => 1,
        "wabot" => 2,
        "eabot" => 3,
        "fibot" => 4,
        "cybot" => 5,
        "icbot" => 6,
        "elbot" => 7,
        "plbot" => 8,
        "mebot" => 9,
        "libot" => 10,
        "dabot" => 11,
        "cybot_hard_mode" => 12,
        _ => return None,
    };
    Some((defeated & (1u16 << (id - 1)) != 0) == positive)
}
