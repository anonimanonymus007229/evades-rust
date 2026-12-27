//! Headless access to the existing bundled gameplay definitions.
use crate::proto::{Ability, Entity, ability_type, hero_type};
use serde_json::Value;
use std::sync::OnceLock;

pub fn config() -> &'static Value {
    static CONFIG: OnceLock<Value> = OnceLock::new();
    CONFIG.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/config.json"))
            .expect("bundled game definitions")
    })
}
pub fn player_defaults() -> &'static Value {
    &config()["defaults"]["player"]
}
pub fn ability_definition(name: &str) -> Option<&'static Value> {
    config()["abilities"]
        .as_array()?
        .iter()
        .find(|a| a["name"].as_str() == Some(name))
}
pub fn ability_value(name: &str, level: i32, key: &str) -> Option<f32> {
    let def = ability_definition(name)?;
    let level_value = usize::try_from(level - 1)
        .ok()
        .and_then(|i| def["levels"].get(i))
        .and_then(|v| v[key].as_f64());
    level_value.or_else(|| def[key].as_f64()).map(|v| v as f32)
}
pub fn ability(kind: i32, name: &str, level: i32) -> Option<Box<Ability>> {
    let def = ability_definition(name)?;
    let mut a = Ability::default();
    a.ability_type = kind;
    a.name = name.into();
    a.description = def["description"].as_str().unwrap_or("").into();
    a.level = level;
    a.max_level = def["levels"].as_array()?.len() as i32;
    a.locked = false;
    a.energy_cost = ability_value(name, level, "energy_cost").unwrap_or(0.);
    a.total_cooldown = ability_value(name, level, "total_cooldown").unwrap_or(0.);
    for field in [
        Ability::FIELD_ABILITY_TYPE,
        Ability::FIELD_NAME,
        Ability::FIELD_DESCRIPTION,
        Ability::FIELD_ENERGY_COST,
        Ability::FIELD_TOTAL_COOLDOWN,
        Ability::FIELD_COOLDOWN,
        Ability::FIELD_LEVEL,
        Ability::FIELD_MAX_LEVEL,
        Ability::FIELD_LOCKED,
        Ability::FIELD_DISABLED,
    ] {
        a.set(field);
    }
    Some(Box::new(a))
}
pub fn configure_level(a: &mut Ability, level: i32) -> bool {
    if level < 0 || level > a.max_level {
        return false;
    }
    a.level = level;
    a.energy_cost = ability_value(&a.name, level, "energy_cost").unwrap_or(a.energy_cost);
    a.total_cooldown = ability_value(&a.name, level, "total_cooldown").unwrap_or(a.total_cooldown);
    a.set(Ability::FIELD_LEVEL);
    a.set(Ability::FIELD_ENERGY_COST);
    a.set(Ability::FIELD_TOTAL_COOLDOWN);
    true
}
/// Wire hero IDs, not the order of data/config.json's display catalog.
pub const SUPPORTED_HEROES: &[(i32, &str)] = &[
    (hero_type::MAGMAX, "Magmax"),
    (hero_type::RIME, "Rime"),
    (hero_type::MORFE, "Morfe"),
    (hero_type::SHADE, "Shade"),
    (hero_type::LEONO, "Leono"),
];
pub fn supported_slots(hero: i32) -> Option<[(i32, &'static str); 2]> {
    Some(match hero {
        hero_type::MORFE => [
            (ability_type::REVERSE, "Reverse"),
            (ability_type::MINIMIZE, "Minimize"),
        ],
        hero_type::SHADE => [
            (ability_type::NIGHT, "Night"),
            (ability_type::VENGEANCE, "Vengeance"),
        ],
        hero_type::RIME => [
            (ability_type::WARP, "Warp"),
            (ability_type::PARALYSIS, "Paralysis"),
        ],
        hero_type::MAGMAX => [
            (ability_type::FLOW, "Flow"),
            (ability_type::HARDEN, "Harden"),
        ],
        hero_type::LEONO => [
            (ability_type::PARRY, "Parry"),
            (ability_type::SLASH, "Slash"),
        ],
        _ => return None,
    })
}
pub fn initialize_player(e: &mut Entity, hero: i32) -> Result<(), String> {
    let d = player_defaults();
    e.radius = d["radius"].as_f64().ok_or("missing default radius")? as f32;
    e.speed = d["speed"].as_f64().ok_or("missing default speed")? as f32;
    e.level = d["level"].as_i64().ok_or("missing default level")? as i32;
    e.energy = d["energy"].as_f64().ok_or("missing default energy")? as f32;
    e.max_energy = d["max_energy"]
        .as_i64()
        .ok_or("missing default max energy")? as i32;
    e.energy_regen = d["energy_regen"].as_f64().ok_or("missing default regen")? as f32;
    e.death_timer = d["death_timer"]
        .as_f64()
        .ok_or("missing default death timer")? as f32;
    e.next_level_experience = d["next_level_experience"]
        .as_f64()
        .ok_or("missing next experience")? as f32;
    let [a, b] = supported_slots(hero).ok_or("unsupported hero")?;
    e.ability_one = ability(a.0, a.1, 0);
    e.ability_two = ability(b.0, b.1, 0);
    if e.ability_one.is_none() || e.ability_two.is_none() {
        return Err("missing ability definition".into());
    }
    Ok(())
}
