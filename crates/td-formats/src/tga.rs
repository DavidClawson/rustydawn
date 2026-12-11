//! TGA pictures, as the Remastered Collection keeps its units', buildings'
//! and effects' frames: true colour, 24 or 32 bits, plain or run-length
//! packed (types 2 and 10), turned into RGBA rows from the top.

#[derive(Debug, thiserror::Error)]
pub enum TgaError {
    #[error("not a TGA picture: {0}")]
    Bad(String),
    #[error("TGA type {0} at {1} bits isn't supported")]
    Unsupported(u8, u8),
}

/// A decoded picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel, rows from the top.
    pub pixels: Vec<u8>,
}

/// Decodes a true-colour TGA.
pub fn decode(bytes: &[u8]) -> Result<Rgba, TgaError> {
    let bad = |why: &str| TgaError::Bad(why.into());
    if bytes.len() < 18 {
        return Err(bad("short header"));
    }
    let id_length = usize::from(bytes[0]);
    let colour_map = bytes[1];
    let kind = bytes[2];
    let width = u16::from_le_bytes([bytes[12], bytes[13]]);
    let height = u16::from_le_bytes([bytes[14], bytes[15]]);
    let depth = bytes[16];
    let descriptor = bytes[17];
    if colour_map != 0 || !matches!(kind, 2 | 10) || !matches!(depth, 24 | 32) {
        return Err(TgaError::Unsupported(kind, depth));
    }
    let step = usize::from(depth / 8);
    let count = usize::from(width) * usize::from(height);
    let mut data = bytes
        .get(18 + id_length..)
        .ok_or_else(|| bad("short"))?
        .iter()
        .copied();
    let next = |data: &mut dyn Iterator<Item = u8>| -> Option<[u8; 4]> {
        let b = data.next()?;
        let g = data.next()?;
        let r = data.next()?;
        let a = if step == 4 { data.next()? } else { 255 };
        Some([r, g, b, a])
    };
    let mut pixels: Vec<[u8; 4]> = Vec::with_capacity(count);
    if kind == 2 {
        for _ in 0..count {
            pixels.push(next(&mut data).ok_or_else(|| bad("short pixels"))?);
        }
    } else {
        while pixels.len() < count {
            let header = data.next().ok_or_else(|| bad("short packet"))?;
            let run = usize::from(header & 0x7F) + 1;
            if header & 0x80 != 0 {
                let p = next(&mut data).ok_or_else(|| bad("short packet"))?;
                pixels.extend(std::iter::repeat_n(p, run));
            } else {
                for _ in 0..run {
                    pixels.push(next(&mut data).ok_or_else(|| bad("short packet"))?);
                }
            }
        }
        pixels.truncate(count);
    }
    // Bit 5: rows from the top; otherwise from the bottom. Bit 4: from the
    // right.
    let (w, h) = (usize::from(width), usize::from(height));
    let mut out = vec![0; count * 4];
    for y in 0..h {
        let from_y = if descriptor & 0x20 != 0 { y } else { h - 1 - y };
        for x in 0..w {
            let from_x = if descriptor & 0x10 != 0 { w - 1 - x } else { x };
            out[(y * w + x) * 4..][..4].copy_from_slice(&pixels[from_y * w + from_x]);
        }
    }
    Ok(Rgba {
        width: u32::from(width),
        height: u32::from(height),
        pixels: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: u8, depth: u8, descriptor: u8) -> Vec<u8> {
        let mut h = vec![
            0, 0, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, depth, descriptor,
        ];
        h[0] = 0;
        h
    }

    #[test]
    fn rows_stored_from_the_bottom_come_out_from_the_top() {
        let mut bytes = header(2, 32, 0);
        // BGRA: the bottom row (red, green), then the top (blue, clear).
        bytes.extend_from_slice(&[0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 0, 0, 0, 0]);
        let p = decode(&bytes).unwrap();
        assert_eq!((p.width, p.height), (2, 2));
        assert_eq!(&p.pixels[..8], &[0, 0, 255, 255, 0, 0, 0, 0], "top row");
        assert_eq!(&p.pixels[8..], &[255, 0, 0, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn runs_unpack() {
        let mut bytes = header(10, 24, 0x20);
        // Three of one grey, then one raw white.
        bytes.extend_from_slice(&[0x82, 9, 9, 9, 0x00, 255, 255, 255]);
        let p = decode(&bytes).unwrap();
        assert_eq!(&p.pixels[..4], &[9, 9, 9, 255]);
        assert_eq!(&p.pixels[12..], &[255, 255, 255, 255]);
    }
}
