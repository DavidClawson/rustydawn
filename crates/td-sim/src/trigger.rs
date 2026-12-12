//! Triggers: the scenario's scripted events. Each names an event to wait
//! for (an object attacked or destroyed, a cell entered, a house running out
//! of units, time passing...) and an action to take (win, lose, send
//! everyone hunting, a flare at the drop zone...).
//!
//! A trigger springs in one of three ways: attached to an object, which
//! springs it when attacked, destroyed, discovered or captured; attached to
//! cells, which spring it when the house it names moves into one; or listed
//! under a house, whose turn springs it on time passing and on the house's
//! losses. A volatile trigger goes once sprung; a semi-persistent one waits
//! until everything it is attached to has sprung it; a persistent one stays.
//!
//! Not ported yet: the actions that need teams (making and destroying
//! teams, reinforcements), the special weapons (ion cannon, nuclear
//! missile, air strike), and the events nothing sets yet (a civilian
//! evacuated, a building just built).
//!
//! port: TRIGGER.H, TRIGGER.CPP

use td_formats::profile::{Profile, atoi, strtok};

use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL};
use crate::mission::{Countdown, Mission};
use crate::world::World;

/// How many triggers a scenario may have (C++ `TRIGGER_MAX`).
pub const TRIGGER_MAX: usize = 80;

/// What a trigger waits for, in the order of the original's `EventType`.
///
/// port: DEFINES.H EventType, TRIGGER.CPP EventText
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    None,
    /// The house moves into one of the trigger's cells, or captures its
    /// object.
    PlayerEntered,
    /// The player finds the object.
    Discovered,
    Attacked,
    Destroyed,
    /// Anything that happens to the object.
    Any,
    /// The player finds one of the house's objects.
    HouseDiscovered,
    UnitsDestroyed,
    BuildingsDestroyed,
    AllDestroyed,
    /// The house has at least this many credits.
    Credits,
    /// This many tenths of a minute have passed.
    Time,
    /// The house has lost at least this many buildings.
    NBuildingsDestroyed,
    /// The house has lost at least this many units.
    NUnitsDestroyed,
    NoFactories,
    EvacCivilian,
    /// The house has just built this kind of building.
    Build,
}

impl Event {
    /// Every event, with the name a scenario uses.
    pub const ALL: [(Event, &'static str); 17] = [
        (Event::None, "None"),
        (Event::PlayerEntered, "Player Enters"),
        (Event::Discovered, "Discovered"),
        (Event::Attacked, "Attacked"),
        (Event::Destroyed, "Destroyed"),
        (Event::Any, "Any"),
        (Event::HouseDiscovered, "House Discov."),
        (Event::UnitsDestroyed, "Units Destr."),
        (Event::BuildingsDestroyed, "Bldgs Destr."),
        (Event::AllDestroyed, "All Destr."),
        (Event::Credits, "Credits"),
        (Event::Time, "Time"),
        (Event::NBuildingsDestroyed, "# Bldgs Dstr."),
        (Event::NUnitsDestroyed, "# Units Dstr."),
        (Event::NoFactories, "No Factories"),
        (Event::EvacCivilian, "Civ. Evac."),
        (Event::Build, "Built It"),
    ];

    /// Case-insensitive; an unknown name is [`Event::None`].
    ///
    /// port: TRIGGER.CPP TriggerClass::Event_From_Name
    pub fn from_name(name: &str) -> Event {
        Self::ALL
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name))
            .map_or(Event::None, |&(e, _)| e)
    }

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    /// It happens to an object or a cell, so a trigger waiting for it has to
    /// be attached to some.
    ///
    /// port: TRIGGER.CPP TriggerClass::Event_Need_Object
    pub fn needs_object(self) -> bool {
        matches!(
            self,
            Event::PlayerEntered
                | Event::Discovered
                | Event::Attacked
                | Event::Destroyed
                | Event::Any
        )
    }

    /// It's about a house.
    ///
    /// port: TRIGGER.CPP TriggerClass::Event_Need_House
    pub fn needs_house(self) -> bool {
        self == Event::PlayerEntered || !(self.needs_object() || self == Event::None)
    }

    /// It comes with a number: how many, how much, or what was built.
    ///
    /// port: TRIGGER.CPP TriggerClass::Event_Need_Data
    pub fn needs_data(self) -> bool {
        matches!(
            self,
            Event::Credits
                | Event::Time
                | Event::NBuildingsDestroyed
                | Event::NUnitsDestroyed
                | Event::Build
        )
    }
}

/// What a trigger does, in the order of the original's `ActionType`.
///
/// port: TRIGGER.H TriggerClass::ActionType, TRIGGER.CPP ActionText
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Action {
    None,
    Win,
    Lose,
    /// The house starts building (C++ `ACTION_BEGIN_PRODUCTION`).
    Production,
    CreateTeam,
    DestroyTeam,
    /// Every computer soldier and vehicle hunts, leaving its team.
    AllHunt,
    Reinforcements,
    /// A flare at waypoint 25, the drop zone.
    DropZone,
    Airstrike,
    Nuke,
    Ion,
    DestroyXxxx,
    DestroyYyyy,
    DestroyZzzz,
    /// The house starts sending its autocreate teams.
    Autocreate,
    /// Win once the object is captured, lose once it is destroyed.
    WinLose,
    /// Winning waits until this trigger is gone.
    AllowWin,
}

impl Action {
    /// Every action, with the name a scenario uses.
    pub const ALL: [(Action, &'static str); 18] = [
        (Action::None, "None"),
        (Action::Win, "Win"),
        (Action::Lose, "Lose"),
        (Action::Production, "Production"),
        (Action::CreateTeam, "Create Team"),
        (Action::DestroyTeam, "Dstry Teams"),
        (Action::AllHunt, "All to Hunt"),
        (Action::Reinforcements, "Reinforce."),
        (Action::DropZone, "DZ at 'Z'"),
        (Action::Airstrike, "Airstrike"),
        (Action::Nuke, "Nuclear Missile"),
        (Action::Ion, "Ion Cannon"),
        (Action::DestroyXxxx, "Dstry Trig 'XXXX'"),
        (Action::DestroyYyyy, "Dstry Trig 'YYYY'"),
        (Action::DestroyZzzz, "Dstry Trig 'ZZZZ'"),
        (Action::Autocreate, "Autocreate"),
        (Action::WinLose, "Cap=Win/Des=Lose"),
        (Action::AllowWin, "Allow Win"),
    ];

    /// Case-insensitive; an unknown name is [`Action::None`].
    ///
    /// port: TRIGGER.CPP TriggerClass::Action_From_Name
    pub fn from_name(name: &str) -> Action {
        Self::ALL
            .iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name))
            .map_or(Action::None, |&(a, _)| a)
    }

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    /// It's done with a team.
    ///
    /// port: TRIGGER.CPP TriggerClass::Action_Need_Team
    pub fn needs_team(self) -> bool {
        matches!(
            self,
            Action::CreateTeam | Action::DestroyTeam | Action::Reinforcements
        )
    }

    /// The game does it (the special weapons and the air strike aren't
    /// ported yet).
    pub fn is_ported(self) -> bool {
        !matches!(self, Action::Airstrike | Action::Nuke | Action::Ion)
    }
}

/// Goes once sprung (C++ `VOLATILE`).
pub const VOLATILE: i32 = 0;
/// Goes once every object or cell it is attached to has sprung it (C++
/// `SEMIPERSISTANT`).
pub const SEMIPERSISTANT: i32 = 1;
/// Stays after springing (C++ `PERSISTANT`).
pub const PERSISTANT: i32 = 2;

/// The drop zone's waypoint, where the flare goes.
const WAYPT_DROP_ZONE: usize = 25;

/// port: TRIGGER.H TriggerClass
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Trigger {
    /// Its name, at most four characters.
    pub name: String,
    pub event: Event,
    pub action: Action,
    /// The house it is listed under, or whose entering cells springs it.
    pub house: Option<House>,
    /// The event's number: credits, tenths of a minute, losses, or a
    /// building type. A time trigger counts it down (C++ `Data`).
    pub data: i32,
    /// The number as read, for a repeating time trigger to start again
    /// from (C++ `DataCopy`).
    pub data_copy: i32,
    /// The team type its team actions use.
    pub team: Option<usize>,
    /// [`VOLATILE`], [`SEMIPERSISTANT`] or [`PERSISTANT`]; the scenario's
    /// number as read, so other values act as persistent (C++
    /// `IsPersistant`).
    pub persistence: i32,
    /// How many objects, cells and house lists hold it.
    pub attach_count: i32,
}

impl Trigger {
    /// port: TRIGGER.CPP TriggerClass::TriggerClass, TriggerClass::Set_Name
    pub fn new(name: &str) -> Self {
        Self {
            name: name.chars().take(4).collect(),
            event: Event::None,
            action: Action::None,
            house: None,
            data: 0,
            data_copy: 0,
            team: None,
            persistence: VOLATILE,
            attach_count: 0,
        }
    }
}

/// A line of the `[Triggers]` section, after the trigger's name:
/// `event,action,data,house,team,persistence`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerLine {
    pub event: Event,
    pub action: Action,
    pub data: i32,
    pub house: Option<House>,
    /// The team type's name, as it's written; `None` if it says `None` or
    /// nothing.
    pub team: Option<String>,
    pub persistence: i32,
}

impl TriggerLine {
    /// port: TRIGGER.CPP TriggerClass::Fill_In
    pub fn parse(value: &str) -> Self {
        let mut tokens = strtok(value, ",");
        Self {
            event: tokens.next().map_or(Event::None, Event::from_name),
            action: tokens.next().map_or(Action::None, Action::from_name),
            data: atoi(tokens.next().unwrap_or("")),
            house: tokens.next().and_then(House::from_name),
            team: tokens
                .next()
                .filter(|t| !t.eq_ignore_ascii_case("None"))
                .map(str::to_string),
            persistence: tokens.next().map_or(VOLATILE, atoi),
        }
    }

    /// The line as the original writes it.
    ///
    /// port: TRIGGER.CPP TriggerClass::Write_INI
    pub fn to_line(&self) -> String {
        format!(
            "{},{},{},{},{},{}",
            self.event.name(),
            self.action.name(),
            self.data,
            self.house.map_or("None", House::ini_name),
            self.team.as_deref().unwrap_or("None"),
            self.persistence
        )
    }
}

/// Reads the `[Triggers]` section, in file order:
/// `name=event,action,data,house,team,persistence`. Each trigger with a
/// house goes on that house's list. Read after the team types, which the
/// triggers name.
///
/// A "player enters" trigger without a house is given the player's; the
/// original reads the player from the house it was last told, which no
/// shipped scenario relies on.
///
/// port: TRIGGER.CPP TriggerClass::Read_INI, TriggerClass::Fill_In
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("Triggers") {
        let value = ini.string("Triggers", &key, 127).unwrap_or_default();
        let line = TriggerLine::parse(&value);
        let mut trigger = Trigger::new(&key);
        trigger.event = line.event;
        trigger.action = line.action;
        trigger.data = line.data;
        trigger.data_copy = line.data;
        trigger.house = line.house;
        if trigger.house.is_none() && trigger.event == Event::PlayerEntered {
            trigger.house = Some(world.scenario.player);
        }
        trigger.team = line.team.and_then(|name| world.team_type_named(&name));
        trigger.persistence = line.persistence;
        let house = trigger.house;
        let allow_win = trigger.action == Action::AllowWin;
        let Ok(id) = world.triggers.alloc(trigger) else {
            break;
        };
        if let Some(house) = house {
            if allow_win {
                world.houses[house as usize].blockage += 1;
            }
            world.house_triggers[house as usize].push(id);
            world.triggers[id].attach_count += 1;
        }
    }
}

/// Reads the `[CellTriggers]` section (`cell=trigger`); a cell keeps the
/// first trigger given it. Read with the map, after the triggers.
///
/// port: DISPLAY.CPP DisplayClass::Read_INI (the CellTriggers part)
pub fn read_cell_triggers(ini: &Profile, world: &mut World) {
    for key in ini.entries("CellTriggers") {
        let value = ini.string("CellTriggers", &key, 19).unwrap_or_default();
        let cell = atoi(&key);
        if cell <= 0 || cell as usize >= MAP_CELL_TOTAL || world.cells[cell as usize].is_trigger {
            continue;
        }
        if let Some(id) = world.trigger_named(&value) {
            world.cell_triggers[cell as usize] = Some(id);
            world.cells[cell as usize].is_trigger = true;
            world.triggers[id].attach_count += 1;
        }
    }
}

/// Reads the `[Waypoints]` section: numbered cells the triggers and teams
/// refer to, -1 for none. Without a home waypoint (26), it is the map's
/// top-left cell.
///
/// port: DISPLAY.CPP DisplayClass::Read_INI (the Waypoints part)
pub fn read_waypoints(ini: &Profile, world: &mut World) {
    for (i, waypoint) in world.waypoints.iter_mut().enumerate() {
        *waypoint = ini.int("Waypoints", &i.to_string(), -1);
    }
    if world.waypoints[WAYPT_HOME] == -1 {
        world.waypoints[WAYPT_HOME] = world.bounds.y * 64 + world.bounds.x;
    }
}

/// The Remaster's fixes to single Nod scenarios, made once they have
/// loaded: rock where units could slip through in 7A and 10B; in 9A and
/// 13C, the air strike trigger goes with GDI's communications centre; in
/// 13B, the "prod" trigger on four cells (which never springs, as those
/// cells aren't marked as holding a trigger), and the repeating air
/// strike made persistent.
///
/// port: INI.CPP Read_Scenario_Ini (the special cases)
pub fn remaster_fixups(world: &mut World) {
    let rock = |world: &mut World, cell: usize| {
        world.cells[cell].override_land = Some(td_data::LandType::Rock);
        world.cells[cell].recalc_attributes();
    };
    let radar_trigger = |world: &mut World, name: &str, untriggered: bool| {
        let radar = world
            .buildings
            .iter()
            .find(|(_, b)| {
                b.house == House::Good
                    && b.class().name == "HQ"
                    && (!untriggered || b.trigger.is_none())
            })
            .map(|(id, _)| id);
        if let Some(id) = radar {
            let trigger = world.attach_trigger(name);
            world.buildings[id].trigger = trigger;
        }
    };
    let scenario = world.scenario;
    if scenario.is_named("scb07ea") {
        rock(world, 2795);
    }
    if scenario.is_named("scb09ea") {
        radar_trigger(world, "dely", false);
    }
    if scenario.is_named("scb10eb") {
        rock(world, 2015);
    }
    if scenario.is_named("scb13eb") {
        let mut prod = Trigger::new("prod");
        prod.event = Event::PlayerEntered;
        prod.action = Action::Production;
        prod.house = Some(House::Bad);
        if let Ok(id) = world.triggers.alloc(prod) {
            for cell in [276, 340, 404, 468] {
                world.cell_triggers[cell] = Some(id);
                world.triggers[id].attach_count += 1;
            }
        }
        if let Some(id) = world.trigger_named("xxxx") {
            world.triggers[id].persistence = PERSISTANT;
        }
    }
    if scenario.is_named("scb13ec") {
        radar_trigger(world, "delx", true);
    }
}

/// The home waypoint: where the view starts.
pub const WAYPT_HOME: usize = 26;
/// How many waypoints a scenario has (C++ `WAYPT_COUNT`): 26 lettered, home,
/// and the reinforcement point.
pub const WAYPT_COUNT: usize = 28;
/// The waypoint where air reinforcements arrive (C++ `WAYPT_REINF`).
pub const WAYPT_REINF: usize = 27;

/// What sprang a trigger: an object, a cell, or a house.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Source {
    Object(ObjectRef),
    Cell(CellNumber),
    House,
}

impl World {
    /// The trigger with this name (case-insensitive), if any; a name of
    /// five or more characters never matches.
    ///
    /// port: TRIGGER.CPP TriggerClass::As_Pointer
    pub fn trigger_named(&self, name: &str) -> Option<usize> {
        self.triggers
            .iter()
            .find(|(_, t)| t.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| id)
    }

    /// The trigger named, for an object to hold: it counts one more
    /// attachment.
    pub(crate) fn attach_trigger(&mut self, name: &str) -> Option<usize> {
        let id = self.trigger_named(name)?;
        self.triggers[id].attach_count += 1;
        Some(id)
    }

    /// The trigger attached to an object.
    pub(crate) fn trigger_of(&self, object: ObjectRef) -> Option<usize> {
        match object {
            ObjectRef::Unit(i) => self.units[i].trigger,
            ObjectRef::Infantry(i) => self.infantry[i].trigger,
            ObjectRef::Building(i) => self.buildings[i].trigger,
            ObjectRef::Terrain(i) => self.terrains[i].trigger,
            _ => None,
        }
    }

    fn set_trigger_of(&mut self, object: ObjectRef, trigger: Option<usize>) {
        match object {
            ObjectRef::Unit(i) => self.units[i].trigger = trigger,
            ObjectRef::Infantry(i) => self.infantry[i].trigger = trigger,
            ObjectRef::Building(i) => self.buildings[i].trigger = trigger,
            ObjectRef::Terrain(i) => self.terrains[i].trigger = trigger,
            _ => {}
        }
    }

    /// Springs the trigger attached to `object` with `event`, if it has one.
    pub(crate) fn spring_object_trigger(&mut self, object: ObjectRef, event: Event) {
        if let Some(id) = self.trigger_of(object) {
            self.spring(id, event, Source::Object(object), 0);
        }
    }

    /// The trigger in the cell, unless a semi-persistent one has been
    /// sprung there already.
    ///
    /// port: CELL.CPP CellClass::Get_Trigger
    pub(crate) fn cell_trigger(&self, cell: CellNumber) -> Option<usize> {
        let cell = usize::from(cell);
        if self.cells[cell].is_trigger {
            self.cell_triggers[cell]
        } else {
            None
        }
    }

    /// Springs a cell's trigger: an object of `house` has moved into it.
    pub(crate) fn spring_cell_trigger(&mut self, cell: CellNumber, house: House) {
        if let Some(id) = self.cell_trigger(cell)
            && self.triggers[id].house == Some(house)
        {
            self.spring(id, Event::PlayerEntered, Source::Cell(cell), 0);
        }
    }

    /// Springs trigger `id` from its house's list, with the event's number.
    /// Returns whether the event was the trigger's.
    pub(crate) fn spring_house_trigger(
        &mut self,
        id: usize,
        event: Event,
        house: House,
        data: i32,
    ) -> bool {
        let t = &self.triggers[id];
        if event != t.event || Some(house) != t.house {
            return false;
        }
        match t.event {
            Event::Credits | Event::NBuildingsDestroyed | Event::NUnitsDestroyed
                if data < t.data =>
            {
                return false;
            }
            Event::Build if data != t.data => return false,
            _ => {}
        }
        self.spring(id, event, Source::House, data)
    }

    /// Springs a trigger: if the event is its event, it counts down (time),
    /// detaches (semi-persistent), and acts; a volatile trigger that acted
    /// goes. Returns whether the event was the trigger's.
    ///
    /// The three versions in the original differ in which event matches
    /// (only an object's trigger answers to any event) and in a few
    /// actions: a cell's trigger alerts every house and starts the other
    /// side's production; only an object's can win or lose by capture or
    /// destruction; a house's lets winning go ahead.
    ///
    /// port: TRIGGER.CPP TriggerClass::Spring (all three)
    fn spring(&mut self, id: usize, event: Event, source: Source, _data: i32) -> bool {
        let t = &self.triggers[id];
        let matches = match source {
            Source::Object(_) => event == t.event || t.event == Event::Any,
            Source::Cell(_) | Source::House => event == t.event,
        };
        if !matches {
            return false;
        }
        if t.event == Event::Time {
            let t = &mut self.triggers[id];
            t.data -= 1;
            if t.data > 0 {
                return false;
            }
            t.data = t.data_copy;
        }
        if self.triggers[id].persistence == SEMIPERSISTANT {
            match source {
                Source::Object(object) => self.set_trigger_of(object, None),
                Source::Cell(cell) => self.cells[usize::from(cell)].is_trigger = false,
                Source::House => {}
            }
            if !matches!(source, Source::House) {
                let t = &mut self.triggers[id];
                t.attach_count -= 1;
                if t.attach_count > 0 {
                    return false;
                }
                t.persistence = VOLATILE;
            }
        }

        let t = &self.triggers[id];
        let (action, house, team) = (t.action, t.house, t.team);
        let player = self.scenario.player;
        let mut success = true;
        match action {
            Action::Nuke | Action::Ion => {
                debug_assert!(false, "the special weapons aren't ported");
            }
            Action::Airstrike => {
                debug_assert!(false, "the air strike isn't ported");
            }
            Action::WinLose => match source {
                Source::Object(_) => match event {
                    Event::Destroyed => {
                        let p = &self.houses[player as usize];
                        if !p.is_to_win || p.blockage > 0 {
                            self.flag_to_lose(player);
                        }
                    }
                    Event::PlayerEntered => {
                        if !self.houses[player as usize].is_to_lose {
                            self.flag_to_win(player);
                        }
                    }
                    _ => success = false,
                },
                // The other versions don't know this action.
                Source::Cell(_) | Source::House => {}
            },
            Action::DestroyXxxx => self.destroy_trigger_named("XXXX"),
            Action::DestroyYyyy => self.destroy_trigger_named("YYYY"),
            Action::DestroyZzzz => self.destroy_trigger_named("ZZZZ"),
            Action::DropZone => {
                let cell = self.waypoints[WAYPT_DROP_ZONE];
                self.create_anim(
                    crate::anim::ANIM_LZ_SMOKE,
                    crate::coord::cell_coord(cell as CellNumber),
                    0,
                    1,
                );
            }
            Action::None | Action::AllowWin => {}
            Action::Win => self.flag_to_win(player),
            Action::Lose => self.flag_to_lose(player),
            Action::Production => match source {
                // A cell's trigger starts the player's enemy.
                Source::Cell(_) => {
                    let other = if player == House::Good {
                        House::Bad
                    } else {
                        House::Good
                    };
                    self.houses[other as usize].is_started = true;
                }
                _ => {
                    if let Some(house) = house {
                        self.houses[house as usize].is_started = true;
                    }
                }
            },
            Action::Autocreate => match source {
                Source::Object(object) => {
                    if let Some(owner) = self.owner_of(object) {
                        self.houses[owner as usize].is_alerted = true;
                    }
                }
                Source::Cell(_) => {
                    for h in self.houses.iter_mut() {
                        h.is_alerted = true;
                    }
                }
                Source::House => {
                    if let Some(house) = house {
                        self.houses[house as usize].is_alerted = true;
                    }
                }
            },
            Action::CreateTeam => {
                if let Some(team) = team {
                    self.scenario_init += 1;
                    self.create_one_of(team);
                    self.scenario_init -= 1;
                }
            }
            Action::DestroyTeam => {
                if let Some(team) = team {
                    self.destroy_all_of(team);
                }
            }
            Action::Reinforcements => {
                if let Some(team) = team {
                    success = self.do_reinforcements(team);
                }
            }
            Action::AllHunt => self.do_all_to_hunt(),
        }
        // A time trigger that failed tries again next time.
        if !success
            && self
                .triggers
                .get(id)
                .is_some_and(|t| t.event == Event::Time)
        {
            self.triggers[id].data = 1;
        }
        if success
            && self
                .triggers
                .get(id)
                .is_some_and(|t| t.persistence == VOLATILE)
        {
            self.remove_trigger(id);
        }
        true
    }

    /// Removes the named trigger, then runs its destructor a second time, as
    /// the original deletes it twice (the second free does nothing, but an
    /// "allow win" trigger lowers the house's blockage again).
    ///
    /// port: TRIGGER.CPP TriggerClass::Spring (ACTION_DESTROY_XXXX and kin)
    fn destroy_trigger_named(&mut self, name: &str) {
        if let Some(id) = self.trigger_named(name) {
            let (house, action) = (self.triggers[id].house, self.triggers[id].action);
            self.remove_trigger(id);
            self.trigger_destructor(house, action);
        }
    }

    /// Detaches a trigger from every cell, object and house list, and
    /// deletes it.
    ///
    /// Aircraft keep a removed trigger, as in the original, which never
    /// clears theirs; none of the scenarios gives an aircraft one.
    ///
    /// port: TRIGGER.CPP TriggerClass::Remove
    pub(crate) fn remove_trigger(&mut self, id: usize) {
        for cell in 0..MAP_CELL_TOTAL {
            if self.cells[cell].is_trigger && self.cell_triggers[cell] == Some(id) {
                self.cells[cell].is_trigger = false;
                self.cell_triggers[cell] = None;
            }
        }
        for s in self.infantry.ids().to_vec() {
            if self.infantry[s].trigger == Some(id) {
                self.infantry[s].trigger = None;
            }
        }
        for b in self.buildings.ids().to_vec() {
            if self.buildings[b].trigger == Some(id) {
                self.buildings[b].trigger = None;
            }
        }
        for u in self.units.ids().to_vec() {
            if self.units[u].trigger == Some(id) {
                self.units[u].trigger = None;
            }
        }
        for t in self.terrains.ids().to_vec() {
            if self.terrains[t].trigger == Some(id) {
                self.terrains[t].trigger = None;
            }
        }
        for list in self.house_triggers.iter_mut() {
            if let Some(at) = list.iter().position(|&t| t == id) {
                list.remove(at);
            }
        }
        let (house, action) = (self.triggers[id].house, self.triggers[id].action);
        self.triggers.free(id);
        self.trigger_destructor(house, action);
    }

    /// An "allow win" trigger going lowers its house's blockage, and puts
    /// off the end four seconds.
    ///
    /// port: TRIGGER.CPP TriggerClass::~TriggerClass
    fn trigger_destructor(&mut self, house: Option<House>, action: Action) {
        if let Some(house) = house
            && action == Action::AllowWin
        {
            let h = &mut self.houses[house as usize];
            if h.blockage != 0 {
                h.blockage -= 1;
            }
            h.borrowed_time = Countdown::new(self.frame, crate::logic::TICKS_PER_SECOND * 4);
        }
    }

    /// Every computer soldier and vehicle on the ground hunts, leaving its
    /// team.
    ///
    /// port: TRIGGER.CPP Do_All_To_Hunt
    fn do_all_to_hunt(&mut self) {
        for u in self.units.ids().to_vec() {
            let unit = &self.units[u];
            if !self.is_human(unit.house) && unit.foot.is_down && !unit.is_in_limbo {
                self.leave_team(ObjectRef::Unit(u));
                self.assign_mission(ObjectRef::Unit(u), Mission::Hunt);
            }
        }
        for s in self.infantry.ids().to_vec() {
            let soldier = &self.infantry[s];
            if !self.is_human(soldier.house) && soldier.foot.is_down {
                self.leave_team(ObjectRef::Infantry(s));
                self.assign_mission(ObjectRef::Infantry(s), Mission::Hunt);
            }
        }
    }

    /// The house is to win in a moment, unless it is already winning,
    /// losing or dying.
    ///
    /// port: HOUSE.CPP HouseClass::Flag_To_Win
    pub(crate) fn flag_to_win(&mut self, house: House) {
        let frame = self.frame;
        let h = &mut self.houses[house as usize];
        if !h.is_to_win && !h.is_to_die && !h.is_to_lose {
            h.is_to_win = true;
            h.borrowed_time = Countdown::new(frame, crate::logic::TICKS_PER_SECOND);
        }
    }

    /// The house is to lose in a moment, unless it is already losing or
    /// dying; it stops winning.
    ///
    /// port: HOUSE.CPP HouseClass::Flag_To_Lose
    pub(crate) fn flag_to_lose(&mut self, house: House) {
        let frame = self.frame;
        let h = &mut self.houses[house as usize];
        h.is_to_win = false;
        if !h.is_to_die && !h.is_to_lose {
            h.is_to_lose = true;
            h.borrowed_time = Countdown::new(frame, crate::logic::TICKS_PER_SECOND);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_case_insensitively() {
        assert_eq!(Event::from_name("player enters"), Event::PlayerEntered);
        assert_eq!(Event::from_name("# Units Dstr."), Event::NUnitsDestroyed);
        assert_eq!(Event::from_name("nonsense"), Event::None);
        assert_eq!(Action::from_name("DZ at 'Z'"), Action::DropZone);
        assert_eq!(Action::from_name("Dstry Trig 'XXXX'"), Action::DestroyXxxx);
        assert_eq!(Action::from_name(""), Action::None);
    }

    #[test]
    fn trigger_names_keep_four_characters() {
        assert_eq!(Trigger::new("atk10").name, "atk1");
    }
}
