//! Single-file catalog converted from Ravel's static map declarations.
//! Original source properties remain available; unimplemented rules must
//! never be silently interpreted as supported gameplay.
use crate::proto::{Area, Zone, zone_type};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
pub struct Catalog {
    pub format: u32,
    pub source: String,
    pub sha256: String,
    pub regions: BTreeMap<String, Region>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Region {
    pub name: String,
    #[serde(default)]
    pub properties: Value,
    pub areas: Vec<AreaDefinition>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct AreaDefinition {
    pub rect: [f64; 4],
    pub origin: [f64; 2],
    pub zones: Vec<ZoneDefinition>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub boss: bool,
    #[serde(default)]
    pub properties: Value,
    #[serde(default)]
    pub assets: Vec<Value>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct ZoneDefinition {
    pub rect: [f64; 4],
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub spawner: Vec<Value>,
    #[serde(default)]
    pub properties: Value,
    #[serde(default)]
    pub translate: Value,
}
fn integer(value: f64) -> Result<i32, String> {
    if value.is_finite()
        && value.fract() == 0.
        && value >= i32::MIN as f64
        && value <= i32::MAX as f64
    {
        Ok(value as i32)
    } else {
        Err(format!(
            "non-integral or out-of-range map coordinate {value}"
        ))
    }
}
fn rectangle(rect: [f64; 4]) -> Result<[i32; 4], String> {
    Ok([
        integer(rect[0])?,
        integer(rect[1])?,
        integer(rect[2])?,
        integer(rect[3])?,
    ])
}
impl Catalog {
    pub fn load() -> Result<Self, String> {
        let catalog: Self = serde_json::from_str(include_str!("../../../data/regions.json"))
            .map_err(|e| e.to_string())?;
        if catalog.format != 1 {
            return Err("unsupported region catalog version".into());
        }
        Ok(catalog)
    }
    pub fn region(&self, name: &str) -> Option<&Region> {
        self.regions.get(name).or_else(|| {
            self.regions
                .values()
                .find(|r| r.name.eq_ignore_ascii_case(name))
        })
    }
}
impl Region {
    pub fn protocol_area(&self, index: usize) -> Result<Area, String> {
        let definition = self.areas.get(index).ok_or("unknown area")?;
        let mut area = Area::default();
        [area.x, area.y, area.width, area.height] = rectangle(definition.rect)?;
        if area.width <= 0 || area.height <= 0 {
            return Err("empty area".into());
        }
        area.index = i32::try_from(index).map_err(|_| "area index overflow")?;
        area.number = area.index + 1;
        area.name = definition
            .name
            .clone()
            .unwrap_or_else(|| format!("Area {}", area.number));
        area.region_name = self.name.clone();
        area.boss_area = definition.boss;
        area.victory_area = definition
            .zones
            .iter()
            .any(|z| z.kind.as_deref() == Some("victory"));
        for z in &definition.zones {
            let mut zone = Zone::default();
            [zone.x, zone.y, zone.width, zone.height] = rectangle(z.rect)?;
            zone.r#type = match z.kind.as_deref() {
                Some("active") => zone_type::ACTIVE_ZONE,
                Some("safe") => zone_type::SAFE_ZONE,
                Some("victory") => zone_type::VICTORY_ZONE,
                Some("exit") => zone_type::EXIT_ZONE,
                Some("teleport") => zone_type::TELEPORT_ZONE,
                Some("removal") => zone_type::REMOVAL_ZONE,
                other => {
                    return Err(format!(
                        "{} area {}: unsupported zone {:?}",
                        self.name, area.number, other
                    ));
                }
            };
            for f in [
                Zone::FIELD_X,
                Zone::FIELD_Y,
                Zone::FIELD_WIDTH,
                Zone::FIELD_HEIGHT,
                Zone::FIELD_TYPE,
            ] {
                zone.set(f);
            }
            // Ravel friction is the discarded velocity fraction; preserve
            // the original numerical convention used by MovementPhysics.
            if let Some(v) = z.properties["friction"]
                .as_f64()
                .or_else(|| definition.properties["friction"].as_f64())
                .or_else(|| self.properties["friction"].as_f64())
            {
                if !(0. ..=1.).contains(&v) {
                    return Err("invalid friction".into());
                }
                zone.friction = v as f32;
                zone.set(Zone::FIELD_FRICTION);
            }
            // Ravel legacy movement speeds are in world units per 30 Hz tick.
            for (name, field) in [
                ("minimum_speed", Zone::FIELD_MINIMUM_SPEED),
                ("maximum_speed", Zone::FIELD_MAXIMUM_SPEED),
            ] {
                if let Some(v) = z.properties[name].as_f64() {
                    if !v.is_finite() || v < 0. {
                        return Err(format!("invalid {name}"));
                    }
                    if field == Zone::FIELD_MINIMUM_SPEED {
                        zone.minimum_speed = (v * 30.) as f32;
                    } else {
                        zone.maximum_speed = (v * 30.) as f32;
                    }
                    zone.set(field);
                }
            }
            if let Some(x) = z.translate["x"].as_f64() {
                zone.translate_x = integer(x)?;
                zone.set(Zone::FIELD_TRANSLATE_X);
            }
            if let Some(y) = z.translate["y"].as_f64() {
                zone.translate_y = integer(y)?;
                zone.set(Zone::FIELD_TRANSLATE_Y);
            }
            area.zones.push(zone);
        }
        for f in [
            Area::FIELD_INDEX,
            Area::FIELD_NUMBER,
            Area::FIELD_NAME,
            Area::FIELD_X,
            Area::FIELD_Y,
            Area::FIELD_WIDTH,
            Area::FIELD_HEIGHT,
            Area::FIELD_ZONES,
            Area::FIELD_REGION_NAME,
            Area::FIELD_BOSS_AREA,
            Area::FIELD_VICTORY_AREA,
        ] {
            area.set(f);
        }
        Ok(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_catalog_has_all_source_areas() {
        let c = Catalog::load().unwrap();
        assert_eq!(c.regions.len(), 36);
        assert_eq!(
            c.regions.values().map(|r| r.areas.len()).sum::<usize>(),
            2164
        );
        let r = c.region("Central Core").unwrap();
        assert_eq!(r.areas.len(), 41);
        let a = r.protocol_area(0).unwrap();
        assert_eq!([a.x, a.y, a.width, a.height], [0, 0, 3200, 480]);
        assert_eq!(a.zones[4].r#type, zone_type::ACTIVE_ZONE);
        assert_eq!([a.zones[4].x, a.zones[4].width], [320, 2560]);
        let b = r.protocol_area(1).unwrap();
        assert_eq!(b.x, 3200);
    }
}
