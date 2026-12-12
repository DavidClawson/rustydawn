//! Readers for the original game's file formats.
//!
//! Every parser here works on bytes the player supplies from their own copy of the
//! game; this crate contains no game data. Functions ported from EA's released C++
//! carry a `port:` tag naming the source file and function.

pub mod aud;
pub mod codec;
pub mod cps;
pub mod crc;
pub mod dds;
pub mod fading;
pub mod font;
pub mod icon_set;
pub mod ini_doc;
pub mod meg;
pub mod mix;
pub mod ms_adpcm;
pub mod pal;
pub mod pcx;
pub mod profile;
pub mod shape_block;
pub mod shp;
pub mod strings;
pub mod tga;
pub mod vqa;
pub mod wsa;
pub mod zip;

pub use aud::{Aud, AudError};
pub use codec::{CodecError, apply_xor_delta, lcw_uncompress};
pub use cps::{Cps, CpsError};
pub use crc::{calculate_crc, filename_id};
pub use fading::{
    TranslucentColor, TranslucentTable, build_fading_table, conquer_build_fading_table,
    shroud_shadow, unit_shadow,
};
pub use font::{Font, FontError};
pub use icon_set::{IconSet, IconSetError, Stamp};
pub use ini_doc::IniDoc;
pub use mix::{MixArchive, MixEntry, MixError, MixFormat, MixIndex, write_mix};
pub use ms_adpcm::{MsAdpcm, MsAdpcmError};
pub use pal::{Palette, PaletteError};
pub use pcx::{Pcx, PcxError};
pub use profile::{Profile, atoi, strtok};
pub use shape_block::{BlockShape, ShapeBlockError, parse_shape_block};
pub use shp::{Shp, ShpError, ShpHeader};
pub use strings::StringTable;
pub use vqa::{Vqa, VqaError, VqaFrame, VqaHeader, VqaPlayer};
pub use wsa::{Wsa, WsaError, WsaPlayer};
