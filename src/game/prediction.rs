//! Timestamped own-player replay. Authoritative entities are never overwritten.
use crate::{
    movement::{Motion, MovementInput, MovementPhysics},
    proto::{ClientPayload, Frame},
    world::World,
};
use std::collections::VecDeque;

#[derive(Debug)]
struct Command {
    sequence: u32,
    time: f64,
    input: MovementInput,
}
#[derive(Debug)]
pub struct SelfPrediction {
    history: VecDeque<Command>,
    sent: MovementInput,
    ack_input: MovementInput,
    acked: u32,
    self_id: i32,
    have_self: bool,
    active: bool,
    enabled: bool,
    spectating: bool,
    frame_time: f64,
    baseline: Motion,
    have_baseline: bool,
    have_display: bool,
    display_x: f64,
    display_y: f64,
    last_vx: f64,
    last_vy: f64,
    correction: f64,
    jitter_ms: f64,
    last_interval_ms: f64,
    rtt_ema_ms: f64,
    rtt_floor_ms: f64,
    rtt_excess_ms: f64,
    rtt_samples: VecDeque<f64>,
    clock_offsets: VecDeque<f64>,
    last_server_time: u32,
    server_time: i64,
    clock_offset: f64,
    have_clock: bool,
    area_index: i32,
    area_x: i32,
    area_y: i32,
    region: String,
}
impl Default for SelfPrediction {
    fn default() -> Self {
        Self {
            history: VecDeque::new(),
            sent: MovementInput::default(),
            ack_input: MovementInput::default(),
            acked: 0,
            self_id: 0,
            have_self: false,
            active: false,
            enabled: false,
            spectating: false,
            frame_time: -1.0,
            baseline: Motion::default(),
            have_baseline: false,
            have_display: false,
            display_x: 0.0,
            display_y: 0.0,
            last_vx: 0.0,
            last_vy: 0.0,
            correction: 0.0,
            jitter_ms: 0.0,
            last_interval_ms: 0.0,
            rtt_ema_ms: 0.0,
            rtt_floor_ms: 0.0,
            rtt_excess_ms: 0.0,
            rtt_samples: VecDeque::new(),
            clock_offsets: VecDeque::new(),
            last_server_time: 0,
            server_time: 0,
            clock_offset: 0.0,
            have_clock: false,
            area_index: 0,
            area_x: 0,
            area_y: 0,
            region: String::new(),
        }
    }
}
impl SelfPrediction {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn sent_input(&self) -> &MovementInput {
        &self.sent
    }
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn pending_count(&self) -> usize {
        self.history.len()
    }
    pub fn acked_sequence(&self) -> u32 {
        self.acked
    }
    pub fn correction_distance(&self) -> f64 {
        self.correction
    }
    fn reset_timeline(&mut self) {
        self.history.clear();
        self.acked = 0;
        self.ack_input = self.sent.clone();
        self.have_display = false;
        self.baseline.vx = 0.0;
        self.baseline.vy = 0.0;
        self.last_vx = 0.0;
        self.last_vy = 0.0;
        self.correction = 0.0;
    }
    pub fn record_sent(&mut self, command: &ClientPayload, now: f64) {
        if command.sequence <= 0 || !now.is_finite() {
            return;
        }
        self.sent.apply(command);
        if !self.enabled || self.spectating {
            return;
        }
        self.history.push_back(Command {
            sequence: command.sequence as u32,
            time: now * 1000.0,
            input: self.sent.clone(),
        });
        if self.history.len() > 240 {
            self.history.pop_front();
        }
    }
    fn acknowledge(&mut self, sequence: u32, now: f64) {
        if sequence == 0 || sequence < self.acked {
            return;
        }
        for command in &self.history {
            if command.sequence > sequence {
                break;
            }
            self.ack_input = command.input.clone();
            if command.sequence == sequence {
                let sample = now - command.time;
                if sample > 0.0 && sample < 5000.0 {
                    self.rtt_ema_ms = if self.rtt_ema_ms > 0.0 {
                        self.rtt_ema_ms + 0.15 * (sample - self.rtt_ema_ms)
                    } else {
                        sample
                    };
                    self.rtt_samples.push_back(sample);
                    if self.rtt_samples.len() > 300 {
                        self.rtt_samples.pop_front();
                    }
                    let floor = self
                        .rtt_samples
                        .iter()
                        .copied()
                        .fold(f64::INFINITY, f64::min);
                    if self.rtt_floor_ms > 0.0 && floor != self.rtt_floor_ms {
                        self.rtt_excess_ms =
                            (self.rtt_excess_ms + self.rtt_floor_ms - floor).max(0.0);
                    }
                    self.rtt_floor_ms = floor;
                    self.rtt_excess_ms +=
                        0.08 * ((sample - floor).clamp(0.0, 300.0) - self.rtt_excess_ms);
                }
            }
        }
        self.acked = sequence;
        while self.history.front().is_some_and(|c| c.sequence <= sequence) {
            self.history.pop_front();
        }
    }
    pub fn rtt_ms(&self) -> f64 {
        if self.rtt_floor_ms > 0.0 {
            (self.rtt_floor_ms + self.rtt_excess_ms).max(8.0)
        } else {
            self.rtt_ema_ms
        }
    }
    fn sample_server_time(&mut self, time: u32, arrival: f64) {
        if !self.have_clock {
            self.server_time = time as i64;
            self.clock_offset = arrival - self.server_time as f64;
        } else {
            self.server_time += time.wrapping_sub(self.last_server_time) as i32 as i64;
        }
        self.last_server_time = time;
        self.have_clock = true;
        self.clock_offsets
            .push_back(arrival - self.server_time as f64);
        if self.clock_offsets.len() > 120 {
            self.clock_offsets.pop_front();
        }
        let floor = self
            .clock_offsets
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        self.clock_offset += 0.01 * (floor - self.clock_offset);
    }
    pub fn observe(&mut self, frame: &Frame, world: &mut World, now: f64) {
        if !now.is_finite() {
            return;
        }
        let ms = now * 1000.0;
        let own = world.own();
        let area_changed = self.have_baseline
            && world.has_area
            && (self.area_index != world.area.index
                || self.area_x != world.area.x
                || self.area_y != world.area.y
                || self.region != world.area.region_name);
        let identity_changed = own.is_some() && (!self.have_self || self.self_id != world.self_id);
        let mut discontinuity = frame.complete
            || frame.reset
            || identity_changed
            || area_changed
            || frame.spectating != self.spectating
            || (self.frame_time >= 0.0 && ms - self.frame_time > 1000.0);
        self.spectating = frame.spectating;
        if self.frame_time >= 0.0 {
            let interval = ms - self.frame_time;
            if self.last_interval_ms > 0.0 {
                self.jitter_ms +=
                    0.125 * ((interval - self.last_interval_ms).abs() - self.jitter_ms);
            }
            self.last_interval_ms = interval;
        }
        if let Some(own) =
            own.filter(|_| self.have_baseline && !discontinuity && world.tick_rate > 0.0)
        {
            let physics = MovementPhysics::new(world, &own.state);
            let step = physics.speed(
                &MovementInput::default(),
                own.state.x as f64,
                own.state.y as f64,
                0.0,
            ) / world.tick_rate as f64;
            let gap = if self.frame_time >= 0.0 {
                ((ms - self.frame_time) * world.tick_rate as f64 / 1000.0).max(1.0)
            } else {
                1.0
            };
            let dx = own.state.x as f64 - self.baseline.x;
            let dy = own.state.y as f64 - self.baseline.y;
            discontinuity = dx.hypot(dy) > (2.0 * gap + 2.0) * step + 2.0 * physics.radius() + 50.0;
            if !discontinuity {
                if dx.abs() <= 2.5 * step * gap + physics.radius()
                    && dy.abs() <= 2.5 * step * gap + physics.radius()
                {
                    self.baseline.vx = (dx / gap).clamp(-step, step);
                    self.baseline.vy = (dy / gap).clamp(-step, step);
                } else {
                    self.baseline.vx = 0.0;
                    self.baseline.vy = 0.0;
                }
            }
        }
        if discontinuity {
            world.invalidate_motion();
            self.reset_timeline();
            self.have_clock = false;
            self.clock_offsets.clear();
        }
        self.acknowledge(frame.sequence, ms);
        if frame.has_server_time {
            self.sample_server_time(frame.server_time, ms);
        }
        self.frame_time = ms;
        let Some(own) = world
            .own()
            .filter(|e| e.state.x.is_finite() && e.state.y.is_finite())
        else {
            self.have_baseline = false;
            self.have_self = false;
            self.active = false;
            self.reset_timeline();
            return;
        };
        self.baseline.x = own.state.x as f64;
        self.baseline.y = own.state.y as f64;
        self.have_baseline = true;
        self.have_self = true;
        self.self_id = world.self_id;
        if world.has_area {
            self.area_index = world.area.index;
            self.area_x = world.area.x;
            self.area_y = world.area.y;
            self.region.clone_from(&world.area.region_name);
        }
    }
    pub fn update(&mut self, world: &mut World, now: f64, dt: f32, enabled: bool, ping_ms: f32) {
        world.clear_self_prediction();
        let ms = now * 1000.0;
        if enabled != self.enabled {
            self.enabled = enabled;
            world.invalidate_motion();
            self.reset_timeline();
        }
        self.active = false;
        let Some(own) = world.own().filter(|_| {
            self.enabled
                && !self.spectating
                && self.have_baseline
                && ms.is_finite()
                && self.frame_time >= 0.0
                && ms >= self.frame_time
                && ms - self.frame_time <= 1000.0
        }) else {
            self.have_display = false;
            return;
        };
        let physics = MovementPhysics::new(world, &own.state);
        if !physics.supported() {
            self.have_display = false;
            return;
        }
        let tick_ms = 1000.0 / world.tick_rate as f64;
        let rtt = if self.rtt_ms() > 0.0 {
            self.rtt_ms()
        } else {
            (ping_ms as f64).max(0.0)
        };
        let mut elapsed = (ms - self.frame_time).max(0.0);
        if self.have_clock && self.clock_offsets.len() >= 8 {
            elapsed = (ms - self.clock_offset - self.server_time as f64).max(0.0);
        }
        let horizon = ((rtt + elapsed) / tick_ms).min(120.0);
        let baseline_time = self.frame_time - ((rtt / tick_ms).min(horizon) - 1.0) * tick_ms;
        let mut result = self.baseline;
        let mut input = self.ack_input.clone();
        let mut offset = 0.0;
        for command in &self.history {
            let mut when = (command.time - baseline_time) / tick_ms;
            let nearest = when.round();
            if (when - nearest).abs() < 1e-6 {
                when = nearest;
            }
            if when >= horizon {
                break;
            }
            if when > offset {
                integrate(
                    &physics,
                    &mut result,
                    &input,
                    &mut offset,
                    when.min(horizon),
                );
            }
            input = command.input.clone();
        }
        integrate(&physics, &mut result, &input, &mut offset, horizon);
        if result.unsupported {
            self.have_display = false;
            return;
        }
        if ![result.x, result.y, result.vx, result.vy]
            .iter()
            .all(|v| v.is_finite())
        {
            self.reset_timeline();
            return;
        }
        // Advect display separately; smoothed coordinates never feed replay.
        let frame_ms = (dt as f64 * 1000.0).clamp(0.0, 4.0 * tick_ms);
        if !self.have_display {
            self.display_x = result.x;
            self.display_y = result.y;
            self.have_display = true;
        } else if frame_ms > 0.0 {
            let adv_x = self.display_x + result.vx * frame_ms / tick_ms;
            let adv_y = self.display_y + result.vy * frame_ms / tick_ms;
            let error_x = result.x - adv_x;
            let error_y = result.y - adv_y;
            let distance = error_x.hypot(error_y);
            self.correction = distance;
            let speed = result.vx.hypot(result.vy);
            let scale = speed.max(physics.radius() * 0.5);
            let threshold = scale * if self.jitter_ms > 8.0 { 8.0 } else { 4.0 };
            if distance > threshold {
                self.display_x = result.x;
                self.display_y = result.y;
            } else {
                let decel = result.hit_x
                    || result.hit_y
                    || (!input.mouse_active && !input.keyboard_active());
                let mut alpha = 1.0 - (-frame_ms / 80.0).exp();
                if decel && error_x * self.last_vx + error_y * self.last_vy < 0.0 {
                    alpha = if distance > 1e-9 {
                        ((speed * frame_ms / tick_ms + scale) / distance).min(1.0)
                    } else {
                        1.0
                    };
                } else if threshold > 0.0 {
                    alpha += (distance / threshold).clamp(0.0, 1.0) * (1.0 - alpha);
                }
                self.display_x = adv_x + error_x * alpha;
                self.display_y = adv_y + error_y * alpha;
            }
        }
        if frame_ms > 0.0 {
            self.last_vx = result.vx;
            self.last_vy = result.vy;
        }
        world.set_self_prediction(
            result,
            Motion {
                x: self.display_x,
                y: self.display_y,
                ..result
            },
        );
        self.active = true;
    }
}
fn integrate(
    physics: &MovementPhysics<'_>,
    result: &mut Motion,
    input: &MovementInput,
    offset: &mut f64,
    until: f64,
) {
    if result.unsupported {
        return;
    }
    while *offset < until - 1e-6 {
        let fraction = (until - *offset).min(1.0);
        *result = physics.step(*result, input, *offset, fraction);
        if result.unsupported {
            break;
        }
        *offset += fraction;
    }
}
