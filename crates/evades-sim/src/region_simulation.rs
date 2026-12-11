//! Multi-area deterministic game state. Area-local mechanics are stepped by
//! Simulation; transfers preserve the player and discard area-local shots.
use crate::{
    proto::{BinaryMap, ClientPayload, Entity, Frame, Map, Zone, zone_type},
    regions::{Catalog, Region},
    simulation::{EntityId, Game, Simulation, TICK_RATE},
};
use std::collections::{BTreeMap, BTreeSet};

// Stable player IDs in a disjoint positive 24-bit range; area-local entity IDs
// may repeat in other areas, whose complete frame resets the observation.
pub(crate) const PLAYER_ID_START: i32 = 1 << 23;
const PLAYER_ID_END: i32 = 1 << 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionEvent {
    Transfer {
        player: EntityId,
        from: usize,
        to: usize,
    },
    Victory(EntityId),
    PortalBlocked {
        player: EntityId,
        region: usize,
        area: usize,
    },
    MissingRegionPortal {
        player: EntityId,
        region: &'static str,
    },
    RegionTransfer {
        player: EntityId,
        from: usize,
        to: usize,
    },
}
pub struct RegionSimulation {
    regions: Vec<(Region, [f64; 2])>,
    start: usize,
    seed: u64,
    tick: u64,
    next_player: EntityId,
    arenas: BTreeMap<(usize, usize), Simulation>,
    locations: BTreeMap<EntityId, (usize, usize)>,
    portal_latch: BTreeSet<EntityId>,
    completed: BTreeSet<EntityId>,
    visited: BTreeMap<EntityId, BTreeSet<(usize, usize)>>,
    events: Vec<RegionEvent>,
    maps: BTreeMap<usize, BinaryMap>,
    // Small generation counters survive unloading; no entity state does.
    generations: BTreeMap<(usize, usize), u64>,
    spawn: [f32; 2],
    warp_serial: u64,
}
fn seed_for(seed: u64, area: usize) -> u64 {
    let mut x = seed.wrapping_add((area as u64).wrapping_mul(0x9e3779b97f4a7c15));
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn overlap(z: &Zone, p: [f32; 2], r: f32) -> bool {
    z.width > 0
        && z.height > 0
        && (p[0] - p[0].clamp(z.x as f32, z.x as f32 + z.width as f32))
            .hypot(p[1] - p[1].clamp(z.y as f32, z.y as f32 + z.height as f32))
            < r
}
fn inside(rect: [f64; 4], p: [f32; 2]) -> bool {
    p[0] as f64 >= rect[0]
        && p[1] as f64 >= rect[1]
        && (p[0] as f64) < rect[0] + rect[2]
        && (p[1] as f64) < rect[1] + rect[3]
}
/// Official region order supplied by the project owner, moving upward.
/// Names missing from the imported catalog remain explicit destinations.
pub const UPWARD_RING: &[&str] = &[
    "Central Core",
    "Sparkling Shrine",
    "Ancient Abyss",
    "Terrifying Temple",
    "Withering Wasteland",
    "Infinite Inferno",
    "Cyber Castle",
    "Grand Garden",
    "Burning Bunker",
    "Magnetic Monopole",
    "Toxic Territory",
    "Restless Ridge",
    "Frozen Fjord",
    "Ominous Occult",
    "Monumental Migration",
    "Quiet Quarry",
    "Dangerous District",
    "Endless Echo",
    "Elite Expanse",
    "Humongous Hollow",
    "Vicious Valley",
    "Glacial Gorge",
    "Wacky Wonderland",
    "Peculiar Pyramid",
    "Haunted Halls",
];
fn ring_destination(region: &str, up: bool) -> Option<&'static str> {
    let index = UPWARD_RING
        .iter()
        .position(|name| name.eq_ignore_ascii_case(region))?;
    Some(UPWARD_RING[(index + if up { 1 } else { UPWARD_RING.len() - 1 }) % UPWARD_RING.len()])
}
/// The vertical orientation is determined by the zone geometry, not the
/// legacy translation vector (which may wrap across the old world layout).
fn vertical_portal(rect: [f64; 4], z: &Zone) -> Option<bool> {
    if z.width <= z.height || z.width <= 0 || z.height <= 0 {
        return None;
    }
    let top = (f64::from(z.y) - rect[1]).abs();
    let bottom = (f64::from(z.y) + f64::from(z.height) - rect[1] - rect[3]).abs();
    if top < 1e-6 && top < bottom {
        Some(true)
    } else if bottom < 1e-6 && bottom < top {
        Some(false)
    } else {
        None
    }
}
fn ring_arrival(
    source: &Zone,
    p: [f32; 2],
    destination: &Region,
    up: bool,
    radius: f32,
) -> Result<[f32; 2], String> {
    let area = destination.protocol_area(0)?;
    let rect = destination.areas[0].rect;
    let portal = area
        .zones
        .iter()
        .find(|z| z.r#type == zone_type::TELEPORT_ZONE && vertical_portal(rect, z) == Some(!up))
        .ok_or("destination has no reciprocal vertical portal")?;
    let fraction = ((p[0] - source.x as f32) / source.width as f32).clamp(0., 1.);
    // Spawn on the receiving portal. The shared portal latch prevents
    // immediate bounce-back until the player leaves it.
    let x = portal.x as f32 + fraction * portal.width as f32;
    let inset = radius.min(portal.height as f32 / 2.);
    let y = if up {
        portal.y as f32 + inset
    } else {
        portal.y as f32 + portal.height as f32 - inset
    };
    Ok([x, y])
}
// Ravel main.js world placements for lateral portals and legacy maps.
// Keep order for nearest-world ties. Different layouts are separate networks.
const MAIN: &[(&str, [f64; 2])] = &[
    ("centralCore", [0., 0.]),
    ("hauntedHalls", [0., 2560.]),
    ("peculiarPyramid", [0., 5120.]),
    ("wackyWonderland", [0., 16800.]),
    ("glacialGorge", [0., 18240.]),
    ("viciousValley", [0., 19680.]),
    ("humongousHollow", [0., 21120.]),
    ("eliteExpanse", [0., 22560.]),
    ("centralCoreHard", [0., 24000.]),
    ("dangerousDistrict", [0., 25440.]),
    ("quietQuarry", [0., 26880.]),
    ("monumentalMigration", [0., 28320.]),
    ("ominousOccult", [0., 29760.]),
    ("viciousValleyHard", [0., 31040.]),
    ("frozenFjord", [0., 32480.]),
    ("restlessRidge", [-1952., 46880.]),
    ("toxicTerritory", [-1952., 43680.]),
    ("magnetic_monopole", [-1952., 44800.]),
    ("assorted_alcove", [-1952., 46080.]),
    ("stellarSquare", [-1952., -480.]),
    ("magnetic_monopole_hard", [92748., 44800.]),
];
fn distance_to(rect: [f64; 4], p: [f64; 2]) -> f64 {
    (p[0] - p[0].clamp(rect[0], rect[0] + rect[2]))
        .hypot(p[1] - p[1].clamp(rect[1], rect[1] + rect[3]))
}
fn geometry_map(region: &Region) -> Result<BinaryMap, String> {
    if region.areas.is_empty() {
        return Err("empty region".into());
    }
    let areas = (0..region.areas.len())
        .map(|i| region.protocol_area(i))
        .collect::<Result<Vec<_>, _>>()?;
    let mut map = Map::default();
    map.x = areas.iter().map(|a| a.x).min().unwrap();
    map.y = areas.iter().map(|a| a.y).min().unwrap();
    let right = areas
        .iter()
        .map(|a| i64::from(a.x) + i64::from(a.width))
        .max()
        .unwrap();
    let bottom = areas
        .iter()
        .map(|a| i64::from(a.y) + i64::from(a.height))
        .max()
        .unwrap();
    map.width = i32::try_from(right - i64::from(map.x)).map_err(|_| "region map width overflow")?;
    map.height =
        i32::try_from(bottom - i64::from(map.y)).map_err(|_| "region map height overflow")?;
    map.zones = areas.iter().flat_map(|a| a.zones.iter().cloned()).collect();
    for f in [
        Map::FIELD_X,
        Map::FIELD_Y,
        Map::FIELD_WIDTH,
        Map::FIELD_HEIGHT,
        Map::FIELD_ZONES,
    ] {
        map.set(f);
    }
    Ok(BinaryMap {
        map,
        areas,
        complete: true,
    })
}
impl RegionSimulation {
    /// Validate the selected starting region. Linked regions validate each arena
    /// before entry; an unsupported destination never becomes an empty arena.
    pub fn new(region: &Region, seed: u64) -> Result<Self, String> {
        // Validate the starting arena now. Later arenas are validated lazily
        // before admission, rather than making an entire region unjoinable.
        let spawn = Simulation::from_region(region, 0, seed_for(seed, 0))?.default_spawn();
        let catalog = Catalog::load()?;
        let mut regions = Vec::new();
        if MAIN
            .iter()
            .any(|(key, _)| catalog.region(key).is_some_and(|r| r.name == region.name))
        {
            for (key, offset) in MAIN {
                let r = catalog.region(key).ok_or("missing linked region")?;
                regions.push((
                    if r.name == region.name {
                        region.clone()
                    } else {
                        r.clone()
                    },
                    *offset,
                ));
            }
        } else {
            regions.push((region.clone(), [0., 0.]));
        }
        let start = regions
            .iter()
            .position(|(r, _)| r.name == region.name)
            .ok_or("missing start region")?;
        // New maps can be added to the catalog without editing legacy offsets.
        // The ordered ring resolves by name, not world coordinates.
        for name in UPWARD_RING
            .iter()
            .filter(|_| ring_destination(&region.name, true).is_some())
        {
            if !regions
                .iter()
                .any(|(r, _)| r.name.eq_ignore_ascii_case(name))
            {
                if let Some(r) = catalog.region(name) {
                    regions.push((r.clone(), [0., 0.]));
                }
            }
        }
        for r in catalog
            .regions
            .values()
            .filter(|r| r.authored_origin().is_some())
        {
            if !regions.iter().any(|(existing, _)| existing.name == r.name) {
                regions.push((r.clone(), [0., 0.]));
            }
        }
        let result = Self {
            regions,
            start,
            seed,
            tick: 0,
            next_player: PLAYER_ID_START,
            arenas: BTreeMap::new(),
            locations: BTreeMap::new(),
            portal_latch: BTreeSet::new(),
            completed: BTreeSet::new(),
            visited: BTreeMap::new(),
            events: Vec::new(),
            maps: BTreeMap::new(),
            generations: BTreeMap::new(),
            spawn,
            warp_serial: 0,
        };
        Ok(result)
    }
    fn load(&mut self, key: (usize, usize)) -> Result<(), String> {
        if !self.arenas.contains_key(&key) {
            let (region, _) = self.regions.get(key.0).ok_or("unknown region")?;
            let seed = if key.0 == self.start {
                self.seed
            } else {
                seed_for(self.seed, key.0 + 1)
            };
            let generation = self.generations.get(&key).copied().unwrap_or(0);
            let base = seed_for(seed, key.1);
            let load_seed = if generation == 0 {
                base
            } else {
                seed_for(base, generation as usize)
            };
            let mut arena = Simulation::from_region(region, key.1, load_seed)?;
            if !self.maps.contains_key(&key.0) {
                self.maps.insert(key.0, geometry_map(region)?);
            }
            arena.tick = self.tick;
            self.arenas.insert(key, arena);
            self.generations.insert(key, generation.saturating_add(1));
        }
        Ok(())
    }
    fn unload_empty(&mut self) {
        self.arenas.retain(|_, arena| !arena.players.is_empty());
        self.maps
            .retain(|region, _| self.arenas.keys().any(|key| key.0 == *region));
    }
    pub fn loaded_area_count(&self) -> usize {
        self.arenas.len()
    }
    pub fn area_index(&self, id: EntityId) -> Option<usize> {
        self.locations.get(&id).map(|key| key.1)
    }
    pub fn region_name(&self, id: EntityId) -> Option<&str> {
        self.locations
            .get(&id)
            .map(|key| self.regions[key.0].0.name.as_str())
    }
    pub fn stop_input(&mut self, id: EntityId) {
        if let Some(key) = self.locations.get(&id) {
            self.arenas.get_mut(key).unwrap().stop_input(id);
        }
    }
    pub fn warp(&mut self, id: EntityId, query: &str) -> Result<String, String> {
        let from = *self.locations.get(&id).ok_or("No active player")?;
        let catalog = Catalog::load()?;
        let query = query.trim().trim_matches('"');
        if query.is_empty() {
            return Err("Usage: /warp <region/random>".into());
        }
        let normalize = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let initials = |s: &str| {
            s.split_whitespace()
                .filter_map(|w| w.chars().next())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        // Common game abbreviations take precedence over legacy/custom
        // maps with identical initials (e.g. Crowded Cavern).
        let q = match normalize(query).as_str() {
            "cc" => normalize("Central Core"),
            "ww" => normalize("Wacky Wonderland"),
            "cyc" => normalize("Cyber Castle"),
            "www" => normalize("Withering Wasteland"),
            "ss" => normalize("Stellar Square"),
            "sps" => normalize("Sparkling Shrine"),
            other => other.to_owned(),
        };
        let mut candidates: Vec<_> = catalog
            .regions
            .values()
            .filter(|r| r.name != "Missing Map")
            .collect();
        if q == "random" {
            self.warp_serial = self.warp_serial.wrapping_add(1);
            let start =
                (seed_for(self.seed, self.warp_serial as usize) % candidates.len() as u64) as usize;
            candidates.rotate_left(start);
        } else {
            if let Some(name) = UPWARD_RING.iter().find(|name| normalize(name) == q) {
                if catalog.region(name).is_none() {
                    return Err(format!("Map unavailable: {name}"));
                }
            }
            let exact: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|r| normalize(&r.name) == q)
                .collect();
            if !exact.is_empty() {
                candidates = exact;
            } else {
                candidates.retain(|r| initials(&r.name) == q);
            }
            if candidates.len() > 1 {
                return Err(format!(
                    "Ambiguous region: {}",
                    candidates
                        .iter()
                        .map(|r| r.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if candidates.is_empty() {
                let missing = UPWARD_RING
                    .iter()
                    .find(|n| normalize(n) == q || initials(n) == q);
                return Err(missing.map_or_else(
                    || "Unknown region".into(),
                    |n| format!("Map unavailable: {n}"),
                ));
            }
        }
        let mut error = "No available region".to_string();
        for region in candidates {
            let world =
                if let Some(i) = self.regions.iter().position(|(r, _)| r.name == region.name) {
                    i
                } else {
                    let offset = MAIN
                        .iter()
                        .find(|(key, _)| catalog.region(key).is_some_and(|r| r.name == region.name))
                        .map_or([0., 0.], |(_, o)| *o);
                    self.regions.push((region.clone(), offset));
                    self.regions.len() - 1
                };
            if ring_destination(&region.name, true).is_some()
                || MAIN
                    .iter()
                    .any(|(key, _)| catalog.region(key).is_some_and(|r| r.name == region.name))
            {
                for (key, offset) in MAIN {
                    if let Some(r) = catalog.region(key) {
                        if !self
                            .regions
                            .iter()
                            .any(|(existing, _)| existing.name == r.name)
                        {
                            self.regions.push((r.clone(), *offset));
                        }
                    }
                }
                for name in UPWARD_RING {
                    if let Some(r) = catalog.region(name) {
                        if !self
                            .regions
                            .iter()
                            .any(|(existing, _)| existing.name == r.name)
                        {
                            self.regions.push((r.clone(), [0., 0.]));
                        }
                    }
                }
            }
            let to = (world, 0);
            if let Err(e) = self.load(to) {
                error = e;
                continue;
            }
            let position = self.arenas[&to].default_spawn();
            let mut player = self
                .arenas
                .get_mut(&from)
                .unwrap()
                .take_player(id)
                .expect("warp source");
            player.clear_void();

            self.arenas
                .get_mut(&to)
                .unwrap()
                .insert_player(id, player, position);
            self.arenas.get_mut(&to).unwrap().stop_input(id);
            self.locations.insert(id, to);
            self.visited.entry(id).or_default().insert(to);
            self.portal_latch.remove(&id);
            self.completed.remove(&id);
            self.unload_empty();
            return Ok(region.name.clone());
        }
        Err(error)
    }
    pub fn completed(&self, id: EntityId) -> bool {
        self.completed.contains(&id)
    }
    pub fn events(&self) -> &[RegionEvent] {
        &self.events
    }
    pub fn is_alive(&self, id: EntityId) -> bool {
        self.locations
            .get(&id)
            .and_then(|i| self.arenas.get(i))
            .is_some_and(|a| a.is_alive(id))
    }
    pub fn set_ability_level(
        &mut self,
        id: EntityId,
        slot: usize,
        level: i32,
    ) -> Result<(), String> {
        let index = *self.locations.get(&id).ok_or("unknown player")?;
        self.arenas
            .get_mut(&index)
            .unwrap()
            .set_ability_level(id, slot, level)
    }
    pub fn spawn_at(
        &mut self,
        index: usize,
        hero: i32,
        name: &str,
        position: [f32; 2],
    ) -> Result<EntityId, String> {
        if self.next_player >= PLAYER_ID_END {
            return Err("region player ID space exhausted".into());
        }
        let key = (self.start, index);
        self.load(key)?;
        let arena = self.arenas.get_mut(&key).unwrap();
        let temp = match arena.spawn_player(hero, name, position) {
            Ok(id) => id,
            Err(error) => {
                self.unload_empty();
                return Err(error);
            }
        };
        let player = arena.take_player(temp).expect("just spawned");
        let id = self.next_player;
        self.next_player += 1;
        arena.insert_player(id, player, position);
        self.locations.insert(id, key);
        self.visited.entry(id).or_default().insert(key);
        Ok(id)
    }
    pub fn default_spawn(&self) -> [f32; 2] {
        self.spawn
    }
    pub fn spawn_player(
        &mut self,
        hero: i32,
        name: &str,
        position: [f32; 2],
    ) -> Result<EntityId, String> {
        self.spawn_at(0, hero, name, position)
    }
    pub fn remove_player(&mut self, id: EntityId) {
        if let Some(index) = self.locations.remove(&id) {
            self.arenas.get_mut(&index).unwrap().remove_player(id);
        }
        self.portal_latch.remove(&id);
        self.completed.remove(&id);
        self.visited.remove(&id);
        self.unload_empty();
    }
    pub fn apply_input(&mut self, id: EntityId, command: &ClientPayload) -> Result<(), String> {
        let i = *self.locations.get(&id).ok_or("unknown player")?;
        self.arenas.get_mut(&i).unwrap().apply_input(id, command)
    }
    pub fn snapshot(&self, id: EntityId) -> Frame {
        let index = self.locations.get(&id).copied().unwrap_or((self.start, 0));
        let mut frame = if let Some(arena) = self.arenas.get(&index) {
            arena.snapshot(id)
        } else {
            Frame {
                complete: true,
                has_tick_rate: true,
                tick_rate: TICK_RATE as f32,
                ..Default::default()
            }
        };
        frame.complete_global = true;
        frame.global_entities = self
            .locations
            .iter()
            .filter_map(|(&player, &area)| {
                let p = self.arenas.get(&area)?.player(player)?;
                let mut e = p.clone();
                e.area_number = (area.1 + 1) as i32;
                e.region_name = self.regions[area.0].0.name.clone();
                e.set(Entity::FIELD_REGION_NAME);
                e.set(Entity::FIELD_AREA_NUMBER);
                Some(e)
            })
            .collect();
        frame.server_time =
            ((self.tick as u128 * 1000 / TICK_RATE as u128) & u32::MAX as u128) as u32;
        frame
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn step(&mut self) -> Result<(), String> {
        self.tick = self.tick.saturating_add(1);
        self.events.clear();
        // Only occupied areas exist between ticks. A reloaded area receives
        // a fresh deterministic seed, independent of the host clock.
        for arena in self.arenas.values_mut() {
            if !arena.players.is_empty() {
                arena.tick = self.tick - 1;
                arena.step();
            }
        }
        // Scripted Void transitions precede ordinary portals and also run for
        // downed exiles. Resolve the importer-preserved authored destination.
        let scripted: Vec<_> = self
            .locations
            .iter()
            .filter_map(|(&id, &from)| {
                let p = self.arenas.get(&from)?.players.get(&id)?;
                if !p.void_pending {
                    return None;
                }
                let rule = &self.regions[from.0].0.areas[from.1].properties["void_destination"];
                let name = rule["region"].as_str()?;
                let to_region = self.regions.iter().position(|(r, _)| r.name == name)?;
                let to_index = usize::try_from(rule["index"].as_u64()?).ok()?;
                self.regions[to_region].0.areas.get(to_index)?;
                let returning = rule["returning"].as_bool()?;
                Some((
                    id,
                    from,
                    (to_region, to_index),
                    returning,
                    [p.state.x, p.state.y],
                ))
            })
            .collect();
        for (id, from, to, returning, position) in scripted {
            if self.load(to).is_err() {
                if self.portal_latch.insert(id) {
                    self.events.push(RegionEvent::PortalBlocked {
                        player: id,
                        region: to.0,
                        area: to.1,
                    });
                }
                continue;
            }
            let mut player = self
                .arenas
                .get_mut(&from)
                .unwrap()
                .take_player(id)
                .expect("void source");
            let target = if returning {
                let from_origin = self.regions[from.0].0.authored_origin().unwrap_or([0., 0.]);
                let to_origin = self.regions[to.0].0.authored_origin().unwrap_or([0., 0.]);
                let [x, y, w, h] = self.regions[to.0].0.areas[to.1].rect.map(|v| v as f32);
                let r = player.state.radius;
                [
                    (position[0] + (from_origin[0] - to_origin[0]) as f32).clamp(x + r, x + w - r),
                    (position[1] + (from_origin[1] - to_origin[1] - 1440.) as f32)
                        .clamp(y + r, y + h - r),
                ]
            } else {
                self.arenas[&to].default_spawn()
            };
            player.clear_void();
            player.void_exiled = !returning;
            if self.visited.entry(id).or_default().insert(to) {
                crate::progression::grant_experience(
                    &mut player.state,
                    self.regions[to.0].0.discovery_experience(to.1),
                );
            }
            self.arenas
                .get_mut(&to)
                .unwrap()
                .insert_player(id, player, target);
            self.locations.insert(id, to);
            self.portal_latch.insert(id);
            self.completed.remove(&id);
            self.events.push(RegionEvent::RegionTransfer {
                player: id,
                from: from.0,
                to: to.0,
            });
        }
        let mut transfers = Vec::new();
        for (&id, &index) in &self.locations {
            let arena = &self.arenas[&index];
            let player = arena.player(id).expect("location must own player");
            if player.death_timer >= 0. || arena.players[&id].void_pending {
                continue;
            }
            let p = [player.x, player.y];
            if arena
                .area()
                .zones
                .iter()
                .any(|z| z.r#type == zone_type::VICTORY_ZONE && overlap(z, p, player.radius))
                && self.completed.insert(id)
            {
                self.events.push(RegionEvent::Victory(id));
            }
            let (region, offset) = &self.regions[index.0];
            let exiled = arena.players[&id].void_exiled;
            let eligible = |zi: usize| {
                let requirements = &region.areas[index.1].zones[zi].properties["requirements"];
                requirements.as_array().is_none_or(|rs| {
                    rs.iter().all(|r| match r.as_str() {
                        Some("void_locked") => {
                            region.properties["void_realm"].as_bool() == Some(true) && !exiled
                        }
                        Some("crystal") => player.crystal,
                        Some("amulet") => player.ghost,
                        Some("mystery_keycard") => {
                            let bits = arena.players[&id].defeated_bosses;
                            if region.name == "Cyber Castle Hard" {
                                bits & 0x7e0 == 0x7e0
                            } else {
                                bits & 0xf == 0xf
                            }
                        }
                        Some(req)
                            if crate::boss::gate(req, arena.players[&id].defeated_bosses)
                                .is_some() =>
                        {
                            crate::boss::gate(req, arena.players[&id].defeated_bosses).unwrap()
                        }
                        _ => false,
                    })
                })
            };
            let touching = |z: &crate::proto::Zone| {
                matches!(z.r#type, zone_type::EXIT_ZONE | zone_type::TELEPORT_ZONE)
                    && overlap(z, p, player.radius)
            };
            let exit = arena
                .area()
                .zones
                .iter()
                .enumerate()
                .find(|(zi, z)| touching(z) && eligible(*zi));
            if let Some((zone_index, exit)) = exit {
                if self.portal_latch.contains(&id) {
                    continue;
                }
                let local = [
                    p[0] + exit.translate_x as f32,
                    p[1] + exit.translate_y as f32,
                ];
                let source = &region.areas[index.1].zones[zone_index];
                let ring = (index.1 == 0 && exit.r#type == zone_type::TELEPORT_ZONE)
                    .then(|| vertical_portal(region.areas[index.1].rect, exit))
                    .flatten()
                    .and_then(|up| ring_destination(&region.name, up).map(|name| (up, name)));
                let (to, target) = if let Some(dest) = source.destination.filter(|_| ring.is_none())
                {
                    let mut matches = self
                        .regions
                        .iter()
                        .enumerate()
                        .filter_map(|(ri, (r, _))| {
                            let origin = r.authored_origin()?;
                            let local =
                                [(dest[0] - origin[0]) as f32, (dest[1] - origin[1]) as f32];
                            let ai = r.areas.iter().position(|a| inside(a.rect, local))?;
                            Some(((ri, ai), local))
                        })
                        .filter(|(key, _)| *key != index)
                        .collect::<Vec<_>>();
                    if matches.iter().any(|(key, _)| key.0 == index.0) {
                        matches.retain(|(key, _)| key.0 == index.0);
                    }
                    let Some(found) = (matches.len() == 1).then(|| matches[0]) else {
                        if self.portal_latch.insert(id) {
                            self.events.push(RegionEvent::PortalBlocked {
                                player: id,
                                region: index.0,
                                area: index.1,
                            });
                        }
                        continue;
                    };
                    found
                } else if exit.r#type == zone_type::EXIT_ZONE {
                    let Some((area, _)) = region
                        .areas
                        .iter()
                        .enumerate()
                        .find(|(i, a)| *i != index.1 && inside(a.rect, local))
                    else {
                        continue;
                    };
                    ((index.0, area), local)
                } else if let Some((up, name)) = ring {
                    let Some(world) = self
                        .regions
                        .iter()
                        .position(|(r, _)| r.name.eq_ignore_ascii_case(name))
                    else {
                        if self.portal_latch.insert(id) {
                            self.events.push(RegionEvent::MissingRegionPortal {
                                player: id,
                                region: name,
                            });
                        }
                        continue;
                    };
                    let dest =
                        match ring_arrival(exit, p, &self.regions[world].0, up, player.radius) {
                            Ok(dest) => dest,
                            Err(_) => {
                                if self.portal_latch.insert(id) {
                                    self.events.push(RegionEvent::PortalBlocked {
                                        player: id,
                                        region: world,
                                        area: 0,
                                    });
                                }
                                continue;
                            }
                        };
                    ((world, 0), dest)
                } else {
                    let legacy = |name: &str| {
                        self.regions.iter().any(|(r, o)| {
                            r.name == name && (name == "Central Core" || *o != [0., 0.])
                        })
                    };
                    if self.regions.len() == 1 || !legacy(&region.name) {
                        continue;
                    }
                    let global = [
                        f64::from(local[0]) + offset[0],
                        f64::from(local[1]) + offset[1],
                    ];
                    let Some((world, (_, dest_offset))) = self
                        .regions
                        .iter()
                        .enumerate()
                        .filter(|(_, (r, _))| legacy(&r.name))
                        .min_by(|(_, (a, ao)), (_, (b, bo))| {
                            let dist = |r: &Region, o: &[f64; 2]| {
                                let [x, y, w, h] = r.areas[0].rect;
                                distance_to([x + o[0], y + o[1], w, h], global)
                            };
                            dist(a, ao).total_cmp(&dist(b, bo))
                        })
                    else {
                        continue;
                    };
                    if world == index.0 {
                        continue;
                    }
                    let dest = [
                        (global[0] - dest_offset[0]) as f32,
                        (global[1] - dest_offset[1]) as f32,
                    ];
                    ((world, 0), dest)
                };
                let [x, y, w, h] = self.regions[to.0].0.areas[to.1].rect.map(|v| v as f32);
                let r = player.radius;
                if w > 2. * r && h > 2. * r {
                    transfers.push((
                        id,
                        index,
                        to,
                        [
                            target[0].clamp(x + r, x + w - r),
                            target[1].clamp(y + r, y + h - r),
                        ],
                    ));
                }
            } else if arena.area().zones.iter().any(touching) {
                if self.portal_latch.insert(id) {
                    self.events.push(RegionEvent::PortalBlocked {
                        player: id,
                        region: index.0,
                        area: index.1,
                    });
                }
            } else {
                self.portal_latch.remove(&id);
            }
        }
        for (id, from, to, target) in transfers {
            if self.load(to).is_err() {
                // Do not disconnect every session on an unsupported destination.
                if self.portal_latch.insert(id) {
                    self.events.push(RegionEvent::PortalBlocked {
                        player: id,
                        region: to.0,
                        area: to.1,
                    });
                }
                continue;
            }
            let mut player = self
                .arenas
                .get_mut(&from)
                .unwrap()
                .take_player(id)
                .expect("transfer source");
            if self.regions[to.0].0.areas[to.1].properties["void_destination"]["returning"]
                .as_bool()
                != Some(true)
            {
                player.clear_void();
            }
            if self.visited.entry(id).or_default().insert(to) {
                let xp = self.regions[to.0].0.discovery_experience(to.1);
                crate::progression::grant_experience(&mut player.state, xp);
            }
            self.arenas
                .get_mut(&to)
                .unwrap()
                .insert_player(id, player, target);
            self.locations.insert(id, to);
            self.portal_latch.insert(id);
            if from.0 == to.0 {
                self.events.push(RegionEvent::Transfer {
                    player: id,
                    from: from.1,
                    to: to.1,
                });
            } else {
                self.completed.remove(&id);
                self.events.push(RegionEvent::RegionTransfer {
                    player: id,
                    from: from.0,
                    to: to.0,
                });
            }
        }
        self.unload_empty();
        Ok(())
    }
}
impl Game for RegionSimulation {
    fn warp(&mut self, id: EntityId, region: &str) -> Result<String, String> {
        self.warp(id, region)
    }
    fn stop_input(&mut self, id: EntityId) {
        self.stop_input(id);
    }
    fn tick(&self) -> u64 {
        self.tick()
    }
    fn default_spawn(&self) -> [f32; 2] {
        self.default_spawn()
    }
    fn spawn_player(
        &mut self,
        hero: i32,
        name: &str,
        position: [f32; 2],
    ) -> Result<EntityId, String> {
        self.spawn_player(hero, name, position)
    }
    fn remove_player(&mut self, id: EntityId) {
        self.remove_player(id);
    }
    fn apply_input(&mut self, id: EntityId, command: &ClientPayload) -> Result<(), String> {
        self.apply_input(id, command)
    }
    fn snapshot(&self, id: EntityId) -> Frame {
        self.snapshot(id)
    }
    fn advance(&mut self) -> Result<(), String> {
        self.step()
    }
    fn map(&self, viewer: EntityId) -> Option<&BinaryMap> {
        self.maps
            .get(&self.locations.get(&viewer).map_or(self.start, |key| key.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        proto::{MouseDown, hero_type},
        regions::Catalog,
        replication::Replica,
    };
    fn mouse_command(sequence: i32, x: i32, y: i32) -> ClientPayload {
        let mut command = ClientPayload::default();
        command.sequence = sequence;
        command.set(ClientPayload::FIELD_SEQUENCE);
        let mut mouse = MouseDown::default();
        mouse.updated = true;
        mouse.x = x;
        mouse.y = y;
        for f in [
            MouseDown::FIELD_UPDATED,
            MouseDown::FIELD_X,
            MouseDown::FIELD_Y,
        ] {
            mouse.set(f);
        }
        command.mouse_down = Some(Box::new(mouse));
        command.set(ClientPayload::FIELD_MOUSE_DOWN);
        command
    }
    #[test]
    fn ordered_ring_is_bidirectional_and_missing_map_is_not_replaced() {
        assert_eq!(UPWARD_RING.len(), 25);
        assert_eq!(
            ring_destination("Central Core", true),
            Some("Sparkling Shrine")
        );
        assert_eq!(
            ring_destination("Central Core", false),
            Some("Haunted Halls")
        );
        for (i, name) in UPWARD_RING.iter().enumerate() {
            let next = UPWARD_RING[(i + 1) % UPWARD_RING.len()];
            assert_eq!(ring_destination(name, true), Some(next));
            assert_eq!(ring_destination(next, false), Some(*name));
        }
        let c = Catalog::load().unwrap();
        // The current Ravel snapshot does not supply this region's geometry.
        if c.region("Sparkling Shrine").is_none() {
            let mut sim = RegionSimulation::new(c.region("Central Core").unwrap(), 42).unwrap();
            let id = sim
                .spawn_at(0, hero_type::SHADE, "traveler", [192., 90.])
                .unwrap();
            sim.apply_input(id, &mouse_command(1, 0, -150)).unwrap();
            let mut blocked = false;
            for _ in 0..30 {
                sim.step().unwrap();
                blocked |= sim.events().contains(&RegionEvent::MissingRegionPortal {
                    player: id,
                    region: "Sparkling Shrine",
                });
            }
            assert!(blocked);
            assert_eq!(sim.region_name(id), Some("Central Core"));
            assert_eq!(sim.loaded_area_count(), 1);
        }
    }
    #[test]
    fn cc_34_to_35_and_back_regenerates_only_when_last_player_leaves() {
        let c = Catalog::load().unwrap();
        let run = |keep_ally: bool| {
            let mut sim = RegionSimulation::new(c.region("Central Core").unwrap(), 42).unwrap();
            assert_eq!(sim.loaded_area_count(), 0);
            assert!(sim.maps.is_empty());
            assert!(sim.snapshot(0).entities.is_empty());
            let id = sim
                .spawn_at(33, hero_type::SHADE, "traveler", [108710., 240.])
                .unwrap();
            let ally = keep_ally.then(|| {
                sim.spawn_at(33, hero_type::MORFE, "waiting", [105800., 240.])
                    .unwrap()
            });
            let key = (sim.start, 33);
            let enemy_positions = |sim: &RegionSimulation| {
                sim.snapshot(id)
                    .entities
                    .into_iter()
                    .filter(|e| {
                        e.entity_type != crate::proto::entity_type::PLAYER
                            && e.entity_type != crate::proto::entity_type::PELLET
                    })
                    .map(|e| (e.id, e.x.to_bits(), e.y.to_bits()))
                    .collect::<Vec<_>>()
            };
            let initial = enemy_positions(&sim);
            assert!(!initial.is_empty());
            assert_eq!(sim.loaded_area_count(), 1);
            assert_eq!(sim.generations[&key], 1);
            sim.apply_input(id, &mouse_command(1, 150, 0)).unwrap();
            for _ in 0..60 {
                sim.step().unwrap();
                if sim.area_index(id) == Some(34) {
                    break;
                }
            }
            assert_eq!(sim.area_index(id), Some(34));
            assert_eq!(sim.arenas.contains_key(&key), keep_ally);
            assert_eq!(sim.loaded_area_count(), if keep_ally { 2 } else { 1 });
            // Return from area 35 using ordinary movement.
            sim.apply_input(id, &mouse_command(2, -150, 0)).unwrap();
            for _ in 0..120 {
                sim.step().unwrap();
                if sim.area_index(id) == Some(33) {
                    break;
                }
            }
            assert_eq!(sim.area_index(id), Some(33));
            assert!(!sim.arenas.contains_key(&(sim.start, 34)));
            assert_eq!(sim.loaded_area_count(), 1);
            assert_eq!(sim.generations[&key], if keep_ally { 1 } else { 2 });
            let regenerated = enemy_positions(&sim);
            assert_ne!(initial, regenerated);
            sim.remove_player(id);
            if let Some(ally) = ally {
                assert_eq!(sim.loaded_area_count(), 1);
                sim.remove_player(ally);
            }
            assert_eq!(sim.loaded_area_count(), 0);
            assert!(sim.maps.is_empty());
            regenerated
        };
        let a = run(false);
        assert_eq!(
            a,
            run(false),
            "same seed and commands must regenerate identical enemies"
        );
        run(true);
    }
    #[test]
    fn central_core_available_region_portals_and_return_preserve_player_and_map() {
        let c = Catalog::load().unwrap();
        for (position, direction, region) in [
            ([192., 390.], [0, 150], "Haunted Halls"),
            ([192., 90.], [0, -150], "Sparkling Shrine"),
        ] {
            let mut sim = RegionSimulation::new(c.region("Central Core").unwrap(), 42).unwrap();
            let id = sim
                .spawn_at(0, hero_type::SHADE, "traveler", position)
                .unwrap();
            let other = sim
                .spawn_at(0, hero_type::MORFE, "waiting", [200., 240.])
                .unwrap();
            sim.set_ability_level(id, 1, 4).unwrap();
            let mut replica = Replica::default();
            let first = replica.frame(&sim, id);
            assert_eq!(first.map_areas.len(), 41);
            sim.apply_input(id, &mouse_command(1, direction[0], direction[1]))
                .unwrap();
            for _ in 0..30 {
                sim.step().unwrap();
                if sim.region_name(id) == Some(region) {
                    break;
                }
            }
            assert_eq!(sim.region_name(id), Some(region), "{:?}", sim.events());
            assert_eq!(sim.region_name(other), Some("Central Core"));
            let frame = replica.frame(&sim, id);
            assert!(frame.complete && frame.has_area && frame.has_map);
            assert_eq!(frame.area.region_name, region);
            assert_eq!(frame.map_areas.len(), c.region(region).unwrap().areas.len());
            assert_eq!(frame.sequence, 1);
            let own = frame.entities.iter().find(|e| e.id == id).unwrap();
            assert_eq!(own.ability_two.as_ref().unwrap().level, 4);
            assert!(
                frame
                    .entities
                    .iter()
                    .any(|e| e.entity_type == crate::proto::entity_type::PELLET)
            );
            assert!(!frame.entities.iter().any(|e| e.id == other));
            assert!(
                frame
                    .global_entities
                    .iter()
                    .any(|e| e.id == other && e.region_name == "Central Core")
            );
            let decoded =
                crate::proto::decode_frame(&crate::proto::encode_frame(&frame).unwrap()).unwrap();
            assert_eq!(decoded.area.region_name, region);
            assert!(!replica.frame(&sim, id).has_map);
            // Move farther into the destination to release the portal latch.
            for _ in 0..20 {
                sim.step().unwrap();
            }
            assert_eq!(sim.region_name(id), Some(region));
            sim.apply_input(id, &mouse_command(2, -direction[0], -direction[1]))
                .unwrap();
            for _ in 0..60 {
                sim.step().unwrap();
                if sim.region_name(id) == Some("Central Core") {
                    break;
                }
            }
            assert_eq!(
                sim.region_name(id),
                Some("Central Core"),
                "return from {region}"
            );
            let frame = replica.frame(&sim, id);
            assert!(frame.complete && frame.has_map && frame.map_areas.len() == 41);
            assert_eq!(frame.sequence, 2);
            assert!(frame.entities.iter().any(|e| e.id == other));
        }
    }
    #[test]
    fn authored_void_transfer_and_downed_return_preserve_identity() {
        let c = Catalog::load().unwrap();
        let mut sim = RegionSimulation::new(c.region("Ancient Abyss").unwrap(), 42).unwrap();
        let id = sim
            .spawn_at(1, hero_type::MAGMAX, "void", [4000., 240.])
            .unwrap();
        let from = sim.locations[&id];
        {
            let p = sim
                .arenas
                .get_mut(&from)
                .unwrap()
                .players
                .get_mut(&id)
                .unwrap();
            p.void_ticks = 1;
        }
        sim.step().unwrap();
        assert_eq!(sim.region_name(id), Some("Vast Void"));
        assert_eq!(sim.area_index(id), Some(1));
        let to = sim.locations[&id];
        {
            let p = sim
                .arenas
                .get_mut(&to)
                .unwrap()
                .players
                .get_mut(&id)
                .unwrap();
            assert!(p.void_exiled);
            p.state.death_timer = 10.;
        }
        sim.step().unwrap();
        assert_eq!(sim.region_name(id), Some("Ancient Abyss"));
        assert_eq!(sim.area_index(id), Some(1));
        let p = &sim.arenas[&from].players[&id];
        assert!(!p.void_exiled && !p.void_pending);
        assert!(p.state.death_timer >= 0.);
        assert_eq!(p.state.id, id);
    }

    #[test]
    fn central_core_all_areas_load_and_transfer_preserves_player_state() {
        let c = Catalog::load().unwrap();
        for name in ["Central Core", "Central Core Hard"] {
            assert!(
                RegionSimulation::new(c.region(name).unwrap(), 42).is_ok(),
                "{name}"
            );
        }
        let mut s = RegionSimulation::new(c.region("Central Core").unwrap(), 42).unwrap();
        let a = s
            .spawn_at(0, hero_type::SHADE, "traveler", [3110., 240.])
            .unwrap();
        let b = s
            .spawn_at(0, hero_type::MORFE, "waiting", [200., 240.])
            .unwrap();
        s.set_ability_level(a, 1, 5).unwrap();
        let mut replica = Replica::default();
        assert!(replica.frame(&s, a).complete);
        s.apply_input(a, &mouse_command(9, 150, 0)).unwrap();
        for _ in 0..20 {
            s.step().unwrap();
            if s.area_index(a) == Some(1) {
                break;
            }
        }
        assert_eq!(s.area_index(a), Some(1));
        assert_eq!(s.area_index(b), Some(0));
        let frame = replica.frame(&s, a);
        assert!(frame.complete && frame.has_area);
        assert_eq!(frame.sequence, 9);
        let own = frame.entities.iter().find(|e| e.id == a).unwrap();
        assert_eq!(own.ability_two.as_ref().unwrap().level, 5);
        assert_eq!(own.experience, 12.);
        assert!(!frame.entities.iter().any(|e| e.id == b));
        assert!(!s.snapshot(b).entities.iter().any(|e| e.id == a));
        assert!(!replica.frame(&s, a).complete);
        let winner = s
            .spawn_at(40, hero_type::MORFE, "winner", [128200., 240.])
            .unwrap();
        s.step().unwrap();
        assert!(s.completed(winner));
        assert!(s.events().contains(&RegionEvent::Victory(winner)));
        s.step().unwrap();
        assert!(!s.events().contains(&RegionEvent::Victory(winner)));
    }
}
