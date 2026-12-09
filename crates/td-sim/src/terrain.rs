//! Terrain objects: the trees and rocks a scenario's `[TERRAIN]` section places.
//!
//! port: TERRAIN.CPP TerrainClass (placement only; burning, crumbling and the
//! blossom tree's spores arrive with the object system)

use td_data::TerrainType;
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell};
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::world::World;

/// A placed tree or rock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerrainObject {
    pub ttype: i8,
    /// The top-left corner of its first cell: terrain snaps to cell corners.
    pub coord: Coordinate,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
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
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("TERRAIN") {
        let cell = atoi(&key) as CellNumber;
        let value = ini.string("TERRAIN", &key, 127).unwrap_or_default();
        let Some(class) = strtok(&value, ",").next().and_then(TerrainType::from_name) else {
            continue;
        };
        if !class.theaters.contains(world.theater) {
            continue;
        }
        // TerrainTypeClass::Coord_Fixup: snap to the cell's top-left corner.
        let object = TerrainObject {
            next: None,
            ttype: class.id,
            coord: cell_coord(cell) & 0xFF00_FF00,
        };
        // `new TerrainClass` takes a heap slot, then its constructor unlimbos it.
        let sort_y = object.sort_y();
        if let Ok(id) = world.terrains.alloc(object) {
            world.place_down(ObjectRef::Terrain(id));
            world.layer.sorted_add(sort_y, ObjectRef::Terrain(id));
            world.logic.push(ObjectRef::Terrain(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_data::Theater;

    use crate::map::{Cell, MAP_CELL_TOTAL};

    /// The cells and the trees in layer order.
    fn load(ini: &[u8], theater: Theater) -> (Box<[Cell; MAP_CELL_TOTAL]>, Vec<TerrainObject>) {
        let mut world = World::for_tests(theater);
        read_ini(&Profile::new(ini), &mut world);
        let sorted = world.terrains_in_layer_order().copied().collect();
        (world.cells, sorted)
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
