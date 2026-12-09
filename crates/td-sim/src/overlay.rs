//! Overlays: walls, Tiberium, crates and the other single-cell objects a scenario's
//! `[OVERLAY]` section places. An overlay isn't an object once placed; it becomes the
//! cell's `overlay` and `overlay_data`.
//!
//! port: OVERLAY.CPP OverlayClass

use td_data::{LandType, OVERLAY_NONE, OverlayType};
use td_formats::{Profile, atoi, strtok};

use crate::map::{Cell, CellNumber, MAP_CELL_TOTAL, MAP_CELL_W, tiberium_adjust, wall_update};

pub const OVERLAY_CONCRETE: i8 = 0;
pub const OVERLAY_ROAD: i8 = 18;
pub const OVERLAY_SQUISH: i8 = 19;
pub const OVERLAY_FLAG_SPOT: i8 = 27;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OverlayError {
    /// Concrete reshapes its neighbours (CellClass::Concrete_Calc), which isn't ported
    /// because no shipped scenario places it.
    #[error("cell {0} places concrete, which isn't supported yet")]
    Concrete(CellNumber),
}

/// Places the `[OVERLAY]` section: `cell=TYPE`. Nothing goes on the map's top row or
/// below cell 4032. In multiplayer, crates listed in the scenario are skipped.
///
/// port: OVERLAY.CPP OverlayClass::Read_INI
pub fn read_ini(
    ini: &Profile,
    cells: &mut [Cell; MAP_CELL_TOTAL],
    multiplayer: bool,
) -> Result<(), OverlayError> {
    let total = MAP_CELL_TOTAL as i32;
    let w = i32::from(MAP_CELL_W);
    for key in ini.entries("OVERLAY") {
        let cell = atoi(&key);
        let value = ini.string("OVERLAY", &key, 127).unwrap_or_default();
        let Some(class) = strtok(&value, ",\n\r")
            .next()
            .and_then(OverlayType::from_name)
        else {
            continue;
        };
        if multiplayer && class.is_crate {
            continue;
        }
        // The original's check lets cell 4032, the first of the bottom row, through.
        if cell >= w && cell <= total - w {
            mark_down(cells, class, cell as CellNumber)?;
        }
    }
    Ok(())
}

/// Puts an overlay into a cell, following the rules for its kind:
/// - road needs clear ground and goes down in two steps (foundation, then surface);
/// - walls go anywhere but a flag spot, then reconnect with their neighbours;
/// - everything else needs an empty, buildable cell with no tree or rock, and
///   Tiberium then takes a density from its neighbours.
///
/// While a scenario loads, `Is_Generally_Clear` is always true, so those checks
/// are left out.
///
/// port: OVERLAY.CPP OverlayClass::Mark (MARK_DOWN, during scenario load)
pub fn mark_down(
    cells: &mut [Cell; MAP_CELL_TOTAL],
    class: &'static OverlayType,
    cell: CellNumber,
) -> Result<(), OverlayError> {
    let i = usize::from(cell);
    let c = &mut cells[i];
    if class.id == OVERLAY_ROAD {
        if (c.overlay == OVERLAY_ROAD && c.overlay_data == 0) || c.overlay == OVERLAY_NONE {
            c.overlay_data = u8::from(c.overlay == OVERLAY_ROAD);
            c.overlay = class.id;
        }
    } else if class.is_wall {
        if c.overlay == OVERLAY_FLAG_SPOT {
            return Ok(());
        }
        c.overlay = class.id;
        c.overlay_data = 0;
        // A wall just placed is whole, so none falls.
        let _ = wall_update(cells, cell);
    } else if (c.overlay == OVERLAY_NONE || c.overlay == OVERLAY_SQUISH)
        && !c.has_terrain
        && c.land.is_buildable()
    {
        // Squish marks only show with the "gross" option, which is off by default.
        if class.id != OVERLAY_SQUISH {
            c.overlay = class.id;
            c.overlay_data = 0;
        }
        if class.land == LandType::Tiberium {
            c.overlay_data = 1;
            tiberium_adjust(cells, cell, None);
        } else if class.id == OVERLAY_CONCRETE {
            return Err(OverlayError::Concrete(cell));
        }
    }
    cells[i].recalc_attributes();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(ini: &[u8]) -> Box<[Cell; MAP_CELL_TOTAL]> {
        let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
        read_ini(&Profile::new(ini), &mut cells, false).unwrap();
        cells
    }

    fn name(c: &Cell) -> &'static str {
        c.overlay_type().map_or("", |o| o.name)
    }

    #[test]
    fn walls_connect_to_their_own_kind() {
        // A row of three brick walls, then a sandbag below the middle one.
        let cells = load(b"[OVERLAY]\r\n1000=BRIK\r\n1001=BRIK\r\n1002=BRIK\r\n1065=SBAG\r\n");
        assert_eq!(name(&cells[1001]), "BRIK");
        assert_eq!(cells[1000].overlay_data, 2); // east
        assert_eq!(cells[1001].overlay_data, 2 | 8); // east and west
        assert_eq!(cells[1002].overlay_data, 8); // west
        assert_eq!(cells[1065].overlay_data, 0); // sandbags ignore brick
        assert_eq!(cells[1001].land, LandType::Wall);
    }

    #[test]
    fn tiberium_density_counts_neighbours_placed_so_far() {
        let cells = load(b"[OVERLAY]\r\n1000=TI1\r\n1001=TI3\r\n1064=TI2\r\n");
        // When 1000 went down it had no neighbours yet.
        assert_eq!(cells[1000].overlay_data, 0);
        assert_eq!(cells[1001].overlay_data, 1);
        assert_eq!(cells[1064].overlay_data, 3);
        assert_eq!(cells[1064].land, LandType::Tiberium);
    }

    #[test]
    fn edges_trees_and_occupied_cells_refuse_overlay() {
        let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
        cells[500].has_terrain = true;
        cells[600].land = LandType::Water;
        let ini = b"[OVERLAY]\r\n10=TI1\r\n4032=TI1\r\n4033=TI1\r\n500=TI1\r\n600=WCRATE\r\n";
        read_ini(&Profile::new(ini), &mut cells, false).unwrap();
        assert_eq!(cells[10].overlay, OVERLAY_NONE);
        assert_eq!(name(&cells[4032]), "TI1");
        assert_eq!(cells[4033].overlay, OVERLAY_NONE);
        assert_eq!(cells[500].overlay, OVERLAY_NONE);
        assert_eq!(cells[600].overlay, OVERLAY_NONE);
    }

    #[test]
    fn multiplayer_skips_crates() {
        let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
        read_ini(
            &Profile::new(b"[OVERLAY]\r\n700=WCRATE\r\n"),
            &mut cells,
            true,
        )
        .unwrap();
        assert_eq!(cells[700].overlay, OVERLAY_NONE);
        assert_eq!(name(&load(b"[OVERLAY]\r\n700=WCRATE\r\n")[700]), "WCRATE");
    }
}
