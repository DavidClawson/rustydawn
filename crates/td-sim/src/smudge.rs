//! Smudges: craters, scorch marks and building bibs, painted onto cells. Like
//! overlays, a smudge isn't an object once placed; it becomes the cell's `smudge`
//! and `smudge_data`.
//!
//! port: SMUDGE.CPP SmudgeClass

use td_data::{SMUDGE_NONE, SmudgeType};
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_cell, spot_index};
use crate::house::House;
use crate::map::{Cell, MAP_CELL_TOTAL, MAP_CELL_W, MapBounds};
use crate::world::World;

pub const SMUDGE_CRATER1: i8 = 0;

/// Places the `[SMUDGE]` section: `n=TYPE,cell,data`. The key is only a counter.
///
/// port: SMUDGE.CPP SmudgeClass::Read_INI
pub fn read_ini(ini: &Profile, bounds: &MapBounds, cells: &mut [Cell; MAP_CELL_TOTAL]) {
    for key in ini.entries("SMUDGE") {
        let value = ini.string("SMUDGE", &key, 127).unwrap_or_default();
        let mut fields = strtok(&value, ",");
        let Some(class) = fields.next().and_then(SmudgeType::from_name) else {
            continue;
        };
        let Some(cell) = fields.next().map(atoi) else {
            continue;
        };
        let data = fields.next().map_or(0, atoi);
        mark_down(cells, bounds, class, cell_coord(cell as u16), None, true);
        // The stored frame only applies if the cell ended up with exactly this type.
        // Craters placed this way always become CR1 (see mark_down), so a crater
        // listed as CR2-CR6 never gets its frame.
        if let Some(c) = usize::try_from(cell).ok().and_then(|i| cells.get_mut(i))
            && c.smudge == class.id
            && data != 0
        {
            c.smudge_data = data as u8;
        }
    }
}

/// Paints a smudge over its footprint, skipping cells outside the playable area.
/// Bibs always overwrite. A crater on a crater deepens it (up to frame 4);
/// otherwise a smudge only goes on a cell without one. A crater's type comes from
/// where in the cell it landed, and a scenario places it at the centre, which is
/// always CR1.
///
/// A bib belongs to `owner`'s building. Other smudges only go on free ground
/// (`Is_Generally_Clear`), which everything is while a scenario loads
/// (`scenario_init`).
///
/// port: SMUDGE.CPP SmudgeClass::Mark (MARK_DOWN)
pub fn mark_down(
    cells: &mut [Cell; MAP_CELL_TOTAL],
    bounds: &MapBounds,
    class: &'static SmudgeType,
    coord: Coordinate,
    owner: Option<House>,
    scenario_init: bool,
) {
    let origin = i32::from(coord_cell(coord));
    for w in 0..class.width {
        for h in 0..class.height {
            let n = origin + i32::from(w) + i32::from(h) * i32::from(MAP_CELL_W);
            if !bounds.contains(n) {
                continue;
            }
            let c = &mut cells[n as usize];
            if class.is_bib {
                c.smudge = class.id;
                c.smudge_data = w + h * class.width;
                c.owner = owner;
                continue;
            }
            if !c.is_generally_clear(scenario_init) {
                continue;
            }
            if class.is_crater && SmudgeType::get(c.smudge).is_some_and(|s| s.is_crater) {
                c.smudge_data = (c.smudge_data + 1).min(4);
            }
            if c.smudge == SMUDGE_NONE {
                c.smudge = if class.is_crater {
                    SMUDGE_CRATER1 + spot_index(coord) as i8
                } else {
                    class.id
                };
                c.smudge_data = 0;
            }
        }
    }
}

impl World {
    /// Puts a crater or scorch mark down at `coord`, on free ground only.
    /// The smudge heap holds 500, but a smudge leaves it as soon as it is
    /// painted on, so it is never full.
    ///
    /// port: SMUDGE.CPP SmudgeClass::SmudgeClass, SmudgeClass::Mark
    pub(crate) fn create_smudge(&mut self, stype: i8, coord: Coordinate) {
        let Some(class) = SmudgeType::get(stype) else {
            return;
        };
        let bounds = self.bounds;
        mark_down(&mut self.cells, &bounds, class, coord, None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: MapBounds = MapBounds {
        x: 1,
        y: 1,
        width: 62,
        height: 62,
    };

    fn load(ini: &[u8]) -> Box<[Cell; MAP_CELL_TOTAL]> {
        let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
        read_ini(&Profile::new(ini), &BOUNDS, &mut cells);
        cells
    }

    fn name(c: &Cell) -> &'static str {
        SmudgeType::get(c.smudge).map_or("", |s| s.name)
    }

    #[test]
    fn scorch_marks_keep_type_and_frame() {
        let cells = load(b"[SMUDGE]\r\n0=SC3,1000,2\r\n");
        assert_eq!(name(&cells[1000]), "SC3");
        assert_eq!(cells[1000].smudge_data, 2);
    }

    #[test]
    fn craters_become_cr1_and_deepen() {
        let cells =
            load(b"[SMUDGE]\r\n0=CR4,1000,3\r\n1=CR1,1001,3\r\n2=CR1,1002\r\n3=CR1,1002\r\n");
        assert_eq!(name(&cells[1000]), "CR1");
        assert_eq!(cells[1000].smudge_data, 0); // CR4's frame is dropped
        assert_eq!(cells[1001].smudge_data, 3);
        assert_eq!(cells[1002].smudge_data, 1); // second crater deepened the first
    }

    #[test]
    fn outside_the_playable_area_is_skipped() {
        let cells = load(b"[SMUDGE]\r\n0=SC1,0\r\n1=BIB1,4050\r\n");
        assert_eq!(cells[0].smudge, SMUDGE_NONE);
        assert_eq!(cells[4050].smudge, SMUDGE_NONE);
    }

    #[test]
    fn bibs_number_their_cells() {
        let cells = load(b"[SMUDGE]\r\n0=BIB3,1000\r\n");
        let bib = SmudgeType::from_name("BIB3").unwrap();
        for h in 0..bib.height {
            for w in 0..bib.width {
                let c = &cells[1000 + usize::from(w) + usize::from(h) * 64];
                assert_eq!((name(c), c.smudge_data), ("BIB3", w + h * bib.width));
            }
        }
    }
}
