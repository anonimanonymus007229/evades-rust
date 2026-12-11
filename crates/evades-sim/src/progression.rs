//! Shared local progression. XP curve follows the Ravel reference; stat caps
//! and increments are read from the bundled game definitions.
use crate::{
    definitions::{self, config},
    proto::{Entity, key_type},
};
pub const MAX_LEVEL: i32 = 100;
pub fn threshold(level: i32) -> f32 {
    let l = level.clamp(0, MAX_LEVEL) as f64;
    (l * (l + 1.) * 2. + (l * (l + 1.) * (2. * l - 179.) / 60. - 3535.).max(0.)).floor() as f32
}
pub fn grant_experience(e: &mut Entity, xp: f32) {
    if !xp.is_finite() || xp <= 0. {
        return;
    }
    e.experience = (e.experience + xp).min(threshold(MAX_LEVEL));
    while e.level < MAX_LEVEL && e.experience >= threshold(e.level) {
        e.level += 1;
        e.upgrade_points = e.upgrade_points.saturating_add(1);
        e.previous_level_experience = threshold(e.level - 1);
        e.next_level_experience = threshold(e.level);
    }
}
pub fn upgrade(e: &mut Entity, key: i32) -> bool {
    if e.upgrade_points <= 0 {
        return false;
    }
    let changed = match key {
        key_type::UPGRADE_ABILITY_ONE_KEY | key_type::UPGRADE_ABILITY_TWO_KEY => {
            let ability = if key == key_type::UPGRADE_ABILITY_ONE_KEY {
                &mut e.ability_one
            } else {
                &mut e.ability_two
            };
            ability
                .as_mut()
                .is_some_and(|a| !a.locked && definitions::configure_level(a, a.level + 1))
        }
        key_type::UPGRADE_SPEED_KEY
        | key_type::UPGRADE_MAX_ENERGY_KEY
        | key_type::UPGRADE_ENERGY_REGEN_KEY => {
            let (name, current) = match key {
                key_type::UPGRADE_SPEED_KEY => ("speed", e.speed),
                key_type::UPGRADE_MAX_ENERGY_KEY => ("max_energy", e.max_energy as f32),
                _ => ("energy_regen", e.energy_regen),
            };
            let rule = &config()["upgrades"][name];
            let max = rule["max"].as_f64().unwrap_or(current as f64) as f32;
            let increment = rule["increment"].as_f64().unwrap_or(0.) as f32;
            if current >= max || increment <= 0. {
                false
            } else {
                let value = (current + increment).min(max);
                match key {
                    key_type::UPGRADE_SPEED_KEY => e.speed = value,
                    key_type::UPGRADE_MAX_ENERGY_KEY => e.max_energy = value as i32,
                    _ => e.energy_regen = value,
                }
                true
            }
        }
        _ => false,
    };
    if changed {
        e.upgrade_points -= 1;
    }
    changed
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::hero_type;
    #[test]
    fn experience_and_upgrade_caps_use_shared_definitions() {
        let mut e = Entity::default();
        definitions::initialize_player(&mut e, hero_type::SHADE).unwrap();
        grant_experience(&mut e, 4.);
        assert_eq!(e.level, 2);
        assert_eq!(e.upgrade_points, 1);
        assert!(upgrade(&mut e, key_type::UPGRADE_ABILITY_TWO_KEY));
        assert_eq!(e.ability_two.as_ref().unwrap().level, 1);
        assert!(!upgrade(&mut e, key_type::UPGRADE_SPEED_KEY));
        grant_experience(&mut e, 8.);
        assert!(upgrade(&mut e, key_type::UPGRADE_SPEED_KEY));
        assert_eq!(e.speed, 165.);
    }
}
