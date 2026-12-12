use crate::{
    game::commands::CommandState,
    proto::ClientPayload,
    settings::{ACTIONS, Config},
};
use eframe::egui;
use std::collections::HashSet;

// UI/device acquisition only; outgoing command semantics live in CommandState.
pub struct Input {
    physical: HashSet<String>,
    pub commands: CommandState,
    pub mouse_toggled: bool,
    pad: Option<gilrs::Gilrs>,
    active_pad: Option<gilrs::GamepadId>,
    pad_buttons: HashSet<gilrs::Button>,
    stick: [f32; 2],
}
impl Default for Input {
    fn default() -> Self {
        Self::with_pad(gilrs::Gilrs::new().ok())
    }
}
impl Input {
    fn with_pad(pad: Option<gilrs::Gilrs>) -> Self {
        Self {
            physical: HashSet::new(),
            commands: CommandState::default(),
            mouse_toggled: false,
            pad,
            active_pad: None,
            pad_buttons: HashSet::new(),
            stick: [0.; 2],
        }
    }
    pub fn set_tick_rate(&mut self, rate: f32) {
        self.commands.set_tick_rate(rate);
    }
    pub fn release_all(&mut self) {
        self.physical.clear();
        self.pad_buttons.clear();
        self.mouse_toggled = false;
        self.stick = [0.; 2];
        self.commands.release_all();
    }
    pub fn tap(&mut self, key: i32, now: f64, tick_rate: f32) {
        self.commands.tap(key, now, tick_rate);
    }
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        cfg: &Config,
        canvas: egui::Rect,
        now: f64,
        gameplay: bool,
    ) {
        let mut mouse_active = self.commands.mouse_active;
        let mut mouse = self.commands.mouse;
        let focused = ctx.input(|i| i.focused);
        let capture = !gameplay || ctx.egui_wants_keyboard_input() || !focused;
        let pointer_captured = ctx.egui_wants_pointer_input();
        let world_scale = cfg.zoom / ctx.pixels_per_point();
        if capture {
            self.physical.clear();
            self.commands.cancel_taps();
        }
        if !focused {
            self.mouse_toggled = false;
        }
        ctx.input(|i| {
            for event in &i.events {
                if let egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    ..
                } = event
                {
                    let name = format!("{:?}", physical_key.unwrap_or(*key));
                    if !pressed {
                        self.physical.remove(&name);
                    } else if !capture && !repeat {
                        self.physical.insert(name.clone());
                        for (action, wire_key, _) in ACTIONS {
                            if cfg.bindings[cfg.loadout]
                                .get(action)
                                .is_some_and(|b| b.keys.iter().flatten().any(|s| s == &name))
                            {
                                self.commands.note_press(wire_key as usize, now);
                            }
                        }
                    }
                }
            }
            if !capture && i.modifiers.shift {
                self.physical.insert("Shift".into());
            } else {
                self.physical.remove("Shift");
            }
            if !capture && !pointer_captured && i.pointer.primary_pressed() {
                self.mouse_toggled = !self.mouse_toggled;
            }
            mouse_active = cfg.flag("enable_mouse_movement")
                && !capture
                && if cfg.flag("toggle_mouse_movement") {
                    self.mouse_toggled
                } else {
                    i.pointer.primary_down() && !pointer_captured
                };
            let p = i.pointer.hover_pos().unwrap_or(canvas.center());
            mouse = [
                mouse_axis(p.x - canvas.center().x, world_scale),
                mouse_axis(p.y - canvas.center().y, world_scale),
            ];
        });
        self.poll_pad(now, !capture);
        let deadzone = cfg.number("joystick_deadzone").clamp(0., 0.95);
        let length = self.stick[0].hypot(self.stick[1]);
        if !capture && length > deadzone {
            let gain = ((length - deadzone) / (1. - deadzone)).clamp(0., 1.);
            mouse_active = true;
            mouse = [
                (self.stick[0] / length * gain * 150.).round() as i32,
                (-self.stick[1] / length * gain * 150.).round() as i32,
            ];
        }
        self.commands.set_mouse(mouse_active, mouse);
        let mut desired = [false; 21];
        if !capture {
            for (action, key, _) in ACTIONS {
                let bound = cfg.bindings[cfg.loadout]
                    .get(action)
                    .is_some_and(|b| b.keys.iter().flatten().any(|s| self.physical.contains(s)));
                desired[key as usize] = bound
                    || self
                        .pad_buttons
                        .iter()
                        .any(|&button| pad_key(button) == Some(key as usize));
            }
        }
        self.commands.update(desired, now);
    }
    pub fn append(&self, payload: &mut ClientPayload) {
        self.commands.append(payload);
    }
    pub fn sent(&mut self) {
        self.commands.sent();
    }
    fn pad_button(&mut self, button: gilrs::Button, down: bool, now: f64, accept_presses: bool) {
        if let Some(index) = pad_key(button) {
            if down {
                if self.pad_buttons.insert(button) && accept_presses {
                    self.commands.note_press(index, now);
                }
            } else {
                self.pad_buttons.remove(&button);
            }
        }
    }
    fn poll_pad(&mut self, now: f64, accept_presses: bool) {
        use gilrs::{Axis, EventType};
        while let Some(event) = self.pad.as_mut().and_then(gilrs::Gilrs::next_event) {
            if self.active_pad.is_none() {
                self.active_pad = Some(event.id);
            }
            if self.active_pad != Some(event.id) {
                continue;
            }
            match event.event {
                EventType::Disconnected => {
                    self.active_pad = None;
                    self.pad_buttons.clear();
                    self.stick = [0.; 2];
                }
                EventType::AxisChanged(Axis::LeftStickX, x, _) => self.stick[0] = x,
                EventType::AxisChanged(Axis::LeftStickY, y, _) => self.stick[1] = y,
                EventType::ButtonPressed(button, _) => {
                    self.pad_button(button, true, now, accept_presses)
                }
                EventType::ButtonReleased(button, _) => {
                    self.pad_button(button, false, now, accept_presses)
                }
                _ => {}
            }
        }
    }
}
fn pad_key(button: gilrs::Button) -> Option<usize> {
    use gilrs::Button;
    Some(match button {
        Button::South => 1,
        Button::East => 3,
        Button::West => 2,
        Button::North => 4,
        Button::LeftTrigger => 8,
        Button::RightTrigger => 4,
        Button::DPadUp => 19,
        Button::DPadDown => 6,
        Button::DPadLeft => 9,
        Button::DPadRight => 10,
        _ => return None,
    })
}
pub fn mouse_axis(offset: f32, scale: f32) -> i32 {
    if !offset.is_finite() || !scale.is_finite() || scale <= 0. {
        return 0;
    }
    (f64::from(offset) / f64::from(scale) + 0.5)
        .floor()
        .clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    fn edges(input: &Input) -> Vec<crate::proto::Key> {
        let mut payload = ClientPayload::default();
        input.append(&mut payload);
        payload.keys
    }
    fn update(
        input: &mut Input,
        ctx: &egui::Context,
        cfg: &Config,
        now: f64,
        events: Vec<egui::Event>,
    ) {
        let raw = egui::RawInput {
            events,
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            input.update(
                ui.ctx(),
                cfg,
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 720.)),
                now,
                true,
            )
        });
        output.textures_delta.clear(); // Headless test intentionally has no GPU consumer.
    }
    fn key(key: egui::Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Default::default(),
        }
    }
    #[test]
    fn browser_mouse_rounding() {
        assert_eq!(mouse_axis(-1., 2.), 0);
        assert_eq!(mouse_axis(1., 2.), 1);
        assert_eq!(mouse_axis(100., 0.5), 200);
        assert_eq!(mouse_axis(f32::NAN, 1.), 0);
    }
    #[test]
    fn same_frame_keyboard_tap_survives_until_sent_and_tick() {
        let mut input = Input::with_pad(None);
        let ctx = egui::Context::default();
        let cfg = Config::default();
        update(
            &mut input,
            &ctx,
            &cfg,
            1.,
            vec![key(egui::Key::Num1, true), key(egui::Key::Num1, false)],
        );
        let mut payload = ClientPayload::default();
        input.append(&mut payload);
        assert_eq!(payload.keys.len(), 1);
        assert_eq!(
            (payload.keys[0].key_type, payload.keys[0].key_event),
            (1, 0)
        );
        update(&mut input, &ctx, &cfg, 2., vec![]);
        assert!(input.commands.held[1], "unsent press cannot disappear");
        input.sent();
        update(&mut input, &ctx, &cfg, 2.005, vec![]);
        assert!(input.commands.held[1]);
        update(&mut input, &ctx, &cfg, 2.020, vec![]);
        assert!(!input.commands.held[1]);
        assert_eq!(edges(&input).last().unwrap().key_event, 1);
    }
    #[test]
    fn hud_tap_is_included_before_same_frame_payload_acknowledgement() {
        let mut input = Input::with_pad(None);
        let ctx = egui::Context::default();
        let cfg = Config::default();
        update(&mut input, &ctx, &cfg, 1., vec![]);
        input.tap(1, 1.001, 30.);
        assert!(input.commands.changed);
        let mut payload = ClientPayload::default();
        payload.message = "unrelated synthetic chat".into();
        payload.set(ClientPayload::FIELD_MESSAGE);
        input.append(&mut payload);
        assert_eq!(payload.keys.len(), 1);
        assert_eq!(
            (payload.keys[0].key_type, payload.keys[0].key_event),
            (1, 0)
        );
        input.sent();
        update(&mut input, &ctx, &cfg, 1.1, vec![]);
        assert!(!input.commands.held[1]);
        assert_eq!(
            (edges(&input)[0].key_type, edges(&input)[0].key_event),
            (1, 1)
        );
    }
    #[test]
    fn thirty_hz_world_retains_short_press_for_a_full_tick() {
        let mut input = Input::with_pad(None);
        let ctx = egui::Context::default();
        let cfg = Config::default();
        input.set_tick_rate(30.);
        update(
            &mut input,
            &ctx,
            &cfg,
            1.,
            vec![key(egui::Key::Num1, true), key(egui::Key::Num1, false)],
        );
        input.sent();
        update(&mut input, &ctx, &cfg, 1.020, vec![]);
        assert!(
            input.commands.held[1],
            "30Hz press must outlive a 60Hz tick"
        );
        update(&mut input, &ctx, &cfg, 1.034, vec![]);
        assert!(!input.commands.held[1]);
    }
    #[test]
    fn same_poll_controller_tap_is_not_lost() {
        let mut input = Input::with_pad(None);
        let ctx = egui::Context::default();
        let cfg = Config::default();
        input.pad_button(gilrs::Button::South, true, 1., true);
        input.pad_button(gilrs::Button::South, false, 1., true);
        update(&mut input, &ctx, &cfg, 1., vec![]);
        assert!(input.commands.held[1]);
        assert_eq!(
            (edges(&input)[0].key_type, edges(&input)[0].key_event),
            (1, 0)
        );
    }
    #[test]
    fn shared_binding_does_not_emit_duplicate_down_or_early_release() {
        let mut input = Input::with_pad(None);
        let ctx = egui::Context::default();
        let cfg = Config::default();
        update(&mut input, &ctx, &cfg, 1., vec![key(egui::Key::W, true)]);
        input.sent();
        update(
            &mut input,
            &ctx,
            &cfg,
            1.1,
            vec![
                key(egui::Key::ArrowUp, true),
                key(egui::Key::ArrowUp, false),
            ],
        );
        assert!(input.commands.held[19]);
        assert!(edges(&input).is_empty());
        update(&mut input, &ctx, &cfg, 1.2, vec![key(egui::Key::W, false)]);
        assert!(!input.commands.held[19]);
        assert_eq!(edges(&input).len(), 1);
        assert_eq!(edges(&input)[0].key_event, 1);
    }
    #[test]
    fn shared_controller_action_stays_held_until_both_buttons_are_released() {
        use gilrs::Button;
        for (first, second) in [
            (Button::North, Button::RightTrigger),
            (Button::RightTrigger, Button::North),
        ] {
            let mut input = Input::with_pad(None);
            let ctx = egui::Context::default();
            let cfg = Config::default();
            input.pad_button(first, true, 1., true);
            update(&mut input, &ctx, &cfg, 1., vec![]);
            assert_eq!(edges(&input).len(), 1);
            assert_eq!(
                (edges(&input)[0].key_type, edges(&input)[0].key_event),
                (4, 0)
            );
            input.sent();
            // Repeated press events must not leave a phantom held source.
            input.pad_button(first, true, 1.1, true);
            input.pad_button(second, true, 1.1, true);
            update(&mut input, &ctx, &cfg, 1.1, vec![]);
            assert!(edges(&input).is_empty());
            input.pad_button(first, false, 1.2, true);
            update(&mut input, &ctx, &cfg, 1.2, vec![]);
            assert!(input.commands.held[4]);
            assert!(edges(&input).is_empty());
            input.pad_button(second, false, 1.3, true);
            update(&mut input, &ctx, &cfg, 1.3, vec![]);
            assert!(!input.commands.held[4]);
            assert_eq!(edges(&input).len(), 1);
            assert_eq!(
                (edges(&input)[0].key_type, edges(&input)[0].key_event),
                (4, 1)
            );
        }
    }

    #[test]
    fn release_all_clears_both_controller_sources() {
        let mut input = Input::with_pad(None);
        let ctx = egui::Context::default();
        let cfg = Config::default();
        input.pad_button(gilrs::Button::North, true, 1., true);
        input.pad_button(gilrs::Button::RightTrigger, true, 1., true);
        update(&mut input, &ctx, &cfg, 1., vec![]);
        input.sent();
        input.release_all();
        update(&mut input, &ctx, &cfg, 2., vec![]);
        assert!(!input.commands.held[4]);
        assert_eq!(edges(&input).len(), 1);
        assert_eq!(edges(&input)[0].key_event, 1);
    }

    #[test]
    fn right_shoulder_is_action_not_upgrade() {
        assert_eq!(pad_key(gilrs::Button::RightTrigger), Some(4));
    }
    #[test]
    fn focus_release_cancels_queued_press_latches() {
        let mut input = Input::with_pad(None);
        input.tap(1, 1., 60.);
        input.release_all();
        input.commands.update([false; 21], 1.001);
        assert!(!input.commands.held.iter().any(|v| *v));
        assert_eq!(edges(&input).len(), 2);
    }
}
