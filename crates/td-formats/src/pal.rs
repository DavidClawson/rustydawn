//! VGA palettes (`.PAL`): 256 colours of 6-bit red, green and blue, 768 bytes, no header.

/// The number of bytes in a palette file.
pub const PALETTE_BYTES: usize = 768;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a palette is {PALETTE_BYTES} bytes, got {0}")]
pub struct PaletteError(pub usize);

/// A 256-colour palette as stored: each component 0-63, as the VGA DAC took it.
#[derive(Clone, PartialEq, Eq)]
pub struct Palette {
    raw: [[u8; 3]; 256],
}

impl Palette {
    /// Parses a palette. Components above 63 are kept as stored; the VGA DAC ignored
    /// the top two bits, and [`Palette::rgb8`] does the same.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PaletteError> {
        if bytes.len() != PALETTE_BYTES {
            return Err(PaletteError(bytes.len()));
        }
        let (colours, _) = bytes.as_chunks::<3>();
        let mut raw = [[0u8; 3]; 256];
        raw.copy_from_slice(colours);
        Ok(Self { raw })
    }

    /// The stored 6-bit components of colour `index`.
    pub fn raw(&self, index: u8) -> [u8; 3] {
        self.raw[usize::from(index)]
    }

    /// Colour `index` as 8-bit RGB. Each 6-bit component `v` becomes `v << 2 | v >> 4`,
    /// so 0 stays 0 and 63 becomes 255. This is a presentation choice: the game itself
    /// only ever handed the 6-bit values to the hardware.
    pub fn rgb8(&self, index: u8) -> [u8; 3] {
        self.raw(index).map(|v| {
            let v = v & 0x3f;
            v << 2 | v >> 4
        })
    }

    /// Converts palette indices to RGBA bytes. Index 0 is the game's transparent
    /// colour in shapes; pass `transparent_zero` to give it alpha 0.
    pub fn to_rgba(&self, indices: &[u8], transparent_zero: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(indices.len() * 4);
        for &i in indices {
            let [r, g, b] = self.rgb8(i);
            let a = if transparent_zero && i == 0 { 0 } else { 255 };
            out.extend_from_slice(&[r, g, b, a]);
        }
        out
    }
}

impl std::fmt::Debug for Palette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Palette {{ 0: {:?}, 255: {:?}, .. }}",
            self.raw[0], self.raw[255]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_six_bit_components() {
        let mut bytes = vec![0u8; PALETTE_BYTES];
        bytes[3..6].copy_from_slice(&[63, 32, 1]);
        bytes[765..768].copy_from_slice(&[0xFF, 0x40, 0x3F]); // top bits ignored
        let pal = Palette::from_bytes(&bytes).unwrap();
        assert_eq!(pal.rgb8(0), [0, 0, 0]);
        assert_eq!(pal.rgb8(1), [255, 130, 4]);
        assert_eq!(pal.rgb8(255), [255, 0, 255]);
        assert_eq!(pal.raw(1), [63, 32, 1]);
    }

    #[test]
    fn rgba_with_transparent_zero() {
        let pal = Palette::from_bytes(&[63; PALETTE_BYTES]).unwrap();
        assert_eq!(
            pal.to_rgba(&[0, 5], true),
            [255, 255, 255, 0, 255, 255, 255, 255]
        );
        assert_eq!(pal.to_rgba(&[0], false), [255, 255, 255, 255]);
    }

    #[test]
    fn rejects_wrong_sizes() {
        assert_eq!(Palette::from_bytes(&[0; 767]), Err(PaletteError(767)));
    }
}
