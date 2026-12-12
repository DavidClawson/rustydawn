//! Keyframe shapes (`.SHP`): the animated sprites for units, infantry, buildings,
//! effects and sidebar icons. Each frame is `width × height` palette indices; index 0
//! is transparent.
//!
//! Layout:
//!
//! ```text
//! u16 frames, x, y, width, height, largest_frame_size; i16 flags
//! per frame: u32 offset (top 8 bits: KF_* flags), u32 reference
//! ...frame data: LCW key frames and XOR deltas
//! ```
//!
//! A key frame is LCW-compressed. A *key delta* frame is its key frame plus one
//! XOR delta. A *delta* frame names the key-delta frame it follows on from, and is
//! built by applying each delta in turn from there.
//!
//! port: KEYFRAME.CPP (KeyFrameHeaderType, Build_Frame); flags from DEFINES.H

use crate::codec::{CodecError, apply_xor_delta, lcw_uncompress};

const HEADER_BYTES: usize = 14;
/// Bytes per frame in the offset table.
const ENTRY_BYTES: usize = 8;
/// Offsets loaded at a time while walking deltas ("3 1/2 frames' worth").
const SUBFRAMEOFFS: usize = 7;
const OFFSET_MASK: u32 = 0x00FF_FFFF;
/// An embedded palette sits before the frame data; offsets don't count it.
const PALETTE_BYTES: usize = 768;

pub const KF_DELTA: u8 = 0x20;
pub const KF_KEYDELTA: u8 = 0x40;
pub const KF_KEYFRAME: u8 = 0x80;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShpError {
    #[error("shape header is truncated ({0} bytes)")]
    TooShort(usize),
    #[error("shape has an empty size ({width}×{height})")]
    EmptySize { width: u16, height: u16 },
    #[error("frame {0} is out of range")]
    NoSuchFrame(u16),
    #[error("frame {frame} reads outside the file (at {at})")]
    OutOfBounds { frame: u16, at: i64 },
    #[error("frame {frame}: {source}")]
    Codec { frame: u16, source: CodecError },
}

/// The fixed header at the start of every keyframe shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShpHeader {
    pub frames: u16,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub largest_frame_size: u16,
    pub flags: i16,
}

/// A keyframe shape file. Frames are decoded on demand with [`Shp::build_frame`].
#[derive(Debug, Clone)]
pub struct Shp {
    header: ShpHeader,
    data: Vec<u8>,
}

impl Shp {
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, ShpError> {
        if data.len() < HEADER_BYTES {
            return Err(ShpError::TooShort(data.len()));
        }
        let u16_at = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]);
        let header = ShpHeader {
            frames: u16_at(0),
            x: u16_at(2),
            y: u16_at(4),
            width: u16_at(6),
            height: u16_at(8),
            largest_frame_size: u16_at(10),
            flags: u16_at(12) as i16,
        };
        if header.width == 0 || header.height == 0 {
            return Err(ShpError::EmptySize {
                width: header.width,
                height: header.height,
            });
        }
        let table_end = HEADER_BYTES + usize::from(header.frames) * ENTRY_BYTES;
        if data.len() < table_end {
            return Err(ShpError::TooShort(data.len()));
        }
        Ok(Self { header, data })
    }

    /// A shape of these frames, each `width × height` palette indices. Every
    /// one is a key frame, packed only as runs of plain bytes.
    pub fn from_frames((width, height): (u16, u16), frames: &[Vec<u8>]) -> Result<Self, ShpError> {
        /// The most bytes an LCW command copies from the file as they are.
        const RUN: usize = 0x3F;
        let mut bytes = Vec::new();
        for v in [frames.len() as u16, 0, 0, width, height, 0, 0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        // (The table has two more entries, as the files' do: reading a frame
        // looks past its own.)
        let mut data = Vec::new();
        let table_end = HEADER_BYTES + (frames.len() + 2) * ENTRY_BYTES;
        for frame in frames {
            let offset = (table_end + data.len()) as u32;
            bytes.extend_from_slice(&(offset | u32::from(KF_KEYFRAME) << 24).to_le_bytes());
            bytes.extend_from_slice(&[0; 4]);
            for run in frame.chunks(RUN) {
                data.push(0x80 | run.len() as u8);
                data.extend_from_slice(run);
            }
            data.push(0x80);
        }
        bytes.resize(table_end, 0);
        bytes.extend(data);
        Self::from_bytes(bytes)
    }

    pub fn header(&self) -> &ShpHeader {
        &self.header
    }

    pub fn frame_count(&self) -> u16 {
        self.header.frames
    }

    pub fn width(&self) -> u16 {
        self.header.width
    }

    pub fn height(&self) -> u16 {
        self.header.height
    }

    /// The size of one decoded frame, `width × height`.
    pub fn frame_len(&self) -> usize {
        usize::from(self.header.width) * usize::from(self.header.height)
    }

    /// The KF_* flags of a frame's table entry.
    pub fn frame_flags(&self, frame: u16) -> Result<u8, ShpError> {
        if frame >= self.header.frames {
            return Err(ShpError::NoSuchFrame(frame));
        }
        let offsets = self.offsets(frame, 1)?;
        Ok((offsets[0] >> 24) as u8)
    }

    /// Decodes one frame into a new buffer of [`Shp::frame_len`] bytes.
    pub fn frame(&self, frame: u16) -> Result<Vec<u8>, ShpError> {
        let mut buf = vec![0u8; self.frame_len()];
        self.build_frame(frame, &mut buf)?;
        Ok(buf)
    }

    /// Decodes one frame into `buf`, which must be [`Shp::frame_len`] bytes.
    ///
    /// As in the original, a key frame whose data stops short of filling the buffer
    /// leaves the rest of `buf` as it was.
    ///
    /// port: KEYFRAME.CPP Build_Frame (the decode path; the shape-cache
    /// bookkeeping around it is presentation and not ported)
    pub fn build_frame(&self, frame: u16, buf: &mut [u8]) -> Result<(), ShpError> {
        assert_eq!(buf.len(), self.frame_len(), "frame buffer size");
        if frame >= self.header.frames {
            return Err(ShpError::NoSuchFrame(frame));
        }
        let codec = |source| ShpError::Codec { frame, source };
        let palette_skip = if self.header.flags & 1 != 0 {
            PALETTE_BYTES as i64
        } else {
            0
        };

        let mut offset = self.offsets(frame, 3)?;
        let frameflags = (offset[0] >> 24) as u8;

        if frameflags & KF_KEYFRAME != 0 {
            let ptr = i64::from(offset[0] & OFFSET_MASK) + palette_skip;
            lcw_uncompress(self.slice_from(frame, ptr)?, buf).map_err(codec)?;
            return Ok(());
        }

        // A key delta or a delta.
        let mut currframe = frame;
        if frameflags & KF_DELTA != 0 {
            currframe = offset[1] as u16;
            offset = self.offsets(currframe, SUBFRAMEOFFS)?;
        }
        // The key frame...
        let offcurr = i64::from(offset[1] & OFFSET_MASK);
        let ptr = offcurr + palette_skip;
        lcw_uncompress(self.slice_from(frame, ptr)?, buf).map_err(codec)?;
        // ...plus the key delta.
        let offdiff = i64::from(offset[0] & OFFSET_MASK) - offcurr;
        apply_xor_delta(buf, self.slice_from(frame, ptr + offdiff)?).map_err(codec)?;

        if frameflags & KF_DELTA != 0 {
            // Each delta after the key delta, in turn.
            currframe += 1;
            let mut subframe = 2;
            while currframe <= frame {
                let offdiff = i64::from(offset[subframe] & OFFSET_MASK) - offcurr;
                apply_xor_delta(buf, self.slice_from(frame, ptr + offdiff)?).map_err(codec)?;
                currframe += 1;
                subframe += 2;
                if subframe >= SUBFRAMEOFFS - 1 && currframe <= frame {
                    offset = self.offsets(currframe, SUBFRAMEOFFS)?;
                    subframe = 0;
                }
            }
        }
        Ok(())
    }

    /// Reads `count` consecutive u32 offsets starting at `frame`'s table entry. Like the
    /// original's `Mem_Copy`, this may read past the table into the frame data.
    fn offsets(&self, frame: u16, count: usize) -> Result<[u32; SUBFRAMEOFFS], ShpError> {
        let start = HEADER_BYTES + usize::from(frame) * ENTRY_BYTES;
        let bytes = self
            .data
            .get(start..start + count * 4)
            .ok_or(ShpError::OutOfBounds {
                frame,
                at: (start + count * 4) as i64,
            })?;
        let mut offsets = [0u32; SUBFRAMEOFFS];
        for (o, b) in offsets.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *o = u32::from_le_bytes(*b);
        }
        Ok(offsets)
    }

    fn slice_from(&self, frame: u16, at: i64) -> Result<&[u8], ShpError> {
        usize::try_from(at)
            .ok()
            .and_then(|at| self.data.get(at..))
            .ok_or(ShpError::OutOfBounds { frame, at })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a shape from a header and an offset table; `data` follows the table.
    fn shape(width: u16, height: u16, table: &[(u32, u32)], data: &[u8]) -> Shp {
        let mut bytes = Vec::new();
        for v in [table.len() as u16, 0, 0, width, height, 0, 0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        for (a, b) in table {
            bytes.extend_from_slice(&a.to_le_bytes());
            bytes.extend_from_slice(&b.to_le_bytes());
        }
        bytes.extend_from_slice(data);
        Shp::from_bytes(bytes).unwrap()
    }

    const KEY: u32 = (KF_KEYFRAME as u32) << 24;
    const KEYDELTA: u32 = (KF_KEYDELTA as u32) << 24;
    const DELTA: u32 = (KF_DELTA as u32) << 24;

    #[test]
    fn a_shape_made_from_frames_gives_them_back() {
        let frames: Vec<Vec<u8>> = (0..3)
            .map(|f| (0..10 * 13).map(|i| (i * 7 + f) as u8).collect())
            .collect();
        let shape = Shp::from_frames((10, 13), &frames).unwrap();
        assert_eq!((shape.width(), shape.height()), (10, 13));
        assert_eq!(shape.frame_count(), 3);
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(&shape.frame(i as u16).unwrap(), frame);
        }
    }

    /// A 2×2 shape with four frames: a key frame, a key delta, and two deltas that
    /// follow on from the key delta (frame 1).
    fn animated() -> Shp {
        let table_end = 14 + 4 * 8;
        let key = table_end as u32; // LCW: four literal pixels, end
        let kd = key + 6; // xor pixel 0 with 1
        let d2 = kd + 5; // xor pixel 1 with 2
        let d3 = d2 + 6; // xor pixel 3 with 4
        let data = [
            0x84, 10, 20, 30, 40, 0x80, // key frame
            0x01, 1, 0x80, 0, 0, // key delta
            0x81, 0x01, 2, 0x80, 0, 0, // delta for frame 2
            0x83, 0x01, 4, 0x80, 0, 0, // delta for frame 3
        ];
        shape(
            2,
            2,
            &[
                (KEY | key, 0),
                (KEYDELTA | kd, key),
                (DELTA | d2, 1),
                (DELTA | d3, 1),
            ],
            &data,
        )
    }

    #[test]
    fn builds_key_keydelta_and_delta_frames() {
        let shp = animated();
        assert_eq!(shp.frame(0).unwrap(), [10, 20, 30, 40]);
        assert_eq!(shp.frame(1).unwrap(), [10 ^ 1, 20, 30, 40]);
        assert_eq!(shp.frame(2).unwrap(), [10 ^ 1, 20 ^ 2, 30, 40]);
        assert_eq!(shp.frame(3).unwrap(), [10 ^ 1, 20 ^ 2, 30, 40 ^ 4]);
        assert_eq!(shp.frame_flags(2), Ok(KF_DELTA));
    }

    #[test]
    fn rejects_missing_frames_and_bad_offsets() {
        let shp = animated();
        assert_eq!(shp.frame(4), Err(ShpError::NoSuchFrame(4)));

        let broken = shape(2, 2, &[(KEY | 5000, 0)], &[]);
        assert!(matches!(broken.frame(0), Err(ShpError::OutOfBounds { .. })));
    }

    #[test]
    fn rejects_bad_headers() {
        assert_eq!(
            Shp::from_bytes(vec![0; 13]).unwrap_err(),
            ShpError::TooShort(13)
        );
        let mut empty = vec![0u8; 14];
        empty[0] = 1;
        assert!(matches!(
            Shp::from_bytes(empty),
            Err(ShpError::EmptySize { .. })
        ));
    }
}
