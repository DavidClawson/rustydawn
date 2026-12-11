//! Repairing and selling buildings, and selling walls.
//!
//! A building being repaired gets its strength back a step at a time, paid
//! for as it goes (`logic`'s building turn). The player switches a repair on
//! or off with a click; the computer starts one on a badly damaged building
//! it can afford to mend.
//!
//! A building sold plays its going-up animation backwards: its crew runs
//! out (a soldier or so for every 200 credits it cost), the money pile
//! sounds, and once it is down the house gets back half what it cost (all
//! of it for the computer) and it is gone. A sold wall pays back half its
//! price at once.
//!
//! The player's requests are the Remaster's: `CNC_Handle_Structure_Request`
//! for a building (which, unlike the 1995 game's events, checks that a
//! building may be repaired but not that it may be sold: the interface
//! does that), and `INPUT_REQUEST_SELL_AT_POSITION` for a wall.
//!
//! Not ported: the repair bay selling what stands on it, and a construction
//! yard folding back into an MCV (the `IsMCVDeploy` special option, off in
//! the campaign).
//!
//! port: BUILDING.CPP BuildingClass::Repair, Sell_Back, Can_Demolish,
//! Mission_Deconstruction, Refund_Amount; TECHNO.CPP TechnoClass::Can_Repair,
//! Refund_Amount; HOUSE.CPP HouseClass::Sell_Wall; DLLInterface.cpp
//! DLLExportClass::Repair, DLLExportClass::Sell, CNC_Handle_Input
//! (INPUT_REQUEST_SELL_AT_POSITION)

use td_data::BSTATE_CONSTRUCTION;

use crate::coord::{coord_add, xy_coord};
use crate::harvest::Radio;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, Facing, adjacent_cell, wall_update};
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// Off, on, or the other way round (the C++ `control` of 0, 1 and -1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Off,
    On,
    Toggle,
}

/// The engineer, E6 in scenarios (C++ `INFANTRY_E7`).
const E7: i8 = 5;

impl World {
    /// Whether the building can be repaired now: a kind that can, and
    /// damaged.
    ///
    /// port: TECHNO.CPP TechnoClass::Can_Repair
    pub fn can_repair(&self, id: usize) -> bool {
        let b = &self.buildings[id];
        let class = b.class();
        class.is_repairable && b.strength != class.max_strength as i16
    }

    /// Whether the building can be sold now: not the hospital, a kind with
    /// going-up art, not going up or coming down, and not a refinery with a
    /// harvester inside.
    ///
    /// port: BUILDING.CPP BuildingClass::Can_Demolish
    pub fn can_demolish(&self, id: usize) -> bool {
        let b = &self.buildings[id];
        let class = b.class();
        if class.is_unsellable {
            return false;
        }
        self.buildup_art[class.id as usize]
            && b.bstate != Some(BSTATE_CONSTRUCTION)
            && !matches!(
                b.missions.current,
                Some(Mission::Construction | Mission::Deconstruction)
            )
            && !(class.name == "PROC" && !b.cargo.is_empty())
    }

    /// Whether the player owns a wall in the cell, which they could sell.
    ///
    /// port: DISPLAY.CPP DisplayClass::Mouse_Left_Up (the wall check)
    pub fn player_wall(&self, cell: CellNumber) -> bool {
        let c = &self.cells[usize::from(cell)];
        c.overlay_type().is_some_and(|o| o.is_wall) && c.owner == Some(self.scenario.player)
    }

    /// Switches a building's repair. The player hears a click, or a scold
    /// for starting on a building that is whole.
    ///
    /// port: BUILDING.CPP BuildingClass::Repair
    pub(crate) fn building_repair(&mut self, id: usize, switch: Switch) {
        let b = &mut self.buildings[id];
        match switch {
            Switch::Toggle => b.is_repairing = !b.is_repairing,
            Switch::On if b.is_repairing => return,
            Switch::On => b.is_repairing = true,
            Switch::Off if !b.is_repairing => return,
            Switch::Off => b.is_repairing = false,
        }
        let sound = if !b.is_repairing {
            "BUTTON"
        } else if b.strength == b.class().max_strength as i16 {
            "SCOLD"
        } else {
            // (It flashes for the player.)
            b.is_wrench_visible = true;
            "BUTTON"
        };
        if b.house == self.scenario.player {
            let coord = b.coord;
            self.sound_effect(sound, coord);
        }
    }

    /// Starts (or stops) selling a building, which only a kind with going-up
    /// art can be. The player hears a click.
    ///
    /// port: BUILDING.CPP BuildingClass::Sell_Back
    pub(crate) fn building_sell_back(&mut self, id: usize, switch: Switch) {
        let b = &self.buildings[id];
        if !self.buildup_art[b.btype as usize] {
            return;
        }
        let selling = b.missions.current == Some(Mission::Deconstruction);
        let start = match switch {
            Switch::Toggle => !selling,
            Switch::On if selling => return,
            Switch::On => true,
            Switch::Off if !selling => return,
            Switch::Off => false,
        };
        if start {
            self.assign_mission(ObjectRef::Building(id), Mission::Deconstruction);
        }
        if self.buildings[id].house == self.scenario.player {
            self.sound_effect_unplaced("BUTTON");
        }
    }

    /// What selling the building pays back: what it cost without the
    /// vehicle or aircraft that comes with it, halved for the player.
    ///
    /// port: BUILDING.CPP BuildingClass::Refund_Amount, TECHNO.CPP
    /// TechnoClass::Refund_Amount (every house's cost bias is 1 in a
    /// campaign; buildings carry no Tiberium; not the `-O` option's silo
    /// contents)
    fn building_refund_amount(&self, id: usize) -> i32 {
        let b = &self.buildings[id];
        let cost = crate::factory::Product::Building(b.class()).raw_cost();
        if self.is_human(b.house) {
            cost / 2
        } else {
            cost
        }
    }

    /// A building being sold: it has whatever is in radio contact move off,
    /// and once nothing is held to it, its crew runs out and it plays its
    /// going-up animation backwards. At the end the house is paid and the
    /// building is gone, counted as lost.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Deconstruction
    pub(crate) fn building_mission_deconstruction(&mut self, id: usize) -> i32 {
        const INITIAL: i32 = 0;
        const HOLDING: i32 = 1;
        const DURING: i32 = 2;
        let object = ObjectRef::Building(id);
        self.building_repair(id, Switch::Off);
        match self.buildings[id].missions.status {
            INITIAL => {
                debug_assert!(
                    !(self.buildings[id].class().name == "FIX"
                        && self.buildings[id].radio.is_some()),
                    "selling what stands on the repair bay isn't ported"
                );
                self.buildings[id].ready_to_commence = false;
                self.transmit(object, Radio::RunAway, None);
                self.buildings[id].missions.status = HOLDING;
            }
            HOLDING if self.buildings[id].is_tethered => {
                self.transmit(object, Radio::RunAway, None);
            }
            HOLDING => {
                self.evacuate(id);
                // Everyone near hears the money pile up.
                let coord = self.buildings[id].coord;
                self.sound_effect("CASHTURN", coord);
                // Anything inside goes. (The original has the building, not
                // what was inside, let go of everything.)
                while let Some(&inside) = self.buildings[id].cargo.first() {
                    self.buildings[id].cargo.remove(0);
                    self.detach_all(object, true);
                    if let ObjectRef::Unit(u) = inside {
                        self.delete_unit(u);
                    }
                }
                self.transmit(object, Radio::OverOut, None);
                self.buildings[id].missions.status = DURING;
                self.begin_mode(id, BSTATE_CONSTRUCTION, false);
                let b = &mut self.buildings[id];
                b.ready_to_commence = false;
                b.is_survivorless = true;
            }
            DURING if self.buildings[id].ready_to_commence => {
                let house = self.buildings[id].house;
                // A sold building still counts as lost, though to no one.
                self.record_the_kill(object, None);
                let refund = self.building_refund_amount(id);
                self.refund_money(house, refund);
                self.building_limbo(id);
                self.buildings.free(id);
                self.houses[house as usize].is_recalc_needed = true;
            }
            _ => {}
        }
        1
    }

    /// The crew of a building being sold: one for every 200 credits it cost
    /// (rounded up), one to five of them, at most one of them an engineer.
    /// Each comes out just above the building's middle, runs off a cell and
    /// guards the area there.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Deconstruction (HOLDING)
    fn evacuate(&mut self, id: usize) {
        let b = &self.buildings[id];
        let house = b.house;
        // Half as many from a captured building.
        let divisor = if b.is_captured { 400 } else { 200 };
        let cost = crate::factory::Product::Building(b.class()).raw_cost();
        let mut count = ((cost + (divisor - 1)) / divisor).clamp(1, 5);
        let mut engineer = false;
        while count > 0 {
            let mut crew = self.building_crew_type(id);
            while crew == E7 && engineer {
                crew = self.building_crew_type(id);
            }
            if crew == E7 {
                engineer = true;
            }
            let class = td_data::InfantryType::get(crew).expect("crew types exist");
            if let Some(i) = self.create_infantry(class, house) {
                self.scenario_init += 1;
                // XYP_COORD(0, -12): twelve pixels up.
                let up = xy_coord(0, (-128i16) as u16);
                let coord = coord_add(self.buildings[id].center_coord(), up);
                let coord = self.closest_free_spot(coord, false);
                if self.infantry_unlimbo(i, coord, crate::dir::DIR_N, true) {
                    if class.is_civilian {
                        self.infantry[i].is_technician = true;
                    }
                    self.scenario_init -= 1;
                    self.infantry_scatter(i, 0, true, false);
                    self.scenario_init += 1;
                    self.assign_mission(ObjectRef::Infantry(i), Mission::GuardArea);
                } else {
                    self.infantry.free(i);
                }
                self.scenario_init -= 1;
            }
            count -= 1;
        }
    }

    /// Sells the house's wall in the cell: half its price back, and the
    /// walls beside it reconnect.
    ///
    /// port: HOUSE.CPP HouseClass::Sell_Wall
    pub(crate) fn sell_wall(&mut self, house: House, cell: CellNumber) {
        if cell == 0 {
            return;
        }
        let c = &self.cells[usize::from(cell)];
        let Some(wall) = c.overlay_type() else {
            return;
        };
        if !wall.is_wall || c.owner != Some(house) {
            return;
        }
        // Each wall overlay has the building type of the same name.
        let Some(btype) = td_data::BuildingType::from_name(wall.name) else {
            return;
        };
        if btype.is_unsellable {
            return;
        }
        if house == self.scenario.player {
            self.sound_effect_unplaced("CASHTURN");
        }
        let price = crate::factory::Product::Building(btype).cost();
        self.refund_money(house, price / 2);
        let c = &mut self.cells[usize::from(cell)];
        c.overlay = td_data::OVERLAY_NONE;
        c.overlay_data = 0;
        c.owner = None;
        // Its own cell (now empty) and then each neighbour reconnects; a
        // badly damaged neighbour left alone falls.
        let neighbours =
            [Facing::N, Facing::W, Facing::S, Facing::E].map(|f| adjacent_cell(cell, f));
        for next in std::iter::once(Some(cell)).chain(neighbours).flatten() {
            for fallen in wall_update(&mut self.cells, next) {
                self.detach_this_from_all(Target::Cell(fallen), true);
            }
        }
        self.cells[usize::from(cell)].recalc_attributes();
        self.detach_this_from_all(Target::Cell(cell), true);
    }

    /// The player's request to switch a building's repair, if it is theirs
    /// and can be repaired.
    ///
    /// port: DLLInterface.cpp DLLExportClass::Repair
    pub(crate) fn request_repair(&mut self, id: usize) {
        let player = self.scenario.player;
        if self
            .buildings
            .get(id)
            .is_some_and(|b| b.house == player && !b.is_in_limbo)
            && self.can_repair(id)
        {
            self.building_repair(id, Switch::Toggle);
        }
    }

    /// The player's request to sell a building of theirs.
    ///
    /// port: DLLInterface.cpp DLLExportClass::Sell
    pub(crate) fn request_sell(&mut self, id: usize) {
        let player = self.scenario.player;
        if self
            .buildings
            .get(id)
            .is_some_and(|b| b.house == player && !b.is_in_limbo)
        {
            self.building_sell_back(id, Switch::On);
        }
    }
}

#[cfg(test)]
mod tests {
    use td_data::{BuildingType, SoundEffect, Theater};
    use td_formats::Profile;

    use super::*;
    use crate::command::Command;
    use crate::sound::Sound;

    /// The player's yard, power plant (building 1), hospital (2) and a row
    /// of sandbags; the computer's power plant far off. The power plant and
    /// the yard have going-up art of 20 frames.
    fn base() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n\
              [STRUCTURES]\r\n0=GoodGuy,FACT,256,1300,0,None\r\n\
              1=GoodGuy,NUKE,256,1305,0,None\r\n2=GoodGuy,HOSP,256,1560,0,None\r\n\
              3=BadGuy,NUKE,256,3000,0,None\r\n\
              [OVERLAY]\r\n1700=SBAG\r\n1701=SBAG\r\n1702=SBAG\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::building::read_ini(&ini, &mut world);
        crate::overlay::read_ini(&ini, &mut world.cells, false).unwrap();
        for cell in 1700..=1702 {
            world.cells[cell].owner = Some(House::Good);
        }
        for name in ["FACT", "NUKE"] {
            let id = BuildingType::from_name(name).unwrap().id as usize;
            world.buildup_art[id] = true;
            world.buildup_anims[id] = td_data::BuildingAnim {
                start: 0,
                count: 20,
                rate: 3,
            };
        }
        world.fill_in_data();
        world.credits[House::Good as usize] = 1000;
        world
    }

    /// The sound effects made since last asked, by name.
    fn heard(world: &mut World) -> Vec<&'static str> {
        std::mem::take(&mut world.sounds)
            .into_iter()
            .filter_map(|s| match s {
                Sound::Effect { voc, .. } => Some(td_data::SOUND_EFFECTS[usize::from(voc)].name),
                _ => None,
            })
            .collect()
    }

    fn soldiers(world: &World) -> usize {
        world.infantry.ids().len()
    }

    #[test]
    fn only_damaged_buildings_are_repaired_and_a_click_switches_it() {
        let mut world = base();
        for _ in 0..5 {
            world.tick(&[]);
        }
        heard(&mut world);
        // Whole: nothing happens.
        world.tick(&[Command::Repair(1)]);
        assert!(!world.buildings[1].is_repairing);
        assert!(!heard(&mut world).contains(&"BUTTON"));
        // Damaged: on with a click, off with another.
        world.buildings[1].strength = 100;
        world.tick(&[Command::Repair(1)]);
        assert!(world.buildings[1].is_repairing);
        assert!(heard(&mut world).contains(&"BUTTON"));
        world.tick(&[Command::Repair(1)]);
        assert!(!world.buildings[1].is_repairing);
        // Not the computer's.
        world.buildings[3].strength = 100;
        world.tick(&[Command::Repair(3)]);
        assert!(!world.buildings[3].is_repairing);
        // It mends a step at a time, paid for, until whole.
        world.tick(&[Command::Repair(1)]);
        let money = world.available_money(House::Good);
        for _ in 0..30 {
            world.tick(&[]);
        }
        assert!(world.buildings[1].strength > 100);
        assert!(world.available_money(House::Good) < money);
        let max = world.buildings[1].class().max_strength as i16;
        for _ in 0..2000 {
            world.tick(&[]);
        }
        assert_eq!(world.buildings[1].strength, max);
        assert!(!world.buildings[1].is_repairing);
    }

    #[test]
    fn what_can_be_sold() {
        let mut world = base();
        world.tick(&[]);
        assert!(world.can_demolish(1), "the power plant");
        assert!(!world.can_demolish(2), "never the hospital");
        world.buildup_art[world.buildings[1].btype as usize] = false;
        assert!(!world.can_demolish(1), "nothing without going-up art");
        assert!(world.player_wall(1701));
        assert!(!world.player_wall(1703));
    }

    #[test]
    fn a_sold_power_plant_lets_its_crew_out_comes_down_and_pays_half() {
        let mut world = base();
        for _ in 0..5 {
            world.tick(&[]);
        }
        heard(&mut world);
        let power = world.power[House::Good as usize];
        let money = world.available_money(House::Good);
        let before = soldiers(&world);
        world.tick(&[Command::Sell(1)]);
        let mut sounds = heard(&mut world);
        let mut ticks = 0;
        while world.buildings.get(1).is_some() {
            if world.buildings[1].missions.current == Some(Mission::Deconstruction) {
                assert!(!world.can_demolish(1), "already going");
            }
            let out = soldiers(&world) > before;
            world.tick(&[]);
            if !out && soldiers(&world) > before {
                // Out, and guarding the area they ran to.
                for &i in world.infantry.ids().iter() {
                    let m = world.infantry[i].missions;
                    assert_eq!(m.current, Some(Mission::GuardArea));
                }
            }
            sounds.extend(heard(&mut world));
            ticks += 1;
            assert!(ticks < 500, "it never came down");
        }
        assert!(ticks > 20, "it plays its going-up animation backwards");
        assert!(sounds.contains(&"BUTTON"));
        assert!(sounds.contains(&"CASHTURN"));
        // 300 credits: two of its crew.
        assert_eq!(soldiers(&world), before + 2);
        assert_eq!(world.available_money(House::Good), money + 150);
        assert!(world.power[House::Good as usize] < power);
        assert_eq!(world.houses[House::Good as usize].buildings_lost, 1);
        assert!(!world.logic.contains(&ObjectRef::Building(1)));
    }

    #[test]
    fn the_computer_gets_all_its_money_back() {
        let mut world = base();
        world.tick(&[]);
        assert_eq!(world.building_refund_amount(1), 150);
        assert_eq!(world.building_refund_amount(3), 300);
    }

    #[test]
    fn a_sold_wall_pays_half_and_its_neighbours_let_go() {
        let mut world = base();
        world.tick(&[]);
        let money = world.available_money(House::Good);
        // Middle piece: connected east and west.
        assert_eq!(world.cells[1700].overlay_data & 0x0F, 2);
        world.tick(&[Command::SellWall(1701)]);
        assert_eq!(world.cells[1701].overlay, td_data::OVERLAY_NONE);
        assert_eq!(world.cells[1701].owner, None);
        assert_eq!(world.cells[1700].overlay_data & 0x0F, 0);
        let sbag = BuildingType::from_name("SBAG").unwrap().cost as i32;
        assert_eq!(world.available_money(House::Good), money + sbag / 2);
        assert!(heard(&mut world).contains(&"CASHTURN"));
        // Not someone else's, nor an empty cell.
        world.cells[1702].owner = Some(House::Bad);
        world.tick(&[Command::SellWall(1702), Command::SellWall(1800)]);
        assert_ne!(world.cells[1702].overlay, td_data::OVERLAY_NONE);
        let _ = SoundEffect::number("CASHTURN");
    }
}
