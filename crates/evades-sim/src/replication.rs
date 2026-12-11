//! Incremental per-view snapshots usable by network sessions and offline tests.
use crate::{
    proto::{Entity, Frame, PackedUpdate},
    simulation::{EntityId, Game},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Replica {
    previous: BTreeMap<i32, Entity>,
    identity: Option<(EntityId, String, i32)>,
}
impl Replica {
    pub fn frame(&mut self, sim: &impl Game, viewer: EntityId) -> Frame {
        let mut frame = sim.snapshot(viewer);
        let identity = (viewer, frame.area.region_name.clone(), frame.area.index);
        let current: BTreeMap<_, _> = frame.entities.iter().map(|e| (e.id, e.clone())).collect();
        if self.identity.as_ref() == Some(&identity) {
            // A repeated complete frame would invalidate client prediction
            // and destroy all entity history. Send ordinary updates/removals.
            frame.complete = false;
            frame.has_area = false;
            frame.area = Default::default();
            let mut xy = Vec::new();
            let mut xyr = Vec::new();
            frame.entities.retain(|e| {
                let Some(old) = self.previous.get(&e.id) else {
                    return true;
                };
                if e == old {
                    return false;
                }
                // Only use packed updates when all other schema fields,
                // including presence bits, are unchanged.
                let mut comparison = e.clone();
                comparison.x = old.x;
                comparison.y = old.y;
                comparison.radius = old.radius;
                if &comparison != old || !(0..=0xff_ffff).contains(&e.id) {
                    return true;
                }
                let radius_changed = e.radius != old.radius;
                let update = PackedUpdate {
                    id: e.id as u32,
                    has_x: true,
                    has_y: true,
                    has_radius: radius_changed,
                    x: e.x,
                    y: e.y,
                    radius: if radius_changed { e.radius } else { 0. },
                };
                if radius_changed {
                    xyr.push(update);
                } else {
                    xy.push(update);
                }
                false
            });
            xy.extend(xyr);
            frame.packed = xy;
            for &id in self.previous.keys().filter(|id| !current.contains_key(id)) {
                let mut e = Entity::default();
                e.id = id;
                e.removed = true;
                e.set(Entity::FIELD_ID);
                e.set(Entity::FIELD_REMOVED);
                frame.entities.push(e);
            }
        } else if self.identity.as_ref().is_none_or(|old| old.1 != identity.1) {
            if let Some(map) = sim.map(viewer) {
                frame.has_map = true;
                frame.map_complete = map.complete;
                frame.map = map.map.clone();
                frame.map_areas = map.areas.clone();
            }
        }
        self.previous = current;
        self.identity = Some(identity);
        frame
    }
}
