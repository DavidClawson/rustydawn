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
//! # Soldier 2 walks to cell 1428.
//! 60 clear
//! 60 select infantry 2
//! 60 move 1428
//! ```
//!
//! port: DLLInterface.cpp (CNC_Select_Object, CNC_Clear_Object_Selection,
//! CNC_Handle_Unit_Request and the DLLExportClass functions behind them),
//! EVENT.CPP EventClass::Execute, QUEUE.CPP Queue_AI_Normal

use std::fmt;

use td_data::WEAPON_NONE;

use crate::anim::ANIM_MOVE_FLASH;
use crate::coord::{Coordinate, cell_coord, coord_cell};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL};
use crate::mission::Mission;
use crate::path::MoveType;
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
    /// A left click on the middle of a cell, which sends the selection there
    /// (`INPUT_REQUEST_COMMAND_AT_POSITION`). Clicking on an object, to select
    /// or attack it, isn't ported.
    Move(CellNumber),
    /// A left click on the one selected object itself: an MCV unfolds into
    /// a construction yard, a loaded transport lets its passengers out
    /// (`INPUT_REQUEST_COMMAND_AT_POSITION` on the object, `ACTION_SELF`).
    Deploy,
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
    /// An animation to show, such as the flash where a move order lands
    /// (`ANIMATION`).
    Animation {
        anim: i8,
        owner: House,
        coord: Coordinate,
    },
}

/// What a click would have a selected object do.
///
/// port: DEFINES.H ActionType (the ones ported)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    /// Go there.
    Move,
    /// Go as near as it can: the cell itself is blocked.
    NoMove,
    /// Harvest the Tiberium there.
    Harvest,
}

impl Action {
    /// Lower is preferred when choosing which selected object's action the
    /// click means.
    ///
    /// port: DISPLAY.CPP _priority_actions, get_action_priority
    fn priority(self) -> usize {
        match self {
            Action::Move => 5,
            Action::None | Action::NoMove | Action::Harvest => usize::MAX,
        }
    }
}

impl World {
    /// Carries out a command given between ticks.
    pub fn command(&mut self, command: Command) {
        match command {
            Command::Select(object) => {
                self.select_object(object);
            }
            Command::ClearSelection => {
                // Unselected, each spills less: its overlap is marked again.
                for object in std::mem::take(&mut self.selection) {
                    self.mark_overlap_down(object);
                }
            }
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
            Command::Move(cell) => self.click_cell(cell),
            Command::Deploy => self.click_self(),
        }
    }

    /// A left click on open ground: if the selection can do something there,
    /// each selected object does what it can, and the first to act answers.
    ///
    /// port: DISPLAY.CPP TacticalClass::Action (no object under the cursor),
    /// Best_Object_With_Action, DisplayClass::Mouse_Left_Release
    fn click_cell(&mut self, cell: CellNumber) {
        let Some(&first) = self.selection.first() else {
            return;
        };
        // The best action among the selected kinds of object, each kind asked
        // once, in selection order.
        let mut best = first;
        let mut best_priority = usize::MAX;
        let mut checked = Vec::new();
        for &object in &self.selection {
            let kind = self.type_key(object);
            if checked.contains(&kind) {
                continue;
            }
            checked.push(kind);
            let priority = self.what_action(object, cell).priority();
            if priority < best_priority {
                best_priority = priority;
                best = object;
                if priority == 0 {
                    break;
                }
            }
        }
        if self.what_action(best, cell) == Action::None {
            return;
        }
        // The click is on the cell's middle pixel, which is its centre.
        let coord = cell_coord(cell);
        self.allow_voice = true;
        for object in self.selection.clone() {
            let action = self.what_action(object, cell);
            self.active_click_with(object, action, cell, coord);
            if action != Action::None {
                self.allow_voice = false;
            }
        }
        self.allow_voice = true;
    }

    /// A left click on the only selected object: if it is one of the
    /// player's vehicles that can unload (an MCV with room to unfold, or a
    /// transport with passengers), it is told to.
    ///
    /// Not ported: the "can't deploy here" voice, and a landed transport
    /// helicopter unloading.
    ///
    /// port: TECHNO.CPP TechnoClass::What_Action (OBJECT, ACTION_SELF),
    /// UNIT.CPP UnitClass::What_Action (OBJECT), UnitClass::Active_Click_With
    /// (OBJECT), FOOT.CPP FootClass::Active_Click_With (OBJECT)
    fn click_self(&mut self) {
        let [object] = self.selection[..] else {
            return;
        };
        let ObjectRef::Unit(i) = object else {
            return;
        };
        if self.units[i].house != self.scenario.player {
            return;
        }
        // ACTION_SELF, or ACTION_NO_DEPLOY for an MCV without room.
        let class = self.units[i].class();
        let can = if class.name == "MCV" {
            self.can_deploy(i)
        } else if class.is_transporter && !self.units[i].cargo.is_empty() {
            true
        } else {
            return;
        };
        self.allow_voice = true;
        if can {
            self.player_assign_mission(object, Mission::Unload, None, None);
        }
        self.allow_voice = true;
    }

    /// Which kind of object this is, for asking each kind once.
    fn type_key(&self, object: ObjectRef) -> (u8, i8) {
        match object {
            ObjectRef::Infantry(i) => (0, self.infantry[i].itype),
            ObjectRef::Unit(i) => (1, self.units[i].utype),
            ObjectRef::Aircraft(i) => (2, self.aircraft[i].class().id),
            ObjectRef::Building(i) => (3, self.buildings[i].btype),
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => (4, 0),
        }
    }

    /// What a click on `cell` would have the object do.
    ///
    /// Not ported yet: attacking walls, and the keyboard modifiers (force
    /// move, force fire, guard area).
    ///
    /// port: TECHNO.CPP TechnoClass::What_Action (CELL), INFANTRY.CPP
    /// InfantryClass::What_Action (CELL), UNIT.CPP UnitClass::What_Action
    /// (CELL), AIRCRAFT.CPP AircraftClass::What_Action (CELL)
    fn what_action(&self, object: ObjectRef, cell: CellNumber) -> Action {
        if !matches!(
            object,
            ObjectRef::Infantry(_) | ObjectRef::Unit(_) | ObjectRef::Aircraft(_)
        ) {
            return Action::None;
        }
        if self.owner_of(object) != Some(self.scenario.player) || !self.can_player_move(object) {
            return Action::None;
        }
        if self.can_enter_cell(object, i32::from(cell)) > MoveType::Cloak {
            return Action::NoMove;
        }
        // An aircraft can't be sent where the player can't see.
        if matches!(object, ObjectRef::Aircraft(_))
            && !self.cells[usize::from(cell)].is_visible(self.scenario.player)
        {
            return Action::NoMove;
        }
        if let ObjectRef::Unit(i) = object
            && self.units[i].class().is_harvester
            && self.cells[usize::from(cell)].land == td_data::LandType::Tiberium
        {
            return Action::Harvest;
        }
        Action::Move
    }

    /// Carries out a click for one selected object: a move order, with a flash
    /// where it lands if this object answers for the selection.
    ///
    /// port: FOOT.CPP FootClass::Active_Click_With (CELL)
    fn active_click_with(
        &mut self,
        object: ObjectRef,
        action: Action,
        cell: CellNumber,
        coord: Coordinate,
    ) {
        if action == Action::None {
            return;
        }
        if action == Action::Harvest {
            self.player_assign_mission(object, Mission::Harvest, None, Some(Target::Cell(cell)));
            return;
        }
        let player = self.scenario.player;
        if action == Action::Move && self.allow_voice {
            self.queue_event(Event::Animation {
                anim: ANIM_MOVE_FLASH,
                owner: player,
                coord,
            });
        }
        let aircraft = matches!(object, ObjectRef::Aircraft(_));
        if !aircraft || self.cells[usize::from(cell)].is_visible(player) {
            self.player_assign_mission(object, Mission::Move, None, Some(Target::Cell(cell)));
        }
    }

    /// An order from the player: the object answers (if it is the one to
    /// speak), and the order is queued. A harvester sent to harvest forgets
    /// the field it was working.
    ///
    /// Not ported yet: a harvester sent into a refinery.
    ///
    /// port: TECHNO.CPP TechnoClass::Player_Assign_Mission, UNIT.CPP
    /// UnitClass::Player_Assign_Mission
    fn player_assign_mission(
        &mut self,
        object: ObjectRef,
        mission: Mission,
        target: Option<Target>,
        destination: Option<Target>,
    ) {
        if let ObjectRef::Unit(i) = object
            && mission == Mission::Harvest
        {
            self.units[i].archive_target = None;
        }
        if self.allow_voice {
            debug_assert!(mission != Mission::Attack, "attack orders come with combat");
            self.response_move(object);
        }
        self.queue_event(Event::MegaMission {
            whom: object,
            mission,
            target,
            destination,
        });
    }

    /// The object acknowledges a move order. Only the choice of words is
    /// ported: it uses up sound random numbers.
    ///
    /// port: INFANTRY.CPP InfantryClass::Response_Move, UNIT.CPP
    /// UnitClass::Response_Move, AIRCRAFT.CPP AircraftClass::Response_Move
    fn response_move(&mut self, object: ObjectRef) {
        let replies = match object {
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => 6,
            ObjectRef::Infantry(i) => {
                let class = self.infantry[i].class();
                match class.name {
                    "RMBO" => 3,
                    "MOEBIUS" => 2,
                    _ if class.is_civilian => 0,
                    _ => 8,
                }
            }
            ObjectRef::Building(_)
            | ObjectRef::Terrain(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => 0,
        };
        if replies > 0 {
            self.sim_random.irandom(0, replies - 1);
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
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => false,
        };
        if selectable {
            self.selection.push(object);
            // Selected, it spills further: its overlap is marked again.
            self.mark_overlap_down(object);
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
            ObjectRef::Building(_)
            | ObjectRef::Terrain(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => 0,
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
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => return false,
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
            ObjectRef::Building(_)
            | ObjectRef::Terrain(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => false,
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

    /// Not ported yet: leaving a team (which a player's unit doesn't have
    /// yet), the flash of a clicked target, and entering a refinery.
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
                // New orders end radio contact, unless held by it.
                if !self.is_tethered(whom) {
                    self.transmit(whom, crate::harvest::Radio::OverOut, None);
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
            Event::Scatter(whom) => {
                // (Nothing is tethered by radio to a building yet.)
                if self.exists(whom) {
                    match whom {
                        ObjectRef::Infantry(i) => self.infantry_scatter(i, 0, true, false),
                        ObjectRef::Unit(i) => self.unit_scatter(i, 0, true, false),
                        _ => {}
                    }
                }
            }
            Event::Animation { anim, owner, coord } => {
                if let Some(id) = self.create_anim(anim, coord, 0, 1) {
                    self.set_anim_owner(id, owner);
                }
            }
        }
    }

    /// port: FOOT.CPP FootClass::Assign_Mission (a soldier or vehicle,
    /// except the gunboat, forgets its path), MISSION.CPP
    /// MissionClass::Assign_Mission
    pub(crate) fn assign_mission(&mut self, object: ObjectRef, mission: Mission) {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].foot.path[0] = crate::path::END,
            ObjectRef::Unit(i) if self.units[i].class().name != "BOAT" => {
                self.units[i].foot.path[0] = crate::path::END;
            }
            _ => {}
        }
        if let Some(missions) = self.missions_mut(object) {
            missions.assign(mission);
        }
    }

    /// Sets what the object means to attack. A target that is gone (or dead)
    /// is none; aiming at itself means aiming at its own cell. A soldier
    /// forgets its path.
    ///
    /// A building (but the SAM site) takes only a target in range.
    ///
    /// Not ported yet: the engineer heading for a building to capture.
    ///
    /// port: TECHNO.CPP TechnoClass::Assign_Target, INFANTRY.CPP
    /// InfantryClass::Assign_Target, BUILDING.CPP BuildingClass::Assign_Target
    pub(crate) fn assign_target(&mut self, object: ObjectRef, target: Option<Target>) {
        if let ObjectRef::Infantry(i) = object {
            self.infantry[i].foot.path[0] = crate::path::END;
        }
        // BuildingClass::Assign_Target: a building (but the SAM site) won't
        // take a target it can't reach.
        let target = match object {
            ObjectRef::Building(i)
                if self.buildings[i].class().name != "SAM"
                    && !self.in_range_target(object, target, 0, true) =>
            {
                None
            }
            _ => target,
        };
        if target == self.tar_com_of(object) {
            return;
        }
        let target = if !self.target_legal(target) {
            None
        } else if target == Some(Target::Object(object)) {
            Some(Target::Cell(coord_cell(self.coord_of(object))))
        } else {
            match target {
                Some(Target::Object(o)) if self.strength_of(o) == 0 => None,
                _ => target,
            }
        };
        match object {
            ObjectRef::Unit(i) => self.units[i].tar_com = target,
            ObjectRef::Infantry(i) => self.infantry[i].tar_com = target,
            ObjectRef::Aircraft(i) => self.aircraft[i].tar_com = target,
            ObjectRef::Building(i) => self.buildings[i].tar_com = target,
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {}
        }
    }

    /// Sets where the object is heading. Vehicles' side effects (a harvester
    /// docking, ...) come with their movement.
    ///
    /// port: FOOT.CPP FootClass::Assign_Destination
    pub(crate) fn assign_destination(&mut self, object: ObjectRef, target: Option<Target>) {
        match object {
            ObjectRef::Unit(i) => self.drive_assign_destination(i, target),
            ObjectRef::Infantry(i) => self.infantry_assign_destination(i, target),
            ObjectRef::Aircraft(i) => self.aircraft[i].nav_com = target,
            ObjectRef::Building(_)
            | ObjectRef::Terrain(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => {}
        }
    }

    fn set_archive_target(&mut self, object: ObjectRef, target: Option<Target>) {
        match object {
            ObjectRef::Unit(i) => self.units[i].archive_target = target,
            ObjectRef::Infantry(i) => self.infantry[i].archive_target = target,
            ObjectRef::Aircraft(i) => self.aircraft[i].archive_target = target,
            ObjectRef::Building(_)
            | ObjectRef::Terrain(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => {}
        }
    }

    /// Picks the mission an object falls back to with nothing to do.
    ///
    /// Not ported yet: buildings (which only go idle while a scenario loads,
    /// so far).
    ///
    /// port: each class's Enter_Idle_Mode
    pub(crate) fn enter_idle_mode(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Unit(i) => self.unit_enter_idle_mode(i, false),
            ObjectRef::Infantry(i) => self.infantry_enter_idle_mode(i),
            ObjectRef::Aircraft(i) => self.aircraft_enter_idle_mode(i),
            // A building goes back to its idle animation, and guards.
            // port: BUILDING.CPP BuildingClass::Enter_Idle_Mode (not initial)
            ObjectRef::Building(i) => {
                let init = self.scenario_init > 0;
                self.begin_mode(i, td_data::BSTATE_IDLE, init);
                self.assign_mission(object, Mission::Guard);
            }
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {}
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
                "deploy" => Command::Deploy,
                "move" => {
                    let cell = words
                        .next()
                        .and_then(|w| w.parse::<CellNumber>().ok())
                        .filter(|&c| usize::from(c) < MAP_CELL_TOTAL)
                        .ok_or_else(|| fail("expected a cell number"))?;
                    Command::Move(cell)
                }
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
                    ObjectRef::Anim(i) => ("anim", i),
                    ObjectRef::Bullet(i) => ("bullet", i),
                };
                write!(f, "select {kind} {id}")
            }
            Command::ClearSelection => f.write_str("clear"),
            Command::Guard => f.write_str("guard"),
            Command::Stop => f.write_str("stop"),
            Command::Scatter => f.write_str("scatter"),
            Command::Move(cell) => write!(f, "move {cell}"),
            Command::Deploy => f.write_str("deploy"),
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
    fn a_move_order_flashes_where_it_lands_and_the_first_soldier_answers() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n1=GoodGuy,E1,256,1300,1,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=GoodGuy,NUKE,256,1436,0,None\r\n",
        );
        let mut world = World::for_scenario("WALK", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.command(Command::Select(ObjectRef::Infantry(0)));
        world.command(Command::Select(ObjectRef::Infantry(1)));
        let voices = world.sim_random.index();

        world.command(Command::Move(1428));
        // One reply, one flash, and both soldiers sent.
        assert_eq!(world.sim_random.index(), voices + 1);
        let flash = Event::Animation {
            anim: ANIM_MOVE_FLASH,
            owner: House::Good,
            coord: cell_coord(1428),
        };
        let orders: Vec<_> = (0..2)
            .map(|i| Event::MegaMission {
                whom: ObjectRef::Infantry(i),
                mission: Mission::Move,
                target: None,
                destination: Some(Target::Cell(1428)),
            })
            .collect();
        assert_eq!(world.out_list, [(0, flash), (0, orders[0]), (0, orders[1])]);

        // Onto the power plant: no flash, but they still go as near as they can.
        world.out_list.clear();
        world.command(Command::Move(1436));
        assert_eq!(world.sim_random.index(), voices + 2);
        assert_eq!(world.out_list.len(), 2);
        assert!(
            world
                .out_list
                .iter()
                .all(|(_, e)| matches!(e, Event::MegaMission { .. }))
        );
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
        let text = "# a comment\n\n30 select unit 0\n30 select infantry 4\n30 guard\n60 stop\n61 clear\n90 scatter\n90 move 1428\n";
        let log = CommandLog::parse(text).unwrap();
        assert_eq!(log.entries.len(), 7);
        assert_eq!(log.at(90)[1], Command::Move(1428));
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
            "30 move",
            "30 move 4096",
        ] {
            assert!(CommandLog::parse(bad).is_err(), "{bad}");
        }
    }
}
