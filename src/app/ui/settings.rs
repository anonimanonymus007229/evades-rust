use super::*;

impl App {
    pub(in crate::app) fn settings_ui(&mut self, ctx: &egui::Context) {
        let mut open = self.settings_open;
        egui::Window::new("Settings")
            .open(&mut open)
            .default_size([720., 560.])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for tab in ["Interface", "Gameplay", "Visual", "Controls", "Client"] {
                        if ui.selectable_label(self.tab == tab, tab).clicked() {
                            self.tab = tab.into();
                        }
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.search).hint_text("Search all settings"),
                );
                let filter = self.search.to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(430.)
                    .show(ui, |ui| {
                        for spec in &self.catalog.settings {
                            if !spec.supported()
                                || (filter.is_empty() && spec.tab != self.tab)
                                || (!filter.is_empty()
                                    && !spec.label.to_lowercase().contains(&filter))
                            {
                                continue;
                            }
                            let v = self
                                .config
                                .game
                                .entry(spec.name.clone())
                                .or_insert_with(|| spec.default.clone());
                            match spec.r#type.as_str() {
                                "bool" => {
                                    let mut b = v.as_bool().unwrap_or(false);
                                    if ui.checkbox(&mut b, &spec.label).changed() {
                                        *v = b.into();
                                        self.settings_dirty = true;
                                        self.preferences_dirty = true;
                                    }
                                }
                                "float" => {
                                    let mut f = v.as_f64().unwrap_or(0.);
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut f, spec.min..=spec.max)
                                                .text(&spec.label),
                                        )
                                        .changed()
                                    {
                                        *v = f.into();
                                        self.settings_dirty = true;
                                        self.preferences_dirty = true;
                                    }
                                }
                                _ => {
                                    let mut c = v.as_u64().unwrap_or(0) as usize;
                                    ui.horizontal(|ui| {
                                        ui.label(&spec.label);
                                        egui::ComboBox::from_id_salt(&spec.name)
                                            .selected_text(
                                                spec.options
                                                    .get(c)
                                                    .map(String::as_str)
                                                    .unwrap_or("Unknown"),
                                            )
                                            .show_ui(ui, |ui| {
                                                for (i, s) in spec.options.iter().enumerate() {
                                                    if ui.selectable_value(&mut c, i, s).changed() {
                                                        self.settings_dirty = true;
                                                        self.preferences_dirty = true;
                                                    }
                                                }
                                            });
                                    });
                                    *v = c.into();
                                }
                            }
                        }
                        if (self.tab == "Client" && filter.is_empty())
                            || matches_search(
                                &filter,
                                &[
                                    "graphics api",
                                    "vulkan",
                                    "opengl",
                                    "vsync",
                                    "fps limit",
                                    "player names",
                                    "arena grid",
                                    "debug diagnostics",
                                    "display mode",
                                    "windowed",
                                    "borderless",
                                    "fullscreen",
                                ],
                            )
                        {
                            ui.horizontal(|ui| {
                                ui.label("Graphics API");
                                self.preferences_dirty |= ui
                                    .selectable_value(
                                        &mut self.config.backend,
                                        Backend::Vulkan,
                                        "Vulkan",
                                    )
                                    .changed();
                                self.preferences_dirty |= ui
                                    .selectable_value(
                                        &mut self.config.backend,
                                        Backend::Opengl,
                                        "OpenGL",
                                    )
                                    .changed();
                            });
                            ui.label(format!(
                                "Active: {}. Changing API requires restart.",
                                self.active_backend.name()
                            ));
                            if (self.active_backend != self.config.backend
                                || self.active_vsync != self.config.vsync)
                                && ui
                                    .add_enabled(
                                        self.smoke.is_none(),
                                        egui::Button::new("Save and restart renderer"),
                                    )
                                    .clicked()
                                && self.save_config()
                            {
                                self.restart.store(true, Ordering::Relaxed);
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            self.preferences_dirty |= ui
                                .checkbox(&mut self.config.vsync, "VSync (restart required)")
                                .changed();
                            self.preferences_dirty |= ui
                                .add(
                                    egui::Slider::new(&mut self.config.fps_limit, 0..=240)
                                        .text("FPS limit (0 = unlimited)"),
                                )
                                .changed();
                            self.preferences_dirty |= ui
                                .checkbox(&mut self.config.show_names, "Player names")
                                .changed();
                            self.preferences_dirty |= ui
                                .checkbox(&mut self.config.show_grid, "Arena grid")
                                .changed();
                            self.preferences_dirty |= ui
                                .checkbox(&mut self.config.debug, "Debug diagnostics")
                                .changed();
                            for (i, name) in ["Windowed", "Borderless fullscreen", "Fullscreen"]
                                .iter()
                                .enumerate()
                            {
                                if ui
                                    .selectable_value(&mut self.config.display_mode, i as u8, *name)
                                    .changed()
                                {
                                    self.preferences_dirty = true;
                                    self.apply_display_mode();
                                }
                            }
                        }
                        if (self.tab == "Visual" && filter.is_empty())
                            || matches_search(&filter, &["debug entity properties", "players"])
                        {
                            self.preferences_dirty |= ui
                                .checkbox(
                                    &mut self.config.entity_properties,
                                    "Debug entity properties",
                                )
                                .changed();
                            ui.indent("entity_properties", |ui| {
                                self.preferences_dirty |= ui
                                    .add_enabled(
                                        self.config.entity_properties,
                                        egui::Checkbox::new(
                                            &mut self.config.entity_properties_players,
                                            "Players",
                                        ),
                                    )
                                    .changed();
                            });
                        }
                        if (self.tab == "Controls" && filter.is_empty())
                            || matches_search(
                                &filter,
                                &[
                                    "interpolate movement",
                                    "binding loadout",
                                    "up",
                                    "down",
                                    "left",
                                    "right",
                                    "focus",
                                    "ability",
                                    "upgrade",
                                    "action",
                                ],
                            )
                        {
                            self.preferences_dirty |= ui
                                .checkbox(&mut self.config.interpolate, "Interpolate movement")
                                .changed();
                            ui.horizontal(|ui| {
                                ui.label("Binding loadout");
                                for n in 0..3 {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.loadout,
                                            n,
                                            format!("{}", n + 1),
                                        )
                                        .changed()
                                    {
                                        self.input.release_all();
                                        self.preferences_dirty = true;
                                    }
                                }
                            });
                            for (action, _, _) in ACTIONS {
                                ui.horizontal(|ui| {
                                    ui.label(action);
                                    for slot in 0..2 {
                                        let text = self.config.bindings[self.config.loadout]
                                            .get(action)
                                            .and_then(|b| b.keys[slot].as_deref())
                                            .unwrap_or("Unbound");
                                        if ui
                                            .button(
                                                if self
                                                    .binding_capture
                                                    .as_ref()
                                                    .is_some_and(|(a, s)| a == action && *s == slot)
                                                {
                                                    "Press a key…"
                                                } else {
                                                    text
                                                },
                                            )
                                            .clicked()
                                        {
                                            self.binding_capture = Some((action.into(), slot));
                                            self.input.release_all();
                                        }
                                        if ui.small_button("×").clicked()
                                            && let Some(b) = self.config.bindings
                                                [self.config.loadout]
                                                .get_mut(action)
                                        {
                                            b.keys[slot] = None;
                                            self.preferences_dirty = true;
                                        }
                                    }
                                });
                            }
                        }
                    });
                if ui
                    .button("Restore game settings and binding defaults")
                    .clicked()
                {
                    self.config.game = self
                        .catalog
                        .settings
                        .iter()
                        .map(|s| (s.name.clone(), s.default.clone()))
                        .collect();
                    self.config.bindings = Config::default().bindings;
                    self.settings_dirty = true;
                    self.preferences_dirty = true;
                    self.input.release_all();
                }
                if ui.button("Save").clicked() {
                    self.save_config();
                }
                ui.label(&self.status);
            });
        if self.settings_open && !open && self.preferences_dirty {
            self.save_config();
        }
        self.settings_open = open;
        if let Some((action, slot)) = self.binding_capture.clone() {
            let key = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Key {
                        physical_key,
                        key,
                        pressed: true,
                        repeat: false,
                        ..
                    } = e
                    {
                        Some(format!("{:?}", physical_key.unwrap_or(*key)))
                    } else {
                        None
                    }
                })
            });
            if let Some(key) = key {
                if key != "Escape" {
                    for b in self.config.bindings[self.config.loadout].values_mut() {
                        for v in &mut b.keys {
                            if v.as_ref() == Some(&key) {
                                *v = None;
                            }
                        }
                    }
                    self.config.bindings[self.config.loadout]
                        .entry(action)
                        .or_default()
                        .keys[slot] = Some(key);
                    self.preferences_dirty = true;
                }
                self.binding_capture = None;
            }
        }
    }
}

pub(in crate::app) fn matches_search(query: &str, labels: &[&str]) -> bool {
    !query.is_empty() && labels.iter().any(|s| s.contains(query))
}
