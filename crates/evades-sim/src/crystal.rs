//! Local compound crystal shapes, derived from the authored wall/emitter
//! reference. The image-name markers identify our own flattened wire geometry.
use crate::{
    enemy_behavior::Target,
    enemy_motion::Bounds,
    proto::{Entity, entity_type},
};
use serde_json::Value;
const DT: f32 = 1000. / 60.;
#[derive(Clone, Copy)]
struct Rng(u32);
impl Rng {
    fn unit(&mut self) -> f32 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x as f32 / u32::MAX as f32
    }
}
fn number(v: &Value, k: &str, default: f32) -> f32 {
    v[k].as_f64()
        .filter(|x| x.is_finite())
        .map_or(default, |x| x as f32)
}
fn integer(v: &Value, k: &str, default: u64, max: u64) -> usize {
    v[k].as_u64().unwrap_or(default).clamp(1, max) as usize
}
#[derive(Clone, Copy)]
struct Node {
    position: [f32; 2],
    radius: f32,
    start: f32,
    parent: usize,
}
pub(crate) struct Wall {
    nodes: Vec<Node>,
    current: Vec<[f32; 4]>,
    elapsed: f32,
    duration: f32,
    delay: f32,
}
impl Wall {
    pub fn new(v: &Value, angle: f32, seed: u32) -> Self {
        let mut rng = Rng(v["seed"].as_u64().map_or(seed, |x| x as u32));
        let count = integer(v, "node_count", 15, 20);
        let trunk = integer(v, "branch_after_nodes", 3, count as u64);
        let branches = integer(v, "branch_parallel", 3, 20);
        let duration = number(v, "growth_duration", 600.).max(1.);
        let interval = number(v, "growth_interval", 600.).max(duration);
        let branch = number(v, "branch_angle_offset", 30. + rng.unit() * 40.).to_radians();
        let mut nodes = vec![Node {
            position: [0., 0.],
            radius: number(v, "root_radius", 24.).max(0.),
            start: 0.,
            parent: 0,
        }];
        let mut append = |nodes: &mut Vec<Node>, parent: usize, angle: f32, start: f32| {
            let p = nodes[parent];
            let a = angle + (rng.unit() * 2. - 1.) * number(v, "branch_variance", 0.6);
            let radius = (number(v, "node_radius_min", 20.)
                + rng.unit()
                    * (number(v, "node_radius_max", 30.) - number(v, "node_radius_min", 20.)))
            .max(0.);
            let overlap = number(v, "node_distance_min", 1.)
                + rng.unit()
                    * (number(v, "node_distance_max", 3.) - number(v, "node_distance_min", 1.));
            let d = (p.radius + radius - overlap).max(0.);
            nodes.push(Node {
                position: [p.position[0] + a.cos() * d, p.position[1] + a.sin() * d],
                radius,
                start,
                parent,
            });
        };
        for i in 1..trunk {
            append(&mut nodes, i - 1, angle, i as f32 * interval);
        }
        let remaining = count - trunk;
        if remaining > 0 && branches > 1 {
            let mut tips = vec![trunk - 1; branches.min(remaining)];
            for i in 0..remaining {
                let j = i % tips.len();
                let a = angle - branch + j as f32 * 2. * branch / (branches - 1) as f32;
                append(
                    &mut nodes,
                    tips[j],
                    a,
                    (trunk + i / tips.len()) as f32 * interval,
                );
                tips[j] = nodes.len() - 1;
            }
        }
        let current = vec![[0.; 4]; nodes.len()];
        Self {
            nodes,
            current,
            elapsed: 0.,
            duration,
            delay: number(v, "harmful_delay", 500.).max(0.),
        }
    }
    pub fn tick(&mut self, state: &mut Entity) {
        self.elapsed += DT;
        for (i, n) in self.nodes.iter().enumerate() {
            let age = self.elapsed - n.start;
            let r = n.radius * (age / self.duration).clamp(0., 1.);
            let mut xy = [0., 0.];
            if i > 0 {
                let p = self.nodes[n.parent];
                let cur = self.current[n.parent];
                let dx = n.position[0] - p.position[0];
                let dy = n.position[1] - p.position[1];
                let d = dx.hypot(dy);
                let distance = (cur[2] + r - (p.radius + n.radius - d)).max(0.);
                xy = [cur[0], cur[1]];
                if d > 0. {
                    xy[0] += dx / d * distance;
                    xy[1] += dy / d * distance;
                }
            }
            self.current[i] = [
                xy[0],
                xy[1],
                r,
                if age >= self.duration + self.delay {
                    1.
                } else {
                    0.
                },
            ];
        }
        state.image_name = "local_crystal_wall".into();
        state.crystal_wall_nodes = self.current.iter().flatten().copied().collect();
        state.crystal_wall_count = self.current.len() as i32;
        state.radius = 0.;
        state.set(Entity::FIELD_IMAGE_NAME);
        state.set(Entity::FIELD_CRYSTAL_WALL_NODES);
        state.set(Entity::FIELD_CRYSTAL_WALL_COUNT);
    }
    pub fn hit(&self, origin: [f32; 2], p: [f32; 2], radius: f32) -> bool {
        self.current.iter().any(|n| {
            n[3] > 0. && (p[0] - origin[0] - n[0]).hypot(p[1] - origin[1] - n[1]) < radius + n[2]
        })
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Emitter {
    ghost: bool,
    count: usize,
    points: usize,
    interval: f32,
    remaining: f32,
    growth: f32,
    delay: f32,
    linger: f32,
    thickness: f32,
    length: f32,
    stop: f32,
    turn: f32,
    variance: f32,
    homing: bool,
    rng: Rng,
}
impl Emitter {
    pub fn new(v: &Value, ghost: bool, radius: f32, seed: u32) -> Self {
        let interval = number(v, "recharge", 3000.).max(1.);
        let mut rng = Rng(seed);
        let constructor = if ghost { radius } else { radius / 1.2 };
        let stop = number(v, "beam_stop_radius", if ghost { 300. } else { -1. });
        Self {
            ghost,
            count: integer(v, "beam_count", if ghost { 12 } else { 1 }, 64),
            points: integer(v, "beam_segments", 12, 512).max(2),
            interval,
            remaining: if ghost {
                0.
            } else {
                (rng.unit() * interval).max(1.)
            },
            growth: number(v, "beam_grow_interval", 80.).max(1.),
            delay: number(v, "beam_harmful_delay", 250.).max(0.),
            linger: number(v, "beam_linger_time", 200.).max(0.),
            thickness: if ghost && stop >= 0. {
                12.
            } else {
                number(v, "beam_thickness", (constructor * 0.5).max(4.)).max(0.)
            },
            length: number(v, "beam_length", constructor * 40.).max(0.),
            stop,
            turn: number(v, "beam_turn_speed", 0.25).abs(),
            variance: number(v, "beam_turn_variance", 0.15).abs(),
            homing: v["beam_homing"].as_bool().unwrap_or(false),
            rng,
        }
    }
    pub fn tick(
        &mut self,
        position: [f32; 2],
        radius: f32,
        targets: &[Target],
        b: Bounds,
    ) -> Vec<Beam> {
        self.remaining = (self.remaining - DT).max(0.);
        if self.remaining > 0. {
            return vec![];
        }
        let target = targets
            .iter()
            .filter(|t| t.detectable)
            .filter_map(|t| {
                let x = t.position[0] - position[0];
                let y = t.position[1] - position[1];
                let d = x.hypot(y);
                (d <= if self.ghost { radius + 15. } else { 600. }).then_some((d, y.atan2(x)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, angle)) = target else {
            return vec![];
        };
        self.remaining = if self.ghost {
            self.points as f32 * self.growth / 2.5 + self.delay + self.linger + 500.
        } else {
            self.interval
        };
        (0..self.count)
            .map(|i| {
                Beam::new(
                    *self,
                    position,
                    if self.ghost {
                        i as f32 * std::f32::consts::TAU / self.count as f32
                    } else {
                        angle
                    },
                    b,
                    (self.rng.unit() * u32::MAX as f32) as u32,
                )
            })
            .collect()
    }
}
pub(crate) struct Beam {
    pub state: Entity,
    cfg: Emitter,
    points: Vec<[f32; 2]>,
    angle: f32,
    bounds: Bounds,
    rng: Rng,
    grow: f32,
    count: usize,
    delay: f32,
    linger: f32,
    active: f32,
    armed: bool,
    stopped: bool,
}
impl Beam {
    fn new(cfg: Emitter, origin: [f32; 2], angle: f32, bounds: Bounds, seed: u32) -> Self {
        let mut state = Entity::default();
        state.entity_type = entity_type::CRYSTAL_BEAM;
        state.image_name = "local_crystal_beam".into();
        state.x = origin[0];
        state.y = origin[1];
        state.beam_thickness = cfg.thickness;
        state.is_harmless = true;
        for f in [
            Entity::FIELD_ID,
            Entity::FIELD_ENTITY_TYPE,
            Entity::FIELD_IMAGE_NAME,
            Entity::FIELD_X,
            Entity::FIELD_Y,
            Entity::FIELD_BEAM_THICKNESS,
            Entity::FIELD_BEAM_POINTS,
            Entity::FIELD_IS_HARMLESS,
            Entity::FIELD_SOURCE_ENTITY_ID,
        ] {
            state.set(f);
        }
        Self {
            state,
            cfg,
            points: vec![origin],
            angle,
            bounds,
            rng: Rng(seed),
            grow: 0.,
            count: 1,
            delay: cfg.delay,
            linger: cfg.linger,
            active: 0.,
            armed: false,
            stopped: false,
        }
    }
    pub fn tick(&mut self, targets: &[Target]) -> bool {
        if self.count < self.cfg.points {
            self.grow -= DT * if self.cfg.ghost { 2.5 } else { 1. };
            while self.grow <= 0. && self.count < self.cfg.points {
                if !self.stopped {
                    let last = *self.points.last().unwrap();
                    if self.cfg.homing {
                        let angle = targets
                            .iter()
                            .filter(|t| t.detectable)
                            .map(|t| {
                                let dx = t.position[0] - last[0];
                                let dy = t.position[1] - last[1];
                                (dx.hypot(dy), dy.atan2(dx))
                            })
                            .min_by(|a, b| a.0.total_cmp(&b.0))
                            .map(|(_, a)| a);
                        if let Some(a) = angle {
                            let d = (a - self.angle).sin().atan2((a - self.angle).cos());
                            self.angle += d.clamp(-self.cfg.turn, self.cfg.turn);
                        }
                        self.angle += (self.rng.unit() - 0.5) * self.cfg.variance;
                    }
                    let l = self.cfg.length / self.cfg.points as f32;
                    let mut point = [
                        last[0] + self.angle.cos() * l,
                        last[1] + self.angle.sin() * l,
                    ];
                    let origin = self.points[0];
                    let dx = point[0] - origin[0];
                    let dy = point[1] - origin[1];
                    let d = dx.hypot(dy);
                    if self.cfg.stop >= 0. && d >= self.cfg.stop && d > 0. {
                        point = [
                            origin[0] + dx / d * self.cfg.stop,
                            origin[1] + dy / d * self.cfg.stop,
                        ];
                        self.stopped = true;
                    }
                    let [x, y] = point;
                    point = [
                        x.clamp(self.bounds.left, self.bounds.right),
                        y.clamp(self.bounds.top, self.bounds.bottom),
                    ];
                    self.stopped |= point != [x, y];
                    self.points.push(point);
                }
                self.count += 1;
                self.grow += self.cfg.growth;
            }
        } else if !self.armed {
            self.armed = true;
        } else if self.delay > 0. {
            self.delay = (self.delay - DT).max(0.);
            if self.delay == 0. {
                self.active = 130.;
            }
        } else {
            if self.active == 0. && self.linger == self.cfg.linger {
                self.active = 130.;
            }
            self.active = (self.active - DT).max(0.);
            self.linger = (self.linger - DT).max(0.);
            if self.linger == 0. {
                return false;
            }
        }
        self.state.is_harmless = self.active <= 0.;
        self.state.beam_points = self.points.iter().flat_map(|p| p.iter().copied()).collect();
        true
    }
    pub fn hit(&self, p: [f32; 2], radius: f32) -> bool {
        !self.state.is_harmless
            && self.points.windows(2).any(|w| {
                let dx = w[1][0] - w[0][0];
                let dy = w[1][1] - w[0][1];
                let l = dx * dx + dy * dy;
                let t = if l > 0. {
                    ((p[0] - w[0][0]) * dx + (p[1] - w[0][1]) * dy) / l
                } else {
                    0.
                }
                .clamp(0., 1.);
                (p[0] - w[0][0] - t * dx).hypot(p[1] - w[0][1] - t * dy)
                    < radius + self.cfg.thickness
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wall_arms_after_growth_and_delay() {
        let mut w = Wall::new(
            &serde_json::json!({"node_count":1,"root_radius":24,"growth_duration":100,"harmful_delay":100}),
            0.,
            1,
        );
        let mut e = Entity::default();
        for _ in 0..11 {
            w.tick(&mut e);
            assert!(!w.hit([0., 0.], [10., 0.], 1.));
        }
        for _ in 0..2 {
            w.tick(&mut e);
        }
        assert!(w.hit([0., 0.], [10., 0.], 1.));
        assert!(!w.hit([0., 0.], [40., 0.], 1.));
    }
    #[test]
    fn beam_grows_then_arms_and_expires() {
        let mut em = Emitter::new(
            &serde_json::json!({"recharge":1,"beam_segments":2,"beam_length":100,"beam_harmful_delay":50}),
            false,
            20.,
            1,
        );
        let targets = [Target {
            position: [100., 0.],
            detectable: true,
        }];
        let mut b = em
            .tick(
                [0., 0.],
                20.,
                &targets,
                Bounds {
                    left: -100.,
                    right: 200.,
                    top: -100.,
                    bottom: 100.,
                },
            )
            .pop()
            .unwrap();
        b.tick(&targets);
        assert!(!b.hit([25., 0.], 1.));
        for _ in 0..5 {
            b.tick(&targets);
        }
        assert!(b.hit([25., 0.], 1.));
        assert!(!b.hit([25., 100.], 1.));
        for _ in 0..20 {
            if !b.tick(&targets) {
                return;
            }
        }
        panic!("beam did not expire");
    }
}
