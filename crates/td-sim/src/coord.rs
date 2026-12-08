//! Coordinates. A `COORDINATE` packs two 16-bit lepton values into 32 bits: x in the
//! low word, y in the high word. A cell is 256 leptons on a side (24 pixels), so the
//! high byte of each word is the cell and the low byte the position within it.
//!
//! port: FUNCTION.H / MiscAsm.cpp coordinate helpers

use crate::map::CellNumber;

pub type Coordinate = u32;

/// Leptons per cell side.
pub const CELL_LEPTON_W: i32 = 256;
/// Pixels per cell side.
pub const CELL_PIXEL_W: i32 = 24;

/// Packs a coordinate from its x and y lepton words.
///
/// port: FUNCTION.H XY_Coord (MAKE_LONG(y, x))
pub fn xy_coord(x: u16, y: u16) -> Coordinate {
    u32::from(y) << 16 | u32::from(x)
}

/// The x lepton word.
///
/// port: FUNCTION.H Coord_X
pub fn coord_x(coord: Coordinate) -> i16 {
    coord as u16 as i16
}

/// The y lepton word.
///
/// port: FUNCTION.H Coord_Y
pub fn coord_y(coord: Coordinate) -> i16 {
    (coord >> 16) as u16 as i16
}

/// The coordinate of a cell's centre. Only the low 12 bits of `cell` are used.
///
/// port: FUNCTION.H Cell_Coord
pub fn cell_coord(cell: CellNumber) -> Coordinate {
    let y = ((cell & 0x0FC0) << 2) | 0x80;
    let x = (((cell & 0x003F) << 1) + 1) << 7;
    xy_coord(x, y)
}

/// The cell containing a coordinate.
///
/// port: MiscAsm.cpp Coord_Cell
pub fn coord_cell(coord: Coordinate) -> CellNumber {
    let y = (coord >> 16) as u16;
    let x_cell = (coord >> 8) as u8;
    ((y & 0xFF00) >> 2) | u16::from(x_cell)
}

/// Adds two coordinates word by word, each word wrapping at 16 bits.
///
/// port: FUNCTION.H Coord_Add
pub fn coord_add(a: Coordinate, b: Coordinate) -> Coordinate {
    let x = (a as u16).wrapping_add(b as u16);
    let y = ((a >> 16) as u16).wrapping_add((b >> 16) as u16);
    xy_coord(x, y)
}

/// The game's distance approximation in leptons: the larger axis difference plus
/// half the smaller, computed in 16-bit registers.
///
/// port: MiscAsm.cpp Distance_Coord
pub fn distance(a: Coordinate, b: Coordinate) -> i32 {
    fn axis(a: u16, b: u16) -> i16 {
        let d = a.wrapping_sub(b) as i16;
        if d > 0 { d } else { d.wrapping_neg() }
    }
    let dx = axis(a as u16, b as u16);
    let dy = axis((a >> 16) as u16, (b >> 16) as u16);
    let (major, minor) = if dy > dx { (dy, dx) } else { (dx, dy) };
    i32::from((major as u16).wrapping_add(minor as u16 >> 1))
}

/// Which of five spots in a cell a coordinate is nearest: 0 for the centre, then 1-4
/// for the top-left, top-right, bottom-left and bottom-right quarters.
///
/// port: CELL.CPP CellClass::Spot_Index
pub fn spot_index(coord: Coordinate) -> u8 {
    let rel = coord & 0x00FF_00FF;
    if distance(rel, 0x0080_0080) < 60 {
        return 0;
    }
    let mut index = 0;
    if coord_x(rel) > 0x80 {
        index |= 0x01;
    }
    if coord_y(rel) > 0x80 {
        index |= 0x02;
    }
    index + 1
}

/// Converts leptons to pixels, rounding to nearest.
///
/// port: FUNCTION.H Lepton_To_Pixel
pub fn lepton_to_pixel(lepton: i32) -> i32 {
    (lepton * CELL_PIXEL_W + CELL_LEPTON_W / 2) / CELL_LEPTON_W
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_and_coordinates_round_trip() {
        // Cell 2340 is x 36, y 36: centre at (36*256+128, 36*256+128).
        let c = cell_coord(2340);
        assert_eq!((coord_x(c), coord_y(c)), (9344, 9344));
        assert_eq!(coord_cell(c), 2340);
        for cell in [0, 63, 64, 4095] {
            assert_eq!(coord_cell(cell_coord(cell)), cell);
        }
    }

    #[test]
    fn add_wraps_each_word_separately() {
        assert_eq!(
            coord_add(xy_coord(0xFFFF, 1), xy_coord(2, 3)),
            xy_coord(1, 4)
        );
    }

    #[test]
    fn distance_is_major_plus_half_minor() {
        assert_eq!(distance(xy_coord(0, 0), xy_coord(100, 40)), 120);
        assert_eq!(distance(xy_coord(100, 40), xy_coord(0, 0)), 120);
        assert_eq!(distance(xy_coord(5, 5), xy_coord(5, 5)), 0);
    }

    #[test]
    fn spots_within_a_cell() {
        assert_eq!(spot_index(cell_coord(100)), 0);
        assert_eq!(spot_index(xy_coord(0x10, 0x10)), 1);
        assert_eq!(spot_index(xy_coord(0xF0, 0x10)), 2);
        assert_eq!(spot_index(xy_coord(0x10, 0xF0)), 3);
        assert_eq!(spot_index(xy_coord(0xF0, 0xF0)), 4);
    }

    #[test]
    fn leptons_to_pixels() {
        assert_eq!(lepton_to_pixel(256), 24);
        assert_eq!(lepton_to_pixel(128), 12);
        assert_eq!(lepton_to_pixel(5), 0);
        assert_eq!(lepton_to_pixel(6), 1);
    }
}
