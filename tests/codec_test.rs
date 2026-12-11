//! Differential vectors from the clean C++ codec tests and the browser serializer.
//! Sources: evades-cpp-main @ 7da411b, tests/fixtures/*.bin, testBrowserReferenceFixtures.
use evades_rust::proto::*;
use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;

const FRAME: &[u8] = include_bytes!("fixtures/frame_v4.bin");
const MAP: &[u8] = include_bytes!("fixtures/map_v1.bin");
const CONNECTION: &[u8] = include_bytes!("fixtures/connection.bin");
const CLIENT: &[u8] = include_bytes!("fixtures/client_payload.bin");

#[test]
fn browser_frame_v4_fixture_matches_cpp_reference() {
    let f = decode_frame(FRAME).unwrap();
    assert!(f.complete && f.complete_global && !f.reset);
    assert!(f.spectating && f.has_server_time);
    assert_eq!(f.server_time, 0xfedcba98);
    assert_eq!((f.sequence, f.self_id, f.pong), (123, 0x123456, 42));
    assert!(f.has_self_id && f.has_pong && f.has_tick_rate);
    assert!(f.has_area && f.has_settings && f.has_chat && f.has_quest_data);
    assert_eq!(f.area.name, "fixture");
    assert!(f.settings.updated);
    assert_eq!((f.entities.len(), f.global_entities.len()), (1, 1));
    let e = &f.entities[0];
    assert_eq!((e.id, e.entity_type), (0x123456, entity_type::PLAYER));
    assert_eq!(e.name, "reference");
    assert!(e.has(Entity::FIELD_IS_ENLARGING) && e.is_enlarging);
    assert_eq!(e.distance_travelled, 12.5);
    assert_eq!(e.velocity_y, -4.0);
    let a = e.ability_one.as_ref().unwrap();
    assert_eq!(
        (a.ability_type, a.level, a.cooldown),
        (ability_type::WARP, 3, 2.5)
    );
    assert_eq!(e.effects.len(), 1);
    assert_eq!(
        (f.global_entities[0].id, f.global_entities[0].name.as_str()),
        (9, "global")
    );
    assert_eq!(f.packed.len(), 4);
    assert_eq!(f.packed[0].id, 0x123456);
    assert!(f.packed[0].has_x && !f.packed[0].has_y && !f.packed[0].has_radius);
    assert!(!f.packed[1].has_x && f.packed[1].has_y && !f.packed[1].has_radius);
    assert!(f.packed[2].has_x && f.packed[2].has_y && !f.packed[2].has_radius);
    assert!(f.packed[3].has_x && f.packed[3].has_y && f.packed[3].has_radius);
    assert_eq!(
        (f.packed[0].x, f.packed[1].y, f.packed[2].x),
        (11.0, 22.0, 33.0)
    );
    assert_eq!(
        (f.packed[3].x, f.packed[3].y, f.packed[3].radius),
        (55.0, 66.0, 17.0)
    );
    assert!(f.has_map && f.map_complete);
    assert_eq!((f.map.zones.len(), f.map_areas.len()), (2, 1));
    let z = &f.map.zones[0];
    assert_eq!(
        (z.x, z.y, z.translate_x, z.translate_y),
        (-100, -50, -25, 50)
    );
    assert_eq!(
        (z.friction, z.minimum_speed, z.maximum_speed),
        (0.75, 20.0, 300.0)
    );
    assert_eq!(f.map.zones[1].background_color, 0xabcdef);
    assert_eq!(
        (
            f.map_areas[0].width,
            f.map_areas[0].zones.len(),
            f.map_areas[0].lighting
        ),
        (500, 2, 0.6)
    );
    assert_eq!(f.map, decode_binary_map(MAP).unwrap().map);
}

#[test]
fn browser_connection_and_client_payload_byte_parity() {
    let cp = decode_connection_payload(CONNECTION).unwrap();
    assert_eq!(
        (cp.username.as_str(), cp.error.as_str()),
        ("fixture", "Rate limited.")
    );
    assert_eq!(cp.to_bytes().unwrap(), CONNECTION);
    let mut client = ClientPayload::default();
    client.sequence = 99;
    client.set(ClientPayload::FIELD_SEQUENCE);
    let mut mouse = MouseDown::default();
    mouse.updated = true;
    mouse.set(MouseDown::FIELD_UPDATED);
    mouse.x = -123;
    mouse.set(MouseDown::FIELD_X);
    mouse.y = 45;
    mouse.set(MouseDown::FIELD_Y);
    client.mouse_down = Some(Box::new(mouse));
    client.set(ClientPayload::FIELD_MOUSE_DOWN);
    for (key_type, key_event) in [
        (key_type::W_KEY, key_event::KEY_DOWN),
        (key_type::ABILITY_ONE_KEY, key_event::KEY_UP),
    ] {
        let mut key = Key::default();
        key.key_type = key_type;
        key.set(Key::FIELD_KEY_TYPE);
        key.key_event = key_event;
        key.set(Key::FIELD_KEY_EVENT);
        client.keys.push(key);
    }
    client.set(ClientPayload::FIELD_KEYS);
    client.ping = 17;
    client.set(ClientPayload::FIELD_PING);
    assert_eq!(encode_client_payload(&client).unwrap(), CLIENT);
    assert_eq!(ClientPayload::from_bytes(CLIENT).unwrap(), client);
}

#[test]
fn browser_map_multiblock_and_optional_environment_columns() {
    let multi = decode_binary_map(include_bytes!("fixtures/map_multiblock.bin")).unwrap();
    assert_eq!(
        (
            multi.map.zones.len(),
            multi.areas.len(),
            multi.areas[1].index
        ),
        (4, 2, 1)
    );
    assert_eq!(multi.areas[1].number, 2);
    let short = decode_binary_map(include_bytes!("fixtures/map_no_environment.bin")).unwrap();
    assert_eq!(short.areas.len(), 1);
    assert_eq!(
        (
            short.areas[0].lighting,
            short.areas[0].snow,
            short.areas[0].sakura_leaves
        ),
        (1.0, 0.0, 0.0)
    );
    for f in [
        Area::FIELD_LIGHTING,
        Area::FIELD_SNOW,
        Area::FIELD_SAKURA_LEAVES,
    ] {
        assert!(short.areas[0].has(f));
    }
    for f in [
        Map::FIELD_X,
        Map::FIELD_Y,
        Map::FIELD_WIDTH,
        Map::FIELD_HEIGHT,
        Map::FIELD_ZONES,
    ] {
        assert!(short.map.has(f));
    }
}

#[test]
fn wire_primitives_little_endian_bounds_and_noncanonical_bools() {
    let mut w = Writer::new();
    w.write_u8(0x7f).unwrap();
    w.write_u16(0xbeef).unwrap();
    w.write_u32(0xdeadbeef).unwrap();
    w.write_i32(-123456).unwrap();
    w.write_f32(3.5).unwrap();
    w.write_bool(true).unwrap();
    w.write_string("hello λ").unwrap();
    assert_eq!(&w.bytes()[..7], &[0x7f, 0xef, 0xbe, 0xef, 0xbe, 0xad, 0xde]);
    let mut r = Reader::new(w.bytes());
    assert_eq!(r.read_u8().unwrap(), 0x7f);
    assert_eq!(r.read_u16().unwrap(), 0xbeef);
    assert_eq!(r.read_u32().unwrap(), 0xdeadbeef);
    assert_eq!(r.read_i32().unwrap(), -123456);
    assert_eq!(r.read_f32().unwrap(), 3.5);
    assert!(r.read_bool().unwrap());
    assert_eq!(r.read_string().unwrap(), "hello λ");
    r.finish().unwrap();
    assert!(r.read_u8().is_err());
    assert_eq!(r.remaining(), 0);
    assert!(Reader::new(&[255]).read_bool().unwrap());
    assert!(Reader::new(&u32::MAX.to_le_bytes()).read_bytes().is_err());
    assert!(
        Reader::new(&[1, 0, 0, 0, 255])
            .read_string()
            .unwrap_err()
            .to_string()
            .contains("UTF-8")
    );
    let mut r = Reader::new(&[1, 2]);
    assert!(r.take(usize::MAX).is_err());
    assert_eq!(r.offset(), 0);
}

#[test]
fn delta_merge_preserves_unspecified_fields_and_merges_optional_messages() {
    let mut entity = Entity::default();
    entity.name = "kept".into();
    entity.set(Entity::FIELD_NAME);
    entity.x = 100.0;
    entity.set(Entity::FIELD_X);
    let mut ability = Ability::default();
    ability.level = 3;
    ability.set(Ability::FIELD_LEVEL);
    ability.cooldown = 9.0;
    ability.set(Ability::FIELD_COOLDOWN);
    entity.ability_one = Some(Box::new(ability));
    entity.set(Entity::FIELD_ABILITY_ONE);
    entity.effects.push(Effect::default());
    entity.set(Entity::FIELD_EFFECTS);
    let mut delta = Entity::default();
    delta.x = 0.0;
    delta.set(Entity::FIELD_X);
    let mut ability = Ability::default();
    ability.cooldown = 0.0;
    ability.set(Ability::FIELD_COOLDOWN);
    delta.ability_one = Some(Box::new(ability));
    delta.set(Entity::FIELD_ABILITY_ONE);
    delta.set(Entity::FIELD_EFFECTS); // Present empty repeated field replaces, not appends.
    entity.merge(Entity::from_bytes(&delta.to_bytes().unwrap()).unwrap());
    assert_eq!(entity.name, "kept");
    assert_eq!(entity.x, 0.0);
    assert_eq!(entity.ability_one.as_ref().unwrap().level, 3);
    assert_eq!(entity.ability_one.as_ref().unwrap().cooldown, 0.0);
    assert!(entity.effects.is_empty() && entity.has(Entity::FIELD_EFFECTS));
    assert!(!entity.has(usize::MAX));
    entity.set(usize::MAX);
    assert!(!entity.has(usize::MAX));
    assert!(!entity.has(0));
    entity.set(0);
    assert!(!entity.has(0));
}

#[test]
fn unknown_enum_values_and_duplicate_fields_are_preserved() {
    let mut w = Writer::new();
    w.write_u16(3).unwrap();
    w.write_u16(Key::FIELD_KEY_TYPE as u16).unwrap();
    w.write_i32(0x12345678).unwrap();
    w.write_u16(Key::FIELD_KEY_EVENT as u16).unwrap();
    w.write_i32(-500).unwrap();
    w.write_u16(Key::FIELD_KEY_TYPE as u16).unwrap();
    w.write_i32(-300).unwrap();
    let key = Key::from_bytes(w.bytes()).unwrap();
    assert_eq!((key.key_type, key.key_event), (-300, -500));
    assert_eq!(Key::from_bytes(&key.to_bytes().unwrap()).unwrap(), key);
    let mut reader = Reader::new(&[0, 0, 99]);
    Key::decode(&mut reader).unwrap();
    assert_eq!(reader.remaining(), 1);
    assert!(Key::from_bytes(&[0, 0, 99]).is_err());
    assert!(
        Key::from_bytes(&[1, 0, 99, 0])
            .unwrap_err()
            .to_string()
            .contains("unknown Key field 99")
    );
    assert!(Entity::from_bytes(&[4, 0, 1, 0, 7, 0, 0, 0]).is_err());
    let mut bad = ClientPayload::default();
    bad.set(ClientPayload::FIELD_MOUSE_DOWN);
    assert!(
        bad.to_bytes()
            .unwrap_err()
            .to_string()
            .contains("has no message")
    );
    assert_eq!(settings::display_energy_bars::YOURS, 1);
}

#[test]
fn all_truncated_frames_connections_and_clients_are_rejected() {
    for n in 0..FRAME.len() {
        assert!(decode_frame(&FRAME[..n]).is_err(), "frame prefix {n}");
    }
    for n in 0..CONNECTION.len() {
        assert!(
            decode_connection_payload(&CONNECTION[..n]).is_err(),
            "connection prefix {n}"
        );
    }
    for n in 0..CLIENT.len() {
        assert!(
            ClientPayload::from_bytes(&CLIENT[..n]).is_err(),
            "client prefix {n}"
        );
    }
    let mut bad = FRAME.to_vec();
    bad[0] = 1;
    assert!(
        decode_frame(&bad)
            .unwrap_err()
            .to_string()
            .contains("version")
    );
    let mut bad = FRAME.to_vec();
    bad.push(0);
    assert!(decode_frame(&bad).is_err());
    let mut bad = CONNECTION.to_vec();
    bad.push(0);
    assert!(decode_connection_payload(&bad).is_err());
}

fn empty_frame(fa: u8, fb: u8, fc: u8) -> Writer {
    let mut w = Writer::new();
    w.write_raw(&[4, fa, fb, fc]).unwrap();
    w.write_u32(0).unwrap();
    w
}
fn lists(w: &mut Writer) {
    for _ in 0..3 {
        w.write_u32(0).unwrap();
    }
}

#[test]
fn frame_rejects_bad_counts_strides_and_nested_trailing_bytes() {
    let mut w = empty_frame(0, 0x40, 0);
    w.write_bytes(&[0]).unwrap();
    lists(&mut w);
    assert!(
        decode_frame(w.bytes())
            .unwrap_err()
            .to_string()
            .contains("stride")
    );
    let mut w = empty_frame(0, 0, 0);
    w.write_u32(u32::MAX).unwrap();
    lists(&mut w);
    assert!(
        decode_frame(w.bytes())
            .unwrap_err()
            .to_string()
            .contains("count")
    );
    let mut w = empty_frame(0x40, 0, 0);
    w.write_bytes(&[0, 0, 99]).unwrap();
    lists(&mut w);
    assert!(
        decode_frame(w.bytes())
            .unwrap_err()
            .to_string()
            .contains("area: unexpected trailing")
    );
    let mut w = empty_frame(0, 0, 0xfc);
    lists(&mut w);
    // C++ ignores reserved flag bits; they do not imply extra positional sections.
    assert!(!decode_frame(w.bytes()).unwrap().spectating);
    let mut w = empty_frame(0, 4, 0);
    w.write_bytes(&[0, 0]).unwrap();
    lists(&mut w);
    assert!(decode_frame(w.bytes()).is_ok()); // discarded mod tools response still decoded
}

fn emap(raw: &[u8]) -> Vec<u8> {
    let mut compressor = ZlibEncoder::new(Vec::new(), Compression::default());
    compressor.write_all(raw).unwrap();
    let compressed = compressor.finish().unwrap();
    let mut w = Writer::new();
    w.write_raw(b"EMAP").unwrap();
    w.write_raw(&[1, 1]).unwrap();
    for _ in 0..4 {
        w.write_i32(0).unwrap();
    }
    w.write_u32(raw.len() as u32).unwrap();
    w.write_bytes(&compressed).unwrap();
    w.into_bytes()
}
fn zone_block(count: u32, widths: &[i32], flags: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_u32(count).unwrap();
    for column in 0..8 {
        for (i, &width) in widths[..count as usize].iter().enumerate() {
            let value = if column == 0 && i == 0 {
                i32::MIN
            } else if column == 0 {
                i32::MAX
            } else if column == 2 {
                width
            } else {
                0
            };
            w.write_i32(value).unwrap();
        }
    }
    w.write_raw(flags).unwrap();
    w.into_bytes()
}

#[test]
fn malformed_maps_sizes_checksums_columns_flags_and_area_bounds() {
    for n in 0..MAP.len() {
        assert!(decode_binary_map(&MAP[..n]).is_err(), "map prefix {n}");
    }
    let mut bad = MAP.to_vec();
    *bad.last_mut().unwrap() ^= 1;
    assert!(decode_binary_map(&bad).is_err());
    for offset in [22, 26] {
        let mut bad = MAP.to_vec();
        bad[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_binary_map(&bad).is_err());
    }
    for offset in [0, 4, 5] {
        let mut bad = MAP.to_vec();
        bad[offset] = 255;
        assert!(decode_binary_map(&bad).is_err());
    }
    let mut bad = MAP.to_vec();
    bad.push(0);
    assert!(decode_binary_map(&bad).is_err());
    assert!(decode_binary_map(&emap(&u32::MAX.to_le_bytes())).is_err());
    assert!(decode_binary_map(&emap(&zone_block(1, &[0], &[0x10]))).is_err());
    assert!(decode_binary_map(&emap(&zone_block(1, &[0], &[1]))).is_err()); // missing minimum speed
    let mut raw = zone_block(2, &[0, 1], &[0, 0]);
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&2u16.to_le_bytes());
    assert!(
        decode_binary_map(&emap(&raw))
            .unwrap_err()
            .to_string()
            .contains("width overflow")
    );
    let mut raw = zone_block(1, &[1], &[0]);
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&2u16.to_le_bytes());
    assert!(
        decode_binary_map(&emap(&raw))
            .unwrap_err()
            .to_string()
            .contains("zone count")
    );
    let mut raw = zone_block(1, &[1], &[0]);
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&1u16.to_le_bytes());
    raw.push(0);
    assert!(decode_binary_map(&emap(&raw)).is_err()); // partial optional column
}

#[test]
fn encoding_repeated_count_overflow_is_not_truncated() {
    let mut message = Chat::default();
    message.blocked_usernames = vec![String::new(); 65536];
    message.set(Chat::FIELD_BLOCKED_USERNAMES);
    assert!(
        message
            .to_bytes()
            .unwrap_err()
            .to_string()
            .contains("exceeds u16")
    );
}

#[test]
fn large_zero_field_entities_are_stopped_by_allocation_budget() {
    let mut w = empty_frame(0, 0, 0);
    // Only 200 KB on the wire, but hundreds of MB of typed entities.
    w.write_u32(100_000).unwrap();
    w.write_raw(&vec![0; 200_000]).unwrap();
    w.write_u32(0).unwrap();
    w.write_u32(0).unwrap();
    assert!(
        decode_frame(w.bytes())
            .unwrap_err()
            .to_string()
            .contains("allocation budget")
    );
}

#[test]
fn deterministic_malformed_byte_smoke_never_panics() {
    let mut state = 0x12345678u32;
    for length in 0..256 {
        let mut bytes = vec![0; length];
        for b in &mut bytes {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *b = state as u8;
        }
        let _ = decode_frame(&bytes);
        let _ = decode_connection_payload(&bytes);
        let _ = decode_binary_map(&bytes);
        let _ = Entity::from_bytes(&bytes);
    }
    for index in 0..FRAME.len() {
        let mut bytes = FRAME.to_vec();
        bytes[index] ^= 0xff;
        let _ = decode_frame(&bytes);
    }
}

#[test]
fn map_partial_environment_and_delta_mode_follow_browser_defaults() {
    for columns in 0..=3 {
        let mut raw = zone_block(1, &[1], &[0]);
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        for value in [0.25f32, 0.5, 0.75].iter().take(columns) {
            raw.extend_from_slice(&value.to_le_bytes());
        }
        let mut bytes = emap(&raw);
        bytes[5] = 0;
        let map = decode_binary_map(&bytes).unwrap();
        assert!(!map.complete);
        let a = &map.areas[0];
        assert_eq!(a.lighting, if columns >= 1 { 0.25 } else { 1.0 });
        assert_eq!(a.snow, if columns >= 2 { 0.5 } else { 0.0 });
        assert_eq!(a.sakura_leaves, if columns >= 3 { 0.75 } else { 0.0 });
    }
    let map = decode_binary_map(&emap(&zone_block(1, &[1], &[0]))).unwrap();
    assert_eq!(map.map.zones.len(), 1);
    assert!(map.areas.is_empty());
}

#[test]
fn map_rejects_compressed_trailing_data_and_wrong_inflate_lengths() {
    for raw_length in [3u32, 4, 1000] {
        let mut bytes = MAP.to_vec();
        bytes[22..26].copy_from_slice(&raw_length.to_le_bytes());
        assert!(decode_binary_map(&bytes).is_err());
    }
    let mut bytes = MAP.to_vec();
    let compressed_length = u32::from_le_bytes(bytes[26..30].try_into().unwrap());
    bytes.push(0);
    bytes[26..30].copy_from_slice(&(compressed_length + 1).to_le_bytes());
    assert!(decode_binary_map(&bytes).is_err());
    let mut bytes = MAP.to_vec();
    bytes[30] = 0;
    assert!(decode_binary_map(&bytes).is_err());
}

#[test]
fn wire_float_bits_blobs_and_explicit_resource_limits() {
    for bits in [0u32, 0x80000000, 0x7fc01234, 0xff800000] {
        let mut w = Writer::new();
        w.write_f32(f32::from_bits(bits)).unwrap();
        assert_eq!(Reader::new(w.bytes()).read_f32().unwrap().to_bits(), bits);
    }
    let blob = vec![255; MAX_ITEMS + 1];
    let mut w = Writer::new();
    w.write_bytes(&blob).unwrap();
    assert_eq!(Reader::new(w.bytes()).read_bytes().unwrap(), blob);
    assert!(Writer::new().write_count(usize::MAX).is_err());
    let oversized = vec![0; MAX_INPUT_BYTES + 1];
    assert!(
        Entity::from_bytes(&oversized)
            .unwrap_err()
            .to_string()
            .contains("input size limit")
    );
    assert!(decode_frame(&oversized).is_err());
    assert!(decode_binary_map(&oversized).is_err());
    assert!(
        Writer::new()
            .write_raw(&oversized)
            .unwrap_err()
            .to_string()
            .contains("output size limit")
    );
}

#[test]
fn duplicate_optional_messages_merge_disjoint_fields_like_cpp() {
    // Entity.ability_one occurs twice: level=3, then cooldown=2.5.
    // The C++ decoder reads into the existing nested Ability on each occurrence.
    let bytes = [
        0x02, 0x00, 0x1b, 0x00, 0x01, 0x00, 0x08, 0x00, 0x03, 0x00, 0x00, 0x00, 0x1b, 0x00, 0x01,
        0x00, 0x06, 0x00, 0x00, 0x00, 0x20, 0x40,
    ];
    let entity = Entity::from_bytes(&bytes).unwrap();
    assert!(entity.has(Entity::FIELD_ABILITY_ONE));
    let ability = entity.ability_one.as_ref().unwrap();
    assert_eq!(ability.level, 3);
    assert_eq!(ability.cooldown, 2.5);
    assert!(ability.has(Ability::FIELD_LEVEL));
    assert!(ability.has(Ability::FIELD_COOLDOWN));
    assert_eq!(
        Entity::from_bytes(&entity.to_bytes().unwrap()).unwrap(),
        entity
    );

    // A later present zero wins, but an empty nested message preserves fields.
    let mut repeated = bytes.to_vec();
    repeated[..2].copy_from_slice(&4u16.to_le_bytes());
    repeated.extend_from_slice(&[0x1b, 0, 1, 0, 8, 0, 0, 0, 0, 0]);
    repeated.extend_from_slice(&[0x1b, 0, 0, 0]);
    let entity = Entity::from_bytes(&repeated).unwrap();
    let ability = entity.ability_one.as_ref().unwrap();
    assert_eq!((ability.level, ability.cooldown), (0, 2.5));
    assert!(ability.has(Ability::FIELD_LEVEL));
    assert!(ability.has(Ability::FIELD_COOLDOWN));
}

#[test]
fn duplicate_repeated_fields_replace_lists_like_cpp() {
    // C++ clears repeated fields per occurrence, including message lists.
    let mut w = Writer::new();
    w.write_u16(4).unwrap();
    for (id, name) in [(1, "old"), (2, "new")] {
        w.write_u16(Chat::FIELD_MESSAGES as u16).unwrap();
        w.write_u16(1).unwrap();
        let mut message = ChatMessage::default();
        message.id = id;
        message.set(ChatMessage::FIELD_ID);
        message.encode(&mut w).unwrap();
        w.write_u16(Chat::FIELD_BLOCKED_USERNAMES as u16).unwrap();
        w.write_u16(1).unwrap();
        w.write_string(name).unwrap();
    }
    let chat = Chat::from_bytes(w.bytes()).unwrap();
    assert_eq!(chat.messages.len(), 1);
    assert_eq!(chat.messages[0].id, 2);
    assert_eq!(chat.blocked_usernames, ["new"]);
    assert!(chat.has(Chat::FIELD_MESSAGES));
    assert!(chat.has(Chat::FIELD_BLOCKED_USERNAMES));

    let mut w = Writer::new();
    w.write_u16(2).unwrap();
    for values in [&[10, 20][..], &[][..]] {
        w.write_u16(ChatMessage::FIELD_STYLE as u16).unwrap();
        w.write_count(values.len()).unwrap();
        for value in values {
            w.write_i32(*value).unwrap();
        }
    }
    let message = ChatMessage::from_bytes(w.bytes()).unwrap();
    assert!(message.style.is_empty());
    assert!(message.has(ChatMessage::FIELD_STYLE));
}
