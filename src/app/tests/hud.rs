use super::*;

#[test]
fn focused_chat_accepts_synthetic_utf8_paste_without_reading_the_clipboard() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.phase = Phase::Playing;
    app.chat_open = true;
    app.chat_focus = true;
    paste_into_menu(&mut app, &ctx, "chat-draft", "Synthetic É 雪");
    assert_eq!(app.draft, "Synthetic É 雪");
    assert!(app.send_chat.is_none());
}

#[test]
fn menus_ignore_hud_scale_without_changing_playing_interface_preferences() {
    let (mut app, ctx, _dir) = synthetic_app();
    let mut frame = eframe::Frame::_new_kittest();
    app.config.game.insert("interface_scale".into(), 0.4.into());
    for phase in [Phase::Login, Phase::Heroes] {
        app.phase = phase;
        let mut output = ctx.run_ui(menu_input(900., 1000.), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
        assert_eq!(ctx.zoom_factor(), 1.);
    }
    for (phase, expected) in [(Phase::Playing, 0.4), (Phase::Login, 1.)] {
        app.phase = phase;
        // egui applies a requested zoom factor at the next frame boundary.
        for _ in 0..2 {
            let mut output = ctx.run_ui(menu_input(900., 1000.), |ui| {
                eframe::App::ui(&mut app, ui, &mut frame)
            });
            output.textures_delta.clear();
        }
        assert!((ctx.zoom_factor() - expected).abs() < 0.001);
    }
    assert!((app.config.number("interface_scale") - 0.4).abs() < 0.001);
}

#[test]
fn live_hud_stats_match_total_base_modifier_and_legacy_speed_rules() {
    assert_eq!(hud_stat(300., Some(360.), false, 1.), (300., 60.));
    assert_eq!(hud_stat(300., Some(360.), true, 1.), (360., 60.));
    assert_eq!(hud_stat(300., Some(360.), true, 30.), (12., 2.));
    assert_eq!(hud_stat(300., Some(240.), false, 30.), (10., -2.));
    assert_eq!(hud_stat(2.5, Some(1.), true, 1.), (1., -1.5));
    assert_eq!(hud_stat(2.5, None, true, 1.), (2.5, 0.));
    assert_eq!(hud_stat(2.5, Some(0.), false, 1.), (2.5, 0.));
    assert_eq!(hud_stat(300., Some(300.1), true, 30.).1, 0.);
    assert_eq!(stat_value(0.), "0");
    assert_eq!(stat_value(10.), "10");
    assert_eq!(stat_value(2.25), "2.25");
}

#[test]
fn results_enter_and_space_queue_a_new_connection_without_opening_chat() {
    for key in [egui::Key::Enter, egui::Key::Space] {
        let (mut app, ctx, _dir) = synthetic_app();
        let mut frame = eframe::Frame::_new_kittest();
        app.smoke = None;
        app.phase = Phase::Results;
        let mut output = ctx.run_ui(pressed_key(key), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
        assert!(app.phase == Phase::Login);
        assert!(matches!(app.session.pending_auth, Some(Auth::Cached)));
        assert!(!app.chat_open);
        assert!(!app.settings_open);
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn populated_hud_minimap_roster_chat_and_cooldown_render_offline() {
    let (mut app, ctx, _dir) = synthetic_app();
    let mut frame = eframe::Frame::_new_kittest();
    let mut e = proto::Entity::default();
    e.id = 7;
    e.entity_type = proto::entity_type::PLAYER;
    e.hero_type = 17;
    e.name = "Synthetic É 雪".into();
    e.x = 100.;
    e.y = 150.;
    e.radius = 15.;
    e.energy = 50.;
    e.max_energy = 100;
    e.upgrade_points = 2;
    for field in [
        proto::Entity::FIELD_ID,
        proto::Entity::FIELD_ENTITY_TYPE,
        proto::Entity::FIELD_HERO_TYPE,
        proto::Entity::FIELD_NAME,
        proto::Entity::FIELD_X,
        proto::Entity::FIELD_Y,
        proto::Entity::FIELD_RADIUS,
        proto::Entity::FIELD_ENERGY,
        proto::Entity::FIELD_MAX_ENERGY,
        proto::Entity::FIELD_UPGRADE_POINTS,
    ] {
        e.set(field);
    }
    let mut a = proto::Ability::default();
    a.ability_type = 29;
    a.level = 1;
    a.max_level = 5;
    a.cooldown = 2.5;
    a.total_cooldown = 5.;
    for field in [
        proto::Ability::FIELD_ABILITY_TYPE,
        proto::Ability::FIELD_LEVEL,
        proto::Ability::FIELD_MAX_LEVEL,
        proto::Ability::FIELD_COOLDOWN,
        proto::Ability::FIELD_TOTAL_COOLDOWN,
    ] {
        a.set(field);
    }
    e.ability_one = Some(Box::new(a));
    e.set(proto::Entity::FIELD_ABILITY_ONE);
    let mut f = proto::Frame {
        has_self_id: true,
        self_id: 7,
        has_area: true,
        ..proto::Frame::default()
    };
    f.entities.push(e);
    f.area.width = 800;
    f.area.height = 600;
    f.area.region_name = "Central Core".into();
    app.session.world.apply(&mut f);
    assert!(app.session.world.own().is_some());
    app.phase = Phase::Playing;
    let mut global = proto::Entity::default();
    global.id = 7;
    global.name = "Synthetic É 雪".into();
    global.region_name = "Central Core".into();
    app.session.world.global_entities.push(global);
    let mut m = proto::ChatMessage::default();
    m.sender = "Synthetic".into();
    m.text = "É 雪".into();
    app.session.world.chats.push_back(m);
    app.chat_open = true;
    app.draft = "/reset Mag".into();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        eframe::App::ui(&mut app, ui, &mut frame)
    });
    output.textures_delta.clear();
    assert!(app.session.transport.is_none());
}

#[test]
fn console_history_and_line_lengths_are_bounded() {
    let (mut app, ctx, _dir) = synthetic_app();
    for _ in 0..300 {
        app.log("雪".repeat(2000));
    }
    assert_eq!(app.logs.len(), 256);
    assert!(app.logs.iter().all(|s| s.chars().count() <= 1024));
    flush_textures(&ctx);
}

#[test]
fn vector_chat_style_filter_checks_every_tag() {
    let mut cfg = Config::default();
    let mut m = proto::ChatMessage::default();
    m.style = vec![
        proto::chat_message_style::MESSAGE_STYLE_DEV,
        proto::chat_message_style::MESSAGE_STYLE_PRIVATE_MESSAGE,
    ];
    assert!(!chat_visible(&m, &cfg));
    cfg.game.insert("see_direct_messages".into(), true.into());
    assert!(chat_visible(&m, &cfg));
    m.style
        .push(proto::chat_message_style::MESSAGE_STYLE_REMOVED);
    assert!(!chat_visible(&m, &cfg));
    cfg.game.insert("see_deleted_messages".into(), true.into());
    assert!(chat_visible(&m, &cfg));
}

#[test]
fn utf8_completion_preserves_prefix_and_whole_player_name() {
    let mut world = World::default();
    let mut e = proto::Entity::default();
    e.name = "Élodie 雪".into();
    world.global_entities.push(e);
    let catalog = Catalog::load().unwrap();
    assert_eq!(
        chat_suggestions("bonjour É", &world, &catalog, None, &[]),
        vec!["bonjour Élodie 雪"]
    );
    assert_eq!(
        chat_suggestions("/msg É", &world, &catalog, None, &[]),
        vec!["/msg \"Élodie 雪\""]
    );
}

#[test]
fn command_aliases_are_canonical_and_hero_arguments_are_owned() {
    let world = World::default();
    let c = Catalog::load().unwrap();
    assert_eq!(
        chat_suggestions("/ff", &world, &c, None, &[]),
        vec!["/surrender "]
    );
    assert_eq!(
        chat_suggestions("/reset Mag", &world, &c, Some(&BTreeMap::new()), &[]),
        vec!["/reset Magmax"]
    );
    assert_eq!(
        chat_suggestions("/warp Central C", &world, &c, None, &[]),
        vec!["/warp \"Central Core Hard\"", "/warp \"Central Core\""]
    );
}

#[test]
fn clean_main_ability_and_region_presentation_is_complete() {
    let c = Catalog::load().unwrap();
    assert_eq!(ABILITIES.len(), 125);
    assert_eq!(REGIONS.len(), 55);
    assert_eq!(ability_info(29).0, "Flow");
    assert_eq!(ability_info(-1).0, "Unknown ability");
    for h in &c.heroes {
        for name in h.abilities.iter().filter(|n| !n.is_empty()) {
            assert!(ABILITIES.iter().any(|a| a.0 == name), "{name}");
        }
    }
    assert!(c.frames.contains_key("abilities/flow"));
}

#[test]
fn speed_templates_and_run_timer_use_real_units() {
    assert_eq!(
        hud_expand_description("Gain {{speed|60/90/120}} speed.", false),
        "Gain 60/90/120 (+spd) speed."
    );
    assert_eq!(
        hud_expand_description("Gain {{speed|60/90/120}} speed.", true),
        "Gain 2/3/4 (+spd) speed."
    );
    assert_eq!(format_duration(3661), "1:01:01");
}

#[test]
fn ability_tooltip_renders_without_native_window_or_credentials() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let h = HudPainter::new(ui.ctx(), ui.layer_id(), ui.max_rect().min, 1.);
        let mut ability = proto::Ability::default();
        ability.description = "Gain 60/90/120 speed.\nUTF-8: É 雪".into();
        ability.level = 2;
        ability.set(proto::Ability::FIELD_DESCRIPTION);
        ability.set(proto::Ability::FIELD_LEVEL);
        hud_tooltip(&h, &ability, 320., 300., 640., false);
    });
    output.textures_delta.clear();
}

// Offline regression checks against render/hud.cpp's measured hero card.
#[test]
fn hud_complete_upgrade_hint_uses_exact_unicode_arrow() {
    assert_eq!(hud_ability_hint("1", "Z", true), "1  \u{2191}Z");
    assert_eq!(hud_ability_hint("1", "Z", false), "1");
    assert_eq!(hud_ability_hint("1", "", true), "1");
}

#[test]
fn hud_secondary_and_middle_presses_match_cpp_upgrade_targets() {
    for button in [egui::PointerButton::Secondary, egui::PointerButton::Middle] {
        let (mut app, ctx, _dir) = synthetic_app();
        hud_test_populate(&mut app);
        let g = HudGeometry::new(egui::vec2(1600., 900.), 3);
        for (rect, key) in [(g.stat(0), 18), (g.ability_hit(0), 13)] {
            app.input = Input::default();
            let p = egui::Pos2::ZERO + rect.center().to_vec2() * 0.8;
            hud_test_button_frame(&mut app, &ctx, p, None, false, button);
            hud_test_button_frame(&mut app, &ctx, p, None, false, button);
            hud_test_button_frame(&mut app, &ctx, p, Some(true), false, button);
            let mut payload = ClientPayload::default();
            app.input.append(&mut payload);
            assert_eq!(payload.keys.len(), 1);
            assert_eq!(
                (payload.keys[0].key_type, payload.keys[0].key_event),
                (key, proto::key_event::KEY_DOWN)
            );
            hud_test_button_frame(&mut app, &ctx, p, Some(false), false, button);
        }
        flush_textures(&ctx);
    }
}
#[test]
fn hud_geometry_matches_cpp_card_partition_and_anchor() {
    let g = HudGeometry::new(egui::vec2(1600., 900.), 2);
    assert_eq!(g.card, hud_rect(516., 767., 568., 121.));
    assert_eq!(g.xp(), hud_rect(516., 754., 568., 9.));
    assert_eq!(g.stat(0), hud_rect(666., 787.5, 88., 72.));
    assert_eq!(g.stat(1), hud_rect(762., 787.5, 88., 72.));
    assert_eq!(g.stat(2), hud_rect(858., 787.5, 88., 72.));
    assert_eq!(g.ability(0), hud_rect(968., 788., 46., 46.));
    assert_eq!(g.ability(1), hud_rect(1022., 788., 46., 46.));
    assert_eq!(g.ability_hit(0), hud_rect(968., 775., 46., 59.));
    let third = HudGeometry::new(egui::vec2(1600., 900.), 3);
    assert_eq!(third.card, hud_rect(489., 767., 622., 121.));
    assert_eq!(third.ability(2).right(), third.card.right() - 16.);
}
#[test]
fn hud_scale_matches_cpp_physical_pixels_despite_zoom_and_dpi() {
    for ppp in [0.5, 1., 1.5, 2.] {
        let cpp_scale = 0.6 + 0.4 * 0.5;
        let scale = cpp_scale / ppp;
        let logical_screen = egui::vec2(1280., 720.) / ppp;
        let g = HudGeometry::new(logical_screen / scale, 2);
        let physical_min = g.card.min.to_vec2() * scale * ppp;
        assert!((physical_min.x - 412.8).abs() < 0.001);
        assert!((physical_min.y - 613.6).abs() < 0.001);
        assert!((g.card.width() * scale * ppp - 454.4).abs() < 0.001);
        assert!((g.card.height() * scale * ppp - 96.8).abs() < 0.001);
    }
}
#[test]
fn hud_defaults_are_player_type_defaults_not_zero_thresholds() {
    let d = hud_player_defaults();
    assert_eq!((d.level, d.max_energy), (1, 30));
    assert_eq!((d.energy, d.speed, d.energy_regen), (30., 150., 1.));
    assert_eq!(
        (
            d.experience,
            d.previous_level_experience,
            d.next_level_experience
        ),
        (0., 0., 4.)
    );
}
#[test]
fn hud_third_ability_requires_entity_and_nested_presence() {
    let mut e = proto::Entity::default();
    e.ability_three = Some(Box::default());
    assert!(hud_abilities(&e)[2].is_none());
    e.set(proto::Entity::FIELD_ABILITY_THREE);
    assert!(hud_abilities(&e)[2].is_none());
    e.ability_three
        .as_mut()
        .unwrap()
        .set(proto::Ability::FIELD_LEVEL);
    assert!(hud_abilities(&e)[2].is_some()); // Explicit level zero is still present.
    e.ability_one = Some(Box::default());
    assert!(hud_abilities(&e)[0].is_none());
    e.set(proto::Entity::FIELD_ABILITY_ONE);
    assert!(hud_abilities(&e)[0].is_some());
}
#[test]
fn hud_ability_enabled_states_match_cpp_upgrade_not_cast_predicate() {
    let mut a = proto::Ability::default();
    a.locked = true;
    a.disabled = true;
    a.energy_cost = 20.;
    a.level = 2;
    a.max_level = 5;
    for f in [
        proto::Ability::FIELD_LOCKED,
        proto::Ability::FIELD_DISABLED,
        proto::Ability::FIELD_ENERGY_COST,
        proto::Ability::FIELD_LEVEL,
        proto::Ability::FIELD_MAX_LEVEL,
    ] {
        a.set(f);
    }
    let slot = hud_slot(Some(&a), 0., 1);
    assert!(slot.locked && slot.disabled && !slot.affordable && slot.upgradable);
    assert!(!hud_slot(Some(&a), 100., 0).upgradable);
    a.level = 5;
    assert!(!hud_slot(Some(&a), 100., 3).upgradable);
    a.max_level = 0;
    assert_eq!(hud_slot(Some(&a), 100., 3).max_level, 5);
    assert!(hud_slot(None, 100., 3).locked);
    assert!(!hud_slot(None, 100., 3).upgradable);
}
#[test]
fn hud_key_labels_use_primary_then_secondary_in_active_loadout() {
    let mut c = Config::default();
    assert_eq!(hud_key_hint(&c, 1), "1");
    assert_eq!(hud_key_hint(&c, 18), "V");
    c.loadout = 1;
    c.bindings[1].get_mut("Upgrade Speed").unwrap().keys = [None, Some("ArrowLeft".into())];
    assert_eq!(hud_key_hint(&c, 18), "Left");
    c.bindings[1].get_mut("Upgrade Speed").unwrap().keys = [None, None];
    assert_eq!(hud_key_hint(&c, 18), "");
    for (binding, label) in [
        ("Enter", "Return"),
        ("Shift", "Left Shift"),
        ("Semicolon", ";"),
        ("Backslash", "\\"),
    ] {
        c.bindings[1].get_mut("Upgrade Speed").unwrap().keys = [Some(binding.into()), None];
        assert_eq!(hud_key_hint(&c, 18), label);
    }
}
#[test]
fn hud_cooldown_wedge_starts_at_twelve_and_sweeps_clockwise() {
    let mesh = hud_cooldown_mesh(egui::pos2(10., 20.), 23., 0.25);
    let first = mesh.vertices[1].pos;
    let last = mesh.vertices.last().unwrap().pos;
    assert!((first.x - 10.).abs() < 0.0001 && (first.y + 3.).abs() < 0.0001);
    assert!((last.x - 33.).abs() < 0.0001 && (last.y - 20.).abs() < 0.0001);
    assert_eq!(mesh.vertices.len(), 16); // floor(48 * .25) + 2 segments + center + endpoint.
    assert_eq!(mesh.indices.len(), 42);
    assert!(
        mesh.vertices
            .iter()
            .all(|v| v.color == hud_rgba(0, 0, 0, 150))
    );
}
#[test]
fn hud_tooltip_tokenization_matches_cpp_tiers_tags_and_punctuation() {
    let tokens = hud_tokenize("Gain 3/4/5 (+spd). Cost 15.", 2);
    assert_eq!(
        tokens.iter().map(|(s, _)| s.as_str()).collect::<String>(),
        "Gain 3/4/5 (+spd). Cost 15."
    );
    assert!(tokens.contains(&("4".into(), Color32::from_rgb(255, 214, 120))));
    assert!(tokens.contains(&("3".into(), Color32::from_rgb(104, 156, 206))));
    assert!(tokens.contains(&("(+spd)".into(), Color32::from_rgb(132, 200, 148))));
    assert!(tokens.contains(&("15".into(), Color32::from_rgb(120, 200, 255))));
    assert_eq!(tokens.last().unwrap(), &(".".into(), HUD_TEXT));
    assert_eq!(hud_tokenize("雪 0.5 sec.", 0)[0], ("雪 ".into(), HUD_TEXT));
}
#[test]
fn hud_description_expansion_matches_cpp_speed_regen_and_sentence_rules() {
    assert_eq!(
        hud_expand_description("Gain {{speed|60/90/120}} speed.", false),
        "Gain 60/90/120 (+spd) speed."
    );
    assert_eq!(
        hud_expand_description("Gain {{speed|60/90/120}} speed.", true),
        "Gain 2/3/4 (+spd) speed."
    );
    assert_eq!(
        hud_expand_description("Reduce speed by {{speed|150}} and regen by 5.", true),
        "Reduce speed by 5 (-spd) and regen by 5 (-regen)."
    );
    assert_eq!(
        hud_expand_description("Grant enemies 8 regen. Costs 15 energy.", false),
        "Grant enemies 8 (+regen) regen. Costs 15 energy."
    );
    assert_eq!(
        hud_expand_description("Move with {{speed|300}} speed.", false),
        "Move with 300 (spd) speed."
    );
    // C++'s two-word regen heuristic also annotates this duration; parity
    // preserves that behavior instead of making a new prose interpretation.
    assert_eq!(
        hud_expand_description("Gain 3 regen for 0.5 sec.", false),
        "Gain 3 (+regen) regen for 0.5 (+regen) sec."
    );
    assert_eq!(
        hud_expand_description("{{other|7}} {{8}} {{speed|oops}}", false),
        "7 8 oops (spd)"
    );
}
fn hud_test_populate(app: &mut App) {
    let mut e = proto::Entity::default();
    e.id = 7;
    e.entity_type = proto::entity_type::PLAYER;
    e.hero_type = 17;
    e.upgrade_points = 3;
    for f in [
        proto::Entity::FIELD_ID,
        proto::Entity::FIELD_ENTITY_TYPE,
        proto::Entity::FIELD_HERO_TYPE,
        proto::Entity::FIELD_UPGRADE_POINTS,
        proto::Entity::FIELD_ABILITY_ONE,
        proto::Entity::FIELD_ABILITY_TWO,
        proto::Entity::FIELD_ABILITY_THREE,
    ] {
        e.set(f);
    }
    for ability in [&mut e.ability_one, &mut e.ability_two, &mut e.ability_three] {
        let mut a = proto::Ability::default();
        a.level = 2;
        a.max_level = 5;
        a.set(proto::Ability::FIELD_LEVEL);
        a.set(proto::Ability::FIELD_MAX_LEVEL);
        *ability = Some(Box::new(a));
    }
    let mut frame = proto::Frame {
        has_self_id: true,
        self_id: 7,
        entities: vec![e],
        ..Default::default()
    };
    app.session.world.apply(&mut frame);
    app.phase = Phase::Playing;
    app.config.game.insert("interface_scale".into(), 0.5.into());
}
fn hud_test_frame(
    app: &mut App,
    ctx: &egui::Context,
    pointer: egui::Pos2,
    pressed: Option<bool>,
    shift: bool,
) {
    hud_test_button_frame(
        app,
        ctx,
        pointer,
        pressed,
        shift,
        egui::PointerButton::Primary,
    );
}
fn hud_test_button_frame(
    app: &mut App,
    ctx: &egui::Context,
    pointer: egui::Pos2,
    pressed: Option<bool>,
    shift: bool,
    button: egui::PointerButton,
) {
    let mut events = vec![egui::Event::PointerMoved(pointer)];
    if let Some(pressed) = pressed {
        events.push(egui::Event::PointerButton {
            pos: pointer,
            button,
            pressed,
            modifiers: egui::Modifiers {
                shift,
                ..Default::default()
            },
        });
    }
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(hud_rect(0., 0., 1280., 720.)),
            events,
            ..Default::default()
        },
        |_| app.hud_hero_bar(ctx),
    );
    output.textures_delta.clear();
}
#[test]
fn hud_actual_click_targets_queue_only_upgrade_keydowns_immediately() {
    let (mut app, ctx, _dir) = synthetic_app();
    hud_test_populate(&mut app);
    // Reference uiScale .8, same as the production C++ offline capture.
    let g = HudGeometry::new(egui::vec2(1600., 900.), 3);
    for (rect, key) in [
        (g.stat(0), 18),
        (g.stat(1), 17),
        (g.stat(2), 16),
        (g.ability_hit(0), 13),
        (g.ability_hit(1), 15),
        (g.ability_hit(2), 14),
    ] {
        app.input = Input::default();
        let p = egui::Pos2::ZERO + rect.center().to_vec2() * 0.8;
        hud_test_frame(&mut app, &ctx, p, None, false);
        hud_test_frame(&mut app, &ctx, p, None, false);
        hud_test_frame(&mut app, &ctx, p, Some(true), false);
        let mut pending = ClientPayload::default();
        app.input.append(&mut pending);
        assert_eq!(pending.keys.len(), 1, "target {key}");
        assert_eq!(
            (pending.keys[0].key_type, pending.keys[0].key_event),
            (key, proto::key_event::KEY_DOWN)
        );
        let mut retry = ClientPayload::default();
        app.input.append(&mut retry);
        assert_eq!(retry.keys[0].key_type, key); // Rendering never finalizes an unaccepted send.
        app.input.sent();
        let mut sent = ClientPayload::default();
        app.input.append(&mut sent);
        assert!(sent.keys.is_empty());
        hud_test_frame(&mut app, &ctx, p, Some(false), false);
    }
    flush_textures(&ctx);
}
#[test]
fn hud_shift_click_keeps_same_upgrade_mapping_and_menu_blocks_upgrade() {
    let (mut app, ctx, _dir) = synthetic_app();
    hud_test_populate(&mut app);
    let g = HudGeometry::new(egui::vec2(1600., 900.), 3);
    let p = egui::Pos2::ZERO + g.ability_hit(1).center().to_vec2() * 0.8;
    hud_test_frame(&mut app, &ctx, p, None, true);
    hud_test_frame(&mut app, &ctx, p, None, true);
    hud_test_frame(&mut app, &ctx, p, Some(true), true);
    let mut payload = ClientPayload::default();
    app.input.append(&mut payload);
    assert_eq!(payload.keys.len(), 1);
    assert_eq!(payload.keys[0].key_type, 15); // No cast, bulk-upgrade synthesis, or modifier rewrite.
    hud_test_frame(&mut app, &ctx, p, Some(false), true);
    app.input = Input::default();
    app.settings_open = true;
    hud_test_frame(&mut app, &ctx, p, Some(true), true);
    let mut blocked = ClientPayload::default();
    app.input.append(&mut blocked);
    assert!(blocked.keys.is_empty());
    hud_test_frame(&mut app, &ctx, p, Some(false), false);
    app.settings_open = false;
    app.session.world.entities[0].state.upgrade_points = 0;
    hud_test_frame(&mut app, &ctx, p, Some(true), false);
    let mut no_points = ClientPayload::default();
    app.input.append(&mut no_points);
    assert!(no_points.keys.is_empty()); // A non-upgradable ability is never a cast button.
    flush_textures(&ctx);
}

#[test]
fn stats_upgrades_use_first_letters_bound_keys_and_config_steps() {
    let mut world = World::default();
    let mut cfg = Config::default();
    assert!(collect_upgrades(&world, &cfg).is_none());

    let mut e = proto::Entity::default();
    e.id = 7;
    e.entity_type = proto::entity_type::PLAYER;
    e.speed = 225.;
    e.max_energy = 55;
    e.energy_regen = 1.6; // 3 * 0.2 above default 1.0 (tests float rounding).
    e.upgrade_points = 4;
    for f in [
        proto::Entity::FIELD_ID,
        proto::Entity::FIELD_ENTITY_TYPE,
        proto::Entity::FIELD_SPEED,
        proto::Entity::FIELD_MAX_ENERGY,
        proto::Entity::FIELD_ENERGY_REGEN,
        proto::Entity::FIELD_UPGRADE_POINTS,
        proto::Entity::FIELD_ABILITY_ONE,
        proto::Entity::FIELD_ABILITY_TWO,
    ] {
        e.set(f);
    }
    let make_ability = |level, max_level| {
        let mut a = proto::Ability::default();
        a.level = level;
        a.max_level = max_level;
        a.set(proto::Ability::FIELD_LEVEL);
        a.set(proto::Ability::FIELD_MAX_LEVEL);
        Box::new(a)
    };
    e.ability_one = Some(make_ability(3, 5));
    e.ability_two = Some(make_ability(5, 5));
    e.ability_three = Some(Box::default()); // No nested fields set: excluded.

    let mut frame = proto::Frame {
        has_self_id: true,
        self_id: 7,
        entities: vec![e],
        ..Default::default()
    };
    world.apply(&mut frame);

    let upgrades = collect_upgrades(&world, &cfg).unwrap();
    assert_eq!(upgrades.points, 4);
    assert_eq!(
        upgrades.items,
        vec![
            UpgradeItem {
                label: "S".into(),
                title: "Speed".into(),
                level: 5,
                max_level: 24,
                is_ability: false,
            },
            UpgradeItem {
                label: "E".into(),
                title: "Max Energy".into(),
                level: 5,
                max_level: 54,
                is_ability: false,
            },
            UpgradeItem {
                label: "R".into(),
                title: "Energy Regen".into(),
                level: 3,
                max_level: 30,
                is_ability: false,
            },
            UpgradeItem {
                label: "1".into(),
                title: "Ability 1".into(),
                level: 3,
                max_level: 5,
                is_ability: true,
            },
            UpgradeItem {
                label: "2".into(),
                title: "Ability 2".into(),
                level: 5,
                max_level: 5,
                is_ability: true,
            },
        ]
    );

    // Custom keybindings + third ability + maxed stats.
    cfg.loadout = 1;
    cfg.bindings[1].get_mut("Ability One").unwrap().keys = [None, None];
    cfg.bindings[1].get_mut("Ability Two").unwrap().keys = [Some("Q".into()), None];
    cfg.bindings[1].get_mut("Ability Three").unwrap().keys = [Some("F".into()), None];
    let own = &mut world.entities[0].state;
    own.speed = 510.;
    own.max_energy = 300;
    own.energy_regen = 7.;
    own.ability_three = Some(make_ability(2, 5));
    own.set(proto::Entity::FIELD_ABILITY_THREE);
    let maxed = collect_upgrades(&world, &cfg).unwrap();
    assert_eq!(
        maxed
            .items
            .iter()
            .map(|i| (i.label.as_str(), i.level, i.max_level))
            .collect::<Vec<_>>(),
        vec![
            ("S", 24, 24),
            ("E", 54, 54),
            ("R", 30, 30),
            ("A1", 3, 5),
            ("Q", 5, 5),
            ("F", 2, 5),
        ]
    );
}

#[test]
fn stats_window_renders_compactly_with_checkboxes_and_upgrades() {
    let (mut app, ctx, _dir) = synthetic_app();
    let mut frame = eframe::Frame::_new_kittest();
    ctx.options_mut(|options| options.warn_on_id_clash = true);
    hud_test_populate(&mut app);
    app.stats.open = true;

    for (phase, show_stats, show_upgrades) in [
        (Phase::Playing, false, false),
        (Phase::Playing, true, false),
        (Phase::Playing, false, true),
        (Phase::Results, true, true),
    ] {
        app.phase = phase;
        app.stats.show_stats = show_stats;
        app.stats.show_upgrades = show_upgrades;
        let mut output = ctx.run_ui(menu_input(1280., 720.), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
        assert!(
            !output.shapes.iter().any(|s| id_clash_in_shape(&s.shape)),
            "Stats widget ID clash at show_stats={show_stats}, show_upgrades={show_upgrades}"
        );
        if phase == Phase::Playing && show_upgrades {
            let dot_y = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Circle(c) if (c.radius - 4.).abs() < 0.01 => Some(c.center.y),
                _ => None,
            });
            let tile_y = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if (r.rect.height() - 34.).abs() < 0.01 => {
                    Some(r.rect.center().y)
                }
                _ => None,
            });
            let (Some(dot_y), Some(tile_y)) = (dot_y, tile_y) else {
                panic!("expected hero dot and upgrade tile shapes");
            };
            assert!(
                (dot_y - tile_y).abs() < 0.01,
                "hero dot y={dot_y} must match tile center y={tile_y}"
            );
        }
    }
    assert!(app.session.transport.is_none());
    flush_textures(&ctx);
}

#[test]
fn stats_tracker_counts_downs_and_reads_rescues_and_survival() {
    let mut world = World::default();
    let mut tracker = SessionStatsTracker::default();
    assert!(tracker.snapshot(&world).is_none());

    let mut e = proto::Entity::default();
    e.id = 7;
    e.entity_type = proto::entity_type::PLAYER;
    e.death_timer = -1.;
    e.rescued_count = 3;
    e.survival_time = 252;
    for f in [
        proto::Entity::FIELD_ID,
        proto::Entity::FIELD_ENTITY_TYPE,
        proto::Entity::FIELD_DEATH_TIMER,
        proto::Entity::FIELD_RESCUED_COUNT,
        proto::Entity::FIELD_SURVIVAL_TIME,
    ] {
        e.set(f);
    }
    let mut frame = proto::Frame {
        has_self_id: true,
        self_id: 7,
        entities: vec![e],
        ..Default::default()
    };
    world.apply(&mut frame);
    tracker.observe(&world);
    assert_eq!(
        tracker.snapshot(&world),
        Some(SessionStats {
            rescues: 3,
            survival: 252,
            downs: 0,
        })
    );

    // Entering downed state counts once, staying downed does not double-count.
    world.entities[0].state.death_timer = 9.5;
    tracker.observe(&world);
    world.entities[0].state.death_timer = 4.2;
    tracker.observe(&world);
    assert_eq!(tracker.snapshot(&world).unwrap().downs, 1);

    // Revive and get downed again -> 2.
    world.entities[0].state.death_timer = -1.;
    tracker.observe(&world);
    world.entities[0].state.death_timer = 10.;
    tracker.observe(&world);
    assert_eq!(tracker.snapshot(&world).unwrap().downs, 2);

    // New entity ID starts a fresh counter.
    let mut e2 = proto::Entity::default();
    e2.id = 8;
    e2.entity_type = proto::entity_type::PLAYER;
    e2.death_timer = -1.;
    for f in [
        proto::Entity::FIELD_ID,
        proto::Entity::FIELD_ENTITY_TYPE,
        proto::Entity::FIELD_DEATH_TIMER,
    ] {
        e2.set(f);
    }
    let mut frame2 = proto::Frame {
        has_self_id: true,
        self_id: 8,
        entities: vec![e2],
        ..Default::default()
    };
    world.apply(&mut frame2);
    tracker.observe(&world);
    assert_eq!(tracker.snapshot(&world).unwrap().downs, 0);

    // Reconnecting/spawning already downed counts as 1 down.
    tracker.reset();
    let idx = world.entities.iter().position(|x| x.state.id == 8).unwrap();
    world.entities[idx].state.death_timer = 6.;
    tracker.observe(&world);
    assert_eq!(tracker.snapshot(&world).unwrap().downs, 1);

    assert_eq!(stats_compact_duration(42), "0:42");
    assert_eq!(stats_compact_duration(252), "4:12");
    assert_eq!(stats_compact_duration(3725), "1:02:05");
}

#[test]
fn hud_hero_name_and_circle_are_centered_in_identity_column() {
    let (mut app, ctx, _dir) = synthetic_app();
    hud_test_populate(&mut app);
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(hud_rect(0., 0., 1280., 720.)),
            ..Default::default()
        },
        |_| app.hud_hero_bar(&ctx),
    );
    output.textures_delta.clear();
    let g = HudGeometry::new(egui::vec2(1600., 900.), 3);
    let scale = 0.8;
    let expected_x = (g.card.left() + 68.) * scale;
    let hero = app.catalog.hero(17).unwrap();
    let hero_color = assets::color(hero.fill);
    let circle_rect = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Mesh(m)
                if m.vertices.len() == 4 && m.vertices.iter().all(|v| v.color == hero_color) =>
            {
                let (min_x, max_x, min_y, max_y) = m.vertices.iter().fold(
                    (
                        f32::INFINITY,
                        f32::NEG_INFINITY,
                        f32::INFINITY,
                        f32::NEG_INFINITY,
                    ),
                    |(x0, x1, y0, y1), v| (x0.min(v.pos.x), x1.max(v.pos.x), y0.min(v.pos.y), y1.max(v.pos.y)),
                );
                (((max_x - min_x) - 36. * scale).abs() < 1.).then_some(egui::Rect::from_min_max(
                    egui::pos2(min_x, min_y),
                    egui::pos2(max_x, max_y),
                ))
            }
            _ => None,
        })
        .expect("hero circle quad");
    assert!(
        (circle_rect.center().x - expected_x).abs() < 0.05,
        "hero circle center x={} must match identity column center {expected_x}",
        circle_rect.center().x
    );
    let name_text = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == hero.name.as_str() => Some(t),
            _ => None,
        })
        .expect("hero name text shape");
    let name_center_x = name_text.pos.x + name_text.galley.size().x * 0.5;
    assert!(
        (name_center_x - expected_x).abs() < 0.05,
        "hero name center x={name_center_x} must match identity column center {expected_x}"
    );
    let level_text = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text() == "1" && circle_rect.contains(t.pos) =>
            {
                Some(t)
            }
            _ => None,
        })
        .expect("hero level text shape");
    let level_center = level_text.pos + level_text.galley.size() * 0.5;
    assert!(
        (level_center.x - circle_rect.center().x).abs() < 0.5
            && (level_center.y - circle_rect.center().y).abs() < 0.5,
        "level center {level_center:?} must match circle center {:?}",
        circle_rect.center()
    );
    flush_textures(&ctx);
}
