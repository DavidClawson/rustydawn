//! Westwood's filename hash, used as the key for every file stored in a MIX archive.

/// The hash of `data`, exactly as the original computes it.
///
/// The bytes are read as little-endian 32-bit words; each word is added to the running
/// value after rotating it left by one bit. A final partial word (1-3 bytes) is
/// zero-padded at the top and folded in the same way.
///
/// port: MiscAsm.cpp Calculate_CRC (x86 assembly; the `ror` sequence on the remainder
/// bytes places them little-endian in the low bytes of the word)
pub fn calculate_crc(data: &[u8]) -> u32 {
    let mut crc: u32 = 0;
    let (words, rest) = data.as_chunks::<4>();
    for word in words {
        crc = crc.rotate_left(1).wrapping_add(u32::from_le_bytes(*word));
    }
    if !rest.is_empty() {
        let mut padded = [0u8; 4];
        padded[..rest.len()].copy_from_slice(rest);
        crc = crc.rotate_left(1).wrapping_add(u32::from_le_bytes(padded));
    }
    crc
}

/// The MIX key for a filename: the name is uppercased first, as the lookup does.
///
/// port: MIXFILE.CPP MixFileClass::Offset (`strupr` then `Calculate_CRC`)
pub fn filename_id(name: &str) -> u32 {
    calculate_crc(name.to_ascii_uppercase().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_is_zero() {
        // The assembly takes the `jecxz fini` branch and returns the initial 0.
        assert_eq!(calculate_crc(b""), 0);
    }

    #[test]
    fn whole_words_are_little_endian() {
        assert_eq!(calculate_crc(b"ABCD"), 0x4443_4241);
        let first = 0x4443_4241u32;
        assert_eq!(
            calculate_crc(b"ABCDEFGH"),
            first.rotate_left(1).wrapping_add(0x4847_4645)
        );
    }

    #[test]
    fn remainder_bytes_land_in_the_low_bytes() {
        assert_eq!(calculate_crc(b"A"), 0x41);
        assert_eq!(calculate_crc(b"AB"), 0x4241);
        assert_eq!(calculate_crc(b"ABC"), 0x43_4241);
        let first = 0x4443_4241u32;
        assert_eq!(
            calculate_crc(b"ABCDE"),
            first.rotate_left(1).wrapping_add(0x45)
        );
    }

    #[test]
    fn rotation_wraps_the_top_bit() {
        // 0x80000000 rotated left once is 1, plus the next word.
        assert_eq!(calculate_crc(&[0, 0, 0, 0x80, 1, 0, 0, 0]), 1 + 1);
    }

    #[test]
    fn filename_ids_ignore_case() {
        assert_eq!(filename_id("conquer.eng"), filename_id("CONQUER.ENG"));
    }

    /// A second, deliberately naive formulation that mirrors the assembly step by step
    /// (byte loads, `ror 8` per remainder byte, then the corrective `ror`).
    fn assembly_model(data: &[u8]) -> u32 {
        let mut ebx: u32 = 0;
        let whole = data.len() / 4;
        for i in 0..whole {
            let eax = u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
            ebx = ebx.rotate_left(1).wrapping_add(eax);
        }
        let dl = data.len() & 3;
        if dl != 0 {
            let mut eax: u32 = 0;
            for &byte in &data[whole * 4..] {
                eax = (eax & !0xff) | u32::from(byte); // lodsb
                eax = eax.rotate_right(8);
            }
            let cl = ((4 - dl) * 8) as u32;
            eax = eax.rotate_right(cl);
            ebx = ebx.rotate_left(1).wrapping_add(eax);
        }
        ebx
    }

    #[test]
    fn matches_the_assembly_model() {
        // A simple deterministic byte generator, so the test needs no extra crates.
        let mut state: u32 = 0x1234_5678;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..2000 {
            let len = (next() % 40) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            assert_eq!(calculate_crc(&bytes), assembly_model(&bytes), "{bytes:?}");
        }
    }
}
