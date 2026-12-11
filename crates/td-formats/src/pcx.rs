//! 256-colour pictures (`.PCX`), such as the 640×400 title screen.
//!
//! A 128-byte header (the picture's corners and bytes per line among it),
//! the run-length packed pixels, and the palette's 768 bytes at the end of
//! the file. A byte above 192 is a run of the next byte, that many less
//! 192; any other byte (192 included, as Westwood's reader has it) is one
//! pixel. The palette's 8-bit components are taken down to the VGA's 6.
//!
//! port: WIN32LIB FILEPCX.CPP Read_PCX_File (as in Vanilla-Conquer
//! common/filepcx.cpp)

use crate::pal::{PALETTE_BYTES, Palette};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PcxError {
    #[error("the file is too short")]
    Truncated,
    #[error("not an 8-bit PCX picture")]
    NotPcx,
}

/// A decoded picture.
pub struct Pcx {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub palette: Palette,
}

const HEADER: usize = 128;

impl Pcx {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PcxError> {
        if bytes.len() < HEADER + PALETTE_BYTES {
            return Err(PcxError::Truncated);
        }
        let u16_at = |i: usize| usize::from(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
        // The original's check (`id != 10 && version != 5 && pixelsize != 8`)
        // turns away almost nothing; this asks for all three.
        if bytes[0] != 10 || bytes[3] != 8 {
            return Err(PcxError::NotPcx);
        }
        let (x, y, right, bottom) = (u16_at(4), u16_at(6), u16_at(8), u16_at(10));
        let width = (right + 1).checked_sub(x).ok_or(PcxError::NotPcx)?;
        let height = (bottom + 1).checked_sub(y).ok_or(PcxError::NotPcx)?;
        let per_line = u16_at(66);
        let mut data = bytes[HEADER..].iter().copied();
        let mut next = || data.next().ok_or(PcxError::Truncated);
        let mut pixels = vec![0u8; width * height];
        if per_line == width {
            // One run through the whole picture.
            let mut i = 0;
            while i < pixels.len() {
                let byte = next()?;
                if byte > 192 {
                    let run = usize::from(byte - 192);
                    let color = next()?;
                    let end = (i + run).min(pixels.len());
                    pixels[i..end].fill(color);
                    i += run;
                } else {
                    pixels[i] = byte;
                    i += 1;
                }
            }
        } else {
            // Line by line, the padding past the width thrown away.
            for row in pixels.chunks_mut(width.max(1)) {
                let mut i = 0;
                while i < width {
                    let byte = next()?;
                    if byte > 192 {
                        let run = usize::from(byte - 192);
                        let color = next()?;
                        let end = (i + run).min(width);
                        row[i..end].fill(color);
                        i += run;
                    } else {
                        row[i] = byte;
                        i += 1;
                    }
                }
                for _ in width..per_line {
                    next()?;
                }
            }
        }
        let raw: Vec<u8> = bytes[bytes.len() - PALETTE_BYTES..]
            .iter()
            .map(|v| v >> 2)
            .collect();
        let palette = Palette::from_bytes(&raw).map_err(|_| PcxError::Truncated)?;
        Ok(Pcx {
            width,
            height,
            pixels,
            palette,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(width: u16, height: u16, per_line: u16, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; HEADER];
        out[0] = 10;
        out[1] = 5;
        out[2] = 1;
        out[3] = 8;
        out[8..10].copy_from_slice(&(width - 1).to_le_bytes());
        out[10..12].copy_from_slice(&(height - 1).to_le_bytes());
        out[65] = 1;
        out[66..68].copy_from_slice(&per_line.to_le_bytes());
        out.extend_from_slice(data);
        out.push(12);
        out.extend((0..PALETTE_BYTES).map(|i| (i % 256) as u8));
        out
    }

    #[test]
    fn runs_and_single_pixels() {
        // A run of three 7s, a 192 (a pixel, not a run), then a 5.
        let pcx = Pcx::from_bytes(&file(5, 1, 5, &[195, 7, 192, 5])).unwrap();
        assert_eq!((pcx.width, pcx.height), (5, 1));
        assert_eq!(pcx.pixels, [7, 7, 7, 192, 5]);
        // 8-bit palette components, taken to 6 bits.
        assert_eq!(pcx.palette.raw(1), [3 >> 2, 4 >> 2, 5 >> 2]);
    }

    #[test]
    fn padded_lines_drop_the_padding() {
        let pcx = Pcx::from_bytes(&file(3, 2, 4, &[1, 2, 3, 9, 194, 4, 5, 9])).unwrap();
        assert_eq!(pcx.pixels, [1, 2, 3, 4, 4, 5]);
    }

    #[test]
    fn rejects_other_files() {
        assert!(Pcx::from_bytes(&[0; 1000]).is_err());
    }
}
