use super::*;

#[test]
fn presentation_target_caps_background_and_keeps_smoke_measurements_focused() {
    let mut config = Config {
        fps_limit: 30,
        ..Config::default()
    };
    assert_eq!(
        presentation_interval(&config, true, false),
        frame_delay(&config)
    );
    assert_eq!(
        presentation_interval(&config, false, true),
        frame_delay(&config)
    );
    assert_eq!(
        presentation_interval(&config, false, false),
        Duration::from_millis(100)
    );
    config.fps_limit = 5;
    assert_eq!(
        presentation_interval(&config, false, false),
        Duration::from_millis(200)
    );
    config.fps_limit = 0;
    assert_eq!(presentation_interval(&config, true, false), Duration::ZERO);
    assert_eq!(
        presentation_interval(&config, false, false),
        Duration::from_millis(100)
    );
}

#[test]
fn results_escape_quits_before_settings_but_modal_settings_own_the_key() {
    let (mut app, ctx, _dir) = synthetic_app();
    let mut frame = eframe::Frame::_new_kittest();
    app.phase = Phase::Results;
    let mut output = ctx.run_ui(pressed_key(egui::Key::Escape), |ui| {
        eframe::App::ui(&mut app, ui, &mut frame)
    });
    assert!(output.viewport_output.values().any(|v| {
        v.commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close))
    }));
    output.textures_delta.clear();
    assert!(!app.settings_open);
    app.settings_open = true;
    let mut output = ctx.run_ui(pressed_key(egui::Key::Escape), |ui| {
        eframe::App::ui(&mut app, ui, &mut frame)
    });
    assert!(!output.viewport_output.values().any(|v| {
        v.commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close))
    }));
    output.textures_delta.clear();
    assert!(app.phase == Phase::Results);
    assert!(app.session.pending_auth.is_none());
}

#[test]
fn surrender_alias_is_distinguished_from_death_on_entity_removal() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.phase = Phase::Playing;
    app.ever_spawned = true;
    app.chat_command("/FF".into());
    assert!(app.summary.end == RunEnd::Surrender);
    app.update_summary(10.);
    app.update_summary(11.1);
    assert!(app.phase == Phase::Results);
    assert!(app.summary.end == RunEnd::Surrender);
    app.phase = Phase::Playing;
    app.ever_spawned = true;
    app.summary = Summary::default();
    app.update_summary(20.);
    app.update_summary(21.1);
    assert!(app.summary.end == RunEnd::Death);
    flush_textures(&ctx);
}

#[test]
fn capped_frame_deadline_includes_work_time_and_early_input_redraws() {
    let start = Instant::now();
    let interval = Duration::from_millis(20);
    let now = start + Duration::from_millis(3);
    let deadline = next_ui_start(Some(start), interval, now);
    assert_eq!(deadline, start + interval);
    assert_eq!(
        deadline.saturating_duration_since(start + Duration::from_millis(12)),
        Duration::from_millis(8)
    );
    assert_eq!(
        next_ui_start(
            Some(deadline),
            interval,
            deadline + Duration::from_millis(1)
        ),
        start + interval * 2
    );
}

#[test]
fn frame_rate_changes_rebase_from_last_actual_frame_not_old_deadline() {
    let start = Instant::now();
    let now = start + Duration::from_millis(5);
    assert_eq!(
        next_ui_start(Some(start), Duration::from_millis(40), now),
        start + Duration::from_millis(40)
    );
    assert_eq!(
        next_ui_start(Some(start), Duration::from_millis(4), now),
        now
    );
}

#[test]
fn stalled_frame_does_not_accumulate_catchup_frames_or_extra_wait() {
    let start = Instant::now();
    let now = start + Duration::from_secs(2);
    let interval = Duration::from_millis(20);
    assert_eq!(next_ui_start(Some(start), interval, now), now);
    assert_eq!(
        next_ui_start(Some(now), interval, now + Duration::from_millis(1)),
        now + interval
    );
}

#[test]
fn smoke_exercises_pacing_and_egui_layout_passes_do_not_double_wait() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.config.fps_limit = 1;
    app.last_ui_start = None;
    app.pace_ui(&ctx);
    assert!(app.last_ui_start.is_some());
    assert_eq!(app.repaint_delay(Instant::now()), Duration::ZERO);
    app.smoke = None;
    let start = Instant::now();
    app.last_ui_start = Some(start);
    app.last_ui_frame = Some(ctx.cumulative_frame_nr());
    app.pace_ui(&ctx);
    assert_eq!(app.last_ui_start, Some(start));
    flush_textures(&ctx);
}

#[test]
fn hidden_logic_releases_input_on_focus_loss_without_ui_render() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.last_ui_start = Some(Instant::now());
    let mut frame = eframe::Frame::_new_kittest();
    app.input.commands.held[19] = true;
    app.focused = true;
    let raw = egui::RawInput {
        focused: false,
        ..Default::default()
    };
    let _ = ctx.run_logic(&raw, |ctx| eframe::App::logic(&mut app, ctx, &mut frame));
    assert!(!app.focused);
    assert!(app.last_ui_start.is_none());
    assert!(app.input.commands.held.iter().all(|held| !*held));
    assert!(app.input.commands.changed);
    // Further background logic ticks must not erase the presentation budget.
    let start = Instant::now();
    app.last_ui_start = Some(start);
    let _ = ctx.run_logic(&raw, |ctx| eframe::App::logic(&mut app, ctx, &mut frame));
    assert_eq!(app.last_ui_start, Some(start));
    flush_textures(&ctx);
}

#[test]
fn failed_send_does_not_advance_sequence_or_record_prediction() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.session.sequence = 7;
    app.input.release_all();
    assert!(!app.transmit(ClientPayload::default(), true, 1.));
    assert_eq!(app.session.sequence, 7);
    assert_eq!(app.session.prediction.pending_count(), 0);
    assert!(app.input.commands.changed);
    flush_textures(&ctx);
}

#[test]
fn end_of_run_has_one_second_removal_grace_and_preserves_summary() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.phase = Phase::Playing;
    app.ever_spawned = true;
    app.summary = Summary {
        level: 15,
        rescues: 7,
        area: 12,
        region: "Central Core".into(),
        survival: 123,
        active: 100,
        ..Default::default()
    };
    app.update_summary(10.);
    assert!(app.phase == Phase::Playing);
    app.update_summary(10.8);
    assert!(app.phase == Phase::Playing);
    app.update_summary(11.1);
    assert!(app.phase == Phase::Results);
    assert_eq!(app.summary.level, 15);
    assert_eq!(app.summary.rescues, 7);
    assert!(!app.session.joined);
    flush_textures(&ctx);
}

#[test]
fn utf8_limits_never_split_a_codepoint() {
    let mut text = "é雪a".to_owned();
    truncate_utf8(&mut text, 4);
    assert_eq!(text, "é");
    let mut text = "é雪a".to_owned();
    truncate_utf8(&mut text, 5);
    assert_eq!(text, "é雪");
}

#[test]
fn heartbeat_is_attempted_without_stats_prediction_or_input_changes() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.config
        .game
        .insert("display_performance_stats".into(), false.into());
    app.config
        .game
        .insert("client_prediction".into(), false.into());
    app.session.handshake = true;
    app.session.joined = true;
    app.session.sequence = 7;
    app.input.commands.sent();
    for phase in [Phase::Heroes, Phase::Playing] {
        app.phase = phase;
        for held in [false, true] {
            app.input.commands.held[19] = held;
            let nonce = app.session.ping_nonce;
            app.send_inputs(2.);
            // No transport is attached: verify the heartbeat attempt without
            // opening sockets, accessing account data, or advancing input state.
            assert_eq!(app.session.ping_nonce, nonce + 1);
            assert_eq!(app.status, "Not connected");
            assert_eq!(app.session.sequence, 7);
            assert!(!app.input.commands.changed);
        }
    }
    flush_textures(&ctx);
}

#[test]
fn heartbeat_respects_handshake_shutdown_and_interval() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.phase = Phase::Heroes;
    app.session.last_ping = 2.;
    app.send_inputs(3.);
    assert_eq!(app.session.ping_nonce, 0);
    app.session.handshake = true;
    app.session.closing = true;
    app.send_inputs(3.);
    assert_eq!(app.session.ping_nonce, 0);
    app.session.closing = false;
    app.send_inputs(2.999);
    assert_eq!(app.session.ping_nonce, 0);
    app.send_inputs(3.);
    assert_eq!(app.session.ping_nonce, 1);
    flush_textures(&ctx);
}

#[test]
fn ping_sequence_zero_is_not_a_join() {
    let p = ping_payload(81);
    let wire = p.to_bytes().unwrap();
    assert_eq!(u16::from_le_bytes([wire[0], wire[1]]), 2);
    let p = ClientPayload::from_bytes(&wire).unwrap();
    assert_eq!(p.sequence, 0);
    assert_eq!(p.ping, 81);
    assert!(!p.has(ClientPayload::FIELD_HERO_SELECTION));
    assert!(!p.has(ClientPayload::FIELD_KEYS));
}
