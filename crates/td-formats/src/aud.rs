//! Westwood `.AUD` sounds: a 12-byte header, then chunks, each compressed
//! on its own with Westwood's sliding delta scheme (sound effects) or the
//! SOS 4:1 ADPCM (speech and music).
//!
//! port: Vanilla-Conquer common/audio.h (AUDHeaderType),
//! common/soundio_common.cpp (Sample_Copy), common/auduncmp.cpp
//! (Audio_Unzap), common/soscodec.cpp (sosCODECDecompressData)

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AudError {
    #[error("AUD data is too short for its header")]
    Truncated,
    #[error("AUD compression {0} isn't supported")]
    Compression(u8),
}

/// A decoded sound: signed 16-bit samples, interleaved if stereo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aud {
    pub rate: u32,
    pub stereo: bool,
    pub samples: Vec<i16>,
}

const HEADER: usize = 12;
const CHUNK_MAGIC: u32 = 0x0000_DEAF;
const FLAG_STEREO: u8 = 1;
const FLAG_16BIT: u8 = 2;
const COMP_NONE: u8 = 0;
const COMP_WESTWOOD: u8 = 1;
const COMP_SOS: u8 = 99;

impl Aud {
    /// Decodes a whole `.AUD` file. A damaged chunk ends the sound there, as
    /// the original's player stops.
    pub fn from_bytes(data: &[u8]) -> Result<Self, AudError> {
        if data.len() < HEADER {
            return Err(AudError::Truncated);
        }
        let rate = u32::from(u16::from_le_bytes([data[0], data[1]]));
        let size = u32::from_le_bytes(data[2..6].try_into().expect("four bytes")) as usize;
        let flags = data[10];
        let compression = data[11];
        let stereo = flags & FLAG_STEREO != 0;
        let wide = flags & FLAG_16BIT != 0;
        let body = &data[HEADER..(HEADER + size).min(data.len())];

        let mut out = Vec::new();
        match compression {
            COMP_NONE => {
                if wide {
                    out.extend(
                        body.as_chunks::<2>()
                            .0
                            .iter()
                            .map(|&b| i16::from_le_bytes(b)),
                    );
                } else {
                    out.extend(body.iter().map(|&b| widen(b)));
                }
            }
            COMP_WESTWOOD | COMP_SOS => {
                let channels = if stereo { 2 } else { 1 };
                let mut sos = [SosChannel::default(); 2];
                let mut at = 0;
                while at + 8 <= body.len() {
                    let fsize = usize::from(u16::from_le_bytes([body[at], body[at + 1]]));
                    let dsize = usize::from(u16::from_le_bytes([body[at + 2], body[at + 3]]));
                    let magic = u32::from_le_bytes(body[at + 4..at + 8].try_into().expect("four"));
                    at += 8;
                    if magic != CHUNK_MAGIC || at + fsize > body.len() {
                        break;
                    }
                    let chunk = &body[at..at + fsize];
                    at += fsize;
                    if fsize == dsize {
                        // Stored as is.
                        if wide {
                            out.extend(
                                chunk
                                    .as_chunks::<2>()
                                    .0
                                    .iter()
                                    .map(|&b| i16::from_le_bytes(b)),
                            );
                        } else {
                            out.extend(chunk.iter().map(|&b| widen(b)));
                        }
                    } else if compression == COMP_WESTWOOD {
                        out.extend(unzap(chunk, dsize).into_iter().map(widen));
                    } else {
                        sos_decode(chunk, dsize, channels, &mut sos, &mut out);
                    }
                }
            }
            other => return Err(AudError::Compression(other)),
        }
        Ok(Aud {
            rate,
            stereo,
            samples: out,
        })
    }
}

/// An unsigned 8-bit sample as a signed 16-bit one.
fn widen(b: u8) -> i16 {
    (i16::from(b) - 0x80) << 8
}

/// Westwood's delta compression: 8-bit unsigned samples, each chunk starting
/// from the middle (0x80).
///
/// port: auduncmp.cpp Audio_Unzap
pub(crate) fn unzap(src: &[u8], size: usize) -> Vec<u8> {
    const TWO: [i16; 4] = [-2, -1, 0, 1];
    const FOUR: [i16; 16] = [-9, -8, -6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6, 8];
    let clamp = |s: i16| s.clamp(0, 255) as u8;
    let mut out = Vec::with_capacity(size);
    let mut sample: i16 = 0x80;
    let mut at = 0;
    let mut next = || {
        let b = src.get(at).copied();
        at += 1;
        b
    };
    while out.len() < size {
        let Some(byte) = next() else { break };
        let code = byte >> 6;
        let count = byte & 0x3F;
        match code {
            2 => {
                if count & 0x20 != 0 {
                    // A small signed step (the low five bits).
                    sample += i16::from(((count << 3) as i8) >> 3);
                    out.push(clamp(sample));
                } else {
                    for _ in 0..=count {
                        let Some(b) = next() else { break };
                        out.push(b);
                        sample = i16::from(b);
                    }
                }
            }
            1 => {
                for _ in 0..=count {
                    let Some(b) = next() else { break };
                    sample += FOUR[usize::from(b & 0x0F)];
                    out.push(clamp(sample));
                    sample += FOUR[usize::from(b >> 4)];
                    out.push(clamp(sample));
                }
            }
            0 => {
                for _ in 0..=count {
                    let Some(b) = next() else { break };
                    for shift in [0, 2, 4, 6] {
                        sample += TWO[usize::from((b >> shift) & 3)];
                        out.push(clamp(sample));
                    }
                }
            }
            _ => {
                for _ in 0..=count {
                    out.push(clamp(sample));
                }
            }
        }
    }
    out.truncate(size);
    out
}

/// One channel's SOS ADPCM state, carried from chunk to chunk.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SosChannel {
    index: usize,
    predicted: i32,
}

const SOS_INDEX: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
const SOS_STEP: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// The SOS 4:1 ADPCM, 16-bit output: `dsize` bytes, two samples a byte per
/// channel, low nibble first.
///
/// port: soscodec.cpp sosCODECGenerateDecompressTable,
/// sosCODECDecompressDataTemplate<false>
pub(crate) fn sos_decode(
    src: &[u8],
    dsize: usize,
    channels: usize,
    state: &mut [SosChannel; 2],
    out: &mut Vec<i16>,
) {
    let bytes = dsize / 4;
    let start = out.len();
    out.resize(start + bytes * 2 * channels, 0);
    for (c, ch) in state.iter_mut().enumerate().take(channels) {
        let mut index = ch.index;
        let mut sample = ch.predicted;
        for j in 0..bytes {
            let Some(&code) = src.get(j * channels + c) else {
                break;
            };
            for (k, nybble) in [code & 0xF, code >> 4].into_iter().enumerate() {
                let step = SOS_STEP[index];
                let mut diff = step >> 3;
                if nybble & 4 != 0 {
                    diff += step;
                }
                if nybble & 2 != 0 {
                    diff += step >> 1;
                }
                if nybble & 1 != 0 {
                    diff += step >> 2;
                }
                if nybble & 8 != 0 {
                    diff = -diff;
                }
                sample = (sample + diff).clamp(-32768, 32767);
                out[start + (j * 2 + k) * channels + c] = sample as i16;
                index = (index as i32 + SOS_INDEX[usize::from(nybble & 7)]).clamp(0, 88) as usize;
            }
        }
        ch.index = index;
        ch.predicted = sample;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(compression: u8, flags: u8, chunks: &[(&[u8], u16)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (data, dsize) in chunks {
            body.extend((data.len() as u16).to_le_bytes());
            body.extend(dsize.to_le_bytes());
            body.extend(CHUNK_MAGIC.to_le_bytes());
            body.extend(*data);
        }
        let mut out = Vec::new();
        out.extend(22050u16.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.push(flags);
        out.push(compression);
        out.extend(body);
        out
    }

    #[test]
    fn westwood_codes() {
        // A small step of +3 (0b10_100011), then two raw bytes (0b10_000001),
        // then the last sample repeated twice (0b11_000001), then four 2-bit
        // steps of +1 (0b00_000000, 0xFF).
        let data = [
            0b1010_0011u8,
            0b1000_0001,
            0x90,
            0x91,
            0b1100_0001,
            0x00,
            0xFF,
        ];
        let aud = Aud::from_bytes(&file(COMP_WESTWOOD, 0, &[(&data, 9)])).unwrap();
        let bytes: Vec<u8> = aud
            .samples
            .iter()
            .map(|&s| ((s >> 8) + 0x80) as u8)
            .collect();
        assert_eq!(
            bytes,
            [0x83, 0x90, 0x91, 0x91, 0x91, 0x92, 0x93, 0x94, 0x95]
        );
    }

    #[test]
    fn sos_steps_up_and_down() {
        // Nybble 7 adds 7+3+1+0 = 11 at step 7, moving to step index 8 (16);
        // nybble 15 then subtracts 16/8 + 16 + 8 + 4 = 30.
        let aud = Aud::from_bytes(&file(COMP_SOS, FLAG_16BIT, &[(&[0xF7], 4)])).unwrap();
        assert_eq!(aud.samples, [11, -19]);
    }

    #[test]
    fn rejects_unknown_compression() {
        assert_eq!(
            Aud::from_bytes(&file(33, 0, &[])),
            Err(AudError::Compression(33))
        );
    }
}
