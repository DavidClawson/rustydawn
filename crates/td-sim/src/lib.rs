//! The deterministic simulation, ported 1:1 from the original C++ (see docs/PLAN.md).
//!
//! Ground rules, enforced by lints where possible:
//! - no floating point (`clippy::float_arithmetic` is denied below);
//! - no hash-ordered containers, no wall-clock time (see this crate's `clippy.toml`);
//! - all synchronised randomness through the ported `Sim_Random` table (RAND.CPP);
//!   the few cosmetic C runtime `rand()` choices go through [`random::CrtRand`]
//!   with an explicit seed;
//! - no dependency on Bevy or any rendering, audio or input code.
#![deny(clippy::float_arithmetic)]

pub mod building;
pub mod coord;
pub mod dir;
pub mod fixed;
pub mod house;
pub mod infantry;
pub mod layer;
pub mod map;
pub mod overlay;
pub mod random;
pub mod scenario;
pub mod smudge;
pub mod sprites;
pub mod terrain;
pub mod unit;
