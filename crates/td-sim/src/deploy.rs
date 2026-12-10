//! The MCV unfolding into a construction yard.

use td_data::BuildingType;

use crate::coord::coord_cell;
use crate::dir::Dir;
use crate::fixed::fixed_to_cardinal;
use crate::foot::adjacent_cell_coord;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::path::END;
use crate::world::World;

/// South-west, which an MCV faces to unfold.
const DIR_SW: Dir = 160;
/// The cell to the north-west, where the construction yard's corner goes.
const FACING_NW: i8 = 7;

impl World {
    /// The construction yard an MCV would unfold into.
    fn construction_yard() -> &'static BuildingType {
        BuildingType::from_name("FACT").expect("the construction yard is a building type")
    }

    /// Whether the construction yard would fit with its corner north-west of
    /// the MCV, the MCV itself lifted out of the way.
    ///
    /// port: UNIT.CPP UnitClass::Try_To_Deploy, UnitClass::What_Action (the
    /// placement check)
    pub(crate) fn can_deploy(&mut self, id: usize) -> bool {
        let object = ObjectRef::Unit(id);
        self.foot_mark(object, false);
        let corner = coord_cell(adjacent_cell_coord(self.units[id].coord, FACING_NW));
        let fits = self.legal_placement(Self::construction_yard(), corner as CellNumber);
        self.foot_mark(object, true);
        fits
    }

    /// An MCV standing still tries to unfold: it turns to face south-west
    /// first, coming back here once it has turned. Unfolding, it gives way
    /// to a construction yard of its house with the same share of its
    /// strength, and true. False if the yard wouldn't fit (the player is
    /// told so), or it is moving.
    ///
    /// port: UNIT.CPP UnitClass::Try_To_Deploy
    pub(crate) fn try_to_deploy(&mut self, id: usize) -> bool {
        let unit = &self.units[id];
        if self.target_legal(unit.nav_com) || unit.drive.is_rotating {
            return false;
        }
        debug_assert_eq!(unit.class().name, "MCV", "only the MCV deploys");
        if !self.can_deploy(id) {
            if self.units[id].house == self.scenario.player {
                self.speak("DEPLOY");
            }
            self.units[id].foot.is_deploying = false;
            return false;
        }
        if self.units[id].facing.current != DIR_SW {
            self.do_turn(id, DIR_SW);
            self.units[id].foot.is_deploying = true;
            return true;
        }
        let object = ObjectRef::Unit(id);
        self.foot_mark(object, false);
        let house = self.units[id].house;
        let class = Self::construction_yard();
        if let Some(yard) = self.create_building(class, house) {
            let at = adjacent_cell_coord(self.units[id].coord, FACING_NW);
            if self.building_unlimbo(yard, at, 0) {
                let yard_ref = ObjectRef::Building(yard);
                self.revealed(yard_ref, house);
                let ratio = self.units[id].health_ratio();
                self.buildings[yard].strength =
                    fixed_to_cardinal(u32::from(class.max_strength), ratio) as i16;
                self.stun(object);
                self.delete_unit(id);
                return true;
            }
            self.buildings.free(yard);
        }
        self.foot_mark(object, true);
        self.units[id].foot.is_deploying = false;
        false
    }

    /// The MCV told to unload: once it has stopped, it tries to unfold, and
    /// guards if it can't.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Unload (the MCV)
    pub(crate) fn mcv_mission_unload(&mut self, id: usize) -> i32 {
        let unit = &mut self.units[id];
        match unit.missions.status {
            0 => {
                unit.foot.path[0] = END;
                unit.missions.status = 1;
            }
            1 if !unit.foot.is_driving => {
                self.try_to_deploy(id);
                // Unfolded: it is gone.
                if self.units.get(id).is_none() {
                    return 1;
                }
                if self.units[id].foot.is_deploying {
                    self.units[id].missions.status = 2;
                } else {
                    self.assign_mission(ObjectRef::Unit(id), Mission::Guard);
                }
            }
            // Turning, to unfold when it has turned (see Per_Cell_Process).
            _ => {}
        }
        1
    }
}
