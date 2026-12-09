//! Terrain objects: the trees and rocks a scenario's `[TERRAIN]` section places.
//!
//! port: TERRAIN.CPP TerrainClass (placement only; burning, crumbling and the
//! blossom tree's spores arrive with the object system)

use td_data::{TerrainType, Theater};
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell};
use crate::layer::{Layer, ObjectRef};
use crate::map::{Cell, CellNumber, MAP_CELL_TOTAL};

/// A placed tree or rock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerrainObject {
    pub ttype: i8,
    /// The top-left corner of its first cell: terrain snaps to cell corners.
    pub coord: Coordinate,
}

impl TerrainObject {
    pub fn class(&self) -> &'static TerrainType {
        TerrainType::get(self.ttype).expect("terrain objects are built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// The coordinate the ground layer sorts by: the object's base, so trees lower
    /// on the screen draw over trees above them.
    ///
    /// port: TERRAIN.H TerrainClass::Sort_Y
    pub fn sort_y(&self) -> Coordinate {
        coord_add(self.coord, self.class().center_base)
    }
}

/// Places the `[TERRAIN]` section's objects: `cell=TYPE,trigger`. Types that don't
/// belong to this theater are dropped. Objects may overlap; scenario loading skips
/// the usual "can it go here" check.
///
/// Not ported yet: the trigger attachment (the second field).
///
/// port: TERRAIN.CPP TerrainClass::Read_INI, TerrainClass::TerrainClass,
/// TerrainClass::Unlimbo, TerrainClass::Mark, MAP.CPP MapClass::Place_Down
pub fn read_ini(
    ini: &Profile,
    theater: Theater,
    cells: &mut [Cell; MAP_CELL_TOTAL],
    terrains: &mut Vec<TerrainObject>,
    layer: &mut Layer,
) {
    for key in ini.entries("TERRAIN") {
        let cell = atoi(&key) as CellNumber;
        let value = ini.string("TERRAIN", &key, 127).unwrap_or_default();
        let Some(class) = strtok(&value, ",").next().and_then(TerrainType::from_name) else {
            continue;
        };
        if !class.theaters.contains(theater) {
            continue;
        }
        // TerrainTypeClass::Coord_Fixup: snap to the cell's top-left corner.
        let object = TerrainObject {
            ttype: class.id,
            coord: cell_coord(cell) & 0xFF00_FF00,
        };
        let origin = i32::from(object.cell());
        for &offset in class.occupy {
            let n = origin + i32::from(offset);
            if (0..MAP_CELL_TOTAL as i32).contains(&n) {
                let c = &mut cells[n as usize];
                c.has_terrain = true;
                c.recalc_attributes();
            }
        }
        layer.sorted_add(object.sort_y(), ObjectRef::Terrain(terrains.len()));
        terrains.push(object);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells and the trees in layer order.
    fn load(ini: &[u8], theater: Theater) -> (Box<[Cell; MAP_CELL_TOTAL]>, Vec<TerrainObject>) {
        let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
        let mut terrains = Vec::new();
        let mut layer = Layer::new();
        read_ini(
            &Profile::new(ini),
            theater,
            &mut cells,
            &mut terrains,
            &mut layer,
        );
        let sorted = layer
            .iter()
            .map(|e| match e.object {
                ObjectRef::Terrain(i) => terrains[i],
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        (cells, sorted)
    }

    #[test]
    fn places_trees_at_cell_corners_and_marks_their_cells() {
        let (cells, layer) = load(b"[TERRAIN]\r\n2340=T01,None\r\n", Theater::Temperate);
        assert_eq!(layer.len(), 1);
        let tree = layer[0];
        assert_eq!(tree.class().name, "T01");
        assert_eq!(tree.cell(), 2340);
        assert_eq!(tree.coord, 0x2400_2400);
        for &offset in tree.class().occupy {
            assert!(cells[(2340 + i32::from(offset)) as usize].has_terrain);
        }
    }

    #[test]
    fn drops_other_theaters_and_unknown_names() {
        // T01 isn't a desert tree.
        assert!(
            !TerrainType::from_name("T01")
                .unwrap()
                .theaters
                .contains(Theater::Desert)
        );
        let (_, layer) = load(b"[TERRAIN]\r\n100=T01\r\n101=NOPE\r\n", Theater::Desert);
        assert!(layer.is_empty());
    }

    #[test]
    fn layer_sorts_by_base_and_keeps_ties_in_order() {
        let (_, layer) = load(
            b"[TERRAIN]\r\n2000=T01\r\n1000=T01\r\n1001=T01\r\n",
            Theater::Temperate,
        );
        let cells: Vec<_> = layer.iter().map(|t| t.cell()).collect();
        assert_eq!(cells, [1000, 1001, 2000]);
    }
}
