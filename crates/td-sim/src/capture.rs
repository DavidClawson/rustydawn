//! Capturing: an engineer walks into an enemy building and it changes
//! hands. The building's power, drain and Tiberium storage go from the old
//! owner to the new (what no longer fits is the new owner's), its factory
//! with it; whatever is inside it, or parked on it, is captured too. The
//! announcer says GDI's or Nod's building was captured, and the capture
//! counts as the old owner losing it: an object's trigger hears "Player
//! Enters", then "Destroyed".
//!
//! A captured building keeps making its old side's things (see
//! [`crate::building::Building::act_like`]), and fewer of its crew run out
//! of it.
//!
//! The engineer's side of it (the click, the capture mission, walking in)
//! is with the soldiers': [`crate::foot`], [`crate::click`].

use crate::coord::{cell_coord, distance};
use crate::harvest::Radio;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::trigger::Event;
use crate::world::World;

impl World {
    /// The object changes hands.
    ///
    /// port: each class's Captured
    pub(crate) fn captured(&mut self, object: ObjectRef, new_owner: House) -> bool {
        match object {
            ObjectRef::Building(i) => self.building_captured(i, new_owner),
            _ => self.techno_captured(object, new_owner),
        }
    }

    /// Whether an engineer can take the building: a kind that can be
    /// captured, and not being sold. In the campaign, a computer building
    /// with a trigger that wins or loses the game can always be taken.
    ///
    /// This is the Remaster's rule. In 1995, the type alone decided, and an
    /// engineer only went for a building of its own accord before the 13th
    /// mission (never the advanced communications centre).
    ///
    /// port: BUILDING.CPP (Remastered) BuildingClass::Can_Capture
    pub(crate) fn can_capture(&self, id: usize) -> bool {
        let b = &self.buildings[id];
        let mut can = b.class().is_captureable
            && b.missions.current != Some(crate::mission::Mission::Deconstruction);
        if !self.is_human(b.house)
            && let Some(trigger) = b.trigger
            && self.triggers[trigger].action == crate::trigger::Action::WinLose
        {
            can = true;
        }
        can
    }

    /// The building changes hands, if it can be captured and isn't
    /// `new_owner`'s already. Whether it did.
    ///
    /// Not ported: the Remaster's achievements, its multiplayer "early
    /// win" check on the old owner, and its RA-style AI's bookkeeping.
    ///
    /// port: BUILDING.CPP BuildingClass::Captured (Remastered)
    pub(crate) fn building_captured(&mut self, id: usize, new_owner: House) -> bool {
        let object = ObjectRef::Building(id);
        let b = &self.buildings[id];
        let class = b.class();
        let old = b.house;
        if !self.can_capture(id) || new_owner == old {
            return false;
        }
        match old {
            House::Good => self.speak("GDI_CAPTURED"),
            House::Bad => self.speak("NOD_CAPTURED"),
            _ => {}
        }
        let h = old as usize;
        self.power[h] -= self.buildings[id].power_output();
        self.buildings[id].last_strength = 0;
        self.drain[h] -= i32::from(class.drain);
        let booty = self.adjust_capacity(old, -i32::from(class.capacity), true);
        // Whatever is inside is captured with it.
        if let Some(&inside) = self.buildings[id].cargo.first() {
            self.techno_captured(inside, new_owner);
        }
        // So is something parked on it (a helicopter on its pad); anything
        // else in contact with it is sent away.
        if let Some(contact) = self.radio_of(object) {
            if self.transmit(object, Radio::NeedToMove, None) == Radio::Roger
                && distance(self.center_coord_of(contact), self.docking_coord(id)) < 0x0040
            {
                self.techno_captured(contact, new_owner);
            } else {
                self.transmit(object, Radio::RunAway, None);
                self.transmit(object, Radio::OverOut, None);
            }
        }
        if let Some(kind) = class.to_build {
            self.houses[h].factory_count[kind as usize] -= 1;
        }
        self.houses[h].is_recalc_needed = true;
        self.houses[new_owner as usize].is_recalc_needed = true;
        self.buildings[id].is_captured = true;
        self.techno_captured(object, new_owner);
        // Its concrete is the new owner's.
        let cell = i32::from(self.buildings[id].cell());
        if let Some((bib, at)) = crate::building::bib_and_offset(class, cell) {
            self.disown_bib(id);
            let bounds = self.bounds;
            let init = self.scenario_init > 0;
            crate::smudge::mark_down(
                &mut self.cells,
                &bounds,
                bib,
                cell_coord(at as crate::map::CellNumber),
                Some(new_owner),
                init,
            );
        }
        if let Some(kind) = class.to_build {
            self.houses[new_owner as usize].factory_count[kind as usize] += 1;
        }
        self.harvested(new_owner, booty);
        self.buildings[id].is_repairing = false;
        self.grand_opening(id, true);
        if new_owner == self.scenario.player {
            self.look(object, false);
        }
        true
    }

    /// Something changes hands: its trigger hears "Player Enters", its
    /// owner counts it lost (and its trigger hears "Destroyed"), and
    /// everything lets go of it.
    ///
    /// Not ported, as with kills: the new owner counting it, and the old
    /// noting who last hurt it, which only the multiplayer score and AI
    /// read.
    ///
    /// port: TECHNO.CPP TechnoClass::Captured
    pub(crate) fn techno_captured(&mut self, object: ObjectRef, new_owner: House) -> bool {
        if self.owner_of(object) == Some(new_owner) {
            return false;
        }
        self.spring_object_trigger(object, Event::PlayerEntered);
        self.record_the_kill(object, None);
        self.detach_all(object, false);
        match object {
            ObjectRef::Building(i) => self.buildings[i].house = new_owner,
            ObjectRef::Unit(i) => self.units[i].house = new_owner,
            ObjectRef::Infantry(i) => self.infantry[i].house = new_owner,
            ObjectRef::Aircraft(i) => self.aircraft[i].house = new_owner,
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use td_data::{Speech, Theater};
    use td_formats::Profile;

    use super::*;
    use crate::click::Cursor;
    use crate::command::Command;
    use crate::sound::Sound;

    /// A GDI engineer (soldier 0) and rifleman (1) by a Nod power plant
    /// (building 0) and Hand of Nod (1), with Nod's yard far off.
    fn raid() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E6,256,1300,0,Guard,0,None\r\n1=GoodGuy,E1,256,1299,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,NUKE,256,1302,0,None\r\n\
              1=BadGuy,HAND,256,1174,0,None\r\n2=BadGuy,FACT,256,3000,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        world
    }

    fn announced(world: &mut World) -> Vec<&'static str> {
        std::mem::take(&mut world.sounds)
            .into_iter()
            .filter_map(|s| match s {
                Sound::Speech { vox } => Some(td_data::SPEECH[usize::from(vox)].name),
                _ => None,
            })
            .collect()
    }

    /// Ticks until the building changes hands, or gives up.
    fn until_captured(world: &mut World, id: usize) -> bool {
        for _ in 0..600 {
            world.tick(&[]);
            if world.buildings[id].house == House::Good {
                return true;
            }
        }
        false
    }

    #[test]
    fn an_engineer_walks_into_a_power_plant_and_takes_it() {
        let mut world = raid();
        // (Power comes on with the first logic pass, on the second tick.)
        world.tick(&[]);
        world.tick(&[]);
        let plant = ObjectRef::Building(0);
        let output = world.buildings[0].power_output();
        assert!(output > 0);
        let (good, bad) = (
            world.power[House::Good as usize],
            world.power[House::Bad as usize],
        );
        let at = world.click_coord(plant);

        // The rifleman would attack it; the engineer would go in.
        world.command(Command::Select(ObjectRef::Infantry(1)));
        assert_eq!(world.hover(at, false), Cursor::CanAttack);
        world.command(Command::ClearSelection);
        world.command(Command::Select(ObjectRef::Infantry(0)));
        assert_eq!(world.hover(at, false), Cursor::Enter);

        world.tick(&[Command::Click(plant)]);
        assert!(until_captured(&mut world, 0));
        assert!(announced(&mut world).contains(&"NOD_CAPTURED"));
        assert!(world.infantry.get(0).is_none(), "the engineer went in");
        assert!(world.buildings[0].is_captured);
        assert_eq!(world.power[House::Good as usize], good + output);
        assert_eq!(world.power[House::Bad as usize], bad - output);
        // Its concrete is GDI's now.
        let bib = usize::from(world.buildings[0].cell()) + 2 * 64;
        assert_eq!(world.cells[bib].owner, Some(House::Good));
        // Nothing more to capture there.
        world.command(Command::Select(ObjectRef::Infantry(1)));
        assert_ne!(world.hover(at, false), Cursor::Enter);
        let _ = Speech::number("GDI_CAPTURED").expect("both announcements exist");
    }

    #[test]
    fn a_captured_hand_of_nod_trains_nods_soldiers() {
        let mut world = raid();
        let hand = 1;
        assert_eq!(world.buildings[hand].act_like, House::Bad);
        assert!(!world.buildings[hand].is_captured);
        let nod_only = td_data::INFANTRY
            .iter()
            .find(|c| {
                c.ownable & (1 << House::Good as u16) == 0
                    && c.ownable & (1 << House::Bad as u16) != 0
            })
            .expect("Nod has a soldier of its own");
        let product = crate::factory::Product::Infantry(nod_only);
        assert_eq!(
            world.who_can_build_me(product, true, false, House::Good),
            None
        );

        world.command(Command::Select(ObjectRef::Infantry(0)));
        world.tick(&[Command::Click(ObjectRef::Building(hand))]);
        assert!(until_captured(&mut world, hand));
        assert_eq!(world.buildings[hand].act_like, House::Bad);
        assert_eq!(
            world.who_can_build_me(product, true, false, House::Good),
            Some(hand)
        );
        assert!(
            world
                .who_can_build_me(product, true, false, House::Bad)
                .is_none(),
            "Nod's barracks is gone"
        );
    }

    #[test]
    fn nods_hunting_engineer_captures_a_gdi_building() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=BadGuy,E6,256,1300,0,Hunt,0,None\r\n\
              [STRUCTURES]\r\n0=GoodGuy,NUKE,256,1302,0,None\r\n\
              1=GoodGuy,FACT,256,1500,0,None\r\n2=BadGuy,FACT,256,3000,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        let taken = (0..600).find_map(|_| {
            world.tick(&[]);
            [0, 1]
                .into_iter()
                .find(|&b| world.buildings[b].house == House::Bad)
        });
        assert!(taken.is_some(), "the engineer captured one");
        assert!(announced(&mut world).contains(&"GDI_CAPTURED"));
        assert!(world.infantry.get(0).is_none());
    }

    #[test]
    fn gdis_barracks_built_by_nod_counts_as_captured() {
        let ini = Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n[STRUCTURES]\r\n0=BadGuy,PYLE,256,1302,0,None\r\n1=GoodGuy,NUKE,256,1500,0,None\r\n");
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::building::read_ini(&ini, &mut world);
        assert_eq!(world.buildings[0].act_like, House::Good);
        assert!(world.buildings[0].is_captured);
        assert!(!world.buildings[1].is_captured);
    }
}
