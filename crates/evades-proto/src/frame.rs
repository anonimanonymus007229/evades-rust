use super::map::decode_binary_map_with_budget;
use super::*;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct PackedUpdate {
    pub id: u32,
    pub has_x: bool,
    pub has_y: bool,
    pub has_radius: bool,
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Frame {
    pub sequence: u32,
    pub complete: bool,
    pub complete_global: bool,
    pub reset: bool,
    pub spectating: bool,
    pub has_server_time: bool,
    pub server_time: u32,
    pub has_self_id: bool,
    pub self_id: u32,
    pub has_tick_rate: bool,
    pub tick_rate: f32,
    pub has_pong: bool,
    pub pong: u32,
    pub has_area: bool,
    pub area: Area,
    pub has_map: bool,
    pub map: Map,
    pub map_complete: bool,
    pub map_areas: Vec<Area>,
    pub has_chat: bool,
    pub chat: Chat,
    pub has_settings: bool,
    pub settings: Settings,
    pub has_quest_data: bool,
    pub quest_data: QuestData,
    pub entities: Vec<Entity>,
    pub global_entities: Vec<Entity>,
    pub debug_objects: Vec<ServerDebugObject>,
    /// In wire order X, Y, XY, XYRadius; apply after schema entity deltas.
    pub packed: Vec<PackedUpdate>,
}
impl Frame {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

pub fn decode_connection_payload(data: &[u8]) -> Result<ConnectionPayload> {
    ConnectionPayload::from_bytes(data)
}
pub fn encode_client_payload(payload: &ClientPayload) -> Result<Vec<u8>> {
    payload.to_bytes()
}

pub fn decode_client_payload(bytes: &[u8]) -> Result<ClientPayload> {
    ClientPayload::from_bytes(bytes)
}

pub fn encode_connection_payload(payload: &ConnectionPayload) -> Result<Vec<u8>> {
    payload.to_bytes()
}

/// Encode v4 server frames using the same fixed-width codec as the client.
pub fn encode_frame(frame: &Frame) -> Result<Vec<u8>> {
    let mut packed: [Writer; 4] = std::array::from_fn(|_| Writer::new());
    let mut last_kind = 0;
    if frame.packed.len() > MAX_ITEMS {
        return Err(Error::new("packed movement count limit exceeded"));
    }
    for p in &frame.packed {
        let kind = match (p.has_x, p.has_y, p.has_radius) {
            (true, false, false) => 0,
            (false, true, false) => 1,
            (true, true, false) => 2,
            (true, true, true) => 3,
            _ => return Err(Error::new("unsupported packed update fields")),
        };
        if p.id > 0x00ff_ffff || kind < last_kind {
            return Err(Error::new("invalid packed update ID or wire order"));
        }
        last_kind = kind;
        packed[kind].write_raw(&p.id.to_le_bytes()[..3])?;
        if p.has_x {
            packed[kind].write_f32(p.x)?;
        }
        if p.has_y {
            packed[kind].write_f32(p.y)?;
        }
        if p.has_radius {
            packed[kind].write_f32(p.radius)?;
        }
    }
    let mut w = Writer::new();
    w.write_u8(4)?;
    let fa = u8::from(frame.complete)
        | u8::from(frame.complete_global) << 1
        | u8::from(frame.reset) << 2
        | u8::from(frame.has_self_id) << 3
        | u8::from(frame.has_tick_rate) << 4
        | u8::from(frame.has_pong) << 5
        | u8::from(frame.has_area) << 6
        | u8::from(frame.has_map) << 7;
    let mut fb = u8::from(frame.has_chat)
        | u8::from(frame.has_settings) << 1
        | u8::from(frame.has_quest_data) << 3;
    for (i, p) in packed.iter().enumerate() {
        if !p.bytes().is_empty() {
            fb |= 16 << i;
        }
    }
    let fc = u8::from(frame.spectating) | u8::from(frame.has_server_time) << 1;
    w.write_u8(fa)?;
    w.write_u8(fb)?;
    w.write_u8(fc)?;
    w.write_u32(frame.sequence)?;
    if frame.has_self_id {
        w.write_u32(frame.self_id)?;
    }
    if frame.has_tick_rate {
        w.write_f32(frame.tick_rate)?;
    }
    if frame.has_pong {
        w.write_u32(frame.pong)?;
    }
    if frame.has_area {
        w.write_bytes(&frame.area.to_bytes()?)?;
    }
    if frame.has_map {
        w.write_bytes(&encode_binary_map(&BinaryMap {
            map: frame.map.clone(),
            complete: frame.map_complete,
            areas: frame.map_areas.clone(),
        })?)?;
    }
    if frame.has_chat {
        w.write_bytes(&frame.chat.to_bytes()?)?;
    }
    if frame.has_settings {
        w.write_bytes(&frame.settings.to_bytes()?)?;
    }
    if frame.has_quest_data {
        w.write_bytes(&frame.quest_data.to_bytes()?)?;
    }
    for p in packed {
        if !p.bytes().is_empty() {
            w.write_bytes(p.bytes())?;
        }
    }
    if frame.has_server_time {
        w.write_u32(frame.server_time)?;
    }
    fn list<T: Codec>(w: &mut Writer, values: &[T]) -> Result<()> {
        if values.len() > MAX_ITEMS {
            return Err(Error::new("frame list limit exceeded"));
        }
        w.write_u32(values.len() as u32)?;
        for v in values {
            v.encode(w)?;
        }
        Ok(())
    }
    list(&mut w, &frame.entities)?;
    list(&mut w, &frame.global_entities)?;
    list(&mut w, &frame.debug_objects)?;
    Ok(w.into_bytes())
}

#[cfg(test)]
mod encode_tests {
    use super::*;
    #[test]
    fn frame_with_packed_motion_and_emap_round_trips() {
        let mut zone = Zone::default();
        zone.x = 10;
        zone.y = 20;
        zone.width = 300;
        zone.height = 400;
        zone.r#type = zone_type::EXIT_ZONE;
        zone.translate_x = 160;
        zone.friction = 0.75;
        for f in [
            Zone::FIELD_X,
            Zone::FIELD_Y,
            Zone::FIELD_WIDTH,
            Zone::FIELD_HEIGHT,
            Zone::FIELD_TYPE,
            Zone::FIELD_TRANSLATE_X,
            Zone::FIELD_FRICTION,
        ] {
            zone.set(f);
        }
        let mut area = Area::default();
        area.zones.push(zone.clone());
        let mut map = Map::default();
        map.x = 10;
        map.y = 20;
        map.width = 300;
        map.height = 400;
        map.zones.push(zone);
        let frame = Frame {
            sequence: 123,
            has_map: true,
            map_complete: true,
            map,
            map_areas: vec![area],
            packed: vec![
                PackedUpdate {
                    id: 3,
                    has_x: true,
                    x: 5.,
                    ..Default::default()
                },
                PackedUpdate {
                    id: 8,
                    has_x: true,
                    has_y: true,
                    has_radius: true,
                    x: 11.,
                    y: 22.,
                    radius: 15.,
                },
            ],
            has_server_time: true,
            server_time: 42,
            ..Default::default()
        };
        let decoded = decode_frame(&encode_frame(&frame).unwrap()).unwrap();
        assert_eq!(decoded.sequence, 123);
        assert_eq!(decoded.packed, frame.packed);
        assert_eq!(decoded.server_time, 42);
        assert!(decoded.map_complete);
        assert_eq!(decoded.map_areas.len(), 1);
        let z = &decoded.map.zones[0];
        assert_eq!(
            [z.x, z.y, z.width, z.height, z.translate_x],
            [10, 20, 300, 400, 160]
        );
        assert_eq!(z.friction, 0.75);
    }
}

fn read_list<T: Codec>(r: &mut Reader<'_>) -> Result<Vec<T>> {
    let count = r.read_u32()? as usize;
    r.check_count(count, 2)?;
    let mut values = r.vector(count)?;
    for _ in 0..count {
        values.push(T::decode(r)?);
    }
    Ok(values)
}
fn read_packed(r: &mut Reader<'_>, kind: u8, out: &mut Vec<PackedUpdate>) -> Result<()> {
    let bytes = r.read_bytes_view()?;
    let stride = match kind {
        0 | 1 => 7,
        2 => 11,
        _ => 15,
    };
    if bytes.len() % stride != 0 {
        return Err(Error::new("invalid packed movement stride"));
    }
    let count = bytes.len() / stride;
    if out.len().saturating_add(count) > MAX_ITEMS {
        return Err(Error::new("packed movement count limit exceeded"));
    }
    r.charge(count * size_of::<PackedUpdate>())?;
    out.try_reserve_exact(count)
        .map_err(|_| Error::new("packed movement allocation failed"))?;
    for bytes in bytes.chunks_exact(stride) {
        let mut p = Reader::new(bytes);
        let id = p.read_u8()? as u32 | (p.read_u8()? as u32) << 8 | (p.read_u8()? as u32) << 16;
        let mut update = PackedUpdate {
            id,
            ..Default::default()
        };
        if kind != 1 {
            update.x = p.read_f32()?;
            update.has_x = true;
        }
        if kind != 0 {
            update.y = p.read_f32()?;
            update.has_y = true;
        }
        if kind == 3 {
            update.radius = p.read_f32()?;
            update.has_radius = true;
        }
        out.push(update);
    }
    Ok(())
}

pub fn decode_frame(data: &[u8]) -> Result<Frame> {
    let mut r = Reader::new(data);
    let version = r.read_u8()?;
    if version != 4 {
        return Err(Error::new(format!("unsupported frame version {version}")));
    }
    let (fa, fb, fc) = (r.read_u8()?, r.read_u8()?, r.read_u8()?);
    let mut out = Frame {
        sequence: r.read_u32()?,
        complete: fa & 1 != 0,
        complete_global: fa & 2 != 0,
        reset: fa & 4 != 0,
        ..Default::default()
    };
    if fa & 8 != 0 {
        out.has_self_id = true;
        out.self_id = r.read_u32()?;
    }
    if fa & 16 != 0 {
        out.has_tick_rate = true;
        out.tick_rate = r.read_f32()?;
    }
    if fa & 32 != 0 {
        out.has_pong = true;
        out.pong = r.read_u32()?;
    }
    if fa & 64 != 0 {
        out.has_area = true;
        out.area = r.read_nested().map_err(|e| e.context("area"))?;
    }
    if fa & 128 != 0 {
        out.has_map = true;
        let bytes = r.read_bytes_view()?;
        let map = decode_binary_map_with_budget(bytes, &mut r.allocated)?;
        out.map = map.map;
        out.map_complete = map.complete;
        out.map_areas = map.areas;
    }
    if fb & 1 != 0 {
        out.has_chat = true;
        out.chat = r.read_nested().map_err(|e| e.context("chat"))?;
    }
    if fb & 2 != 0 {
        out.has_settings = true;
        out.settings = r.read_nested().map_err(|e| e.context("settings"))?;
    }
    if fb & 4 != 0 {
        let _: ModToolsResponse = r
            .read_nested()
            .map_err(|e| e.context("mod_tools_response"))?;
    }
    if fb & 8 != 0 {
        out.has_quest_data = true;
        out.quest_data = r.read_nested().map_err(|e| e.context("quest_data"))?;
    }
    for kind in 0..4 {
        if fb & (16 << kind) != 0 {
            read_packed(&mut r, kind, &mut out.packed)?;
        }
    }
    out.spectating = fc & 1 != 0;
    if fc & 2 != 0 {
        out.has_server_time = true;
        out.server_time = r.read_u32()?;
    }
    out.entities = read_list(&mut r).map_err(|e| e.context("entities"))?;
    out.global_entities = read_list(&mut r).map_err(|e| e.context("global_entities"))?;
    out.debug_objects = read_list(&mut r).map_err(|e| e.context("debug_objects"))?;
    r.finish()?;
    Ok(out)
}
