//! Tiberium growing and spreading: the map's slow scan, 29 cells a tick,
//! which notes cells that can grow denser or seed their neighbours, and after
//! each full pass grows two and spreads from two.
//!
//! port: MAP.CPP MapClass::Logic

use td_data::{LandType, OVERLAY_NONE, OverlayType};

use crate::layer::ObjectRef;
use crate::map::{CellNumber, Facing, MAP_CELL_TOTAL, OVERLAY_TIBERIUM1, OVERLAY_TIBERIUM12};
use crate::world::World;

/// How many cells each list keeps (C++ `TiberiumGrowth[50]`).
const LIST_MAX: usize = 50;
/// Cells looked at each tick. The last is looked at again the next tick.
const SCAN_PER_TICK: usize = 30;
/// Cells grown and spread from after each pass: two, as the fast-growth
/// option is on (C++ `Special.IsTFast`, set by `SpecialClass::Init` and
/// never cleared in a campaign).
const TRIES: usize = 2;
/// The bridge templates, where Tiberium never spreads (C++
/// `TEMPLATE_BRIDGE1` to `TEMPLATE_BRIDGE4`; the damaged ones aren't
/// excluded).
const BRIDGES: [u8; 4] = [165, 167, 169, 171];

/// Where the scan has got to, and the cells it has noted (C++ `MapClass`
/// `TiberiumScan`, `IsForwardScan`, `TiberiumGrowth`, `TiberiumSpread`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TiberiumScan {
    index: usize,
    is_forward: bool,
    growth: Vec<CellNumber>,
    spread: Vec<CellNumber>,
}

impl Default for TiberiumScan {
    fn default() -> Self {
        Self {
            index: 0,
            is_forward: true,
            growth: Vec::with_capacity(LIST_MAX),
            spread: Vec::with_capacity(LIST_MAX),
        }
    }
}

impl World {
    /// The map's turn: scan the next 30 cells (stopping on the 30th, so it is
    /// scanned again next time), and after a full pass (the next runs the
    /// other way) make up to two noted cells denser and seed Tiberium next to
    /// up to two others. Once a list is full, a new cell replaces a random
    /// one.
    ///
    /// port: MAP.CPP MapClass::Logic (campaign; growth and spreading are
    /// always on)
    pub(crate) fn map_logic(&mut self) {
        let mut subcount = SCAN_PER_TICK;
        let mut index = self.tiberium_scan.index;
        while index < MAP_CELL_TOTAL {
            let cell = if self.tiberium_scan.is_forward {
                index
            } else {
                MAP_CELL_TOTAL - 1 - index
            } as CellNumber;
            let c = &self.cells[usize::from(cell)];
            let tiberium = c.land == LandType::Tiberium;
            if tiberium && c.overlay_data < 11 {
                self.note(cell, true);
            }
            // As written, the spread check is (IsTSpread && dense) || spawn.
            let spawn = self.cell_terrain(cell).is_some_and(|t| t.class().is_spawn);
            if (tiberium && self.cells[usize::from(cell)].overlay_data > 6) || spawn {
                let tries = if spawn { 3 } else { 1 };
                for _ in 0..tries {
                    self.note(cell, false);
                }
            }
            subcount -= 1;
            if subcount == 0 {
                break;
            }
            index += 1;
        }
        self.tiberium_scan.index = index;

        if index >= MAP_CELL_TOTAL {
            self.tiberium_scan.index = 0;
            self.tiberium_scan.is_forward = !self.tiberium_scan.is_forward;
            for _ in 0..TRIES {
                if self.tiberium_scan.growth.is_empty() {
                    break;
                }
                let count = self.tiberium_scan.growth.len();
                let pick = self.rand.irandom(0, count as i32 - 1) as usize;
                let cell = self.tiberium_scan.growth[pick];
                let c = &mut self.cells[usize::from(cell)];
                if c.land == LandType::Tiberium && c.overlay_data < 12 - 1 {
                    c.overlay_data += 1;
                }
                self.tiberium_scan.growth.swap_remove(pick);
            }
            self.tiberium_scan.growth.clear();
            for _ in 0..TRIES {
                if self.tiberium_scan.spread.is_empty() {
                    break;
                }
                let count = self.tiberium_scan.spread.len();
                let pick = self.rand.irandom(0, count as i32 - 1) as usize;
                let cell = self.tiberium_scan.spread[pick];
                if self.bounds.contains(i32::from(cell)) {
                    self.spread_tiberium(cell);
                }
                self.tiberium_scan.spread.swap_remove(pick);
            }
            self.tiberium_scan.spread.clear();
        }
    }

    /// Notes a cell for growth or spreading; a full list has a random entry
    /// replaced.
    fn note(&mut self, cell: CellNumber, growth: bool) {
        let len = if growth {
            self.tiberium_scan.growth.len()
        } else {
            self.tiberium_scan.spread.len()
        };
        let list_full = len >= LIST_MAX;
        let pick = if list_full {
            Some(self.rand.irandom(0, len as i32 - 1) as usize)
        } else {
            None
        };
        let list = if growth {
            &mut self.tiberium_scan.growth
        } else {
            &mut self.tiberium_scan.spread
        };
        match pick {
            Some(pick) => list[pick] = cell,
            None => list.push(cell),
        }
    }

    /// Seeds Tiberium in the first empty, clear neighbour, starting from a
    /// random direction and going clockwise. The new Tiberium starts at the
    /// lowest density.
    fn spread_tiberium(&mut self, cell: CellNumber) {
        let offset = self.rand.irandom(0, 7) as usize;
        for index in 0..8 {
            let facing = Facing::ALL[(index + offset) & 7];
            let Some(next) = crate::map::adjacent_cell(cell, facing) else {
                continue;
            };
            let c = &self.cells[usize::from(next)];
            if self.cell_object(next).is_none()
                && c.land == LandType::Clear
                && c.overlay == OVERLAY_NONE
            {
                if BRIDGES.contains(&c.ttype) {
                    continue;
                }
                let kind = self
                    .rand
                    .irandom(i32::from(OVERLAY_TIBERIUM1), i32::from(OVERLAY_TIBERIUM12))
                    as i8;
                let class = OverlayType::get(kind).expect("Tiberium overlays exist");
                // A placed overlay never fails here: only concrete reports.
                let _ = crate::overlay::mark_down(&mut self.cells, class, next);
                self.cells[usize::from(next)].overlay_data = 1;
                break;
            }
        }
    }

    /// The tree or rock in a cell, if any.
    ///
    /// port: CELL.CPP CellClass::Cell_Terrain
    pub(crate) fn cell_terrain(&self, cell: CellNumber) -> Option<&crate::terrain::TerrainObject> {
        self.occupiers(cell).find_map(|o| match o {
            ObjectRef::Terrain(i) => Some(&self.terrains[i]),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;

    use crate::map::MAP_CELL_TOTAL;
    use crate::world::World;

    #[test]
    fn the_scan_rereads_its_last_cell_and_turns_round_after_a_pass() {
        let mut world = World::for_tests(Theater::Temperate);
        world.map_logic();
        assert_eq!(world.tiberium_scan.index, 29);
        let mut ticks = 1;
        while world.tiberium_scan.is_forward {
            world.map_logic();
            ticks += 1;
        }
        assert_eq!(world.tiberium_scan.index, 0);
        // As in the real game: a pass of 4096 cells takes 142 ticks.
        assert_eq!(ticks, MAP_CELL_TOTAL.div_ceil(29));
        assert_eq!(ticks, 142);
    }
}
