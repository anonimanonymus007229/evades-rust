//! Vengeance flight measured at 60 Hz. Levels 2–5 verified; level 1
//! radius inferred. Return speed beyond 29 units/tick is not established.
pub const OUT_TICKS: usize = 30;
pub const TICKS: usize = 59;
pub type Point = [f64; 2];
pub fn radius(level: i32) -> Option<f64> {
    (1..=5).contains(&level).then_some(15. + level as f64 * 5.)
}
pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn len(a: Point) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: Point) -> Option<Point> {
    let n = len(a);
    (n.is_finite() && n > 1e-6).then(|| [a[0] / n, a[1] / n])
}
fn add(a: Point, b: Point, s: f64) -> Point {
    [a[0] + b[0] * s, a[1] + b[1] * s]
}
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub lo: Point,
    pub hi: Point,
}
impl Rect {
    fn step(self, p: &mut Point, dir: &mut Point, speed: f64) {
        *p = add(*p, *dir, speed);
        for i in 0..2 {
            if p[i] < self.lo[i] || p[i] > self.hi[i] {
                p[i] = p[i].clamp(self.lo[i], self.hi[i]);
                dir[i] = -dir[i];
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Projectile {
    pub position: Point,
    direction: Point,
    pub radius: f64,
    pub tick: usize,
}
impl Projectile {
    pub fn new(origin: Point, angle: f32, radius: f64) -> Option<Self> {
        if !origin.iter().all(|v| v.is_finite())
            || !angle.is_finite()
            || !radius.is_finite()
            || radius <= 0.
        {
            return None;
        }
        let direction = [f64::from(angle).cos(), f64::from(angle).sin()];
        Some(Self {
            position: add(origin, direction, radius),
            direction,
            radius,
            tick: 0,
        })
    }
    pub fn step(&mut self, owner: Point, bounds: Rect) -> Option<Point> {
        if self.tick >= TICKS
            || !(0..2).all(|i| {
                bounds.lo[i].is_finite() && bounds.hi[i].is_finite() && bounds.lo[i] < bounds.hi[i]
            })
        {
            return None;
        }
        if self.tick < OUT_TICKS {
            bounds.step(
                &mut self.position,
                &mut self.direction,
                (29 - self.tick) as f64,
            );
        } else {
            let delta = sub(owner, self.position);
            let speed = (self.tick - 29) as f64;
            if len(delta) <= self.radius + speed {
                return None;
            }
            let mut direction = unit(delta)?;
            bounds.step(&mut self.position, &mut direction, speed);
        }
        self.tick += 1;
        Some(self.position)
    }
}
/// Forecast by stepping the identical state machine used by the server.
pub fn flight(
    origin: Point,
    angle: f32,
    radius: f64,
    bounds: Rect,
    owners: &[Point],
) -> Vec<Point> {
    let Some(mut projectile) = Projectile::new(origin, angle, radius) else {
        return Vec::new();
    };
    let mut points = Vec::with_capacity(TICKS);
    for &owner in owners.iter().take(TICKS) {
        let Some(p) = projectile.step(owner, bounds) else {
            break;
        };
        points.push(p);
    }
    points
}
#[cfg(test)]
#[path = "vengeance_replay_tests.rs"]
mod replay_tests;
