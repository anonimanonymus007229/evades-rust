//! Authoritative delta snapshots with dense local storage and independent presentation.
use crate::{
    movement::Motion,
    proto::{self, Area, ChatMessage, Entity, Map, Settings},
};
use std::collections::{HashMap, VecDeque};

#[derive(Debug)]
pub struct WorldEntity {
    pub state: Entity,
    pub prev: [f32; 3],
    pub curr: [f32; 3],
    pub since_update: f32,
    /// Radius deltas are sparse and must not restart when only position changes.
    pub since_radius_update: f32,
}
impl WorldEntity {
    /// Authoritative collision radius, falling back to the type's catalog default.
    /// Preserve invalid observations so planners cannot silently certify them.
    pub fn collision_radius(&self, default_radius: f32) -> f32 {
        let radius = self.state.radius;
        if radius > 0.0 || !radius.is_finite() || radius < 0.0 {
            radius
        } else {
            default_radius
        }
    }

    fn promote(&mut self, axes: [bool; 3]) {
        let values = [self.state.x, self.state.y, self.state.radius];
        for i in 0..3 {
            if axes[i] {
                self.prev[i] = self.curr[i];
                self.curr[i] = values[i];
                // A missing initial radius is represented by zero, not a
                // measured zero-size circle. Never animate out of that sentinel.
                if i == 2 && (!self.prev[i].is_finite() || self.prev[i] <= 0.) {
                    self.prev[i] = self.curr[i];
                }
            }
        }
        if axes[0] || axes[1] {
            self.since_update = 0.0;
        }
        if axes[2] {
            self.since_radius_update = 0.0;
        }
    }
}

#[derive(Debug)]
pub struct World {
    /// Storage order and IDs are indexed internally; insert/remove through apply/reset.
    pub entities: Vec<WorldEntity>,
    pub global_entities: Vec<Entity>,
    pub self_id: i32,
    pub area: Area,
    pub map: Map,
    pub settings: Settings,
    pub tick_rate: f32,
    pub spectating: bool,
    pub last_sequence: u32,
    pub time: f32,
    pub chats: VecDeque<ChatMessage>,
    index: HashMap<i32, usize>,
    global_index: HashMap<i32, usize>,
    has_self: bool,
    pub has_area: bool,
    has_map: bool,
    motion_epoch: u64,
    target: Option<Motion>,
    display: Option<Motion>,
}
impl Default for World {
    fn default() -> Self {
        Self {
            entities: Vec::new(),
            global_entities: Vec::new(),
            self_id: 0,
            area: Area::default(),
            map: Map::default(),
            settings: Settings::default(),
            tick_rate: 30.0,
            spectating: false,
            last_sequence: 0,
            time: 0.0,
            chats: VecDeque::new(),
            index: HashMap::new(),
            global_index: HashMap::new(),
            has_self: false,
            has_area: false,
            has_map: false,
            motion_epoch: 0,
            target: None,
            display: None,
        }
    }
}
impl World {
    pub fn own(&self) -> Option<&WorldEntity> {
        if !self.has_self {
            return None;
        }
        self.index.get(&self.self_id).map(|&i| &self.entities[i])
    }
    pub fn has_area(&self) -> bool {
        self.has_area
    }
    pub fn has_map(&self) -> bool {
        self.has_map
    }
    pub fn motion_epoch(&self) -> u64 {
        self.motion_epoch
    }
    pub fn prediction_target(&self) -> Option<Motion> {
        self.target
    }
    pub fn prediction_display(&self) -> Option<Motion> {
        self.display
    }
    pub fn clear_self_prediction(&mut self) {
        self.target = None;
        self.display = None;
    }
    pub fn invalidate_motion(&mut self) {
        self.motion_epoch = self.motion_epoch.wrapping_add(1);
        self.clear_self_prediction();
    }
    pub fn set_self_prediction(&mut self, target: Motion, display: Motion) {
        if self.own().is_some() {
            self.target = Some(target);
            self.display = Some(display);
        }
    }
    /// Connection reset, matching the source: retain settings, tick rate and chat history.
    pub fn reset(&mut self) {
        self.invalidate_motion();
        self.entities.clear();
        self.index.clear();
        self.global_entities.clear();
        self.global_index.clear();
        self.has_self = false;
        self.self_id = 0;
        self.has_area = false;
        self.has_map = false;
        self.area = Area::default();
        self.map = Map::default();
        self.spectating = false;
        self.time = 0.0;
    }
    /// Consumes entity payloads, not flags/timestamps needed by SelfPrediction::observe.
    pub fn apply(&mut self, frame: &mut proto::Frame) {
        self.clear_self_prediction();
        self.last_sequence = frame.sequence;
        self.spectating = frame.spectating;
        if frame.has_tick_rate && frame.tick_rate > 0.0 {
            self.tick_rate = frame.tick_rate;
        }
        if frame.complete || frame.reset {
            self.invalidate_motion();
            self.entities.clear();
            self.index.clear();
            self.global_entities.clear();
            self.global_index.clear();
            self.has_self = false;
            self.self_id = 0;
            if frame.complete {
                self.area = Area::default();
                self.has_area = false;
            }
        } else if frame.complete_global {
            self.global_entities.clear();
            self.global_index.clear();
        }
        if frame.has_self_id {
            self.self_id = frame.self_id as i32;
            self.has_self = true;
        }
        if frame.has_area {
            self.area.merge(std::mem::take(&mut frame.area));
            self.has_area = true;
        }
        if frame.has_map {
            let mut incoming = std::mem::take(&mut frame.map);
            if frame.map_complete || !self.has_map {
                self.map = incoming;
            } else {
                let zones = std::mem::take(&mut incoming.zones);
                let mut old = std::mem::take(&mut self.map.zones);
                self.map.merge(incoming);
                old.extend(zones);
                self.map.zones = old;
            }
            self.has_map = true;
        }
        if frame.has_settings {
            self.settings.merge(std::mem::take(&mut frame.settings));
        }
        for incoming in frame.entities.drain(..) {
            let id = incoming.id;
            if incoming.has(Entity::FIELD_REMOVED) && incoming.removed {
                if let Some(i) = self.index.remove(&id) {
                    self.entities.swap_remove(i);
                    if i < self.entities.len() {
                        self.index.insert(self.entities[i].state.id, i);
                    }
                }
            } else if let Some(&i) = self.index.get(&id) {
                let axes = [
                    incoming.has(Entity::FIELD_X),
                    incoming.has(Entity::FIELD_Y),
                    incoming.has(Entity::FIELD_RADIUS),
                ];
                self.entities[i].state.merge(incoming);
                self.entities[i].promote(axes);
            } else if incoming.has(Entity::FIELD_ENTITY_TYPE) {
                let pos = [incoming.x, incoming.y, incoming.radius];
                let mut state = incoming;
                state.set(Entity::FIELD_ID);
                self.index.insert(id, self.entities.len());
                self.entities.push(WorldEntity {
                    state,
                    prev: pos,
                    curr: pos,
                    since_update: 0.0,
                    since_radius_update: 0.0,
                });
            }
        }
        for incoming in frame.global_entities.drain(..) {
            let id = incoming.id;
            if incoming.has(Entity::FIELD_REMOVED) && incoming.removed {
                if let Some(i) = self.global_index.remove(&id) {
                    self.global_entities.swap_remove(i);
                    if i < self.global_entities.len() {
                        self.global_index.insert(self.global_entities[i].id, i);
                    }
                }
            } else if let Some(&i) = self.global_index.get(&id) {
                self.global_entities[i].merge(incoming);
            } else {
                self.global_index.insert(id, self.global_entities.len());
                self.global_entities.push(incoming);
            }
        }
        for update in frame.packed.drain(..) {
            if let Some(&i) = self.index.get(&(update.id as i32)) {
                let entity = &mut self.entities[i];
                if update.has_x {
                    entity.state.x = update.x;
                    entity.state.set(Entity::FIELD_X);
                }
                if update.has_y {
                    entity.state.y = update.y;
                    entity.state.set(Entity::FIELD_Y);
                }
                if update.has_radius {
                    entity.state.radius = update.radius;
                    entity.state.set(Entity::FIELD_RADIUS);
                }
                entity.promote([update.has_x, update.has_y, update.has_radius]);
            }
        }
        if frame.has_chat {
            self.chats.retain(|m| {
                !frame
                    .chat
                    .removed_senders
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(&m.sender))
            });
            self.chats.extend(frame.chat.messages.drain(..));
            while self.chats.len() > 200 {
                self.chats.pop_front();
            }
        }
    }
    pub fn tick(&mut self, dt: f32) {
        self.time += dt;
        for entity in &mut self.entities {
            entity.since_update += dt;
            entity.since_radius_update += dt;
        }
    }
    pub fn entity_pos(&self, entity: &WorldEntity, interpolate: bool) -> [f32; 3] {
        if self.has_self
            && entity.state.id == self.self_id
            && let Some(display) = self.display
        {
            return [display.x as f32, display.y as f32, entity.curr[2]];
        }
        if !interpolate {
            return entity.curr;
        }
        std::array::from_fn(|i| {
            let elapsed = if i == 2 {
                entity.since_radius_update
            } else {
                entity.since_update
            };
            let alpha = if self.tick_rate > 0.0 {
                (elapsed * self.tick_rate).clamp(0.0, 1.0)
            } else {
                1.0
            };
            entity.prev[i] + (entity.curr[i] - entity.prev[i]) * alpha
        })
    }
}
