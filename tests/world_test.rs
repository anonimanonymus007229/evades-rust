use evades_rust::{
    movement::{Motion, MovementInput},
    proto::*,
    self_prediction::SelfPrediction,
    world::{World, WorldEntity},
};
fn entity(id: i32, spawn: bool) -> Entity {
    let mut e = Entity::default();
    e.id = id;
    e.set(Entity::FIELD_ID);
    if spawn {
        e.entity_type = entity_type::PLAYER;
        e.set(Entity::FIELD_ENTITY_TYPE);
    }
    e
}
fn packed(id: u32, x: f32) -> PackedUpdate {
    PackedUpdate {
        id,
        has_x: true,
        has_y: false,
        has_radius: false,
        x,
        y: 0.0,
        radius: 0.0,
    }
}

#[test]
fn collision_radius_uses_catalog_default_without_mutating_server_state() {
    let catalog = evades_rust::assets::Catalog::load().unwrap();
    let mut e = WorldEntity {
        state: Entity::default(),
        prev: [0.; 3],
        curr: [0.; 3],
        since_update: 0.,
        since_radius_update: 0.,
    };
    e.state.entity_type = entity_type::WALL_ENEMY;
    let default = catalog.visuals[entity_type::WALL_ENEMY as usize].radius;
    assert_eq!(default, 30.);
    assert_eq!(e.collision_radius(default), 30.);
    assert_eq!(e.state.radius, 0.);
    e.state.radius = 45.;
    assert_eq!(e.collision_radius(default), 45.);
    assert_eq!(e.state.radius, 45.);
    for radius in [-1., f32::INFINITY, f32::NEG_INFINITY] {
        e.state.radius = radius;
        assert_eq!(e.collision_radius(default), radius);
    }
    e.state.radius = f32::NAN;
    assert!(e.collision_radius(default).is_nan());
}

#[test]
fn browser_frame_merge_packed_precedence_and_draining() {
    let mut f = decode_frame(include_bytes!("fixtures/frame_v4.bin")).unwrap();
    let metadata = (
        f.sequence,
        f.complete,
        f.spectating,
        f.has_server_time,
        f.server_time,
        f.self_id,
    );
    let mut w = World::default();
    w.apply(&mut f);
    assert_eq!(
        (
            f.sequence,
            f.complete,
            f.spectating,
            f.has_server_time,
            f.server_time,
            f.self_id
        ),
        metadata
    );
    assert!(
        f.entities.is_empty()
            && f.global_entities.is_empty()
            && f.packed.is_empty()
            && f.chat.messages.is_empty()
    );
    let own = w.own().unwrap();
    assert_eq!(own.state.name, "reference");
    assert_eq!(own.curr, [55.0, 66.0, 17.0]);
    assert_eq!(
        w.global_entities.iter().find(|e| e.id == 9).unwrap().name,
        "global"
    );
    assert!(w.has_area && w.has_map());
    assert!(w.spectating);
    let mut delta = entity(w.self_id, false);
    delta.y = 99.0;
    delta.set(Entity::FIELD_Y);
    let mut f = Frame {
        sequence: 124,
        entities: vec![delta],
        ..Frame::default()
    };
    w.apply(&mut f);
    let own = w.own().unwrap();
    assert_eq!(own.state.name, "reference");
    assert_eq!(own.curr, [55.0, 99.0, 17.0]);
    assert_eq!(own.prev[1], 66.0);
    let mut removed = entity(w.self_id, false);
    removed.removed = true;
    removed.set(Entity::FIELD_REMOVED);
    w.apply(&mut Frame {
        entities: vec![removed],
        ..Frame::default()
    });
    assert!(w.own().is_none());
}
#[test]
fn dense_swap_remove_and_presence_merge() {
    let mut w = World::default();
    let mut e = entity(1, true);
    e.x = 5.0;
    e.y = 6.0;
    e.radius = 14.0;
    e.name = "move allocation, not Entity clone".into();
    for field in [
        Entity::FIELD_X,
        Entity::FIELD_Y,
        Entity::FIELD_RADIUS,
        Entity::FIELD_NAME,
    ] {
        e.set(field);
    }
    let name_allocation = e.name.as_ptr();
    let mut f = Frame {
        has_self_id: true,
        self_id: 1,
        entities: vec![e, entity(2, true), entity(3, true)],
        packed: vec![packed(1, 50.0)],
        ..Frame::default()
    };
    w.apply(&mut f);
    assert_eq!(w.own().unwrap().state.name.as_ptr(), name_allocation);
    assert_eq!(w.own().unwrap().curr, [50.0, 6.0, 14.0]);
    let mut d = entity(1, false);
    d.x = 0.0;
    d.set(Entity::FIELD_X);
    d.name.clear();
    d.set(Entity::FIELD_NAME);
    w.apply(&mut Frame {
        entities: vec![d],
        ..Frame::default()
    });
    let own = w.own().unwrap();
    assert_eq!(own.curr, [0.0, 6.0, 14.0]);
    assert_eq!(own.prev[0], 50.0);
    assert!(own.state.name.is_empty());
    for id in [1, 3, 2] {
        let mut removed = entity(id, false);
        removed.removed = true;
        removed.set(Entity::FIELD_REMOVED);
        w.apply(&mut Frame {
            entities: vec![removed],
            ..Frame::default()
        });
        assert!(!w.entities.iter().any(|e| e.state.id == id));
        for existing in &w.entities {
            let id = existing.state.id;
            w.self_id = id;
            assert_eq!(w.own().unwrap().state.id, id);
        }
    }
    assert!(w.entities.is_empty());
    let mut unknown = entity(99, false);
    unknown.x = 12.0;
    unknown.set(Entity::FIELD_X);
    w.apply(&mut Frame {
        entities: vec![unknown],
        ..Frame::default()
    });
    assert!(w.entities.is_empty());
}
#[test]
fn global_metadata_separate_from_local_movement_and_complete_global() {
    let mut w = World::default();
    let mut global = entity(7, false);
    global.name = "global".into();
    global.set(Entity::FIELD_NAME);
    w.apply(&mut Frame {
        has_self_id: true,
        self_id: 7,
        global_entities: vec![global],
        packed: vec![packed(7, 123.0)],
        ..Frame::default()
    });
    assert_eq!(w.global_entities[0].x, 0.0);
    assert!(w.own().is_none());
    w.apply(&mut Frame {
        entities: vec![entity(7, true)],
        ..Frame::default()
    });
    assert!(w.own().is_some());
    let mut d = entity(7, false);
    d.name = "new".into();
    d.set(Entity::FIELD_NAME);
    w.apply(&mut Frame {
        global_entities: vec![d],
        ..Frame::default()
    });
    assert_eq!(w.global_entities[0].name, "new");
    w.apply(&mut Frame {
        complete_global: true,
        ..Frame::default()
    });
    assert!(w.global_entities.is_empty() && w.own().is_some());
    w.apply(&mut Frame {
        global_entities: vec![entity(1, false), entity(2, false), entity(3, false)],
        ..Frame::default()
    });
    for id in [1, 3, 2] {
        let mut removed = entity(id, false);
        removed.removed = true;
        removed.set(Entity::FIELD_REMOVED);
        w.apply(&mut Frame {
            global_entities: vec![removed],
            ..Frame::default()
        });
        assert!(!w.global_entities.iter().any(|e| e.id == id));
    }
}
#[test]
fn reset_complete_area_settings_chat_and_tick_rate_lifetimes() {
    let mut w = World::default();
    let mut f = Frame {
        has_area: true,
        has_map: true,
        map_complete: true,
        has_self_id: true,
        self_id: 7,
        has_tick_rate: true,
        tick_rate: 20.0,
        ..Frame::default()
    };
    f.area.name = "keep".into();
    f.area.set(Area::FIELD_NAME);
    f.entities.push(entity(7, true));
    f.global_entities.push(entity(7, false));
    f.has_settings = true;
    f.settings.updated = true;
    f.settings.set(Settings::FIELD_UPDATED);
    f.has_chat = true;
    let mut m = ChatMessage::default();
    m.text = "retained".into();
    f.chat.messages.push(m);
    w.apply(&mut f);
    w.tick(0.025);
    assert_eq!(w.time, 0.025);
    let epoch = w.motion_epoch();
    w.apply(&mut Frame {
        reset: true,
        ..Frame::default()
    });
    assert!(w.entities.is_empty() && w.global_entities.is_empty() && w.own().is_none());
    assert!(w.has_area && w.has_map());
    assert_eq!(w.area.name, "keep");
    assert!(w.motion_epoch() > epoch);
    w.apply(&mut Frame {
        complete: true,
        ..Frame::default()
    });
    assert!(!w.has_area && w.has_map());
    assert!(w.area.name.is_empty());
    w.reset();
    assert!(!w.has_area && !w.has_map());
    assert_eq!(w.time, 0.0);
    assert_eq!(w.tick_rate, 20.0);
    assert!(w.settings.updated);
    assert_eq!(w.chats.front().unwrap().text, "retained");
    w.apply(&mut Frame {
        has_tick_rate: true,
        tick_rate: 0.0,
        ..Frame::default()
    });
    assert_eq!(w.tick_rate, 20.0);
    w.apply(&mut Frame {
        has_tick_rate: true,
        tick_rate: f32::NAN,
        ..Frame::default()
    });
    assert_eq!(w.tick_rate, 20.0);
    w.apply(&mut Frame {
        sequence: u32::MAX,
        ..Frame::default()
    });
    assert_eq!(w.last_sequence, u32::MAX);
}
#[test]
fn browser_maps_append_and_complete_replace_without_losing_zones() {
    let first = decode_binary_map(include_bytes!("fixtures/map_v1.bin")).unwrap();
    let second = decode_binary_map(include_bytes!("fixtures/map_no_environment.bin")).unwrap();
    let multi = decode_binary_map(include_bytes!("fixtures/map_multiblock.bin")).unwrap();
    assert_eq!(multi.map.zones.len(), 4);
    let initial_len = first.map.zones.len();
    let extra_len = second.map.zones.len();
    let mut w = World::default();
    w.apply(&mut Frame {
        has_map: true,
        map_complete: true,
        map: first.map,
        ..Frame::default()
    });
    let initial_zone = w.map.zones[0].clone();
    w.apply(&mut Frame {
        has_map: true,
        map_complete: false,
        map: second.map,
        ..Frame::default()
    });
    assert_eq!(w.map.zones.len(), initial_len + extra_len);
    assert_eq!(w.map.zones[0], initial_zone);
    w.apply(&mut Frame {
        has_map: true,
        map_complete: true,
        map: multi.map,
        ..Frame::default()
    });
    assert_eq!(w.map.zones.len(), 4);
    let mut metadata = Map::default();
    metadata.width = 123;
    metadata.set(Map::FIELD_WIDTH);
    w.apply(&mut Frame {
        has_map: true,
        map: metadata,
        ..Frame::default()
    });
    assert_eq!(w.map.zones.len(), 4);
    assert_eq!(w.map.width, 123);
    w.apply(&mut Frame {
        has_map: true,
        map_complete: true,
        ..Frame::default()
    });
    assert!(w.map.zones.is_empty());
}
#[test]
fn interpolation_promotes_only_present_axes_and_clamps() {
    let mut w = World::default();
    let mut e = entity(1, true);
    e.x = 10.0;
    e.y = 20.0;
    e.radius = 15.0;
    for field in [Entity::FIELD_X, Entity::FIELD_Y, Entity::FIELD_RADIUS] {
        e.set(field);
    }
    w.apply(&mut Frame {
        has_tick_rate: true,
        tick_rate: 20.0,
        entities: vec![e],
        ..Frame::default()
    });
    assert_eq!(w.entity_pos(&w.entities[0], true), [10.0, 20.0, 15.0]);
    let mut d = entity(1, false);
    d.x = 20.0;
    d.set(Entity::FIELD_X);
    w.apply(&mut Frame {
        entities: vec![d],
        ..Frame::default()
    });
    w.tick(0.025);
    assert_eq!(w.entity_pos(&w.entities[0], true), [15.0, 20.0, 15.0]);
    assert_eq!(w.entity_pos(&w.entities[0], false), [20.0, 20.0, 15.0]);
    w.tick(0.1);
    assert_eq!(w.entity_pos(&w.entities[0], true), [20.0, 20.0, 15.0]);
    let mut d = entity(1, false);
    d.y = 40.0;
    d.set(Entity::FIELD_Y);
    w.apply(&mut Frame {
        entities: vec![d],
        ..Frame::default()
    });
    assert_eq!(w.entities[0].prev, [10.0, 20.0, 15.0]);
    assert_eq!(w.entities[0].curr, [20.0, 40.0, 15.0]);
    w.tick(0.025);
    assert_eq!(w.entity_pos(&w.entities[0], true), [15.0, 30.0, 15.0]);
}
#[test]
fn sparse_minimize_radius_does_not_restart_on_position_updates() {
    let mut w = World::default();
    let mut e = entity(493, true);
    e.entity_type = entity_type::NORMAL_ENEMY;
    e.x = 2400.;
    e.y = 100.;
    e.set(Entity::FIELD_X);
    e.set(Entity::FIELD_Y);
    w.apply(&mut Frame {
        has_tick_rate: true,
        tick_rate: 60.,
        entities: vec![e],
        ..Frame::default()
    });
    assert_eq!(w.entities[0].collision_radius(18.), 18.);
    let radius = |r| PackedUpdate {
        id: 493,
        has_radius: true,
        radius: r,
        ..PackedUpdate::default()
    };
    w.apply(&mut Frame {
        packed: vec![radius(9.)],
        ..Frame::default()
    });
    assert_eq!(w.entity_pos(&w.entities[0], true)[2], 9.);
    for i in 0..240 {
        w.apply(&mut Frame {
            packed: vec![packed(493, 2400. + i as f32 * 0.625)],
            ..Frame::default()
        });
        assert_eq!(w.entity_pos(&w.entities[0], true)[2], 9.);
        w.tick(1. / 120.);
        assert_eq!(w.entity_pos(&w.entities[0], true)[2], 9.);
        w.tick(1. / 120.);
    }
    w.apply(&mut Frame {
        packed: vec![radius(9.14025)],
        ..Frame::default()
    });
    w.tick(1. / 120.);
    let half = w.entity_pos(&w.entities[0], true)[2];
    assert!((half - 9.070125).abs() < 0.00001);
    w.apply(&mut Frame {
        packed: vec![packed(493, 2551.)],
        ..Frame::default()
    });
    assert_eq!(w.entity_pos(&w.entities[0], true)[2], half);
    w.tick(1. / 120.);
    assert_eq!(w.entity_pos(&w.entities[0], true)[2], 9.14025);
    w.apply(&mut Frame {
        packed: vec![packed(493, 2552.)],
        ..Frame::default()
    });
    assert_eq!(w.entity_pos(&w.entities[0], true)[2], 9.14025);
}
#[test]
fn chat_ring_is_bounded_and_source_ordered() {
    let mut w = World::default();
    let mut f = Frame {
        has_chat: true,
        ..Frame::default()
    };
    for i in 0..250 {
        let mut m = ChatMessage::default();
        m.text = i.to_string();
        f.chat.messages.push(m);
    }
    w.apply(&mut f);
    assert_eq!(w.chats.len(), 200);
    assert_eq!(w.chats.front().unwrap().text, "50");
    assert_eq!(w.chats.back().unwrap().text, "249");
    assert!(f.chat.messages.is_empty());
}
#[test]
fn storage_sizes_no_prediction_entity_copies() {
    use std::mem::size_of;
    println!(
        "sizes bytes: Entity={} WorldEntity={} Motion={} MovementInput={} World={} SelfPrediction={}",
        size_of::<Entity>(),
        size_of::<WorldEntity>(),
        size_of::<Motion>(),
        size_of::<MovementInput>(),
        size_of::<World>(),
        size_of::<SelfPrediction>()
    );
    assert!(size_of::<WorldEntity>() <= size_of::<Entity>() + 32);
    assert_eq!(size_of::<Motion>(), 40);
}
