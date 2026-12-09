//! The original's 8.8 fixed-point ratios: 0x0100 is 1.0. Strengths in scenario
//! files and health ratios use them.

/// Converts a ratio of `base` back into a whole number: `base * fixed / 256`,
/// rounded to nearest. A result too big for 24 bits before the shift comes back as
/// 0xFFFF. The multiply wraps at 32 bits, as the original's `mul` keeps only EAX.
///
/// port: MiscAsm.cpp Fixed_To_Cardinal
pub fn fixed_to_cardinal(base: u32, fixed: u32) -> u32 {
    let n = base.wrapping_mul(fixed).wrapping_add(0x80);
    if n & 0xFF00_0000 != 0 { 0xFFFF } else { n >> 8 }
}

/// Expresses `cardinal` as a ratio of `base`: `cardinal * 256 / base`, rounded
/// down. A zero base gives 0xFFFF.
///
/// port: MiscAsm.cpp Cardinal_To_Fixed
pub fn cardinal_to_fixed(base: u32, cardinal: u32) -> u32 {
    (cardinal << 8).checked_div(base).unwrap_or(0xFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_strengths() {
        assert_eq!(fixed_to_cardinal(400, 256), 400);
        assert_eq!(fixed_to_cardinal(400, 128), 200);
        // 300 * 1/256 = 1.17, rounds to 1.
        assert_eq!(fixed_to_cardinal(300, 1), 1);
        assert_eq!(fixed_to_cardinal(100, 0), 0);
        assert_eq!(cardinal_to_fixed(400, 200), 0x80);
        assert_eq!(cardinal_to_fixed(400, 199), 0x7F);
    }

    #[test]
    fn overflow_and_zero_base_saturate() {
        assert_eq!(fixed_to_cardinal(0x10000, 0x100), 0xFFFF);
        assert_eq!(cardinal_to_fixed(0, 5), 0xFFFF);
    }
}
