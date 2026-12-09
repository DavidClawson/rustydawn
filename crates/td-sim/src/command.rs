//! Player commands, and the events they turn into.
//!
//! A [`Command`] is what the player does: select an object, clear the
//! selection, or give the selected objects an order. They are the requests the
//! Remaster's interface makes of the game DLL (`CNC_Select_Object`,
//! `CNC_Handle_Unit_Request`, ...), so the oracle can replay a command log
//! through the real game one call per command. A command takes effect between
//! ticks. Orders become [`Event`]s, queued with the current frame and carried
//! out at the end of the next tick's logic, as the original does with its
//! `OutList` and `Queue_AI`.
//!
//! A [`CommandLog`] is a text file with one command per line, each line
//! starting with the number of ticks already run when the command is given:
//!
//! ```text
//! # Tank 0 guards the area it stands in.
//! 30 select unit 0
//! 30 guard
//! ```
//!
//! port: DLLInterface.cpp (CNC_Select_Object, CNC_Clear_Object_Selection,
//! CNC_Handle_Unit_Request and the DLLExportClass functions behind them),
//! EVENT.CPP EventClass::Execute, QUEUE.CPP Queue_AI_Normal

use std::fmt;

use td_data::WEAPON_NONE;

use crate::layer::ObjectRef;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// Something the player does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Adds one of the player's objects to the selection
    /// (`CNC_Select_Object`).
    Select(ObjectRef),
    /// Empties the selection (`CNC_Clear_Object_Selection`).
    ClearSelection,
    /// The selection guards: units the area they stand in, buildings their
    /// spot (`INPUT_UNIT_GUARD_MODE`).
    Guard,
    /// The selection stops whatever it is doing (`INPUT_UNIT_STOP`).
    Stop,
    /// The selection scatters (`INPUT_UNIT_SCATTER`).
    Scatter,
}

/// An order on its way to an object.
///
/// port: EVENT.H EventClass (the single-player orders)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A new mission, with what to attack and where to go (`MEGAMISSION`).
    MegaMission {
        whom: ObjectRef,
        mission: Mission,
        target: Option<Target>,
        destination: Option<Target>,
    },
    /// Stop and go idle (`IDLE`).
    Idle(ObjectRef),
    /// Get out of the way (`SCATTER`).
    Scatter(ObjectRef),
}

impl World {
    /// Carries out a command given between ticks.
    pub fn command(&mut self, command: Command) {
        match command {
            Command::Select(object) => {
                self.select_object(object);
            }
            Command::ClearSelection => self.selection.clear(),
            Command::Guard => {
                for object in self.selection.clone() {
                    if self.can_player_fire(object) {
                        let mission = if self.can_player_move(object) {
                            Mission::GuardArea
                        } else {
                            Mission::Guard
                        };
                        self.queue_event(Event::MegaMission {
                            whom: object,
                            mission,
                            target: None,
                            destination: None,
                        });
                    }
                }
            }
            Command::Stop => {
                for object in self.selection.clone() {
                    let building = matches!(object, ObjectRef::Building(_));
                    if self.can_player_move(object) || (self.can_player_fire(object) && !building) {
                        self.queue_event(Event::Idle(object));
                    }
                }
            }
            Command::Scatter => {
                for object in self.selection.clone() {
                    if self.can_player_move(object) {
                        self.queue_event(Event::Scatter(object));
                    }
                }
            }
        }
    }

    fn queue_event(&mut self, event: Event) {
        self.out_list.push((self.frame, event));
    }

    /// Selects one of the player's objects. The first selection of the game
    /// draws a voice reply, which is only sound but moves `Sim_Random`; after
    /// that the DLL leaves voices off. Returns whether the object is the
    /// player's.
    ///
    /// Not ported yet: loaned transports (which can't be selected) and
    /// building placement mode.
    ///
    /// port: DLLInterface.cpp CNC_Select_Object, TECHNO.CPP TechnoClass::Select,
    /// OBJECT.CPP ObjectClass::Select, each class's Response_Select
    pub fn select_object(&mut self, object: ObjectRef) -> bool {
        if matches!(object, ObjectRef::Terrain(_))
            || !self.exists(object)
            || self.owner_of(object) != Some(self.scenario.player)
        {
            return false;
        }
        if self.selection.contains(&object) {
            return true;
        }
        let selectable = match object {
            ObjectRef::Unit(i) => self.units[i].class().is_selectable,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().is_selectable,
            ObjectRef::Building(i) => self.buildings[i].class().is_selectable,
            ObjectRef::Infantry(_) => true,
            ObjectRef::Terrain(_) => false,
        };
        if selectable {
            self.selection.push(object);
            if self.allow_voice {
                self.response_select(object);
            }
        }
        self.allow_voice = false;
        true
    }

    /// The voice reply to being selected: only its random pick is kept.
    ///
    /// port: UNIT.CPP, INFANTRY.CPP, AIRCRAFT.CPP Response_Select
    fn response_select(&mut self, object: ObjectRef) {
        let replies = match object {
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => 6,
            ObjectRef::Infantry(i) => {
                let class = self.infantry[i].class();
                match class.name {
                    "RMBO" => 3,
                    "MOEBIUS" => 4,
                    _ if class.is_civilian => 0,
                    _ => 7,
                }
            }
            ObjectRef::Building(_) | ObjectRef::Terrain(_) => 0,
        };
        if replies > 0 {
            self.sim_random.irandom(0, replies - 1);
        }
    }

    /// Whether the player may give the object an attack order: it's a human
    /// house's and armed.
    ///
    /// port: TECHNO.CPP TechnoClass::Can_Player_Fire
    fn can_player_fire(&self, object: ObjectRef) -> bool {
        let primary = match object {
            ObjectRef::Unit(i) => self.units[i].class().primary,
            ObjectRef::Infantry(i) => self.infantry[i].class().primary,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().primary,
            ObjectRef::Building(i) => self.buildings[i].class().primary,
            ObjectRef::Terrain(_) => return false,
        };
        self.owner_of(object)
            .is_some_and(|house| self.is_human(house))
            && primary != WEAPON_NONE
    }

    /// Whether the player may give the object a move order: it's the player's,
    /// and not a gunboat or hovercraft. Buildings never move (the construction
    /// yard's redeploy is a special rule that isn't ported).
    ///
    /// port: TECHNO.CPP TechnoClass::Can_Player_Move, UNIT.CPP
    /// UnitClass::Can_Player_Move, BUILDING.CPP BuildingClass::Can_Player_Move
    fn can_player_move(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => {
                let unit = &self.units[i];
                unit.house == self.scenario.player && !matches!(unit.class().name, "BOAT" | "LST")
            }
            ObjectRef::Infantry(i) => self.infantry[i].house == self.scenario.player,
            ObjectRef::Aircraft(i) => self.aircraft[i].house == self.scenario.player,
            ObjectRef::Building(_) | ObjectRef::Terrain(_) => false,
        }
    }

    /// Carries out the queued orders: those given before this tick, after its
    /// logic.
    ///
    /// port: QUEUE.CPP Queue_AI_Normal, Execute_DoList (GAME_NORMAL)
    pub(crate) fn queue_ai(&mut self) {
        let frame = self.frame;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.out_list)
            .into_iter()
            .partition(|(f, _)| *f <= frame);
        self.out_list = later;
        for (_, event) in due {
            self.execute(event);
        }
    }

    /// Not ported yet: breaking radio contact and leaving a team (neither of
    /// which a player's unit has yet), the flash of a clicked target, entering
    /// a refinery, and scattering (which comes with movement).
    ///
    /// port: EVENT.CPP EventClass::Execute
    fn execute(&mut self, event: Event) {
        match event {
            Event::MegaMission {
                whom,
                mission,
                target,
                destination,
            } => {
                if !self.exists(whom) || matches!(whom, ObjectRef::Terrain(_)) {
                    return;
                }
                self.assign_mission(whom, mission);
                let foot = matches!(
                    whom,
                    ObjectRef::Infantry(_) | ObjectRef::Unit(_) | ObjectRef::Aircraft(_)
                );
                if mission == Mission::GuardArea && foot {
                    self.set_archive_target(whom, target);
                    self.assign_target(whom, None);
                    self.assign_destination(whom, target);
                } else {
                    self.assign_target(whom, target);
                    self.assign_destination(whom, destination);
                }
            }
            Event::Idle(whom) => {
                if !self.exists(whom) {
                    return;
                }
                self.assign_destination(whom, None);
                self.assign_target(whom, None);
                self.enter_idle_mode(whom);
            }
            Event::Scatter(_) => {
                // Not ported yet: Scatter.
            }
        }
    }

    fn exists(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => self.units.get(i).is_some(),
            ObjectRef::Infantry(i) => self.infantry.get(i).is_some(),
            ObjectRef::Aircraft(i) => self.aircraft.get(i).is_some(),
            ObjectRef::Building(i) => self.buildings.get(i).is_some(),
            ObjectRef::Terrain(i) => self.terrains.get(i).is_some(),
        }
    }

    pub(crate) fn assign_mission(&mut self, object: ObjectRef, mission: Mission) {
        if let Some(missions) = self.missions_mut(object) {
            missions.assign(mission);
        }
    }

    /// Only clearing the target is ported: aiming at something comes with
    /// combat. Buildings don't keep a target yet.
    ///
    /// port: TECHNO.CPP TechnoClass::Assign_Target
    pub(crate) fn assign_target(&mut self, object: ObjectRef, target: Option<Target>) {
        debug_assert!(target.is_none(), "targets come with combat");
        match object {
            ObjectRef::Unit(i) => self.units[i].tar_com = target,
            ObjectRef::Infantry(i) => self.infantry[i].tar_com = target,
            ObjectRef::Aircraft(i) => self.aircraft[i].tar_com = target,
            ObjectRef::Building(_) | ObjectRef::Terrain(_) => {}
        }
    }

    /// Sets where the object is heading. Its side effects (a soldier getting
    /// up, a harvester docking, ...) come with movement.
    ///
    /// port: FOOT.CPP FootClass::Assign_Destination
    pub(crate) fn assign_destination(&mut self, object: ObjectRef, target: Option<Target>) {
        match object {
            ObjectRef::Unit(i) => self.units[i].nav_com = target,
            ObjectRef::Infantry(i) => self.infantry[i].nav_com = target,
            ObjectRef::Aircraft(i) => self.aircraft[i].nav_com = target,
            ObjectRef::Building(_) | ObjectRef::Terrain(_) => {}
        }
    }

    fn set_archive_target(&mut self, object: ObjectRef, target: Option<Target>) {
        match object {
            ObjectRef::Unit(i) => self.units[i].archive_target = target,
            ObjectRef::Infantry(i) => self.infantry[i].archive_target = target,
            ObjectRef::Aircraft(i) => self.aircraft[i].archive_target = target,
            ObjectRef::Building(_) | ObjectRef::Terrain(_) => {}
        }
    }

    /// Picks the mission an object falls back to with nothing to do.
    ///
    /// Not ported yet: aircraft (which land, or fly home) and buildings.
    ///
    /// port: each class's Enter_Idle_Mode
    fn enter_idle_mode(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Unit(i) => self.unit_enter_idle_mode(i, false),
            ObjectRef::Infantry(_) => self.assign_mission(object, Mission::Guard),
            ObjectRef::Aircraft(_) | ObjectRef::Building(_) | ObjectRef::Terrain(_) => {}
        }
    }
}

/// The commands for a whole game, by tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandLog {
    /// `(ticks run, command)`, in the order given.
    pub entries: Vec<(u32, Command)>,
}

impl CommandLog {
    /// Reads the text format. Blank lines and lines starting with `#` are
    /// skipped; ticks must not go backwards.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut entries = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fail = |why: &str| format!("line {}: {why}: {line}", number + 1);
            let mut words = line.split_whitespace();
            let tick: u32 = words
                .next()
                .and_then(|w| w.parse().ok())
                .ok_or_else(|| fail("expected a tick number"))?;
            if entries.last().is_some_and(|(last, _)| tick < *last) {
                return Err(fail("ticks go backwards"));
            }
            let verb = words.next().ok_or_else(|| fail("expected a command"))?;
            let command = match verb {
                "select" => {
                    let kind = words
                        .next()
                        .ok_or_else(|| fail("expected an object kind"))?;
                    let id: usize = words
                        .next()
                        .and_then(|w| w.parse().ok())
                        .ok_or_else(|| fail("expected an object number"))?;
                    let object = match kind {
                        "infantry" => ObjectRef::Infantry(id),
                        "unit" => ObjectRef::Unit(id),
                        "aircraft" => ObjectRef::Aircraft(id),
                        "building" => ObjectRef::Building(id),
                        _ => return Err(fail("unknown object kind")),
                    };
                    Command::Select(object)
                }
                "clear" => Command::ClearSelection,
                "guard" => Command::Guard,
                "stop" => Command::Stop,
                "scatter" => Command::Scatter,
                _ => return Err(fail("unknown command")),
            };
            if words.next().is_some() {
                return Err(fail("unexpected words after the command"));
            }
            entries.push((tick, command));
        }
        Ok(Self { entries })
    }

    /// The commands given after `tick` ticks have run.
    pub fn at(&self, tick: u32) -> Vec<Command> {
        self.entries
            .iter()
            .filter(|(t, _)| *t == tick)
            .map(|(_, c)| *c)
            .collect()
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Command::Select(object) => {
                let (kind, id) = match object {
                    ObjectRef::Infantry(i) => ("infantry", i),
                    ObjectRef::Unit(i) => ("unit", i),
                    ObjectRef::Aircraft(i) => ("aircraft", i),
                    ObjectRef::Building(i) => ("building", i),
                    ObjectRef::Terrain(i) => ("terrain", i),
                };
                write!(f, "select {kind} {id}")
            }
            Command::ClearSelection => f.write_str("clear"),
            Command::Guard => f.write_str("guard"),
            Command::Stop => f.write_str("stop"),
            Command::Scatter => f.write_str("scatter"),
        }
    }
}

impl fmt::Display for CommandLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (tick, command) in &self.entries {
            writeln!(f, "{tick} {command}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::Theater;
    use td_formats::Profile;

    fn orders_map() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n1=BadGuy,LTNK,256,2730,0,Guard,None\r\n\
              [INFANTRY]\r\n0=GoodGuy,C2,256,1310,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("ORDERS", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn only_the_first_selection_speaks() {
        let mut world = orders_map();
        assert!(!world.select_object(ObjectRef::Unit(1)), "not the player's");
        assert!(world.select_object(ObjectRef::Unit(0)));
        assert_eq!(world.sim_random.index(), 1);
        world.command(Command::ClearSelection);
        world.command(Command::Select(ObjectRef::Unit(0)));
        assert_eq!(world.sim_random.index(), 1);
        assert_eq!(world.selection, [ObjectRef::Unit(0)]);
    }

    #[test]
    fn guard_orders_wait_for_the_end_of_the_next_tick() {
        let mut world = orders_map();
        world.tick(&[Command::Select(ObjectRef::Unit(0)), Command::Guard]);
        let tank = &world.units[0];
        assert_eq!(tank.missions.queued, Some(Mission::GuardArea));
        world.tick(&[]);
        world.tick(&[]);
        let tank = &world.units[0];
        assert_eq!(tank.missions.current, Some(Mission::GuardArea));
        // Its post is the cell it stands in.
        assert_eq!(tank.archive_target, Some(Target::Cell(1300)));
    }

    #[test]
    fn unarmed_soldiers_cannot_guard_but_can_stop() {
        let mut world = orders_map();
        world.command(Command::Select(ObjectRef::Infantry(0)));
        world.command(Command::Guard);
        assert!(world.out_list.is_empty());
        world.command(Command::Stop);
        assert_eq!(world.out_list, [(0, Event::Idle(ObjectRef::Infantry(0)))]);
    }

    #[test]
    fn logs_round_trip() {
        let text = "# a comment\n\n30 select unit 0\n30 select infantry 4\n30 guard\n60 stop\n61 clear\n90 scatter\n";
        let log = CommandLog::parse(text).unwrap();
        assert_eq!(log.entries.len(), 6);
        assert_eq!(log.at(30)[1], Command::Select(ObjectRef::Infantry(4)));
        assert_eq!(CommandLog::parse(&log.to_string()).unwrap(), log);
    }

    #[test]
    fn bad_lines_are_refused() {
        for bad in [
            "x guard",
            "30 dance",
            "30 select tree 1",
            "30 select unit",
            "30 guard now",
            "30 stop\n29 stop",
        ] {
            assert!(CommandLog::parse(bad).is_err(), "{bad}");
        }
    }
}
