//! Terrain objects: the trees and rocks a scenario's `[TERRAIN]` section places,
//! which can be damaged, set alight, and crumble away.
//!
//! port: TERRAIN.CPP TerrainClass

use td_data::TerrainType;
use td_formats::{Profile, atoi, strtok};

use crate::anim::{ANIM_BURN_BIG, ANIM_BURN_MED, ANIM_SMOKE_M};
use crate::combat::{DamageResult, WARHEAD_FIRE, WARHEAD_SA};
use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell};
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::stage::Stage;
use crate::world::World;

/// A placed tree or rock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerrainObject {
    pub ttype: i8,
    /// The top-left corner of its first cell: terrain snaps to cell corners.
    pub coord: Coordinate,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    pub strength: i16,
    /// The crumbling frame (C++ `StageClass`).
    pub stage: Stage,
    /// Burning: fire animations are stuck to it (C++ `IsOnFire`).
    pub is_on_fire: bool,
    /// Destroyed and falling apart (C++ `IsCrumbling`).
    pub is_crumbling: bool,
    /// A blossom tree that has started to grow its pod (C++ `IsBlossoming`).
    pub is_blossoming: bool,
    /// Its pod grown (C++ `IsBarnacled`).
    pub is_barnacled: bool,
    /// Puffing spores (C++ `IsSporing`).
    pub is_sporing: bool,
    /// The scenario trigger attached to it (C++ `ObjectClass::Trigger`).
    pub trigger: Option<usize>,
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

    /// The frame drawn: crumbling ones count up from the second frame, a
    /// nearly dead one shows its damaged frame.
    ///
    /// port: TERRAIN.CPP TerrainClass::Draw_It
    pub fn shape(&self) -> u16 {
        if self.is_crumbling || self.class().is_transformable {
            self.stage.stage + u16::from(self.is_crumbling)
        } else {
            u16::from(self.strength < 2)
        }
    }
}

impl World {
    /// Damage to a tree or rock: fire sets a flammable one alight, and it
    /// can't be hurt by anything else while it burns, nor by rifles at all.
    /// Destroyed, it crumbles, or if burning, waits for the fire to go out.
    ///
    /// port: TERRAIN.CPP TerrainClass::Take_Damage
    pub(crate) fn terrain_take_damage(
        &mut self,
        id: usize,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let object = ObjectRef::Terrain(id);
        let t = &self.terrains[id];
        if (t.is_on_fire && warhead != WARHEAD_FIRE) || warhead == WARHEAD_SA || t.class().is_immune
        {
            return DamageResult::None;
        }
        let res = self.object_take_damage(object, damage, distance, warhead, source);
        if *damage != 0 && warhead == WARHEAD_FIRE {
            self.terrain_catch_fire(id);
        }
        if res == DamageResult::Destroyed {
            self.detach_all(object, true);
            if self.terrains[id].is_on_fire {
                self.shorten_attached_anims(object);
            } else {
                self.terrain_start_to_crumble(id);
            }
        }
        res
    }

    /// A flammable tree catches fire: a big fire and, a moment later, a
    /// medium one burn on it.
    ///
    /// port: TERRAIN.CPP TerrainClass::Catch_Fire
    fn terrain_catch_fire(&mut self, id: usize) {
        let t = &self.terrains[id];
        if t.is_crumbling || t.is_on_fire || !t.class().is_flammable {
            return;
        }
        let object = ObjectRef::Terrain(id);
        let sort_y = t.sort_y();
        if let Some(a) = self.create_anim(ANIM_BURN_BIG, coord_add(sort_y, 0xFFB0_0000), 0, 1) {
            self.anim_attach_to(a, object);
        }
        if let Some(a) = self.create_anim(ANIM_BURN_MED, coord_add(sort_y, 0xFF20_0000), 15, 1) {
            self.anim_attach_to(a, object);
        }
        self.terrains[id].is_on_fire = true;
    }

    /// The last fire on the tree has burned out: a destroyed one crumbles
    /// now, in a puff of smoke.
    ///
    /// port: TERRAIN.CPP TerrainClass::Fire_Out
    pub(crate) fn terrain_fire_out(&mut self, id: usize) {
        let t = &mut self.terrains[id];
        if !t.is_on_fire {
            return;
        }
        t.is_on_fire = false;
        if !t.is_crumbling && t.strength == 0 {
            self.detach_all(ObjectRef::Terrain(id), true);
            self.terrain_start_to_crumble(id);
            let t = &self.terrains[id];
            let at = coord_add(t.coord, t.class().center_base);
            self.create_anim(ANIM_SMOKE_M, at, 0, 1);
        }
    }

    /// port: TERRAIN.CPP TerrainClass::Start_To_Crumble
    fn terrain_start_to_crumble(&mut self, id: usize) {
        let t = &mut self.terrains[id];
        if !t.is_crumbling {
            t.is_crumbling = true;
            t.stage.set_rate(2);
            t.stage.stage = 0;
        }
    }

    /// A tree's turn: a crumbling one falls apart frame by frame and goes at
    /// its last.
    ///
    /// A blossom tree, each turn, has a 1 in 5,000 chance to start growing
    /// its pod. Once grown, each turn it has a 1 in 256 chance to start
    /// puffing spores, which hurt what is around it; after each puff it
    /// may stop again.
    ///
    /// port: TERRAIN.CPP TerrainClass::AI
    pub(crate) fn terrain_ai(&mut self, id: usize) {
        const BARNACLE_STAGE: u16 = 22;
        const FIRST_SPORE_STAGE: u16 = 30;
        let frames = i32::from(self.terrain_frames[self.terrains[id].ttype as usize]);
        let t = &mut self.terrains[id];
        if t.stage.graphic_logic() && t.is_crumbling && i32::from(t.stage.stage) == frames - 1 {
            self.delete_terrain(id);
            return;
        }
        if !self.terrains[id].class().is_transformable {
            return;
        }
        let t = &self.terrains[id];
        if t.is_blossoming {
            if !t.is_barnacled {
                if t.stage.stage == BARNACLE_STAGE {
                    let t = &mut self.terrains[id];
                    t.is_barnacled = true;
                    t.stage.set_rate(0);
                }
            } else if t.is_sporing {
                if i32::from(t.stage.stage) >= frames - 1 {
                    let at = t.sort_y();
                    self.explosion_damage(at, 5, None, crate::combat::WARHEAD_SPORE);
                    if self.terrains.get(id).is_none() {
                        return;
                    }
                    self.terrains[id].stage.stage = FIRST_SPORE_STAGE;
                    if self.ww_random.random() & 1 != 0 {
                        let t = &mut self.terrains[id];
                        t.is_sporing = false;
                        t.stage.set_rate(0);
                    }
                }
            } else if self.ww_random.random() == 255 {
                let rate = self.normalize_delay(1) as u8;
                let t = &mut self.terrains[id];
                t.is_sporing = true;
                t.stage.set_rate(rate);
            }
        } else if self.rand.irandom(1, 5000) == 1 {
            let rate = self.normalize_delay(1) as u8;
            let t = &mut self.terrains[id];
            t.is_blossoming = true;
            t.stage.stage = 1;
            t.stage.set_rate(rate);
        }
    }

    /// Takes a tree off the map and out of the logic, and frees its slot.
    ///
    /// port: TERRAIN.CPP TerrainClass::~TerrainClass, TerrainClass::Limbo
    fn delete_terrain(&mut self, id: usize) {
        let object = ObjectRef::Terrain(id);
        self.detach_all(object, true);
        self.pick_up(object);
        self.layer.remove(object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
        self.terrains.free(id);
    }
}

/// Places the `[TERRAIN]` section's objects: `cell=TYPE,trigger`. Types that don't
/// belong to this theater are dropped. Objects may overlap; scenario loading skips
/// the usual "can it go here" check.
///
/// port: TERRAIN.CPP TerrainClass::Read_INI, TerrainClass::TerrainClass,
/// TerrainClass::Unlimbo, TerrainClass::Mark, MAP.CPP MapClass::Place_Down
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("TERRAIN") {
        let cell = atoi(&key) as CellNumber;
        let value = ini.string("TERRAIN", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let Some(class) = tokens.next().and_then(TerrainType::from_name) else {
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
            strength: class.strength as i16,
            stage: Stage::default(),
            is_on_fire: false,
            is_crumbling: false,
            is_blossoming: false,
            is_barnacled: false,
            is_sporing: false,
            trigger: None,
        };
        // `new TerrainClass` takes a heap slot, then its constructor unlimbos it.
        if let Ok(id) = world.terrains.alloc(object) {
            world.terrains[id].trigger = world.attach_trigger(tokens.next().unwrap_or_default());
            world.place_down(ObjectRef::Terrain(id));
            world.layer_add(ObjectRef::Terrain(id));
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

    #[test]
    fn trees_show_damage_then_crumble_frame_by_frame() {
        let (_, layer) = load(b"[TERRAIN]\r\n1000=T01\r\n", Theater::Temperate);
        let mut tree = layer[0];
        assert_eq!(tree.shape(), 0);
        tree.strength = 1;
        assert_eq!(tree.shape(), 1);
        // Crumbling counts from the frame after the damaged one.
        tree.is_crumbling = true;
        tree.stage.stage = 3;
        assert_eq!(tree.shape(), 4);
    }
}
