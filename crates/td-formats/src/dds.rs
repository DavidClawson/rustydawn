//! DDS pictures, as the Remastered Collection keeps its terrain (a picture
//! for each template's cell, each tree's and smudge's frame): the first
//! picture only (no smaller ones), block-compressed DXT1, DXT3 or DXT5, or
//! plain 32-bit colour, turned into RGBA rows from the top.

use crate::tga::Rgba;

const MAGIC: &[u8; 4] = b"DDS ";
const FOURCC: u32 = 0x4;
const RGB: u32 = 0x40;

#[derive(Debug, thiserror::Error)]
pub enum DdsError {
    #[error("not a DDS picture: {0}")]
    Bad(String),
    #[error("DDS pixel format {0} isn't supported")]
    Unsupported(String),
}

/// Decodes a DDS picture's largest picture.
pub fn decode(bytes: &[u8]) -> Result<Rgba, DdsError> {
    let bad = |why: &str| DdsError::Bad(why.into());
    if bytes.len() < 128 || &bytes[..4] != MAGIC {
        return Err(bad("no DDS header"));
    }
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"));
    let (height, width) = (word(12), word(16));
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(bad(&format!("{width}×{height}")));
    }
    let format_flags = word(80);
    let fourcc = &bytes[84..88];
    let data = &bytes[128..];
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; w * h * 4];
    if format_flags & FOURCC != 0 {
        let (block_size, kind) = match fourcc {
            b"DXT1" => (8, 1),
            b"DXT3" => (16, 3),
            b"DXT5" => (16, 5),
            other => {
                return Err(DdsError::Unsupported(
                    String::from_utf8_lossy(other).into_owned(),
                ));
            }
        };
        let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
        if data.len() < bw * bh * block_size {
            return Err(bad("short data"));
        }
        for by in 0..bh {
            for bx in 0..bw {
                let block = &data[(by * bw + bx) * block_size..][..block_size];
                let pixels = match kind {
                    1 => colour_block(block, true),
                    3 => {
                        let mut p = colour_block(&block[8..], false);
                        for (i, px) in p.iter_mut().enumerate() {
                            let nibble = (block[i / 2] >> ((i % 2) * 4)) & 0xF;
                            px[3] = nibble * 17;
                        }
                        p
                    }
                    _ => {
                        let mut p = colour_block(&block[8..], false);
                        let alphas = alpha_block(&block[..8]);
                        for (px, a) in p.iter_mut().zip(alphas) {
                            px[3] = a;
                        }
                        p
                    }
                };
                for (i, px) in pixels.iter().enumerate() {
                    let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                    if x < w && y < h {
                        out[(y * w + x) * 4..][..4].copy_from_slice(px);
                    }
                }
            }
        }
    } else if format_flags & RGB != 0 && word(88) == 32 {
        let masks = [word(92), word(96), word(100), word(104)];
        if data.len() < w * h * 4 {
            return Err(bad("short data"));
        }
        for (i, px) in data[..w * h * 4].as_chunks::<4>().0.iter().enumerate() {
            let v = u32::from_le_bytes(*px);
            for (c, &mask) in masks.iter().enumerate() {
                out[i * 4 + c] = if mask == 0 {
                    255
                } else {
                    ((v & mask) >> mask.trailing_zeros()) as u8
                };
            }
        }
    } else {
        return Err(DdsError::Unsupported(format!("flags {format_flags:#x}")));
    }
    Ok(Rgba {
        width,
        height,
        pixels: out,
    })
}

/// A 5:6:5 colour as RGB.
fn rgb565(c: u16) -> [u32; 3] {
    let r = u32::from(c >> 11) & 31;
    let g = u32::from(c >> 5) & 63;
    let b = u32::from(c) & 31;
    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

/// A colour block's 16 pixels. DXT1's (`one_bit`) has a see-through
/// colour when its first colour is no greater than its second.
fn colour_block(block: &[u8], one_bit: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |wa: u32, wb: u32| -> [u8; 4] {
        let d = wa + wb;
        [
            ((a[0] * wa + b[0] * wb) / d) as u8,
            ((a[1] * wa + b[1] * wb) / d) as u8,
            ((a[2] * wa + b[2] * wb) / d) as u8,
            255,
        ]
    };
    let palette = if c0 > c1 || !one_bit {
        [mix(1, 0), mix(0, 1), mix(2, 1), mix(1, 2)]
    } else {
        [mix(1, 0), mix(0, 1), mix(1, 1), [0, 0, 0, 0]]
    };
    let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|i| palette[((bits >> (2 * i)) & 3) as usize])
}

/// A DXT5 alpha block's 16 alphas.
fn alpha_block(block: &[u8]) -> [u8; 16] {
    let (a0, a1) = (u32::from(block[0]), u32::from(block[1]));
    let mut table = [0u8; 8];
    table[0] = a0 as u8;
    table[1] = a1 as u8;
    if a0 > a1 {
        for i in 1..7 {
            table[i + 1] = (((7 - i as u32) * a0 + i as u32 * a1) / 7) as u8;
        }
    } else {
        for i in 1..5 {
            table[i + 1] = (((5 - i as u32) * a0 + i as u32 * a1) / 5) as u8;
        }
        table[6] = 0;
        table[7] = 255;
    }
    let mut bits = 0u64;
    for (i, &b) in block[2..8].iter().enumerate() {
        bits |= u64::from(b) << (8 * i);
    }
    std::array::from_fn(|i| table[((bits >> (3 * i)) & 7) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(width: u32, height: u32, fourcc: &[u8; 4]) -> Vec<u8> {
        let mut h = vec![0u8; 128];
        h[..4].copy_from_slice(MAGIC);
        h[4..8].copy_from_slice(&124u32.to_le_bytes());
        h[12..16].copy_from_slice(&height.to_le_bytes());
        h[16..20].copy_from_slice(&width.to_le_bytes());
        h[80..84].copy_from_slice(&FOURCC.to_le_bytes());
        h[84..88].copy_from_slice(fourcc);
        h
    }

    #[test]
    fn a_dxt5_block_decodes() {
        let mut bytes = header(4, 4, b"DXT5");
        // Alpha: 255 and 0, the first pixel index 0 (255), the rest 1 (0).
        bytes.extend_from_slice(&[255, 0]);
        let mut bits = 0u64;
        for i in 1..16 {
            bits |= 1 << (3 * i);
        }
        bytes.extend_from_slice(&bits.to_le_bytes()[..6]);
        // Colour: pure red and pure blue; the first pixel red, the rest the
        // two-thirds-red mix.
        bytes.extend_from_slice(&0xF800u16.to_le_bytes());
        bytes.extend_from_slice(&0x001Fu16.to_le_bytes());
        let mut index = 0u32;
        for i in 1..16 {
            index |= 2 << (2 * i);
        }
        bytes.extend_from_slice(&index.to_le_bytes());
        let p = decode(&bytes).unwrap();
        assert_eq!((p.width, p.height), (4, 4));
        assert_eq!(&p.pixels[..4], &[255, 0, 0, 255]);
        assert_eq!(&p.pixels[4..8], &[170, 0, 85, 0]);
    }

    #[test]
    fn dxt1_has_a_see_through_colour() {
        let mut bytes = header(4, 4, b"DXT1");
        // The first colour no greater than the second: index 3 is clear.
        bytes.extend_from_slice(&0x0000u16.to_le_bytes());
        bytes.extend_from_slice(&0xFFFFu16.to_le_bytes());
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        let p = decode(&bytes).unwrap();
        assert_eq!(&p.pixels[..4], &[0, 0, 0, 0]);
    }
}
