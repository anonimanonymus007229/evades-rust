use evades_rust::{
    movement::{Motion, MovementInput, MovementPhysics},
    proto::*,
    world::World,
};
fn own_frame() -> Frame {
    let mut f = Frame {
        has_area: true,
        has_self_id: true,
        self_id: 1,
        has_tick_rate: true,
        tick_rate: 60.0,
        ..Frame::default()
    };
    f.area.width = 1000;
    f.area.height = 1000;
    for field in [Area::FIELD_WIDTH, Area::FIELD_HEIGHT, Area::FIELD_ZONES] {
        f.area.set(field);
    }
    let mut z = Zone::default();
    z.width = 1000;
    z.height = 1000;
    z.r#type = zone_type::ACTIVE_ZONE;
    f.area.zones.push(z);
    let mut e = Entity::default();
    e.id = 1;
    e.entity_type = entity_type::PLAYER;
    e.x = 200.0;
    e.y = 200.0;
    e.speed = 300.0;
    e.radius = 15.0;
    for field in [
        Entity::FIELD_ID,
        Entity::FIELD_ENTITY_TYPE,
        Entity::FIELD_X,
        Entity::FIELD_Y,
        Entity::FIELD_SPEED,
        Entity::FIELD_RADIUS,
    ] {
        e.set(field);
    }
    f.entities.push(e);
    f
}
fn speed(mut f: Frame, offset: f64) -> f64 {
    let mut w = World::default();
    w.apply(&mut f);
    MovementPhysics::new(&w, &w.own().unwrap().state).speed(
        &MovementInput::default(),
        200.0,
        200.0,
        offset,
    )
}
fn near(got: f64, expected: f64) {
    assert!((got - expected).abs() < 1e-4, "got {got}, want {expected}");
}
fn set_timed(e: &mut Entity, kind: usize, timer: f32) {
    let field = match kind {
        0 => {
            e.mortar_activated = true;
            e.mortar_time = timer;
            Entity::FIELD_MORTAR_TIME
        }
        1 => {
            e.electrocuted = true;
            e.electrocuted_time_left = timer;
            Entity::FIELD_ELECTROCUTED_TIME_LEFT
        }
        2 => {
            e.is_snowballed = true;
            e.snowballed_time_left = timer;
            Entity::FIELD_SNOWBALLED_TIME_LEFT
        }
        3 => {
            e.is_orbiting = true;
            e.orbiting_time_left = timer;
            Entity::FIELD_ORBITING_TIME_LEFT
        }
        4 => {
            e.is_iced = true;
            e.iced_time_left = timer;
            Entity::FIELD_ICED_TIME_LEFT
        }
        5 => {
            e.is_burning = true;
            e.is_burning_time = timer;
            Entity::FIELD_IS_BURNING_TIME
        }
        6 => {
            e.is_bandaging = true;
            e.bandaging_time_left = timer;
            Entity::FIELD_BANDAGING_TIME_LEFT
        }
        7 => {
            e.fusion_activated = true;
            e.fusion_time = timer;
            Entity::FIELD_FUSION_TIME
        }
        8 => {
            e.is_umbreled = true;
            e.umbreled_time = timer;
            Entity::FIELD_UMBRELED_TIME
        }
        _ => {
            e.is_poisoned = true;
            e.poisoned_time_left = timer;
            Entity::FIELD_POISONED_TIME_LEFT
        }
    };
    e.set(field);
}
#[test]
fn ordinary_timers_expire_at_browser_tick_offsets() {
    for (kind, multiplier) in [0.0, 0.0, 0.0, 0.0, 0.0, 0.05, 0.5, 0.7, 0.2, 3.0]
        .into_iter()
        .enumerate()
    {
        let mut f = own_frame();
        set_timed(&mut f.entities[0], kind, 50.0);
        near(speed(f.clone(), 2.0), 300.0 * multiplier);
        near(speed(f, 3.0), 300.0);
        let mut f = own_frame();
        set_timed(&mut f.entities[0], kind, f32::NAN);
        near(speed(f, 100.0), 300.0 * multiplier);
    }
    for kind in 0..6 {
        let mut f = own_frame();
        let e = &mut f.entities[0];
        match kind {
            0 => e.is_freezing = true,
            1 => e.is_stone = true,
            2 => e.is_clinging = true,
            3 => {
                e.death_timer = 0.0;
                e.set(Entity::FIELD_DEATH_TIMER);
            }
            4 => {
                e.void_time = 1.0;
                e.set(Entity::FIELD_VOID_TIME);
            }
            _ => {
                let mut effect = Effect::default();
                effect.effect_type = effect_type::HARDEN_EFFECT;
                e.effects.push(effect);
            }
        }
        near(speed(f, 0.0), 0.0);
    }
}
fn ability(kind: i32, level: i32) -> Box<Ability> {
    let mut a = Ability::default();
    a.ability_type = kind;
    a.level = level;
    a.set(Ability::FIELD_ABILITY_TYPE);
    Box::new(a)
}
#[test]
fn ability_tables_boost_selection_and_hero_exceptions() {
    for level in 0..=6 {
        let ix = (level as usize).saturating_sub(1).min(4);
        for kind in [
            ability_type::DEPART,
            ability_type::FLOW,
            ability_type::NIGHT,
        ] {
            let mut f = own_frame();
            let e = &mut f.entities[0];
            e.hero_type = hero_type::REAPER;
            e.ability_two = Some(ability(kind, level));
            let expected = match kind {
                ability_type::DEPART => {
                    e.is_departed = true;
                    if level == 0 {
                        0.0
                    } else {
                        [270.0, 285.0, 300.0, 315.0, 330.0][ix]
                    }
                }
                ability_type::FLOW => {
                    let mut effect = Effect::default();
                    effect.effect_type = effect_type::FLOW_EFFECT;
                    e.effects.push(effect);
                    300.0
                        + if level == 0 {
                            0.0
                        } else {
                            [60.0, 90.0, 120.0, 150.0, 180.0][ix]
                        }
                }
                _ => {
                    e.night_activated = true;
                    300.0
                        + if level == 0 {
                            0.0
                        } else {
                            [0.0, 37.5, 75.0, 112.5, 150.0][ix]
                        }
                }
            };
            near(speed(f, 0.0), expected);
        }
    }
    let mut f = own_frame();
    let e = &mut f.entities[0];
    e.is_departed = true;
    e.hero_type = hero_type::GLOB;
    e.ability_one = Some(ability(ability_type::DEPART, 5));
    near(speed(f, 0.0), 300.0);
    for (hero, boost) in [(hero_type::FACTORB, 90.0), (hero_type::MAGMAX, 60.0)] {
        let mut f = own_frame();
        let e = &mut f.entities[0];
        e.hero_type = hero;
        e.mutatiorb_buff_speed_boost = true;
        near(speed(f, 0.0), 300.0 + boost);
    }
    let mut f = own_frame();
    let e = &mut f.entities[0];
    e.under_dabot_effect = true;
    e.is_sticky_coat_activated = true;
    e.sticky_coat_total_players = 2;
    e.sweet_tooth_consumed = true;
    e.sweet_tooth_stat_boost = 40.0;
    e.stream_path_speed_boost = 50.0;
    e.sour_candy_consumed = true;
    e.sour_candy_stat_reduction = 0.5;
    near(speed(f.clone(), 0.0), 155.0);
    f.entities[0].in_stream_path = true;
    near(speed(f, 0.0), 335.0);
}
#[test]
fn enemy_slows_are_unique_zone_gated_and_scanner_immune() {
    let mut f = own_frame();
    for (id, kind) in [
        (2, effect_type::ENEMY_SLOWING_EFFECT),
        (3, effect_type::ENEMY_SLOWING_EFFECT),
        (4, effect_type::ENEMY_FREEZING_EFFECT),
        (5, effect_type::ENEMY_WITHERING_EFFECT),
    ] {
        let mut enemy = Entity::default();
        enemy.id = id;
        enemy.entity_type = entity_type::NORMAL_ENEMY;
        enemy.x = 200.0;
        enemy.y = 200.0;
        enemy.set(Entity::FIELD_ENTITY_TYPE);
        let mut aura = Effect::default();
        aura.effect_type = kind;
        aura.radius = 100.0;
        enemy.effects.push(aura);
        f.entities.push(enemy);
    }
    near(speed(f.clone(), 0.0), 300.0 * 0.7 * 0.15 * 0.8);
    f.entities[0].robo_scanner_id = 1.0;
    f.entities[0].set(Entity::FIELD_ROBO_SCANNER_ID);
    near(speed(f.clone(), 0.0), 300.0 * 0.15 * 0.8);
    let mut disabled = ability(ability_type::FLOW, 1);
    disabled.disabled = true;
    f.entities[0].ability_one = Some(disabled);
    near(speed(f.clone(), 0.0), 300.0 * 0.7 * 0.15 * 0.8);
    f.entities[0].effects_multiplier = 0.0;
    f.entities[0].set(Entity::FIELD_EFFECTS_MULTIPLIER);
    near(speed(f.clone(), 0.0), 300.0);
    f.entities[0].effects_multiplier = 1.0;
    f.area.zones[0].r#type = zone_type::SAFE_ZONE;
    near(speed(f, 0.0), 300.0);
}
#[test]
fn client_lookahead_can_use_moving_aura_without_mutating_world() {
    let mut frame = own_frame();
    let mut enemy = Entity::default();
    enemy.id = 2;
    enemy.entity_type = entity_type::FREEZING_ENEMY;
    enemy.x = 200.;
    enemy.y = 200.;
    enemy.set(Entity::FIELD_ENTITY_TYPE);
    let mut aura = Effect::default();
    aura.effect_type = effect_type::ENEMY_FREEZING_EFFECT;
    aura.radius = 100.;
    enemy.effects.push(aura);
    frame.entities.push(enemy);
    let mut w = World::default();
    w.apply(&mut frame);
    let state = &w.own().unwrap().state;
    let start = Motion {
        x: 200.,
        y: 200.,
        ..Default::default()
    };
    let input = MovementInput {
        mouse_active: true,
        mouse_x: 300.,
        ..Default::default()
    };
    let physics = MovementPhysics::new(&w, state);
    let frozen = physics.step(start, &input, 0., 1.);
    let free = physics.step_with_auras(start, &input, 1., 1., |id| {
        (id == 2).then_some([900., 900.])
    });
    near(frozen.x - start.x, 300. * 0.15 / 60.);
    near(free.x - start.x, 300. / 60.);
    let authoritative = MovementPhysics::authoritative(&w, state);
    let actual = authoritative.step_with_auras(start, &input, 1., 1., |_| Some([900., 900.]));
    near(actual.x - start.x, frozen.x - start.x);
}
#[test]
fn defaults_and_departed_reaper_collision_exception() {
    let mut f = own_frame();
    let mut missing = Entity::default();
    missing.id = 1;
    missing.entity_type = entity_type::PLAYER;
    missing.x = 200.0;
    missing.y = 200.0;
    missing.set(Entity::FIELD_ENTITY_TYPE);
    f.entities[0] = missing;
    let mut w = World::default();
    w.apply(&mut f);
    let physics = MovementPhysics::new(&w, &w.own().unwrap().state);
    near(physics.radius(), 15.0);
    near(
        physics.speed(&MovementInput::default(), 200.0, 200.0, 0.0),
        150.0,
    );
    let mut f = own_frame();
    let e = &mut f.entities[0];
    e.hero_type = hero_type::REAPER;
    e.is_departed = true;
    e.ability_one = Some(ability(ability_type::DEPART, 5));
    e.x = 985.0;
    let mut w = World::default();
    w.apply(&mut f);
    let physics = MovementPhysics::new(&w, &w.own().unwrap().state);
    let mut input = MovementInput::default();
    input.held[key_type::D_KEY as usize] = true;
    let step = physics.step(
        Motion {
            x: 985.0,
            y: 200.0,
            ..Motion::default()
        },
        &input,
        0.0,
        1.0,
    );
    near(step.x, 990.5);
    assert!(!step.hit_x);
}
