//! Bitmap fonts (`.FNT`, e.g. `VCR.FNT`): each character's width, the rows
//! it fills, and 4-bit pixels that a 16-colour palette turns into palette
//! indices when printed.
//!
//! ```text
//!  0 u16 size            of the file
//!  2 u8  compress, u8 blocks
//!  4 u16 info            offset of: u16 (unused), u8 (unused), u8 last
//!                        character, u8 height, u8 widest
//!  6 u16 offsets         offset of a u16 per character: its pixel data
//!  8 u16 widths          offset of a u8 per character: its width
//! 10 u16 data            (unused)
//! 12 u16 lines           offset of a u16 per character: the low byte is
//!                        the blank rows above it, the high byte the rows
//!                        of pixels that follow
//! ```
//!
//! Pixel data is two pixels a byte, low nibble first, rounded up to whole
//! bytes per row.
//!
//! port: WIN32LIB/FONT.CPP Set_Font, Char_Pixel_Width, String_Pixel_Width;
//! the text printer from Vanilla-Conquer's common/font.cpp Buffer_Print (the
//! Remaster's is assembly left out of its source)

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FontError {
    #[error("font is truncated")]
    Truncated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    bytes: Vec<u8>,
    offsets: usize,
    widths: usize,
    lines: usize,
    count: usize,
    /// Every character's full height.
    pub height: u8,
}

impl Font {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, FontError> {
        let u16_at = |at: usize| {
            bytes
                .get(at..at + 2)
                .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
                .ok_or(FontError::Truncated)
        };
        let info = u16_at(4)?;
        let (offsets, widths, lines) = (u16_at(6)?, u16_at(8)?, u16_at(12)?);
        let count = usize::from(*bytes.get(info + 3).ok_or(FontError::Truncated)?) + 1;
        let height = *bytes.get(info + 4).ok_or(FontError::Truncated)?;
        if bytes.len()
            < (offsets + count * 2)
                .max(widths + count)
                .max(lines + count * 2)
        {
            return Err(FontError::Truncated);
        }
        Ok(Self {
            bytes,
            offsets,
            widths,
            lines,
            count,
            height,
        })
    }

    /// A character's width in pixels (0 for one the font lacks).
    pub fn char_width(&self, c: u8) -> usize {
        if usize::from(c) < self.count {
            usize::from(self.bytes[self.widths + usize::from(c)])
        } else {
            0
        }
    }

    /// A line's width: each character's width plus `spacing`.
    ///
    /// port: FONT.CPP String_Pixel_Width (one line), Char_Pixel_Width
    pub fn text_width(&self, text: &[u8], spacing: i32) -> i32 {
        text.iter()
            .map(|&c| self.char_width(c) as i32 + spacing)
            .sum()
    }

    /// Prints one line into a page of palette indices `width` wide, its
    /// top-left at (x, y), each character followed by `spacing` pixels. Each
    /// pixel's 4-bit value picks from `colors`, and 0 there leaves the page
    /// alone. Characters that would cross the page's edge are left out.
    ///
    /// port: Buffer_Print (one line, colour 0 of the font palette TBLACK)
    pub fn print(
        &self,
        page: &mut [u8],
        width: usize,
        text: &[u8],
        (mut x, y): (i32, i32),
        spacing: i32,
        colors: &[u8; 16],
    ) {
        let height = page.len() / width.max(1);
        for &c in text {
            let w = self.char_width(c);
            let index = usize::from(c);
            if index < self.count && x >= 0 && y >= 0 {
                let at = |base: usize| {
                    let i = base + index * 2;
                    usize::from(u16::from_le_bytes([self.bytes[i], self.bytes[i + 1]]))
                };
                let (data, line) = (at(self.offsets), at(self.lines));
                let (top, rows) = (line & 0xFF, line >> 8);
                let stride = w.div_ceil(2);
                let (x0, y0) = (x as usize, y as usize + top);
                if x0 + w <= width && y0 + rows <= height {
                    for row in 0..rows {
                        for col in 0..w {
                            let Some(&byte) = self.bytes.get(data + row * stride + col / 2) else {
                                continue;
                            };
                            let nibble = if col % 2 == 0 { byte & 0x0F } else { byte >> 4 };
                            let color = colors[usize::from(nibble)];
                            if color != 0 {
                                page[(y0 + row) * width + x0 + col] = color;
                            }
                        }
                    }
                }
            }
            x += w as i32 + spacing;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font of two characters: 0 is empty, 1 is 3 wide, one blank row
    /// then two rows of pixels.
    fn tiny() -> Font {
        let mut f = vec![0u8; 20];
        // info at 14: unused u16, unused u8, last character 1, height 4, widest 3.
        f[4] = 14;
        f[14..20].copy_from_slice(&[0, 0, 0, 1, 4, 3]);
        let offsets = f.len();
        f.extend([0, 0, 0, 0]);
        let widths = f.len();
        f.extend([0, 3]);
        let lines = f.len();
        f.extend([0, 0, 1, 2]);
        let data = f.len();
        // Rows: pixels 1,2,0 and 0,3,1, two bytes each.
        f.extend([0x21, 0x00, 0x30, 0x01]);
        f[offsets + 2..offsets + 4].copy_from_slice(&(data as u16).to_le_bytes());
        f[6] = offsets as u8;
        f[8] = widths as u8;
        f[12] = lines as u8;
        Font::from_bytes(f).unwrap()
    }

    #[test]
    fn prints_through_the_colour_table() {
        let font = tiny();
        assert_eq!((font.height, font.char_width(1)), (4, 3));
        assert_eq!(font.text_width(&[1, 1], 1), 8);
        let mut page = vec![9u8; 4 * 4];
        let mut colors = [0u8; 16];
        colors[1] = 15;
        colors[2] = 12;
        font.print(&mut page, 4, &[1], (0, 0), 1, &colors);
        #[rustfmt::skip]
        assert_eq!(page, [
            9, 9, 9, 9,
            15, 12, 9, 9,
            9, 9, 15, 9,
            9, 9, 9, 9,
        ]);
    }
}
