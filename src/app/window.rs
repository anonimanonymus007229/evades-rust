use super::*;

impl App {
    pub(in crate::app) fn apply_display_mode(&mut self) {
        let Some(window) = &self.window else {
            self.status = "Native window unavailable: display mode cannot be changed".into();
            self.config.display_mode = 0;
            return;
        };
        let was_windowed = window.fullscreen().is_none();
        if was_windowed && self.config.display_mode != 0 {
            self.windowed_size = Some(window.inner_size());
        }
        match self.config.display_mode {
            0 => {
                window.set_fullscreen(None);
                if let Some(size) = self.windowed_size {
                    let _ = window.request_inner_size(size);
                }
            }
            1 => window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(
                window.current_monitor(),
            ))),
            _ => {
                let mode = window.current_monitor().and_then(|m| {
                    let size = m.size();
                    m.video_modes()
                        .filter(|v| v.size() == size)
                        .max_by_key(|v| (v.refresh_rate_millihertz(), v.bit_depth()))
                });
                if let Some(mode) = mode {
                    window.set_fullscreen(Some(winit::window::Fullscreen::Exclusive(mode)));
                } else {
                    self.status =
                        "Exclusive fullscreen unavailable: no matching monitor video mode".into();
                    self.config.display_mode = if was_windowed { 0 } else { 1 };
                }
            }
        }
    }
    pub(in crate::app) fn pace_ui(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        if self.last_ui_frame == Some(frame) {
            return;
        }
        self.last_ui_frame = Some(frame);
        let interval =
            presentation_interval(&self.config, ctx.input(|i| i.focused), self.smoke.is_some());
        let mut now = Instant::now();
        let deadline = next_ui_start(self.last_ui_start, interval, now);
        // Input-driven redraws bypass repaint timers. Pace the UI thread here,
        // once per presentation frame (not once per egui layout pass).
        while now < deadline {
            std::thread::sleep(deadline - now);
            now = Instant::now();
        }
        self.last_ui_start = Some(now);
    }
    pub(in crate::app) fn repaint_delay(&self, now: Instant) -> Duration {
        if self.smoke.is_some() {
            return Duration::ZERO;
        }
        next_ui_start(
            self.last_ui_start,
            presentation_interval(&self.config, self.focused, false),
            now,
        )
        .saturating_duration_since(now)
    }
    pub(in crate::app) fn save_config(&mut self) -> bool {
        if self.smoke.is_some() {
            return true;
        }
        match self
            .config
            .save(&self.paths.directory.join("settings.json"))
        {
            Ok(()) => {
                self.preferences_dirty = false;
                self.local_settings = true;
                true
            }
            Err(e) => {
                self.log(e);
                false
            }
        }
    }
}

pub(in crate::app) fn frame_delay(config: &Config) -> Duration {
    if config.fps_limit == 0 {
        Duration::ZERO
    } else {
        Duration::from_secs_f64(1. / f64::from(config.fps_limit))
    }
}
pub(in crate::app) fn presentation_interval(
    config: &Config,
    focused: bool,
    smoke: bool,
) -> Duration {
    let configured = frame_delay(config);
    if focused || smoke {
        configured
    } else {
        // Cap background redraws too, including mouse/window-event redraws.
        configured.max(Duration::from_millis(100))
    }
}
// A stall consumes missed intervals instead of queuing catch-up frames. Rate
// changes always use the current interval and the last actual UI frame start.
pub(in crate::app) fn next_ui_start(
    last_start: Option<Instant>,
    interval: Duration,
    now: Instant,
) -> Instant {
    if interval.is_zero() {
        now
    } else {
        last_start.map_or(now, |start| (start + interval).max(now))
    }
}
// C++ Hud::drawHeroBar uses Segoe UI 15px (SDL_ttf height 20), in physical
// interface units. Scale only this painter so egui's global zoom/DPI is not
// applied a second time to the native reference geometry.
