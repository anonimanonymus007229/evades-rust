//! Device-free outgoing input state, shared by UI and headless sessions.
use crate::proto::{ClientPayload, Key, MouseDown};

/// All sources enter one edge queue. Short presses survive a successful payload
/// and one server tick; a slow caller cannot erase a down/up pair.
///
/// `append` is non-consuming: call `sent` only after successful submission.
/// Supply the union of currently held sources to `update`, and call `note_press`
/// for transient presses that could disappear between updates.
pub struct CommandState {
    pub held: [bool; 21],
    edges: Vec<Key>,
    taps: [f64; 21],
    presses: [bool; 21],
    tick_seconds: f64,
    update_time: f64,
    pub mouse_active: bool,
    pub mouse: [i32; 2],
    pub changed: bool,
}
impl Default for CommandState {
    fn default() -> Self {
        Self {
            held: [false; 21],
            edges: Vec::with_capacity(32),
            taps: [0.; 21],
            presses: [false; 21],
            tick_seconds: 1. / 60.,
            update_time: 0.,
            mouse_active: false,
            mouse: [0; 2],
            changed: false,
        }
    }
}
impl CommandState {
    pub fn set_tick_rate(&mut self, rate: f32) {
        self.tick_seconds = 1.
            / f64::from(if rate.is_finite() {
                rate.clamp(1., 240.)
            } else {
                60.
            });
    }
    /// Cancel pending short-press retention (for focus loss or input capture).
    pub fn cancel_taps(&mut self) {
        self.taps.fill(0.);
        self.presses.fill(false);
    }
    pub fn release_all(&mut self) {
        self.cancel_taps();
        self.mouse_active = false;
        self.changed = true;
        self.reconcile([false; 21]);
    }
    pub fn tap(&mut self, key: i32, now: f64, tick_rate: f32) {
        self.set_tick_rate(tick_rate);
        if let Ok(i) = usize::try_from(key)
            && i < 21
        {
            self.note_press(i, now);
            // Include HUD/headless taps before same-frame acknowledgement.
            let mut desired = self.held;
            desired[i] = true;
            self.reconcile(desired);
        }
    }
    pub fn note_press(&mut self, index: usize, now: f64) {
        if index < 21 && !self.held[index] {
            self.presses[index] = true;
            self.taps[index] = self.taps[index].max(now + self.tick_seconds);
        }
    }
    /// Advance time and reconcile held sources with unsent and minimum-tick taps.
    pub fn update(&mut self, mut desired: [bool; 21], now: f64) {
        self.update_time = now;
        for (i, want) in desired.iter_mut().enumerate() {
            *want |= self.presses[i] || self.taps[i] > now;
        }
        self.reconcile(desired);
    }
    pub fn set_mouse(&mut self, active: bool, mouse: [i32; 2]) {
        self.changed |= self.mouse_active != active || (active && self.mouse != mouse);
        self.mouse_active = active;
        self.mouse = mouse;
    }
    fn reconcile(&mut self, desired: [bool; 21]) {
        for (i, want) in desired.into_iter().enumerate() {
            if want == self.held[i] {
                continue;
            }
            self.held[i] = want;
            self.edges.push(key_edge(i, !want));
            self.changed = true;
        }
        if self.edges.len() > 4096 {
            // Explicit full sync instead of silently discarding an old release.
            self.edges.clear();
            for i in 0..21 {
                self.edges.push(key_edge(i, true));
                if self.held[i] {
                    self.edges.push(key_edge(i, false));
                }
            }
        }
    }
    pub fn append(&self, payload: &mut ClientPayload) {
        if !self.edges.is_empty() {
            payload.keys = self.edges.clone();
            payload.set(ClientPayload::FIELD_KEYS);
        }
        if self.mouse_active {
            let mut mouse = MouseDown::default();
            mouse.updated = true;
            mouse.x = self.mouse[0];
            mouse.y = self.mouse[1];
            mouse.set(MouseDown::FIELD_UPDATED);
            mouse.set(MouseDown::FIELD_X);
            mouse.set(MouseDown::FIELD_Y);
            payload.mouse_down = Some(Box::new(mouse));
            payload.set(ClientPayload::FIELD_MOUSE_DOWN);
        }
    }
    pub fn sent(&mut self) {
        for i in 0..21 {
            if self.presses[i] {
                self.taps[i] = self.taps[i].max(self.update_time + self.tick_seconds);
            }
        }
        self.presses.fill(false);
        self.edges.clear();
        self.changed = false;
    }
}
fn key_edge(index: usize, up: bool) -> Key {
    let mut key = Key::default();
    key.key_type = index as i32;
    key.key_event = i32::from(up);
    key.set(Key::FIELD_KEY_TYPE);
    key.set(Key::FIELD_KEY_EVENT);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(state: &CommandState) -> Vec<(i32, i32)> {
        let mut payload = ClientPayload::default();
        state.append(&mut payload);
        payload
            .keys
            .iter()
            .map(|key| (key.key_type, key.key_event))
            .collect()
    }

    #[test]
    fn unsent_short_press_survives_retries_and_a_tick_after_send() {
        let mut state = CommandState::default();
        state.set_tick_rate(30.);
        state.note_press(1, 1.);
        state.update([false; 21], 1.);
        assert_eq!(edges(&state), [(1, 0)]);
        assert_eq!(edges(&state), [(1, 0)], "append does not acknowledge");
        state.update([false; 21], 2.);
        assert!(state.held[1]);
        state.sent();
        assert!(edges(&state).is_empty());
        assert!(!state.changed);
        state.update([false; 21], 2.020);
        assert!(state.held[1]);
        state.update([false; 21], 2.034);
        assert_eq!(edges(&state), [(1, 1)]);
    }

    #[test]
    fn tap_is_immediately_serializable_and_preserves_other_payload_fields() {
        let mut state = CommandState::default();
        state.update([false; 21], 1.);
        state.tap(1, 1.001, 30.);
        state.set_mouse(true, [-12, 34]);
        let mut payload = ClientPayload::default();
        payload.message = "chat".into();
        payload.set(ClientPayload::FIELD_MESSAGE);
        state.append(&mut payload);
        assert_eq!(payload.message, "chat");
        assert_eq!(payload.keys.len(), 1);
        let mouse = payload.mouse_down.unwrap();
        assert!(mouse.updated);
        assert_eq!((mouse.x, mouse.y), (-12, 34));
        state.sent();
        state.update([false; 21], 1.1);
        assert_eq!(edges(&state), [(1, 1)]);
    }

    #[test]
    fn release_cancels_latches_but_preserves_ordered_pending_edges() {
        let mut state = CommandState::default();
        state.tap(1, 1., 60.);
        state.release_all();
        state.update([false; 21], 1.001);
        assert!(!state.held.iter().any(|v| *v));
        assert_eq!(edges(&state), [(1, 0), (1, 1)]);
        assert!(state.changed);
    }

    #[test]
    fn held_sources_do_not_repeat_edges_and_invalid_taps_are_ignored() {
        let mut state = CommandState::default();
        state.tap(-1, 0., 60.);
        state.tap(21, 0., 60.);
        state.note_press(usize::MAX, 0.);
        assert!(edges(&state).is_empty());
        let mut held = [false; 21];
        held[19] = true;
        state.update(held, 1.);
        state.sent();
        state.update(held, 2.);
        assert!(edges(&state).is_empty());
        state.update([false; 21], 3.);
        assert_eq!(edges(&state), [(19, 1)]);
    }

    #[test]
    fn overflow_emits_full_sync_and_mouse_changes_track_activity() {
        let mut state = CommandState::default();
        for step in 0..4097 {
            let mut held = [false; 21];
            held[1] = step % 2 == 0;
            state.update(held, step as f64);
        }
        assert_eq!(state.edges.len(), 22);
        assert!(state.held[1]);
        state.sent();
        state.set_mouse(false, [1, 2]);
        assert!(!state.changed);
        state.set_mouse(true, [1, 2]);
        assert!(state.changed);
        state.sent();
        state.set_mouse(false, [1, 2]);
        assert!(state.changed);
    }
}
