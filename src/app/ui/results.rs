use super::*;

impl App {
    pub(in crate::app) fn results_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.phase != Phase::Results
            || self.settings_open
            || self.console_open
            || self.binding_capture.is_some()
            || ctx.egui_wants_keyboard_input()
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return false;
        }
        // egui maps the main and keypad Enter keys to Key::Enter.
        let (quit, replay) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Space),
            )
        });
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if replay {
            self.connect(Auth::Cached);
        }
        quit || replay
    }
}

impl App {
    pub(in crate::app) fn results_ui(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(80.);
            ui.heading(match self.summary.end {
                RunEnd::Death => "You died",
                RunEnd::Surrender => "You surrendered",
                RunEnd::Interrupted => "Run interrupted",
            });
            ui.label(format!(
                "{} area {} | Level {} | {} rescues",
                self.summary.region, self.summary.area, self.summary.level, self.summary.rescues
            ));
            ui.label(format!(
                "Survival {} | Active {}",
                format_duration(self.summary.survival.max(0) as u64),
                format_duration(self.summary.active.max(0) as u64)
            ));
            ui.label(&self.status);
            if ui.button("Play again (new connection)").clicked() {
                self.connect(Auth::Cached);
            }
            if ui.button("Log out").clicked() {
                self.logout();
            }
        });
    }
}
