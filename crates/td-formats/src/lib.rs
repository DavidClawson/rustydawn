//! Readers for the original game's file formats.
//!
//! Every parser here works on bytes the player supplies from their own copy of the
//! game; this crate contains no game data. Functions ported from EA's released C++
//! carry a `port:` tag naming the source file and function.

pub mod crc;
pub mod mix;

pub use crc::{calculate_crc, filename_id};
pub use mix::{MixArchive, MixEntry, MixError, MixFormat, MixIndex, write_mix};
