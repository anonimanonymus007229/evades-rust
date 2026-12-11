//! Headless game mechanics and deterministic simulation, independent of I/O.
pub use evades_proto as proto;
pub mod abilities;
mod arena_assets;
mod crystal;
pub mod definitions;
pub mod enemy_behavior;
pub mod enemy_motion;
mod frost_giant;
mod garden;
pub mod movement;
pub mod progression;
pub mod region_simulation;
pub mod regions;
pub mod replication;
pub mod scenario;
pub mod simulation;
pub mod world;

mod advanced_sniper;

mod boss;
