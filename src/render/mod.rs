//! World-only Painter command renderer, shared by eframe's wgpu and glow backends.
//!
//! Coordinates here are world units, except Camera::viewport and text sizes (egui
//! points). Zoom is physical pixels/world-unit, not points/world-unit. No roster
//! entities, HUD, input, platform resources, or expanded camera viewport live here.
//!
//! Additive vector effects use egui's supported alpha-zero premultiplied colors:
//! ONE / ONE_MINUS_SRC_ALPHA then becomes ONE / ONE. No custom backend callback
//! is required. The linear radial halo approximates SDL's quadratic mask, and
//! font rasterization is not pixel-identical. Backend color-space differences
//! still require screenshot comparison.
// Pass borrowed frame inputs directly instead of allocating renderer contexts.
#![allow(clippy::too_many_arguments)]
use crate::{
    assets::{self, Atlas, Catalog, Visual},
    proto::{Effect, Entity, texture_type, zone_type},
    settings::Config,
    world::{World, WorldEntity},
};
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::{
    collections::HashMap,
    f32::consts::{PI, TAU},
    fmt::Write,
};

pub const MAX_TILE_QUADS: usize = 4096;
pub const MAX_PARTICLES: usize = 1024;
const TILE_SIZE: f32 = 64.;
static FALLBACK: Visual = Visual {
    kind: String::new(),
    fill: 0xe05a5a,
    stroke: 0x7b3232,
    radius: 0.,
};

mod area;
mod camera;
mod effects;
mod entities;
mod primitives;
mod scene;
#[cfg(test)]
mod tests;

use area::*;
pub use camera::Camera;
use effects::*;
use primitives::*;
pub use scene::Scene;

fn setting_number(config: &Config, catalog: &Catalog, key: &str) -> f32 {
    // JSON enum defaults may be 1.0 rather than an integer Value.
    if config.game.contains_key(key) {
        finite(config.number(key), 0.)
    } else {
        catalog
            .settings
            .iter()
            .find(|s| s.name == key)
            .and_then(|s| s.default.as_f64())
            .unwrap_or(0.) as f32
    }
}
fn setting_flag(config: &Config, catalog: &Catalog, key: &str) -> bool {
    if config.game.contains_key(key) {
        config.flag(key)
    } else {
        catalog
            .settings
            .iter()
            .find(|s| s.name == key)
            .and_then(|s| s.default.as_bool())
            .unwrap_or(false)
    }
}
#[derive(Clone, Copy)]
struct Options {
    tile: i32,
    outlines: i32,
    energy_bars: i32,
    enhanced_lighting: bool,
    projectile_outlines: bool,
    particles: bool,
    cosmetics: bool,
    fading: bool,
    additive: bool,
    background: bool,
    toggle_pellets: bool,
    pellet_alpha: f32,
}
impl Options {
    fn new(c: &Config, cat: &Catalog) -> Self {
        Self {
            tile: setting_number(c, cat, "tile_mode") as i32,
            outlines: setting_number(c, cat, "enemy_outlines") as i32,
            energy_bars: setting_number(c, cat, "display_energy_bars") as i32,
            enhanced_lighting: setting_number(c, cat, "lighting_mode") as i32 == 1,
            projectile_outlines: setting_flag(c, cat, "enemy_projectile_outlines"),
            particles: setting_flag(c, cat, "ability_particles"),
            cosmetics: setting_flag(c, cat, "cosmetic_effects"),
            fading: setting_flag(c, cat, "fading_effects"),
            additive: setting_flag(c, cat, "effect_blending"),
            background: setting_flag(c, cat, "background_objects"),
            toggle_pellets: setting_flag(c, cat, "toggle_pellets"),
            pellet_alpha: setting_number(c, cat, "pellet_transparency").clamp(0., 1.),
        }
    }
}
