//! Pure state machines for Leono's Parry and Slash abilities at 60 Hz.
//! Constants marked "verified" were measured against
//! `capture-20261227-220405-981.jsonl` (Parry lv1, Slash lv2/lv3).
//! Uncaptured targeting fallbacks (no-target distance, cone angles, Space
//! ally-only toggle) follow `data/config.json` and the playtest reference.

use std::f64::consts::{FRAC_PI_4, FRAC_PI_8, PI, TAU};

pub const TICK_RATE_F32: f32 = 60.0;
pub const DT_MS: f32 = 1000.0 / TICK_RATE_F32;

/// Parry active window: 0.2 s = 12 ticks (data/config.json; Parry #2 fired at tick 10).
pub const PARRY_DURATION_TICKS: u32 = 12;
/// Parry explosion radius: verified by `PARRY_EFFECT` radius = 80.0 in Parry #1 & #2.
pub const PARRY_RADIUS: f32 = 80.0;
/// Parry/Slash harmless duration: verified 2000 ms (1983.3334 ms after 1 tick).
pub const HARMLESS_TICKS: u32 = 120;
/// Parry energy refund on trigger tick+1: verified +4.0 energy.
pub const PARRY_ENERGY_REFUND: f32 = 4.0;
/// Parry cooldown reduction on trigger tick+1: verified -2.0 s on both abilities.
pub const PARRY_COOLDOWN_REDUCTION: f32 = 2.0;

/// Slash dash speed: verified exact 32.0 units/tick across all 6 captured dashes.
pub const SLASH_SPEED: f64 = 32.0;
/// Slash overshoot before `slash_break` starts ticking: verified in [78.01, 90.29].
/// Matches 80.0 (with 1 final overlapping dash step = 112.0 total extra distance).
pub const SLASH_OVERSHOOT: f64 = 80.0;
/// Break after Dash 1: verified 300.0 ms -> 0.0 -> -16.6667 ms before Dash 2 starts.
pub const SLASH_BREAK_ONE_MS: f32 = 300.0;
/// Recovery after Dash 2: verified 700.0 ms -> 0.0 -> -16.6667 ms before invuln ends.
pub const SLASH_BREAK_TWO_MS: f32 = 700.0;
/// Initial target freeze on dash start: verified 50.0 ms = 3 ticks.
pub const SLASH_FREEZE_TICKS: u32 = 3;
/// Target indicator duration on dash start / exit: verified 50.0 ms = 3 ticks.
pub const SLASH_TARGET_MARK_MS: f32 = 50.0;
pub const SLASH_TARGET_MARK_TICKS: u32 = 3;
/// Target indicator and freeze duration when `target_near` is true: verified 300.0 ms = 18 ticks.
pub const SLASH_HIT_MARK_MS: f32 = 300.0;
pub const SLASH_HIT_MARK_TICKS: u32 = 18;

/// Official server Slash proximity check (confirmed 45/45 across all 3 captures and
/// matching `evades-playtest/game/systems/leono.lua` line 91).
/// Preserves the server's literal `(target.x - x) * 2 + (target.y - y)^2 <= target.radius^2`
/// expression (multiplication by 2 on X instead of squaring).
pub fn target_near(player: [f64; 2], target: [f64; 2], target_radius: f64) -> bool {
    (target[0] - player[0]) * 2.0 + (target[1] - player[1]).powi(2) <= target_radius.powi(2)
}
/// Max target acquisition distance (data/config.json description).
pub const SLASH_RANGE: f64 = 500.0;
/// Uncaptured fallback: enemy targeting half-cone (playtest reference).
pub const SLASH_ENEMY_CONE: f64 = FRAC_PI_4;
/// Uncaptured fallback: downed-ally targeting half-cone (playtest reference).
pub const SLASH_ALLY_CONE: f64 = FRAC_PI_8;
/// Fallback dash distance when no target is in range/cone: `sqrt(2000)` (~44.72 units),
/// matching `evades-playtest/game/systems/leono.lua` line 83 where `distance` is squared
/// (`ceil((sqrt(2000) + 112) / 32) = 5` steps = 160 units).
pub const SLASH_NO_TARGET_DISTANCE: f64 = 44.721_359_549_995_8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParryState {
    pub active_ticks: u32,
    /// True for the single frame the parry explosion is visible.
    pub parried: bool,
    /// Applies +4 energy and -2 s cooldowns on the tick after `parried` turns true.
    pub refund_pending: bool,
}

impl ParryState {
    pub fn activate(&mut self) {
        self.active_ticks = PARRY_DURATION_TICKS;
        self.parried = false;
        self.refund_pending = false;
    }

    pub fn is_active(self) -> bool {
        self.active_ticks > 0 && !self.parried
    }

    pub fn trigger(&mut self) {
        self.active_ticks = 0;
        self.parried = true;
        self.refund_pending = true;
    }

    /// Returns true on the tick the delayed refund (+4 energy, -2 s CD) should apply.
    pub fn tick_upkeep(&mut self) -> bool {
        if self.parried {
            self.parried = false;
        }
        let refund = self.refund_pending;
        self.refund_pending = false;
        if self.active_ticks > 0 {
            self.active_ticks -= 1;
        }
        refund
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlashCandidate {
    pub id: i32,
    pub position: [f64; 2],
    pub radius: f64,
    pub is_enemy: bool,
    pub eligible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlashTarget {
    pub id: i32,
    pub is_enemy: bool,
    pub direction: [f64; 2],
    pub angle: f64,
    pub distance: f64,
}

/// Shortest signed angular distance wrapped to `[-pi, pi]`.
pub fn angle_diff(target: f64, origin: f64) -> f64 {
    let mut d = (target - origin) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

/// Select the nearest eligible target in the facing cone within 500 units.
pub fn select_target(
    origin: [f64; 2],
    heading_angle: f64,
    second: bool,
    previous_angle: f64,
    allies_only: bool,
    candidates: &[SlashCandidate],
) -> Option<SlashTarget> {
    let mut best: Option<(SlashTarget, f64)> = None;
    for c in candidates {
        if !c.eligible || (c.is_enemy && allies_only) {
            continue;
        }
        let dx = c.position[0] - origin[0];
        let dy = c.position[1] - origin[1];
        let dist_sq = dx * dx + dy * dy;
        if dist_sq > SLASH_RANGE * SLASH_RANGE {
            continue;
        }
        let ref_angle = if !c.is_enemy && second {
            previous_angle
        } else {
            heading_angle
        };
        let cone = if c.is_enemy {
            SLASH_ENEMY_CONE
        } else {
            SLASH_ALLY_CONE
        };
        let target_angle = dy.atan2(dx);
        if angle_diff(target_angle, ref_angle).abs() > cone {
            continue;
        }
        let dist = dist_sq.sqrt();
        let replace = match best {
            None => true,
            Some((prev, prev_sq)) => {
                dist_sq < prev_sq || (dist_sq == prev_sq && c.is_enemy && !prev.is_enemy)
            }
        };
        if replace {
            let direction = if dist > 1e-9 {
                [dx / dist, dy / dist]
            } else {
                [heading_angle.cos(), heading_angle.sin()]
            };
            best = Some((
                SlashTarget {
                    id: c.id,
                    is_enemy: c.is_enemy,
                    direction,
                    angle: target_angle,
                    distance: dist,
                },
                dist_sq,
            ));
        }
    }
    best.map(|(t, _)| t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlashStep {
    pub delta: [f64; 2],
    pub movement_unlocked: bool,
    pub start_second: bool,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlashState {
    pub second: bool,
    /// Steps remaining in the current dash (0 during break/recovery or on cast tick before step 1).
    pub steps_left: u32,
    pub direction: [f64; 2],
    pub angle: f64,
    pub target_enemy: Option<i32>,
    pub target_hit: bool,
    pub slash_break_ms: f32,
    pub movement_locked: bool,
}

impl SlashState {
    pub fn start_dash(second: bool, heading_angle: f64, target: Option<SlashTarget>) -> Self {
        let (direction, angle, distance, target_enemy) = match target {
            Some(t) => (t.direction, t.angle, t.distance, t.is_enemy.then_some(t.id)),
            None => (
                [heading_angle.cos(), heading_angle.sin()],
                heading_angle,
                SLASH_NO_TARGET_DISTANCE,
                None,
            ),
        };
        let steps_before_break = ((distance + SLASH_OVERSHOOT) / SLASH_SPEED).ceil() as u32;
        let steps_total = steps_before_break.saturating_add(1).max(2);
        Self {
            second,
            steps_left: steps_total,
            direction,
            angle,
            target_enemy,
            target_hit: false,
            slash_break_ms: if second {
                SLASH_BREAK_TWO_MS
            } else {
                SLASH_BREAK_ONE_MS
            },
            movement_locked: true,
        }
    }

    pub fn is_dashing(&self) -> bool {
        self.steps_left > 0
    }

    /// Advance one 60 Hz tick after the cast/start tick.
    pub fn step(&mut self) -> SlashStep {
        let mut out = SlashStep {
            delta: [0.0, 0.0],
            movement_unlocked: false,
            start_second: false,
            finished: false,
        };
        if self.steps_left > 0 {
            out.delta = [
                self.direction[0] * SLASH_SPEED,
                self.direction[1] * SLASH_SPEED,
            ];
            let decrement_break = self.steps_left <= 2;
            self.steps_left -= 1;
            if decrement_break {
                self.slash_break_ms -= DT_MS;
            }
            if self.steps_left == 0 && self.second {
                self.movement_locked = false;
                out.movement_unlocked = true;
            }
            return out;
        }
        if self.slash_break_ms < -1e-3 {
            if self.second {
                out.finished = true;
            } else {
                out.start_second = true;
            }
            return out;
        }
        self.slash_break_ms -= DT_MS;
        out
    }
}

/// Minimum distance squared from a point `p` to the line segment `[a, b]`.
pub fn segment_distance_sq(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];
    let ab_sq = abx * abx + aby * aby;
    let t = if ab_sq > 1e-12 {
        ((apx * abx + apy * aby) / ab_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = a[0] + abx * t - p[0];
    let cy = a[1] + aby * t - p[1];
    cx * cx + cy * cy
}

#[cfg(test)]
#[path = "leono_replay_tests.rs"]
mod replay_tests;
