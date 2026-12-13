//! The deterministic simulation, ported 1:1 from the original C++ (see docs/PLAN.md).
//!
//! Ground rules, enforced by lints where possible:
//! - no floating point (`clippy::float_arithmetic` is denied below);
//! - no hash-ordered containers, no wall-clock time (see this crate's `clippy.toml`);
//! - all randomness through the two ported generators in [`random`], which live in
//!   the [`world::World`];
//! - no dependency on Bevy or any rendering, audio or input code.
#![deny(clippy::float_arithmetic)]

pub mod aircraft;
pub mod anim;
pub mod armour;
pub mod base;
pub mod building;
pub mod bullet;
pub mod burst;
pub mod campaign;
pub mod capture;
pub mod cargo;
pub mod choice;
pub mod click;
pub mod cloak;
mod coax;
pub mod combat;
pub mod command;
pub mod coord;
pub mod defense;
pub mod deploy;
pub mod dir;
pub mod drive;
pub mod drone;
pub mod factory;
pub mod fixed;
pub mod flare;
pub mod fly;
pub mod fog;
pub mod foot;
pub mod formation;
pub mod guns;
pub mod harvest;
pub mod heap;
pub mod house;
pub mod infantry;
pub mod layer;
pub mod logic;
pub mod map;
pub mod march;
pub mod mission;
pub mod overlay;
pub mod path;
pub mod random;
pub mod ranging;
pub mod reinf;
pub mod repair_bay;
pub mod report;
pub mod rocket;
mod save;
pub mod scenario;
pub mod score;
pub mod sell;
pub mod shroud;
pub mod sidebar;
pub mod smudge;
pub mod sound;
pub mod sprites;
pub mod stage;
pub mod standing;
pub mod stuck;
pub mod suppress;
pub mod target;
pub mod team;
pub mod terrain;
pub mod threat;
pub mod tiberium;
pub mod trigger;
pub mod unit;
pub mod world;
