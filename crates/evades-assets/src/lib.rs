//! Imported catalog, shared atlas, reference drawing and presentation tables.
use egui::Color32;
use serde::Deserialize;
use std::collections::BTreeMap;

pub mod abilities;
mod atlas;
mod reference;
pub mod regions;
pub use atlas::Atlas;
pub use reference::{install_reference_font, reference_circle, reference_font, reference_rect};

#[derive(Clone, Debug, Deserialize)]
pub struct SettingSpec {
    pub tab: String,
    pub label: String,
    pub name: String,
    pub number: u16,
    pub r#type: String,
    pub min: f64,
    pub max: f64,
    pub options: Vec<String>,
    pub default: serde_json::Value,
}
impl SettingSpec {
    pub fn supported(&self) -> bool {
        !matches!(self.name.as_str(), "unlock_fps" | "randomize_name")
    }
}

#[derive(Deserialize)]
pub struct Catalog {
    pub atlas_size: [u32; 2],
    pub frames: BTreeMap<String, [u32; 4]>,
    pub visuals: Vec<Visual>,
    pub heroes: Vec<Hero>,
    pub effects: Vec<EffectVisual>,
    pub unlock_conditions: Vec<(String, u32)>,
    pub unlocks: Vec<Unlock>,
    pub settings: Vec<SettingSpec>,
}
#[derive(Deserialize)]
pub struct Visual {
    pub kind: String,
    pub fill: u32,
    pub stroke: u32,
    pub radius: f32,
}
#[derive(Deserialize)]
pub struct Hero {
    pub name: String,
    pub fill: u32,
    pub stroke: u32,
    pub abilities: [String; 3],
    pub order: usize,
}
#[derive(Deserialize)]
pub struct EffectVisual {
    pub name: String,
    pub fill: [u8; 4],
    pub stroke: [u8; 4],
    pub outline: bool,
    pub internal: bool,
    pub blend: bool,
    pub start: f32,
    pub end: f32,
}
#[derive(Deserialize)]
pub struct Unlock {
    pub hint: String,
    pub kind: String,
    pub begin: usize,
    pub end: usize,
}
impl Catalog {
    pub fn load() -> Result<Self, String> {
        serde_json::from_str(include_str!("../../../data/render.json")).map_err(|e| e.to_string())
    }
    pub fn hero(&self, id: i32) -> Option<&Hero> {
        self.heroes.get(usize::try_from(id).ok()?)
    }
    pub fn unlocked(&self, id: usize, progress: Option<&BTreeMap<String, u32>>) -> bool {
        let Some(u) = self.unlocks.get(id) else {
            return false;
        };
        match u.kind.as_str() {
            "Always" => true,
            "Never" => false,
            _ => progress.is_none_or(|p| {
                self.unlock_conditions[u.begin.min(self.unlock_conditions.len())
                    ..u.end.min(self.unlock_conditions.len())]
                    .iter()
                    .any(|(name, area)| p.get(name).is_some_and(|best| best >= area))
            }),
        }
    }
}
pub fn color(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_catalog_complete() {
        let c = Catalog::load().unwrap();
        assert_eq!(c.heroes.len(), 32);
        assert_eq!(c.frames.len(), 298);
        assert_eq!(c.effects.len(), 74);
        assert_eq!(c.settings.len(), 44);
        assert!(c.unlocked(17, Some(&BTreeMap::new())));
        assert!(!c.unlocked(0, Some(&BTreeMap::new())));
        assert!(c.unlocked(0, None));
    }
}
