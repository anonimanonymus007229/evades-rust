use super::*;

impl App {
    pub(in crate::app) fn menu_tools(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Settings").clicked() {
                self.settings_open = !self.settings_open;
                self.input.release_all();
            }
            if ui.small_button("Console · F1").clicked() {
                self.console_open = !self.console_open;
                self.input.release_all();
            }
            if self.config.flag("display_performance_stats") {
                ui.small(format!(
                    "{} · {:.0} fps · {:.0} ms",
                    self.active_backend.name(),
                    1. / self.frame_dt.max(0.001),
                    self.session.ping_ms
                ));
            }
        });
        if self.config.debug {
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "entities {} · seq {} · prediction {} · pending {}",
                        self.session.world.entities.len(),
                        self.session.world.last_sequence,
                        self.session.prediction.active(),
                        self.session.prediction.pending_count()
                    ))
                    .size(11.)
                    .color(MENU_MUTED),
                )
                .wrap(),
            );
        }
    }
    pub(in crate::app) fn login_ui(&mut self, ui: &mut egui::Ui) {
        paint_menu_background(ui.painter(), ui.max_rect());
        let width = (ui.available_width() - 24.).clamp(180., 500.);
        let compact = ui.available_height() < 560.;
        let margin: i8 = if width < 360. || compact { 16 } else { 26 };
        let top = ((ui.available_height() - 690.) * 0.5).clamp(12., 72.);
        egui::ScrollArea::vertical().id_salt("login-scroll").auto_shrink([false,false])
            .scroll_bar_visibility(if compact { egui::scroll_area::ScrollBarVisibility::AlwaysVisible } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded })
            .show(ui,|ui|{
            ui.with_layout(egui::Layout::top_down(egui::Align::Center),|ui|{
                ui.add_space(top);
                menu_frame().inner_margin(margin).show(ui,|ui|{
                    ui.set_width((width-f32::from(margin)*2.).max(120.));
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min),|ui|{
                    menu_style(ui);
                    ui.vertical_centered(|ui|{
                        ui.label(RichText::new("EVADES").size(if compact { 28. } else { 38. }).strong().color(MENU_TEXT));
                    });
                    ui.add_space(14.);
                    let busy=self.login_busy();
                    ui.add_enabled_ui(!busy,|ui|{
                        ui.horizontal(|ui|{
                            if ui.selectable_label(!self.local_network,"Evades Network").clicked(){
                                self.select_local_network(false);
                            }
                            if ui.selectable_label(self.local_network,"Local Network").clicked(){
                                self.select_local_network(true);
                            }
                        });
                    });
                    ui.add_space(10.);
                    if self.local_network {
                        ui.label("Local server: 127.0.0.1:5000");
                        ui.small("Experimental local simulation. No Evades account required.");
                        if ui.add_enabled(!busy,egui::Button::new("Play locally").min_size(egui::vec2(ui.available_width(),34.))).clicked(){
                            self.connect(Auth::Local);
                        }
                    } else {
                    let tab_width=(ui.available_width()-12.)/3.;
                    ui.horizontal(|ui|{
                        ui.spacing_mut().item_spacing.x=6.;
                        for (mode,label) in [(AuthMode::Password,"Password"),(AuthMode::Cookies,"Cookies"),(AuthMode::Browser,"Browser")] {
                            if ui.add_sized([tab_width,34.],egui::Button::new(label).selected(self.auth_mode==mode)).clicked(){self.auth_mode=mode;}
                        }
                    });
                    ui.add_space(14.);
                    match self.auth_mode {
                        AuthMode::Password=>self.password_login_ui(ui),
                        AuthMode::Cookies=>self.cookie_login_ui(ui),
                        AuthMode::Browser=>self.browser_login_ui(ui),
                    }
                    ui.add_space(14.);ui.separator();ui.add_space(8.);
                    ui.label(RichText::new("OTHER WAYS TO PLAY").size(10.).color(MENU_MUTED));
                    let busy=self.login_busy();
                    ui.columns(2,|cols|{
                        if cols[0].add_enabled(!busy,egui::Button::new("Resume session").min_size(egui::vec2(cols[0].available_width(),34.))).on_hover_text("Resume this client's encrypted session; no browser access.").clicked(){self.connect(Auth::Cached);}
                        if cols[1].add_enabled(!busy,egui::Button::new("Play as guest").min_size(egui::vec2(cols[1].available_width(),34.))).clicked(){self.connect(Auth::Guest);}
                    });
                    ui.add_space(12.);
                    ui.label(RichText::new("DESTINATION").size(10.).color(MENU_MUTED));
                    ui.push_id("login-destination",|ui|self.server_picker(ui));
                    }
                    ui.add_space(12.);ui.separator();
                    ui.horizontal_wrapped(|ui|{
                        if busy{ui.spinner();}
                        ui.add(egui::Label::new(RichText::new(&self.status).size(12.).color(MENU_MUTED)).wrap());
                        if busy&&ui.small_button("Cancel connection").clicked(){self.restore_pending_auth();self.resume_play=false;self.close_transport();self.browser_discard=true;self.status="Canceled".into();}
                    });
                    ui.add_space(10.);self.menu_tools(ui);
                    if self.smoke.is_some(){ui.small("Offline smoke mode · authentication and account access disabled");}
                    });
                });
                ui.add_space(16.);
                ui.label(RichText::new("Native client · Vulkan / OpenGL").size(11.).color(MENU_MUTED));
                ui.add_space(16.);
            });
        });
    }
    pub(in crate::app) fn password_login_ui(&mut self, ui: &mut egui::Ui) {
        let username = menu_edit(
            ui,
            "login-username",
            &mut self.username,
            "Username",
            "Your account name",
            false,
        );
        ui.add_space(8.);
        let password = menu_edit(
            ui,
            "login-password",
            &mut self.password,
            "Password",
            "Your password",
            true,
        );
        ui.add_space(4.);
        ui.checkbox(&mut self.remember, "Remember this account");
        let enabled =
            !self.login_busy() && !self.username.trim().is_empty() && !self.password.is_empty();
        let enter = (username.lost_focus() || password.lost_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui
            .add_enabled(enabled, menu_primary("Sign in", ui.available_width()))
            .clicked()
            || enabled && enter
        {
            self.sign_in();
        }
        ui.add_space(6.);
        egui::CollapsingHeader::new(format!("Saved accounts ({})",self.accounts.len())).id_salt("saved-accounts-panel").show(ui,|ui|{
            ui.small("Passwords are encrypted for this Windows user. Selecting an account fills the fields above.");
            let mut selected=None;
            let query=self.username.to_lowercase();let exact=self.accounts.iter().any(|a|a.username.to_lowercase()==query);
            egui::ComboBox::from_id_salt("saved-account").width(ui.available_width()).selected_text("Choose a saved account…").show_ui(ui,|ui|{
                for(i,a)in self.accounts.iter().enumerate(){
                    if (exact||a.username.to_lowercase().starts_with(&query))&&ui.selectable_label(false,&a.username).clicked(){selected=Some(i);}
                }
            });
            if let Some(i)=selected{self.username=self.accounts[i].username.clone();clear_secret(&mut self.password);self.password=self.accounts[i].password.clone();self.remember=true;}
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(self.smoke.is_none(),egui::Button::new("Forget this account")).clicked(){self.forget_saved_accounts(false);}
                if ui.add_enabled(self.smoke.is_none(),egui::Button::new("Forget all accounts")).clicked(){self.forget_saved_accounts(true);}
            });
        });
    }
    pub(in crate::app) fn cookie_login_ui(&mut self, ui: &mut egui::Ui) {
        ui.add(
            egui::Label::new(
                RichText::new("Paste the two evades.io cookie values. Surrounding double quotes are accepted.")
                    .size(12.)
                    .color(MENU_MUTED),
            )
            .wrap(),
        );
        let session = menu_edit(
            ui,
            "login-cookie-session",
            &mut self.cookie_session,
            "session",
            "Session cookie value",
            true,
        );
        ui.add_space(8.);
        let csrf = menu_edit(
            ui,
            "login-cookie-csrf",
            &mut self.cookie_csrf,
            "csrf_token",
            "CSRF cookie value",
            true,
        );
        ui.add_space(10.);
        let enabled = !self.login_busy()
            && !self.cookie_session.trim().is_empty()
            && !self.cookie_csrf.trim().is_empty();
        let enter = (session.lost_focus() || csrf.lost_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui
            .add_enabled(
                enabled,
                menu_primary("Connect with cookies", ui.available_width()),
            )
            .clicked()
            || enabled && enter
        {
            self.submit_cookie_fields();
        }
        ui.add_space(8.);
        egui::CollapsingHeader::new("Import a header or JSON instead").id_salt("cookie-import-panel").show(ui,|ui|{
            ui.add(egui::Label::new("Optional: fill the two fields above from a Cookie header or browser JSON export. Import does not connect.").wrap());
            menu_edit(ui,"login-cookie-import",&mut self.cookie_import,"Cookie header / JSON export","session=…; csrf_token=…",true);
            if ui.add_enabled(!self.cookie_import.trim().is_empty(),egui::Button::new("Fill cookie fields from pasted export")).clicked(){self.parse_manual_cookies();}
            ui.add_space(8.);
            menu_edit(ui,"login-cookie-file",&mut self.cookie_file,"Or select an export by file path","Path to your cookie export",false);
            if ui.add_enabled(self.smoke.is_none()&&!self.cookie_file.trim().is_empty(),egui::Button::new("Fill cookie fields from file")).clicked(){self.import_cookie_file();}
        });
        ui.add_space(6.);
        ui.small("Cookies are secrets. This client never logs them or saves them as plaintext.");
    }
    pub(in crate::app) fn browser_login_ui(&mut self, ui: &mut egui::Ui) {
        ui.add(egui::Label::new("Use an existing evades.io session from your own browser. Nothing is read until you consent and press Import.").wrap());
        ui.add_space(10.);
        ui.label("Browser");
        let browsers = ["Auto-detect", "Firefox", "Chrome", "Edge", "Brave"];
        egui::ComboBox::from_id_salt("browser")
            .width(ui.available_width())
            .selected_text(browsers[self.browser])
            .show_ui(ui, |ui| {
                for (i, label) in browsers.iter().enumerate() {
                    ui.selectable_value(&mut self.browser, i, *label);
                }
            });
        ui.add_space(10.);
        ui.checkbox(
            &mut self.consent,
            "I authorize reading evades.io session and CSRF cookies from my own browser.",
        );
        ui.add_space(10.);
        if ui
            .add_enabled(
                self.smoke.is_none() && self.consent && !self.login_busy(),
                menu_primary("Import authorized browser session", ui.available_width()),
            )
            .clicked()
        {
            self.import_browser_session();
        }
        ui.add_space(8.);
        ui.add(egui::Label::new(RichText::new("No browser is launched. Chromium app-bound cookies are not bypassed; use Firefox or the Cookies tab if import is unavailable.").size(12.).color(MENU_MUTED)).wrap());
    }
    pub(in crate::app) fn server_picker(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("region")
                .selected_text(&self.config.region)
                .show_ui(ui, |ui| {
                    for r in ["EU", "NA", "AS"] {
                        if ui
                            .selectable_value(&mut self.config.region, r.to_owned(), r)
                            .changed()
                        {
                            self.config.server = 0;
                            self.preferences_dirty = true;
                        }
                    }
                });
            if self
                .servers
                .iter()
                .any(|s| s.region.as_str() == self.config.region)
            {
                let label = self
                    .servers
                    .iter()
                    .find(|s| {
                        s.region.as_str() == self.config.region
                            && s.backend_index == self.config.server
                    })
                    .map(|s| s.label.clone())
                    .unwrap_or_else(|| {
                        format!(
                            "{} {}",
                            self.config.region,
                            server_number(self.config.server)
                        )
                    });
                egui::ComboBox::from_id_salt("server")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for s in &self.servers {
                            if s.region.as_str() == self.config.region {
                                self.preferences_dirty |= ui
                                    .selectable_value(
                                        &mut self.config.server,
                                        s.backend_index,
                                        format!("{} ({}/{})", s.label, s.connected, s.capacity),
                                    )
                                    .changed();
                            }
                        }
                    });
            } else {
                ui.label("Server");
                let mut number = server_number(self.config.server);
                if ui
                    .add(egui::DragValue::new(&mut number).range(1..=100))
                    .changed()
                {
                    self.config.server = server_index(number);
                    self.preferences_dirty = true;
                }
            }
        });
        if !self.selected_server_label.is_empty() {
            ui.label(format!("Connected server: {}", self.selected_server_label));
        }
    }
}

pub(in crate::app) fn server_number(index: u32) -> u32 {
    index.saturating_add(1)
}
pub(in crate::app) fn server_index(number: u32) -> u32 {
    number.saturating_sub(1)
}
