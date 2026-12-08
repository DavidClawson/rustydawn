//! The C runtime random numbers the game used for a few non-synchronised choices,
//! such as which Tiberium art each cell gets at scenario start.
//!
//! These are not the game's synchronised RNG (RAND.CPP `Sim_Random`), which comes in
//! a later phase. The original seeds the C runtime from the clock in single player
//! (INIT.CPP `srand(timeGetTime())`), so these choices differ every game. Callers here
//! pass an explicit seed instead, which keeps tests and renders reproducible.

/// The Microsoft C runtime's `rand()`: the runtime the Remastered DLL builds with.
///
/// port: MSVC CRT rand/srand (used by WIN32LIB/IRANDOM.CPP IRandom)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrtRand {
    state: u32,
}

impl CrtRand {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// The next value, 0 to 32767.
    pub fn rand(&mut self) -> i32 {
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
