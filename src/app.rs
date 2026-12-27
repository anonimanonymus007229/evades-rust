//! Native application orchestration. Network and browser work never runs on the UI thread.
use crate::{
    assets::{self, Atlas, Catalog},
    browser::{self, Browser, Cookies},
    credentials::{AppPaths, CredentialStore, SavedLogin},
    input::Input,
    net::{Auth, ConnectOptions, NetEvent, Region, ServerInfo},
    proto::{self, ClientPayload, Codec, Settings},
    settings::{ACTIONS, Backend, Config},
    view::Scene,
    world::World,
};
use eframe::egui::{self, Align2, Color32, FontId, RichText};
use std::{
    collections::{BTreeMap, VecDeque},
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

mod accounts;
mod capture;
mod gameplay;
mod session;
mod state;
#[cfg(test)]
mod tests;
mod ui;
mod window;

use crate::assets::{abilities::ability_info, regions::REGIONS};
use accounts::*;
use state::*;

pub struct App {
    catalog: Catalog,
    atlas: Atlas,
    config: Config,
    paths: AppPaths,
    session_cache_dir: std::path::PathBuf,
    active_session_cache_dir: Option<std::path::PathBuf>,
    session: crate::game::session::GameSession,
    scene: Scene,
    input: Input,
    logout_pending: bool,
    resume_play: bool,
    reconnect_attempts: u8,
    browser_discard: bool,
    browser_result: Option<mpsc::Receiver<Result<Cookies, String>>>,
    phase: Phase,
    start: Instant,
    last_time: f64,
    frame_dt: f32,
    last_ui_start: Option<Instant>,
    last_ui_frame: Option<u64>,
    status: String,
    logs: VecDeque<String>,
    capture: capture::Capture,
    ever_spawned: bool,
    absent_since: Option<f64>,
    summary: Summary,
    run_start: f64,
    auth_mode: AuthMode,
    local_network: bool,
    local_run_id: Option<i32>,
    official_session_cache_dir: Option<std::path::PathBuf>,
    username: String,
    password: String,
    remember: bool,
    accounts: Vec<SavedLogin>,
    pending_login: Option<SavedLogin>,
    account_name: String,
    consent: bool,
    browser: usize,
    guest: bool,
    cookie_session: String,
    cookie_csrf: String,
    cookie_import: String,
    cookie_file: String,
    servers: Vec<ServerInfo>,
    selected_server_label: String,
    settings_open: bool,
    console_open: bool,
    stats: ui::StatsPanel,
    search: String,
    tab: String,
    settings_dirty: bool,
    preferences_dirty: bool,
    local_settings: bool,
    binding_capture: Option<(String, usize)>,
    chat_open: bool,
    draft: String,
    send_chat: Option<String>,
    chat_focus: bool,
    suggestions: Vec<String>,
    suggest_for: String,
    suggest_index: usize,
    restart: Arc<AtomicBool>,
    active_backend: Backend,
    active_vsync: bool,
    smoke: Option<u32>,
    frames: u32,
    progress: Option<BTreeMap<String, u32>>,
    focused: bool,
    show_minimap: bool,
    window: Option<Arc<winit::window::Window>>,
    windowed_size: Option<winit::dpi::PhysicalSize<u32>>,
}
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        catalog: Catalog,
        config: Config,
        paths: AppPaths,
        restart: Arc<AtomicBool>,
        smoke: Option<u32>,
    ) -> Self {
        assets::install_reference_font(&cc.egui_ctx);
        let atlas = Atlas::load(&cc.egui_ctx, &catalog);
        let active_backend = config.backend;
        let active_vsync = config.vsync;
        // Smoke construction must never touch stored accounts or session cookies.
        let local_settings = smoke.is_none() && paths.directory.join("settings.json").is_file();
        let accounts = if smoke.is_none() {
            CredentialStore::new(paths.clone())
                .load()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let (username, password) = accounts
            .first()
            .map(|a| (a.username.clone(), a.password.clone()))
            .unwrap_or_default();
        let remember = !accounts.is_empty();
        let window = cc.winit_window().cloned();
        let windowed_size = window.as_ref().map(|w| w.inner_size());
        let mut app = Self {
            catalog,
            atlas,
            config,
            session_cache_dir: paths.directory.clone(),
            active_session_cache_dir: None,
            paths,
            session: crate::game::session::GameSession::new(),
            scene: Scene::default(),
            input: Input::default(),
            logout_pending: false,
            resume_play: false,
            reconnect_attempts: 0,
            browser_discard: false,
            browser_result: None,
            phase: Phase::Login,
            start: Instant::now(),
            last_time: 0.,
            frame_dt: 0.,
            last_ui_start: None,
            last_ui_frame: None,
            status: "Not connected".into(),
            logs: VecDeque::with_capacity(256),
            capture: capture::Capture::default(),
            ever_spawned: false,
            absent_since: None,
            summary: Summary::default(),
            run_start: 0.,
            auth_mode: AuthMode::Password,
            local_network: false,
            local_run_id: None,
            official_session_cache_dir: None,
            username,
            password,
            remember,
            accounts,
            pending_login: None,
            account_name: String::new(),
            consent: false,
            browser: 0,
            guest: false,
            cookie_session: String::new(),
            cookie_csrf: String::new(),
            cookie_import: String::new(),
            cookie_file: String::new(),
            servers: Vec::new(),
            selected_server_label: String::new(),
            settings_open: false,
            console_open: false,
            stats: ui::StatsPanel::default(),
            search: String::new(),
            tab: "Gameplay".into(),
            settings_dirty: false,
            preferences_dirty: false,
            local_settings,
            binding_capture: None,
            chat_open: false,
            draft: String::new(),
            send_chat: None,
            chat_focus: false,
            suggestions: Vec::new(),
            suggest_for: String::new(),
            suggest_index: 0,
            restart,
            active_backend,
            active_vsync,
            smoke,
            frames: 0,
            progress: None,
            focused: true,
            show_minimap: true,
            window,
            windowed_size,
        };
        app.log(format!(
            "Renderer: {}. Native HTTPS / TLS WebSocket. Protocol v4.",
            active_backend.name()
        ));
        if let Some(s) = &cc.wgpu_render_state {
            let info = s.adapter.get_info();
            app.log(format!("GPU {:?}: {}", info.backend, info.name));
        }
        if let Some(e) = app.atlas.error.clone() {
            app.log(e);
        }
        if smoke.is_none() {
            app.apply_display_mode();
        }
        app
    }
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn log(&mut self, text: impl Into<String>) {
        let text = text.into().chars().take(1024).collect();
        if self.logs.len() == 256 {
            self.logs.pop_front();
        }
        self.logs.push_back(text);
    }

    pub(in crate::app) fn set_capture_enabled(&mut self, enabled: bool, now: f64) {
        if enabled == self.capture.enabled {
            return;
        }
        if enabled {
            self.capture
                .start(&self.session.world, self.session.ping_ms, now);
            self.log(format!(
                "Capture started. Will save JSONL to {} when disabled.",
                self.paths.directory.join("captures").display()
            ));
        } else {
            let dir = self.paths.directory.join("captures");
            match self.capture.stop_and_save(&dir, now, "user_disabled") {
                Ok(Some(saved)) => {
                    self.log(format!(
                        "Capture saved: {} ({} frames, {} inputs, {} spawns, {} deltas, {} removes, {:.1} KB, {} dropped)",
                        saved.path.display(),
                        saved.stats.frames,
                        saved.stats.inputs,
                        saved.stats.spawns,
                        saved.stats.deltas,
                        saved.stats.removes,
                        saved.stats.bytes as f64 / 1024.0,
                        saved.stats.dropped,
                    ));
                }
                Ok(None) => self.log("Capture stopped (nothing recorded)."),
                Err(e) => self.log(format!("Capture save failed: {e}")),
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = self.now();
        self.frame_dt = (now - self.last_time).clamp(0., 0.25) as f32;
        self.last_time = now;
        if self.smoke.is_none() {
            self.poll_network(now);
        }
        self.session.tick(self.frame_dt);
        self.update_summary(now);
        if self.phase == Phase::Playing {
            self.stats.tracker.observe(&self.session.world);
        } else if matches!(self.phase, Phase::Login | Phase::Heroes) {
            self.stats.tracker.reset();
        }
        let focused = ctx.input(|i| i.focused);
        if self.focused && !focused {
            self.input.release_all();
            self.last_ui_start = None;
        }
        self.focused = focused;
        // This path runs even when minimized; ping, release edges and settings
        // cannot depend on visible rendering.
        self.send_inputs(now);
        ctx.request_repaint_after(self.repaint_delay(Instant::now()));
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.capture.enabled && self.capture.has_data() {
            let dir = self.paths.directory.join("captures");
            let _ = self.capture.stop_and_save(&dir, self.now(), "app_exit");
        }
        self.save_config();
        self.session.pending_auth = None;
        self.session.transport = None;
        self.browser_result = None;
        clear_secret(&mut self.password);
        clear_secret(&mut self.cookie_session);
        clear_secret(&mut self.cookie_csrf);
        clear_secret(&mut self.cookie_import);
        for a in &mut self.accounts {
            clear_secret(&mut a.password);
        }
        if let Some(mut a) = self.pending_login.take() {
            clear_secret(&mut a.password);
        }
    }
}
