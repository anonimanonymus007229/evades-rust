use super::*;

fn hero_app() -> (App, egui::Context, tempfile::TempDir) {
    let (mut app, ctx, dir) = synthetic_app();
    app.phase = Phase::Heroes;
    app.session.handshake = true;
    (app, ctx, dir)
}
fn hero_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280., 720.),
        )),
        events,
        focused: true,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.heroes_ui(ui));
    output.textures_delta.clear();
    output
}
fn hero_key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn hero_press(pos: egui::Pos2) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }
}
fn hero_slot_pos(app: &App, slot: usize) -> egui::Pos2 {
    let scale = 0.6 + 0.4 * app.config.number("interface_scale");
    hero_cell(1280. / scale, slot).center() * scale
}

#[test]
fn hero_select_mixed_keyboard_pointer_events_activate_in_frame_order() {
    for pointer_first in [false, true] {
        let (mut app, ctx, _dir) = hero_app();
        let click_rime = hero_press(hero_slot_pos(&app, 1));
        let enter = hero_key(egui::Key::Enter);
        let events = if pointer_first {
            vec![click_rime, enter]
        } else {
            vec![enter, click_rime]
        };
        hero_frame(&mut app, &ctx, events);
        assert!(app.phase == Phase::Playing);
        assert_eq!(app.config.hero, if pointer_first { 26 } else { 17 });
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn hero_select_first_activation_stops_later_navigation_and_activations() {
    for pointer in [false, true] {
        let (mut app, ctx, _dir) = hero_app();
        let events = if pointer {
            vec![
                hero_press(hero_slot_pos(&app, 1)),
                hero_press(hero_slot_pos(&app, 0)),
            ]
        } else {
            vec![
                hero_key(egui::Key::Enter),
                hero_key(egui::Key::ArrowRight),
                hero_key(egui::Key::Enter),
            ]
        };
        hero_frame(&mut app, &ctx, events);
        assert!(app.phase == Phase::Playing);
        assert_eq!(app.config.hero, if pointer { 26 } else { 17 });
        assert_eq!(
            ctx.data(|d| d.get_temp::<(usize, bool)>(egui::Id::unique("hero-cpp-menu-state"))),
            Some((0, false))
        );
    }
}

#[test]
fn hero_select_locked_actions_allow_later_valid_events_in_both_directions() {
    for pointer_first in [false, true] {
        let (mut app, ctx, _dir) = hero_app();
        app.progress = Some(BTreeMap::new());
        let events = if pointer_first {
            vec![
                hero_press(hero_slot_pos(&app, 2)),
                hero_key(egui::Key::ArrowRight),
                hero_key(egui::Key::Enter),
            ]
        } else {
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique("hero-cpp-menu-state"), (2usize, false))
            });
            vec![
                hero_key(egui::Key::Enter),
                hero_press(hero_slot_pos(&app, 1)),
            ]
        };
        hero_frame(&mut app, &ctx, events);
        assert!(app.phase == Phase::Playing);
        assert_eq!(app.config.hero, 26);
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn hero_select_logout_and_activation_respect_frame_order() {
    for logout_first in [false, true] {
        let (mut app, ctx, _dir) = hero_app();
        app.account_name = "Synthetic account".into();
        let scale = 0.6 + 0.4 * app.config.number("interface_scale");
        let logout = hero_press(egui::pos2(149., 43.) * scale);
        let enter = hero_key(egui::Key::Enter);
        let events = if logout_first {
            vec![logout, enter]
        } else {
            vec![enter, logout]
        };
        hero_frame(&mut app, &ctx, events);
        assert_eq!(app.phase == Phase::Login, logout_first);
        assert_eq!(app.account_name.is_empty(), logout_first);
        assert_eq!(app.config.hero, 17);
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn hero_select_back_returns_to_login_without_logout_or_reconnect() {
    let (mut app, ctx, dir) = hero_app();
    let cache = dir.path().join("session.dpapi");
    std::fs::write(&cache, b"synthetic cached session").unwrap();
    app.account_name = "Synthetic account".into();
    app.username = "synthetic user".into();
    app.password = "synthetic password".into();
    app.cookie_session = "synthetic session".into();
    app.cookie_csrf = "synthetic csrf".into();
    app.accounts.push(SavedLogin {
        username: "saved synthetic user".into(),
        password: "saved synthetic password".into(),
    });
    app.progress = Some(BTreeMap::new());
    app.session.pending_auth = Some(Auth::Cached);
    app.session.joined = true;
    app.resume_play = true;
    app.ever_spawned = true;
    app.chat_open = true;
    app.send_chat = Some("unsent chat".into());
    app.input.commands.held[19] = true;
    let scale = 0.6 + 0.4 * app.config.number("interface_scale");
    hero_frame(
        &mut app,
        &ctx,
        vec![hero_press(egui::pos2(59., 43.) * scale)],
    );
    assert!(app.phase == Phase::Login);
    assert!(!app.session.handshake);
    assert!(!app.session.joined);
    assert!(!app.resume_play);
    assert!(app.session.pending_auth.is_none());
    assert!(app.session.transport.is_none());
    assert!(!app.ever_spawned);
    assert!(!app.chat_open);
    assert!(app.send_chat.is_none());
    assert!(app.input.commands.held.iter().all(|held| !held));
    assert_eq!(app.account_name, "Synthetic account");
    assert_eq!(app.username, "synthetic user");
    assert_eq!(app.password, "synthetic password");
    assert_eq!(app.cookie_session, "synthetic session");
    assert_eq!(app.cookie_csrf, "synthetic csrf");
    assert_eq!(
        app.accounts.last().unwrap().username,
        "saved synthetic user"
    );
    assert!(app.progress.is_some());
    assert_eq!(std::fs::read(cache).unwrap(), b"synthetic cached session");
}

#[test]
fn hero_select_back_and_activation_respect_frame_order() {
    for back_first in [false, true] {
        let (mut app, ctx, _dir) = hero_app();
        app.account_name = "Synthetic account".into();
        let scale = 0.6 + 0.4 * app.config.number("interface_scale");
        let back = hero_press(egui::pos2(59., 43.) * scale);
        let enter = hero_key(egui::Key::Enter);
        let events = if back_first {
            vec![back, enter]
        } else {
            vec![enter, back]
        };
        hero_frame(&mut app, &ctx, events);
        assert_eq!(app.phase == Phase::Login, back_first);
        assert_eq!(app.phase == Phase::Playing, !back_first);
        assert_eq!(app.account_name, "Synthetic account");
        assert!(app.session.pending_auth.is_none());
    }
}

#[test]
fn hero_select_back_is_first_header_button_left_of_logout() {
    let (mut app, ctx, _dir) = hero_app();
    let output = hero_frame(&mut app, &ctx, vec![]);
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if matches!(text.galley.job.text.as_str(), "Back" | "Log out") =>
            {
                Some((text.galley.job.text.as_str(), text.pos))
            }
            _ => None,
        })
        .collect();
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0].0, "Back");
    assert_eq!(labels[1].0, "Log out");
    assert!(labels[0].1.x < labels[1].1.x);
    assert!((labels[0].1.y - labels[1].1.y).abs() < 0.01);
}

#[test]
fn hero_select_server_switch_stops_later_activation_and_opening_is_nonterminal() {
    for open_first in [false, true] {
        let (mut app, ctx, _dir) = hero_app();
        let scale = 0.6 + 0.4 * app.config.number("interface_scale");
        let bx = 1280. / scale - 174.;
        app.servers.push(ServerInfo {
            region: crate::net::Region::EU,
            backend_index: 1,
            game_index: 1,
            label: "EU 2".into(),
            connected: 0,
            capacity: 100,
        });
        app.selected_server_label = "EU 1".into();
        let item = hero_press(egui::pos2(bx + 75., 70.) * scale);
        let events = if open_first {
            vec![
                hero_press(egui::pos2(bx + 75., 43.) * scale),
                item,
                hero_key(egui::Key::Enter),
            ]
        } else {
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique("hero-cpp-menu-state"), (0usize, true))
            });
            vec![item, hero_key(egui::Key::Enter)]
        };
        hero_frame(&mut app, &ctx, events);
        assert!(
            app.phase == Phase::Heroes,
            "smoke connect is a no-op, but dispatch must still stop"
        );
        assert_eq!(app.config.server, 1);
        assert!(app.session.transport.is_none());
        assert!(app.session.pending_auth.is_none());
    }
}

#[test]
fn hero_select_activation_prevents_later_server_switch() {
    let (mut app, ctx, _dir) = hero_app();
    let scale = 0.6 + 0.4 * app.config.number("interface_scale");
    let bx = 1280. / scale - 174.;
    app.servers.push(ServerInfo {
        region: crate::net::Region::EU,
        backend_index: 1,
        game_index: 1,
        label: "EU 2".into(),
        connected: 0,
        capacity: 100,
    });
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("hero-cpp-menu-state"), (0usize, true)));
    let original_server = app.config.server;
    hero_frame(
        &mut app,
        &ctx,
        vec![
            hero_key(egui::Key::Enter),
            hero_press(egui::pos2(bx + 75., 70.) * scale),
        ],
    );
    assert!(app.phase == Phase::Playing);
    assert_eq!(app.config.hero, 17);
    assert_eq!(app.config.server, original_server);
    assert!(app.session.transport.is_none());
}

#[test]
fn hero_select_missing_progress_and_guest_match_cpp_load_progress() {
    let (mut app, ctx, _dir) = hero_app();
    app.progress = None;
    assert!((0..app.catalog.heroes.len()).all(|i| app.hero_unlocked(i)));
    app.progress = Some(
        app.catalog
            .unlock_conditions
            .iter()
            .map(|(name, _)| (name.clone(), u32::MAX))
            .collect(),
    );
    assert!(app.hero_unlocked(0));
    app.guest = true;
    assert!(!app.hero_unlocked(0));
    assert!(app.hero_unlocked(17));
    assert!(app.hero_unlocked(26));
    hero_frame(&mut app, &ctx, vec![]);
}

#[test]
fn hero_select_locked_cursor_does_not_skip_or_commit_and_space_activates() {
    let (mut app, ctx, _dir) = hero_app();
    app.progress = Some(BTreeMap::new());
    hero_frame(
        &mut app,
        &ctx,
        vec![
            hero_key(egui::Key::ArrowRight),
            hero_key(egui::Key::ArrowRight),
            hero_key(egui::Key::Space),
        ],
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<(usize, bool)>(egui::Id::unique("hero-cpp-menu-state"))),
        Some((2, false))
    );
    assert!(app.phase == Phase::Heroes);
    assert_eq!(app.config.hero, 17);
    hero_frame(
        &mut app,
        &ctx,
        vec![hero_key(egui::Key::ArrowLeft), hero_key(egui::Key::Space)],
    );
    assert!(app.phase == Phase::Playing);
    assert_eq!(app.config.hero, 26);
    assert!(app.session.transport.is_none());
}

#[test]
fn hero_select_mouse_down_activates_immediately_but_locked_click_is_ignored() {
    for (slot, should_play) in [(1, true), (2, false)] {
        let (mut app, ctx, _dir) = hero_app();
        app.progress = Some(BTreeMap::new());
        let scale = 0.6 + 0.4 * app.config.number("interface_scale");
        let pos = hero_cell(1280. / scale, slot).center() * scale;
        hero_frame(&mut app, &ctx, vec![]);
        for pressed in [true, false] {
            hero_frame(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            assert_eq!(
                app.phase == Phase::Playing,
                should_play,
                "SDL activates on mouse-down, not release"
            );
        }
        assert_eq!(app.phase == Phase::Playing, should_play);
        assert_eq!(app.config.hero, if should_play { 26 } else { 17 });
        assert!(app.session.transport.is_none());
    }
}

#[test]
fn hero_select_open_server_picker_swallows_underlying_hero_click() {
    let (mut app, ctx, _dir) = hero_app();
    app.progress = None;
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("hero-cpp-menu-state"), (0usize, true)));
    let pos = egui::pos2(160., 140.);
    for pressed in [true, false] {
        hero_frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.phase == Phase::Heroes);
    assert_eq!(
        ctx.data(|d| d.get_temp::<(usize, bool)>(egui::Id::unique("hero-cpp-menu-state"))),
        Some((0, false))
    );
    assert!(app.session.pending_auth.is_none());
}

#[test]
fn hero_select_reference_capture_geometry_uses_physical_scale_not_egui_cards() {
    let (mut app, ctx, _dir) = hero_app();
    app.config.game.insert("interface_scale".into(), 0.5.into());
    app.progress = None;
    app.account_name = "Offline preview".into();
    app.selected_server_label = "EU 1".into();
    let output = hero_frame(&mut app, &ctx, vec![]);
    let expected = egui::Rect::from_min_size(egui::pos2(100.8, 105.6), egui::vec2(126.4, 86.4));
    let first_card = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            // The card panel is the only 158x108 logical quad painted for a hero.
            egui::Shape::Mesh(mesh) if mesh.vertices.len() == 4 => {
                let bounds = mesh.calc_bounds();
                ((bounds.width() - expected.width()).abs() < 0.01
                    && (bounds.height() - expected.height()).abs() < 0.01)
                    .then_some(bounds)
            }
            _ => None,
        })
        .expect("first hero card rectangle");
    assert!((first_card.min - expected.min).length() < 0.01);
    assert!((first_card.max - expected.max).length() < 0.01);
    let texts: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Choose your hero"));
    assert!(texts.contains(&"Offline preview  -  click a hero, or arrow keys + Enter"));
    assert!(texts.contains(&"no account progress loaded - showing all heroes"));
    assert!(!texts.iter().any(|text| text.contains("YOUR HERO")
        || text.contains("DESTINATION")
        || text.contains("PLAY")));
}

#[test]
fn hero_select_layout_matches_cpp_fixed_cells_and_unbounded_columns() {
    assert_eq!(hero_columns(1280.), 6);
    assert_eq!(hero_columns(1920.), 10);
    assert_eq!(hero_columns(320.), 1);
    assert_eq!(
        hero_cell(1280., 0),
        egui::Rect::from_min_size(egui::pos2(136., 132.), egui::vec2(158., 108.))
    );
    assert_eq!(hero_cell(1280., 6).min, egui::pos2(136., 252.));
    assert_eq!(hero_cell(320., 1).min, egui::pos2(81., 252.));
}

#[test]
fn hero_select_cursor_wraps_horizontally_and_clamps_vertically() {
    assert_eq!(hero_cursor(0, 6, 32, egui::Key::ArrowLeft), 31);
    assert_eq!(hero_cursor(31, 6, 32, egui::Key::ArrowRight), 0);
    assert_eq!(hero_cursor(3, 6, 32, egui::Key::ArrowUp), 0);
    assert_eq!(hero_cursor(28, 6, 32, egui::Key::ArrowDown), 31);
    assert_eq!(hero_cursor(4, 6, 32, egui::Key::ArrowRight), 5);
}

#[test]
fn hero_select_cards_tint_the_neutral_panel_and_truncate_channels() {
    let (body, border, back) = hero_colors(0xff0000, true);
    assert_eq!(body, Color32::RED);
    // 255 * 0.12 + 42 * 0.88 = 67.56 and 42 * 0.88 = 36.96 truncate, not round.
    assert_eq!(border, Color32::from_rgb(67, 36, 36));
    // 255 * 0.06 + 24 * 0.94 = 37.86 and 24 * 0.94 = 22.56 truncate, not round.
    assert_eq!(back, Color32::from_rgb(37, 22, 22));
    assert_eq!(
        hero_colors(0xff0000, false),
        (
            Color32::from_rgb(60, 60, 60),
            Color32::from_rgb(34, 34, 34),
            Color32::from_rgb(20, 20, 20)
        )
    );
    assert_eq!(hero_colors(0xff0000, false), hero_colors(0x3333ff, false));
}

#[test]
fn hero_select_requirement_wrap_and_utf8_ellipsis_match_cpp() {
    let measure = |text: &str| text.chars().count() as f32 * 8.;
    assert_eq!(
        hero_requirement_lines("Defeat Central Core 40", measure),
        ["Defeat Central", "Core 40"]
    );
    assert_eq!(
        hero_ellipsize("Jötunn / Shatter", 80., measure),
        "Jötunn ..."
    );
    assert_eq!(hero_requirement_lines("locked", measure), ["locked"]);
}
