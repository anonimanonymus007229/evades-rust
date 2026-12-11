use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    #[default]
    Vulkan,
    Opengl,
}
impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vulkan => "Vulkan",
            Self::Opengl => "OpenGL",
        }
    }
}

pub use evades_assets::SettingSpec;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Binding {
    pub keys: [Option<String>; 2],
}
pub const ACTIONS: [(&str, i32, [&str; 2]); 15] = [
    ("Up", 19, ["W", "ArrowUp"]),
    ("Down", 6, ["S", "ArrowDown"]),
    ("Left", 9, ["A", "ArrowLeft"]),
    ("Right", 10, ["D", "ArrowRight"]),
    ("Focus", 8, ["Shift", ""]),
    ("Ability One", 1, ["Num1", ""]),
    ("Ability Two", 3, ["Num2", ""]),
    ("Ability Three", 2, ["Num3", ""]),
    ("Upgrade Speed", 18, ["V", ""]),
    ("Upgrade Max Energy", 17, ["B", ""]),
    ("Upgrade Energy Regen", 16, ["N", ""]),
    ("Upgrade Ability One", 13, ["Z", ""]),
    ("Upgrade Ability Two", 15, ["X", ""]),
    ("Upgrade Ability Three", 14, ["C", ""]),
    ("Action", 4, ["Space", ""]),
];
fn default_bindings() -> [BTreeMap<String, Binding>; 3] {
    std::array::from_fn(|_| {
        ACTIONS
            .iter()
            .map(|(name, _, keys)| {
                (
                    name.to_string(),
                    Binding {
                        keys: keys.map(|s| {
                            if s.is_empty() {
                                None
                            } else {
                                Some(s.to_owned())
                            }
                        }),
                    },
                )
            })
            .collect()
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub backend: Backend,
    pub vsync: bool,
    pub fps_limit: u32,
    pub display_mode: u8,
    pub width: f32,
    pub height: f32,
    pub zoom: f32,
    pub interpolate: bool,
    pub show_names: bool,
    pub show_grid: bool,
    pub debug: bool,
    pub entity_properties: bool,
    pub entity_properties_players: bool,
    pub region: String,
    pub server: u32,
    pub hero: i32,
    pub game: BTreeMap<String, Value>,
    pub loadout: usize,
    pub bindings: [BTreeMap<String, Binding>; 3],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            backend: Backend::Vulkan,
            vsync: true,
            fps_limit: 0,
            display_mode: 0,
            width: 1280.,
            height: 720.,
            zoom: 1.5,
            interpolate: true,
            show_names: true,
            show_grid: false,
            debug: false,
            entity_properties: false,
            entity_properties_players: false,
            region: "EU".into(),
            server: 0,
            hero: 17,
            game: BTreeMap::new(),
            loadout: 0,
            bindings: default_bindings(),
        }
    }
}
impl Config {
    pub fn load(path: &Path, specs: &[SettingSpec]) -> Self {
        // Read only this port's ordinary preferences, never auto-import C++ saved-login state.
        let mut cfg = fs::read(path)
            .ok()
            .filter(|b| b.len() <= 1024 * 1024)
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default();
        cfg.loadout = cfg.loadout.min(2);
        cfg.display_mode = cfg.display_mode.min(2);
        cfg.zoom = finite_clamp(cfg.zoom, 0.25, 2., 1.5);
        cfg.width = finite_clamp(cfg.width, 640., 7680., 1280.);
        cfg.height = finite_clamp(cfg.height, 360., 4320., 720.);
        for s in specs {
            let v = cfg
                .game
                .entry(s.name.clone())
                .or_insert_with(|| s.default.clone());
            if !s.supported() {
                *v = s.default.clone();
                continue;
            }
            match s.r#type.as_str() {
                "bool" if !v.is_boolean() => *v = s.default.clone(),
                "float" => {
                    *v = Value::from(
                        v.as_f64()
                            .filter(|v| v.is_finite())
                            .unwrap_or(s.default.as_f64().unwrap_or(0.))
                            .clamp(s.min, s.max),
                    )
                }
                "enum" => {
                    *v = Value::from(
                        v.as_i64()
                            .unwrap_or(s.default.as_i64().unwrap_or(0))
                            .clamp(0, s.options.len().saturating_sub(1) as i64),
                    )
                }
                _ => {}
            }
        }
        cfg
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, bytes)
            .and_then(|()| fs::rename(&tmp, path))
            .map_err(|e| e.to_string())
    }
    pub fn flag(&self, key: &str) -> bool {
        self.game.get(key).and_then(Value::as_bool).unwrap_or(false)
    }
    pub fn number(&self, key: &str) -> f32 {
        self.game.get(key).and_then(Value::as_f64).unwrap_or(0.) as f32
    }
    pub fn choice(&self, key: &str) -> i64 {
        self.game.get(key).and_then(Value::as_i64).unwrap_or(0)
    }
    pub fn apply_server_settings(
        &mut self,
        settings: &crate::proto::Settings,
        specs: &[SettingSpec],
    ) -> crate::proto::Result<()> {
        use crate::proto::Codec;
        let wire = settings.to_bytes()?;
        let mut r = crate::proto::Reader::new(&wire);
        let count = r.read_u16()?;
        for _ in 0..count {
            let number = r.read_u16()?;
            if number == 1 {
                r.read_bool()?;
                continue;
            }
            let Some(s) = specs.iter().find(|s| s.number == number) else {
                return Err(crate::proto::Error::new("unknown settings field"));
            };
            let value = match s.r#type.as_str() {
                "float" => {
                    let x = r.read_f32()? as f64;
                    if x.is_finite() {
                        Value::from(x.clamp(s.min, s.max))
                    } else {
                        s.default.clone()
                    }
                }
                "enum" => Value::from(
                    r.read_i32()?
                        .clamp(0, s.options.len().saturating_sub(1) as i32),
                ),
                _ => Value::from(r.read_bool()?),
            };
            self.game.insert(
                s.name.clone(),
                if s.supported() {
                    value
                } else {
                    s.default.clone()
                },
            );
        }
        r.finish()
    }
    pub fn complete_settings_wire(&self, specs: &[SettingSpec]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(specs.len() * 6 + 8);
        bytes.extend_from_slice(&((specs.len() + 1) as u16).to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.push(1); // updated
        for s in specs {
            bytes.extend_from_slice(&s.number.to_le_bytes());
            // Keep fixed-width protocol fields, but never reactivate removed
            // browser-only options from old preferences or server settings.
            let v = if s.supported() {
                self.game.get(&s.name).unwrap_or(&s.default)
            } else {
                &s.default
            };
            match s.r#type.as_str() {
                "float" => {
                    bytes.extend_from_slice(&(v.as_f64().unwrap_or(0.) as f32).to_le_bytes())
                }
                "enum" => bytes.extend_from_slice(&(v.as_i64().unwrap_or(0) as i32).to_le_bytes()),
                _ => bytes.push(v.as_bool().unwrap_or(false) as u8),
            }
        }
        bytes
    }
}
fn finite_clamp(x: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        fallback
    }
}
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("EVADES_DATA_DIR") {
        return PathBuf::from(p);
    }
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(p).join("EvadesRust");
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local/share/evades-rust")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_defaults_and_no_secret_fields() {
        let c = Config::default();
        assert_eq!(c.zoom, 1.5);
        let s = serde_json::to_string(&c).unwrap();
        assert!(!s.contains("password"));
        assert!(!s.contains("cookie"));
        assert_eq!(c.bindings.len(), 3);
        assert_eq!(c.bindings[0].len(), 15);
    }
    #[test]
    fn nonfinite_zoom_is_not_forwarded() {
        assert_eq!(finite_clamp(f32::NAN, 0.25, 2., 1.5), 1.5)
    }
    #[test]
    fn world_zoom_loads_and_clamps_to_quarter_scale() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let catalog = crate::assets::Catalog::load().unwrap();
        for (saved, expected) in [(0.5, 0.5), (0.25, 0.25), (0.1, 0.25), (3., 2.)] {
            std::fs::write(&path, format!(r#"{{"zoom":{saved},"width":1024}}"#)).unwrap();
            let cfg = Config::load(&path, &catalog.settings);
            assert_eq!(cfg.zoom, expected);
            assert_eq!(cfg.width, 1024.);
        }
    }
    #[test]
    fn complete_settings_keep_all_current_fields() {
        use crate::proto::{Codec, Settings};
        let catalog = crate::assets::Catalog::load().unwrap();
        let c = Config::load(
            Path::new("missing-test-preferences.json"),
            &catalog.settings,
        );
        let s = Settings::from_bytes(&c.complete_settings_wire(&catalog.settings)).unwrap();
        for n in 1..=45 {
            assert!(s.has(n), "field{n} must remain present");
        }
        assert_eq!(s.enemy_outlines, 1);
        assert_eq!(s.display_leaderboard_heroes, 1);
        assert!(s.updated);
        assert!(!s.client_prediction);
    }
}
