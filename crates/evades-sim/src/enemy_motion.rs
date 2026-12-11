//! Shared observed ordinary enemy movement model; not full authoritative enemy AI.
//! Arithmetic and corner tie-breaking follow the reference predictor.
use crate::{
    proto::{entity_type, zone_type},
    world::World,
};

/// Per-call work limit, covering the menu's 10-second benchmark at 60 Hz.
pub const MAX_PREDICTION_TICKS: i32 = 600;
// Covers every i32 zone origin + extent, with headroom for radius arithmetic.
const MAX_COORDINATE: f32 = 8_589_934_592.;
// Deliberately far above gameplay speeds/radii, but bounds intermediate math.
const MAX_MOTION: f32 = 1_000_000.;

fn valid_coordinate(value: f32) -> bool {
    value.is_finite() && value.abs() <= MAX_COORDINATE
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimEntity {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub is_wall: bool,
    pub wall_dir: usize,
    pub wall_speed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Bounds {
    pub fn is_valid(self) -> bool {
        [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(valid_coordinate)
            && self.left < self.right
            && self.top < self.bottom
    }
}

impl SimEntity {
    pub fn is_valid(&self) -> bool {
        valid_coordinate(self.x)
            && valid_coordinate(self.y)
            && self.vx.is_finite()
            && self.vx.abs() <= MAX_MOTION
            && self.vy.is_finite()
            && self.vy.abs() <= MAX_MOTION
            && self.radius.is_finite()
            && (0. ..=MAX_MOTION).contains(&self.radius)
            && (!self.is_wall
                || (self.wall_dir < 4
                    && self.wall_speed.is_finite()
                    && (0. ..=MAX_MOTION).contains(&self.wall_speed)))
    }

    pub fn new(x: f32, y: f32, vx: f32, vy: f32, radius: f32, kind: i32) -> Self {
        let is_wall = kind == entity_type::WALL_ENEMY;
        let mut result = Self {
            x,
            y,
            vx,
            vy,
            radius,
            is_wall,
            wall_dir: 0,
            wall_speed: 0.,
        };
        if is_wall {
            result.wall_dir = if vx.abs() > vy.abs() {
                if vx > 0. { 1 } else { 3 }
            } else if vy > 0. {
                2
            } else {
                0
            };
            result.wall_speed = vx.abs().max(vy.abs());
            // This is a threshold, NOT a general minimum speed of one.
            if result.wall_speed < 0.1 {
                result.wall_speed = 1.;
            }
        }
        result
    }

    /// Invalid state/geometry is left untouched, not repaired into a safe route.
    /// Negative horizons are no-ops; excessive horizons stop at the work limit.
    pub fn predict(&mut self, ticks: i32, bounds: Bounds) {
        for _ in 0..ticks.clamp(0, MAX_PREDICTION_TICKS) {
            if self.is_wall {
                self.tick_wall(bounds);
            } else {
                self.tick_normal(bounds);
            }
        }
    }

    pub fn tick_normal(&mut self, b: Bounds) {
        if !self.is_valid() || !b.is_valid() {
            return;
        }
        self.x += self.vx;
        self.y += self.vy;
        // Separate tests intentionally preserve C++ behavior for undersized zones.
        if self.x < b.left + self.radius {
            self.x = b.left + self.radius;
            self.vx = -self.vx;
        }
        if self.x > b.right - self.radius {
            self.x = b.right - self.radius;
            self.vx = -self.vx;
        }
        if self.y < b.top + self.radius {
            self.y = b.top + self.radius;
            self.vy = -self.vy;
        }
        if self.y > b.bottom - self.radius {
            self.y = b.bottom - self.radius;
            self.vy = -self.vy;
        }
    }

    pub fn tick_wall(&mut self, b: Bounds) {
        // This public step can also be called on a non-wall entity directly.
        if !self.is_valid()
            || !b.is_valid()
            || self.wall_dir >= 4
            || !self.wall_speed.is_finite()
            || !(0. ..=MAX_MOTION).contains(&self.wall_speed)
        {
            return;
        }
        let iw = b.right - b.left - self.radius * 2.;
        let ih = b.bottom - b.top - self.radius * 2.;
        if iw <= 0. || ih <= 0. {
            return;
        }
        let perimeter = 2. * (iw + ih);
        let tl_x = b.left + self.radius;
        let tl_y = b.top + self.radius;
        let cx = tl_x.max(self.x.min(b.right - self.radius));
        let cy = tl_y.max(self.y.min(b.bottom - self.radius));
        // Direction picks an axis; nearest edge picks the side. A fixed
        // direction->edge mapping breaks counter-clockwise and tall zones.
        let (edge, mut d) = if self.wall_dir == 1 || self.wall_dir == 3 {
            if (cy - (b.top + self.radius)).abs() <= (cy - (b.bottom - self.radius)).abs() {
                (0, cx - tl_x)
            } else {
                (2, iw + ih + (b.right - self.radius - cx))
            }
        } else if (cx - (b.left + self.radius)).abs() <= (cx - (b.right - self.radius)).abs() {
            (3, iw + ih + iw + (b.bottom - self.radius - cy))
        } else {
            (1, iw + (cy - tl_y))
        };
        let clockwise = self.wall_dir == [1, 2, 3, 0][edge];
        d += if clockwise {
            self.wall_speed
        } else {
            -self.wall_speed
        };
        // Keep the old f32 rounding for ordinary movement and corner ties.
        // Large distance/perimeter ratios must not cause unbounded subtraction
        // (or stall when subtracting a perimeter no longer changes d).
        for _ in 0..4 {
            if d < perimeter {
                break;
            }
            d -= perimeter;
        }
        if d >= perimeter {
            d = bounded_remainder(d, perimeter);
        }
        for _ in 0..4 {
            if d >= 0. {
                break;
            }
            d += perimeter;
        }
        if d < 0. {
            d = bounded_remainder(d, perimeter);
        }
        let new_edge = if d <= iw {
            0
        } else if d <= iw + ih {
            1
        } else if d <= iw + ih + iw {
            2
        } else {
            3
        };
        match new_edge {
            0 => {
                self.x = tl_x + d;
                self.y = b.top + self.radius;
            }
            1 => {
                self.x = b.right - self.radius;
                self.y = tl_y + (d - iw);
            }
            2 => {
                self.x = tl_x + iw - (d - iw - ih);
                self.y = b.bottom - self.radius;
            }
            _ => {
                self.x = b.left + self.radius;
                self.y = tl_y + ih - (d - iw - ih - iw);
            }
        }
        if new_edge != edge {
            self.wall_dir = if clockwise {
                [1, 2, 3, 0][new_edge]
            } else {
                [3, 0, 1, 2][new_edge]
            };
        }
    }
}

fn bounded_remainder(distance: f32, perimeter: f32) -> f32 {
    let remainder = f64::from(distance).rem_euclid(f64::from(perimeter)) as f32;
    // Rounding a remainder back to f32 can reach the excluded endpoint.
    if remainder >= perimeter {
        0.
    } else {
        remainder
    }
}

pub fn zone_bounds(world: &World) -> Bounds {
    if !world.has_area() {
        return Bounds {
            left: 0.,
            top: 0.,
            right: 5000.,
            bottom: 5000.,
        };
    }
    for z in &world.area.zones {
        if z.r#type == zone_type::ACTIVE_ZONE && z.width > 0 && z.height > 0 {
            let bounds = Bounds {
                left: z.x as f32,
                top: z.y as f32,
                right: (i64::from(z.x) + i64::from(z.width)) as f32,
                bottom: (i64::from(z.y) + i64::from(z.height)) as f32,
            };
            // A positive integer extent can collapse at f32 coordinate precision.
            if bounds.is_valid() {
                return bounds;
            }
        }
    }
    let a = &world.area;
    Bounds {
        left: a.x as f32,
        top: a.y as f32,
        // Keep degenerate area bounds invalid so callers can refuse simulation.
        right: (i64::from(a.x) + i64::from(a.width)) as f32,
        bottom: (i64::from(a.y) + i64::from(a.height)) as f32,
    }
}
