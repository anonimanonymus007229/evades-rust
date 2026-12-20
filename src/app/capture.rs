//! Opt-in, session-only general gameplay capture saved as JSON Lines on disable.
//! Records accepted inputs, local player, authoritative entities (with all present
//! schema fields and freshness masks), abilities, effects, and area/zone geometry.
//! Excludes chat, Entity.name (usernames), credentials, tokens, account names, and raw packets.
use crate::{
    movement::MovementInput,
    proto::{
        self, Ability, ClientPayload, Effect, Entity, FieldValue, Frame, Zone, entity_type,
        key_event, key_type,
    },
    world::World,
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const CAPTURE_VERSION: u32 = 1;
const MAX_CAPTURE_BYTES: usize = 64 * 1024 * 1024;
const MAX_ZONES_PER_CONTEXT: usize = 512;
const MAX_INITIAL_SNAPSHOT_ENTITIES: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CaptureStats {
    pub frames: u64,
    pub inputs: u64,
    pub spawns: u64,
    pub deltas: u64,
    pub removes: u64,
    pub records: u64,
    pub bytes: usize,
    pub dropped: u64,
}

#[derive(Clone, Debug)]
pub(super) struct SavedCapture {
    pub path: PathBuf,
    pub stats: CaptureStats,
}

#[derive(Clone, Copy)]
struct TrackedEntity {
    generation: u64,
    entity_type: i32,
    last_xyr: [f32; 3],
}

#[derive(Default)]
struct RawEntityDelta {
    has_schema: bool,
    removed: bool,
    schema_xyr: [bool; 3],
    packed_xyr: [bool; 3],
    delta_fields: Map<String, Value>,
}

pub(super) struct PendingFrame {
    delta_count: usize,
    packed_count: usize,
    global_count: usize,
    debug_count: usize,
    map_complete: bool,
    map_area_count: usize,
    touched: BTreeMap<i32, RawEntityDelta>,
    removed_ids: Vec<i32>,
}

pub(super) struct Capture {
    pub enabled: bool,
    buf: Vec<u8>,
    stats: CaptureStats,
    epoch: Option<u64>,
    context_emitted: bool,
    last_server_time: Option<u32>,
    next_gen: u64,
    tracked: HashMap<i32, TrackedEntity>,
    pub last_saved: Option<PathBuf>,
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            enabled: false,
            buf: Vec::new(),
            stats: CaptureStats::default(),
            epoch: None,
            context_emitted: false,
            last_server_time: None,
            next_gen: 1,
            tracked: HashMap::new(),
            last_saved: None,
        }
    }
}

impl Capture {
    pub fn stats(&self) -> CaptureStats {
        self.stats
    }

    pub fn has_data(&self) -> bool {
        !self.buf.is_empty()
    }

    /// Start recording immediately, emitting metadata and a snapshot of the current world.
    pub fn start(&mut self, world: &World, ping_ms: f32, now: f64) {
        self.buf.clear();
        self.stats = CaptureStats::default();
        self.epoch = None;
        self.context_emitted = false;
        self.last_server_time = None;
        self.next_gen = 1;
        self.tracked.clear();
        self.enabled = true;

        self.push_json(&json!({
            "v": CAPTURE_VERSION,
            "event": "meta",
            "t": now,
            "schema": "evades-proto-v4",
            "units": {
                "coords": "world units",
                "time_local": "monotonic seconds",
                "server_time": "raw server ms",
                "tick_rate": "Hz",
            },
            "max_bytes": MAX_CAPTURE_BYTES,
            "notes": "Missing entity fields are omitted (never inferred as zero). Entity.name, chat, credentials, raw packets, global leaderboard entries, and account names are excluded. First observed spawn is not proof of exact birth tick."
        }));

        if world.has_area() || world.own().is_some() || !world.entities.is_empty() {
            self.emit_context(world, ping_ms, now, false, false, 0);
            self.emit_initial_snapshot(world, now);
        }
    }

    /// Discard the active recording buffer without writing a file.
    pub fn discard(&mut self) {
        self.buf.clear();
        self.stats = CaptureStats::default();
        self.epoch = None;
        self.context_emitted = false;
        self.last_server_time = None;
        self.tracked.clear();
        self.enabled = false;
    }

    /// Stop recording and write the JSONL buffer to `captures_dir`.
    pub fn stop_and_save(
        &mut self,
        captures_dir: &Path,
        now: f64,
        reason: &str,
    ) -> Result<Option<SavedCapture>, String> {
        let was_enabled = self.enabled;
        self.enabled = false;
        if !was_enabled && self.buf.is_empty() {
            return Ok(None);
        }
        if self.buf.is_empty() {
            self.tracked.clear();
            self.epoch = None;
            self.context_emitted = false;
            return Ok(None);
        }
        let end_line = json!({
            "v": CAPTURE_VERSION,
            "event": "end",
            "t": now,
            "reason": reason,
            "frames": self.stats.frames,
            "inputs": self.stats.inputs,
            "spawns": self.stats.spawns,
            "deltas": self.stats.deltas,
            "removes": self.stats.removes,
            "dropped": self.stats.dropped,
        });
        // Always attempt to append the end footer even if the buffer reached MAX_CAPTURE_BYTES.
        self.push_json_unbounded(&end_line);

        let stats = self.stats;
        let result = write_capture_file(captures_dir, &self.buf);
        self.buf.clear();
        self.stats = CaptureStats::default();
        self.epoch = None;
        self.context_emitted = false;
        self.last_server_time = None;
        self.tracked.clear();

        let path = result?;
        self.last_saved = Some(path.clone());
        Ok(Some(SavedCapture { path, stats }))
    }

    /// Mark a disconnect/session reset without discarding already-captured data.
    pub fn session_reset(&mut self, reason: &str, now: f64) {
        if !self.enabled {
            return;
        }
        let cleared = self.tracked.len();
        self.tracked.clear();
        self.epoch = None;
        self.context_emitted = false;
        self.last_server_time = None;
        self.push_json(&json!({
            "v": CAPTURE_VERSION,
            "event": "session_reset",
            "t": now,
            "reason": reason,
            "cleared_entities": cleared,
        }));
    }

    /// Record an outgoing command ONLY after the transport accepted it.
    #[allow(clippy::too_many_arguments)]
    pub fn record_input(
        &mut self,
        world: &World,
        payload: &ClientPayload,
        prev_input: &MovementInput,
        seq: i32,
        now: f64,
    ) {
        if !self.enabled {
            return;
        }
        let mut eff = prev_input.clone();
        eff.apply(payload);

        let keys: Vec<Value> = payload
            .keys
            .iter()
            .map(|k| {
                json!({
                    "key_type": k.key_type,
                    "key_name": key_type::name(k.key_type),
                    "key_event": k.key_event,
                    "event_name": key_event::name(k.key_event),
                })
            })
            .collect();

        let eff_held_keys: Vec<Value> = eff
            .held
            .iter()
            .enumerate()
            .filter(|(_, down)| **down)
            .map(|(idx, _)| {
                let id = idx as i32;
                key_type::name(id).map_or_else(|| json!(id), |n| json!(n))
            })
            .collect();

        let mouse = payload.mouse_down.as_deref().map(|m| {
            json!({
                "updated": m.updated,
                "xy": [m.x, m.y],
            })
        });

        let own = world.own().map(|e| &e.state);
        let self_xyr = own.map(|e| [f32_json(e.x), f32_json(e.y), f32_json(e.radius)]);
        let local_player = own.map(entity_fields_json);

        let hero_selection = payload
            .has(ClientPayload::FIELD_HERO_SELECTION)
            .then_some(payload.hero_selection);

        let record = json!({
            "v": CAPTURE_VERSION,
            "event": "input",
            "t": now,
            "epoch": world.motion_epoch(),
            "seq": seq,
            "ack": world.last_sequence,
            "server_time": self.last_server_time,
            "self_id": world.self_id,
            "source": "accepted_transport",
            "keys": keys,
            "mouse": mouse,
            "prev_mouse": [f32_json(prev_input.mouse_x), f32_json(prev_input.mouse_y)],
            "prev_mouse_active": prev_input.mouse_active,
            "eff_mouse": [f32_json(eff.mouse_x), f32_json(eff.mouse_y)],
            "eff_mouse_active": eff.mouse_active,
            "eff_held_keys": eff_held_keys,
            "has_settings": payload.has(ClientPayload::FIELD_SETTINGS),
            "has_message": payload.has(ClientPayload::FIELD_MESSAGE),
            "hero_selection": hero_selection,
            "self_xyr": self_xyr,
            "local_player": local_player,
        });
        if self.push_json(&record) {
            self.stats.inputs = self.stats.inputs.saturating_add(1);
        }
    }

    /// Inspect raw incoming frame deltas before `World::apply` consumes and merges them.
    pub fn begin_frame(_world: &World, frame: &Frame) -> PendingFrame {
        let mut touched = BTreeMap::<i32, RawEntityDelta>::new();
        let mut removed_ids = Vec::new();

        for incoming in &frame.entities {
            let id = incoming.id;
            if incoming.has(Entity::FIELD_REMOVED) && incoming.removed {
                let entry = touched.entry(id).or_default();
                entry.removed = true;
                entry.has_schema = true;
                removed_ids.push(id);
                continue;
            }
            let entry = touched.entry(id).or_default();
            entry.has_schema = true;
            entry.schema_xyr[0] |= incoming.has(Entity::FIELD_X);
            entry.schema_xyr[1] |= incoming.has(Entity::FIELD_Y);
            entry.schema_xyr[2] |= incoming.has(Entity::FIELD_RADIUS);
            merge_entity_fields_into(incoming, &mut entry.delta_fields);
        }

        for p in &frame.packed {
            let entry = touched.entry(p.id as i32).or_default();
            entry.packed_xyr[0] |= p.has_x;
            entry.packed_xyr[1] |= p.has_y;
            entry.packed_xyr[2] |= p.has_radius;
        }

        PendingFrame {
            delta_count: frame.entities.len(),
            packed_count: frame.packed.len(),
            global_count: frame.global_entities.len(),
            debug_count: frame.debug_objects.len(),
            map_complete: frame.map_complete,
            map_area_count: frame.map_areas.len(),
            touched,
            removed_ids,
        }
    }

    /// Emit the frame summary and spawn/delta/remove records against the merged authoritative world.
    pub fn finish_frame(
        &mut self,
        pending: PendingFrame,
        world: &World,
        frame: &Frame,
        ping_ms: f32,
        now: f64,
    ) {
        if !self.enabled {
            return;
        }

        let new_epoch = world.motion_epoch();
        if frame.complete || frame.reset {
            let cleared = self.tracked.len();
            let old_epoch = self.epoch;
            self.tracked.clear();
            self.context_emitted = false;
            self.push_json(&json!({
                "v": CAPTURE_VERSION,
                "event": "reset",
                "t": now,
                "epoch": old_epoch,
                "new_epoch": new_epoch,
                "reason": if frame.complete { "complete" } else { "reset" },
                "cleared_entities": cleared,
            }));
        }

        let epoch_changed = self.epoch != Some(new_epoch);
        if epoch_changed
            || !self.context_emitted
            || frame.has_area
            || frame.has_tick_rate
            || frame.has_map
        {
            self.emit_context(
                world,
                ping_ms,
                now,
                frame.has_map,
                pending.map_complete,
                pending.map_area_count,
            );
        }

        self.stats.frames = self.stats.frames.saturating_add(1);
        let obs = self.stats.frames;
        let server_time = frame.has_server_time.then_some(frame.server_time);
        self.last_server_time = server_time;

        self.push_json(&json!({
            "v": CAPTURE_VERSION,
            "event": "frame",
            "obs": obs,
            "t": now,
            "epoch": new_epoch,
            "server_time": server_time,
            "ack": frame.sequence,
            "tick_rate": f32_json(world.tick_rate),
            "self_id": world.self_id,
            "ping_ms": f32_json(ping_ms),
            "complete": frame.complete,
            "complete_global": frame.complete_global,
            "reset": frame.reset,
            "spectating": frame.spectating,
            "has_area": frame.has_area,
            "has_map": frame.has_map,
            "has_tick_rate": frame.has_tick_rate,
            "has_pong": frame.has_pong,
            "delta_count": pending.delta_count,
            "packed_count": pending.packed_count,
            "global_count": pending.global_count,
            "debug_count": pending.debug_count,
            "total_entities": world.entities.len(),
        }));

        for id in pending.removed_ids {
            if let Some(prev) = self.tracked.remove(&id) {
                let record = json!({
                    "v": CAPTURE_VERSION,
                    "event": "remove",
                    "obs": obs,
                    "t": now,
                    "epoch": new_epoch,
                    "id": id,
                    "gen": prev.generation,
                    "is_self": id == world.self_id,
                    "type": prev.entity_type,
                    "type_name": entity_type::name(prev.entity_type),
                    "reason": "removed",
                    "last_xyr": [f32_json(prev.last_xyr[0]), f32_json(prev.last_xyr[1]), f32_json(prev.last_xyr[2])],
                });
                if self.push_json(&record) {
                    self.stats.removes = self.stats.removes.saturating_add(1);
                }
            }
        }

        let by_id: HashMap<i32, &Entity> = world
            .entities
            .iter()
            .map(|e| (e.state.id, &e.state))
            .collect();

        for (id, raw) in pending.touched {
            if raw.removed && !by_id.contains_key(&id) {
                continue;
            }
            let Some(&state) = by_id.get(&id) else {
                continue;
            };
            let xyr = [state.x, state.y, state.radius];
            let fresh_xyr = [
                raw.schema_xyr[0] || raw.packed_xyr[0],
                raw.schema_xyr[1] || raw.packed_xyr[1],
                raw.schema_xyr[2] || raw.packed_xyr[2],
            ];
            let is_self = id == world.self_id;

            let existing = self.tracked.get(&id).copied();
            match existing {
                Some(prev) if prev.entity_type == state.entity_type => {
                    let dxy = [
                        f32_json(state.x - prev.last_xyr[0]),
                        f32_json(state.y - prev.last_xyr[1]),
                    ];
                    let mut record = Map::new();
                    record.insert("v".into(), json!(CAPTURE_VERSION));
                    record.insert("event".into(), json!("delta"));
                    record.insert("obs".into(), json!(obs));
                    record.insert("t".into(), json!(now));
                    record.insert("epoch".into(), json!(new_epoch));
                    record.insert("id".into(), json!(id));
                    record.insert("gen".into(), json!(prev.generation));
                    record.insert("is_self".into(), json!(is_self));
                    record.insert("type".into(), json!(state.entity_type));
                    if let Some(name) = entity_type::name(state.entity_type) {
                        record.insert("type_name".into(), json!(name));
                    }
                    record.insert(
                        "xyr".into(),
                        json!([f32_json(xyr[0]), f32_json(xyr[1]), f32_json(xyr[2])]),
                    );
                    record.insert("dxy".into(), Value::Array(dxy.into()));
                    record.insert("fresh_xyr".into(), json!(fresh_xyr));
                    record.insert("schema_xyr".into(), json!(raw.schema_xyr));
                    record.insert("packed_xyr".into(), json!(raw.packed_xyr));
                    if raw.has_schema && !raw.delta_fields.is_empty() {
                        record.insert("delta_fields".into(), Value::Object(raw.delta_fields));
                    }
                    if self.push_json(&Value::Object(record)) {
                        self.stats.deltas = self.stats.deltas.saturating_add(1);
                    }
                    self.tracked.insert(
                        id,
                        TrackedEntity {
                            generation: prev.generation,
                            entity_type: state.entity_type,
                            last_xyr: xyr,
                        },
                    );
                }
                maybe_prev => {
                    if let Some(prev) = maybe_prev {
                        let rm = json!({
                            "v": CAPTURE_VERSION,
                            "event": "remove",
                            "obs": obs,
                            "t": now,
                            "epoch": new_epoch,
                            "id": id,
                            "gen": prev.generation,
                            "is_self": is_self,
                            "type": prev.entity_type,
                            "type_name": entity_type::name(prev.entity_type),
                            "reason": "type_changed",
                            "last_xyr": [f32_json(prev.last_xyr[0]), f32_json(prev.last_xyr[1]), f32_json(prev.last_xyr[2])],
                        });
                        if self.push_json(&rm) {
                            self.stats.removes = self.stats.removes.saturating_add(1);
                        }
                    }
                    let generation = self.alloc_gen();
                    let record = json!({
                        "v": CAPTURE_VERSION,
                        "event": "spawn",
                        "obs": obs,
                        "t": now,
                        "epoch": new_epoch,
                        "id": id,
                        "gen": generation,
                        "is_self": is_self,
                        "initial": false,
                        "type": state.entity_type,
                        "type_name": entity_type::name(state.entity_type),
                        "fresh_xyr": fresh_xyr,
                        "schema_xyr": raw.schema_xyr,
                        "packed_xyr": raw.packed_xyr,
                        "fields": entity_fields_json(state),
                    });
                    if self.push_json(&record) {
                        self.stats.spawns = self.stats.spawns.saturating_add(1);
                    }
                    self.tracked.insert(
                        id,
                        TrackedEntity {
                            generation,
                            entity_type: state.entity_type,
                            last_xyr: xyr,
                        },
                    );
                }
            }
        }

        if pending.debug_count > 0 {
            self.push_json(&json!({
                "v": CAPTURE_VERSION,
                "event": "debug_objects",
                "obs": obs,
                "t": now,
                "epoch": new_epoch,
                "count": pending.debug_count,
            }));
        }
    }

    fn emit_context(
        &mut self,
        world: &World,
        ping_ms: f32,
        now: f64,
        has_map: bool,
        map_complete: bool,
        map_area_count: usize,
    ) {
        let epoch = world.motion_epoch();
        self.epoch = Some(epoch);
        self.context_emitted = true;

        let zone_count = world.area.zones.len();
        let zones_truncated = zone_count > MAX_ZONES_PER_CONTEXT;
        let zones: Vec<Value> = world
            .area
            .zones
            .iter()
            .take(MAX_ZONES_PER_CONTEXT)
            .map(zone_json)
            .collect();
        let wall_count = world
            .entities
            .iter()
            .filter(|e| e.state.entity_type == entity_type::WALL)
            .count();

        let area_fields = area_scalar_json(&world.area);
        self.push_json(&json!({
            "v": CAPTURE_VERSION,
            "event": "context",
            "t": now,
            "epoch": epoch,
            "self_id": world.self_id,
            "tick_rate": f32_json(world.tick_rate),
            "ping_ms": f32_json(ping_ms),
            "region": world.area.region_name,
            "area_number": world.area.number,
            "area_index": world.area.index,
            "area_name": world.area.name,
            "area_rect": [world.area.x, world.area.y, world.area.width, world.area.height],
            "area_fields": area_fields,
            "has_area": world.has_area(),
            "has_map": has_map,
            "map_complete": map_complete,
            "map_area_count": map_area_count,
            "wall_count": wall_count,
            "zone_count": zone_count,
            "zones_truncated": zones_truncated,
            "zones": zones,
        }));
    }

    fn emit_initial_snapshot(&mut self, world: &World, now: f64) {
        let epoch = world.motion_epoch();
        let total = world.entities.len();
        // Always include the local player first even if the room is crowded.
        let mut ordered: Vec<&Entity> = world.entities.iter().map(|e| &e.state).collect();
        ordered.sort_by_key(|e| (e.id != world.self_id, e.id));
        if total > MAX_INITIAL_SNAPSHOT_ENTITIES {
            self.push_json(&json!({
                "v": CAPTURE_VERSION,
                "event": "snapshot_truncated",
                "t": now,
                "epoch": epoch,
                "total": total,
                "limit": MAX_INITIAL_SNAPSHOT_ENTITIES,
            }));
        }
        for state in ordered.into_iter().take(MAX_INITIAL_SNAPSHOT_ENTITIES) {
            let generation = self.alloc_gen();
            let xyr = [state.x, state.y, state.radius];
            let record = json!({
                "v": CAPTURE_VERSION,
                "event": "spawn",
                "obs": 0,
                "t": now,
                "epoch": epoch,
                "id": state.id,
                "gen": generation,
                "is_self": state.id == world.self_id,
                "initial": true,
                "type": state.entity_type,
                "type_name": entity_type::name(state.entity_type),
                "fresh_xyr": [false, false, false],
                "schema_xyr": [false, false, false],
                "packed_xyr": [false, false, false],
                "fields": entity_fields_json(state),
            });
            if self.push_json(&record) {
                self.stats.spawns = self.stats.spawns.saturating_add(1);
            }
            self.tracked.insert(
                state.id,
                TrackedEntity {
                    generation,
                    entity_type: state.entity_type,
                    last_xyr: xyr,
                },
            );
        }
    }

    fn alloc_gen(&mut self) -> u64 {
        let generation = self.next_gen;
        self.next_gen = self.next_gen.saturating_add(1);
        generation
    }

    fn push_json(&mut self, value: &Value) -> bool {
        let Ok(encoded) = serde_json::to_vec(value) else {
            self.stats.dropped = self.stats.dropped.saturating_add(1);
            return false;
        };
        let needed = encoded.len().saturating_add(1);
        if self.buf.len().saturating_add(needed) > MAX_CAPTURE_BYTES {
            self.stats.dropped = self.stats.dropped.saturating_add(1);
            return false;
        }
        self.buf.extend_from_slice(&encoded);
        self.buf.push(b'\n');
        self.stats.bytes = self.buf.len();
        self.stats.records = self.stats.records.saturating_add(1);
        true
    }

    fn push_json_unbounded(&mut self, value: &Value) {
        if let Ok(encoded) = serde_json::to_vec(value) {
            self.buf.extend_from_slice(&encoded);
            self.buf.push(b'\n');
            self.stats.bytes = self.buf.len();
            self.stats.records = self.stats.records.saturating_add(1);
        }
    }
}

fn f32_json(v: f32) -> Value {
    if v.is_finite() {
        json!(v)
    } else if v.is_nan() {
        Value::String("NaN".into())
    } else if v.is_sign_positive() {
        Value::String("inf".into())
    } else {
        Value::String("-inf".into())
    }
}

fn ability_json(a: &Ability) -> Value {
    let mut map = Map::new();
    a.visit_present(|key, val| {
        // Omit verbose static ability description text to keep captures compact.
        if key == "description" {
            return;
        }
        insert_field(&mut map, key, val);
    });
    Value::Object(map)
}

fn effect_json(e: &Effect) -> Value {
    let mut map = Map::new();
    e.visit_present(|key, val| insert_field(&mut map, key, val));
    Value::Object(map)
}

fn zone_json(z: &Zone) -> Value {
    let mut map = Map::new();
    z.visit_present(|key, val| insert_field(&mut map, key, val));
    Value::Object(map)
}

fn area_scalar_json(a: &proto::Area) -> Value {
    let mut map = Map::new();
    a.visit_present(|key, val| {
        if !matches!(val, FieldValue::Zones(_)) {
            insert_field(&mut map, key, val);
        }
    });
    Value::Object(map)
}

fn entity_fields_json(e: &Entity) -> Value {
    let mut map = Map::new();
    merge_entity_fields_into(e, &mut map);
    Value::Object(map)
}

fn merge_entity_fields_into(e: &Entity, map: &mut Map<String, Value>) {
    e.visit_present(|key, val| {
        // Never record player usernames.
        if key == "name" {
            return;
        }
        insert_field(map, key, val);
    });
}

fn insert_field(map: &mut Map<String, Value>, key: &'static str, val: FieldValue<'_>) {
    match val {
        FieldValue::I32(v) => {
            map.insert(key.into(), json!(v));
        }
        FieldValue::U32(v) => {
            map.insert(key.into(), json!(v));
        }
        FieldValue::F32(v) => {
            map.insert(key.into(), f32_json(v));
        }
        FieldValue::Bool(v) => {
            map.insert(key.into(), json!(v));
        }
        FieldValue::Str(s) => {
            map.insert(key.into(), Value::String(s.to_owned()));
        }
        FieldValue::Enum { value, name } => {
            map.insert(key.into(), json!(value));
            if let Some(name) = name {
                map.insert(format!("{key}_name"), Value::String(name.to_owned()));
            }
        }
        FieldValue::F32Slice(slice) => {
            map.insert(
                key.into(),
                Value::Array(slice.iter().copied().map(f32_json).collect()),
            );
        }
        FieldValue::Ability(a) => {
            map.insert(key.into(), ability_json(a));
        }
        FieldValue::Effects(effects) => {
            map.insert(
                key.into(),
                Value::Array(effects.iter().map(effect_json).collect()),
            );
        }
        FieldValue::Zones(_) => {}
    }
}

fn write_capture_file(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Cannot create captures directory {}: {e}", dir.display()))?;
    let stem = format_utc_stamp(SystemTime::now());
    for attempt in 0..1000u32 {
        let filename = if attempt == 0 {
            format!("capture-{stem}.jsonl")
        } else {
            format!("capture-{stem}-{attempt}.jsonl")
        };
        let path = dir.join(filename);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes)
                    .map_err(|e| format!("Cannot write capture file {}: {e}", path.display()))?;
                file.flush()
                    .map_err(|e| format!("Cannot flush capture file {}: {e}", path.display()))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "Cannot create capture file {}: {e}",
                    path.display()
                ));
            }
        }
    }
    Err("Cannot allocate a unique capture filename".into())
}

fn format_utc_stamp(time: SystemTime) -> String {
    let dur = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = sod / 3_600;
    let min = (sod % 3_600) / 60;
    let sec = sod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}-{hour:02}{min:02}{sec:02}-{millis:03}")
}

/// Howard Hinnant's civil-from-days conversion (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = y + i64::from(m <= 2);
    (year, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{
        Area, Key, MouseDown, PackedUpdate, Zone, ability_type, effect_type, hero_type, zone_type,
    };

    fn parse_records(bytes: &[u8]) -> Vec<Value> {
        let text = std::str::from_utf8(bytes).expect("valid utf-8 jsonl");
        text.lines()
            .map(|line| serde_json::from_str(line).expect("valid json line"))
            .collect()
    }

    fn apply_with_capture(capture: &mut Capture, world: &mut World, mut frame: Frame, now: f64) {
        let pending = Capture::begin_frame(world, &frame);
        world.apply(&mut frame);
        capture.finish_frame(pending, world, &frame, 42.0, now);
    }

    fn make_player(id: i32, x: f32, y: f32) -> Entity {
        let mut e = Entity::default();
        e.id = id;
        e.entity_type = entity_type::PLAYER;
        e.hero_type = hero_type::SHADE;
        e.name = "SecretPlayerName".into();
        e.x = x;
        e.y = y;
        e.radius = 15.0;
        e.energy = 30.0;
        let mut ab = Ability::default();
        ab.ability_type = ability_type::VENGEANCE;
        ab.name = "Vengeance".into();
        ab.description = "Long static description that should be omitted".into();
        ab.level = 3;
        ab.cooldown = 1.5;
        for f in [
            Ability::FIELD_ABILITY_TYPE,
            Ability::FIELD_NAME,
            Ability::FIELD_DESCRIPTION,
            Ability::FIELD_LEVEL,
            Ability::FIELD_COOLDOWN,
        ] {
            ab.set(f);
        }
        e.ability_two = Some(Box::new(ab));
        let mut ef = Effect::default();
        ef.id = 7;
        ef.effect_type = effect_type::FLOW_EFFECT;
        ef.radius = 20.0;
        for f in [
            Effect::FIELD_ID,
            Effect::FIELD_EFFECT_TYPE,
            Effect::FIELD_RADIUS,
        ] {
            ef.set(f);
        }
        e.effects = vec![ef];
        for f in [
            Entity::FIELD_ID,
            Entity::FIELD_ENTITY_TYPE,
            Entity::FIELD_HERO_TYPE,
            Entity::FIELD_NAME,
            Entity::FIELD_X,
            Entity::FIELD_Y,
            Entity::FIELD_RADIUS,
            Entity::FIELD_ENERGY,
            Entity::FIELD_ABILITY_TWO,
            Entity::FIELD_EFFECTS,
        ] {
            e.set(f);
        }
        e
    }

    #[test]
    fn captures_initial_snapshot_redacts_names_and_saves_jsonl() {
        let mut world = World::default();
        let mut zone = Zone::default();
        zone.x = 0;
        zone.y = 0;
        zone.width = 500;
        zone.height = 400;
        zone.r#type = zone_type::ACTIVE_ZONE;
        zone.friction = 0.25;
        for f in [
            Zone::FIELD_X,
            Zone::FIELD_Y,
            Zone::FIELD_WIDTH,
            Zone::FIELD_HEIGHT,
            Zone::FIELD_TYPE,
            Zone::FIELD_FRICTION,
        ] {
            zone.set(f);
        }
        let mut area = Area::default();
        area.number = 2;
        area.region_name = "Central Core".into();
        area.width = 500;
        area.height = 400;
        area.zones = vec![zone];
        for f in [
            Area::FIELD_NUMBER,
            Area::FIELD_REGION_NAME,
            Area::FIELD_WIDTH,
            Area::FIELD_HEIGHT,
            Area::FIELD_ZONES,
        ] {
            area.set(f);
        }
        world.apply(&mut Frame {
            complete: true,
            has_self_id: true,
            self_id: 1,
            has_area: true,
            area,
            has_tick_rate: true,
            tick_rate: 60.0,
            entities: vec![make_player(1, 100.0, 200.0)],
            ..Default::default()
        });

        let mut capture = Capture::default();
        capture.start(&world, 25.0, 1.0);
        let dir = tempfile::tempdir().unwrap();
        let saved = capture
            .stop_and_save(dir.path(), 2.0, "user_disabled")
            .unwrap()
            .expect("capture file should be written");
        assert!(saved.path.exists());
        assert_eq!(saved.stats.spawns, 1);
        assert_eq!(saved.stats.dropped, 0);

        let raw = fs::read(&saved.path).unwrap();
        let text = String::from_utf8(raw.clone()).unwrap();
        assert!(
            !text.contains("SecretPlayerName"),
            "Entity.name must never be captured"
        );
        assert!(
            !text.contains("Long static description"),
            "Ability.description must be omitted"
        );

        let recs = parse_records(&raw);
        assert_eq!(recs[0]["event"], "meta");
        let ctx = recs.iter().find(|r| r["event"] == "context").unwrap();
        assert_eq!(ctx["region"], "Central Core");
        assert_eq!(ctx["tick_rate"], 60.0);
        assert_eq!(ctx["zones"][0]["type_name"], "ACTIVE_ZONE");
        assert_eq!(ctx["zones"][0]["friction"], 0.25);

        let spawn = recs.iter().find(|r| r["event"] == "spawn").unwrap();
        assert_eq!(spawn["initial"], true);
        assert_eq!(spawn["is_self"], true);
        assert_eq!(spawn["type_name"], "PLAYER");
        assert_eq!(spawn["fields"]["hero_type_name"], "SHADE");
        assert_eq!(
            spawn["fields"]["ability_two"]["ability_type_name"],
            "VENGEANCE"
        );
        assert_eq!(spawn["fields"]["ability_two"]["level"], 3);
        assert_eq!(
            spawn["fields"]["effects"][0]["effect_type_name"],
            "FLOW_EFFECT"
        );
        assert!(spawn["fields"].get("name").is_none());
        assert_eq!(recs.last().unwrap()["event"], "end");

        // Saving again while empty returns None.
        assert!(
            capture
                .stop_and_save(dir.path(), 3.0, "empty")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn tracks_fresh_schema_vs_packed_deltas_reused_ids_type_changes_and_resets() {
        let mut world = World::default();
        let mut capture = Capture::default();
        capture.start(&world, 10.0, 1.0);

        // Spawn enemy #10.
        let mut enemy = Entity::default();
        enemy.id = 10;
        enemy.entity_type = entity_type::NORMAL_ENEMY;
        enemy.x = 50.0;
        enemy.y = 60.0;
        enemy.radius = 20.0;
        enemy.speed = 120.0;
        for f in [
            Entity::FIELD_ID,
            Entity::FIELD_ENTITY_TYPE,
            Entity::FIELD_X,
            Entity::FIELD_Y,
            Entity::FIELD_RADIUS,
            Entity::FIELD_SPEED,
        ] {
            enemy.set(f);
        }
        apply_with_capture(
            &mut capture,
            &mut world,
            Frame {
                sequence: 1,
                has_server_time: true,
                server_time: 1000,
                has_self_id: true,
                self_id: 1,
                entities: vec![make_player(1, 10.0, 20.0), enemy],
                ..Default::default()
            },
            1.1,
        );

        // Packed-only X update on enemy #10.
        apply_with_capture(
            &mut capture,
            &mut world,
            Frame {
                sequence: 2,
                has_server_time: true,
                server_time: 1016,
                packed: vec![PackedUpdate {
                    id: 10,
                    has_x: true,
                    x: 55.0,
                    ..Default::default()
                }],
                ..Default::default()
            },
            1.12,
        );

        // Schema-only delta updating energy (x/y/radius NOT fresh!).
        let mut self_delta = Entity::default();
        self_delta.id = 1;
        self_delta.energy = 18.5;
        self_delta.set(Entity::FIELD_ID);
        self_delta.set(Entity::FIELD_ENERGY);
        apply_with_capture(
            &mut capture,
            &mut world,
            Frame {
                sequence: 3,
                has_server_time: true,
                server_time: 1033,
                entities: vec![self_delta],
                ..Default::default()
            },
            1.14,
        );

        // Type change on ID #10 should emit remove(type_changed) + new gen spawn.
        let mut morphed = Entity::default();
        morphed.id = 10;
        morphed.entity_type = entity_type::HOMING_ENEMY;
        morphed.x = 55.0;
        morphed.y = 60.0;
        for f in [
            Entity::FIELD_ID,
            Entity::FIELD_ENTITY_TYPE,
            Entity::FIELD_X,
            Entity::FIELD_Y,
        ] {
            morphed.set(f);
        }
        apply_with_capture(
            &mut capture,
            &mut world,
            Frame {
                sequence: 4,
                entities: vec![morphed],
                ..Default::default()
            },
            1.16,
        );

        // Explicit removal then reuse of ID #10.
        let mut rm = Entity::default();
        rm.id = 10;
        rm.removed = true;
        rm.set(Entity::FIELD_ID);
        rm.set(Entity::FIELD_REMOVED);
        apply_with_capture(
            &mut capture,
            &mut world,
            Frame {
                sequence: 5,
                entities: vec![rm],
                ..Default::default()
            },
            1.18,
        );

        // Accepted input recording excludes chat text.
        let mut payload = ClientPayload::default();
        let mut k = Key::default();
        k.key_event = key_event::KEY_DOWN;
        k.key_type = key_type::ABILITY_TWO_KEY;
        k.set(Key::FIELD_KEY_EVENT);
        k.set(Key::FIELD_KEY_TYPE);
        payload.keys = vec![k];
        payload.set(ClientPayload::FIELD_KEYS);
        let mut md = MouseDown::default();
        md.updated = true;
        md.x = 80;
        md.y = -40;
        for f in [
            MouseDown::FIELD_UPDATED,
            MouseDown::FIELD_X,
            MouseDown::FIELD_Y,
        ] {
            md.set(f);
        }
        payload.mouse_down = Some(Box::new(md));
        payload.set(ClientPayload::FIELD_MOUSE_DOWN);
        payload.message = "secret chat text".into();
        payload.set(ClientPayload::FIELD_MESSAGE);
        let prev = MovementInput::default();
        capture.record_input(&world, &payload, &prev, 9, 1.19);

        // Complete frame resets epoch and clears tracked entities.
        let mut respawn = Entity::default();
        respawn.id = 10;
        respawn.entity_type = entity_type::WALL;
        respawn.x = 0.0;
        respawn.y = 0.0;
        respawn.width = 40.0;
        respawn.height = 40.0;
        for f in [
            Entity::FIELD_ID,
            Entity::FIELD_ENTITY_TYPE,
            Entity::FIELD_X,
            Entity::FIELD_Y,
            Entity::FIELD_WIDTH,
            Entity::FIELD_HEIGHT,
        ] {
            respawn.set(f);
        }
        apply_with_capture(
            &mut capture,
            &mut world,
            Frame {
                sequence: 6,
                complete: true,
                entities: vec![respawn],
                ..Default::default()
            },
            1.2,
        );

        let text = String::from_utf8(capture.buf.clone()).unwrap();
        assert!(!text.contains("secret chat text"));
        assert!(!text.contains("SecretPlayerName"));

        let recs = parse_records(&capture.buf);
        let enemy_packed = recs
            .iter()
            .find(|r| r["event"] == "delta" && r["id"] == 10 && r["obs"] == 2)
            .unwrap();
        assert_eq!(enemy_packed["packed_xyr"], json!([true, false, false]));
        assert_eq!(enemy_packed["schema_xyr"], json!([false, false, false]));
        assert_eq!(enemy_packed["fresh_xyr"], json!([true, false, false]));
        assert_eq!(enemy_packed["dxy"], json!([5.0, 0.0]));
        assert!(enemy_packed.get("delta_fields").is_none());

        let self_energy = recs
            .iter()
            .find(|r| r["event"] == "delta" && r["id"] == 1 && r["obs"] == 3)
            .unwrap();
        assert_eq!(self_energy["fresh_xyr"], json!([false, false, false]));
        assert_eq!(self_energy["delta_fields"]["energy"], 18.5);
        assert!(self_energy["delta_fields"].get("x").is_none());
        assert!(self_energy["delta_fields"].get("speed").is_none());

        let type_change_rm = recs
            .iter()
            .find(|r| r["event"] == "remove" && r["id"] == 10 && r["reason"] == "type_changed")
            .unwrap();
        let gens: Vec<u64> = recs
            .iter()
            .filter(|r| r["event"] == "spawn" && r["id"] == 10)
            .map(|r| r["gen"].as_u64().unwrap())
            .collect();
        assert_eq!(
            gens.len(),
            3,
            "spawn, morph, and post-reset respawn each get unique gens"
        );
        assert!(gens[0] < gens[1] && gens[1] < gens[2]);
        assert_eq!(type_change_rm["gen"].as_u64().unwrap(), gens[0]);

        let input = recs.iter().find(|r| r["event"] == "input").unwrap();
        assert_eq!(input["seq"], 9);
        assert_eq!(input["has_message"], true);
        assert_eq!(input["keys"][0]["key_name"], "ABILITY_TWO_KEY");
        assert_eq!(input["keys"][0]["event_name"], "KEY_DOWN");
        assert_eq!(input["eff_mouse"], json!([80.0, -40.0]));
        assert_eq!(input["eff_mouse_active"], true);
        assert_eq!(input["eff_held_keys"], json!(["ABILITY_TWO_KEY"]));
        assert!(input["local_player"].get("name").is_none());

        let reset = recs.iter().find(|r| r["event"] == "reset").unwrap();
        assert_eq!(reset["reason"], "complete");
    }

    #[test]
    fn encodes_non_finite_floats_and_format_utc_stamp() {
        assert_eq!(f32_json(f32::NAN), json!("NaN"));
        assert_eq!(f32_json(f32::INFINITY), json!("inf"));
        assert_eq!(f32_json(f32::NEG_INFINITY), json!("-inf"));
        assert_eq!(format_utc_stamp(UNIX_EPOCH), "19700101-000000-000");
    }
}
