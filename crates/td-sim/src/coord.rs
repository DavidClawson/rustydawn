//! Coordinates. A `COORDINATE` packs two 16-bit lepton values into 32 bits: x in the
//! low word, y in the high word. A cell is 256 leptons on a side (24 pixels), so the
//! high byte of each word is the cell and the low byte the position within it.
//!
//! port: FUNCTION.H / MiscAsm.cpp coordinate helpers

use crate::dir::Dir;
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

/// Leptons for a pixel offset, rounded to nearest (C truncation of the
/// negative case keeps it symmetric).
///
/// port: FUNCTION.H Pixel_To_Lepton
pub fn pixel_to_lepton(pixel: i32) -> i32 {
    (pixel * 256 + 24 / 2 - if pixel < 0 { 24 - 1 } else { 0 }) / 24
}

/// A coordinate offset given in pixels.
///
/// port: FUNCTION.H XYP_Coord
pub fn xyp_coord(x: i32, y: i32) -> Coordinate {
    xy_coord(pixel_to_lepton(x) as u16, pixel_to_lepton(y) as u16)
}

/// Leptons for pixel offsets 0 to 23 (C++ `Pixel2Lepton`).
///
/// port: CONST.CPP Pixel2Lepton
pub const PIXEL2LEPTON: [u8; 24] = [
    0x00, 0x0B, 0x15, 0x20, 0x2B, 0x35, 0x40, 0x4B, 0x55, 0x60, 0x6B, 0x75, 0x80, 0x8B, 0x95, 0xA0,
    0xAB, 0xB5, 0xC0, 0xCB, 0xD5, 0xE0, 0xEB, 0xF5,
];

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

/// A cell offset of `x` across and `y` down, made as the original does: the
/// row and column are ORed, not added. So a negative `x` (whose high bits
/// are all set) swallows the row: (-1, -1) gives -1, not -65. Searches that
/// radiate out from a cell lean on this, looking at the wrong cells to the
/// left.
///
/// port: FUNCTION.H XY_Cell
pub fn xy_cell(x: i32, y: i32) -> i32 {
    (y << 6) | x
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

/// Subtracts two coordinates word by word, each word wrapping at 16 bits.
///
/// port: FUNCTION.H Coord_Sub
pub fn coord_sub(a: Coordinate, b: Coordinate) -> Coordinate {
    let x = (a as u16).wrapping_sub(b as u16);
    let y = ((a >> 16) as u16).wrapping_sub((b >> 16) as u16);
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

/// The cosine of each direction, times 127 (signed bytes).
///
/// port: COORD.CPP Move_Point (CosTable)
#[rustfmt::skip]
const COS_TABLE: [i8; 256] = [
    0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45,
    48, 51, 54, 57, 59, 62, 65, 67, 70, 73, 75, 78, 80, 82, 85, 87,
    89, 91, 94, 96, 98, 100, 101, 103, 105, 107, 108, 110, 111, 113, 114, 116,
    117, 118, 119, 120, 121, 122, 123, 123, 124, 125, 125, 126, 126, 126, 126, 126,
    127, 126, 126, 126, 126, 126, 125, 125, 124, 123, 123, 122, 121, 120, 119, 118,
    117, 116, 114, 113, 112, 110, 108, 107, 105, 103, 102, 100, 98, 96, 94, 91,
    89, 87, 85, 82, 80, 78, 75, 73, 70, 67, 65, 62, 59, 57, 54, 51,
    48, 45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3,
    0, -3, -6, -9, -12, -15, -18, -21, -24, -27, -30, -33, -36, -39, -42, -45,
    -48, -51, -54, -57, -59, -62, -65, -67, -70, -73, -75, -78, -80, -82, -85, -87,
    -89, -91, -94, -96, -98, -100, -102, -103, -105, -107, -108, -110, -111, -113, -114, -116,
    -117, -118, -119, -120, -121, -122, -123, -123, -124, -125, -125, -126, -126, -126, -126, -126,
    -126, -126, -126, -126, -126, -126, -125, -125, -124, -123, -123, -122, -121, -120, -119, -118,
    -117, -116, -114, -113, -112, -110, -108, -107, -105, -103, -102, -100, -98, -96, -94, -91,
    -89, -87, -85, -82, -80, -78, -75, -73, -70, -67, -65, -62, -59, -57, -54, -51,
    -48, -45, -42, -39, -36, -33, -30, -27, -24, -21, -18, -15, -12, -9, -6, -3,
];

/// The sine of each direction, times 127 (signed bytes; upward is positive).
///
/// port: COORD.CPP Move_Point (SinTable)
#[rustfmt::skip]
const SIN_TABLE: [i8; 256] = [
    127, 126, 126, 126, 126, 126, 125, 125, 124, 123, 123, 122, 121, 120, 119, 118,
    117, 116, 114, 113, 112, 110, 108, 107, 105, 103, 102, 100, 98, 96, 94, 91,
    89, 87, 85, 82, 80, 78, 75, 73, 70, 67, 65, 62, 59, 57, 54, 51,
    48, 45, 42, 39, 36, 33, 30, 27, 24, 21, 18, 15, 12, 9, 6, 3,
    0, -3, -6, -9, -12, -15, -18, -21, -24, -27, -30, -33, -36, -39, -42, -45,
    -48, -51, -54, -57, -59, -62, -65, -67, -70, -73, -75, -78, -80, -82, -85, -87,
    -89, -91, -94, -96, -98, -100, -102, -103, -105, -107, -108, -110, -111, -113, -114, -116,
    -117, -118, -119, -120, -121, -122, -123, -123, -124, -125, -125, -126, -126, -126, -126, -126,
    -126, -126, -126, -126, -126, -126, -125, -125, -124, -123, -123, -122, -121, -120, -119, -118,
    -117, -116, -114, -113, -112, -110, -108, -107, -105, -103, -102, -100, -98, -96, -94, -91,
    -89, -87, -85, -82, -80, -78, -75, -73, -70, -67, -65, -62, -59, -57, -54, -51,
    -48, -45, -42, -39, -36, -33, -30, -27, -24, -21, -18, -15, -12, -9, -6, -3,
    0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, 42, 45,
    48, 51, 54, 57, 59, 62, 65, 67, 70, 73, 75, 78, 80, 82, 85, 87,
    89, 91, 94, 96, 98, 100, 101, 103, 105, 107, 108, 110, 111, 113, 114, 116,
    117, 118, 119, 120, 121, 122, 123, 123, 124, 125, 125, 126, 126, 126, 126, 126,
];

/// `value * distance / 128` as the original's 16-bit multiply computes it:
/// the product's bits 7 to 22.
///
/// port: COORD.CPP calcx, calcy
fn scale(value: i8, distance: u16) -> i16 {
    let product = i32::from(value) * i32::from(distance as i16);
    (product >> 7) as i16
}

/// Moves a coordinate `distance` leptons in direction `dir`.
///
/// port: COORD.CPP Coord_Move, Move_Point
pub fn coord_move(start: Coordinate, dir: Dir, distance: u16) -> Coordinate {
    let x = coord_x(start).wrapping_add(scale(COS_TABLE[usize::from(dir)], distance));
    let y = coord_y(start).wrapping_sub(scale(SIN_TABLE[usize::from(dir)], distance));
    xy_coord(x as u16, y as u16)
}

/// How far `distance` goes along each axis in direction `dir` (x east, y
/// south), as [`coord_move`] works it out.
pub fn move_delta(dir: Dir, distance: u16) -> (i16, i16) {
    (
        scale(COS_TABLE[usize::from(dir)], distance),
        scale(SIN_TABLE[usize::from(dir)], distance).wrapping_neg(),
    )
}

/// Moves a point on the screen `distance` pixels in direction `dir`.
///
/// port: COORD.CPP Move_Point
pub fn move_point(x: i16, y: i16, dir: Dir, distance: u16) -> (i16, i16) {
    (
        x.wrapping_add(scale(COS_TABLE[usize::from(dir)], distance)),
        y.wrapping_sub(scale(SIN_TABLE[usize::from(dir)], distance)),
    )
}

/// The direction (0-255, north 0, clockwise) from one point to another, as the
/// original's assembly computes it. Due east comes out 63 and due south 127,
/// and from a point to itself 255.
///
/// port: MiscAsm.cpp Desired_Facing256
pub fn desired_facing256(srcx: i32, srcy: i32, dstx: i32, dsty: i32) -> Dir {
    let mut quadrant: u32 = 0;
    let mut major = dstx.wrapping_sub(srcx) as u32;
    if (major as i32) < 0 {
        major = major.wrapping_neg();
        quadrant = 0xC0;
    }
    let mut minor = srcy.wrapping_sub(dsty) as u32;
    if (minor as i32) < 0 {
        quadrant ^= 0x40;
        minor = minor.wrapping_neg();
    }
    let mut flip = (quadrant & 0x40) ^ 0x40;
    if minor >= major {
        std::mem::swap(&mut minor, &mut major);
        flip ^= 0x40;
    }
    if minor & 0xFFFF_FF00 == 0 {
        while major & 0xFFFF_FF00 != 0 {
            major >>= 1;
            minor >>= 1;
        }
    }
    let mut value = if major == 0 {
        0xFFFF_FFFF
    } else {
        ((u64::from(minor) << 8) / u64::from(major)) as u32
    };
    value >>= 3;
    if flip != 0 {
        flip -= 1;
        value = value.wrapping_neg();
    }
    value.wrapping_add(flip).wrapping_add(quadrant) as u8
}

/// The nearest of the eight compass directions from one point to another.
///
/// port: MiscAsm.cpp Desired_Facing8
pub fn desired_facing8(x1: i32, y1: i32, x2: i32, y2: i32) -> Dir {
    const NEW_FACING8: [u8; 16] = [1, 2, 1, 0, 7, 6, 7, 0, 3, 2, 3, 4, 5, 6, 5, 4];
    let mut index = 0;
    let mut dy = y1.wrapping_sub(y2) as u32;
    if (dy as i32) < 0 {
        index += 1;
        dy = dy.wrapping_neg();
    }
    index <<= 1;
    let mut dx = x2.wrapping_sub(x1) as u32;
    if (dx as i32) < 0 {
        index += 1;
        dx = dx.wrapping_neg();
    }
    let y_is_bigger = dx < dy;
    let (small, big) = if y_is_bigger { (dx, dy) } else { (dy, dx) };
    index = (index << 1) | usize::from(y_is_bigger);
    index = (index << 1) | usize::from(small < big.wrapping_add(1) >> 1);
    NEW_FACING8[index] << 5
}

/// port: FUNCTION.H Direction (COORDINATE)
pub fn direction(from: Coordinate, to: Coordinate) -> Dir {
    desired_facing256(
        i32::from(coord_x(from)),
        i32::from(coord_y(from)),
        i32::from(coord_x(to)),
        i32::from(coord_y(to)),
    )
}

/// port: FUNCTION.H Direction8
pub fn direction8(from: Coordinate, to: Coordinate) -> Dir {
    desired_facing8(
        i32::from(coord_x(from)),
        i32::from(coord_y(from)),
        i32::from(coord_x(to)),
        i32::from(coord_y(to)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xy_cell_ors_a_negative_column_over_the_row() {
        assert_eq!(xy_cell(1, -1), -63);
        assert_eq!(xy_cell(2, 3), 194);
        assert_eq!(xy_cell(-1, -1), -1);
        assert_eq!(xy_cell(-2, 2), -2);
    }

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

    #[test]
    fn facings_of_the_compass_points() {
        // The assembly's quirks: east and south come out one short.
        assert_eq!(desired_facing256(100, 100, 100, 0), 0);
        assert_eq!(desired_facing256(100, 100, 200, 0), 32);
        assert_eq!(desired_facing256(100, 100, 200, 100), 63);
        assert_eq!(desired_facing256(100, 100, 100, 200), 127);
        assert_eq!(desired_facing256(100, 100, 0, 100), 192);
        assert_eq!(desired_facing256(100, 100, 100, 100), 255);
        for (dx, dy, dir) in [
            (0, -9, 0),
            (9, -9, 32),
            (9, 0, 64),
            (9, 9, 96),
            (0, 9, 128),
            (-9, 9, 160),
            (-9, 0, 192),
            (-9, -9, 224),
        ] {
            assert_eq!(
                desired_facing8(50, 50, 50 + dx, 50 + dy),
                dir,
                "({dx},{dy})"
            );
        }
        // Nearer east than north-east.
        assert_eq!(desired_facing8(50, 50, 60, 46), 64);
    }

    #[test]
    fn moving_along_the_axes() {
        // The tables run from -126 to 127, not to 128: a cell's move falls 2
        // leptons short going north or east, and 4 going south or west.
        let (x, y) = (9344, 9344);
        let start = xy_coord(x, y);
        assert_eq!(coord_move(start, 0, 0x100), xy_coord(x, y - 254));
        assert_eq!(coord_move(start, 64, 0x100), xy_coord(x + 254, y));
        assert_eq!(coord_move(start, 128, 0x100), xy_coord(x, y + 252));
        assert_eq!(coord_move(start, 192, 0x100), xy_coord(x - 252, y));
    }
}
