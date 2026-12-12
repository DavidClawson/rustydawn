//! The repair bay (`FIX`): vehicles and aircraft dock with it to be
//! repaired, and it can sell what stands on it.
//!
//! The docking itself is radio talk, with the refinery's in
//! [`crate::harvest`]: the bay calls a vehicle onto its middle cell and
//! holds it there, and an aircraft lands on it as on a helipad. Here is what
//! the bay then does:
//!
//! - every turn of its animation it mends its customer a step (4 points for
//!   a vehicle, 2 for an aircraft), for 40% of that step's share of the
//!   price. Short of money it stops, and tries again every half second;
//! - done (or out of money), the computer's is sent off. The player's stays,
//!   until it is ordered away or another comes to be repaired. (Only a
//!   vehicle makes way: an aircraft doesn't answer the question.)
//! - selling the bay sells the customer instead, if there is one.
//!
//! It works the same without power.
//!
//! port: BUILDING.CPP BuildingClass::Mission_Repair, Can_Demolish_Unit;
//! TECHNO.CPP TechnoClass::Receive_Message (RADIO_REPAIR), Refund_Amount;
//! UDATA.CPP UnitTypeClass::Repair_Cost, Repair_Step; AADATA.CPP
//! AircraftTypeClass::Repair_Cost, Repair_Step; FOOT.CPP
//! FootClass::Sell_Back

use td_data::{BSTATE_ACTIVE, BSTATE_IDLE};

use crate::coord::distance;
use crate::factory::Product;
use crate::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use crate::harvest::{FULL_LOAD_CREDITS, Radio};
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// Strength regained a step (C++ `UnitTypeClass::REPAIR_STEP`,
/// `AircraftTypeClass::REPAIR_STEP`).
const UNIT_STEP: i32 = 4;
const AIRCRAFT_STEP: i32 = 2;
/// 40%, the part of the price a repair costs (C++ `REPAIR_PERCENT`).
const REPAIR_PERCENT: u32 = 102;

impl World {
    /// The building is a repair bay.
    pub(crate) fn is_repair_bay(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Building(b)
            if self.buildings.get(b).is_some_and(|b| b.class().name == "FIX"))
    }

    /// A vehicle's or aircraft's type, full strength and strength a repair
    /// step gives.
    fn mendable(&self, object: ObjectRef) -> Option<(Product, u32, i32)> {
        match object {
            ObjectRef::Unit(i) => {
                let class = self.units[i].class();
                Some((Product::Unit(class), u32::from(class.strength), UNIT_STEP))
            }
            ObjectRef::Aircraft(i) => {
                let class = self.aircraft[i].class();
                let full = u32::from(class.strength);
                Some((Product::Aircraft(class), full, AIRCRAFT_STEP))
            }
            _ => None,
        }
    }

    /// The vehicle or aircraft has lost strength.
    pub(crate) fn needs_repair(&self, object: ObjectRef) -> bool {
        let strength = i32::from(self.strength_of(object)) as u32;
        self.mendable(object)
            .is_some_and(|(_, full, _)| cardinal_to_fixed(full, strength) < 0x0100)
    }

    /// One step of repair, paid for. False if it is whole, or its house
    /// can't pay. (The last step can take it a point or two over its full
    /// strength, as in the original.)
    ///
    /// port: TECHNO.CPP TechnoClass::Receive_Message (RADIO_REPAIR)
    pub(crate) fn repair_one_step(&mut self, object: ObjectRef) -> bool {
        if !self.needs_repair(object) {
            return false;
        }
        let Some((product, full, step)) = self.mendable(object) else {
            return false;
        };
        let share = product.cost() as u32 / (full / step as u32).max(1);
        let cost = (fixed_to_cardinal(share, REPAIR_PERCENT) as i32).max(1);
        let house = self.owner_of(object).expect("technos have owners");
        if self.available_money(house) < cost {
            return false;
        }
        self.spend_money(house, cost);
        match object {
            ObjectRef::Unit(i) => self.units[i].strength += step as i16,
            ObjectRef::Aircraft(i) => self.aircraft[i].strength += step as i16,
            _ => unreachable!("only vehicles and aircraft are mendable"),
        }
        true
    }

    /// How far its radio contact is from the building's middle.
    fn contact_distance(&self, id: usize) -> Option<i32> {
        let contact = self.buildings[id].radio?;
        Some(distance(
            self.buildings[id].center_coord(),
            self.object_target_coord(contact),
        ))
    }

    /// A repair bay in guard: whether a customer waits on it that it hasn't
    /// started on.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Guard (STRUCT_REPAIR)
    pub(crate) fn customer_waits(&mut self, id: usize) -> bool {
        let object = ObjectRef::Building(id);
        self.is_repair_bay(object)
            && self.contact_distance(id).is_some_and(|d| d < 0x0040)
            && self.buildings[id]
                .radio
                .and_then(|c| self.missions(c))
                .is_some_and(|m| m.current == Some(Mission::Enter))
            && self.transmit(object, Radio::NeedToMove, None) == Radio::Roger
    }

    /// The repair bay at work: wait for the customer to settle on its
    /// middle, then mend it a step for each turn of the animation, until
    /// it's whole or the money is out. Then the computer's is sent off, and
    /// the player's waits, to be gone on with if there's money again.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Repair (STRUCT_REPAIR)
    pub(crate) fn repair_bay_mission(&mut self, id: usize) -> i32 {
        const INITIAL: i32 = 0;
        const IDLE: i32 = 1;
        const DURING: i32 = 2;
        let object = ObjectRef::Building(id);
        let contact = self.buildings[id].radio;
        match self.buildings[id].missions.status {
            INITIAL => {
                if contact.is_none() {
                    self.begin_mode(id, BSTATE_IDLE, false);
                    self.assign_mission(object, Mission::Guard);
                    return 1;
                }
                self.buildings[id].ready_to_commence = false;
                if self.transmit(object, Radio::NeedToMove, None) == Radio::Roger
                    && self.contact_distance(id).is_some_and(|d| d < 0x0010)
                {
                    self.buildings[id].missions.status = IDLE;
                    return TICKS_PER_SECOND / 4;
                }
            }
            IDLE => {
                let Some(contact) = contact else {
                    self.assign_mission(object, Mission::Guard);
                    return 1;
                };
                if self.transmit(object, Radio::NeedToMove, None) == Radio::Roger {
                    let house = self.buildings[id].house;
                    if self.needs_repair(contact)
                        && self.transmit(object, Radio::Repair, None) == Radio::Roger
                    {
                        if house == self.scenario.player {
                            self.speak("REPAIRING");
                        }
                        self.buildings[id].missions.status = DURING;
                        self.begin_mode(id, BSTATE_ACTIVE, false);
                        self.buildings[id].ready_to_commence = false;
                    } else if !self.is_human(house) {
                        self.transmit(object, Radio::RunAway, None);
                    }
                }
            }
            DURING => {
                if contact.is_none() {
                    self.begin_mode(id, BSTATE_IDLE, false);
                    self.buildings[id].missions.status = IDLE;
                    return 1;
                }
                if self.buildings[id].ready_to_commence
                    && self.transmit(object, Radio::NeedToMove, None) == Radio::Roger
                {
                    self.buildings[id].ready_to_commence = false;
                    if self.transmit(object, Radio::Repair, None) != Radio::Roger {
                        self.begin_mode(id, BSTATE_IDLE, false);
                        self.buildings[id].missions.status = IDLE;
                    }
                }
            }
            _ => {}
        }
        TICKS_PER_SECOND / 2
    }

    /// What the building would sell instead of itself: a repair bay's
    /// customer, standing on it.
    ///
    /// port: BUILDING.CPP BuildingClass::Can_Demolish_Unit
    pub fn customer_to_sell(&self, id: usize) -> Option<ObjectRef> {
        let near = self.contact_distance(id).is_some_and(|d| d < 0x0080);
        self.buildings[id]
            .radio
            .filter(|_| near && self.is_repair_bay(ObjectRef::Building(id)))
    }

    /// The repair bay an object of the player's stands on, where it can be
    /// sold.
    ///
    /// port: FOOT.CPP FootClass::Can_Demolish
    pub(crate) fn sold_at(&self, object: ObjectRef) -> Option<usize> {
        match self.radio_of(object) {
            Some(ObjectRef::Building(b)) if self.customer_to_sell(b) == Some(object) => Some(b),
            _ => None,
        }
    }

    /// A repair bay being sold with a customer on it sells that instead, and
    /// goes back on guard. False if there is none.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Deconstruction (INITIAL)
    pub(crate) fn sell_customer(&mut self, id: usize) -> bool {
        let object = ObjectRef::Building(id);
        let Some(customer) = self.customer_to_sell(id) else {
            return false;
        };
        if self.transmit(object, Radio::NeedToMove, None) != Radio::Roger {
            return false;
        }
        self.transmit(object, Radio::OverOut, None);
        self.foot_sell_back(customer);
        self.buildings[id].ready_to_commence = true;
        self.assign_mission(object, Mission::Guard);
        true
    }

    /// Sells a vehicle or aircraft: half of what it cost for the player (all
    /// of it for the computer), with half of what a harvester's load is
    /// worth, and it's gone. It isn't counted as lost.
    ///
    /// port: FOOT.CPP FootClass::Sell_Back, TECHNO.CPP
    /// TechnoClass::Refund_Amount
    fn foot_sell_back(&mut self, object: ObjectRef) {
        let Some((product, ..)) = self.mendable(object) else {
            return;
        };
        let house = self.owner_of(object).expect("technos have owners");
        if house == self.scenario.player {
            self.sound_effect_unplaced("CASHTURN");
        }
        let mut refund = product.raw_cost();
        if let ObjectRef::Unit(i) = object {
            let load = self.tiberium_load(i);
            refund += fixed_to_cardinal(FULL_LOAD_CREDITS as u32, load) as i32 / 2;
        }
        if self.is_human(house) {
            refund /= 2;
        }
        self.refund_money(house, refund);
        self.stun(object);
        match object {
            ObjectRef::Unit(i) => self.delete_unit(i),
            ObjectRef::Aircraft(i) => self.delete_aircraft(i),
            _ => unreachable!("only vehicles and aircraft are mendable"),
        }
    }

    /// A vehicle told to go to a repair bay calls it up. One the bay is
    /// busy with another for remembers it, and drives up to wait; otherwise
    /// the bay takes it on. True if it has.
    ///
    /// port: DRIVE.CPP DriveClass::Assign_Destination (STRUCT_REPAIR)
    pub(crate) fn call_repair_bay(&mut self, id: usize, target: Option<Target>) -> bool {
        let object = ObjectRef::Unit(id);
        let Some(Target::Object(bay @ ObjectRef::Building(b))) = target else {
            return false;
        };
        if !self.is_repair_bay(bay) {
            return false;
        }
        if self.buildings[b].radio.is_some_and(|c| c != object) {
            self.units[id].archive_target = target;
            return false;
        }
        if self.transmit(object, Radio::Hello, Some(bay)) != Radio::Roger {
            return false;
        }
        // The cell in front of the middle, south-west, has to be open to it.
        let front = crate::coord::coord_cell(self.buildings[b].center_coord()) + 63;
        let speed = self.units[id].class().speed;
        if self.cells[usize::from(front)].land.speed(speed) == 0 {
            return false;
        }
        if self.transmit(object, Radio::Docking, None) == Radio::Roger {
            return true;
        }
        self.transmit(object, Radio::OverOut, None);
        false
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use super::*;
    use crate::click::{Cursor, Mode};
    use crate::command::Command;
    use crate::coord::cell_coord;
    use crate::house::House;

    const BAY: ObjectRef = ObjectRef::Building(0);
    /// The cell in the middle of the bay.
    const MIDDLE: u16 = 1365;

    /// A bay of the player's and whatever else, all of it seen.
    fn scene(units: &str, aircraft: &str, credits: i32) -> World {
        let text = format!(
            "[Basic]\r\nPlayer=GoodGuy\r\n[STRUCTURES]\r\n\
             0=GoodGuy,FIX,256,1300,0,None\r\n1=GoodGuy,HPAD,256,1306,0,None\r\n\
             [UNITS]\r\n{units}[AIRCRAFT]\r\n{aircraft}"
        );
        let ini = Profile::new(text.as_bytes());
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::building::read_ini(&ini, &mut world);
        crate::unit::read_ini(&ini, &mut world);
        crate::fly::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.credits[House::Good as usize] = credits;
        let player = world.scenario.player;
        world.sight_from(player, MIDDLE, 8, false);
        world.tick(&[]);
        world
    }

    fn ticks(world: &mut World, n: usize) {
        for _ in 0..n {
            world.tick(&[]);
        }
    }

    /// Selects the object alone and clicks on the bay.
    fn send(world: &mut World, who: ObjectRef) {
        world.tick(&[Command::ClearSelection, Command::Select(who)]);
        let click = world.left_click(cell_coord(MIDDLE), false);
        world.tick(&click.orders);
    }

    #[test]
    fn every_vehicle_can_be_repaired_for_money() {
        for name in [
            "MTNK", "JEEP", "APC", "HARV", "MCV", "ABRAMS", "MRAPMG", "MRAPGL",
        ] {
            let mut world = scene(
                &format!("0=GoodGuy,{name},128,1493,0,Guard,None\r\n"),
                "",
                5000,
            );
            let full = world.units[0].class().strength as i16;
            let tank = ObjectRef::Unit(0);
            world.tick(&[Command::Select(tank)]);
            assert_eq!(world.hover(cell_coord(MIDDLE), false), Cursor::Enter);
            send(&mut world, tank);
            ticks(&mut world, 3500);
            assert_eq!(world.units[0].cell(), MIDDLE, "{name}");
            assert!(
                (full..full + 4).contains(&world.units[0].strength),
                "{name}"
            );
            let spent = 5000 - world.credits[House::Good as usize];
            let cost = i32::from(world.units[0].class().cost);
            assert!(
                (cost / 10..=cost / 4).contains(&spent),
                "{name}: {spent} of {cost}"
            );
        }
    }

    #[test]
    fn helicopters_are_repaired_on_the_bay_but_not_on_the_helipad() {
        for name in ["ORCA", "HELI", "TRAN"] {
            let mut world = scene("", &format!("0=GoodGuy,{name},100,1494,0,Guard\r\n"), 5000);
            let heli = ObjectRef::Aircraft(0);
            ticks(&mut world, 600);
            let (before, full) = (
                world.aircraft[0].strength,
                world.aircraft[0].class().strength as i16,
            );
            assert!(before < full);
            send(&mut world, heli);
            ticks(&mut world, 1200);
            assert!(world.aircraft[0].strength >= full, "{name}");
            assert_eq!(world.radio_of(heli), Some(BAY), "{name}");
        }
    }

    #[test]
    fn a_new_helipad_s_orca_can_be_clicked_and_sent_undamaged() {
        // As a mission loads: the units first, whose sight opens the pad
        // while it is being put down.
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n0=GoodGuy,JEEP,256,1434,0,Guard,None\r\n\
              [STRUCTURES]\r\n0=GoodGuy,FIX,256,1300,0,None\r\n1=GoodGuy,HPAD,256,1306,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        world.sight_from(House::Good, MIDDLE, 8, false);
        crate::unit::read_ini(&ini, &mut world);
        world.scenario_init += 1;
        crate::building::read_ini(&ini, &mut world);
        world.scenario_init -= 1;
        world.fill_in_data();
        ticks(&mut world, 30);
        let orca = ObjectRef::Aircraft(0);
        let at = world.center_coord_of(orca);
        // The pad has covered it, as in the original.
        assert!(
            !world
                .occupiers(crate::coord::coord_cell(at))
                .any(|o| o == orca)
        );
        let click = world.left_click(at, false);
        assert_eq!(click.orders.last(), Some(&Command::Select(orca)));
        world.tick(&click.orders);
        assert_eq!(world.hover(cell_coord(MIDDLE), false), Cursor::Enter);
        let click = world.left_click(cell_coord(MIDDLE), false);
        world.tick(&click.orders);
        ticks(&mut world, 600);
        assert_eq!(world.radio_of(orca), Some(BAY));
        assert_eq!(world.aircraft[0].cell(), MIDDLE);
    }

    #[test]
    fn a_busy_bay_is_selected_instead_and_the_player_s_customer_stays() {
        let units = "0=GoodGuy,JEEP,200,1493,0,Guard,None\r\n\
                     1=GoodGuy,MTNK,128,1490,0,Guard,None\r\n";
        let mut world = scene(units, "", 5000);
        send(&mut world, ObjectRef::Unit(0));
        ticks(&mut world, 1000);
        // Whole, it is still there.
        assert!(!world.needs_repair(ObjectRef::Unit(0)));
        assert_eq!(world.units[0].cell(), MIDDLE);
        world.tick(&[Command::ClearSelection, Command::Select(ObjectRef::Unit(1))]);
        assert_eq!(world.hover(cell_coord(1300 + 64), false), Cursor::CanSelect);
        // Told to leave, it does, and the bay is free.
        world.tick(&[
            Command::ClearSelection,
            Command::Select(ObjectRef::Unit(0)),
            Command::Move(1624),
        ]);
        ticks(&mut world, 200);
        assert_eq!(world.radio_of(BAY), None);
        assert_eq!(world.radio_of(ObjectRef::Unit(0)), None);
    }

    #[test]
    fn a_stuck_vehicle_is_not_taken() {
        let mut world = scene("0=GoodGuy,MTNK,128,1493,0,Guard,None\r\n", "", 5000);
        world.rules.long_guns = true;
        world.units[0].is_stuck = true;
        world.tick(&[Command::Select(ObjectRef::Unit(0))]);
        assert_ne!(world.hover(cell_coord(MIDDLE), false), Cursor::Enter);
    }

    #[test]
    fn repairs_wait_for_money() {
        let mut world = scene("0=GoodGuy,MTNK,128,1493,0,Guard,None\r\n", "", 30);
        send(&mut world, ObjectRef::Unit(0));
        ticks(&mut world, 1000);
        // Ten steps of 4 points at 3 credits.
        assert_eq!(world.units[0].strength, 200 + 40);
        assert_eq!(world.credits[House::Good as usize], 0);
        world.credits[House::Good as usize] = 3;
        ticks(&mut world, 60);
        assert_eq!(world.units[0].strength, 200 + 44);
    }

    #[test]
    fn what_stands_on_the_bay_can_be_sold() {
        let mut world = scene("0=GoodGuy,MTNK,256,1493,0,Guard,None\r\n", "", 0);
        world.buildup_art.fill(true);
        let sell = |world: &World| world.mode_click(Mode::Sell, cell_coord(MIDDLE));
        send(&mut world, ObjectRef::Unit(0));
        ticks(&mut world, 400);
        assert_eq!(world.units[0].cell(), MIDDLE);
        let (cursor, command) = sell(&world);
        assert_eq!((cursor, command), (Cursor::Sell, Some(Command::Sell(0))));
        world.tick(&[command.expect("just checked")]);
        ticks(&mut world, 30);
        assert!(world.units.get(0).is_none());
        assert!(world.buildings.get(0).is_some());
        assert_eq!(world.credits[House::Good as usize], 400);
    }
    #[test]
    fn a_drone_and_a_soldier_are_not_taken() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[STRUCTURES]\r\n\
              0=GoodGuy,FIX,256,1300,0,None\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,128,1493,0,Guard,0,None\r\n\
              1=GoodGuy,UAVTEAM,256,1494,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::building::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.rules.new_units = true;
        let team = ObjectRef::Infantry(1);
        world.tick(&[Command::Select(team)]);
        world.tick(&[Command::Drone(crate::drone::DroneKind::Recon, 1630)]);
        ticks(&mut world, 60);
        assert_eq!(world.aircraft.len(), 1);
        for who in [ObjectRef::Infantry(0), team, ObjectRef::Aircraft(0)] {
            assert!(!world.building_can_load(0, who));
        }
    }
}
