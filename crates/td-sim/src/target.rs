//! What an object aims at or heads for: another object, or a cell.
//!
//! port: TARGET.CPP (TARGET values, As_Target, As_Coord)

use crate::coord::{Coordinate, cell_coord};
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::world::World;

/// C++ `TARGET`. `TARGET_NONE` is `None` in an `Option<Target>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Object(ObjectRef),
    Cell(CellNumber),
}

impl World {
    /// Where a target is: a cell's centre, or the point to aim at on an
    /// object (0 for one that is gone).
    ///
    /// port: TARGET.CPP As_Coord
    pub fn target_coord(&self, target: Target) -> Coordinate {
        match target {
            Target::Cell(cell) => cell_coord(cell),
            Target::Object(object) if self.exists(object) => self.object_target_coord(object),
            Target::Object(_) => 0,
        }
    }
}
