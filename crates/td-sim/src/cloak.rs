//! The stealth tank's cloaking device. A cloakable vehicle that hasn't fired
//! for a moment fades out over 38 ticks; once hidden, enemies can't target it
//! or see it in their way. It fades back in to fire, after crushing someone,
//! and for a moment when hit or next to an enemy that can detect it.
//!
//! port: TECHNO.CPP TechnoClass (cloaking)

use crate::coord::coord_cell;
use crate::fixed::cardinal_to_fixed;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, Facing, adjacent_cell};
use crate::unit::Unit;
use crate::world::World;

/// Where an object is in cloaking.
///
/// port: DEFINES.H CloakType
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Cloak {
    Uncloaked,
    Cloaking,
    Cloaked,
    Uncloaking,
}

/// How an object looks, from plain to invisible.
///
/// port: DEFINES.H VisualType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visual {
    Normal,
    Indistinct,
    Darken,
    Shadowy,
    Ripple,
    Hidden,
}

/// The steps of cloaking or uncloaking, one a tick.
const MAX_UNCLOAK_STAGE: u16 = 38;
/// Ticks between uncloaking and the first chance to cloak again (a second).
const UNCLOAK_VIS_TIME: u8 = 15;

impl Unit {
    /// How the vehicle looks, to anyone (C++ `raw`: its owner would see it
    /// shadowy rather than hidden, which only changes how it's drawn).
    ///
    /// port: TECHNO.CPP TechnoClass::Visual_Character
    pub fn visual_character(&self) -> Visual {
        match self.cloak {
            Cloak::Uncloaked => return Visual::Normal,
            Cloak::Cloaked => return Visual::Hidden,
            Cloak::Cloaking | Cloak::Uncloaking => {}
        }
        let mut stage = i32::from(self.cloaking_device.stage);
        if self.cloak == Cloak::Uncloaking {
            stage = i32::from(MAX_UNCLOAK_STAGE) - stage;
        }
        if stage <= 0 {
            return Visual::Normal;
        }
        match cardinal_to_fixed(u32::from(MAX_UNCLOAK_STAGE), stage as u32) {
            ..0x40 => Visual::Indistinct,
            0x40..0x80 => Visual::Darken,
            0x80..0xC0 => Visual::Shadowy,
            0xC0..0xFF => Visual::Ripple,
            _ => Visual::Hidden,
        }
    }

    /// Strength as a fraction of full, 256 being full.
    pub(crate) fn health_ratio(&self) -> u32 {
        cardinal_to_fixed(u32::from(self.class().strength), self.strength as u32)
    }
}

impl World {
    /// The cloaking device's tick. Uncloaked, it cloaks once its wait is
    /// over and it isn't reloading (badly damaged, only now and then).
    /// Cloaking, it fully cloaks at the last step (badly damaged, it may
    /// give up halfway); then everyone lets go of it, and the computer's
    /// drives off somewhere so it's harder to find. Uncloaking, it settles
    /// visible at the last step and waits a second.
    ///
    /// Not ported: a vehicle carrying a flag (multiplayer) never fully
    /// cloaks.
    ///
    /// port: TECHNO.CPP TechnoClass::AI (cloaking)
    pub(crate) fn cloak_ai(&mut self, id: usize) {
        let unit = &mut self.units[id];
        if !unit.is_cloakable {
            return;
        }
        if unit.cloak == Cloak::Uncloaked {
            unit.cloaking_device.graphic_logic();
            if unit.arms.arm == 0
                && unit.cloaking_device.stage != 0
                && (unit.health_ratio() > 0x40 || self.rand.irandom(0, 25) == 1)
            {
                self.do_cloak(id);
            }
            return;
        }
        unit.cloaking_device.graphic_logic();
        match unit.cloak {
            Cloak::Uncloaking => {
                if unit.visual_character() == Visual::Normal {
                    unit.cloaking_device.set_rate(UNCLOAK_VIS_TIME);
                    unit.cloaking_device.stage = 0;
                    unit.cloak = Cloak::Uncloaked;
                }
            }
            Cloak::Cloaking => match unit.visual_character() {
                Visual::Darken => {
                    if unit.health_ratio() < 0x40 && self.rand.irandom(1, 3) == 1 {
                        self.units[id].cloak = Cloak::Uncloaking;
                    }
                }
                Visual::Hidden => {
                    unit.cloak = Cloak::Cloaked;
                    unit.cloaking_device.set_rate(0);
                    let house = unit.house;
                    let object = ObjectRef::Unit(id);
                    self.detach_all(object, false);
                    if !self.is_human(house) {
                        self.scatter(object, 0, true, false);
                    }
                }
                _ => {}
            },
            Cloak::Uncloaked | Cloak::Cloaked => {}
        }
    }

    /// Starts cloaking: its team and everyone after it let go of it.
    ///
    /// port: TECHNO.CPP TechnoClass::Do_Cloak
    fn do_cloak(&mut self, id: usize) {
        let unit = &self.units[id];
        if unit.is_cloakable && matches!(unit.cloak, Cloak::Uncloaked | Cloak::Uncloaking) {
            let coord = unit.coord;
            self.sound_effect("CLOAK", coord);
            self.detach_all(ObjectRef::Unit(id), false);
            let unit = &mut self.units[id];
            unit.cloak = Cloak::Cloaking;
            unit.cloaking_device.stage = 0;
            unit.cloaking_device.set_rate(1);
        }
    }

    /// Starts uncloaking, from cloaked or partway through cloaking (from the
    /// first step either way).
    ///
    /// port: TECHNO.CPP TechnoClass::Do_Uncloak
    pub(crate) fn do_uncloak(&mut self, object: ObjectRef) {
        let ObjectRef::Unit(id) = object else {
            return;
        };
        if self.units[id].is_cloakable
            && matches!(self.units[id].cloak, Cloak::Cloaked | Cloak::Cloaking)
        {
            let coord = self.units[id].coord;
            self.sound_effect("CLOAK", coord);
            let unit = &mut self.units[id];
            unit.cloak = Cloak::Uncloaking;
            unit.cloaking_device.stage = 0;
            unit.cloaking_device.set_rate(1);
        }
    }

    /// A cloaked vehicle shows for a moment: it goes back halfway through
    /// cloaking.
    ///
    /// port: TECHNO.CPP TechnoClass::Do_Shimmer
    pub(crate) fn do_shimmer(&mut self, object: ObjectRef) {
        let ObjectRef::Unit(id) = object else {
            return;
        };
        let unit = &mut self.units[id];
        if unit.is_cloakable && unit.cloak == Cloak::Cloaked {
            unit.cloak = Cloak::Cloaking;
            unit.cloaking_device.stage = MAX_UNCLOAK_STAGE / 2;
            unit.cloaking_device.set_rate(1);
        }
    }

    /// Everything in the cell shimmers.
    ///
    /// port: CELL.CPP CellClass::Shimmer
    pub(crate) fn cell_shimmer(&mut self, cell: CellNumber) {
        let objects: Vec<ObjectRef> = self.occupiers(cell).collect();
        for object in objects {
            self.do_shimmer(object);
        }
    }

    /// A cloaked vehicle arriving in a cell shimmers if an enemy soldier, or
    /// an enemy tower, turret or HQ, is next to it.
    ///
    /// port: FOOT.CPP FootClass::Per_Cell_Process (the scanner check)
    pub(crate) fn shimmer_near_scanner(&mut self, object: ObjectRef) {
        let ObjectRef::Unit(id) = object else {
            return;
        };
        let unit = &self.units[id];
        if unit.cloak != Cloak::Cloaked {
            return;
        }
        let (cell, house) = (coord_cell(unit.coord), unit.house);
        for face in Facing::ALL {
            let Some(adj) = adjacent_cell(cell, face) else {
                continue;
            };
            if !self.bounds.contains(i32::from(adj)) {
                continue;
            }
            let Some(techno) = self.cell_techno(adj) else {
                continue;
            };
            let scanner = match techno {
                ObjectRef::Infantry(_) => true,
                ObjectRef::Building(b) => self.buildings[b].class().is_scanner,
                _ => false,
            };
            if scanner && !self.is_ally(house, self.owner_of(techno)) {
                self.do_shimmer(object);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage;

    #[test]
    fn cloaking_looks_fainter_step_by_step_then_hidden() {
        let class = td_data::UNITS
            .iter()
            .find(|u| u.name == "STNK")
            .expect("the stealth tank");
        let mut unit = Unit::new(class, crate::house::House::Bad, 0, 0, 0);
        assert_eq!(unit.visual_character(), Visual::Normal);
        unit.cloak = Cloak::Cloaking;
        let looks: Vec<Visual> = [0, 1, 9, 10, 19, 29, 37, 38]
            .iter()
            .map(|&s| {
                unit.cloaking_device = Stage::at(s);
                unit.visual_character()
            })
            .collect();
        use Visual::*;
        assert_eq!(
            looks,
            [
                Normal, Indistinct, Indistinct, Darken, Shadowy, Ripple, Ripple, Hidden
            ]
        );
        // Uncloaking runs the same steps backwards.
        unit.cloak = Cloak::Uncloaking;
        unit.cloaking_device = Stage::at(38);
        assert_eq!(unit.visual_character(), Normal);
        unit.cloaking_device = Stage::at(0);
        assert_eq!(unit.visual_character(), Hidden);
    }
}
