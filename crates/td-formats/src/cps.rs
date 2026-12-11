//! Compressed pictures (`.CPS`): a 320×200 page, usually LCW-packed.
//!
//! The file is a u16 size (of the rest), a u16 method (0 stored, 4 LCW), a
//! u32 unpacked size, a u16 count of bytes to skip (a palette, if 768),
//! those bytes, then the data.
//!
//! port: WIN32LIB LOAD.CPP Load_Uncompress, Uncompress_Data

use crate::codec::{CodecError, lcw_uncompress};
use crate::pal::{PALETTE_BYTES, Palette};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CpsError {
    #[error("the file is too short for its header")]
    Truncated,
    #[error("compression method {0} isn't supported")]
    Method(u16),
    #[error(transparent)]
    Codec(#[from] CodecError),
}

/// An unpacked picture, and the palette stored with it, if any.
pub struct Cps {
    pub pixels: Vec<u8>,
    pub palette: Option<Palette>,
}

impl Cps {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CpsError> {
        let u16_at = |i: usize| {
            bytes
                .get(i..i + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .ok_or(CpsError::Truncated)
        };
        let method = u16_at(2)?;
        let size = bytes
            .get(4..8)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or(CpsError::Truncated)?;
        let skip = usize::from(u16_at(8)?);
        let data = bytes.get(10 + skip..).ok_or(CpsError::Truncated)?;
        let palette = (skip == PALETTE_BYTES)
            .then(|| Palette::from_bytes(&bytes[10..10 + skip]).ok())
            .flatten();
        let mut pixels = vec![0u8; size];
        match method {
            0 => {
                let n = size.min(data.len());
                pixels[..n].copy_from_slice(&data[..n]);
            }
            4 => {
                lcw_uncompress(data, &mut pixels)?;
            }
            other => return Err(CpsError::Method(other)),
        }
        Ok(Self { pixels, palette })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(method: u16, size: u32, skip: &[u8], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&((8 + skip.len() + data.len()) as u16).to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(skip.len() as u16).to_le_bytes());
        out.extend_from_slice(skip);
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn lcw_and_stored_pictures_unpack() {
        let cps = Cps::from_bytes(&file(4, 4, &[], &[0x84, 1, 2, 3, 4, 0x80])).unwrap();
        assert_eq!(cps.pixels, [1, 2, 3, 4]);
        assert!(cps.palette.is_none());
        let palette = [7u8; 768];
        let cps = Cps::from_bytes(&file(0, 3, &palette, &[9, 8, 7])).unwrap();
        assert_eq!(cps.pixels, [9, 8, 7]);
        assert_eq!(cps.palette.unwrap().raw(5), [7, 7, 7]);
        assert_eq!(
            Cps::from_bytes(&file(2, 3, &[], &[])).err(),
            Some(CpsError::Method(2))
        );
    }
}
