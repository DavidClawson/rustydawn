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
//! # A rifleman (infantry type 0) from the sidebar, then a power plant
//! # (building type 12), picked up and set down at cell 1307.
//! 90 build infantry 0
//! 90 build building 12
//! 400 placing building 12
//! 400 place building 12 1307
//! # Building 3 is repaired, building 4 sold, and the wall at 1500 sold.
//! 500 repair building 3
//! 500 sell building 4
//! 500 sell wall 1500
//! ```
//!
//! port: DLLInterface.cpp (CNC_Select_Object, CNC_Clear_Object_Selection,
//! CNC_Handle_Unit_Request, CNC_Handle_Sidebar_Request and the
//! DLLExportClass functions behind them),
//! EVENT.CPP EventClass::Execute, QUEUE.CPP Queue_AI_Normal

use std::fmt;

use td_data::{BuildKind, WEAPON_NONE};

use crate::anim::ANIM_MOVE_FLASH;
use crate::click::Action;
use crate::coord::{Coordinate, cell_coord, coord_cell};
use crate::drone::DroneKind;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL};
use crate::mission::Mission;
use crate::path::MoveType;
use crate::sidebar::Construction;
use crate::sound::Reply;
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
    /// A left click on the middle of a cell, which sends the selection there,
    /// or acts on an object there (`INPUT_REQUEST_COMMAND_AT_POSITION`).
    Move(CellNumber),
    /// A left click on an object, where it is drawn: with things selected,
    /// an attack order on an enemy; on the only selected object, an MCV
    /// unfolds or a transport unloads (`INPUT_REQUEST_COMMAND_AT_POSITION`).
    Click(ObjectRef),
    /// A sidebar request on the entry for the type of a kind numbered so
    /// (`CNC_Handle_Sidebar_Request`): start, hold, cancel, or pick up a
    /// finished building to place it.
    Sidebar(Construction, BuildKind, i8),
    /// Puts the finished building of that type down with its corner at the
    /// cell (`SIDEBAR_REQUEST_PLACE`).
    Place(i8, CellNumber),
    /// Starts or stops repairing one of the player's buildings
    /// (`INPUT_STRUCTURE_REPAIR`).
    Repair(usize),
    /// Sells one of the player's buildings (`INPUT_STRUCTURE_SELL`).
    Sell(usize),
    /// Sells the player's wall in the cell, clicked in its middle
    /// (`INPUT_REQUEST_SELL_AT_POSITION`).
    SellWall(CellNumber),
    /// Not in the original: the nearest selected unit that can sends a
    /// flare up over the cell (see [`crate::flare`]).
    Flare(CellNumber),
    /// Not in the original: a selected drone team sends one of its drones to
    /// the cell (see [`crate::drone`]): `drone CELL` to look, `strike CELL`
    /// for the attack drone, `bomb CELL` for the bomber.
    Drone(DroneKind, CellNumber),
    /// Not in the original: the selected rocket soldiers watch the cell with
    /// their thermal sights (see [`World::watch`]): `watch CELL`.
    Watch(CellNumber),
    /// Not in the original: the selection goes there and fights what it
    /// meets on the way (see [`crate::march`]): `march CELL`.
    March(CellNumber),
    /// The same, keeping together, in formation (see [`crate::formation`]):
    /// `form CELL`.
    Form(CellNumber),
    /// Not in the original: the selection guards where it stands, each
    /// helping those near it (see [`crate::standing`]): `post`.
    Post,
    /// Not in the original: the selection patrols between here and there:
    /// `patrol CELL`.
    Patrol(CellNumber),
    /// Not in the original: what the selected factories make goes there:
    /// `rally CELL`.
    Rally(CellNumber),
    /// Force fire (Ctrl and a left click) on a cell: `fire CELL`.
    Fire(CellNumber),
    /// Force fire on an object, anyone's: `fire KIND ID`.
    FireAt(ObjectRef),
    /// Not in the original: the game goes on under these rules (see
    /// [`crate::fog`]), as the player changes them in the Extras dialog.
    Rules(crate::fog::Rules),
}

/// An order on its way to an object.
///
/// port: EVENT.H EventClass (the single-player orders)
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    /// A new mission, with what to attack and where to go (`MEGAMISSION`).
    MegaMission {
        whom: ObjectRef,
        mission: Mission,
        target: Option<Target>,
        destination: Option<Target>,
    },
    /// Go there and fight what's met on the way (not in the original).
    March {
        whom: ObjectRef,
        cell: CellNumber,
        /// As one of this group (see [`crate::formation`]).
        #[serde(default)]
        formation: Option<u32>,
    },
    /// Do so until told otherwise (not in the original).
    Stand {
        whom: ObjectRef,
        standing: crate::standing::Standing,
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
    /// The player starts (or resumes) building something (`PRODUCE`).
    Produce { kind: BuildKind, id: i8 },
    /// The player holds production of a kind (`SUSPEND`).
    Suspend(BuildKind),
    /// The player gives up production of a kind (`ABANDON`).
    Abandon(BuildKind),
    /// The player's finished item of a kind goes out: a soldier or vehicle
    /// by itself, a building onto a cell (`PLACE`).
    Place {
        kind: BuildKind,
        cell: Option<CellNumber>,
    },
}

impl World {
    /// Carries out a command given between ticks.
    pub fn command(&mut self, command: Command) {
        match command {
            Command::Select(object) => {
                self.select_object(object);
            }
            Command::Flare(cell) => self.fire_flare(cell),
            Command::Drone(kind, cell) => self.send_drone(kind, cell),
            Command::Watch(cell) => self.watch(cell),
            Command::March(cell) => self.march_selected(cell, false),
            Command::Form(cell) => self.march_selected(cell, true),
            Command::Post => {
                let group = self.marchers();
                if let Some(&first) = group.first() {
                    self.respond(first, Reply::Move, true);
                    self.post(self.scenario.player, &group);
                }
            }
            Command::Patrol(cell) => {
                let group = self.marchers();
                if self.answer_going(&group, cell, Reply::Move) {
                    self.patrol(self.scenario.player, &group, cell);
                }
            }
            Command::Rally(cell) => self.set_rally(cell),
            Command::Rules(rules) => self.set_rules(rules),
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
            Command::Move(cell) => self.click(cell_coord(cell)),
            Command::Click(object) => {
                if self.exists(object) {
                    let coord = self.click_coord(object);
                    self.click(coord);
                }
            }
            Command::Fire(cell) => self.force_fire_at(crate::click::Subject::Cell(cell)),
            Command::FireAt(object) => {
                if self.exists(object) {
                    self.force_fire_at(crate::click::Subject::Object(object));
                }
            }
            Command::Sidebar(action, kind, id) => self.construction(action, kind, id),
            Command::Place(id, cell) => self.place(id, cell),
            Command::Repair(id) => self.request_repair(id),
            Command::Sell(id) => self.request_sell(id),
            Command::SellWall(cell) => {
                let player = self.scenario.player;
                self.sell_wall(player, cell);
            }
        }
    }

    /// The player's selected soldiers and vehicles that can be sent off to
    /// fight on their way.
    pub fn marchers(&self) -> Vec<ObjectRef> {
        let chosen = self.selection.iter().copied();
        chosen
            .filter(|&o| self.can_march(o) && self.can_player_move(o))
            .collect()
    }

    /// Whether `object` could fight its way to the cell, whoever is there
    /// now.
    pub fn may_go(&self, object: ObjectRef, cell: CellNumber) -> bool {
        self.can_enter_cell(object, i32::from(cell)) != MoveType::No
    }

    /// Sends them there, with the answer and the flash of a move.
    fn march_selected(&mut self, cell: CellNumber, together: bool) {
        let group = self.marchers();
        if self.answer_going(&group, cell, Reply::Attack) {
            self.send_fighting(self.scenario.player, &group, cell, together);
        }
    }

    /// One of them answers, and there's a flash where they're going. False
    /// if there's nobody.
    fn answer_going(&mut self, group: &[ObjectRef], cell: CellNumber, reply: Reply) -> bool {
        let Some(&first) = group.first() else {
            return false;
        };
        self.respond(first, reply, true);
        self.queue_event(Event::Animation {
            anim: ANIM_MOVE_FLASH,
            owner: self.scenario.player,
            coord: cell_coord(cell),
        });
        true
    }

    /// Which kind of object this is, for asking each kind once.
    pub(crate) fn type_key(&self, object: ObjectRef) -> (u8, i8) {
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
    /// With Ctrl held (force fire), a soldier, vehicle or aircraft with a
    /// weapon attacks the ground: open ground, or a wall its weapon breaks.
    ///
    /// Not ported yet: attacking walls without Ctrl, and the other keyboard
    /// modifiers (force move, guard area).
    ///
    /// port: TECHNO.CPP TechnoClass::What_Action (CELL), INFANTRY.CPP
    /// InfantryClass::What_Action (CELL), UNIT.CPP UnitClass::What_Action
    /// (CELL), AIRCRAFT.CPP AircraftClass::What_Action (CELL)
    pub(crate) fn what_action(&self, object: ObjectRef, cell: CellNumber) -> Action {
        if !matches!(
            object,
            ObjectRef::Infantry(_) | ObjectRef::Unit(_) | ObjectRef::Aircraft(_)
        ) {
            return Action::None;
        }
        let mine = self.owner_of(object) == Some(self.scenario.player);
        if mine
            && self.force_fire
            && let Some(weapon) = td_data::WeaponType::get(self.weapons_of(object).0)
        {
            let whead = &td_data::WARHEADS[usize::from(weapon.bullet().warhead)];
            let open =
                td_data::OverlayType::get(self.cells[usize::from(cell)].overlay).is_none_or(|o| {
                    o.is_wall
                        && (whead.is_wall_destroyer || (whead.is_wood_destroyer && o.is_wooden))
                });
            if open
                && (self.can_player_move(object)
                    || self.in_range_coord(object, cell_coord(cell), 0))
            {
                return Action::Attack;
            }
        }
        if !mine || !self.can_player_move(object) {
            return Action::None;
        }
        // Not in the original: a drone goes over anything, seen or not.
        if let ObjectRef::Aircraft(i) = object
            && self.is_drone(object)
        {
            return if self.drone_may_go(i, cell) {
                Action::Move
            } else {
                Action::NoMove
            };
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
    pub(crate) fn active_click_with(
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
        if action == Action::Attack {
            self.player_assign_mission(object, Mission::Attack, Some(Target::Cell(cell)), None);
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
        let aircraft = matches!(object, ObjectRef::Aircraft(_)) && !self.is_drone(object);
        if !aircraft || self.cells[usize::from(cell)].is_visible(player) {
            self.player_assign_mission(object, Mission::Move, None, Some(Target::Cell(cell)));
        }
    }

    /// An order from the player: the object answers (if it is the one to
    /// speak), and the order is queued. A harvester sent to harvest forgets
    /// the field it was working.
    ///
    /// port: TECHNO.CPP TechnoClass::Player_Assign_Mission, UNIT.CPP
    /// UnitClass::Player_Assign_Mission
    pub(crate) fn player_assign_mission(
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
            let reply = if mission == Mission::Attack {
                Reply::Attack
            } else {
                Reply::Move
            };
            self.respond(object, reply, true);
        }
        self.queue_event(Event::MegaMission {
            whom: object,
            mission,
            target,
            destination,
        });
    }

    /// Where a click on the object lands: its centre, or for an aircraft in
    /// the air, where it is drawn.
    pub(crate) fn click_coord(&self, object: ObjectRef) -> Coordinate {
        let center = self.center_coord_of(object);
        match object {
            ObjectRef::Aircraft(i) => {
                let lift = crate::coord::pixel_to_lepton(self.aircraft[i].altitude) as u16;
                crate::coord::coord_add(center, crate::coord::xy_coord(0, 0u16.wrapping_sub(lift)))
            }
            _ => center,
        }
    }

    pub(crate) fn queue_event(&mut self, event: Event) {
        self.out_list.push((self.frame, event));
    }

    /// Selects one of the player's objects, which answers. The first
    /// selection of the game (and the first after each order) draws its
    /// words from `Sim_Random`; after that the DLL leaves voices off, and the
    /// words come from the sound-only random number (see [`crate::sound`]).
    /// Returns whether the object is the player's.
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
            let draw = self.allow_voice;
            self.respond(object, Reply::Select, draw);
        }
        self.allow_voice = false;
        true
    }

    /// Whether the player may give the object an attack order: it's a human
    /// house's and armed.
    ///
    /// port: TECHNO.CPP TechnoClass::Can_Player_Fire
    pub(crate) fn can_player_fire(&self, object: ObjectRef) -> bool {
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
    pub(crate) fn can_player_move(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => {
                let unit = &self.units[i];
                unit.house == self.scenario.player
                    && !unit.is_stuck
                    && !matches!(unit.class().name, "BOAT" | "LST")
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

    /// Not ported yet: the flash of a clicked target.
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
                // A soldier or vehicle given orders leaves its team.
                if matches!(whom, ObjectRef::Infantry(_) | ObjectRef::Unit(_)) {
                    self.leave_team(whom);
                }
                // Not in the original: nor does he watch where he was told.
                if let ObjectRef::Infantry(i) = whom
                    && destination.is_some()
                {
                    self.infantry[i].rocketeer.watch = None;
                }
                self.stand_down(whom);
                self.assign_mission(whom, mission);
                // What it is ordered to: the target, or else the destination.
                let refinery = match target.or(destination) {
                    Some(Target::Object(to @ ObjectRef::Building(b)))
                        if self
                            .buildings
                            .get(b)
                            .is_some_and(|b| b.class().name == "PROC") =>
                    {
                        Some(to)
                    }
                    _ => None,
                };
                let foot = matches!(
                    whom,
                    ObjectRef::Infantry(_) | ObjectRef::Unit(_) | ObjectRef::Aircraft(_)
                );
                if mission == Mission::GuardArea && foot {
                    self.set_archive_target(whom, target);
                    self.assign_target(whom, None);
                    self.assign_destination(whom, target);
                } else if mission == Mission::Enter && refinery.is_some() {
                    self.transmit(whom, crate::harvest::Radio::Hello, refinery);
                    self.assign_destination(whom, None);
                } else {
                    self.assign_target(whom, target);
                    self.assign_destination(whom, destination);
                }
            }
            Event::March {
                whom,
                cell,
                formation,
            } => {
                if !self.can_march(whom) || self.is_tethered(whom) {
                    return;
                }
                self.transmit(whom, crate::harvest::Radio::OverOut, None);
                self.leave_team(whom);
                if let ObjectRef::Infantry(i) = whom {
                    self.infantry[i].rocketeer.watch = None;
                }
                self.stand_down(whom);
                self.start_march(whom, cell, formation);
            }
            Event::Stand { whom, standing } => {
                if !self.can_march(whom) || self.is_tethered(whom) {
                    return;
                }
                self.transmit(whom, crate::harvest::Radio::OverOut, None);
                self.leave_team(whom);
                self.start_standing(whom, standing);
            }
            Event::Idle(whom) => {
                if !self.exists(whom) || self.in_limbo(whom) || self.is_tethered(whom) {
                    return;
                }
                self.stand_down(whom);
                self.assign_destination(whom, None);
                self.assign_target(whom, None);
                if let ObjectRef::Infantry(i) = whom {
                    self.infantry[i].rocketeer.watch = None;
                    self.recall_drone(i);
                }
                self.enter_idle_mode(whom);
            }
            Event::Scatter(whom) => {
                if self.exists(whom) && !self.in_limbo(whom) && !self.is_tethered(whom) {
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
            Event::Produce { kind, id } => {
                let player = self.scenario.player;
                self.begin_production(player, kind, id);
            }
            Event::Suspend(kind) => {
                let player = self.scenario.player;
                self.suspend_production(player, kind);
            }
            Event::Abandon(kind) => {
                let player = self.scenario.player;
                self.abandon_production(player, kind);
            }
            Event::Place { kind, cell } => {
                let player = self.scenario.player;
                self.place_object(player, kind, cell);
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
    /// A building (but the SAM site) takes only a target in range. An
    /// engineer with nowhere to go heads for a building it's given, if it
    /// can be captured ([`World::can_capture`]).
    ///
    /// port: TECHNO.CPP TechnoClass::Assign_Target, INFANTRY.CPP
    /// InfantryClass::Assign_Target, BUILDING.CPP BuildingClass::Assign_Target
    pub(crate) fn assign_target(&mut self, object: ObjectRef, target: Option<Target>) {
        if let ObjectRef::Infantry(i) = object {
            self.infantry[i].foot.path[0] = crate::path::END;
        }
        self.techno_assign_target(object, target);
        // InfantryClass::Assign_Target: an engineer heads for the building.
        if let ObjectRef::Infantry(i) = object
            && !self.target_legal(self.infantry[i].nav_com)
            && self.infantry[i].class().is_capture
            && self.infantry[i].class().primary == td_data::WEAPON_NONE
            && let Some(Target::Object(ObjectRef::Building(b))) = target
            && self.buildings.get(b).is_some()
            && self.can_capture(b)
        {
            self.assign_destination(object, target);
        }
    }

    /// port: TECHNO.CPP TechnoClass::Assign_Target, BUILDING.CPP
    /// BuildingClass::Assign_Target
    fn techno_assign_target(&mut self, object: ObjectRef, target: Option<Target>) {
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
    /// Options beyond the original's the game was played with: a `rules`
    /// line, such as `rules fog` or `rules night`, before the commands.
    pub rules: crate::fog::Rules,
}

/// A `rules` line's words (`fog`, `night`, `night-vision`, `suppression`,
/// `aircraft-sight`, `new-units`, or `none`).
fn parse_rules<'a>(words: impl Iterator<Item = &'a str>) -> Result<crate::fog::Rules, String> {
    let mut rules = crate::fog::Rules::default();
    for word in words {
        if word != "none" && !rules.turn_on(word) {
            return Err(format!("unknown rule {word}"));
        }
    }
    Ok(rules)
}

impl CommandLog {
    /// Reads the text format. Blank lines and lines starting with `#` are
    /// skipped; ticks must not go backwards.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut entries = Vec::new();
        let mut rules = crate::fog::Rules::default();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fail = |why: &str| format!("line {}: {why}: {line}", number + 1);
            let mut words = line.split_whitespace();
            if line.starts_with("rules") {
                words.next();
                rules = parse_rules(words).map_err(|e| fail(&e))?;
                continue;
            }
            let tick: u32 = words
                .next()
                .and_then(|w| w.parse().ok())
                .ok_or_else(|| fail("expected a tick number"))?;
            if entries.last().is_some_and(|(last, _)| tick < *last) {
                return Err(fail("ticks go backwards"));
            }
            let verb = words.next().ok_or_else(|| fail("expected a command"))?;
            let command = match verb {
                "fire" => {
                    let what = words
                        .next()
                        .ok_or_else(|| fail("expected a cell or an object"))?;
                    if let Ok(cell) = what.parse::<CellNumber>() {
                        if usize::from(cell) >= MAP_CELL_TOTAL {
                            return Err(fail("expected a cell number"));
                        }
                        Command::Fire(cell)
                    } else {
                        let id: usize = words
                            .next()
                            .and_then(|w| w.parse().ok())
                            .ok_or_else(|| fail("expected an object number"))?;
                        Command::FireAt(match what {
                            "infantry" => ObjectRef::Infantry(id),
                            "unit" => ObjectRef::Unit(id),
                            "aircraft" => ObjectRef::Aircraft(id),
                            "building" => ObjectRef::Building(id),
                            "terrain" => ObjectRef::Terrain(id),
                            _ => return Err(fail("unknown object kind")),
                        })
                    }
                }
                "select" | "click" => {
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
                        "terrain" if verb == "click" => ObjectRef::Terrain(id),
                        _ => return Err(fail("unknown object kind")),
                    };
                    if verb == "click" {
                        Command::Click(object)
                    } else {
                        Command::Select(object)
                    }
                }
                "build" | "hold" | "cancel" | "placing" | "place" => {
                    let kind = match words.next() {
                        Some("building") => BuildKind::Building,
                        Some("unit") => BuildKind::Unit,
                        Some("infantry") => BuildKind::Infantry,
                        Some("aircraft") => BuildKind::Aircraft,
                        _ => return Err(fail("expected a kind of thing to build")),
                    };
                    let id: i8 = words
                        .next()
                        .and_then(|w| w.parse().ok())
                        .ok_or_else(|| fail("expected a type number"))?;
                    let action = match verb {
                        "build" => Construction::Start,
                        "hold" => Construction::Hold,
                        "cancel" => Construction::Cancel,
                        "placing" => Construction::StartPlacement,
                        _ => {
                            if kind != BuildKind::Building {
                                return Err(fail("only buildings are placed"));
                            }
                            let cell = words
                                .next()
                                .and_then(|w| w.parse::<CellNumber>().ok())
                                .filter(|&c| usize::from(c) < MAP_CELL_TOTAL)
                                .ok_or_else(|| fail("expected a cell number"))?;
                            entries.push((tick, Command::Place(id, cell)));
                            if words.next().is_some() {
                                return Err(fail("unexpected words after the command"));
                            }
                            continue;
                        }
                    };
                    Command::Sidebar(action, kind, id)
                }
                "repair" | "sell" => {
                    let what = words.next();
                    let number = words.next().and_then(|w| w.parse::<usize>().ok());
                    match (verb, what, number) {
                        ("repair", Some("building"), Some(id)) => Command::Repair(id),
                        ("sell", Some("building"), Some(id)) => Command::Sell(id),
                        ("sell", Some("wall"), Some(cell)) if cell < MAP_CELL_TOTAL => {
                            Command::SellWall(cell as CellNumber)
                        }
                        _ => return Err(fail("expected `building N` or (to sell) `wall CELL`")),
                    }
                }
                "rules" => {
                    let rules = parse_rules(words.by_ref()).map_err(|e| fail(&e))?;
                    Command::Rules(rules)
                }
                "clear" => Command::ClearSelection,
                "guard" => Command::Guard,
                "post" => Command::Post,
                "stop" => Command::Stop,
                "scatter" => Command::Scatter,
                "move" | "flare" | "drone" | "strike" | "bomb" | "watch" | "march" | "form"
                | "patrol" | "rally" => {
                    let cell = words
                        .next()
                        .and_then(|w| w.parse::<CellNumber>().ok())
                        .filter(|&c| usize::from(c) < MAP_CELL_TOTAL)
                        .ok_or_else(|| fail("expected a cell number"))?;
                    if verb == "flare" {
                        Command::Flare(cell)
                    } else if verb == "drone" {
                        Command::Drone(DroneKind::Recon, cell)
                    } else if verb == "strike" {
                        Command::Drone(DroneKind::Attack, cell)
                    } else if verb == "bomb" {
                        Command::Drone(DroneKind::Bomber, cell)
                    } else if verb == "watch" {
                        Command::Watch(cell)
                    } else if verb == "march" {
                        Command::March(cell)
                    } else if verb == "form" {
                        Command::Form(cell)
                    } else if verb == "patrol" {
                        Command::Patrol(cell)
                    } else if verb == "rally" {
                        Command::Rally(cell)
                    } else {
                        Command::Move(cell)
                    }
                }
                _ => return Err(fail("unknown command")),
            };
            if words.next().is_some() {
                return Err(fail("unexpected words after the command"));
            }
            entries.push((tick, command));
        }
        Ok(Self { entries, rules })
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
            Command::Select(object) | Command::Click(object) | Command::FireAt(object) => {
                let verb = match self {
                    Command::Click(_) => "click",
                    Command::FireAt(_) => "fire",
                    _ => "select",
                };
                let (kind, id) = match object {
                    ObjectRef::Infantry(i) => ("infantry", i),
                    ObjectRef::Unit(i) => ("unit", i),
                    ObjectRef::Aircraft(i) => ("aircraft", i),
                    ObjectRef::Building(i) => ("building", i),
                    ObjectRef::Terrain(i) => ("terrain", i),
                    ObjectRef::Anim(i) => ("anim", i),
                    ObjectRef::Bullet(i) => ("bullet", i),
                };
                write!(f, "{verb} {kind} {id}")
            }
            Command::ClearSelection => f.write_str("clear"),
            Command::Guard => f.write_str("guard"),
            Command::Stop => f.write_str("stop"),
            Command::Scatter => f.write_str("scatter"),
            Command::Move(cell) => write!(f, "move {cell}"),
            Command::Flare(cell) => write!(f, "flare {cell}"),
            Command::Drone(DroneKind::Recon, cell) => write!(f, "drone {cell}"),
            Command::Drone(DroneKind::Attack, cell) => write!(f, "strike {cell}"),
            Command::Drone(DroneKind::Bomber, cell) => write!(f, "bomb {cell}"),
            Command::Watch(cell) => write!(f, "watch {cell}"),
            Command::March(cell) => write!(f, "march {cell}"),
            Command::Form(cell) => write!(f, "form {cell}"),
            Command::Post => f.write_str("post"),
            Command::Patrol(cell) => write!(f, "patrol {cell}"),
            Command::Rally(cell) => write!(f, "rally {cell}"),
            Command::Fire(cell) => write!(f, "fire {cell}"),
            Command::Rules(rules) => {
                let words = rules.words();
                if words.is_empty() {
                    f.write_str("rules none")
                } else {
                    write!(f, "rules {}", words.join(" "))
                }
            }
            Command::Sidebar(action, kind, id) => {
                let verb = match action {
                    Construction::Start => "build",
                    Construction::Hold => "hold",
                    Construction::Cancel => "cancel",
                    Construction::StartPlacement => "placing",
                };
                write!(f, "{verb} {} {id}", kind_word(*kind))
            }
            Command::Place(id, cell) => write!(f, "place building {id} {cell}"),
            Command::Repair(id) => write!(f, "repair building {id}"),
            Command::Sell(id) => write!(f, "sell building {id}"),
            Command::SellWall(cell) => write!(f, "sell wall {cell}"),
        }
    }
}

/// The word a command log uses for a kind of thing to build.
fn kind_word(kind: BuildKind) -> &'static str {
    match kind {
        BuildKind::Building => "building",
        BuildKind::Unit => "unit",
        BuildKind::Infantry => "infantry",
        BuildKind::Aircraft => "aircraft",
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
    fn rules_change_in_the_log() {
        let log = CommandLog::parse("rules fog\n10 rules night-vision\n20 rules none\n").unwrap();
        assert!(log.rules.fog && !log.rules.is_night());
        let changes: Vec<String> = log.entries.iter().map(|(_, c)| c.to_string()).collect();
        assert_eq!(changes, ["rules night-vision", "rules none"]);
        let mut world = orders_map();
        world.command(log.entries[0].1);
        assert!(world.rules.night_vision && world.rules.fog_of_war());
        world.command(log.entries[1].1);
        assert!(!world.rules.fog_of_war());
    }

    /// Reinforcements arrive as a team with somewhere to go. One given
    /// orders does as it's told instead.
    #[test]
    fn a_unit_given_orders_leaves_its_team() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[Waypoints]\r\n0=1310\r\n\
              [TeamTypes]\r\n\
              pair=GoodGuy,0,0,0,0,0,7,0,0,0,1,MTNK:2,1,Move:0,0,0\r\n\
              [UNITS]\r\n0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n\
              1=GoodGuy,MTNK,256,1302,0,Guard,None\r\n",
        );
        let mut world = World::for_scenario("ORDERS", &ini, Theater::Temperate);
        crate::trigger::read_waypoints(&ini, &mut world);
        crate::team::read_ini(&ini, &mut world);
        crate::unit::read_ini(&ini, &mut world);
        world.fill_in_data();
        let team = world.new_team(0, crate::house::House::Good).unwrap();
        for i in 0..2 {
            assert!(world.team_add(team, ObjectRef::Unit(i), None));
        }
        world.tick(&[
            Command::Select(ObjectRef::Unit(0)),
            Command::Click(ObjectRef::Unit(0)),
        ]);
        assert_eq!(world.units[0].foot.team, Some(team));
        world.tick(&[Command::Move(1428)]);
        world.tick(&[]);
        assert_eq!(world.units[0].foot.team, None);
        assert_eq!(world.units[1].foot.team, Some(team));
        assert_eq!(world.units[0].nav_com, Some(Target::Cell(1428)));
    }

    #[test]
    fn ctrl_fires_at_the_ground_or_at_anyone() {
        use crate::click::Cursor;
        let log = CommandLog::parse("5 fire 1366\n6 fire infantry 0\n").unwrap();
        let lines: Vec<String> = log.entries.iter().map(|(_, c)| c.to_string()).collect();
        assert_eq!(lines, ["fire 1366", "fire infantry 0"]);
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n\
              [INFANTRY]\r\n0=GoodGuy,E1,256,1302,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("ORDERS", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.tick(&[]);
        world.command(Command::Select(ObjectRef::Unit(0)));
        let ground = cell_coord(1366);
        assert!(world.cells[1366].is_visible(world.scenario.player));
        assert_eq!(world.hover(ground, false), Cursor::CanMove);
        assert_eq!(world.hover(ground, true), Cursor::CanAttack);
        let own = world.click_coord(ObjectRef::Infantry(0));
        assert_ne!(world.hover(own, false), Cursor::CanAttack);
        assert_eq!(world.hover(own, true), Cursor::CanAttack);
        let attack = |world: &World| match world.out_list.last() {
            Some((
                _,
                Event::MegaMission {
                    mission: Mission::Attack,
                    target,
                    ..
                },
            )) => *target,
            _ => None,
        };
        world.command(log.entries[0].1);
        assert_eq!(attack(&world), Some(Target::Cell(1366)));
        world.command(log.entries[1].1);
        assert_eq!(
            attack(&world),
            Some(Target::Object(ObjectRef::Infantry(0))),
            "its own side's"
        );
        assert!(!world.force_fire, "Ctrl is let go");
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
    fn one_reply_a_tick_the_dlls_first() {
        use crate::sound::Sound;
        let mut world = orders_map();
        let reply = |sounds: &[Sound]| {
            sounds
                .iter()
                .filter(|s| {
                    matches!(
                        s,
                        Sound::Effect { coord: None, .. } | Sound::QuietReply { .. }
                    )
                })
                .copied()
                .collect::<Vec<_>>()
        };
        // The first selection: the DLL's reply, from Sim_Random.
        world.tick(&[Command::Select(ObjectRef::Unit(0))]);
        let heard = reply(&world.take_sounds());
        assert!(matches!(heard[..], [Sound::Effect { variation: -1, .. }]));
        // Selected again, the DLL is silent; the classic game answers.
        world.tick(&[Command::ClearSelection, Command::Select(ObjectRef::Unit(0))]);
        assert!(matches!(
            reply(&world.take_sounds())[..],
            [Sound::QuietReply { .. }]
        ));
        // Selected and sent off in the same tick, only the DLL's reply to
        // the order is heard.
        world.tick(&[
            Command::ClearSelection,
            Command::Select(ObjectRef::Infantry(0)),
            Command::Move(1302),
        ]);
        assert!(matches!(
            reply(&world.take_sounds())[..],
            [Sound::Effect { variation: 1, .. }]
        ));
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
    fn order_logs_round_trip() {
        let text = "1 march 1300\n2 form 1301\n3 post\n4 patrol 1302\n5 rally 1303\n";
        let log = CommandLog::parse(text).unwrap();
        assert_eq!(log.to_string(), text);
    }

    #[test]
    fn repair_and_sell_logs_round_trip() {
        let text = "10 repair building 3\n10 sell building 4\n12 sell wall 1500\n";
        let log = CommandLog::parse(text).unwrap();
        assert_eq!(
            log.entries,
            [
                (10, Command::Repair(3)),
                (10, Command::Sell(4)),
                (12, Command::SellWall(1500))
            ]
        );
        assert_eq!(log.to_string(), text);
        for bad in [
            "1 repair wall 1500",
            "1 sell unit 2",
            "1 sell wall 99999",
            "1 repair building",
        ] {
            assert!(CommandLog::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn sidebar_logs_round_trip() {
        use crate::sidebar::Construction;
        let text = "10 build infantry 0\n60 hold unit 8\n70 cancel unit 8\n\
                    280 placing building 12\n300 place building 12 1307\n";
        let log = CommandLog::parse(text).unwrap();
        assert_eq!(
            log.at(10)[0],
            Command::Sidebar(Construction::Start, BuildKind::Infantry, 0)
        );
        assert_eq!(log.at(300)[0], Command::Place(12, 1307));
        assert_eq!(CommandLog::parse(&log.to_string()).unwrap(), log);
        for bad in [
            "10 build tree 0",
            "10 build unit",
            "10 place unit 8 1300",
            "10 place building 12",
        ] {
            assert!(CommandLog::parse(bad).is_err(), "{bad}");
        }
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
