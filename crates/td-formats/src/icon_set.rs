//! Icon sets: the art for terrain templates (`<template>.<theater suffix>`, e.g.
//! `SH1.TEM`). A template covers a rectangle of map cells; each cell shows one
//! 24×24 "icon" from the set.
//!
//! The file is the game's in-memory structure saved to disk, so all its offsets are
//! from the start of the file:
//!
//! ```text
//!  0 i16 width, height   icon size in pixels (24×24)
//!  4 i16 count           number of icons
//!  6 i16 allocated       (unused on disk)
//!  8 i32 size            size of the whole set
//! 12 i32 icons           offset of the pixel data: count × width × height bytes
//! 16 i32 palettes        (unused)
//! 20 i32 remaps          (unused)
//! 24 i32 trans_flag      offset of one byte per icon: non-zero means colour 0 is see-through
//! 28 i32 map             offset of the icon map: one byte per template cell, giving
//!                        the icon drawn there (or 0xFF for none)
//! ```
//!
//! port: WIN32LIB/TILE.H IControl_Type (C&C version), WIN32LIB/DrawMisc.cpp
//! Init_Stamps and Buffer_Draw_Stamp

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IconSetError {
    #[error("icon set header is truncated ({0} bytes)")]
    TooShort(usize),
    #[error("icon set has a bad icon size ({0}×{1})")]
    BadIconSize(i16, i16),
    #[error("icon set's {what} offset {offset} is outside the {len}-byte file")]
    BadOffset {
        what: &'static str,
        offset: i32,
        len: usize,
    },
}

/// One icon, ready to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp<'a> {
    /// `width × height` palette indices.
    pub pixels: &'a [u8],
    /// Colour 0 is see-through (otherwise every pixel is drawn).
    pub transparent: bool,
}

#[derive(Debug, Clone)]
pub struct IconSet {
    data: Vec<u8>,
    width: u16,
    height: u16,
    count: u16,
    icons: usize,
    trans_flag: usize,
    map: usize,
}

impl IconSet {
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, IconSetError> {
        if data.len() < 32 {
            return Err(IconSetError::TooShort(data.len()));
        }
        let i16_at = |i: usize| i16::from_le_bytes([data[i], data[i + 1]]);
        let i32_at =
            |i: usize| i32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        let (width, height) = (i16_at(0), i16_at(2));
        if width <= 0 || height <= 0 {
            return Err(IconSetError::BadIconSize(width, height));
        }
        let offset = |what, at| {
            let offset = i32_at(at);
            usize::try_from(offset)
                .ok()
                .filter(|&o| o <= data.len())
                .ok_or(IconSetError::BadOffset {
                    what,
                    offset,
                    len: data.len(),
                })
        };
        Ok(Self {
            width: width as u16,
            height: height as u16,
            // Init_Stamps zero-extends the count (movzx).
            count: i16_at(4) as u16,
            icons: offset("icon data", 12)?,
            trans_flag: offset("transparency table", 24)?,
            map: offset("icon map", 28)?,
            data,
        })
    }

    /// Icon width in pixels.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Icon height in pixels.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// The number of icons, as stored in the header.
    pub fn count(&self) -> u16 {
        self.count
    }

    /// The icon map's entry for template cell `icon`: the stored icon drawn there,
    /// or 0xFF for none. `None` if the file ends first.
    pub fn map_entry(&self, icon: u8) -> Option<u8> {
        self.data.get(self.map + usize::from(icon)).copied()
    }

    /// The icon drawn for template cell `icon`, or `None` if nothing is drawn there.
    /// Like the original, an icon number at or past the header's count draws nothing.
    pub fn stamp(&self, icon: u8) -> Option<Stamp<'_>> {
        let actual = self.map_entry(icon)?;
        if u16::from(actual) >= self.count {
            return None;
        }
        let size = usize::from(self.width) * usize::from(self.height);
        let start = self.icons + usize::from(actual) * size;
        Some(Stamp {
            pixels: self.data.get(start..start + size)?,
            transparent: self
                .data
                .get(self.trans_flag + usize::from(actual))
                .copied()?
                != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2×2-pixel icon set with two icons; the map has three cells: icon 1, nothing,
    /// icon 0. Icon 1 is transparent.
    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 32];
        let put16 =
            |d: &mut Vec<u8>, at: usize, v: i16| d[at..at + 2].copy_from_slice(&v.to_le_bytes());
        let put32 =
            |d: &mut Vec<u8>, at: usize, v: i32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put16(&mut d, 0, 2);
        put16(&mut d, 2, 2);
        put16(&mut d, 4, 2);
        put32(&mut d, 12, 32); // icons
        put32(&mut d, 24, 40); // transparency
        put32(&mut d, 28, 42); // map
        d.extend_from_slice(&[1, 2, 3, 4, 0, 6, 0, 8]); // icon 0, icon 1
        d.extend_from_slice(&[0, 1]); // transparency flags
        d.extend_from_slice(&[1, 0xFF, 0]); // map
        d
    }

    #[test]
    fn maps_template_cells_to_icons() {
        let set = IconSet::from_bytes(sample()).unwrap();
        assert_eq!((set.width(), set.height(), set.count()), (2, 2, 2));
        assert_eq!(
            set.stamp(0),
            Some(Stamp {
                pixels: &[0, 6, 0, 8],
                transparent: true
            })
        );
        assert_eq!(set.map_entry(1), Some(0xFF));
        assert_eq!(set.stamp(1), None);
        assert_eq!(
            set.stamp(2),
            Some(Stamp {
                pixels: &[1, 2, 3, 4],
                transparent: false
            })
        );
        assert_eq!(set.stamp(3), None, "past the end of the file");
    }

    #[test]
    fn rejects_bad_headers() {
        assert_eq!(
            IconSet::from_bytes(vec![0; 31]).unwrap_err(),
            IconSetError::TooShort(31)
        );
        let mut bad = sample();
        bad[28..32].copy_from_slice(&1000i32.to_le_bytes());
        assert!(matches!(
            IconSet::from_bytes(bad),
            Err(IconSetError::BadOffset { .. })
        ));
    }
}
