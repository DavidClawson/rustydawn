//! Westwood Studios Animations (`.WSA`): full-screen pictures that change a little
//! each frame, such as the score screen's backgrounds.
//!
//! The file is a 14-byte header, `frames + 2` frame offsets (u32), then a palette of
//! 768 bytes if `flags & 1`, then the frame data. Offsets count from the start of the
//! file *without* the palette. Each frame is LCW-compressed XOR-delta data applied
//! to the previous picture. Offset `frames` holds the delta from the last frame back
//! to frame 0 (for looping), and `frames + 1` is its end, or 0 if the animation
//! cannot loop. A first offset of 0 means frame 0 is not stored: the caller has it
//! on the page already.
//!
//! port: WIN32LIB/WSA.CPP (Open_Animation, Animate_Frame, Apply_Delta)

use crate::codec::{CodecError, apply_xor_delta, lcw_uncompress};
use crate::pal::{PALETTE_BYTES, Palette};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WsaError {
    #[error("the file is too short for its header and offsets")]
    Truncated,
    #[error("frame {0}'s data lies outside the file")]
    BadOffset(usize),
    #[error("frame {0}: {1}")]
    Codec(usize, CodecError),
}

const HEADER: usize = 14;

/// A parsed animation. The frames are decoded on demand by a [`WsaPlayer`].
#[derive(Clone)]
pub struct Wsa {
    pub frames: usize,
    pub x: u16,
    pub y: u16,
    pub width: usize,
    pub height: usize,
    largest_frame_size: usize,
    offsets: Vec<usize>,
    palette: Option<Palette>,
    bytes: Vec<u8>,
}

impl Wsa {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, WsaError> {
        let u16_at = |i: usize| {
            bytes
                .get(i..i + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .ok_or(WsaError::Truncated)
        };
        let frames = usize::from(u16_at(0)?);
        let (x, y) = (u16_at(2)?, u16_at(4)?);
        let (width, height) = (usize::from(u16_at(6)?), usize::from(u16_at(8)?));
        let largest_frame_size = usize::from(u16_at(10)?);
        let flags = u16_at(12)?;
        let offsets = (0..frames + 2)
            .map(|i| {
                let at = HEADER + i * 4;
                bytes
                    .get(at..at + 4)
                    .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
                    .ok_or(WsaError::Truncated)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let palette_at = HEADER + (frames + 2) * 4;
        let palette = if flags & 1 != 0 {
            let raw = bytes
                .get(palette_at..palette_at + PALETTE_BYTES)
                .ok_or(WsaError::Truncated)?;
            Some(Palette::from_bytes(raw).expect("768 bytes"))
        } else {
            None
        };
        Ok(Self {
            frames,
            x,
            y,
            width,
            height,
            largest_frame_size,
            offsets,
            palette,
            bytes,
        })
    }

    /// The animation's own palette, if it carries one.
    pub fn palette(&self) -> Option<&Palette> {
        self.palette.as_ref()
    }

    /// Whether the file holds a delta from the last frame back to frame 0.
    pub fn loops(&self) -> bool {
        self.offsets[self.frames + 1] != 0
    }

    /// The compressed delta that leads to frame `index` (`frames` is the loop
    /// delta), or `None` if it isn't stored.
    fn delta(&self, index: usize) -> Result<Option<&[u8]>, WsaError> {
        let (start, end) = (self.offsets[index], self.offsets[index + 1]);
        if start == 0 || end <= start {
            return Ok(None);
        }
        let adjust = if self.palette.is_some() {
            PALETTE_BYTES
        } else {
            0
        };
        self.bytes
            .get(start + adjust..end + adjust)
            .map(Some)
            .ok_or(WsaError::BadOffset(index))
    }

    /// XORs delta `index` onto `picture` (`width * height` bytes).
    ///
    /// port: Apply_Delta (the whole frame in a buffer of its own, WSA_TARGET_IN_BUFFER)
    fn apply(&self, index: usize, picture: &mut [u8]) -> Result<(), WsaError> {
        let Some(data) = self.delta(index)? else {
            return Ok(());
        };
        let mut delta = vec![0u8; self.largest_frame_size.max(data.len())];
        lcw_uncompress(data, &mut delta).map_err(|e| WsaError::Codec(index, e))?;
        apply_xor_delta(picture, &delta).map_err(|e| WsaError::Codec(index, e))?;
        Ok(())
    }
}

/// Steps an animation from frame to frame in a picture of its own, the way
/// Animate_Frame does: forward through the deltas, round through the loop delta
/// when that is shorter, or backward (applying the same XOR deltas in reverse).
pub struct WsaPlayer {
    /// `None` until the first frame is shown.
    current: Option<usize>,
    picture: Vec<u8>,
}

impl WsaPlayer {
    /// A player whose picture starts as `background` (`width * height` bytes), the
    /// page the animation is drawn over when frame 0 isn't stored.
    pub fn new(wsa: &Wsa, background: Option<Vec<u8>>) -> Self {
        let picture = background.unwrap_or_else(|| vec![0; wsa.width * wsa.height]);
        assert_eq!(picture.len(), wsa.width * wsa.height);
        Self {
            current: None,
            picture,
        }
    }

    /// The picture as last shown.
    pub fn picture(&self) -> &[u8] {
        &self.picture
    }

    /// Moves to `frame` (0-based, below `wsa.frames`) in the player's own
    /// picture.
    pub fn show(&mut self, wsa: &Wsa, frame: usize) -> Result<&[u8], WsaError> {
        let mut picture = std::mem::take(&mut self.picture);
        let result = self.step(wsa, frame, &mut picture);
        self.picture = picture;
        result?;
        Ok(&self.picture)
    }

    /// Moves to `frame`, applying the deltas straight onto `page` (rows of
    /// `pitch` bytes) at the animation's own place, as the original does
    /// with an animation opened onto a page (WSA_OPEN_TO_PAGE): whatever
    /// else is on the page there is XORed too. The first time, frame 0 goes
    /// on first; the original always clears the page for it.
    ///
    /// port: Animate_Frame, Apply_XOR_Delta_To_Page_Or_Viewport
    pub fn show_on(
        &mut self,
        wsa: &Wsa,
        frame: usize,
        page: &mut [u8],
        pitch: usize,
    ) -> Result<(), WsaError> {
        let (x, y) = (usize::from(wsa.x), usize::from(wsa.y));
        let rows = page.len() / pitch.max(1);
        let w = wsa.width.min(pitch.saturating_sub(x));
        let h = wsa.height.min(rows.saturating_sub(y));
        let mut window = vec![0u8; wsa.width * wsa.height];
        for row in 0..h {
            let at = (y + row) * pitch + x;
            window[row * wsa.width..][..w].copy_from_slice(&page[at..at + w]);
        }
        let result = self.step(wsa, frame, &mut window);
        for row in 0..h {
            let at = (y + row) * pitch + x;
            page[at..at + w].copy_from_slice(&window[row * wsa.width..][..w]);
        }
        result
    }

    /// port: Animate_Frame
    fn step(&mut self, wsa: &Wsa, frame: usize, page: &mut [u8]) -> Result<(), WsaError> {
        let total = wsa.frames;
        let mut current = match self.current {
            Some(c) => c,
            None => {
                wsa.apply(0, page)?;
                0
            }
        };
        let linear_only = !wsa.loops();
        let distance = current.abs_diff(frame);
        let (forward, steps) = if frame > current {
            let around = total - frame + current;
            if around < distance && !linear_only {
                (false, around)
            } else {
                (true, distance)
            }
        } else {
            let around = total - current + frame;
            if around >= distance || linear_only {
                (false, distance)
            } else {
                (true, around)
            }
        };
        for _ in 0..steps {
            if forward {
                current += 1;
                wsa.apply(current, page)?;
                if current == total {
                    current = 0;
                }
            } else {
                if current == 0 {
                    current = total;
                }
                wsa.apply(current, page)?;
                current -= 1;
            }
        }
        self.current = Some(frame);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An LCW stream that writes `bytes` literally.
    fn lcw_literal(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for chunk in bytes.chunks(63) {
            out.push(0x80 | chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x80);
        out
    }

    /// An XOR delta that XORs `bytes` onto the start of the picture.
    fn xor(bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![bytes.len() as u8];
        out.extend_from_slice(bytes);
        out.extend_from_slice(&[0x80, 0, 0]);
        out
    }

    /// A 2×1 animation whose frames are [1,0], [1,2], [3,2], looping back to [1,0].
    fn sample(looping: bool, palette: bool) -> Vec<u8> {
        let deltas = [
            lcw_literal(&xor(&[1, 0])),
            lcw_literal(&xor(&[0, 2])),
            lcw_literal(&xor(&[2, 0])),
            lcw_literal(&xor(&[2, 2])),
        ];
        let frames = 3usize;
        let mut file = Vec::new();
        for v in [frames as u16, 0, 0, 2, 1, 32, u16::from(palette)] {
            file.extend_from_slice(&v.to_le_bytes());
        }
        let mut at = HEADER + (frames + 2) * 4;
        let mut offsets = Vec::new();
        for d in &deltas {
            offsets.push(at as u32);
            at += d.len();
        }
        offsets.push(if looping { at as u32 } else { 0 });
        for o in offsets {
            file.extend_from_slice(&o.to_le_bytes());
        }
        if palette {
            file.extend((0..PALETTE_BYTES).map(|i| (i % 64) as u8));
        }
        for d in &deltas {
            file.extend_from_slice(d);
        }
        file
    }

    #[test]
    fn frames_play_forward_and_back() {
        for palette in [false, true] {
            let wsa = Wsa::from_bytes(sample(true, palette)).unwrap();
            assert_eq!((wsa.frames, wsa.width, wsa.height), (3, 2, 1));
            assert_eq!(wsa.palette().is_some(), palette);
            let mut player = WsaPlayer::new(&wsa, None);
            assert_eq!(player.show(&wsa, 0).unwrap(), [1, 0]);
            assert_eq!(player.show(&wsa, 2).unwrap(), [3, 2]);
            assert_eq!(player.show(&wsa, 1).unwrap(), [1, 2]);
            assert_eq!(player.show(&wsa, 0).unwrap(), [1, 0]);
            // From 0 to 2 the short way is backward through the loop delta.
            assert_eq!(player.show(&wsa, 2).unwrap(), [3, 2]);
            // And from 2 to 0 forward through it.
            assert_eq!(player.show(&wsa, 0).unwrap(), [1, 0]);
        }
    }

    #[test]
    fn deltas_go_onto_the_page_given() {
        let wsa = Wsa::from_bytes(sample(true, false)).unwrap();
        let mut player = WsaPlayer::new(&wsa, None);
        // A 3-wide page, the 2×1 animation at (0, 0).
        let mut page = [0u8; 6];
        player.show_on(&wsa, 0, &mut page, 3).unwrap();
        assert_eq!(page, [1, 0, 0, 0, 0, 0]);
        // What else is on the page stays, XORed.
        page[1] = 4;
        page[2] = 9;
        player.show_on(&wsa, 1, &mut page, 3).unwrap();
        assert_eq!(page, [1, 6, 9, 0, 0, 0]);
    }

    #[test]
    fn a_linear_animation_never_uses_the_loop_delta() {
        let wsa = Wsa::from_bytes(sample(false, false)).unwrap();
        assert!(!wsa.loops());
        let mut player = WsaPlayer::new(&wsa, None);
        assert_eq!(player.show(&wsa, 2).unwrap(), [3, 2]);
        assert_eq!(player.show(&wsa, 0).unwrap(), [1, 0]);
    }

    #[test]
    fn truncated_files_are_refused() {
        let file = sample(true, true);
        assert_eq!(
            Wsa::from_bytes(file[..20].to_vec()).err(),
            Some(WsaError::Truncated)
        );
        assert_eq!(
            Wsa::from_bytes(file[..40].to_vec()).err(),
            Some(WsaError::Truncated)
        );
    }
}
