use super::*;

impl App {
    pub(in crate::app) fn select_local_network(&mut self, local: bool) {
        if self.login_busy() || self.local_network == local { return; }
        self.local_network = local;
        if local {
            self.official_session_cache_dir=Some(self.session_cache_dir.clone());
            self.session_cache_dir=self.paths.directory.join("sessions/local");
            self.status="Start evades-server.exe on port 5000.".into();
        } else {
            self.session_cache_dir=self.official_session_cache_dir.take().unwrap_or_else(||self.paths.directory.clone());
            self.status="Select an Evades account or play as guest.".into();
        }
    }
    pub(in crate::app) fn clear_run(&mut self) {
        let now = self.now();
        self.capture.session_reset("clear_run", now);
        self.session.reset();
        self.input.release_all();
        self.ever_spawned = false;
        self.absent_since = None;
        self.chat_open = false;
        self.send_chat = None;
    }
    pub(in crate::app) fn close_transport(&mut self) {
        self.session.close();
        self.clear_run();
    }
    pub(in crate::app) fn connect(&mut self, auth: Auth) {
        if self.smoke.is_some() {
            return;
        }
        // Cached reconnects in Local Network are local guests, never a request
        // to reuse the official account cache. Reject mismatched explicit auth.
        let auth=if self.local_network {
            match auth {Auth::Local|Auth::Cached=>Auth::Local,_=>return}
        } else {
            if matches!(auth,Auth::Local){return;}
            auth
        };
        self.close_transport();
        match &auth {
            Auth::Credentials { username, .. } => {
                self.session_cache_dir = credential_cache_dir(&self.paths.directory, username);
            }
            Auth::Guest => self.session_cache_dir = self.paths.directory.join("sessions/guest"),
            Auth::Local => self.session_cache_dir = self.paths.directory.join("sessions/local"),
            // Manual/browser imports remain the single legacy UI profile.
            Auth::ExplicitCookies { .. } => self.session_cache_dir = self.paths.directory.clone(),
            Auth::Cached => {} // Reconnect/server changes keep the selected profile.
        }
        self.session.pending_auth = Some(auth);
        self.phase = Phase::Login;
        self.session.next_connect = self.now();
        self.session.connect_deadline = self.session.next_connect + 30.;
        self.resume_play = false;
        self.status = if self.local_network {"Connecting to Local Network on port 5000…"}else{"Connecting using native HTTPS and TLS WebSocket…"}.into();
    }
    pub(in crate::app) fn poll_network(&mut self, now: f64) {
        if self.smoke.is_some() {
            return;
        }
        if let Some(rx) = &self.browser_result {
            match rx.try_recv() {
                Ok(result) => {
                    self.browser_result = None;
                    if !self.browser_discard {
                        match result {
                            Ok(mut c) => {
                                let result = cookie_values(&c.session, &c.csrf_token);
                                clear_secret(&mut c.session);
                                clear_secret(&mut c.csrf_token);
                                match result {
                                    Ok(c) => self.connect(Auth::ExplicitCookies {
                                        session: c.session,
                                        csrf_token: c.csrf_token,
                                    }),
                                    Err(e) => self.status = e,
                                }
                            }
                            Err(e) => self.status = e,
                        }
                    } else if let Ok(mut c) = result {
                        clear_secret(&mut c.session);
                        clear_secret(&mut c.csrf_token);
                    }
                    self.browser_discard = false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.browser_result = None;
                    self.status = "Browser import worker stopped".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        // Keep a closing client until its terminal event: cache cleanup and a new
        // connection must not race the previous worker's final cache write.
        for _ in 0..128 {
            let Some(event) = self.session.poll_network_event() else {
                break;
            };
            match event {
                NetEvent::Connected => {
                    self.session.handshake = false;
                    self.status = if self.local_network {"Local WebSocket open; waiting for game handshake"}else{"TLS WebSocket open; waiting for game handshake"}.into();
                }
                NetEvent::Authenticated(a) => {
                    clear_secret(&mut self.cookie_session);
                    clear_secret(&mut self.cookie_csrf);
                    clear_secret(&mut self.cookie_import);
                    self.account_name = a.username;
                    self.guest = a.guest;
                    self.progress = Some(if a.guest { BTreeMap::new() } else { a.progress });
                    self.servers = a.servers;
                    self.selected_server_label = a.selected_server_label;
                    if let Some(mut login) = self.pending_login.take() {
                        self.complete_credential_login(&login);
                        clear_secret(&mut login.password);
                    }
                }
                NetEvent::Status(status) => self.status = format!("{status:?}"),
                NetEvent::Disconnected(reason) => self.connection_lost(reason, now),
                NetEvent::Packet(bytes) => {
                    let was_ready = self.session.handshake;
                    let packet_outcome = if was_ready && self.capture.enabled {
                        let capture = &mut self.capture;
                        let ping_before = self.session.ping_ms;
                        self.session.apply_packet_observed(
                            &bytes,
                            now,
                            capture::Capture::begin_frame,
                            |pending, world, frame| {
                                capture.finish_frame(pending, world, frame, ping_before, now);
                            },
                        )
                    } else {
                        self.session.apply_packet(&bytes, now)
                    };
                    match packet_outcome {
                        Ok(crate::game::session::PacketOutcome::Ready { username, settings }) => {
                            self.account_name = username;
                            if !self.local_settings {
                                if let Some(settings) = settings.as_deref()
                                    && self.config.apply_server_settings(settings, &self.catalog.settings).is_err()
                                { self.log("Server settings could not be decoded"); }
                            } else { self.settings_dirty = true; }
                            self.finish_handshake();
                        }
                        Ok(crate::game::session::PacketOutcome::RateLimited) => self.status = "Game handshake rate limited; waiting for the server to retry…".into(),
                        Ok(crate::game::session::PacketOutcome::Rejected) => self.handshake_failed("Game server rejected the connection. Check account/server and reconnect."),
                        Ok(crate::game::session::PacketOutcome::Frame) => {}
                        Err(e) if was_ready => self.log(e),
                        Err(e) => self.handshake_failed(e),
                    }
                }
            }
        }
        if self.session.pending_auth.is_some() && now >= self.session.connect_deadline {
            self.restore_pending_auth();
            if self.resume_play {
                self.phase = Phase::Results;
                self.status =
                    "Reconnect timed out. Play again to open a new connection, or log out.".into();
            } else {
                self.status="Previous network worker is still shutting down. Authentication retained; retry when it finishes.".into();
            }
            self.resume_play = false;
        }
        if self.session.transport.is_none()
            && !self.logout_pending
            && now >= self.session.next_connect
            && let Some(auth) = self.session.pending_auth.as_ref().map(copy_auth)
        {
            let options = ConnectOptions {
                region: self.config.region.parse().unwrap_or(Region::EU),
                server_index: self.config.server,
                force: true,
                auth,
                data_dir: self.session_cache_dir.clone(),
            };
            match self.session.open(options) {
                Ok(()) => {
                    self.active_session_cache_dir = Some(self.session_cache_dir.clone());
                    self.session.pending_auth = None;
                }
                Err(e) if e == "network worker still active" => {
                    self.session.next_connect = now + 0.25;
                    self.status = "Waiting for the previous native network worker to stop…".into();
                }
                Err(e) => {
                    self.restore_pending_auth();
                    if self.resume_play {
                        self.connection_lost(e, now);
                    } else {
                        self.status = e;
                    }
                }
            }
        }
    }
    pub(in crate::app) fn connection_lost(&mut self, reason: String, now: f64) {
        self.capture.session_reset("connection_lost", now);
        let was_closing = self.session.disconnected();
        self.active_session_cache_dir = None;
        self.logout_pending = false;
        if !was_closing {
            self.input.release_all();
            self.session.handshake = false;
            self.session.joined = false;
            let gameplay = self.phase == Phase::Playing || self.resume_play;
            self.status = reason;
            self.log("Native connection closed");
            if gameplay {
                self.phase = Phase::Results;
                self.resume_play = false;
                if self.config.flag("reconnection") && self.reconnect_attempts < 3 {
                    self.reconnect_attempts += 1;
                    self.connect(Auth::Cached);
                    self.resume_play = true;
                    self.session.next_connect = now + 2.;
                    self.status = format!(
                        "Connection interrupted; reconnecting (attempt {}/3)…",
                        self.reconnect_attempts
                    );
                } else {
                    self.status =
                        "Connection lost. Play again to open a new connection, or log out.".into();
                    self.session.pending_auth = None;
                }
            }
        }
        if let Some(mut login) = self.pending_login.take() {
            clear_secret(&mut login.password);
        }
    }
    pub(in crate::app) fn handshake_failed(&mut self, status: &str) {
        self.close_transport();
        if self.resume_play {
            self.phase = Phase::Results;
            self.resume_play = false;
        }
        self.status = status.into();
    }
    pub(in crate::app) fn finish_handshake(&mut self) {
        self.session.handshake = true;
        self.phase = if self.resume_play {
            Phase::Playing
        } else {
            Phase::Heroes
        };
        self.resume_play = false;
        self.status = "Connected".into();
        self.ensure_unlocked_hero();
    }
}

#[cfg(test)]
pub(in crate::app) use crate::game::session::handshake_result;
// NativeClient consumes options even on worker-admission failure. Keep the
// original authentication intent until admission succeeds; never downgrade it.
pub(in crate::app) fn copy_auth(auth: &Auth) -> Auth {
    match auth {
        Auth::Credentials { username, password } => Auth::Credentials {
            username: username.clone(),
            password: password.clone(),
        },
        Auth::ExplicitCookies {
            session,
            csrf_token,
        } => Auth::ExplicitCookies {
            session: session.clone(),
            csrf_token: csrf_token.clone(),
        },
        Auth::Guest => Auth::Guest,
        Auth::Local => Auth::Local,
        Auth::Cached => Auth::Cached,
    }
}
