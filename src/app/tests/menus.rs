use super::*;

#[test]
fn game_menus_are_responsive_and_do_not_emit_duplicate_widget_id_diagnostics() {
    for (width, height) in [(320., 480.), (640., 360.), (1280., 720.), (1920., 1080.)] {
        let (mut app, ctx, _dir) = synthetic_app();
        let mut frame = eframe::Frame::_new_kittest();
        ctx.options_mut(|options| options.warn_on_id_clash = true);
        for mode in [AuthMode::Password, AuthMode::Cookies, AuthMode::Browser] {
            app.auth_mode = mode;
            app.phase = Phase::Login;
            let mut output = ctx.run_ui(menu_input(width, height), |ui| {
                eframe::App::ui(&mut app, ui, &mut frame)
            });
            output.textures_delta.clear();
            assert!(
                !output.shapes.iter().any(|s| id_clash_in_shape(&s.shape)),
                "Login widget ID clash at {width}x{height}"
            );
            let fields = match mode {
                AuthMode::Password => Some(("login-username", "login-password")),
                AuthMode::Cookies => Some(("login-cookie-session", "login-cookie-csrf")),
                AuthMode::Browser => None,
            };
            if let Some((first, second)) = fields {
                let a = ctx.read_response(egui::Id::unique(first)).unwrap().rect;
                let b = ctx.read_response(egui::Id::unique(second)).unwrap().rect;
                assert!(
                    a.left() >= 0. && a.right() <= width + 1.,
                    "Field escaped viewport: {a:?} at {width}"
                );
                assert!((a.left() - b.left()).abs() < 1. && (a.width() - b.width()).abs() < 1.);
                assert!(
                    (a.center().x - width / 2.).abs() < 24.,
                    "Fields must stay inside the centered card"
                );
            }
        }
        app.phase = Phase::Heroes;
        app.account_name = "Synthetic Player".into();
        app.progress = Some(BTreeMap::new());
        app.session.handshake = true;
        let mut output = ctx.run_ui(menu_input(width, height), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
        assert!(
            !output.shapes.iter().any(|s| id_clash_in_shape(&s.shape)),
            "Hero widget ID clash at {width}x{height}"
        );
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn hero_menu_cursor_commits_only_on_enter() {
    for (width, height) in [(320., 480.), (1280., 720.)] {
        let (mut app, ctx, _dir) = synthetic_app();
        let mut frame = eframe::Frame::_new_kittest();
        app.phase = Phase::Heroes;
        app.progress = Some(BTreeMap::new());
        app.session.handshake = true;
        let mut raw = menu_input(width, height);
        raw.events = pressed_key(egui::Key::ArrowRight).events;
        let mut output = ctx.run_ui(raw, |ui| eframe::App::ui(&mut app, ui, &mut frame));
        output.textures_delta.clear();
        assert_eq!(app.config.hero, 17);
        assert!(app.phase == Phase::Heroes);
        let mut raw = menu_input(width, height);
        raw.events = pressed_key(egui::Key::Enter).events;
        let mut output = ctx.run_ui(raw, |ui| eframe::App::ui(&mut app, ui, &mut frame));
        output.textures_delta.clear();
        assert!(app.phase == Phase::Playing);
        assert_eq!(app.config.hero, 26);
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn application_screens_render_with_no_network_account_or_browser_access() {
    let (mut app, ctx, _dir) = synthetic_app();
    let mut frame = eframe::Frame::_new_kittest();
    app.progress = Some(BTreeMap::new());
    for phase in [Phase::Login, Phase::Heroes, Phase::Playing, Phase::Results] {
        app.phase = phase;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
    }
    for tab in ["Interface", "Gameplay", "Visual", "Controls", "Client"] {
        app.settings_open = true;
        app.tab = tab.into();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
    }
    assert!(app.session.transport.is_none());
    assert!(app.browser_result.is_none());
    assert!(app.accounts.is_empty());
}

#[test]
fn escape_cancels_binding_capture_without_closing_settings_or_latching_input() {
    let (mut app, ctx, _dir) = synthetic_app();
    let mut frame = eframe::Frame::_new_kittest();
    app.settings_open = true;
    app.binding_capture = Some(("Up".into(), 0));
    let mut raw = egui::RawInput::default();
    raw.events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: Some(egui::Key::Escape),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut output = ctx.run_ui(raw, |ui| eframe::App::ui(&mut app, ui, &mut frame));
    output.textures_delta.clear();
    assert!(app.binding_capture.is_none());
    assert!(app.settings_open);
}

#[test]
fn hero_menu_defers_ordinary_settings_until_after_join_and_spawn() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.session.handshake = true;
    app.phase = Phase::Heroes;
    app.settings_dirty = true;
    app.status = "hero menu".into();
    app.session.sequence = 0;
    app.send_inputs(0.1);
    assert_eq!(app.status, "hero menu");
    assert_eq!(app.session.sequence, 0);
    assert!(app.settings_dirty);
    assert_eq!(app.session.prediction.pending_count(), 0);
    flush_textures(&ctx);
}

#[test]
fn settings_search_includes_local_preferences() {
    assert!(matches_search("vulkan", &["graphics api", "vulkan"]));
    assert!(!matches_search("", &["vulkan"]));
}

#[test]
fn join_sequence_zero_contains_only_hero_and_sequence() {
    let p = join_payload(17);
    let wire = p.to_bytes().unwrap();
    assert_eq!(u16::from_le_bytes([wire[0], wire[1]]), 2);
    let p = ClientPayload::from_bytes(&wire).unwrap();
    assert_eq!(p.sequence, 0);
    assert_eq!(p.hero_selection, 17);
    assert!(p.has(ClientPayload::FIELD_SEQUENCE));
    assert!(p.has(ClientPayload::FIELD_HERO_SELECTION));
    assert!(!p.has(ClientPayload::FIELD_PING));
    assert!(!p.has(ClientPayload::FIELD_KEYS));
    assert!(!p.has(ClientPayload::FIELD_SETTINGS));
}
