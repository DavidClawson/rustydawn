//! Westwood `.VQA` movies, version 2 as Tiberian Dawn's are: an IFF file
//! of 4×2 pixel blocks drawn from a codebook, with a palette and the
//! sound alongside.
//!
//! Each frame's chunk (`VQFR`) holds a table of block numbers (`VPT0`, or
//! `VPTZ` compressed with LCW) and may hold a palette (`CPL0`/`CPLZ`), a
//! whole codebook (`CBF0`/`CBFZ`) or a part of the next one
//! (`CBP0`/`CBPZ`). The parts gather over `groupsize` frames into the
//! next of three codebook buffers; a frame draws with the codebook that
//! was complete when it began. The sound comes in `SND0` (plain), `SND1`
//! (Westwood's delta scheme) or `SND2` (SOS ADPCM) chunks between the
//! frames, the first a half second ahead.
//!
//! port: Vanilla-Conquer common/vqaloader.cpp (VQA_Open, VQA_LoadFrame,
//! VQA_Load_VQF, VQA_Load_CBF0/CBFZ/CBP0/CBPZ, VQA_Load_CPL0/CPLZ,
//! VQA_Load_SND0/SND1/SND2), common/vqadrawer.cpp (VQA_PrepareFrame),
//! common/unvqbuff.cpp (UnVQ_4x2)

use thiserror::Error;

use crate::aud::{SosChannel, sos_decode, unzap};
use crate::codec::{CodecError, lcw_uncompress};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VqaError {
    #[error("not a VQA file")]
    NotVqa,
    #[error("VQA data ends early")]
    Truncated,
    #[error("VQA version {0} isn't supported")]
    Version(u16),
    #[error("VQA blocks of {0}x{1} aren't supported")]
    Blocks(u8, u8),
    #[error("a frame's block table is too short")]
    ShortPointers,
    #[error(transparent)]
    Codec(#[from] CodecError),
}

/// The header (`VQHD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VqaHeader {
    pub version: u16,
    pub flags: u16,
    pub frames: u16,
    pub width: u16,
    pub height: u16,
    pub block_width: u8,
    pub block_height: u8,
    /// Frames a second.
    pub frame_rate: u8,
    /// How many frames a codebook's parts are spread over.
    pub group_size: u8,
    /// The most codebook entries.
    pub cb_entries: u16,
    /// Samples a second, channels and bits a sample (0 if silent).
    pub sample_rate: u16,
    pub channels: u8,
    pub bits: u8,
}

/// A movie, its frames found but not yet decoded.
#[derive(Debug, Clone)]
pub struct Vqa {
    pub header: VqaHeader,
    data: Vec<u8>,
    /// Each frame's chunk: the start and length of its body.
    frames: Vec<(usize, usize)>,
    /// The sound chunks in order: their tag, start and length.
    sounds: Vec<([u8; 4], usize, usize)>,
}

/// One chunk: its tag and body.
fn chunks(data: &[u8]) -> impl Iterator<Item = ([u8; 4], usize, usize)> + '_ {
    let mut pos = 0;
    std::iter::from_fn(move || {
        if pos + 8 > data.len() {
            return None;
        }
        let tag: [u8; 4] = data[pos..pos + 4].try_into().unwrap();
        let size = u32::from_be_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let start = pos + 8;
        let len = size.min(data.len() - start);
        pos = start + size + (size & 1);
        Some((tag, start, len))
    })
}

impl Vqa {
    /// Reads the header and finds the frames and the sound.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, VqaError> {
        if data.len() < 12 || &data[..4] != b"FORM" || &data[8..12] != b"WVQA" {
            return Err(VqaError::NotVqa);
        }
        let mut header = None;
        let mut frames = Vec::new();
        let mut sounds = Vec::new();
        for (tag, start, len) in chunks(&data[12..]) {
            let (start, body) = (start + 12, &data[12 + start..12 + start + len]);
            match &tag {
                b"VQHD" => {
                    if body.len() < 28 {
                        return Err(VqaError::Truncated);
                    }
                    let u16_at = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
                    header = Some(VqaHeader {
                        version: u16_at(0),
                        flags: u16_at(2),
                        frames: u16_at(4),
                        width: u16_at(6),
                        height: u16_at(8),
                        block_width: body[10],
                        block_height: body[11],
                        frame_rate: body[12],
                        // VQA_Open: a group size of 0 means the usual 8.
                        group_size: if body[13] == 0 { 8 } else { body[13] },
                        cb_entries: u16_at(16),
                        sample_rate: u16_at(24),
                        channels: body[26],
                        bits: body[27],
                    });
                }
                b"VQFR" => frames.push((start, len)),
                b"SND0" | b"SND1" | b"SND2" => sounds.push((tag, start, len)),
                _ => {}
            }
        }
        let header = header.ok_or(VqaError::Truncated)?;
        if header.version != 2 {
            return Err(VqaError::Version(header.version));
        }
        if (header.block_width, header.block_height) != (4, 2) {
            return Err(VqaError::Blocks(header.block_width, header.block_height));
        }
        frames.truncate(usize::from(header.frames));
        Ok(Self {
            header,
            data,
            frames,
            sounds,
        })
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The whole sound track, as signed 16-bit samples (interleaved if
    /// stereo) at the header's rate; empty if the movie is silent.
    ///
    /// port: VQA_Load_SND0, VQA_Load_SND1, VQA_Load_SND2
    pub fn audio(&self) -> Vec<i16> {
        let channels = usize::from(self.header.channels.clamp(1, 2));
        let mut out = Vec::new();
        let mut state = [SosChannel::default(); 2];
        for &(tag, start, len) in &self.sounds {
            let body = &self.data[start..start + len];
            match &tag {
                b"SND0" => {
                    if self.header.bits == 16 {
                        out.extend(
                            body.as_chunks::<2>()
                                .0
                                .iter()
                                .map(|&b| i16::from_le_bytes(b)),
                        );
                    } else {
                        out.extend(body.iter().map(|&b| (i16::from(b) - 128) << 8));
                    }
                }
                b"SND1" => {
                    // A header of the output and input sizes, then
                    // Westwood's 8-bit delta codes (or plain if equal).
                    if body.len() < 4 {
                        continue;
                    }
                    let size = usize::from(u16::from_le_bytes([body[0], body[1]]));
                    let packed = usize::from(u16::from_le_bytes([body[2], body[3]]));
                    let bytes = if size == packed {
                        body[4..].iter().take(size).copied().collect()
                    } else {
                        unzap(&body[4..], size)
                    };
                    out.extend(bytes.iter().map(|&b| (i16::from(b) - 128) << 8));
                }
                _ => sos_decode(body, len * 4 / channels, channels, &mut state, &mut out),
            }
        }
        out
    }
}

/// Decodes a movie's frames in order.
#[derive(Debug, Clone)]
pub struct VqaPlayer {
    /// The three codebook buffers (VQACBNode), each `MaxCBSize` bytes.
    codebooks: [Vec<u8>; 3],
    /// The buffer the next codebook goes into (CurCB) and the one in use
    /// (FullCB).
    next: usize,
    full: usize,
    /// The parts of the next codebook gathered so far (only their length
    /// matters for plain parts, which go straight into the buffer), and
    /// how many.
    parts: Vec<u8>,
    part_count: u8,
    /// Whether the gathered parts are compressed (CBPZ).
    parts_packed: bool,
    pixels: Vec<u8>,
    palette: Option<Vec<u8>>,
    frame: usize,
}

/// A decoded frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VqaFrame<'a> {
    /// width × height palette indices.
    pub pixels: &'a [u8],
    /// The palette (6-bit values, as stored, up to 256 colours) if this
    /// frame brings one.
    pub palette: Option<&'a [u8]>,
}

impl VqaPlayer {
    pub fn new(vqa: &Vqa) -> Self {
        let h = &vqa.header;
        let size =
            (usize::from(h.block_width) * usize::from(h.block_height) * usize::from(h.cb_entries)
                + 250)
                & !3;
        Self {
            codebooks: [vec![0; size], vec![0; size], vec![0; size]],
            next: 0,
            full: 0,
            parts: Vec::new(),
            part_count: 0,
            parts_packed: false,
            pixels: vec![0; usize::from(h.width) * usize::from(h.height)],
            palette: None,
            frame: 0,
        }
    }

    /// The next frame, or `None` after the last.
    pub fn next_frame<'a>(&'a mut self, vqa: &Vqa) -> Option<Result<VqaFrame<'a>, VqaError>> {
        let &(start, len) = vqa.frames.get(self.frame)?;
        self.frame += 1;
        let body = &vqa.data[start..start + len];
        Some(self.decode(vqa, body).map(|new_palette| VqaFrame {
            pixels: &self.pixels,
            palette: if new_palette {
                self.palette.as_deref()
            } else {
                None
            },
        }))
    }

    /// port: VQA_LoadFrame, VQA_Load_VQF, VQA_PrepareFrame, UnVQ_4x2
    fn decode(&mut self, vqa: &Vqa, body: &[u8]) -> Result<bool, VqaError> {
        let h = &vqa.header;
        // The codebook in use as the frame begins.
        let codebook = self.full;
        let mut pointers = None;
        let mut new_palette = false;
        for (tag, start, len) in chunks(body) {
            let chunk = &body[start..start + len];
            match &tag {
                b"CBF0" | b"CBFZ" => {
                    let buffer = &mut self.codebooks[self.next];
                    if &tag == b"CBF0" {
                        let n = chunk.len().min(buffer.len());
                        buffer[..n].copy_from_slice(&chunk[..n]);
                    } else {
                        lcw_uncompress(chunk, buffer)?;
                    }
                    self.part_count = 0;
                    self.parts.clear();
                    self.full = self.next;
                    self.next = (self.next + 1) % 3;
                }
                b"CBP0" | b"CBPZ" => {
                    if self.part_count == 0 {
                        self.parts.clear();
                    }
                    self.parts_packed = &tag == b"CBPZ";
                    if self.parts_packed {
                        self.parts.extend_from_slice(chunk);
                    } else {
                        // Plain parts go straight into the buffer, which
                        // is the one in use until a first codebook is
                        // complete.
                        let buffer = &mut self.codebooks[self.next];
                        let at = self.parts.len().min(buffer.len());
                        let n = chunk.len().min(buffer.len() - at);
                        buffer[at..at + n].copy_from_slice(&chunk[..n]);
                        self.parts.resize(self.parts.len() + chunk.len(), 0);
                    }
                    self.part_count += 1;
                    if self.part_count == h.group_size {
                        self.part_count = 0;
                        if self.parts_packed {
                            lcw_uncompress(&self.parts, &mut self.codebooks[self.next])?;
                        }
                        self.parts.clear();
                        self.full = self.next;
                        self.next = (self.next + 1) % 3;
                    }
                }
                b"CPL0" => {
                    self.palette = Some(chunk.to_vec());
                    new_palette = true;
                }
                b"CPLZ" => {
                    let mut palette = vec![0; 1792];
                    let n = lcw_uncompress(chunk, &mut palette)?;
                    palette.truncate(n);
                    self.palette = Some(palette);
                    new_palette = true;
                }
                b"VPT0" => pointers = Some(chunk.to_vec()),
                b"VPTZ" => {
                    let blocks = usize::from(h.width / 4) * usize::from(h.height / 2);
                    let mut out = vec![0; blocks * 2];
                    lcw_uncompress(chunk, &mut out)?;
                    pointers = Some(out);
                }
                _ => {}
            }
        }
        if let Some(pointers) = pointers {
            self.draw(h, codebook, &pointers)?;
        }
        Ok(new_palette)
    }

    /// Draws the blocks: low bytes of the block numbers, then high bytes;
    /// a high byte of 15 fills the block with the low byte's colour.
    ///
    /// port: UnVQ_4x2
    fn draw(&mut self, h: &VqaHeader, codebook: usize, pointers: &[u8]) -> Result<(), VqaError> {
        let (across, down) = (usize::from(h.width / 4), usize::from(h.height / 2));
        let blocks = across * down;
        if pointers.len() < blocks * 2 {
            return Err(VqaError::ShortPointers);
        }
        let width = usize::from(h.width);
        let book = &self.codebooks[codebook];
        for row in 0..down {
            for col in 0..across {
                let i = row * across + col;
                let (lo, hi) = (pointers[i], pointers[i + blocks]);
                let at = row * 2 * width + col * 4;
                if hi == 15 {
                    self.pixels[at..at + 4].fill(lo);
                    self.pixels[at + width..at + width + 4].fill(lo);
                } else {
                    let entry = (usize::from(hi) << 8 | usize::from(lo)) * 8;
                    let block = book.get(entry..entry + 8).unwrap_or(&[0; 8]);
                    self.pixels[at..at + 4].copy_from_slice(&block[..4]);
                    self.pixels[at + width..at + width + 4].copy_from_slice(&block[4..]);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = tag.to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
        if body.len() & 1 == 1 {
            out.push(0);
        }
        out
    }

    /// An 8×2 movie (two blocks) of `frames`, groups of 2 codebook parts.
    fn movie(frames: &[Vec<u8>]) -> Vec<u8> {
        let mut header = vec![0u8; 42];
        header[0] = 2; // version
        header[4] = frames.len() as u8;
        header[6] = 8; // width
        header[8] = 2; // height
        header[10] = 4;
        header[11] = 2;
        header[12] = 15;
        header[13] = 2; // group size
        header[16] = 4; // codebook entries
        let mut body = b"WVQA".to_vec();
        body.extend(chunk(b"VQHD", &header));
        for f in frames {
            body.extend(chunk(b"VQFR", f));
        }
        let mut out = b"FORM".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn blocks_come_from_the_codebook_or_are_solid() {
        let book: Vec<u8> = (0..32).collect();
        let mut f0 = chunk(b"CBF0", &book);
        f0.extend(chunk(b"CPL0", &[1, 2, 3]));
        // Block 0 is codebook entry 2; block 1 is solid colour 9.
        f0.extend(chunk(b"VPT0", &[2, 9, 0, 15]));
        let vqa = Vqa::from_bytes(movie(&[f0])).unwrap();
        let mut player = VqaPlayer::new(&vqa);
        let frame = player.next_frame(&vqa).unwrap().unwrap();
        assert_eq!(frame.palette, Some(&[1u8, 2, 3][..]));
        assert_eq!(
            frame.pixels,
            &[16, 17, 18, 19, 9, 9, 9, 9, 20, 21, 22, 23, 9, 9, 9, 9]
        );
        assert!(player.next_frame(&vqa).is_none());
    }

    #[test]
    fn a_gathered_codebook_is_used_from_the_next_frame() {
        let mut f0 = chunk(b"CBF0", &[1; 32]);
        f0.extend(chunk(b"VPT0", &[0, 0, 0, 0]));
        let mut f1 = chunk(b"CBP0", &[2; 16]);
        f1.extend(chunk(b"VPT0", &[0, 0, 0, 0]));
        let mut f2 = chunk(b"CBP0", &[3; 16]);
        f2.extend(chunk(b"VPT0", &[0, 0, 0, 0]));
        let f3 = chunk(b"VPT0", &[0, 0, 0, 0]);
        let vqa = Vqa::from_bytes(movie(&[f0, f1, f2, f3])).unwrap();
        let mut player = VqaPlayer::new(&vqa);
        let mut firsts = Vec::new();
        while let Some(frame) = player.next_frame(&vqa) {
            firsts.push(frame.unwrap().pixels[0]);
        }
        // The full codebook shows at once (its buffer is the one in use);
        // the parts complete in frame 2 and show from frame 3.
        assert_eq!(firsts, [1, 1, 1, 2]);
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(
            Vqa::from_bytes(b"FORMxxxxWSA ".to_vec()).unwrap_err(),
            VqaError::NotVqa
        );
    }
}
