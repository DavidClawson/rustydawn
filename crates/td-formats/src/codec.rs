//! Westwood's two image codecs: LCW compression and XOR-delta frame differences.
//!
//! Both are ports of the x86 assembly the game actually ran (TIBERIANDAWN/WIN32LIB/
//! DrawMisc.cpp). Where the original would read or write outside its buffers on
//! malformed data, these return an error instead. On well-formed data the output is
//! byte-for-byte the same.

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    #[error("compressed data ends early (needed byte {0})")]
    SourceExhausted(usize),
    #[error("copy reads outside the output buffer (from {from}, {count} bytes)")]
    CopyOutOfRange { from: isize, count: usize },
    #[error("XOR delta writes past the end of the {len}-byte buffer")]
    DeltaOverrun { len: usize },
    #[error("XOR delta command with a zero count at byte {0}")]
    DeltaZeroCount(usize),
}

/// Decompresses LCW ("format 80") data into `dest`, returning the number of bytes written.
///
/// Output stops at the end-of-data code (`0x80`) or when `dest` is full, whichever comes
/// first, as in the original. Every count is clamped to the space left in `dest`.
/// Bytes of `dest` past the returned length are left as they were.
///
/// Commands (`n` is the command byte):
///
/// | `n` | meaning |
/// |---|---|
/// | `0cccrrrr rrrrrrrr` | copy `ccc+3` bytes from `r` bytes back in the output |
/// | `10cccccc` + bytes | copy the next `cccccc` bytes from the source (`0x80` = end) |
/// | `11cccccc` + `u16 p` | copy `cccccc+3` bytes from output position `p` |
/// | `0xFE` + `u16 c` + `b` | write byte `b` `c` times |
/// | `0xFF` + `u16 c` + `u16 p` | copy `c` bytes from output position `p` |
///
/// Copies proceed one byte at a time, so a copy that overlaps its own output repeats
/// a pattern. The assembly's 4-byte fast paths only run when that gives the same result.
///
/// port: WIN32LIB/DrawMisc.cpp LCW_Uncompress
pub fn lcw_uncompress(source: &[u8], dest: &mut [u8]) -> Result<usize, CodecError> {
    let mut src = 0usize;
    let mut out = 0usize;
    let byte = |i: usize| source.get(i).copied().ok_or(CodecError::SourceExhausted(i));
    let word = |i: usize| -> Result<usize, CodecError> {
        Ok(usize::from(byte(i)?) | usize::from(byte(i + 1)?) << 8)
    };

    loop {
        let maxlen = dest.len() - out;
        if maxlen == 0 {
            return Ok(out);
        }
        let op = byte(src)?;
        src += 1;

        if op & 0x80 == 0 {
            // Short copy, relative to the current output position.
            let count = (usize::from(op >> 4) + 3).min(maxlen);
            let back = usize::from(op & 0x0f) << 8 | usize::from(byte(src)?);
            src += 1;
            let from = out.checked_sub(back).ok_or(CodecError::CopyOutOfRange {
                from: out as isize - back as isize,
                count,
            })?;
            copy_within_forward(dest, from, out, count)?;
            out += count;
        } else if op & 0x40 == 0 {
            if op == 0x80 {
                return Ok(out);
            }
            // Literal bytes from the source.
            let count = usize::from(op & 0x3f).min(maxlen);
            let bytes = source
                .get(src..src + count)
                .ok_or(CodecError::SourceExhausted(source.len()))?;
            dest[out..out + count].copy_from_slice(bytes);
            src += count;
            out += count;
        } else if op == 0xfe {
            // Long run of one byte.
            let count = word(src)?.min(maxlen);
            let value = byte(src + 2)?;
            src += 3;
            dest[out..out + count].fill(value);
            out += count;
        } else {
            // Medium (0xC0..0xFD) or long (0xFF) copy from an absolute output position.
            let mut count = usize::from(op & 0x3f) + 3;
            if op == 0xff {
                count = word(src)?;
                src += 2;
            }
            let from = word(src)?;
            src += 2;
            let count = count.min(maxlen);
            copy_within_forward(dest, from, out, count)?;
            out += count;
        }
    }
}

/// `rep movsb`: a forward byte copy, where overlapping regions repeat. Reading at or
/// past `to` reads whatever `dest` already holds there, as the original does.
fn copy_within_forward(
    dest: &mut [u8],
    from: usize,
    to: usize,
    count: usize,
) -> Result<(), CodecError> {
    if from + count > dest.len() {
        return Err(CodecError::CopyOutOfRange {
            from: from as isize,
            count,
        });
    }
    for i in 0..count {
        dest[to + i] = dest[from + i];
    }
    Ok(())
}

/// Applies XOR-delta ("format 40") data to `dest` in place, returning the number of
/// delta bytes consumed.
///
/// Commands (`n` is the command byte):
///
/// | `n` | meaning |
/// |---|---|
/// | `0x01..=0x7F` + bytes | XOR the next `n` bytes onto the output |
/// | `0x00` + `c` + `b` | XOR byte `b` onto the next `c` bytes |
/// | `0x81..=0xFF` | skip `n & 0x7F` output bytes |
/// | `0x80` + `u16 w`, `w` = 0 | end |
/// | `0x80` + `u16 w`, `w` < 0x8000 | skip `w` output bytes |
/// | `0x80` + `u16 w`, `w` ≥ 0xC000 | XOR the next byte `b` onto `w - 0xC000` bytes |
/// | `0x80` + `u16 w`, 0x8000 ≤ `w` < 0xC000 | XOR the following `w - 0x8000` bytes |
///
/// port: WIN32LIB/DrawMisc.cpp Apply_XOR_Delta
pub fn apply_xor_delta(dest: &mut [u8], delta: &[u8]) -> Result<usize, CodecError> {
    let mut src = 0usize;
    let mut out = 0usize;
    let byte = |i: usize| delta.get(i).copied().ok_or(CodecError::SourceExhausted(i));
    let overrun = CodecError::DeltaOverrun { len: dest.len() };

    loop {
        let at = src;
        let op = byte(src)?;
        src += 1;

        let (count, run) = match op {
            0x00 => {
                let count = usize::from(byte(src)?);
                src += 1;
                (count, true)
            }
            0x01..=0x7f => (usize::from(op), false),
            0x81..=0xff => {
                out += usize::from(op & 0x7f);
                continue;
            }
            0x80 => {
                let w = u16::from(byte(src)?) | u16::from(byte(src + 1)?) << 8;
                src += 2;
                match w {
                    0 => return Ok(src),
                    0x0001..=0x7fff => {
                        out += usize::from(w);
                        continue;
                    }
                    0xc000..=0xffff => (usize::from(w - 0xc000), true),
                    0x8000..=0xbfff => (usize::from(w - 0x8000), false),
                }
            }
        };
        // The assembly decrements before testing, so a zero count would loop ~4 billion times.
        if count == 0 {
            return Err(CodecError::DeltaZeroCount(at));
        }
        let target = dest.get_mut(out..out + count).ok_or(overrun.clone())?;
        if run {
            let value = byte(src)?;
            src += 1;
            target.iter_mut().for_each(|d| *d ^= value);
        } else {
            let bytes = delta
                .get(src..src + count)
                .ok_or(CodecError::SourceExhausted(delta.len()))?;
            target.iter_mut().zip(bytes).for_each(|(d, b)| *d ^= b);
            src += count;
        }
        out += count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcw(source: &[u8], len: usize) -> Result<Vec<u8>, CodecError> {
        let mut dest = vec![0xAA; len];
        let n = lcw_uncompress(source, &mut dest)?;
        dest.truncate(n);
        Ok(dest)
    }

    #[test]
    fn lcw_literals_and_end() {
        assert_eq!(lcw(&[0x83, 1, 2, 3, 0x80], 10).unwrap(), [1, 2, 3]);
        assert_eq!(lcw(&[0x80], 10).unwrap(), []);
    }

    #[test]
    fn lcw_stops_when_the_output_is_full_even_without_an_end_code() {
        assert_eq!(lcw(&[0x84, 1, 2, 3, 4], 2).unwrap(), [1, 2]);
        let mut dest = [0u8; 0];
        assert_eq!(lcw_uncompress(&[], &mut dest), Ok(0));
    }

    #[test]
    fn lcw_short_copy_is_relative_and_overlap_repeats() {
        // Two literals, then copy 5 bytes from 2 back: 1 2 1 2 1 2 1.
        let src = [0x82, 1, 2, 0x20, 0x02, 0x80];
        assert_eq!(lcw(&src, 16).unwrap(), [1, 2, 1, 2, 1, 2, 1]);
    }

    #[test]
    fn lcw_medium_and_long_copies_are_absolute() {
        // Literals 9 8 7, then a medium copy of 3 from position 1, then a long copy
        // of 4 from position 0.
        let src = [0x83, 9, 8, 7, 0xC0, 1, 0, 0xFF, 4, 0, 0, 0, 0x80];
        assert_eq!(lcw(&src, 16).unwrap(), [9, 8, 7, 8, 7, 8, 9, 8, 7, 8]);
    }

    #[test]
    fn lcw_long_run() {
        let src = [0xFE, 40, 0, 0x55, 0x80];
        assert_eq!(lcw(&src, 64).unwrap(), vec![0x55; 40]);
        // Clamped to the space left.
        assert_eq!(lcw(&src, 7).unwrap(), vec![0x55; 7]);
    }

    #[test]
    fn lcw_rejects_reads_outside_its_buffers() {
        assert_eq!(lcw(&[0x83, 1], 10), Err(CodecError::SourceExhausted(2)));
        assert!(matches!(
            lcw(&[0x00, 0x05], 10),
            Err(CodecError::CopyOutOfRange { .. })
        ));
        assert!(matches!(
            lcw(&[0xFF, 4, 0, 200, 0], 10),
            Err(CodecError::CopyOutOfRange { .. })
        ));
    }

    #[test]
    fn xor_delta_commands() {
        let mut buf = [0u8; 12];
        let delta = [
            0x02, 0x11, 0x22, // xor 2 bytes
            0x00, 0x03, 0x0F, // run: xor 0x0F onto 3 bytes
            0x81, // skip 1
            0x80, 0x02, 0x00, // long skip 2
            0x80, 0x02, 0xC0, 0x01, // long run: 2 × 0x01
            0x80, 0x02, 0x80, 0xA0, 0xB0, // long dump: 2 bytes
            0x80, 0x00, 0x00, // end
        ];
        assert_eq!(apply_xor_delta(&mut buf, &delta), Ok(delta.len()));
        assert_eq!(
            buf,
            [
                0x11, 0x22, 0x0F, 0x0F, 0x0F, 0, 0, 0, 0x01, 0x01, 0xA0, 0xB0
            ]
        );
        // XOR is its own inverse.
        apply_xor_delta(&mut buf, &delta).unwrap();
        assert_eq!(buf, [0; 12]);
    }

    #[test]
    fn xor_delta_rejects_overruns_and_zero_counts() {
        let mut buf = [0u8; 2];
        assert!(matches!(
            apply_xor_delta(&mut buf, &[0x03, 1, 2, 3]),
            Err(CodecError::DeltaOverrun { .. })
        ));
        assert_eq!(
            apply_xor_delta(&mut buf, &[0x00, 0x00, 0x01]),
            Err(CodecError::DeltaZeroCount(0))
        );
        assert_eq!(
            apply_xor_delta(&mut buf, &[0x01]),
            Err(CodecError::SourceExhausted(1))
        );
    }
}
