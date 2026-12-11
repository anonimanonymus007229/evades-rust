use super::*;

/// Decoded EMAP v1 container, distinct from the schema's `Map` message.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct BinaryMap {
    pub map: Map,
    pub complete: bool,
    pub areas: Vec<Area>,
}
/// Encode the supported EMAP v1 layout, including optional per-area groups.
/// Map geometry is written in column order, as required by the existing decoder.
pub fn encode_binary_map(value: &BinaryMap) -> Result<Vec<u8>> {
    use std::io::Write;
    let zones = &value.map.zones;
    if zones.len() > MAX_ITEMS || value.areas.len() > MAX_ITEMS {
        return Err(Error::new("map item limit exceeded"));
    }
    if !value.areas.is_empty()
        && !value
            .areas
            .iter()
            .flat_map(|a| a.zones.iter())
            .eq(zones.iter())
    {
        return Err(Error::new("map area zones do not match flattened map"));
    }
    let mut raw = Writer::new();
    raw.write_u32(zones.len() as u32)?;
    for z in zones {
        raw.write_i32(z.x)?;
    }
    for z in zones {
        raw.write_i32(z.y)?;
    }
    for z in zones {
        raw.write_i32(z.width)?;
    }
    for z in zones {
        raw.write_i32(z.height)?;
    }
    for z in zones {
        raw.write_i32(z.r#type)?;
    }
    for z in zones {
        raw.write_u32(z.background_color)?;
    }
    for z in zones {
        raw.write_i32(z.texture)?;
    }
    for z in zones {
        raw.write_f32(z.friction)?;
    }
    let flags: Vec<_> = zones
        .iter()
        .map(|z| {
            u8::from(z.has(Zone::FIELD_MINIMUM_SPEED))
                | u8::from(z.has(Zone::FIELD_MAXIMUM_SPEED)) << 1
                | u8::from(z.has(Zone::FIELD_TRANSLATE_X) || z.has(Zone::FIELD_TRANSLATE_Y)) << 2
        })
        .collect();
    raw.write_raw(&flags)?;
    for (z, f) in zones.iter().zip(flags) {
        if f & 1 != 0 {
            raw.write_f32(z.minimum_speed)?;
        }
        if f & 2 != 0 {
            raw.write_f32(z.maximum_speed)?;
        }
        if f & 4 != 0 {
            raw.write_i32(z.translate_x)?;
            raw.write_i32(z.translate_y)?;
        }
    }
    if !value.areas.is_empty() {
        raw.write_u32(value.areas.len() as u32)?;
        for a in &value.areas {
            if a.zones.is_empty() {
                return Err(Error::new("empty map area"));
            }
            raw.write_count(a.zones.len())?;
        }
        for a in &value.areas {
            raw.write_f32(if a.has(Area::FIELD_LIGHTING) {
                a.lighting
            } else {
                1.
            })?;
        }
        for a in &value.areas {
            raw.write_f32(a.snow)?;
        }
        for a in &value.areas {
            raw.write_f32(a.sakura_leaves)?;
        }
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder
        .write_all(raw.bytes())
        .map_err(|e| Error::new(format!("map deflate failed: {e}")))?;
    let compressed = encoder
        .finish()
        .map_err(|e| Error::new(format!("map deflate failed: {e}")))?;
    let mut w = Writer::new();
    w.write_u32(0x50414d45)?;
    w.write_u8(1)?;
    w.write_u8(u8::from(value.complete))?;
    w.write_i32(value.map.x)?;
    w.write_i32(value.map.y)?;
    w.write_i32(value.map.width)?;
    w.write_i32(value.map.height)?;
    w.write_u32(raw.bytes().len() as u32)?;
    w.write_bytes(&compressed)?;
    Ok(w.into_bytes())
}
pub fn decode_binary_map(data: &[u8]) -> Result<BinaryMap> {
    decode_binary_map_with_budget(data, &mut 0)
}
pub(super) fn decode_binary_map_with_budget(
    data: &[u8],
    allocated: &mut usize,
) -> Result<BinaryMap> {
    if !(30..=MAX_INPUT_BYTES).contains(&data.len()) {
        return Err(Error::new("invalid map size"));
    }
    let mut r = Reader::new(data);
    r.allocated = *allocated;
    if r.read_u32()? != 0x50414d45 || r.read_u8()? != 1 {
        return Err(Error::new("unsupported map format"));
    }
    let mode = r.read_u8()?;
    if mode > 1 {
        return Err(Error::new("unsupported map mode"));
    }
    let mut out = BinaryMap {
        complete: mode == 1,
        ..Default::default()
    };
    out.map.x = r.read_i32()?;
    out.map.y = r.read_i32()?;
    out.map.width = r.read_i32()?;
    out.map.height = r.read_i32()?;
    let mut total = 0;
    while r.remaining() != 0 {
        let raw_len = r.read_u32()? as usize;
        let compressed_len = r.read_u32()? as usize;
        if raw_len < 4 || raw_len > MAX_INPUT_BYTES - total || compressed_len == 0 {
            return Err(Error::new("invalid map block size"));
        }
        total += raw_len;
        let compressed = r.take(compressed_len)?;
        r.charge(raw_len)?;
        let mut raw = Vec::new();
        raw.try_reserve_exact(raw_len)
            .map_err(|_| Error::new("map inflate allocation failed"))?;
        raw.resize(raw_len, 0);
        let mut inflater = flate2::Decompress::new(true);
        let status = inflater
            .decompress(compressed, &mut raw, flate2::FlushDecompress::Finish)
            .map_err(|e| Error::new(format!("invalid compressed map block: {e}")))?;
        if status != flate2::Status::StreamEnd
            || inflater.total_in() != compressed_len as u64
            || inflater.total_out() != raw_len as u64
        {
            return Err(Error::new("compressed map block length mismatch"));
        }
        decode_map_block(&raw, &mut out, &mut r.allocated).map_err(|e| e.context("map block"))?;
    }
    for field in [
        Map::FIELD_X,
        Map::FIELD_Y,
        Map::FIELD_WIDTH,
        Map::FIELD_HEIGHT,
        Map::FIELD_ZONES,
    ] {
        out.map.set(field);
    }
    *allocated = r.allocated;
    Ok(out)
}
fn decode_map_block(data: &[u8], out: &mut BinaryMap, allocated: &mut usize) -> Result<()> {
    let mut r = Reader::new(data);
    r.allocated = *allocated;
    let count = r.read_u32()? as usize;
    r.check_count(count, 33)?;
    if out.map.zones.len().saturating_add(count) > MAX_ITEMS {
        return Err(Error::new("map zone count limit exceeded"));
    }
    let mut zones = r.vector::<Zone>(count)?;
    zones.resize_with(count, Zone::default);
    for z in &mut zones {
        z.x = r.read_i32()?;
        z.set(Zone::FIELD_X);
    }
    for z in &mut zones {
        z.y = r.read_i32()?;
        z.set(Zone::FIELD_Y);
    }
    for z in &mut zones {
        z.width = r.read_i32()?;
        z.set(Zone::FIELD_WIDTH);
    }
    for z in &mut zones {
        z.height = r.read_i32()?;
        z.set(Zone::FIELD_HEIGHT);
    }
    for z in &mut zones {
        z.r#type = r.read_i32()?;
        z.set(Zone::FIELD_TYPE);
    }
    for z in &mut zones {
        z.background_color = r.read_u32()?;
        z.set(Zone::FIELD_BACKGROUND_COLOR);
    }
    for z in &mut zones {
        z.texture = r.read_i32()?;
        z.set(Zone::FIELD_TEXTURE);
    }
    for z in &mut zones {
        z.friction = r.read_f32()?;
        z.set(Zone::FIELD_FRICTION);
    }
    let flags = r.take(count)?;
    for (z, flags) in zones.iter_mut().zip(flags) {
        if flags & 0xf0 != 0 {
            return Err(Error::new("invalid zone flags"));
        }
        if flags & 1 != 0 {
            z.minimum_speed = r.read_f32()?;
            z.set(Zone::FIELD_MINIMUM_SPEED);
        }
        if flags & 2 != 0 {
            z.maximum_speed = r.read_f32()?;
            z.set(Zone::FIELD_MAXIMUM_SPEED);
        }
        if flags & 4 != 0 {
            z.translate_x = r.read_i32()?;
            z.set(Zone::FIELD_TRANSLATE_X);
            z.translate_y = r.read_i32()?;
            z.set(Zone::FIELD_TRANSLATE_Y);
        }
        if flags & 8 != 0 {
            let len = r.read_u16()? as usize;
            r.skip(len)?;
        }
    }
    if r.remaining() != 0 {
        let area_count = r.read_u32()? as usize;
        r.check_count(area_count, 2)?;
        if out.areas.len().saturating_add(area_count) > MAX_ITEMS {
            return Err(Error::new("map area count limit exceeded"));
        }
        let mut counts = r.vector::<u16>(area_count)?;
        for _ in 0..area_count {
            counts.push(r.read_u16()?);
        }
        let mut areas = r.vector::<Area>(area_count)?;
        areas.resize_with(area_count, || {
            let mut area = Area::default();
            area.lighting = 1.0;
            area
        });
        if area_count <= r.remaining() / 4 {
            for a in &mut areas {
                a.lighting = r.read_f32()?;
            }
        }
        if area_count <= r.remaining() / 4 {
            for a in &mut areas {
                a.snow = r.read_f32()?;
            }
        }
        if area_count <= r.remaining() / 4 {
            for a in &mut areas {
                a.sakura_leaves = r.read_f32()?;
            }
        }
        let mut offset = 0;
        r.charge(area_count * size_of::<Area>())?;
        out.areas
            .try_reserve_exact(area_count)
            .map_err(|_| Error::new("map area allocation failed"))?;
        for (mut a, count) in areas.into_iter().zip(counts) {
            for field in [
                Area::FIELD_LIGHTING,
                Area::FIELD_SNOW,
                Area::FIELD_SAKURA_LEAVES,
            ] {
                a.set(field);
            }
            let count = count as usize;
            if count > zones.len() - offset {
                return Err(Error::new("area zone count exceeds block"));
            }
            a.zones = r.vector(count)?;
            a.zones.extend_from_slice(&zones[offset..offset + count]);
            offset += count;
            if a.zones.is_empty() {
                continue;
            }
            let first = &a.zones[0];
            let (mut left, mut top) = (i64::from(first.x), i64::from(first.y));
            let (mut right, mut bottom) =
                (left + i64::from(first.width), top + i64::from(first.height));
            for z in &a.zones {
                left = left.min(i64::from(z.x));
                top = top.min(i64::from(z.y));
                right = right.max(i64::from(z.x) + i64::from(z.width));
                bottom = bottom.max(i64::from(z.y) + i64::from(z.height));
            }
            a.width = i32::try_from(right - left).map_err(|_| Error::new("area width overflow"))?;
            a.height =
                i32::try_from(bottom - top).map_err(|_| Error::new("area height overflow"))?;
            a.x = left as i32;
            a.y = top as i32;
            a.index =
                i32::try_from(out.areas.len()).map_err(|_| Error::new("area index overflow"))?;
            a.number = a.index + 1;
            for field in [
                Area::FIELD_INDEX,
                Area::FIELD_NUMBER,
                Area::FIELD_X,
                Area::FIELD_Y,
                Area::FIELD_WIDTH,
                Area::FIELD_HEIGHT,
                Area::FIELD_ZONES,
            ] {
                a.set(field);
            }
            out.areas.push(a);
        }
    }
    r.finish()?;
    r.charge(zones.len() * size_of::<Zone>())?;
    out.map
        .zones
        .try_reserve_exact(zones.len())
        .map_err(|_| Error::new("map zone allocation failed"))?;
    out.map.zones.extend(zones);
    *allocated = r.allocated;
    Ok(())
}
