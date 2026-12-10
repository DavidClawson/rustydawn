//! Shape blocks: the older multi-shape files, such as the mouse cursors
//! (`MOUSE.SHP`). Unlike keyframe shapes, each shape has its own size.
//!
//! ```text
//! block:  u16 count, then count × i32 offsets, each from byte 2 of the file
//! shape:  u16 type     bit 0: 16 colours, with a table; bit 1: not compressed
//!         u8  height
//!         u16 width
//!         u8  original height (the rows stored)
//!         u16 size     of the shape, header included
//!         u16 length   of the pixel data once uncompressed
//!         [16 colour table, if bit 0]
//!         pixel data, LCW-compressed unless bit 1
//! ```
//!
//! The pixel data runs left to right, top to bottom: a non-zero byte is one
//! pixel (through the colour table, for a 16-colour shape), and a zero byte
//! is followed by a count of transparent pixels.
//!
//! port: WIN32LIB/SHAPE.H Shape_Type and ShapeBlock_Type, WIN32LIB/GETSHAPE.CPP
//! Extract_Shape; the mouse cursor decoder from Vanilla-Conquer's
//! common/wwmouse.cpp WWMouseClass::Set_Mouse_Cursor (the Remaster's is
//! assembly left out of its source)

use crate::codec::lcw_uncompress;

/// The fixed part of a shape's header.
const HEADER: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShapeBlockError {
    #[error("shape block is truncated")]
    Truncated,
    #[error("shape {0}'s offset is outside the file")]
    BadOffset(usize),
    #[error("shape {0}'s pixel data doesn't decompress")]
    BadData(usize),
}

/// One shape: palette indices, 0 transparent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockShape {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Decodes every shape in a shape block.
pub fn parse_shape_block(bytes: &[u8]) -> Result<Vec<BlockShape>, ShapeBlockError> {
    let u16_at = |at: usize| -> Result<usize, ShapeBlockError> {
        bytes
            .get(at..at + 2)
            .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
            .ok_or(ShapeBlockError::Truncated)
    };
    let count = u16_at(0)?;
    (0..count)
        .map(|index| {
            let at = 2 + index * 4;
            let offset = bytes
                .get(at..at + 4)
                .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or(ShapeBlockError::Truncated)?;
            let start = usize::try_from(offset)
                .ok()
                .map(|o| o + 2)
                .filter(|&s| s + HEADER <= bytes.len())
                .ok_or(ShapeBlockError::BadOffset(index))?;
            decode_shape(&bytes[start..], index)
        })
        .collect()
}

fn decode_shape(shape: &[u8], index: usize) -> Result<BlockShape, ShapeBlockError> {
    let kind = u16::from_le_bytes([shape[0], shape[1]]);
    let width = usize::from(u16::from_le_bytes([shape[3], shape[4]]));
    let height = usize::from(shape[5]);
    let length = usize::from(u16::from_le_bytes([shape[8], shape[9]]));
    let compact = kind & 1 != 0;
    let mut rest = &shape[HEADER..];
    let table: Option<&[u8]> = if compact {
        let t = rest.get(..16).ok_or(ShapeBlockError::Truncated)?;
        rest = &rest[16..];
        Some(t)
    } else {
        None
    };
    let unpacked;
    let data: &[u8] = if kind & 2 == 0 {
        let mut buffer = vec![0; length];
        lcw_uncompress(rest, &mut buffer).map_err(|_| ShapeBlockError::BadData(index))?;
        unpacked = buffer;
        &unpacked
    } else {
        rest
    };
    let mut pixels = Vec::with_capacity(width * height);
    let mut bytes = data.iter().copied();
    while pixels.len() < width * height {
        let byte = bytes.next().ok_or(ShapeBlockError::BadData(index))?;
        if byte != 0 {
            pixels.push(table.map_or(byte, |t| t[usize::from(byte) & 15]));
        } else {
            let run = usize::from(bytes.next().ok_or(ShapeBlockError::BadData(index))?);
            pixels.extend(std::iter::repeat_n(0, run));
        }
    }
    pixels.truncate(width * height);
    Ok(BlockShape {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_an_uncompressed_shape_with_runs() {
        // One 3×2 uncompressed shape: 5, (2 clear), 7, 8, 9.
        let mut file = vec![1, 0, 4, 0, 0, 0];
        file.extend([2, 0, 2, 3, 0, 2, 0, 0, 5, 0]);
        file.extend([5, 0, 2, 7, 8, 9]);
        let shapes = parse_shape_block(&file).unwrap();
        assert_eq!(
            shapes,
            [BlockShape {
                width: 3,
                height: 2,
                pixels: vec![5, 0, 0, 7, 8, 9],
            }]
        );
    }
}
