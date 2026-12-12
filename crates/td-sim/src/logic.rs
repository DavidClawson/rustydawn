//! The per-tick logic: every object that thinks gets its turn, in the order it
//! was placed, and each runs its current mission when that mission's timer is
//! due.
//!
//! Ported so far: the mission state machine; the guard missions of vehicles,
//! soldiers, landed aircraft and buildings; buildings' animations, power and
//! fighting (in [`crate::defense`]); soldiers' and vehicles' fighting (in
//! [`crate::infantry`], [`crate::drive`] and [`crate::combat`]); their move,
//! attack and hunt missions (walking is in [`crate::foot`]); and the houses'
//! turns. Each class's AI and mission notes what of it isn't ported yet; a
//! mission that isn't ported leaves its object asleep.
//!
//! port: LOGIC.CPP LogicClass::AI, MISSION.CPP MissionClass::AI, each class's
//! Mission_Guard and Enter_Idle_Mode, FOOT.CPP FootClass::Mission_Move,
//! Mission_Attack, Mission_Hunt, Mission_Guard_Area, HOUSE.CPP HouseClass::AI

/// How often a house short of power has its buildings damaged.
const DAMAGE_DELAY: i32 = TICKS_PER_SECOND * 60;
/// How long the player's base announcements wait to be repeated: two
/// minutes (C++ `SPEAK_DELAY`).
const SPEAK_DELAY: i32 = TICKS_PER_SECOND * 60 * 2;
/// The money the computer keeps back before it repairs a building.
const REPAIR_THRESHHOLD: i32 = 1000;

/// Strength a building regains per repair step.
///
/// port: BDATA.CPP BuildingTypeClass::Repair_Step (REPAIR_STEP)
const REPAIR_STEP: i16 = 5;

/// What one repair step costs: the building's share of its price for those
/// points, halved and scaled to 40% (`REPAIR_PERCENT`), at least 1.
///
/// port: BDATA.CPP BuildingTypeClass::Repair_Cost
fn repair_cost(class: &'static td_data::BuildingType) -> i32 {
    const REPAIR_PERCENT: u32 = 102;
    let raw = crate::factory::Product::Building(class).raw_cost();
    let cost = (raw * i32::from(REPAIR_STEP) / i32::from(class.max_strength) / 2).max(1);
    let cost = crate::fixed::fixed_to_cardinal(cost as u32, REPAIR_PERCENT) as i32;
    cost.max(1)
}
/// Frames between the obelisk's charging frames.
const OBELISK_ANIMATION_RATE: u8 = 15;

use td_data::{BSTATE_CONSTRUCTION, BSTATE_IDLE, BuildKind, LandType, WEAPON_NONE};

use crate::combat::{THREAT_AREA, THREAT_RANGE};
use crate::coord::{coord_cell, distance};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{cell_x, cell_y};
use crate::mission::{Countdown, Mission, Missions};
use crate::target::Target;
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
        self.teams_ai();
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
        // Each house notes the kinds of object it has, once locked inside the
        // map: all of the computer's, and those of the player's they have
        // discovered; and which of those aren't in limbo.
        let player = self.scenario.player;
        let counts =
            |house: House, discovered: u16| house != player || discovered & player.bit() != 0;
        for (_, u) in self.units.iter() {
            if u.foot.is_locked && counts(u.house, u.discovered) {
                let h = &mut self.houses[u.house as usize];
                h.new_uscan |= 1 << u.utype;
                if !u.is_in_limbo {
                    h.new_active_uscan |= 1 << u.utype;
                }
            }
        }
        for (_, i) in self.infantry.iter() {
            if i.foot.is_locked && counts(i.house, i.discovered) {
                let h = &mut self.houses[i.house as usize];
                h.new_iscan |= 1 << i.itype;
                h.new_active_iscan |= 1 << i.itype;
            }
        }
        for (_, a) in self.aircraft.iter() {
            if a.foot.is_locked && counts(a.house, a.discovered) {
                let h = &mut self.houses[a.house as usize];
                h.new_ascan |= 1 << a.atype;
                if !a.is_in_limbo {
                    h.new_active_ascan |= 1 << a.atype;
                }
            }
        }
        // (Every building is locked down once placed; one in limbo, waiting
        // in its factory, never has been.)
        for (_, b) in self.buildings.iter() {
            if !b.is_in_limbo && counts(b.house, b.discovered) {
                self.new_bscan[b.house as usize] |= 1 << b.btype;
                self.houses[b.house as usize].new_active_bscan |= 1 << b.btype;
            }
        }
        self.map_logic();
        self.factories_ai();
        // Not ported yet: the teams' turns before the objects'.
        for house in House::ALL {
            self.house_ai(house);
        }
    }

    /// A house's turn. It takes up the kinds of object it noted; wins or
    /// loses once its borrowed time is up; once a minute, short of power,
    /// has each of its buildings that uses power and is above half strength
    /// lose a point; and springs its triggers.
    ///
    /// Not ported yet: blowing up a dying house, the computer's teams and
    /// alerts, the free harvester, the player's warnings, and the special
    /// weapons.
    ///
    /// port: HOUSE.CPP HouseClass::AI
    fn house_ai(&mut self, house: House) {
        let h = house as usize;
        self.bscan[h] = self.new_bscan[h];
        self.new_bscan[h] = 0;
        let s = &mut self.houses[h];
        (s.iscan, s.uscan, s.ascan) = (s.new_iscan, s.new_uscan, s.new_ascan);
        (
            s.active_iscan,
            s.active_uscan,
            s.active_ascan,
            s.active_bscan,
        ) = (
            s.new_active_iscan,
            s.new_active_uscan,
            s.new_active_ascan,
            s.new_active_bscan,
        );
        (s.new_iscan, s.new_uscan, s.new_ascan) = (0, 0, 0);
        (
            s.new_active_iscan,
            s.new_active_uscan,
            s.new_active_ascan,
            s.new_active_bscan,
        ) = (0, 0, 0, 0);
        // Winning or losing, once the borrowed time is up (and nothing
        // blocks a win).
        let frame = self.frame;
        let player = self.scenario.player;
        let s = &mut self.houses[h];
        if s.is_to_win && s.borrowed_time.expired(frame) && s.blockage <= 0 {
            s.is_to_win = false;
            self.end_game(house == player);
        }
        let s = &mut self.houses[h];
        if s.is_to_lose && s.borrowed_time.expired(frame) {
            s.is_to_lose = false;
            self.end_game(house != player);
        }
        debug_assert!(
            !(self.houses[h].is_to_die && self.houses[h].borrowed_time.expired(frame)),
            "blowing up a house isn't ported"
        );
        self.power[h] = self.power[h].max(0);
        self.drain[h] = self.drain[h].max(0);
        // Alerted, the computer sends a few of its autocreate teams now and
        // then. (The oracle plays on normal difficulty.)
        if self.houses[h].is_alerted && self.houses[h].alert_time.expired(frame) {
            let level = self.scenario.build_level.wrapping_sub(1) / 3 + 1;
            let maxteams = self.rand.irandom(2, level as i32);
            for _ in 0..maxteams {
                if let Some(ttype) = self.suggested_new_team(house, true) {
                    self.scenario_init += 1;
                    self.create_one_of(ttype);
                    self.scenario_init -= 1;
                }
            }
            let minutes = self.rand.irandom(5, 20);
            self.houses[h].alert_time = Countdown::new(frame, TICKS_PER_SECOND * 60 * minutes);
        }
        // Every few seconds, a team.
        if self.houses[h].team_time.expired(frame) {
            if let Some(ttype) = self.suggested_new_team(house, false) {
                self.create_one_of(ttype);
            }
            self.houses[h].team_time = Countdown::new(frame, crate::house::TEAM_DELAY);
        }
        if self.damage_time[h].expired(frame) {
            if self.power_fraction(house) < 0x100 {
                let ids: Vec<usize> = self.buildings.iter().map(|(id, _)| id).collect();
                for id in ids {
                    let Some(b) = self.buildings.get(id) else {
                        continue;
                    };
                    if b.house == house && b.health_ratio() > 0x80 && b.class().drain != 0 {
                        let mut damage = 1;
                        self.take_damage(
                            ObjectRef::Building(id),
                            &mut damage,
                            0,
                            crate::combat::WARHEAD_AP,
                            None,
                        );
                    }
                }
            }
            self.damage_time[h] = Countdown::new(frame, DAMAGE_DELAY);
        }
        if house == self.scenario.player {
            self.announce_base(house);
        }
        self.house_triggers_ai(house);
        // What the player can build, worked out again after the scan bits.
        if house == self.scenario.player && self.houses[h].is_recalc_needed {
            self.houses[h].is_recalc_needed = false;
            self.sidebar_recalc();
            for at in 0..self.buildings.len() {
                let id = self.buildings.ids()[at];
                if self.buildings[id].house == house {
                    self.update_buildables(id);
                }
            }
        }
    }

    /// The player hears of the base's troubles, each at most every two
    /// minutes: money running out while it has factories, Tiberium lost
    /// for want of silos, and power running short.
    ///
    /// port: HOUSE.CPP HouseClass::AI (the announcements)
    fn announce_base(&mut self, house: House) {
        let h = house as usize;
        let frame = self.frame;
        let delay = self.normalize_delay(SPEAK_DELAY);
        let factories = self
            .buildings
            .values()
            .filter(|b| {
                b.house == house
                    && !b.is_in_limbo
                    && matches!(
                        b.class().to_build,
                        Some(BuildKind::Building | BuildKind::Unit | BuildKind::Infantry)
                    )
            })
            .count();
        if self.houses[h].speak_money_delay.expired(frame)
            && self.available_money(house) < 100
            && factories > 0
        {
            self.speak("NO_CASH");
            self.houses[h].speak_money_delay = Countdown::new(frame, delay);
        }
        let yard_or_refinery = ["FACT", "PROC"]
            .iter()
            .map(|name| td_data::BuildingType::from_name(name).map_or(0, |b| 1 << b.id))
            .fold(0, |a, b| a | b);
        if self.houses[h].speak_maxed_delay.expired(frame) && self.houses[h].is_maxed_out {
            self.houses[h].is_maxed_out = false;
            if self.capacity[h] - self.tiberium[h] < 300
                && self.capacity[h] > 500
                && self.bscan[h] & yard_or_refinery != 0
            {
                self.speak("NEED_MO_CAPACITY");
                self.houses[h].speak_maxed_delay = Countdown::new(frame, delay);
            }
        }
        let yard = td_data::BuildingType::from_name("FACT").map_or(0, |b| 1 << b.id);
        if self.houses[h].speak_power_delay.expired(frame)
            && self.power_fraction(house) < 0x0100
            && self.bscan[h] & yard != 0
        {
            self.speak("LOW_POWER");
            self.houses[h].speak_power_delay = Countdown::new(frame, delay);
        }
    }

    /// The game ends, the player winning or not. A win the same tick as a
    /// loss wins.
    fn end_game(&mut self, player_wins: bool) {
        if self.game_over != Some(true) {
            self.game_over = Some(player_wins);
        }
    }

    /// The house's turn at its triggers: each in order, with the first of
    /// its events that is due (a trigger removed has the next one skipped
    /// this turn, as in the original). Time is counted every tenth of a
    /// minute; the "destroyed" events wait out the first 30 seconds.
    ///
    /// port: HOUSE.CPP HouseClass::AI (the triggers)
    fn house_triggers_ai(&mut self, house: House) {
        use crate::trigger::Event;
        let h = house as usize;
        let frame = self.frame;
        let is_time = self.houses[h].trigger_time.expired(frame);
        if is_time {
            self.houses[h].trigger_time = Countdown::new(frame, TICKS_PER_SECOND * 6);
        }
        let unit_bit = |name| td_data::UnitType::from_name(name).map_or(0, |u| 1u64 << u.id);
        let air_bit = |name| td_data::AircraftType::from_name(name).map_or(0, |a| 1u64 << a.id);
        let building_bit =
            |name| td_data::BuildingType::from_name(name).map_or(0, |b| 1u64 << b.id);
        let gunboat = unit_bit("BOAT");
        let transports = air_bit("TRAN") | air_bit("C17") | air_bit("A10");
        let factories = building_bit("AFLD")
            | building_bit("HAND")
            | building_bit("WEAP")
            | building_bit("PYLE");
        let mut index = 0;
        while index < self.house_triggers[h].len() {
            let t = self.house_triggers[h][index];
            index += 1;
            if let Some(built) = self.houses[h].just_built
                && self.spring_house_trigger(t, Event::Build, house, i32::from(built))
            {
                self.houses[h].just_built = None;
                continue;
            }
            if self.houses[h].is_civ_evacuated
                && self.spring_house_trigger(t, Event::EvacCivilian, house, 0)
            {
                continue;
            }
            let lost = self.houses[h].buildings_lost as i32;
            if self.spring_house_trigger(t, Event::NBuildingsDestroyed, house, lost) {
                continue;
            }
            let lost = self.houses[h].units_lost as i32;
            if self.spring_house_trigger(t, Event::NUnitsDestroyed, house, lost) {
                continue;
            }
            if self.houses[h].is_discovered
                && self.spring_house_trigger(t, Event::HouseDiscovered, house, 0)
            {
                self.houses[h].is_discovered = false;
                continue;
            }
            if self.end_count_down == 0 {
                let s = &self.houses[h];
                let units = (s.active_uscan & !gunboat) | s.iscan | (s.active_ascan & !transports);
                let buildings = s.active_bscan;
                if buildings == 0
                    && self.spring_house_trigger(t, Event::BuildingsDestroyed, house, 0)
                {
                    continue;
                }
                if units == 0 && self.spring_house_trigger(t, Event::UnitsDestroyed, house, 0) {
                    continue;
                }
                if buildings | units == 0
                    && self.spring_house_trigger(t, Event::AllDestroyed, house, 0)
                {
                    continue;
                }
            }
            let credits = self.credits[h];
            if self.spring_house_trigger(t, Event::Credits, house, credits) {
                continue;
            }
            if is_time && self.spring_house_trigger(t, Event::Time, house, 0) {
                continue;
            }
            if self.bscan[h] & factories == 0 {
                self.spring_house_trigger(t, Event::NoFactories, house, 0);
            }
        }
    }

    /// One object's turn.
    ///
    /// Not ported yet: everything in each class's AI besides the mission
    /// machine.
    ///
    /// port: TERRAIN.CPP TerrainClass::AI, TECHNO.CPP TechnoClass::AI (its call
    /// to MissionClass::AI), UNIT.CPP UnitClass::AI and AIRCRAFT.CPP
    /// AircraftClass::AI (their calls to Commence)
    fn object_ai(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Terrain(id) => self.terrain_ai(id),
            ObjectRef::Building(id) => self.building_ai(id),
            ObjectRef::Infantry(id) => self.infantry_ai(id),
            ObjectRef::Anim(id) => self.anim_ai(id),
            ObjectRef::Bullet(id) => self.bullet_ai(id),
            ObjectRef::Unit(id) => self.unit_ai(id),
            ObjectRef::Aircraft(id) => self.aircraft_ai(id),
        }
    }

    /// Starts the queued mission, if any.
    ///
    /// port: MISSION.CPP MissionClass::Commence
    pub(crate) fn commence(&mut self, object: ObjectRef) -> bool {
        let frame = self.frame;
        self.missions_mut(object).is_some_and(|m| m.commence(frame))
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
        let rate = i32::from(self.anim_control(id, bstate).rate);
        let rate = if bstate == BSTATE_CONSTRUCTION || bstate == BSTATE_IDLE {
            self.normalize_delay(rate)
        } else {
            rate
        };
        rate as u8
    }

    /// A building's animation sequence for a state; going up follows the
    /// art.
    ///
    /// port: BUILDING.CPP BuildingClass::Fetch_Anim_Control
    pub(crate) fn anim_control(&self, id: usize, bstate: usize) -> td_data::BuildingAnim {
        let b = &self.buildings[id];
        if bstate == BSTATE_CONSTRUCTION {
            self.buildup_anims[b.btype as usize]
        } else {
            b.class().anims[bstate]
        }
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
            let ctrl = self.anim_control(id, bstate);
            let mut rate = i32::from(ctrl.rate);
            if class.is_regulated && bstate != BSTATE_CONSTRUCTION {
                rate = self.normalize_delay(rate);
            }
            let b = &mut self.buildings[id];
            b.stage.set_rate(rate as u8);
            b.stage.stage = ctrl.start as u16;
        }
    }

    /// A building's turn: its animation, its missions, reloading, its power
    /// output following its strength, the obelisk's charge, and a turret
    /// turning; a damaged one being repaired; the computer's repairing or
    /// selling. A destroyed building crumbles once its countdown runs out.
    ///
    /// Not ported yet: explosives going off.
    ///
    /// port: BUILDING.CPP BuildingClass::AI
    fn building_ai(&mut self, id: usize) {
        let ctrl = self.buildings[id].bstate.map(|s| self.anim_control(id, s));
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
            let start = self.anim_control(id, bstate).start;
            let b = &mut self.buildings[id];
            b.stage.set_rate(rate);
            b.stage.stage = start as u16;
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
        // A building sold is gone. (The original carries on with the rest of
        // its turn on the deleted object.)
        if self.buildings.get(id).is_none() {
            return;
        }
        // TechnoClass::AI: the door, and reloading.
        let b = &mut self.buildings[id];
        b.door.ai();
        if b.arms.arm != 0 {
            b.arms.arm -= 1;
        }

        let b = &mut self.buildings[id];
        if b.ready_to_commence && b.missions.commence(frame) {
            b.ready_to_commence = false;
        }
        if let Some(queued) = b.queued_bstate.take()
            && b.bstate != Some(queued)
        {
            b.bstate = Some(queued);
            let rate = self.bstate_rate(id, queued);
            let start = self.anim_control(id, queued).start;
            let b = &mut self.buildings[id];
            b.stage.set_rate(rate);
            b.stage.stage = start as u16;
        }

        // Its power output follows its strength.
        let b = &mut self.buildings[id];
        if b.strength != b.last_strength {
            let old = b.power_output();
            b.last_strength = b.strength;
            let new = b.power_output();
            self.power[b.house as usize] += new - old;
        }

        // A destroyed building crumbles once its countdown runs out.
        let b = &self.buildings[id];
        if b.strength == 0 {
            if b.count_down.expired(frame) {
                self.building_crumble(id);
            }
            return;
        }

        // The obelisk charges while it has a target and enough power.
        if class.name == "OBLI" && b.bstate != Some(BSTATE_CONSTRUCTION) {
            let armed = self.target_legal(b.tar_com) && self.power_fraction(b.house) >= 0x100;
            let b = &mut self.buildings[id];
            if armed {
                if !b.is_charged {
                    if b.is_charging {
                        if stage_changed && b.stage.stage >= 4 {
                            b.is_charged = true;
                            b.is_charging = false;
                            b.stage.set_rate(0);
                        }
                    } else {
                        b.is_charged = false;
                        b.is_charging = true;
                        b.stage.stage = 0;
                        b.stage.set_rate(OBELISK_ANIMATION_RATE);
                        let coord = b.coord;
                        self.sound_effect("LASER_POWER", coord);
                    }
                }
            } else if b.is_charging || b.is_charged {
                b.is_charging = false;
                b.is_charged = false;
                b.stage.stage = 0;
                b.stage.set_rate(0);
            }
        }

        // A building being repaired gets a step every 15 frames, paid for
        // as it goes; it stops when whole or when the money runs out.
        if self.buildings[id].is_repairing && frame.is_multiple_of(15) {
            let house = self.buildings[id].house;
            let b = &mut self.buildings[id];
            b.is_wrench_visible = !b.is_wrench_visible;
            let cost = repair_cost(class);
            if self.available_money(house) >= cost {
                self.spend_money(house, cost);
                let b = &mut self.buildings[id];
                b.strength += REPAIR_STEP;
                if b.strength >= class.max_strength as i16 {
                    b.strength = class.max_strength as i16;
                    b.is_repairing = false;
                }
            } else {
                self.buildings[id].is_repairing = false;
            }
        }

        // A factory lets out what it has finished.
        self.building_factory_exit(id);

        // The computer repairs a badly damaged building if it can afford to,
        // and otherwise, if angry, may sell it off (more likely in later
        // missions). GDI's last mission keeps the temple standing.
        let b = &self.buildings[id];
        let house = b.house;
        if !self.is_human(house) && !building_up {
            let number = i32::from(self.scenario.number);
            let ratio = match number {
                0..=6 => 0x40,
                7..=10 => 0x80,
                _ => 0xC0,
            };
            if class.is_repairable && b.health_ratio() <= ratio {
                let ticked_off = b.arms.is_ticked_off;
                if self.available_money(house) >= REPAIR_THRESHHOLD {
                    self.building_repair(id, crate::sell::Switch::On);
                } else if ticked_off
                    && number > 2
                    && self.rand.irandom(0, 50) < number
                    && self.buildings[id].trigger.is_none()
                    && !(number == 15
                        && self.act_like(self.scenario.player) == crate::house::House::Good
                        && class.name == "TMPL")
                {
                    self.building_sell_back(id, crate::sell::Switch::On);
                }
            }
            // A factory, once the house is started, builds what the house
            // suggests while there is money for it.
            self.building_factory_start(id);
        }

        let b = &mut self.buildings[id];
        b.arms.is_in_recoil_state = false;
        // A turret turns towards where it was told to face.
        if class.is_turret_equipped && !building_up && b.facing.is_rotating() {
            let rate = if class.name == "SAM" { 15 } else { 12 };
            b.facing.rotation_adjust(rate);
        }
    }

    pub(crate) fn missions(&self, object: ObjectRef) -> Option<&Missions> {
        match object {
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => None,
            ObjectRef::Unit(i) => Some(&self.units[i].missions),
            ObjectRef::Infantry(i) => Some(&self.infantry[i].missions),
            ObjectRef::Building(i) => Some(&self.buildings[i].missions),
            ObjectRef::Aircraft(i) => Some(&self.aircraft[i].missions),
        }
    }

    pub(crate) fn missions_mut(&mut self, object: ObjectRef) -> Option<&mut Missions> {
        match object {
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => None,
            ObjectRef::Unit(i) => Some(&mut self.units[i].missions),
            ObjectRef::Infantry(i) => Some(&mut self.infantry[i].missions),
            ObjectRef::Building(i) => Some(&mut self.buildings[i].missions),
            ObjectRef::Aircraft(i) => Some(&mut self.aircraft[i].missions),
        }
    }

    pub(crate) fn strength_of(&self, object: ObjectRef) -> i16 {
        match object {
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => 0,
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
            Some(Mission::GuardArea)
                if matches!(object, ObjectRef::Unit(_) | ObjectRef::Infantry(_)) =>
            {
                self.foot_mission_guard_area(object)
            }
            Some(Mission::Move) => match object {
                ObjectRef::Unit(i) => self.unit_mission_move(i),
                ObjectRef::Infantry(_) => self.foot_mission_move(object),
                ObjectRef::Aircraft(i) => self.aircraft_mission_move(i),
                _ => TICKS_PER_SECOND * 30,
            },
            Some(Mission::Attack) if let ObjectRef::Aircraft(i) = object => {
                self.aircraft_mission_attack(i)
            }
            Some(Mission::Hunt) if let ObjectRef::Aircraft(i) = object => {
                self.aircraft_mission_hunt(i)
            }
            Some(Mission::Retreat) if let ObjectRef::Aircraft(i) = object => {
                self.aircraft_mission_retreat(i)
            }
            Some(Mission::Attack) if let ObjectRef::Infantry(i) = object => {
                self.infantry_mission_attack(i)
            }
            Some(Mission::Capture | Mission::Sabotage)
                if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_)) =>
            {
                self.foot_mission_capture(object)
            }
            Some(Mission::Attack) if let ObjectRef::Unit(i) = object => self.unit_mission_attack(i),
            Some(Mission::Attack) if let ObjectRef::Building(i) = object => {
                self.building_mission_attack(i)
            }
            // A defender called to the base hunts.
            Some(Mission::Hunt | Mission::Rescue) if matches!(object, ObjectRef::Infantry(_)) => {
                self.foot_mission_hunt(object)
            }
            Some(Mission::Hunt | Mission::Rescue) if let ObjectRef::Unit(i) = object => {
                self.unit_mission_hunt(i)
            }
            Some(Mission::Harvest) if let ObjectRef::Unit(i) = object => {
                self.unit_mission_harvest(i)
            }
            Some(Mission::Harvest) if let ObjectRef::Building(i) = object => {
                self.building_mission_harvest(i)
            }
            Some(Mission::Enter) if let ObjectRef::Unit(i) = object => self.unit_mission_enter(i),
            Some(Mission::Enter) if let ObjectRef::Infantry(_) = object => {
                self.foot_mission_enter(object)
            }
            Some(Mission::Unload) if let ObjectRef::Unit(i) = object => self.unit_mission_unload(i),
            Some(Mission::Unload) if let ObjectRef::Aircraft(i) = object => {
                self.aircraft_mission_unload(i)
            }
            Some(Mission::Enter) if let ObjectRef::Aircraft(i) = object => {
                self.aircraft_mission_enter(i)
            }
            Some(Mission::Construction) if let ObjectRef::Building(i) = object => {
                self.building_mission_construction(i)
            }
            Some(Mission::Unload) if let ObjectRef::Building(i) = object => {
                self.building_mission_unload(i)
            }
            Some(Mission::Repair) if let ObjectRef::Building(i) = object => {
                self.building_mission_repair(i)
            }
            Some(Mission::Deconstruction) if let ObjectRef::Building(i) = object => {
                self.building_mission_deconstruction(i)
            }
            // Not ported yet: MissionClass's own handlers sleep for 30 seconds.
            _ => TICKS_PER_SECOND * 30,
        };
        // An MCV that unfolded, or a building sold, is gone.
        if matches!(object, ObjectRef::Unit(i) if self.units.get(i).is_none())
            || matches!(object, ObjectRef::Building(i) if self.buildings.get(i).is_none())
        {
            return;
        }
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
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {
                TICKS_PER_SECOND * 30
            }
        }
    }

    /// Stand still, attack anything that comes in range, and otherwise idle:
    /// soldiers fidget, vehicles and aircraft do nothing.
    ///
    /// port: FOOT.CPP FootClass::Mission_Guard
    pub(crate) fn foot_mission_guard(&mut self, object: ObjectRef) -> i32 {
        if !self.target_something_nearby(object, THREAT_RANGE)
            && let ObjectRef::Infantry(id) = object
        {
            self.infantry_random_animate(id);
        }
        TICKS_PER_SECOND + self.rand.irandom(0, 4)
    }

    /// Guard a spot (the archive target): attack whatever comes near it, go
    /// back to it after straying, and otherwise idle there.
    ///
    /// port: FOOT.CPP FootClass::Mission_Guard_Area
    fn foot_mission_guard_area(&mut self, object: ObjectRef) -> i32 {
        if let ObjectRef::Unit(i) = object
            && self.units[i].class().is_harvester
        {
            self.assign_mission(object, Mission::Harvest);
            return 1 + self.rand.irandom(1, 10);
        }
        let coord = self.coord_of(object);
        let (archive, nav_com, _) = match object {
            ObjectRef::Unit(i) => {
                let u = &self.units[i];
                (u.archive_target, u.nav_com, u.tar_com)
            }
            ObjectRef::Infantry(i) => {
                let s = &self.infantry[i];
                (s.archive_target, s.nav_com, s.tar_com)
            }
            _ => unreachable!("only vehicles and soldiers guard an area here"),
        };
        let mut archive = archive
            .filter(|&a| self.target_legal(Some(a)))
            .unwrap_or(Target::Cell(coord_cell(coord)));
        // Don't guard a cell off the map.
        if let Some(Target::Cell(cell)) = nav_com {
            let (x, y) = (i32::from(cell_x(cell)), i32::from(cell_y(cell)));
            let b = &self.bounds;
            if x < b.x || y < b.y || x >= b.x + b.width || y >= b.y + b.height {
                self.assign_target(object, None);
                self.assign_destination(object, None);
                archive = Target::Cell(coord_cell(coord));
            }
        }
        self.set_archive(object, archive);
        // Strayed too far from the post: head back.
        let maxrange = self
            .weapon_range(object, 0)
            .max(self.weapon_range(object, 1))
            + 0x0100;
        let away = distance(self.center_coord_of(object), self.target_coord(archive));
        if !self.target_legal(self.nav_com_of(object))
            && (away > maxrange || (!self.target_legal(self.tar_com_of(object)) && away > 0x0200))
        {
            self.assign_target(object, None);
            self.assign_destination(object, Some(archive));
        }
        if !self.target_legal(self.tar_com_of(object)) {
            // Look for targets from the post, not from where it stands.
            let old = self.coord_of(object);
            let post = self.target_coord(archive);
            self.set_coord(object, post);
            self.target_something_nearby(object, THREAT_AREA);
            self.set_coord(object, old);
            if self.target_legal(self.tar_com_of(object)) {
                return 1;
            }
            if let ObjectRef::Infantry(i) = object {
                self.infantry_random_animate(i);
            }
        } else {
            self.approach_target(object);
        }
        TICKS_PER_SECOND + self.rand.irandom(0, 4)
    }

    /// Moves the object without telling the map: only for a moment, to look
    /// around from somewhere else.
    fn set_coord(&mut self, object: ObjectRef, coord: crate::coord::Coordinate) {
        match object {
            ObjectRef::Unit(i) => self.units[i].coord = coord,
            ObjectRef::Infantry(i) => self.infantry[i].coord = coord,
            _ => unreachable!("only vehicles and soldiers guard an area here"),
        }
    }

    fn set_archive(&mut self, object: ObjectRef, archive: Target) {
        match object {
            ObjectRef::Unit(i) => self.units[i].archive_target = Some(archive),
            ObjectRef::Infantry(i) => self.infantry[i].archive_target = Some(archive),
            _ => {}
        }
    }

    /// The hovercraft unloads (finding a beach first) if it has passengers,
    /// else leaves the map; the gunboat hunts; the computer's harvesters
    /// harvest.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Guard
    fn unit_mission_guard(&mut self, id: usize) -> i32 {
        let unit = &self.units[id];
        let class = unit.class();
        let human = self.is_human(unit.house);
        if class.name == "LST" {
            if !unit.cargo.is_empty() {
                self.assign_mission(ObjectRef::Unit(id), Mission::Unload);
                self.find_lz(id);
            } else {
                self.exit_map(id);
            }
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

    /// The attack mission for a vehicle; the gunboat hunts instead.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Attack
    fn unit_mission_attack(&mut self, id: usize) -> i32 {
        if self.units[id].class().name == "BOAT" {
            self.assign_mission(ObjectRef::Unit(id), Mission::Hunt);
            return TICKS_PER_SECOND;
        }
        self.foot_mission_attack(ObjectRef::Unit(id))
    }

    /// The hunt mission for a vehicle. The gunboat sails at full speed for
    /// the map edge it faces, firing at whatever comes near.
    ///
    /// Not ported yet: the MCV, which looks for somewhere to deploy.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Hunt
    fn unit_mission_hunt(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Unit(id);
        let name = self.units[id].class().name;
        debug_assert!(name != "MCV", "the MCV's hunt isn't ported");
        if name != "BOAT" {
            return self.foot_mission_hunt(object);
        }
        let unit = &self.units[id];
        if !self.target_legal(unit.nav_com) {
            let row = i32::from(unit.cell()) >> 6;
            let edge = if unit.facing.current == crate::dir::DIR_W {
                row * 64 + self.bounds.x - 1
            } else {
                row * 64 + self.bounds.x + self.bounds.width
            };
            self.assign_destination(object, Some(Target::Cell(edge as crate::map::CellNumber)));
            self.units[id].foot.speed = 255;
        }
        if self.units[id].foot.speed == 0 {
            self.units[id].foot.speed = 255;
        }
        let tar_com = self.units[id].tar_com;
        if !self.target_legal(tar_com) || !self.in_range_target(object, tar_com, 0, true) {
            self.target_something_nearby(object, crate::combat::THREAT_AREA);
        }
        TICKS_PER_SECOND
    }

    /// Picks the mission a vehicle falls back to with nothing to do. An armed
    /// one attacks its target, else moves where it was going, else guards.
    /// An unarmed one forgets its target and destination and guards; a
    /// harvester (unless docking, or harvesting already) harvests instead if
    /// this is its first order, it is the computer's, or it is on Tiberium.
    /// One that has arrived from a move ends any radio contact. A loaned
    /// transport with passengers and no team unloads.
    ///
    /// port: UNIT.CPP UnitClass::Enter_Idle_Mode (single player)
    pub(crate) fn unit_enter_idle_mode(&mut self, id: usize, initial: bool) {
        let object = ObjectRef::Unit(id);
        let unit = &self.units[id];
        if unit.missions.current == Some(Mission::Move) && !self.target_legal(unit.nav_com) {
            self.transmit(object, crate::harvest::Radio::OverOut, None);
        }
        let unit = &self.units[id];
        let class = unit.class();
        let order = if class.primary == WEAPON_NONE {
            if class.is_harvester {
                if unit.radio.is_some() || unit.missions.current == Some(Mission::Harvest) {
                    return;
                }
                let on_tiberium = self.cells[usize::from(unit.cell())].land == LandType::Tiberium;
                let order = if initial || !self.is_human(unit.house) || on_tiberium {
                    Mission::Harvest
                } else {
                    Mission::Guard
                };
                self.assign_target(object, None);
                self.assign_destination(object, None);
                order
            } else if unit.is_a_loaner
                && class.is_transporter
                && !unit.cargo.is_empty()
                && unit.foot.team.is_none()
            {
                Mission::Unload
            } else {
                self.assign_target(object, None);
                self.assign_destination(object, None);
                Mission::Guard
            }
        } else if self.target_legal(unit.tar_com) {
            Mission::Attack
        } else if self.target_legal(unit.nav_com) {
            Mission::Move
        } else {
            Mission::Guard
        };
        self.assign_mission(object, order);
    }

    /// A vehicle's turn: take up new orders between cells, its mission,
    /// reloading, driving, the turret, aiming and firing, then new orders
    /// again, and the end of its recoil.
    ///
    /// Not ported yet: the rocket launcher reloading, the hovercraft's
    /// animation, the dinosaurs' walk, and scattering off a building.
    ///
    /// port: UNIT.CPP UnitClass::AI, TARCOM.CPP TarComClass::AI, TURRET.CPP
    /// TurretClass::AI, DRIVE.CPP DriveClass::AI, TECHNO.CPP TechnoClass::AI
    fn unit_ai(&mut self, id: usize) {
        let object = ObjectRef::Unit(id);
        // Not in the original.
        self.stuck_ai(id);
        self.face_the_enemy(id);
        if !self.units[id].foot.is_driving && self.units[id].door.is_closed() {
            self.commence(object);
        }
        self.mission_ai(object);
        // An MCV that unfolded is gone.
        if self.units.get(id).is_none() {
            return;
        }
        // TechnoClass::AI: the door, and the cloaking device.
        self.units[id].door.ai();
        self.cloak_ai(id);
        let unit = &mut self.units[id];
        if unit.arms.arm != 0 {
            unit.arms.arm -= 1;
        }
        // TechnoClass::AI: the animation frame counter.
        unit.stage.graphic_logic();
        self.drive_ai(id);
        // Gone off the map. (The original carries on with the deleted
        // vehicle, which does nothing more.)
        if self.units.get(id).is_none() {
            return;
        }
        self.turret_ai(id);
        self.tarcom_ai(id);
        // A vehicle left on guard outside the map, in no team, goes away.
        let unit = &self.units[id];
        if unit.foot.team.is_none()
            && unit.missions.current == Some(Mission::Guard)
            && unit.missions.queued.is_none()
            && !self.bounds.contains(i32::from(unit.cell()))
        {
            self.stun(object);
            self.delete_unit(id);
            return;
        }
        // The rocket launcher reloads, one rocket each half minute standing.
        let class = unit.class();
        debug_assert!(
            class.name != "MLRS" || unit.arms.ammo >= i32::from(class.ammo),
            "the rocket launcher's reload isn't ported"
        );
        // The mammoth tank mends itself up to half strength, and the
        // visceroid fully on Tiberium.
        let health = crate::fixed::cardinal_to_fixed(
            u32::from(class.strength),
            i32::from(unit.strength) as u32,
        );
        let on_tiberium = self.cells[usize::from(unit.cell())].land == LandType::Tiberium;
        if self.frame.is_multiple_of(16)
            && ((class.name == "HTNK" && health < 0x0080)
                || (class.name == "VICE" && on_tiberium && health < 0x0100))
        {
            self.units[id].strength += 1;
        }
        // A transport's open door shuts unless it is unloading or someone is
        // boarding.
        let unit = &self.units[id];
        if unit.class().is_transporter
            && !unit.door.is_closed()
            && unit.missions.current != Some(Mission::Unload)
            && self.transmit(object, crate::harvest::Radio::TryingToLoad, None)
                != crate::harvest::Radio::Roger
        {
            self.apc_close_door(id);
        }
        if !self.units[id].foot.is_driving && self.units[id].door.is_closed() {
            self.commence(object);
        }
        let unit = &mut self.units[id];
        unit.arms.is_in_recoil_state = false;
        // On guard on a building (a repair bay it isn't held by), it gets off.
        if !unit.is_tethered
            && !unit.is_firing
            && !unit.foot.is_driving
            && !unit.drive.is_rotating
            && matches!(
                unit.missions.current,
                Some(Mission::Guard | Mission::GuardArea)
            )
            && unit.missions.queued.is_none()
            && let cell = unit.cell()
            && self.cell_building(cell).is_some()
        {
            self.unit_scatter(id, 0, true, true);
        }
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
            world.tick(&[]);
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
