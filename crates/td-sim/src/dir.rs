//! Directions: a byte where 0 is north and values increase clockwise (64 is east),
//! and the tables that turn one into a shape frame.

/// A 256-step compass direction. port: DEFINES.H DirType
pub type Dir = u8;

pub const DIR_N: Dir = 0;
pub const DIR_NE: Dir = 32;
pub const DIR_E: Dir = 64;
pub const DIR_S: Dir = 128;
pub const DIR_W: Dir = 192;

/// Which of the eight compass points (0 = north, clockwise) a direction is
/// closest to.
///
/// port: FUNCTION.H Dir_Facing
pub fn dir_facing(dir: Dir) -> u8 {
    dir.wrapping_add(0x10) >> 5
}

/// The direction of one of the eight compass points.
///
/// port: FUNCTION.H Facing_Dir
pub fn facing_dir(facing: u8) -> Dir {
    facing << 5
}

/// Which of 32 facings a direction falls in. Not a plain division: the table
/// compensates for how the renderer distorted 45-degree angles.
///
/// port: CONST.CPP Facing32
#[rustfmt::skip]
pub const FACING32: [u8; 256] = [
    0,0,0,0,0,1,1,1,1,1,1,1,1,1,2,2,2,2,2,2,2,2,3,3,3,3,3,3,3,3,3,3,
    3,4,4,4,4,4,4,5,5,5,5,5,5,5,6,6,6,6,6,6,6,7,7,7,7,7,7,7,8,8,8,8,
    8,8,8,9,9,9,9,9,9,9,10,10,10,10,10,10,10,11,11,11,11,11,11,11,12,12,12,12,12,12,12,12,
    13,13,13,13,13,13,13,13,14,14,14,14,14,14,14,14,14,15,15,15,15,15,15,15,15,15,16,16,16,16,16,16,
    16,16,16,16,16,17,17,17,17,17,17,17,17,17,18,18,18,18,18,18,18,18,18,19,19,19,19,19,19,19,19,19,
    19,20,20,20,20,20,20,21,21,21,21,21,21,21,22,22,22,22,22,22,22,23,23,23,23,23,23,23,24,24,24,24,
    24,24,24,25,25,25,25,25,25,25,26,26,26,26,26,26,26,27,27,27,27,27,27,27,28,28,28,28,28,28,28,28,
    29,29,29,29,29,29,29,29,30,30,30,30,30,30,30,30,30,31,31,31,31,31,31,31,31,31,0,0,0,0,0,0,
];

/// port: FUNCTION.H Facing_To_32
pub fn facing_to_32(dir: Dir) -> usize {
    usize::from(FACING32[usize::from(dir)])
}

/// The body frame for each of 32 facings: the art runs counter-clockwise from
/// north.
///
/// port: TECHNO.CPP TechnoClass::BodyShape
pub const BODY_SHAPE: [u16; 32] = [
    0, 31, 30, 29, 28, 27, 26, 25, 24, 23, 22, 21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9,
    8, 7, 6, 5, 4, 3, 2, 1,
];

/// The infantry art's eight facings, for each of 32 facings.
///
/// port: INFANTRY.CPP InfantryClass::HumanShape
pub const HUMAN_SHAPE: [u16; 32] = [
    0, 0, 7, 7, 7, 7, 6, 6, 6, 6, 5, 5, 5, 5, 5, 4, 4, 4, 3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 0,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_points() {
        assert_eq!(dir_facing(DIR_N), 0);
        assert_eq!(dir_facing(DIR_E), 2);
        assert_eq!(dir_facing(DIR_W), 6);
        // Halfway between NW (224) and N rounds to north.
        assert_eq!(dir_facing(240), 0);
        assert_eq!(dir_facing(239), 7);
        assert_eq!(facing_dir(dir_facing(100)), 96);
    }

    #[test]
    fn facing_tables() {
        assert_eq!(facing_to_32(DIR_N), 0);
        assert_eq!(facing_to_32(DIR_E), 8);
        assert_eq!(facing_to_32(DIR_S), 16);
        assert_eq!(facing_to_32(DIR_W), 24);
        assert_eq!(facing_to_32(255), 0);
        // East-facing art is frame 24, west-facing frame 8.
        assert_eq!(BODY_SHAPE[facing_to_32(DIR_E)], 24);
        assert_eq!(BODY_SHAPE[facing_to_32(DIR_W)], 8);
    }
}
