//! Screen composition; world rendering stays in render.
use super::*;
mod chat;
mod heroes;
mod hud;
mod hud_text;
mod login;
mod results;
mod settings;
mod stats;
mod widgets;

#[cfg(test)]
pub(super) use chat::*;
pub(super) use heroes::*;
pub(super) use hud::*;
pub(super) use hud_text::*;
#[cfg(test)]
pub(super) use login::*;
#[cfg(test)]
pub(super) use settings::*;
pub(super) use stats::*;
pub(super) use widgets::*;

impl App {
    pub(in crate::app) fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.pace_ui(&ctx);
        self.frames += 1;
        let now = self.now();
        let canvas = ui.max_rect();
        if self.smoke.is_some_and(|n| self.frames >= n) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // The game setting scales the playing HUD, not the sign-in/hero menus.
        // World rendering retains its physical-DPI invariant while Playing.
        let scale = if self.phase == Phase::Playing {
            self.config.number("interface_scale").clamp(0.4, 1.)
        } else {
            1.
        };
        if (ctx.zoom_factor() - scale).abs() > 0.001 {
            ctx.set_zoom_factor(scale);
        }
        let results_key = self.results_keys(&ctx);
        if self.binding_capture.is_none() && ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.console_open = !self.console_open;
            self.input.release_all();
        }
        if self.binding_capture.is_none()
            && ctx.input(|i| {
                i.key_pressed(egui::Key::F11) || i.modifiers.alt && i.key_pressed(egui::Key::Enter)
            })
        {
            self.config.display_mode = if self.config.display_mode == 0 { 1 } else { 0 };
            self.preferences_dirty = true;
            self.apply_display_mode();
        }
        if self.phase == Phase::Playing
            && !self.settings_open
            && !self.console_open
            && !self.chat_open
            && ctx.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.alt)
        {
            self.chat_open = true;
            self.chat_focus = true;
            self.input.release_all();
        }
        if !results_key && !self.chat_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.phase == Phase::Heroes && !self.settings_open && !self.console_open {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.input.release_all();
        }
        if !self.chat_open
            && !self.console_open
            && !ctx.egui_wants_keyboard_input()
            && self.binding_capture.is_none()
        {
            if ctx.input(|i| i.key_pressed(egui::Key::O) || i.key_pressed(egui::Key::Escape)) {
                self.settings_open = !self.settings_open;
                self.input.release_all();
            }
            if !self.settings_open && ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
                self.show_minimap = !self.show_minimap;
            }
            for (key, setting) in [
                (egui::Key::F3, "display_performance_stats"),
                (egui::Key::L, "display_leaderboard"),
            ] {
                if ctx.input(|i| i.key_pressed(key)) {
                    let value = !self.config.flag(setting);
                    self.config.game.insert(setting.into(), value.into());
                    self.settings_dirty = true;
                    self.preferences_dirty = true;
                }
            }
        }
        self.session
            .update_prediction(now, 0., self.config.flag("client_prediction"));
        let gameplay = self.phase == Phase::Playing
            && !self.settings_open
            && !self.chat_open
            && !self.console_open
            && self.binding_capture.is_none();
        self.input.set_tick_rate(self.session.world.tick_rate);
        self.input.update(&ctx, &self.config, canvas, now, gameplay);
        self.session
            .update_prediction(now, self.frame_dt, self.config.flag("client_prediction"));
        match self.phase {
            Phase::Login => self.login_ui(ui),
            Phase::Heroes => self.heroes_ui(ui),
            Phase::Playing => {
                self.scene.paint(
                    ui.painter(),
                    canvas,
                    &self.session.world,
                    &self.catalog,
                    &self.atlas,
                    &self.config,
                    now,
                );
                self.hud(&ctx);
            }
            Phase::Results => self.results_ui(ui),
        }
        if matches!(self.phase, Phase::Playing | Phase::Results) {
            egui::Area::new(egui::Id::unique("client-menu"))
                .anchor(Align2::RIGHT_TOP, [-10., 8.])
                .show(&ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Settings").clicked() {
                            self.settings_open = !self.settings_open;
                            self.input.release_all();
                        }
                        if ui.button("F1 Console").clicked() {
                            self.console_open = !self.console_open;
                            self.input.release_all();
                        }
                        if ui.button("Stats").clicked() {
                            self.stats.open = !self.stats.open;
                            self.input.release_all();
                        }
                        if self.phase != Phase::Login && ui.button("Log out").clicked() {
                            self.logout();
                        }
                    });
                    if self.config.flag("display_performance_stats") {
                        ui.label(format!(
                            "{} | {:.0} fps | {:.0} ms",
                            self.active_backend.name(),
                            1. / self.frame_dt.max(0.001),
                            self.session.ping_ms
                        ));
                    }
                    if self.config.debug {
                        ui.label(format!(
                            "entities {} | seq {} | prediction {} | pending {}",
                            self.session.world.entities.len(),
                            self.session.world.last_sequence,
                            self.session.prediction.active(),
                            self.session.prediction.pending_count()
                        ));
                    }
                });
        }
        if self.settings_open {
            self.settings_ui(&ctx);
        } else {
            self.binding_capture = None;
        }
        if self.console_open {
            let mut open = self.console_open;
            egui::Window::new("Log Console — F1")
                .open(&mut open)
                .default_size([760., 350.])
                .show(&ctx, |ui| {
                    ui.horizontal(|ui| {
                        let mut enabled = self.capture.enabled;
                        if ui.checkbox(&mut enabled, "Capture").changed() {
                            self.set_capture_enabled(enabled, now);
                        }
                        if self.capture.enabled {
                            let s = self.capture.stats();
                            let dropped = if s.dropped > 0 {
                                format!(" · {} dropped", s.dropped)
                            } else {
                                String::new()
                            };
                            ui.label(
                                RichText::new(format!(
                                    "REC · {} frames · {} inputs · {:.1} KB{dropped}",
                                    s.frames,
                                    s.inputs,
                                    s.bytes as f64 / 1024.0
                                ))
                                .color(Color32::from_rgb(255, 96, 96)),
                            );
                            if ui.button("Discard").clicked() {
                                self.capture.discard();
                                self.log("Capture discarded.");
                            }
                        } else if let Some(path) = &self.capture.last_saved {
                            ui.small(format!("Last saved: {}", path.display()));
                        }
                    });
                    ui.small(format!(
                        "Capture saves JSONL to {} when disabled (inputs, local player, entities, abilities, effects, area/zones; excludes chat, names, credentials).",
                        self.paths.directory.join("captures").display()
                    ));
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for l in &self.logs {
                                ui.monospace(l);
                            }
                        });
                });
            self.console_open = open;
        }
        if self.stats.open && matches!(self.phase, Phase::Playing | Phase::Results) {
            self.stats_ui(&ctx, canvas);
        }
        if self.phase == Phase::Playing && self.session.world.own().is_none() {
            ui.painter().text(
                canvas.center(),
                Align2::CENTER_CENTER,
                &self.status,
                FontId::proportional(18.),
                Color32::WHITE,
            );
        }
        self.send_inputs(now);
        ctx.request_repaint_after(self.repaint_delay(Instant::now()));
    }
}
