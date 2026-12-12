//! Microsoft ADPCM sound in a WAV file, as the Remastered Collection keeps
//! its music: 16-bit samples packed four bits each, in blocks that can each
//! be decoded without the rest, so that a piece can be decoded as it plays.

use std::ops::Range;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MsAdpcmError {
    #[error("not a WAV file, or it's cut short")]
    Truncated,
    #[error("WAV format {0} isn't Microsoft ADPCM")]
    Format(u16),
    #[error("a Microsoft ADPCM header that makes no sense")]
    Header,
}

/// A sound, still packed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsAdpcm {
    pub rate: u32,
    pub stereo: bool,
    /// Sample frames in each block.
    pub block_frames: usize,
    /// Bytes in each block.
    block: usize,
    /// The predictors' two weights, in 256ths.
    weights: Vec<(i32, i32)>,
    bytes: Vec<u8>,
    /// Where the blocks are in `bytes`.
    data: Range<usize>,
}

/// How the step grows or shrinks with each packed sample, in 256ths.
const ADAPT: [i32; 16] = [
    230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230,
];

#[derive(Clone, Copy, Default)]
struct Channel {
    weights: (i32, i32),
    step: i32,
    last: i32,
    before: i32,
}

impl Channel {
    fn next(&mut self, nibble: u8) -> i16 {
        let guess = (self.last * self.weights.0 + self.before * self.weights.1) / 256;
        let signed = i32::from(nibble) - if nibble & 8 != 0 { 16 } else { 0 };
        let sample = (guess + signed * self.step).clamp(i16::MIN.into(), i16::MAX.into());
        self.before = self.last;
        self.last = sample;
        self.step = (self.step * ADAPT[usize::from(nibble)] / 256).max(16);
        sample as i16
    }
}

impl MsAdpcm {
    /// The sound in a whole WAV file.
    pub fn from_wav(bytes: Vec<u8>) -> Result<Self, MsAdpcmError> {
        use MsAdpcmError::{Format, Header, Truncated};
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(Truncated);
        }
        let half = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four"));
        let (mut format, mut data) = (None, None);
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let start = at + 8;
            let size = word(at + 4) as usize;
            match &bytes[at..at + 4] {
                b"fmt " if start + size <= bytes.len() => format = Some(start..start + size),
                b"data" => data = Some(start..start.saturating_add(size).min(bytes.len())),
                _ => {}
            }
            // Chunks start on even bytes.
            at = start.saturating_add(size).saturating_add(size % 2);
        }
        let (Some(format), Some(data)) = (format, data) else {
            return Err(Truncated);
        };
        if format.len() < 2 {
            return Err(Truncated);
        }
        let f = format.start;
        if half(f) != 2 {
            return Err(Format(half(f)));
        }
        if format.len() < 22 {
            return Err(Truncated);
        }
        let (channels, rate) = (usize::from(half(f + 2)), word(f + 4));
        let block = usize::from(half(f + 12));
        let block_frames = usize::from(half(f + 18));
        let count = usize::from(half(f + 20));
        if format.len() < 22 + count * 4 {
            return Err(Truncated);
        }
        let weight = |at: usize| i32::from(half(at).cast_signed());
        let weights: Vec<(i32, i32)> = (0..count)
            .map(|i| (weight(f + 22 + i * 4), weight(f + 24 + i * 4)))
            .collect();
        let fits = (1..=2).contains(&channels)
            && half(f + 14) == 4
            && rate > 0
            && count > 0
            && block > 7 * channels
            // Two samples a channel in the block's head, then the packed.
            && block_frames == 2 + (block - 7 * channels) * 2 / channels;
        if !fits {
            return Err(Header);
        }
        Ok(Self {
            rate,
            stereo: channels == 2,
            block_frames,
            block,
            weights,
            bytes,
            data,
        })
    }

    /// How many blocks there are (a last one cut short doesn't count).
    pub fn blocks(&self) -> usize {
        self.data.len() / self.block
    }

    /// How many sample frames there are.
    pub fn frames(&self) -> usize {
        self.blocks() * self.block_frames
    }

    /// Decodes a block into `out`, instead of what it held: samples,
    /// interleaved if stereo. Nothing, past the last.
    pub fn decode(&self, block: usize, out: &mut Vec<i16>) {
        out.clear();
        if block >= self.blocks() {
            return;
        }
        let start = self.data.start + block * self.block;
        let bytes = &self.bytes[start..start + self.block];
        let channels = if self.stereo { 2 } else { 1 };
        // The head, each field for each channel in turn.
        let half = |field: usize, c: usize| {
            let at = channels + (field * channels + c) * 2;
            i32::from(i16::from_le_bytes([bytes[at], bytes[at + 1]]))
        };
        let mut state = [Channel::default(); 2];
        for (c, channel) in state.iter_mut().enumerate().take(channels) {
            let which = usize::from(bytes[c]).min(self.weights.len() - 1);
            *channel = Channel {
                weights: self.weights[which],
                step: half(0, c),
                last: half(1, c),
                before: half(2, c),
            };
        }
        out.extend(state[..channels].iter().map(|c| c.before as i16));
        out.extend(state[..channels].iter().map(|c| c.last as i16));
        for &byte in &bytes[7 * channels..] {
            out.push(state[0].next(byte >> 4));
            out.push(state[channels - 1].next(byte & 15));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV of `blocks`, with the usual first two predictors.
    fn wav(channels: u16, block: u16, blocks: &[u8]) -> Vec<u8> {
        let frames = 2 + (block - 7 * channels) * 2 / channels;
        let mut format = Vec::new();
        for v in [
            2, channels, 44100, 0, 0, 0, block, 4, 12, frames, 2, 256, 0, 512,
        ] {
            format.extend(v.to_le_bytes());
        }
        format.extend((-256i16).to_le_bytes());
        let mut out = b"RIFF\0\0\0\0WAVE".to_vec();
        for (name, bytes) in [(b"fmt ", &format[..]), (b"data", blocks)] {
            out.extend(name);
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend(bytes);
        }
        out
    }

    #[test]
    fn a_mono_block() {
        // Predictor 0 (the last sample again), step 16, 100 after 50; then
        // +1 step, -1 step.
        let block = [0, 16, 0, 100, 0, 50, 0, 0x1F];
        let sound = MsAdpcm::from_wav(wav(1, 8, &block)).unwrap();
        assert_eq!((sound.rate, sound.stereo), (44100, false));
        assert_eq!((sound.blocks(), sound.frames()), (1, 4));
        let mut out = Vec::new();
        sound.decode(0, &mut out);
        assert_eq!(out, [50, 100, 116, 100]);
        sound.decode(1, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn a_stereo_block_carries_on_each_side() {
        // Left: predictor 1 (on in a straight line) from 0 and 10. Right:
        // predictor 0 from 7, at a standstill.
        let block = [1, 0, 16, 0, 16, 0, 10, 0, 7, 0, 0, 0, 7, 0, 0x00, 0x00];
        let sound = MsAdpcm::from_wav(wav(2, 16, &block)).unwrap();
        let mut out = Vec::new();
        sound.decode(0, &mut out);
        assert_eq!(out, [0, 7, 10, 7, 20, 7, 30, 7]);
    }

    #[test]
    fn others_are_refused() {
        assert_eq!(
            MsAdpcm::from_wav(b"RIFF".to_vec()),
            Err(MsAdpcmError::Truncated)
        );
        let mut plain = wav(1, 8, &[0; 8]);
        plain[20] = 1;
        assert_eq!(MsAdpcm::from_wav(plain), Err(MsAdpcmError::Format(1)));
        let mut odd = wav(1, 8, &[0; 8]);
        odd[38] = 99;
        assert_eq!(MsAdpcm::from_wav(odd), Err(MsAdpcmError::Header));
    }
}
