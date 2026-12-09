//! Buildings: placement from a scenario's `[STRUCTURES]` section, with their bibs
//! (the concrete aprons drawn as smudges).
//!
//! port: BUILDING.CPP BuildingClass, BDATA.CPP BuildingTypeClass (placement only)

use td_data::{BuildingType, OverlayType, SmudgeType};
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, xy_coord};
use crate::dir::Dir;
use crate::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use crate::house::House;
use crate::layer::{Layer, ObjectRef};
use crate::map::{Cell, CellNumber, MAP_CELL_TOTAL, MAP_CELL_W, MapBounds};
use crate::{overlay, smudge};

/// Offset from a building's top-left corner to its centre, by size.
///
/// port: BUILDING.CPP BuildingClass::CenterOffset
pub const CENTER_OFFSET: [Coordinate; 9] = [
    0x0080_0080,
    0x0080_00FF,
    0x00FF_0080,
    0x00FF_00FF,
    0x0180_00FF,
    0x00FF_0180,
    0x0180_0180,
    0x00FF_0200,
    0x0280_0280,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Building {
    pub btype: i8,
    pub house: House,
    /// The top-left corner of its top-left cell.
    pub coord: Coordinate,
    /// Only turrets and SAM sites draw it.
    pub facing: Dir,
    pub strength: i16,
}

impl Building {
    pub fn class(&self) -> &'static BuildingType {
        BuildingType::get(self.btype).expect("buildings are built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// port: BUILDING.CPP BuildingClass::Center_Coord
    pub fn center_coord(&self) -> Coordinate {
        coord_add(self.coord, CENTER_OFFSET[usize::from(self.class().size)])
    }

    /// Most buildings sort a third of their height below their centre. The repair
    /// bay sorts at its top-left so units on it draw over it; the helipad, barracks
    /// and refinery at their centre.
    ///
    /// port: BUILDING.CPP BuildingClass::Sort_Y
    pub fn sort_y(&self) -> Coordinate {
        let class = self.class();
        match class.name {
            "FIX" => self.coord,
            "HPAD" | "PYLE" | "PROC" => self.center_coord(),
            _ => coord_add(
                self.center_coord(),
                xy_coord(0, (u16::from(class.height) * 256) / 3),
            ),
        }
    }

    /// Strength as a fraction of full, out of 256. The original stores strength in
    /// a signed short and passes it as unsigned, so this does too.
    ///
    /// port: OBJECT.CPP ObjectClass::Health_Ratio
    pub fn health_ratio(&self) -> u32 {
        cardinal_to_fixed(
            u32::from(self.class().max_strength),
            i32::from(self.strength) as u32,
        )
    }
}

/// The bib a building gets and the cell it starts at: under the building's bottom
/// row, sized by the building's width (2 cells: BIB3, 3: BIB2, 4: BIB1).
///
/// Not ported: the "no bibs" multiplayer option.
///
/// port: BDATA.CPP BuildingTypeClass::Bib_And_Offset
pub fn bib_and_offset(class: &BuildingType, cell: i32) -> Option<(&'static SmudgeType, i32)> {
    if !class.is_bibbed {
        return None;
    }
    let name = match class.width {
        2 => "BIB3",
        3 => "BIB2",
        4 => "BIB1",
        _ => return None,
    };
    let bib = SmudgeType::from_name(name).expect("bib smudges exist");
    Some((
        bib,
        cell + (i32::from(class.height) - 1) * i32::from(MAP_CELL_W),
    ))
}

/// The cells a building needs free to be placed at `cell`: its bib's (if any),
/// then its own.
///
/// port: BDATA.CPP BuildingTypeClass::Occupy_List (placement = true)
pub fn placement_cells(class: &BuildingType, cell: i32) -> Vec<i32> {
    let mut out = Vec::new();
    if let Some((bib, at)) = bib_and_offset(class, 0) {
        for x in 0..i32::from(bib.width) {
            for y in 0..i32::from(bib.height) {
                out.push(cell + at + x + y * i32::from(MAP_CELL_W));
            }
        }
    }
    out.extend(class.occupy.iter().map(|&o| cell + i32::from(o)));
    out
}

/// Whether a building can go at `cell` while a scenario loads, when every cell
/// counts as clear: its footprint and bib must all be in the playable area.
///
/// port: BDATA.CPP BuildingTypeClass::Legal_Placement (Is_Generally_Clear is true)
pub fn legal_placement(class: &BuildingType, cell: i32, bounds: &MapBounds) -> bool {
    placement_cells(class, cell)
        .into_iter()
        .all(|c| bounds.contains(c))
}

/// Places the `[STRUCTURES]` section:
/// `key=HOUSE,TYPE,strength,cell,direction,trigger`. Strength is out of 256 and
/// capped there. Entries with an unknown house or type are skipped.
///
/// A building whose footprint or bib leaves the playable area isn't placed,
/// except the construction yard, which is always placed. Walls become wall
/// overlays. A bibbed building lays its bib down as a smudge first.
///
/// Not ported yet: the trigger, cell occupancy, the owning house's bookkeeping
/// (factories, power, the sidebar) and the bib's owner.
///
/// port: BUILDING.CPP BuildingClass::Read_INI, BuildingClass::Unlimbo,
/// BuildingClass::Mark (MARK_DOWN), BuildingClass::Can_Enter_Cell,
/// BuildingClass::Enter_Idle_Mode (placed buildings start idle, not building up)
pub fn read_ini(
    ini: &Profile,
    bounds: &MapBounds,
    cells: &mut [Cell; MAP_CELL_TOTAL],
    buildings: &mut Vec<Building>,
    layer: &mut Layer,
) {
    for key in ini.entries("STRUCTURES") {
        let value = ini.string("STRUCTURES", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let house = tokens.next().and_then(House::from_name);
        let class = tokens.next().and_then(BuildingType::from_name);
        let (Some(house), Some(class)) = (house, class) else {
            continue;
        };
        let strength = atoi(tokens.next().unwrap_or_default()).min(0x100);
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let facing = atoi(tokens.next().unwrap_or_default()) as Dir;

        // ObjectClass::Unlimbo with BuildingTypeClass::Coord_Fixup: snap to the
        // cell's corner.
        let coord = cell_coord(cell) & 0xFF00_FF00;
        let cell = coord_cell(coord);
        let origin = i32::from(cell);

        if class.is_wall {
            if legal_placement(class, origin, bounds)
                && let Some(wall) = OverlayType::from_name(class.name)
            {
                // Walls never fail to mark down; only concrete can.
                let _ = overlay::mark_down(cells, wall, cell);
            }
            continue;
        }
        if class.name != "FACT" && !legal_placement(class, origin, bounds) {
            continue;
        }
        if let Some((bib, at)) = bib_and_offset(class, origin) {
            let at = cell_coord(at as CellNumber);
            smudge::mark_down(cells, bounds, bib, at);
        }
        let building = Building {
            btype: class.id,
            house,
            coord,
            facing,
            strength: fixed_to_cardinal(u32::from(class.max_strength), strength as u32) as i16,
        };
        layer.sorted_add(building.sort_y(), ObjectRef::Building(buildings.len()));
        buildings.push(building);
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

    fn load(ini: &[u8]) -> (Box<[Cell; MAP_CELL_TOTAL]>, Vec<Building>) {
        let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
        let mut buildings = Vec::new();
        read_ini(
            &Profile::new(ini),
            &BOUNDS,
            &mut cells,
            &mut buildings,
            &mut Layer::new(),
        );
        (cells, buildings)
    }

    #[test]
    fn places_a_weapons_factory_with_its_bib() {
        let (cells, b) = load(b"[STRUCTURES]\r\n0=GoodGuy,WEAP,256,1000,0,None\r\n");
        assert_eq!(b.len(), 1);
        let weap = &b[0];
        assert_eq!(weap.class().name, "WEAP");
        assert_eq!(weap.cell(), 1000);
        assert_eq!(weap.coord, 0x0F00_2800);
        assert_eq!(
            i32::from(weap.strength),
            i32::from(weap.class().max_strength)
        );
        assert_eq!(weap.health_ratio(), 0x100);
        // 3 wide, so BIB2 (3x2) starting on its bottom row.
        let bib = SmudgeType::from_name("BIB2").unwrap();
        let top_left = 1000 + 2 * 64;
        for (x, y) in [(0, 0), (2, 0), (0, 1), (2, 1)] {
            let c = &cells[top_left + x + y * 64];
            assert_eq!(c.smudge, bib.id);
            assert_eq!(usize::from(c.smudge_data), x + y * 3);
        }
        assert_eq!(cells[top_left + 3].smudge, td_data::SMUDGE_NONE);
    }

    #[test]
    fn strength_is_capped_at_full() {
        let (_, b) = load(b"[STRUCTURES]\r\n0=GoodGuy,NUKE,999,1000,0,None\r\n");
        assert_eq!(
            i32::from(b[0].strength),
            i32::from(b[0].class().max_strength)
        );
        let (_, b) = load(b"[STRUCTURES]\r\n0=GoodGuy,NUKE,64,1000,0,None\r\n");
        assert_eq!(b[0].health_ratio(), 0x40);
    }

    #[test]
    fn buildings_leaving_the_playable_area_are_dropped_but_not_the_yard() {
        // Row 62 is the last playable one: a 2x2 power plant there sticks out.
        let at = 62 * 64 + 10;
        let ini =
            format!("[STRUCTURES]\r\n0=GoodGuy,NUKE,256,{at},0\r\n1=GoodGuy,FACT,256,{at},0\r\n");
        let (_, b) = load(ini.as_bytes());
        let names: Vec<_> = b.iter().map(|b| b.class().name).collect();
        assert_eq!(names, ["FACT"]);
    }

    #[test]
    fn sort_keys() {
        let (_, b) = load(
            b"[STRUCTURES]\r\n0=GoodGuy,NUKE,256,1000,0\r\n1=GoodGuy,PYLE,256,1100,0\r\n\
              2=GoodGuy,FIX,256,1200,0\r\n",
        );
        // NUKE is 2x2: centre (+255, +255), then a third of two cells down.
        assert_eq!(
            b[0].sort_y(),
            coord_add(coord_add(b[0].coord, 0x00FF_00FF), 0x00AA_0000)
        );
        assert_eq!(b[1].sort_y(), b[1].center_coord());
        assert_eq!(b[2].sort_y(), b[2].coord);
    }
}
