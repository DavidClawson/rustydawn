//! What an object aims at or heads for: another object, or a cell.
//!
//! port: TARGET.CPP (TARGET values, As_Target, As_Coord)

use crate::coord::{Coordinate, cell_coord};
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::world::World;

/// C++ `TARGET`. `TARGET_NONE` is `None` in an `Option<Target>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Target {
    Object(ObjectRef),
    Cell(CellNumber),
}

impl World {
    /// Where to go for a target: a cell's centre, or where an object is
    /// docked at (a building's pad or runway, otherwise its centre). 0 for
    /// none.
    ///
    /// port: TARGET.CPP As_Movement_Coord
    pub(crate) fn movement_coord(&self, target: Option<Target>) -> Coordinate {
        if !self.target_legal(target) {
            return 0;
        }
        match target {
            Some(Target::Cell(cell)) => cell_coord(cell),
            Some(Target::Object(ObjectRef::Building(b))) => self.docking_coord(b),
            Some(Target::Object(o)) => self.center_coord_of(o),
            None => 0,
        }
    }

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
