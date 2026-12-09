//! The houses' threat maps: each house rates every 4x4-cell region of the
//! map by the risk of the enemy soldiers, vehicles, aircraft and buildings
//! in and around it. Team members on round-about routes steer clear of
//! regions rated above their team's own risk, and a beaten team falls back
//! towards the least threatened of its house's unarmed buildings.
//!
//! The rating is kept up as objects go down onto the map and come up off
//! it, at their cell at that moment; one that moves while down (as vehicles
//! between cells do) takes its rating with it only when next lifted, as in
//! the original.
//!
//! port: REGION.H RegionClass, HOUSE.CPP HouseClass::Adjust_Threat,
//! CELL.CPP CellClass::Adjust_Threat, MAP.CPP MapClass::Cell_Region,
//! MapClass::Cell_Threat, OBJECT.CPP ObjectClass::Mark (the threat part)

use crate::coord::coord_cell;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::world::World;

/// Cells across (and down) a region (C++ `REGION_WIDTH`, `REGION_HEIGHT`).
const REGION_WIDTH: i32 = 4;
/// Regions across the map, with a spare one each side (C++
/// `MAP_REGION_WIDTH`).
const MAP_REGION_WIDTH: i32 = (64 + (REGION_WIDTH - 1)) / REGION_WIDTH + 2;
/// How many regions a house rates (C++ `MAP_TOTAL_REGIONS`).
pub const MAP_TOTAL_REGIONS: usize = (MAP_REGION_WIDTH * MAP_REGION_WIDTH) as usize;

/// The region a cell lies in.
///
/// port: MAP.CPP MapClass::Cell_Region
fn cell_region(cell: CellNumber) -> i32 {
    let (x, y) = (i32::from(cell) & 63, i32::from(cell) >> 6);
    (x / REGION_WIDTH + 1) + (y / REGION_WIDTH + 1) * MAP_REGION_WIDTH
}

impl World {
    /// A soldier, vehicle, aircraft or building going down onto the map
    /// (`down`) or coming up off it: every other house but the owner's
    /// human allies rates its region (and, at a half or a quarter, the
    /// regions round it) by the object's risk.
    ///
    /// port: OBJECT.CPP ObjectClass::Mark (MARK_DOWN, MARK_UP: the threat),
    /// CELL.CPP CellClass::Adjust_Threat, HOUSE.CPP HouseClass::Adjust_Threat
    pub(crate) fn mark_threat(&mut self, object: ObjectRef, down: bool) {
        if !World::is_techno(object) {
            return;
        }
        let threat = self.risk_of(object);
        let Some(owner) = self.owner_of(object) else {
            return;
        };
        let region = cell_region(coord_cell(self.coord_of(object)));
        const VAL: [i32; 9] = [
            -MAP_REGION_WIDTH - 1,
            -MAP_REGION_WIDTH,
            -MAP_REGION_WIDTH + 1,
            -1,
            0,
            1,
            MAP_REGION_WIDTH - 1,
            MAP_REGION_WIDTH,
            MAP_REGION_WIDTH + 1,
        ];
        const THR: [i32; 9] = [2, 1, 2, 1, 0, 1, 2, 1, 2];
        for house in House::ALL {
            if house == owner || (self.is_human(house) && self.is_ally(house, Some(owner))) {
                continue;
            }
            let regions = &mut self.regions[house as usize];
            for (val, thr) in VAL.iter().zip(THR) {
                let r = (region + val) as usize;
                if down {
                    regions[r] += threat >> thr;
                } else {
                    regions[r] -= threat >> thr;
                }
            }
        }
    }

    /// How threatening a house finds a cell: its region's rating, or 1 for
    /// an unrated cell the house can see.
    ///
    /// port: MAP.CPP MapClass::Cell_Threat
    pub(crate) fn cell_threat(&self, cell: CellNumber, house: House) -> i32 {
        let threat = self.regions[house as usize][cell_region(cell) as usize];
        if threat == 0 && self.cells[usize::from(cell)].is_visible(house) {
            1
        } else {
            threat
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_are_four_cells_square_with_a_border() {
        assert_eq!(MAP_REGION_WIDTH, 18);
        assert_eq!(cell_region(0), 19);
        assert_eq!(cell_region(3), 19);
        assert_eq!(cell_region(4), 20);
        assert_eq!(cell_region(4 * 64), 37);
        assert_eq!(cell_region(4095), 16 + 16 * 18);
    }
}
