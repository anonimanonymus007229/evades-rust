//! Reduced replay checkpoints from `capture-20261227-220405-981.jsonl` (60 Hz,
//! Peculiar Pyramid: Tunnel 2, Parry lv1, Slash lv2/lv3).
use super::*;
use crate::{
    definitions,
    enemy_motion::Bounds,
    proto::{
        Area, ClientPayload, Effect, Key, Zone, ability_type, effect_type, entity_type, hero_type,
        key_event, key_type, zone_type,
    },
    simulation::{Game, Simulation},
};

fn test_sim() -> Simulation {
    let mut area = Area::default();
    area.width = 1000;
    area.height = 600;
    area.set(Area::FIELD_X);
    area.set(Area::FIELD_Y);
    area.set(Area::FIELD_WIDTH);
    area.set(Area::FIELD_HEIGHT);
    let mut z = Zone::default();
    z.r#type = zone_type::ACTIVE_ZONE;
    z.width = 1000;
    z.height = 600;
    z.set(Zone::FIELD_TYPE);
    z.set(Zone::FIELD_X);
    z.set(Zone::FIELD_Y);
    z.set(Zone::FIELD_WIDTH);
    z.set(Zone::FIELD_HEIGHT);
    area.zones.push(z);
    area.set(Area::FIELD_ZONES);
    Simulation::new(area, 1).unwrap()
}

fn replay_dash(
    name: &str,
    second: bool,
    origin: [f64; 2],
    target: [f64; 2],
    expected_steps: &[(f64, f64, Option<f32>)],
    expected_end_unlock: bool,
) {
    let heading = (target[1] - origin[1]).atan2(target[0] - origin[0]);
    let candidate = SlashCandidate {
        id: 1,
        position: target,
        radius: 18.0,
        is_enemy: true,
        eligible: true,
    };
    let chosen = select_target(origin, heading, second, heading, false, &[candidate])
        .expect("captured target should be selected");
    let mut state = SlashState::start_dash(second, heading, Some(chosen));
    let mut pos = origin;
    let initial_break = if second {
        SLASH_BREAK_TWO_MS
    } else {
        SLASH_BREAK_ONE_MS
    };
    assert_eq!(state.slash_break_ms, initial_break, "{name} initial break");
    for (i, &(ex, ey, expected_sb)) in expected_steps.iter().enumerate() {
        let step = state.step();
        pos[0] += step.delta[0];
        pos[1] += step.delta[1];
        let err = (pos[0] - ex).hypot(pos[1] - ey);
        assert!(
            err < 0.01,
            "{name} step {i}: pos={pos:?} expected=({ex},{ey}) err={err}"
        );
        if let Some(sb) = expected_sb {
            assert!(
                (state.slash_break_ms - sb).abs() < 0.02,
                "{name} step {i}: sb={} expected={sb}",
                state.slash_break_ms
            );
        }
    }
    if expected_end_unlock {
        let last = state.step();
        assert!(
            last.movement_unlocked,
            "{name} should unlock movement on final step"
        );
        assert_eq!(state.steps_left, 0, "{name} should finish dash steps");
    }
}

#[test]
fn captured_slash_dashes_match_positions_and_break_timing() {
    // S1D1: ep=65 obs=216..224 target=E592 (lv2)
    replay_dash(
        "S1D1",
        false,
        [5035.63720703125, 5511.2666015625],
        [4968.662109375, 5457.9970703125],
        &[
            (5010.5928, 5491.3472, Some(300.0)),
            (4985.5483, 5471.4277, Some(300.0)),
            (4960.5044, 5451.5083, Some(300.0)),
            (4935.46, 5431.5889, Some(300.0)),
            (4910.4155, 5411.6694, Some(300.0)),
            (4885.3716, 5391.75, Some(283.3333)),
            (4860.3271, 5371.8306, Some(266.6667)),
            (4860.3271, 5371.8306, Some(250.0)),
        ],
        false,
    );
    // S1D2: ep=65 obs=242..256 target=E100 (lv2)
    replay_dash(
        "S1D2",
        true,
        [4860.3271484375, 5371.83056640625],
        [4861.169921875, 5019.7900390625],
        &[
            (4860.4038, 5339.8311, Some(700.0)),
            (4860.4805, 5307.8311, Some(700.0)),
            (4860.5566, 5275.8311, Some(700.0)),
            (4860.6333, 5243.8311, Some(700.0)),
            (4860.71, 5211.8311, Some(700.0)),
            (4860.7866, 5179.8315, Some(700.0)),
            (4860.8633, 5147.8315, Some(700.0)),
            (4860.9399, 5115.8315, Some(700.0)),
            (4861.0166, 5083.8315, Some(700.0)),
            (4861.0933, 5051.8315, Some(700.0)),
            (4861.1694, 5019.832, Some(700.0)),
            (4861.2461, 4987.832, Some(700.0)),
            (4861.3228, 4955.832, Some(700.0)),
            (4861.3994, 4923.832, Some(683.3333)),
        ],
        true,
    );
    // S2D1: ep=69 obs=1071..1080 target=E117 (lv2)
    replay_dash(
        "S2D1",
        false,
        [5092.98828125, 5570.26513671875],
        [5011.712890625, 5475.00634765625],
        &[
            (5072.2183, 5545.9219, Some(300.0)),
            (5051.4482, 5521.5781, Some(300.0)),
            (5030.6782, 5497.2349, Some(300.0)),
            (5009.9082, 5472.8911, Some(300.0)),
            (4989.1382, 5448.5474, Some(300.0)),
            (4968.3687, 5424.2041, Some(300.0)),
            (4947.5986, 5399.8604, Some(283.3333)),
            (4926.8286, 5375.5166, Some(266.6667)),
            (4926.8286, 5375.5166, Some(250.0)),
        ],
        false,
    );
    // S2D2: ep=69 obs=1098..1104 target=E734 (lv2)
    replay_dash(
        "S2D2",
        true,
        [4926.82861328125, 5375.5166015625],
        [4921.88671875, 5293.67724609375],
        &[
            (4924.8999, 5343.5752, Some(700.0)),
            (4922.9712, 5311.6333, Some(700.0)),
            (4921.042, 5279.6914, Some(700.0)),
            (4919.1133, 5247.7495, Some(700.0)),
            (4917.1846, 5215.8076, Some(700.0)),
            (4915.2559, 5183.8657, Some(683.3333)),
        ],
        true,
    );
    // S3D1: ep=69 obs=2042..2051 target=E117 (lv3)
    replay_dash(
        "S3D1",
        false,
        [5056.72705078125, 5229.5322265625],
        [4928.29296875, 5374.4619140625],
        &[
            (5035.5039, 5253.4814, Some(300.0)),
            (5014.2803, 5277.4307, Some(300.0)),
            (4993.0571, 5301.3799, Some(300.0)),
            (4971.8335, 5325.3291, Some(300.0)),
            (4950.6104, 5349.2783, Some(300.0)),
            (4929.3867, 5373.2275, Some(300.0)),
            (4908.1636, 5397.1768, Some(300.0)),
            (4886.9399, 5421.126, Some(300.0)),
            (4865.7163, 5445.0752, Some(283.3333)),
        ],
        false,
    );
    // S3D2: ep=69 obs=2071..2083 target=E143 (lv3)
    replay_dash(
        "S3D2",
        true,
        [4847.0, 5469.0244140625],
        [5122.4775390625, 5568.06787109375],
        &[
            (4877.1128, 5479.8511, Some(700.0)),
            (4907.2256, 5490.6777, Some(700.0)),
            (4937.3389, 5501.5044, Some(700.0)),
            (4967.4517, 5512.3311, Some(700.0)),
            (4997.5645, 5523.1572, Some(700.0)),
            (5027.6772, 5533.9839, Some(700.0)),
            (5057.79, 5544.8105, Some(700.0)),
            (5087.9028, 5555.6372, Some(700.0)),
            (5118.0161, 5566.4639, Some(700.0)),
            (5148.1289, 5577.29, Some(700.0)),
            (5178.2417, 5588.1167, Some(700.0)),
            (5208.3545, 5598.9434, Some(683.3333)),
        ],
        true,
    );
}

#[test]
fn slash_break_one_and_two_transition_on_captured_ticks() {
    let mut d1 = SlashState::start_dash(
        false,
        0.0,
        Some(SlashTarget {
            id: 1,
            is_enemy: true,
            direction: [1.0, 0.0],
            angle: 0.0,
            distance: 85.576,
        }),
    );
    // 7 dash steps + 16 ticks down to 0 + 1 tick to -16.67 + 1 tick to start_second.
    let mut start_second_tick = None;
    for t in 1..=30 {
        if d1.step().start_second {
            start_second_tick = Some(t);
            break;
        }
    }
    assert_eq!(start_second_tick, Some(25));

    let mut d2 = SlashState::start_dash(
        true,
        0.0,
        Some(SlashTarget {
            id: 2,
            is_enemy: true,
            direction: [1.0, 0.0],
            angle: 0.0,
            distance: 352.042,
        }),
    );
    let mut finished_tick = None;
    for t in 1..=70 {
        if d2.step().finished {
            finished_tick = Some(t);
            break;
        }
    }
    // 15 dash steps (break already at 666.67) + 40 ticks to 0 + 1 tick to -16.67 + 1 tick finish.
    assert_eq!(finished_tick, Some(57));
}

fn key_cmd(seq: u32, key_type: i32, down: bool) -> ClientPayload {
    let mut cmd = ClientPayload::default();
    cmd.sequence = seq as i32;
    cmd.set(ClientPayload::FIELD_SEQUENCE);
    let mut k = Key::default();
    k.key_type = key_type;
    k.key_event = if down {
        key_event::KEY_DOWN
    } else {
        key_event::KEY_UP
    };
    k.set(Key::FIELD_KEY_TYPE);
    k.set(Key::FIELD_KEY_EVENT);
    cmd.keys.push(k);
    cmd.set(ClientPayload::FIELD_KEYS);
    cmd
}

#[test]
fn leono_parry_triggers_effect_harmless_and_delayed_refund() {
    assert!(
        definitions::SUPPORTED_HEROES
            .iter()
            .any(|&(id, _)| id == hero_type::LEONO)
    );
    let mut sim = test_sim();
    let player = sim
        .spawn_player(hero_type::LEONO, "Leono", [300.0, 300.0])
        .unwrap();
    sim.set_ability_level(player, 0, 1).unwrap();
    sim.set_ability_level(player, 1, 2).unwrap();
    assert_eq!(
        sim.player(player)
            .unwrap()
            .ability_one
            .as_ref()
            .unwrap()
            .total_cooldown,
        4.5
    );
    assert_eq!(
        sim.player(player)
            .unwrap()
            .ability_two
            .as_ref()
            .unwrap()
            .total_cooldown,
        14.0
    );

    let b = Bounds {
        left: 0.0,
        top: 0.0,
        right: 1000.0,
        bottom: 600.0,
    };
    let hit_enemy = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [325.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();
    let splash_enemy = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [360.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();
    let far_enemy = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [500.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();

    // Put Slash on cooldown so we can verify the -2 s reduction on both slots.
    sim.players
        .get_mut(&player)
        .unwrap()
        .state
        .ability_two
        .as_mut()
        .unwrap()
        .cooldown = 5.0;
    sim.players.get_mut(&player).unwrap().state.energy = 20.0;

    sim.apply_input(player, &key_cmd(1, key_type::ABILITY_ONE_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    let p = sim.player(player).unwrap();
    assert!(p.death_timer < 0.0, "Parry must prevent death on contact");
    assert!(p.parried, "parried must be true on trigger tick");
    assert!(
        !p.parry_activated,
        "parry_activated must clear on trigger tick"
    );
    assert!(
        p.effects
            .iter()
            .any(|ef: &Effect| ef.effect_type == effect_type::PARRY_EFFECT
                && (ef.radius - 80.0).abs() < 1e-3),
        "PARRY_EFFECT radius 80 must be present on trigger tick"
    );
    let e_after_trigger = p.energy;
    let a1_after_trigger = p.ability_one.as_ref().unwrap().cooldown;
    let a2_after_trigger = p.ability_two.as_ref().unwrap().cooldown;

    // Next tick: parried resets, PARRY_EFFECT removed, +4 energy & -2s CD on both abilities.
    sim.apply_input(player, &key_cmd(2, key_type::ABILITY_ONE_KEY, false))
        .unwrap();
    sim.advance().unwrap();
    let p2 = sim.player(player).unwrap();
    assert!(!p2.parried);
    assert!(
        p2.effects
            .iter()
            .all(|ef| ef.effect_type != effect_type::PARRY_EFFECT)
    );
    assert!(
        (p2.energy - (e_after_trigger + 4.0 + p2.energy_regen / 60.0)).abs() < 0.02,
        "expected +4 energy refund, got {} vs {}",
        p2.energy,
        e_after_trigger + 4.0 + p2.energy_regen / 60.0
    );
    assert!((p2.ability_one.as_ref().unwrap().cooldown - (a1_after_trigger - 2.0)).abs() < 0.05);
    assert!((p2.ability_two.as_ref().unwrap().cooldown - (a2_after_trigger - 2.0)).abs() < 0.05);

    let snap = sim.snapshot(player);
    let find = |id| snap.entities.iter().find(|e| e.id == id).unwrap();
    assert!(find(hit_enemy).is_harmless);
    assert!(find(splash_enemy).is_harmless);
    assert!(!find(far_enemy).is_harmless);
}

#[test]
fn leono_slash_invuln_skips_harmless_and_hits_two_targets() {
    let mut sim = test_sim();
    let player = sim
        .spawn_player(hero_type::LEONO, "Leono", [100.0, 300.0])
        .unwrap();
    sim.set_ability_level(player, 1, 2).unwrap();
    let b = Bounds {
        left: 0.0,
        top: 0.0,
        right: 1000.0,
        bottom: 600.0,
    };
    let e1 = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [200.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();
    let e2 = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [450.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();
    sim.players.get_mut(&player).unwrap().state.energy = 30.0;
    sim.apply_input(player, &key_cmd(1, key_type::RIGHT_KEY, true))
        .unwrap();
    sim.apply_input(player, &key_cmd(2, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    sim.apply_input(player, &key_cmd(3, key_type::ABILITY_TWO_KEY, false))
        .unwrap();

    let p0 = sim.player(player).unwrap();
    assert!(p0.is_invulnerable);
    assert_eq!(
        p0.ability_two.as_ref().unwrap().ability_type,
        ability_type::SLASH
    );
    assert!((p0.slash_break - 300.0).abs() < 1e-3);
    assert!((p0.energy - (10.0 + p0.energy_regen / 60.0)).abs() < 0.05);

    for _ in 0..80 {
        sim.advance().unwrap();
    }
    let snap = sim.snapshot(player);
    let find = |id| snap.entities.iter().find(|e| e.id == id).unwrap();
    assert!(find(e1).is_harmless, "first target should become harmless");
    assert!(
        find(e2).is_harmless,
        "second target should become harmless (skipping harmless e1)"
    );
    assert!(sim.player(player).unwrap().death_timer < 0.0);
    assert!(
        !sim.player(player).unwrap().is_invulnerable,
        "invuln should end after recovery"
    );
}

#[test]
fn leono_slash_space_targets_only_downed_allies() {
    let mut sim = test_sim();
    let leono = sim
        .spawn_player(hero_type::LEONO, "Leono", [100.0, 300.0])
        .unwrap();
    let ally = sim
        .spawn_player(hero_type::MAGMAX, "Ally", [300.0, 300.0])
        .unwrap();
    sim.players.get_mut(&ally).unwrap().state.death_timer = 10.0;
    sim.set_ability_level(leono, 1, 1).unwrap();
    sim.players.get_mut(&leono).unwrap().state.energy = 30.0;
    let b = Bounds {
        left: 0.0,
        top: 0.0,
        right: 1000.0,
        bottom: 600.0,
    };
    // Closer than the downed ally and inside the enemy targeting cone, but off the
    // dash line so only targeting (not pass-through contact) could make it harmless.
    let closer_enemy = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [180.0, 360.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();

    sim.apply_input(leono, &key_cmd(1, key_type::RIGHT_KEY, true))
        .unwrap();
    sim.apply_input(leono, &key_cmd(2, key_type::ACTION_KEY, true))
        .unwrap();
    sim.apply_input(leono, &key_cmd(3, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    for _ in 0..10 {
        sim.advance().unwrap();
    }
    assert!(
        sim.player(ally).unwrap().death_timer < 0.0,
        "downed ally should be revived"
    );
    let snap = sim.snapshot(leono);
    let enemy = snap.entities.iter().find(|e| e.id == closer_enemy).unwrap();
    assert!(
        !enemy.is_harmless,
        "Space ally-only mode should not target enemies"
    );
}

#[test]
fn leono_slash_no_target_dashes_short_distance_and_locks_parry_only_while_frozen() {
    let mut sim = test_sim();
    let leono = sim
        .spawn_player(hero_type::LEONO, "Leono", [200.0, 300.0])
        .unwrap();
    sim.set_ability_level(leono, 0, 1).unwrap();
    sim.set_ability_level(leono, 1, 1).unwrap();
    sim.players.get_mut(&leono).unwrap().state.energy = 30.0;

    sim.apply_input(leono, &key_cmd(1, key_type::RIGHT_KEY, true))
        .unwrap();
    sim.apply_input(leono, &key_cmd(2, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    sim.apply_input(leono, &key_cmd(3, key_type::ABILITY_TWO_KEY, false))
        .unwrap();
    sim.apply_input(leono, &key_cmd(4, key_type::RIGHT_KEY, false))
        .unwrap();

    // First dash has no target: sqrt(2000) + 112 -> ceil(156.72 / 32) = 5 steps = 160 units.
    for _ in 0..5 {
        sim.advance().unwrap();
    }
    let p = sim.player(leono).unwrap();
    let d1 = p.x - 200.0;
    assert!(
        (d1 - 160.0).abs() < 10.0,
        "no-target first dash must be ~160 units (got {d1})"
    );
    assert!(
        p.ability_one.as_ref().unwrap().disabled,
        "Parry should be disabled while Slash freezes movement"
    );

    // Wait through break + second dash (another 5 steps = 160 units).
    for _ in 0..25 {
        sim.advance().unwrap();
    }
    let p2 = sim.player(leono).unwrap();
    let total = p2.x - 200.0;
    assert!(
        (total - 320.0).abs() < 20.0,
        "two no-target dashes must total ~320 units, not across the region (got {total})"
    );
    assert!(
        !p2.ability_one.as_ref().unwrap().disabled,
        "Parry should re-enable once Slash unlocks movement"
    );
}

#[test]
fn leono_slash_disables_non_targeted_enemy_on_contact() {
    let mut sim = test_sim();
    let leono = sim
        .spawn_player(hero_type::LEONO, "Leono", [100.0, 300.0])
        .unwrap();
    sim.set_ability_level(leono, 1, 1).unwrap();
    sim.players.get_mut(&leono).unwrap().state.energy = 30.0;
    let b = Bounds {
        left: 0.0,
        top: 0.0,
        right: 1000.0,
        bottom: 600.0,
    };
    let bystander = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [180.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();
    let target = sim
        .spawn_enemy(
            entity_type::NORMAL_ENEMY,
            [320.0, 300.0],
            [0.0, 0.0],
            18.0,
            b,
        )
        .unwrap();

    sim.apply_input(leono, &key_cmd(1, key_type::RIGHT_KEY, true))
        .unwrap();
    sim.apply_input(leono, &key_cmd(2, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    for _ in 0..20 {
        sim.advance().unwrap();
    }
    let snap = sim.snapshot(leono);
    let find = |id| snap.entities.iter().find(|e| e.id == id).unwrap();
    assert!(
        find(bystander).is_harmless,
        "bystander enemy hit during Slash must become harmless"
    );
    assert!(
        find(target).is_harmless,
        "targeted enemy must become harmless"
    );
    assert!(sim.player(leono).unwrap().death_timer < 0.0);
}

#[test]
fn capture_20261227_223838_slash_and_no_target_replay() {
    // Verified against capture-20261227-223838-828.jsonl (Peculiar Pyramid: Tunnel 1, 60 Hz).
    // N2D2 (obs=1514..1519): NO target in cone/range -> sqrt(2000) fallback = 5 steps.
    let h_ang = 0.191_83_f64.atan2(-0.981_43);
    let mut no_target = SlashState::start_dash(true, h_ang, None);
    let mut pos = [4390.536_f64, 4335.0];
    for i in 0..5 {
        let step = no_target.step();
        pos[0] += step.delta[0];
        pos[1] += step.delta[1];
        if i == 0 {
            assert!((pos[0] - 4359.130).abs() < 0.02);
            assert!((pos[1] - 4341.139).abs() < 0.02);
        }
        if i == 3 {
            // Live capture obs=1518: sb=683.33, Parry re-enables on this tick.
            assert!((no_target.slash_break_ms - 683.3333).abs() < 0.02);
            assert_eq!(no_target.steps_left, 1);
        }
        if i == 4 {
            assert!(step.movement_unlocked);
            assert!((no_target.slash_break_ms - 666.6667).abs() < 0.02);
        }
    }

    // N1D2 (obs=427..448, excluding non-tick obs=431), N3D2 (obs=2396..2412), N4D2 (obs=3277..3283).
    for (name, dist, expected_steps) in [
        ("N1D2", 497.03, 20),
        ("N3D2", 398.76, 16),
        ("N4D2", 61.01, 6),
    ] {
        let mut s = SlashState::start_dash(
            true,
            0.0,
            Some(SlashTarget {
                id: 1,
                is_enemy: true,
                direction: [1.0, 0.0],
                angle: 0.0,
                distance: dist,
            }),
        );
        assert_eq!(s.steps_left, expected_steps, "{name} step count");
        for _ in 0..expected_steps - 1 {
            let st = s.step();
            assert!(!st.movement_unlocked, "{name} unlocked too early");
        }
        assert!(
            (s.slash_break_ms - 683.3333).abs() < 0.02,
            "{name} sb@last-1"
        );
        assert!(
            s.step().movement_unlocked,
            "{name} should unlock on last step"
        );
    }
}

#[test]
fn leono_parry_reenables_one_tick_before_slash_movement_unlocks() {
    let mut sim = test_sim();
    let leono = sim
        .spawn_player(hero_type::LEONO, "Leono", [200.0, 300.0])
        .unwrap();
    sim.set_ability_level(leono, 0, 1).unwrap();
    sim.set_ability_level(leono, 1, 1).unwrap();
    sim.players.get_mut(&leono).unwrap().state.energy = 30.0;

    sim.apply_input(leono, &key_cmd(1, key_type::RIGHT_KEY, true))
        .unwrap();
    sim.apply_input(leono, &key_cmd(2, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    sim.apply_input(leono, &key_cmd(3, key_type::ABILITY_TWO_KEY, false))
        .unwrap();

    let mut saw_parry_unlock_before_speed = false;
    for _ in 0..40 {
        sim.advance().unwrap();
        let p = sim.player(leono).unwrap();
        if (p.slash_break - 683.3333).abs() < 0.1 {
            assert!(
                !p.ability_one.as_ref().unwrap().disabled,
                "Parry must unlock at sb=683.33"
            );
            assert_eq!(p.total_speed, 0.0, "movement still locked at sb=683.33");
            saw_parry_unlock_before_speed = true;
            break;
        }
    }
    assert!(saw_parry_unlock_before_speed);
}

#[test]
fn capture_20261227_224310_target_near_and_zero_heading() {
    // Verified 45/45 across captures 220405 (18/18), 223838 (19/19), and 224310 (8/8).
    // capture-224310 S1D1 E232: o=61 false (464.03 > 324), o=62 true (314.57 <= 324).
    assert!(!target_near([0.0, 0.0], [130.15, 14.27], 18.0));
    assert!(target_near([0.0, 0.0], [98.31, 10.86], 18.0));
    // capture-224310 S3D1 E572 o=1953: true on cast tick at distance 149.77 (303.34 <= 324).
    assert!(target_near([0.0, 0.0], [149.76, 1.96], 18.0));

    // capture-224310 S2D1 & S2D2: zero input heading uses angle 0.0 (due east), not last facing.
    let mut sim = test_sim();
    let leono = sim
        .spawn_player(hero_type::LEONO, "Leono", [200.0, 300.0])
        .unwrap();
    sim.set_ability_level(leono, 1, 4).unwrap();
    sim.players.get_mut(&leono).unwrap().state.energy = 30.0;
    // Walk left first so `facing` is PI, then stop so `heading` is [0, 0].
    sim.apply_input(leono, &key_cmd(1, key_type::LEFT_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    sim.apply_input(leono, &key_cmd(2, key_type::LEFT_KEY, false))
        .unwrap();
    sim.apply_input(leono, &key_cmd(3, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    let start_x = sim.player(leono).unwrap().x;
    sim.advance().unwrap();
    sim.advance().unwrap();
    assert!(
        sim.player(leono).unwrap().x > start_x + 25.0,
        "zero heading Slash must dash due east (atan2(0,0)=0), not last facing"
    );
}

#[test]
fn capture_20261227_224651_lv5_cooldown_and_pre_move_target_near() {
    // Verified against capture-20261227-224651-569.jsonl (Peculiar Pyramid: Tunnel 1, 60 Hz).
    // Lv5 Slash total_cooldown = 8.0s (7.9833s on cast tick) and -20.0 energy cost.
    let mut sim = test_sim();
    let leono = sim
        .spawn_player(hero_type::LEONO, "Leono", [200.0, 300.0])
        .unwrap();
    sim.set_ability_level(leono, 1, 5).unwrap();
    let a2 = sim.player(leono).unwrap().ability_two.as_ref().unwrap();
    assert_eq!(a2.total_cooldown, 8.0);
    sim.players.get_mut(&leono).unwrap().state.energy = 20.10;
    sim.apply_input(leono, &key_cmd(1, key_type::RIGHT_KEY, true))
        .unwrap();
    sim.apply_input(leono, &key_cmd(2, key_type::ABILITY_TWO_KEY, true))
        .unwrap();
    sim.advance().unwrap();
    let p = sim.player(leono).unwrap();
    assert!((p.ability_two.as_ref().unwrap().cooldown - 8.0).abs() < 0.02);
    assert!((p.energy - (0.10 + p.energy_regen / 60.0)).abs() < 0.02);

    // S2D1 E805 o=984 boundary proves player moves -> target_near(me_curr, en_prev) -> enemy moves:
    // Using en_prev ([3371.53, 4692.79]) vs me_curr ([3266.28, 4703.45]) gives 324.14 > 324.0 (false),
    // whereas en_curr ([3371.66, 4693.00]) would have given 319.91 <= 324.0 (true).
    assert!(!target_near([3266.28, 4703.45], [3371.53, 4692.79], 18.0));
    assert!(target_near([3266.28, 4703.45], [3371.66, 4693.00], 18.0));
}
