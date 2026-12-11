use evades_rust::{movement::*, proto::*, self_prediction::SelfPrediction, world::World};
use serde_json::Value;
macro_rules! message_fields { ($ty:ident { $($field:ident : $value:expr),* $(,)? }) => {{ let mut message = $ty::default(); $(message.$field = $value;)* message }}; }

fn near(got: f64, expected: f64) {
    assert!(
        got.is_finite() && (got - expected).abs() < 1e-4,
        "got {got:.9}, expected {expected:.9}"
    );
}
fn message<T: Codec>(hex: &str) -> T {
    assert_eq!(hex.len() % 2, 0);
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    T::from_bytes(&bytes).unwrap()
}
fn initial_frame() -> Frame {
    let mut f = Frame {
        complete: true,
        has_self_id: true,
        self_id: 1,
        has_tick_rate: true,
        tick_rate: 60.0,
        has_area: true,
        ..Frame::default()
    };
    f.area.width = 1000;
    f.area.height = 1000;
    for field in [
        Area::FIELD_X,
        Area::FIELD_Y,
        Area::FIELD_WIDTH,
        Area::FIELD_HEIGHT,
        Area::FIELD_ZONES,
    ] {
        f.area.set(field);
    }
    let mut zone = message_fields!(Zone {
        width: 1000,
        height: 1000,
        friction: 1.0,
        r#type: zone_type::ACTIVE_ZONE
    });
    zone.set(Zone::FIELD_FRICTION);
    f.area.zones.push(zone);
    let mut own = message_fields!(Entity {
        id: 1,
        entity_type: entity_type::PLAYER,
        hero_type: hero_type::MAGMAX,
        x: 200.0,
        y: 200.0,
        speed: 300.0,
        radius: 15.0,
        death_timer: -1.0
    });
    for field in [
        Entity::FIELD_ID,
        Entity::FIELD_ENTITY_TYPE,
        Entity::FIELD_HERO_TYPE,
        Entity::FIELD_X,
        Entity::FIELD_Y,
        Entity::FIELD_SPEED,
        Entity::FIELD_RADIUS,
        Entity::FIELD_DEATH_TIMER,
    ] {
        own.set(field);
    }
    f.entities.push(own);
    f
}
fn key_command(sequence: i32, key: i32, event: i32) -> ClientPayload {
    let mut c = message_fields!(ClientPayload { sequence: sequence });
    c.set(ClientPayload::FIELD_SEQUENCE);
    let mut k = message_fields!(Key {
        key_type: key,
        key_event: event
    });
    k.set(Key::FIELD_KEY_TYPE);
    k.set(Key::FIELD_KEY_EVENT);
    c.keys.push(k);
    c.set(ClientPayload::FIELD_KEYS);
    c
}
fn right() -> MovementInput {
    let mut input = MovementInput::default();
    input.apply(&key_command(1, key_type::D_KEY, key_event::KEY_DOWN));
    input
}
fn start(f: &mut Frame) -> (World, SelfPrediction) {
    let mut w = World::default();
    w.apply(f);
    let mut p = SelfPrediction::default();
    p.observe(f, &mut w, 1.0);
    p.update(&mut w, 1.0, 0.0, true, 0.0);
    (w, p)
}

#[test]
fn browser_movement_all_49_cases() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/movement.json")).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    let tables = &fixture["tables"];
    assert_eq!(cases.len(), 49);
    for c in cases {
        let lookup = |key: &str| &tables[key][c[key].as_u64().unwrap() as usize];
        let mut f = Frame {
            complete: true,
            has_self_id: true,
            self_id: 1,
            has_tick_rate: true,
            tick_rate: c["rate"].as_f64().unwrap() as f32,
            has_area: true,
            area: message(lookup("area").as_str().unwrap()),
            ..Frame::default()
        };
        f.entities.push(message(lookup("self").as_str().unwrap()));
        for wall in lookup("walls").as_array().unwrap() {
            f.entities.push(message(wall.as_str().unwrap()));
        }
        let mut w = World::default();
        w.apply(&mut f);
        let mut input = MovementInput::default();
        input.apply(&message(lookup("input").as_str().unwrap()));
        let own = &w.own().unwrap().state;
        let physics = MovementPhysics::new(&w, own);
        assert!(physics.supported(), "{}", c["name"]);
        let old = Motion {
            x: own.x as f64,
            y: own.y as f64,
            vx: c["vx"].as_f64().unwrap(),
            vy: c["vy"].as_f64().unwrap(),
            ..Motion::default()
        };
        let result = physics.step(
            old,
            &input,
            c["offset"].as_f64().unwrap(),
            c["fraction"].as_f64().unwrap(),
        );
        assert!(!result.unsupported, "{}", c["name"]);
        for (i, got) in [result.x, result.y, result.vx, result.vy]
            .into_iter()
            .enumerate()
        {
            let expected = c["expected"][i].as_f64().unwrap();
            assert!(
                (got - expected).abs() < 1e-4,
                "{} axis {i}: got {got}, expected {expected}",
                c["name"]
            );
        }
    }
}
#[test]
fn mouse_units_and_sent_input_history() {
    for (offset, scale, expected) in [
        (10.0, 1.0, 10),
        (10.0, 0.5, 20),
        (10.0, 2.0, 5),
        (1.0, 2.0, 1),
        (-1.0, 2.0, 0),
        (-3.0, 2.0, -1),
        (1.0, 1.0, 1),
        (1000.0, 1.0, 1000),
        (1.0, 0.0, 0),
        (f32::INFINITY, 1.0, 0),
        (1.0, f32::NAN, 0),
        (f32::MAX, f32::MIN_POSITIVE, i32::MAX),
    ] {
        assert_eq!(mouse_axis(offset, scale), expected);
    }
    let mut input = MovementInput::default();
    input.apply(&key_command(1, key_type::W_KEY, key_event::KEY_DOWN));
    assert!(input.down(key_type::W_KEY) && input.keyboard_active());
    let mut mouse = message_fields!(ClientPayload {
        mouse_down: Some(Box::new(message_fields!(MouseDown {
            updated: true,
            x: -70,
            y: 80
        })))
    });
    mouse.set(ClientPayload::FIELD_MOUSE_DOWN);
    input.apply(&mouse);
    assert!(input.down(key_type::W_KEY) && input.mouse_active && input.mouse_x == -70.0);
    input.apply(&ClientPayload::default());
    assert!(!input.mouse_active && input.down(key_type::W_KEY));
    input.apply(&key_command(2, key_type::W_KEY, key_event::KEY_UP));
    assert!(!input.down(key_type::W_KEY));
    input.apply(&key_command(3, -1, key_event::KEY_DOWN));
    assert!(!input.down(-1));
}
#[test]
fn reconciliation_ack_timestamps_release_and_lifecycle() {
    let (mut w, mut p) = start(&mut initial_frame());
    p.record_sent(&key_command(1, key_type::D_KEY, key_event::KEY_DOWN), 1.0);
    p.update(&mut w, 1.05, 0.05, true, 0.0);
    assert!(p.active());
    near(w.own().unwrap().state.x as f64, 200.0);
    near(w.prediction_target().unwrap().x, 215.0);
    let target = w.prediction_target();
    let display = w.prediction_display();
    p.update(&mut w, 1.05, 0.0, true, 0.0);
    assert_eq!(w.prediction_target(), target);
    assert_eq!(w.prediction_display(), display);
    assert_eq!(
        w.entity_pos(w.own().unwrap(), true)[0],
        display.unwrap().x as f32
    );
    let ping = message_fields!(ClientPayload {
        sequence: 0,
        ping: 9
    });
    p.record_sent(&ping, 1.051);
    assert_eq!(p.pending_count(), 1);
    assert!(p.sent_input().down(key_type::D_KEY));
    p.record_sent(&key_command(2, key_type::D_KEY, key_event::KEY_UP), 1.04);
    let mut moved = message_fields!(Entity { id: 1, x: 205.0 });
    moved.set(Entity::FIELD_ID);
    moved.set(Entity::FIELD_X);
    let mut ack = Frame {
        sequence: 1,
        entities: vec![moved],
        ..Frame::default()
    };
    w.apply(&mut ack);
    p.observe(&ack, &mut w, 1.06);
    assert_eq!((p.acked_sequence(), p.pending_count()), (1, 1));
    near(p.rtt_ms(), 60.0);
    p.update(&mut w, 1.06, 0.01, true, 0.0);
    near(w.prediction_target().unwrap().x, 212.0);
    near(w.own().unwrap().state.x as f64, 205.0);
    let mut duplicate = Frame::default();
    w.apply(&mut duplicate);
    p.observe(&duplicate, &mut w, 1.061);
    assert_eq!((p.acked_sequence(), p.pending_count()), (1, 1));
    let mut ack2 = Frame {
        sequence: 2,
        ..Frame::default()
    };
    w.apply(&mut ack2);
    p.observe(&ack2, &mut w, 1.08);
    assert_eq!((p.acked_sequence(), p.pending_count()), (2, 0));
    p.update(&mut w, 1.09, 0.01, false, 0.0);
    assert!(!p.active() && w.prediction_target().is_none());
    p.update(&mut w, 1.10, 0.01, true, 0.0);
    assert!(w.prediction_target().is_some());
    p.update(&mut w, 2.5, 0.01, true, 0.0);
    assert!(w.prediction_target().is_none());
    for i in 3..303 {
        p.record_sent(
            &key_command(i, key_type::D_KEY, key_event::KEY_DOWN),
            2.5 + i as f64 * 0.001,
        );
    }
    assert_eq!(p.pending_count(), 240);
    let mut moved = message_fields!(Entity { id: 1, x: 900.0 });
    moved.set(Entity::FIELD_ID);
    moved.set(Entity::FIELD_X);
    let mut tele = Frame {
        sequence: 302,
        entities: vec![moved],
        ..Frame::default()
    };
    w.apply(&mut tele);
    let epoch = w.motion_epoch();
    p.observe(&tele, &mut w, 3.0);
    assert_eq!(p.pending_count(), 0);
    assert!(w.motion_epoch() > epoch);
    let mut spectator = Frame {
        spectating: true,
        ..Frame::default()
    };
    w.apply(&mut spectator);
    p.observe(&spectator, &mut w, 3.01);
    p.update(&mut w, 3.02, 0.01, true, 0.0);
    assert!(!p.active() && w.prediction_target().is_none());
    p.record_sent(&key_command(303, key_type::D_KEY, key_event::KEY_UP), 3.03);
    assert_eq!(p.pending_count(), 0);
    p.reset();
    w.reset();
    assert_eq!(p.pending_count(), 0);
    assert!(!p.sent_input().keyboard_active() && w.prediction_target().is_none());
}
#[test]
fn server_clock_wrap() {
    let mut f = initial_frame();
    f.has_server_time = true;
    f.server_time = 0xffffff80;
    let mut w = World::default();
    w.apply(&mut f);
    let mut p = SelfPrediction::default();
    p.observe(&f, &mut w, 4.0);
    p.update(&mut w, 4.0, 0.0, true, 0.0);
    p.record_sent(&key_command(1, key_type::D_KEY, key_event::KEY_DOWN), 4.0);
    for i in 1..=16 {
        let mut next = Frame {
            has_server_time: true,
            server_time: f.server_time.wrapping_add(i * 16),
            ..Frame::default()
        };
        w.apply(&mut next);
        p.observe(&next, &mut w, 4.0 + i as f64 * 0.016);
        p.update(&mut w, 4.005 + i as f64 * 0.016, 0.016, true, 0.0);
        let x = w.prediction_target().unwrap().x;
        assert!(x.is_finite() && (200.0..220.0).contains(&x), "{x}");
    }
}
#[test]
fn conservative_fallback_and_fractional_portal_checks() {
    for kind in [
        effect_type::ENEMY_SLIPPERY_EFFECT,
        effect_type::ENEMY_GRAVITY_EFFECT,
        effect_type::ENEMY_REPELLING_EFFECT,
        effect_type::ENEMY_QUICKSAND_EFFECT,
        effect_type::ENEMY_ENLARGING_EFFECT,
    ] {
        let mut f = initial_frame();
        let mut enemy = message_fields!(Entity {
            id: 20,
            entity_type: entity_type::NORMAL_ENEMY,
            x: 200.0,
            y: 200.0
        });
        enemy.set(Entity::FIELD_ID);
        enemy.set(Entity::FIELD_ENTITY_TYPE);
        enemy.effects.push(message_fields!(Effect {
            effect_type: kind,
            radius: 100.0
        }));
        f.entities.push(enemy);
        let (w, _) = start(&mut f);
        assert!(!MovementPhysics::new(&w, &w.own().unwrap().state).supported());
    }
    for kind in [
        entity_type::GRAVITY_GHOST_ENEMY,
        entity_type::REPELLING_GHOST_ENEMY,
        entity_type::WIND_GHOST_ENEMY,
        entity_type::ICE_GHOST_ENEMY,
        entity_type::POISON_GHOST_ENEMY,
        entity_type::WIND_SNIPER_PROJECTILE,
        entity_type::ROBO_SCANNER_WIND_SNIPER_PROJECTILE,
    ] {
        let mut f = initial_frame();
        let mut ghost = message_fields!(Entity {
            id: 10,
            entity_type: kind,
            x: 200.0,
            y: 200.0,
            radius: 20.0
        });
        ghost.set(Entity::FIELD_ID);
        ghost.set(Entity::FIELD_ENTITY_TYPE);
        f.entities.push(ghost);
        let (w, _) = start(&mut f);
        assert!(!MovementPhysics::new(&w, &w.own().unwrap().state).supported());
    }
    let mut f = initial_frame();
    f.area.zones.push(message_fields!(Zone {
        x: 220,
        y: 150,
        width: 100,
        height: 100,
        r#type: zone_type::TELEPORT_ZONE
    }));
    let (mut w, mut p) = start(&mut f);
    let physics = MovementPhysics::new(&w, &w.own().unwrap().state);
    assert!(physics.supported());
    let step = physics.step(
        Motion {
            x: 200.0,
            y: 200.0,
            ..Motion::default()
        },
        &right(),
        0.0,
        1.0,
    );
    assert!(physics.step(step, &right(), 1.0, 1.0).unsupported);
    p.record_sent(&key_command(1, key_type::D_KEY, key_event::KEY_DOWN), 1.0);
    p.update(&mut w, 1.1, 0.1, true, 0.0);
    assert!(w.prediction_target().is_none());
    let mut f = initial_frame();
    f.entities[0].x = 100.0;
    f.entities[0].y = 100.1;
    f.area.zones.push(message_fields!(Zone {
        x: 102,
        y: 115,
        width: 1,
        height: 20,
        r#type: zone_type::TELEPORT_ZONE
    }));
    let (w, _) = start(&mut f);
    let physics = MovementPhysics::new(&w, &w.own().unwrap().state);
    assert!(physics.supported());
    assert!(
        physics
            .step(
                Motion {
                    x: 100.0,
                    y: 100.1,
                    ..Motion::default()
                },
                &right(),
                0.0,
                0.5
            )
            .unsupported
    );
    for change in 0..8 {
        let mut f = initial_frame();
        let e = &mut f.entities[0];
        match change {
            0 => e.hero_type = hero_type::CENT,
            1 => e.lead_time = 1.0,
            2 => e.has_pollinated = true,
            3 => e.is_enlarging = true,
            4 => e.is_wormhole = true,
            5 => e.void_time = 1.0,
            6 => e.radius = f32::NAN,
            _ => e.x = f32::INFINITY,
        }
        let (w, _) = start(&mut f);
        assert!(!MovementPhysics::new(&w, &w.own().unwrap().state).supported());
    }
}
#[test]
fn resets_identity_area_gap_and_invalid_time() {
    for transition in 0..5 {
        let (mut w, mut p) = start(&mut initial_frame());
        p.record_sent(&key_command(1, key_type::D_KEY, key_event::KEY_DOWN), 1.0);
        let mut frame = Frame::default();
        match transition {
            0 => {
                frame.reset = true;
                frame.has_self_id = true;
                frame.self_id = 1;
                frame.entities = initial_frame().entities;
            }
            1 => {
                frame.complete = true;
                frame.has_self_id = true;
                frame.self_id = 1;
                frame.has_area = true;
                frame.area = initial_frame().area;
                frame.entities = initial_frame().entities;
            }
            2 => {
                frame.has_self_id = true;
                frame.self_id = 2;
                let mut e = initial_frame().entities.pop().unwrap();
                e.id = 2;
                frame.entities.push(e);
            }
            3 => {
                frame.has_area = true;
                frame.area.index = 2;
                frame.area.set(Area::FIELD_INDEX);
            }
            _ => (),
        }
        w.apply(&mut frame);
        p.observe(&frame, &mut w, if transition == 4 { 2.1 } else { 1.1 });
        assert_eq!(p.pending_count(), 0);
        assert!(p.sent_input().down(key_type::D_KEY));
    }
    let (mut w, mut p) = start(&mut initial_frame());
    p.record_sent(
        &key_command(1, key_type::D_KEY, key_event::KEY_DOWN),
        f64::NAN,
    );
    assert_eq!(p.pending_count(), 0);
    p.observe(&Frame::default(), &mut w, f64::NAN);
    for now in [f64::NAN, f64::INFINITY, 0.9, 2.1] {
        p.update(&mut w, now, 0.01, true, 0.0);
        assert!(!p.active());
    }
}
