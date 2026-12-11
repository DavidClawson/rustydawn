//! The game's two random number generators.
//!
//! - [`CrtRand`]: the C runtime's `rand()`. In Tiberian Dawn `Random_Pick` goes
//!   through `IRandom`, which calls `rand()`, so this is the main gameplay
//!   generator: every new vehicle, soldier and building rolls it (the "lemon"
//!   check), and so do combat, infantry fidgets, Tiberium art and much more. The
//!   Remastered DLL never seeds it in single player, so a game starts from the
//!   runtime's initial state, 1; multiplayer seeds it with the shared `Seed`.
//! - [`SimRandom`]: RAND.CPP's 256-entry table, behind `Sim_Random_Pick`. The
//!   original uses it for things like sound choices and particle effects.
//!
//! The oracle (tools/oracle) reports both after every tick.

/// The Microsoft C runtime's `rand()`: the runtime the Remastered DLL builds with.
///
/// port: MSVC CRT rand/srand (used by WIN32LIB/IRANDOM.CPP IRandom)
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CrtRand {
    state: u32,
    calls: u32,
}

impl CrtRand {
    pub fn new(seed: u32) -> Self {
        Self {
            state: seed,
            calls: 0,
        }
    }

    /// The generator's internal state (what `srand` sets).
    pub fn state(&self) -> u32 {
        self.state
    }

    /// How many times [`rand`](Self::rand) has been called: the oracle reports the same.
    pub fn calls(&self) -> u32 {
        self.calls
    }

    /// The next value, 0 to 32767.
    pub fn rand(&mut self) -> i32 {
        self.calls = self.calls.wrapping_add(1);
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7FFF) as i32
    }

    /// A value from `min` to `max` inclusive (either order), by masking `rand()` to the
    /// smallest covering power of two and retrying values that are too large.
    ///
    /// port: WIN32LIB/IRANDOM.CPP IRandom
    pub fn irandom(&mut self, min: i32, max: i32) -> i32 {
        let (min, max) = if min > max { (max, min) } else { (min, max) };
        let mask = random_mask(max - min);
        loop {
            let num = (self.rand() & mask) + min;
            if num <= max {
                return num;
            }
        }
    }
}

/// The table behind `Sim_Random`: a fixed permutation of 0..=255 walked by a
/// wrapping byte index.
///
/// port: RAND.CPP Sim_Random (`_randvals`, `SimRandIndex`)
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SimRandom {
    index: u8,
}

#[rustfmt::skip]
const SIM_RANDOM_VALUES: [u8; 256] = [
    0x47, 0xce, 0xc6, 0x6e, 0xd7, 0x9f, 0x98, 0x29, 0x92, 0x0c, 0x74, 0xa2,
    0x65, 0x20, 0x4b, 0x4f, 0x1e, 0xed, 0x3a, 0xdf, 0xa5, 0x7d, 0xb5, 0xc8,
    0x86, 0x01, 0x81, 0xca, 0xf1, 0x17, 0xd6, 0x23, 0xe1, 0xbd, 0x0e, 0xe4,
    0x62, 0xfa, 0xd9, 0x5c, 0x68, 0xf5, 0x7f, 0xdc, 0xe7, 0xb9, 0xc4, 0xb3,
    0x7a, 0xd8, 0x06, 0x3e, 0xeb, 0x09, 0x1a, 0x31, 0x3f, 0x46, 0x28, 0x12,
    0xf0, 0x10, 0x84, 0x76, 0x3b, 0xc5, 0x53, 0x18, 0x14, 0x73, 0x7e, 0x59,
    0x48, 0x93, 0xaa, 0x1d, 0x5d, 0x79, 0x24, 0x61, 0x1b, 0xfd, 0x2b, 0xa8,
    0xc2, 0xdb, 0xe8, 0x2a, 0xb0, 0x25, 0x95, 0xab, 0x96, 0x83, 0xfc, 0x5f,
    0x9c, 0x32, 0x78, 0x9a, 0x9e, 0xe2, 0x8e, 0x35, 0x4c, 0x41, 0xa1, 0x69,
    0x5a, 0xfe, 0xa7, 0xa4, 0xf6, 0x6d, 0xc1, 0x58, 0x0a, 0xcf, 0xea, 0xc3,
    0xba, 0x85, 0x99, 0x8d, 0x36, 0xb6, 0xdd, 0xd3, 0x04, 0xe6, 0x45, 0x0d,
    0x60, 0xae, 0xa3, 0x22, 0x4d, 0xe9, 0xc9, 0x9b, 0xb7, 0x0f, 0x02, 0x42,
    0xf9, 0x0b, 0x8f, 0x43, 0x44, 0x87, 0x70, 0xbe, 0xe3, 0xf8, 0xee, 0xa9,
    0xbc, 0xc0, 0x67, 0x33, 0x16, 0x37, 0x57, 0xad, 0x5e, 0x9d, 0x64, 0x40,
    0x54, 0x05, 0x2c, 0xe0, 0xb2, 0x97, 0x08, 0xaf, 0x75, 0x8a, 0x5b, 0xfb,
    0x4e, 0xbf, 0x91, 0xf3, 0xcb, 0x7c, 0x63, 0xef, 0x89, 0x52, 0x6c, 0x2f,
    0x21, 0x4a, 0xf7, 0xcd, 0x2e, 0xf4, 0xc7, 0x6f, 0x19, 0xb1, 0x66, 0xcc,
    0x90, 0x8c, 0x50, 0x51, 0x26, 0x7b, 0xda, 0x49, 0x80, 0x30, 0x55, 0x1f,
    0xd2, 0xb4, 0xd1, 0xd5, 0x6b, 0xf2, 0x72, 0xbb, 0x13, 0x3d, 0xff, 0x15,
    0x38, 0xe5, 0xd4, 0xde, 0x2d, 0x27, 0x94, 0xa0, 0xd0, 0x39, 0x82, 0x8b,
    0x03, 0xac, 0x3c, 0x34, 0x77, 0xb8, 0xec, 0x00, 0x07, 0x1c, 0x88, 0xa6,
    0x56, 0x11, 0x71, 0x6a,
];

impl SimRandom {
    pub fn new() -> Self {
        Self::default()
    }

    /// The table index (C++ `SimRandIndex`, as a byte): the oracle reports it.
    pub fn index(&self) -> u8 {
        self.index
    }

    /// The next value, 0 to 255. The index advances before the read, so the first
    /// value is the table's second entry.
    ///
    /// port: RAND.CPP Sim_Random
    pub fn draw(&mut self) -> u8 {
        self.index = self.index.wrapping_add(1);
        SIM_RANDOM_VALUES[usize::from(self.index)]
    }

    /// A value from `min` to `max` inclusive, scaled from one table draw.
    ///
    /// port: RAND.CPP Sim_IRandom
    pub fn irandom(&mut self, min: i32, max: i32) -> i32 {
        let value = u32::from(self.draw());
        crate::fixed::fixed_to_cardinal((max - min) as u32, value) as i32 + min
    }
}

/// The Westwood library's own byte generator (`Random()`), a shift register
/// over `RandNumb`. The single-player game never seeds it, so it starts at
/// the library's constant. Only the blossom tree's spores use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WwRandom {
    state: u32,
}

impl Default for WwRandom {
    fn default() -> Self {
        Self { state: 0x1234_9876 }
    }
}

impl WwRandom {
    /// The next byte.
    ///
    /// port: WIN32LIB/IRANDOM.CPP Random (the assembly, step by step)
    pub fn random(&mut self) -> u8 {
        let mut b = self.state.to_le_bytes();
        let al = b[0] >> 2;
        // shr al,1 twice: the carry is bit 1 of byte 0.
        let mut carry = (b[0] >> 1) & 1;
        // rcl byte 2, then byte 1.
        let c2 = b[2] >> 7;
        b[2] = (b[2] << 1) | carry;
        carry = c2;
        let c1 = b[1] >> 7;
        b[1] = (b[1] << 1) | carry;
        carry = c1;
        // cmc; sbb al,[byte 0]; shr al,1 (the carry is bit 0).
        carry ^= 1;
        let al = al.wrapping_sub(b[0]).wrapping_sub(carry);
        carry = al & 1;
        // rcr byte 0.
        b[0] = (b[0] >> 1) | (carry << 7);
        self.state = u32::from_le_bytes(b);
        b[0] ^ b[1]
    }
}

/// All ones up to and including the highest set bit of `max`; 1 when `max` is 0.
///
/// port: WIN32LIB/IRANDOM.CPP Get_Random_Mask
fn random_mask(max: i32) -> i32 {
    if max == 0 {
        return 1;
    }
    let highest = 31 - (max as u32).leading_zeros();
    ((1u64 << (highest + 1)) - 1) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_msvc_sequence() {
        // Published values of MSVC rand() after srand(1) and srand(0).
        let mut r = CrtRand::new(1);
        assert_eq!([r.rand(), r.rand(), r.rand()], [41, 18467, 6334]);
        let mut r = CrtRand::new(0);
        assert_eq!(r.rand(), 38);
    }

    #[test]
    fn sim_random_walks_the_table() {
        let mut r = SimRandom::new();
        assert_eq!(r.draw(), 0xce);
        assert_eq!(r.index(), 1);
        for _ in 0..254 {
            r.draw();
        }
        // The byte index wraps to 0, the table's first entry.
        assert_eq!(r.draw(), 0x47);
        assert_eq!(r.index(), 0);
        let mut seen = SIM_RANDOM_VALUES.to_vec();
        seen.sort_unstable();
        assert_eq!(seen, (0..=255).collect::<Vec<u8>>(), "a permutation");
    }

    #[test]
    fn sim_irandom_scales_one_draw() {
        let mut r = SimRandom::new();
        // 0xCE = 206: 10 * 206 / 256 rounded = 8.
        assert_eq!(r.irandom(0, 10), 8);
        assert_eq!(r.irandom(5, 5), 5);
    }

    #[test]
    fn masks_cover_the_range() {
        assert_eq!(random_mask(0), 1);
        assert_eq!(random_mask(1), 1);
        assert_eq!(random_mask(11), 15);
        assert_eq!(random_mask(16), 31);
    }

    #[test]
    fn irandom_stays_in_range() {
        let mut r = CrtRand::new(7);
        for _ in 0..1000 {
            let v = r.irandom(17, 6);
            assert!((6..=17).contains(&v));
        }
        // A zero-width range masks with 1, so it retries until rand() is even.
        assert_eq!(CrtRand::new(1).irandom(5, 5), 5);
    }
}
