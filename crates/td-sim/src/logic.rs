//! The per-tick logic: every object that thinks gets its turn, in the order it
//! was placed, and each runs its current mission when that mission's timer is
//! due.
//!
//! Ported so far: the mission state machine; the guard missions of vehicles,
//! soldiers, landed aircraft and buildings, as far as they go without finding
//! targets; buildings' animations; and soldiers' animations and fidgets (in
//! [`crate::infantry`]). Looking for targets (`Greatest_Threat`) comes with
//! combat; until then [`World::target_something_nearby`] finds nothing. Every
//! other mission, and the rest of each class's AI (movement, turrets,
//! cloaking, ...), isn't ported yet, and its objects just sleep.
//!
//! port: LOGIC.CPP LogicClass::AI, MISSION.CPP MissionClass::AI, each class's
//! Mission_Guard and Enter_Idle_Mode

use td_data::{BSTATE_CONSTRUCTION, BSTATE_IDLE, LandType, WEAPON_NONE};

use crate::fixed::cardinal_to_fixed;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::mission::{Countdown, Mission, Missions};
use crate::world::World;

/// Game ticks per second.
///
/// port: DEFINES.H TICKS_PER_SECOND
pub const TICKS_PER_SECOND: i32 = 15;

impl World {
    /// Every thinking object's turn, in placement order. An object that removes
    /// others makes the walk step back so none is skipped.
    ///
    /// Not ported yet: teams, the houses' scan bits, the map's logic, factories
    /// and the houses' own AI.
    ///
    /// port: LOGIC.CPP LogicClass::AI
    pub(crate) fn logic_ai(&mut self) {
        let mut index: isize = 0;
        while (index as usize) < self.logic.len() {
            let count = self.logic.len() as isize;
            self.object_ai(self.logic[index as usize]);
            let diff = self.logic.len() as isize - count;
            if diff < 0 {
                index += diff;
            }
            index = (index + 1).max(0);
        }
    }

    /// One object's turn.
    ///
    /// Not ported yet: the tree logic (blossom trees, burning, crumbling), and
    /// everything in each class's AI besides the mission machine.
    ///
    /// port: TERRAIN.CPP TerrainClass::AI, TECHNO.CPP TechnoClass::AI (its call
    /// to MissionClass::AI)
    fn object_ai(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Terrain(_) => {}
            ObjectRef::Building(id) => self.building_ai(id),
            ObjectRef::Infantry(id) => self.infantry_ai(id),
            _ => self.mission_ai(object),
        }
    }

    /// Stretches an animation delay to the game speed.
    ///
    /// port: OPTIONS.CPP OptionsClass::Normalize_Delay
    pub fn normalize_delay(&self, delay: i32) -> i32 {
        const ADJUST: [[i32; 8]; 4] = [
            [2, 2, 1, 1, 1, 1, 1, 1],
            [3, 3, 3, 2, 2, 2, 1, 1],
            [5, 4, 4, 3, 3, 2, 2, 1],
            [7, 6, 5, 4, 4, 4, 3, 2],
        ];
        let speed = i32::from(self.game_speed);
        match delay {
            0 => 0,
            1..=4 => ADJUST[(delay - 1) as usize][speed as usize],
            _ => delay * 8 / (speed + 1),
        }
    }

    /// The animation rate for a building animation: construction and idle loops
    /// follow the game speed.
    fn bstate_rate(&self, id: usize, bstate: usize) -> u8 {
        let rate = i32::from(self.buildings[id].class().anims[bstate].rate);
        let rate = if bstate == BSTATE_CONSTRUCTION || bstate == BSTATE_IDLE {
            self.normalize_delay(rate)
        } else {
            rate
        };
        rate as u8
    }

    /// Asks a building to play an animation. It starts at once only for the
    /// first animation, construction, or while the scenario loads
    /// (`scenario_init`); otherwise it starts at the end of this tick's logic.
    /// Only regulated buildings' first animations follow the game speed here.
    ///
    /// port: BUILDING.CPP BuildingClass::Begin_Mode
    pub(crate) fn begin_mode(&mut self, id: usize, bstate: usize, scenario_init: bool) {
        let b = &mut self.buildings[id];
        b.queued_bstate = Some(bstate);
        if b.bstate.is_none() || bstate == BSTATE_CONSTRUCTION || scenario_init {
            b.bstate = Some(bstate);
            b.queued_bstate = None;
            let class = b.class();
            let ctrl = class.anims[bstate];
            let mut rate = i32::from(ctrl.rate);
            if class.is_regulated && bstate != BSTATE_CONSTRUCTION {
                rate = self.normalize_delay(rate);
            }
            let b = &mut self.buildings[id];
            b.stage.set_rate(rate as u8);
            b.stage.stage = ctrl.start as u16;
        }
    }

    /// A building's turn: its animation, then its missions.
    ///
    /// Not ported yet: power changes, the obelisk's charge, factories, repair,
    /// and the other per-type work after the missions.
    ///
    /// port: BUILDING.CPP BuildingClass::AI
    fn building_ai(&mut self, id: usize) {
        let b = &mut self.buildings[id];
        let class = b.class();
        let stage_changed = b.stage.graphic_logic();
        let mut to_loop = false;
        let mission = b.missions.current;
        let building_up = matches!(
            mission,
            Some(Mission::Construction | Mission::Deconstruction)
        );
        if (!class.is_turret_equipped && class.name != "OBLI") || building_up {
            let ctrl = b.bstate.map(|s| class.anims[s]);
            if stage_changed {
                // Not ported: the MCV deploy special case.
                if let Some(ctrl) = ctrl {
                    let stage = i32::from(b.stage.stage);
                    let end = i32::from(ctrl.start) + i32::from(ctrl.count);
                    if stage == end - 1 {
                        b.ready_to_commence = true;
                    }
                    if stage >= end {
                        to_loop = true;
                    }
                }
            } else if b.bstate.is_none() || b.stage.rate() == 0 {
                b.ready_to_commence = true;
            }
        }
        if to_loop && let Some(bstate) = self.buildings[id].bstate {
            let rate = self.bstate_rate(id, bstate);
            let b = &mut self.buildings[id];
            b.stage.set_rate(rate);
            b.stage.stage = class.anims[bstate].start as u16;
        }
        let frame = self.frame;
        let b = &mut self.buildings[id];
        if b.ready_to_commence
            && b.bstate != Some(BSTATE_CONSTRUCTION)
            && b.missions.commence(frame)
        {
            b.ready_to_commence = false;
        }

        self.mission_ai(ObjectRef::Building(id));

        let b = &mut self.buildings[id];
        if b.ready_to_commence && b.missions.commence(frame) {
            b.ready_to_commence = false;
        }
        if let Some(queued) = b.queued_bstate.take()
            && b.bstate != Some(queued)
        {
            b.bstate = Some(queued);
            let rate = self.bstate_rate(id, queued);
            let b = &mut self.buildings[id];
            b.stage.set_rate(rate);
            b.stage.stage = class.anims[queued].start as u16;
        }
    }

    fn missions(&self, object: ObjectRef) -> Option<&Missions> {
        match object {
            ObjectRef::Terrain(_) => None,
            ObjectRef::Unit(i) => Some(&self.units[i].missions),
            ObjectRef::Infantry(i) => Some(&self.infantry[i].missions),
            ObjectRef::Building(i) => Some(&self.buildings[i].missions),
            ObjectRef::Aircraft(i) => Some(&self.aircraft[i].missions),
        }
    }

    fn missions_mut(&mut self, object: ObjectRef) -> Option<&mut Missions> {
        match object {
            ObjectRef::Terrain(_) => None,
            ObjectRef::Unit(i) => Some(&mut self.units[i].missions),
            ObjectRef::Infantry(i) => Some(&mut self.infantry[i].missions),
            ObjectRef::Building(i) => Some(&mut self.buildings[i].missions),
            ObjectRef::Aircraft(i) => Some(&mut self.aircraft[i].missions),
        }
    }

    fn strength_of(&self, object: ObjectRef) -> i16 {
        match object {
            ObjectRef::Terrain(_) => 0,
            ObjectRef::Unit(i) => self.units[i].strength,
            ObjectRef::Infantry(i) => self.infantry[i].strength,
            ObjectRef::Building(i) => self.buildings[i].strength,
            ObjectRef::Aircraft(i) => self.aircraft[i].strength,
        }
    }

    /// Runs the current mission's handler if its timer is due, and sleeps for as
    /// long as the handler asks.
    ///
    /// port: MISSION.CPP MissionClass::AI
    pub(crate) fn mission_ai(&mut self, object: ObjectRef) {
        let frame = self.frame;
        let Some(missions) = self.missions(object) else {
            return;
        };
        if !missions.timer.expired(frame) || self.strength_of(object) <= 0 {
            return;
        }
        let delay = match missions.current {
            Some(Mission::Guard) => self.mission_guard(object),
            // Not ported yet: MissionClass's own handlers sleep for 30 seconds.
            _ => TICKS_PER_SECOND * 30,
        };
        if let Some(missions) = self.missions_mut(object) {
            missions.timer = Countdown::new(frame, delay);
        }
    }

    /// port: UNIT.CPP UnitClass::Mission_Guard, AIRCRAFT.CPP
    /// AircraftClass::Mission_Guard, BUILDING.CPP BuildingClass::Mission_Guard,
    /// FOOT.CPP FootClass::Mission_Guard (for soldiers)
    fn mission_guard(&mut self, object: ObjectRef) -> i32 {
        match object {
            ObjectRef::Unit(i) => self.unit_mission_guard(i),
            ObjectRef::Infantry(_) => self.foot_mission_guard(object),
            ObjectRef::Aircraft(i) => self.aircraft_mission_guard(i),
            ObjectRef::Building(i) => self.building_mission_guard(i),
            ObjectRef::Terrain(_) => TICKS_PER_SECOND * 30,
        }
    }

    /// Stand still, attack anything that comes in range, and otherwise idle:
    /// soldiers fidget, vehicles and aircraft do nothing.
    ///
    /// port: FOOT.CPP FootClass::Mission_Guard
    fn foot_mission_guard(&mut self, object: ObjectRef) -> i32 {
        if !self.target_something_nearby(object)
            && let ObjectRef::Infantry(id) = object
        {
            self.infantry_random_animate(id);
        }
        TICKS_PER_SECOND + self.rand.irandom(0, 4)
    }

    /// Not ported yet: the hovercraft (which unloads or leaves the map).
    ///
    /// port: UNIT.CPP UnitClass::Mission_Guard
    fn unit_mission_guard(&mut self, id: usize) -> i32 {
        let unit = &self.units[id];
        let class = unit.class();
        let human = self.is_human(unit.house);
        if class.name == "LST" {
            return TICKS_PER_SECOND;
        }
        if class.name == "BOAT" {
            self.units[id].missions.assign(Mission::Hunt);
            return TICKS_PER_SECOND;
        }
        if class.is_harvester && !human {
            self.units[id].missions.assign(Mission::Harvest);
            return TICKS_PER_SECOND;
        }
        self.foot_mission_guard(ObjectRef::Unit(id))
    }

    /// Only the landed case is ported: a parked aircraft keeps still for the
    /// player, and a computer's waits on its pad for something to shoot at.
    ///
    /// Not ported yet: flying aircraft, and a badly damaged one looking for a
    /// repair bay (which needs the house's money).
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Guard
    fn aircraft_mission_guard(&mut self, id: usize) -> i32 {
        let a = &self.aircraft[id];
        let class = a.class();
        if a.altitude != 0 || self.is_human(a.house) {
            return TICKS_PER_SECOND;
        }
        // Nod mission 7's GDI helicopter is meant to be captured, so it stays put.
        if self.scenario.number == 7 && a.house == House::Good {
            return TICKS_PER_SECOND * 20;
        }
        let health = cardinal_to_fixed(u32::from(class.strength), i32::from(a.strength) as u32);
        if health <= 0x0080 {
            // Not ported yet: with $100 or more, look for a repair bay. Without
            // one, carry on as below.
        }
        if a.ammo == 0 && class.primary != WEAPON_NONE && a.radio.is_none() {
            // Not ported yet: looking for a helipad to rearm.
            return TICKS_PER_SECOND;
        }
        if class.primary == WEAPON_NONE {
            return TICKS_PER_SECOND * 3;
        }
        if a.radio.is_none() {
            // Not ported yet: scattering off a pad it doesn't own.
            return TICKS_PER_SECOND * 3;
        }
        self.foot_mission_guard(ObjectRef::Aircraft(id))
    }

    /// An armed building looks for a target twice a second; an unarmed one idles.
    /// An armed one is always ready to start another mission.
    ///
    /// Not ported yet: the repair bay calling in a waiting customer, and the
    /// building's animation state.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Guard
    fn building_mission_guard(&mut self, id: usize) -> i32 {
        if self.buildings[id].class().primary != WEAPON_NONE {
            self.buildings[id].ready_to_commence = true;
            if self.target_something_nearby(ObjectRef::Building(id)) {
                self.buildings[id].missions.assign(Mission::Attack);
                return 1;
            }
            return TICKS_PER_SECOND / 2;
        }
        // Status 0 begins the idle animation; after that it just waits.
        if self.buildings[id].missions.status == 0 {
            self.begin_mode(id, BSTATE_IDLE, false);
            self.buildings[id].missions.status = 1;
        }
        TICKS_PER_SECOND * 5
    }

    /// Whether the object has, or now finds, something to attack.
    ///
    /// Not ported yet: target acquisition (`Greatest_Threat`), which comes with
    /// combat. Until then nothing is ever found.
    ///
    /// port: TECHNO.CPP TechnoClass::Target_Something_Nearby
    pub(crate) fn target_something_nearby(&mut self, _object: ObjectRef) -> bool {
        false
    }

    /// Picks the mission a vehicle falls back to with nothing to do: guard, or
    /// harvest for a harvester.
    ///
    /// Not ported yet: the cases that need a target or destination (attack,
    /// move) and a loaned transport unloading.
    ///
    /// port: UNIT.CPP UnitClass::Enter_Idle_Mode (single player)
    pub(crate) fn unit_enter_idle_mode(&mut self, id: usize, initial: bool) {
        let unit = &self.units[id];
        let class = unit.class();
        let order = if class.primary == WEAPON_NONE && class.is_harvester {
            if unit.missions.current == Some(Mission::Harvest) {
                return;
            }
            let on_tiberium = self.cells[usize::from(unit.cell())].land == LandType::Tiberium;
            if initial || !self.is_human(unit.house) || on_tiberium {
                Mission::Harvest
            } else {
                Mission::Guard
            }
        } else {
            Mission::Guard
        };
        self.units[id].missions.assign(order);
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use crate::mission::Mission;
    use crate::world::World;

    fn two_tanks() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1568,0,Guard,None\r\n1=BadGuy,HARV,256,2600,0,None,None\r\n",
        );
        let mut world = World::for_scenario("TWOTANKS", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn scenario_units_start_their_missions() {
        let world = two_tanks();
        assert_eq!(world.units[0].missions.current, Some(Mission::Guard));
        // No mission in the scenario: a harvester's idle mission.
        assert_eq!(world.units[1].missions.current, Some(Mission::Harvest));
        assert_eq!(world.logic.len(), 2);
    }

    #[test]
    fn a_guarding_tank_wakes_every_second_or_so() {
        let mut world = two_tanks();
        let mut wakes = Vec::new();
        let mut calls = world.rand.calls();
        for tick in 1..=60 {
            world.tick();
            if world.rand.calls() != calls {
                wakes.push(tick);
                calls = world.rand.calls();
            }
        }
        // The first update skips the logic; then 15 to 19 ticks between wakes.
        assert_eq!(wakes[0], 2);
        assert!(wakes.windows(2).all(|w| (15..=19).contains(&(w[1] - w[0]))));
    }
}
