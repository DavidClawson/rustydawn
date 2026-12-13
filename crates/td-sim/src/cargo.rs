//! Transports carrying others: passengers are taken out of the world while
//! carried. The armoured personnel carrier lets them out through its door;
//! the transport helicopter lands and lets them out one at a time, each held
//! by radio until clear of it. A destroyed carrier's passengers climb out
//! where they can, and die where they can't (or, in an aircraft, at all).
//!
//! Soldiers board by radio: one sent to a transport calls it up, the
//! transport (the APC turning its door towards them first) sends it to a
//! cell beside it, then holds it there and calls it aboard; reaching the
//! transport's cell it climbs in (see [`crate::harvest`] for the APC's
//! side, [`crate::fly`] for the helicopter's).
//!
//! port: CARGO.H CargoClass, CARGO.CPP, UNIT.CPP UnitClass::Mission_Unload
//! (the APC), UnitClass::Desired_Load_Dir, UnitClass::APC_Open_Door,
//! UnitClass::APC_Close_Door, AIRCRAFT.CPP AircraftClass::Mission_Unload
//! (the helicopter), AircraftClass::Exit_Object

use crate::aircraft::FLIGHT_LEVEL;
use crate::coord::{coord_add, coord_cell, coord_move};
use crate::dir::{DIR_N, DIR_NE, DIR_S, Dir, dir_facing, facing_dir};
use crate::harvest::Radio;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::path::{MoveType, adjacent};
use crate::target::Target;
use crate::world::World;

/// The direction one quarter-turn left of north-west (C++ `DIR_NW`).
const DIR_NW: Dir = 224;

/// The steps of the APC's unload mission.
const INITIAL_CHECK: i32 = 0;
const MANEUVERING: i32 = 1;
const OPENING_DOOR: i32 = 2;
const UNLOADING: i32 = 3;
const CLOSING_DOOR: i32 = 4;

impl World {
    /// Takes passengers aboard a vehicle: the first goes into limbo (the
    /// others are already there), and all go to the front of the hold.
    ///
    /// port: CARGO.CPP CargoClass::Attach
    pub(crate) fn unit_attach(&mut self, carrier: usize, passengers: &[ObjectRef]) {
        let Some(&first) = passengers.first() else {
            return;
        };
        debug_assert!(
            match first {
                ObjectRef::Infantry(i) => !self.infantry[i].foot.is_down,
                ObjectRef::Unit(u) => self.units[u].is_in_limbo,
                _ => false,
            },
            "boarding a vehicle isn't ported"
        );
        self.units[carrier]
            .cargo
            .splice(0..0, passengers.iter().copied());
    }

    /// Takes passengers aboard an aircraft (all already in limbo).
    ///
    /// port: CARGO.CPP CargoClass::Attach
    pub(crate) fn aircraft_attach(&mut self, carrier: usize, passengers: &[ObjectRef]) {
        debug_assert!(
            passengers.iter().all(|&p| match p {
                ObjectRef::Infantry(i) => !self.infantry[i].foot.is_down,
                ObjectRef::Unit(u) => self.units[u].is_in_limbo,
                _ => false,
            }),
            "boarding an aircraft isn't ported"
        );
        self.aircraft[carrier]
            .cargo
            .splice(0..0, passengers.iter().copied());
    }

    /// Takes the first passenger out of the hold (still in limbo).
    ///
    /// port: CARGO.CPP CargoClass::Detach_Object
    pub(crate) fn unit_detach_object(&mut self, carrier: usize) -> Option<ObjectRef> {
        let cargo = &mut self.units[carrier].cargo;
        (!cargo.is_empty()).then(|| cargo.remove(0))
    }

    /// The APC's door opens (quickly when it faces north-east or north-west,
    /// the two ways it can be drawn open), unless it is moving or turning.
    ///
    /// port: UNIT.CPP UnitClass::APC_Open_Door
    pub(crate) fn apc_open_door(&mut self, id: usize) {
        let unit = &mut self.units[id];
        // (The original's `IsRotating` is never set, so a turning vehicle
        // opens its door too.)
        if !unit.foot.is_driving && !unit.drive.is_rotating {
            let rate = if matches!(unit.facing.current, DIR_NW | DIR_NE) {
                10
            } else {
                1
            };
            let was_shut = unit.door.is_closed();
            unit.door.open(rate, 2);
            // (The APC's makes no sound.)
            if was_shut && unit.class().is_mrap() {
                let coord = unit.coord;
                self.sound_effect("MRAP_DOOR", coord);
            }
        }
    }

    /// port: UNIT.CPP UnitClass::APC_Close_Door
    pub(crate) fn apc_close_door(&mut self, id: usize) {
        self.units[id].door.close(10, 2);
    }

    /// Where passengers get out or in: the open neighbouring cell nearest
    /// behind the vehicle, or nearest the way to a passenger coming aboard
    /// (but not straight south, and better south-west or south-east), and
    /// the direction to turn to so the door faces it. No cell if none is any
    /// good. Getting out, the cell must be open and friendly ground; getting
    /// in, one the passenger may walk into (or is standing in).
    ///
    /// port: UNIT.CPP UnitClass::Desired_Load_Dir
    pub(crate) fn desired_load_dir(
        &self,
        id: usize,
        passenger: Option<ObjectRef>,
    ) -> (Dir, Option<CellNumber>) {
        const FACING_S: u8 = 4;
        const FACING_SE: u8 = 3;
        const FACING_SW: u8 = 5;
        let unit = &self.units[id];
        let object = ObjectRef::Unit(id);
        let faceto = match passenger {
            Some(p) => self.direction_to(object, Target::Object(p)),
            None => unit.facing.current.wrapping_add(DIR_S),
        };
        let here = i32::from(coord_cell(unit.coord));
        let mut bestval = -1;
        let mut bestdir = 0;
        for face in 0..8u8 {
            let cellnum = adjacent(here, face as i8);
            let cell = &self.cells[(cellnum & 0xFFF) as usize];
            let mut value = if let Some(p) = passenger {
                let ObjectRef::Infantry(p) = p else {
                    unreachable!("only soldiers board");
                };
                if self.infantry_can_enter_cell(p, cellnum) == MoveType::Ok
                    || i32::from(coord_cell(self.infantry[p].coord)) == cellnum
                {
                    128
                } else {
                    -128
                }
            } else if cell.land.speed(td_data::SpeedType::Foot) == 0
                || cell.building
                || cell.vehicle
                || cell.has_terrain
                || cell.spots & 0x1F == 0x1F
                || self
                    .cell_techno(cellnum as CellNumber)
                    .is_some_and(|t| !self.is_ally(unit.house, self.owner_of(t)))
            {
                -128
            } else {
                128
            };
            // Dir_Diff takes the two as signed bytes, unwrapped.
            let diff = i32::from(faceto as i8) - i32::from(facing_dir(face) as i8);
            value -= diff.abs();
            if face == FACING_S {
                value -= 100;
            }
            if face == FACING_SW || face == FACING_SE {
                value += 64;
            }
            if bestval == -1 || value > bestval {
                bestval = value;
                bestdir = face;
            }
        }
        if bestval > 0 {
            const DESIRED_TO_ACTUAL: [Dir; 8] = [
                DIR_S, 160, // DIR_SW
                DIR_NW, DIR_NW, DIR_NE, DIR_NE, DIR_NE, 96, // DIR_SE
            ];
            let cell = adjacent(here, bestdir as i8) as CellNumber;
            return (DESIRED_TO_ACTUAL[usize::from(bestdir)], Some(cell));
        }
        (DIR_S, None)
    }

    /// The APC unloading: turn the door towards open ground, open it, let
    /// the passengers out one a turn (each to a free neighbouring cell,
    /// moving into it), then close the door and guard. One that can't get
    /// out goes back in, and the door closes.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Unload (the APC)
    pub(crate) fn unit_mission_unload(&mut self, id: usize) -> i32 {
        let class = self.units[id].class();
        if class.name == "LST" {
            return self.hovercraft_mission_unload(id);
        }
        if class.name == "MCV" {
            return self.mcv_mission_unload(id);
        }
        debug_assert!(
            class.has_back_door(),
            "unloading a {} isn't ported",
            class.name
        );
        let object = ObjectRef::Unit(id);
        match self.units[id].missions.status {
            INITIAL_CHECK => {
                let (dir, cell) = self.desired_load_dir(id, None);
                if !self.units[id].cargo.is_empty() && cell.is_some_and(|c| c != 0) {
                    self.do_turn(id, dir);
                    self.units[id].missions.status = MANEUVERING;
                    return 1;
                }
                self.assign_mission(object, Mission::Guard);
            }
            MANEUVERING => {
                if !self.units[id].drive.is_rotating {
                    self.apc_open_door(id);
                    if self.units[id].door.is_opening() {
                        self.units[id].missions.status = OPENING_DOOR;
                        return 1;
                    }
                }
            }
            OPENING_DOOR => {
                if self.units[id].door.is_open() {
                    self.units[id].missions.status = UNLOADING;
                    return 1;
                }
                if !self.units[id].door.is_opening() {
                    self.units[id].missions.status = INITIAL_CHECK;
                }
            }
            UNLOADING => {
                if let Some(passenger) = self.unit_detach_object(id) {
                    let ObjectRef::Infantry(p) = passenger else {
                        unreachable!("only soldiers ride in an APC");
                    };
                    let unit = &self.units[id];
                    let toface = DIR_S.wrapping_add(unit.facing.current);
                    let (coord, here) = (unit.coord, i32::from(coord_cell(unit.coord)));
                    let mut placed = false;
                    for face in 0..8u8 {
                        let newface = toface.wrapping_add(face);
                        let newcell = adjacent(here, dir_facing(newface) as i8);
                        if self.infantry_can_enter_cell(p, newcell) == MoveType::Ok {
                            self.scenario_init += 1;
                            self.infantry_unlimbo(
                                p,
                                coord_move(coord, newface, 0x0080),
                                newface,
                                true,
                            );
                            self.scenario_init -= 1;
                            self.assign_mission(passenger, Mission::Move);
                            self.assign_destination(
                                passenger,
                                Some(Target::Cell(newcell as CellNumber)),
                            );
                            placed = true;
                            break;
                        }
                    }
                    if placed {
                        self.look(passenger, false);
                    } else {
                        self.unit_attach(id, &[passenger]);
                        self.units[id].missions.status = CLOSING_DOOR;
                    }
                } else {
                    self.units[id].missions.status = CLOSING_DOOR;
                }
            }
            CLOSING_DOOR => {
                if self.units[id].door.is_open() {
                    self.apc_close_door(id);
                }
                if self.units[id].door.is_closed() {
                    self.assign_mission(object, Mission::Guard);
                }
            }
            _ => {}
        }
        TICKS_PER_SECOND
    }

    /// A destroyed vehicle's passengers: each soldier climbs out where it
    /// stood if it can, looks round and scatters; the rest die with it,
    /// counted as the attacker's kills.
    ///
    /// port: UNIT.CPP UnitClass::Take_Damage (the passengers)
    pub(crate) fn unit_lose_passengers(&mut self, id: usize, source: Option<ObjectRef>) {
        let coord = self.units[id].coord;
        while let Some(passenger) = self.unit_detach_object(id) {
            if let ObjectRef::Infantry(p) = passenger
                && self.infantry_unlimbo(p, coord, DIR_N, false)
            {
                // (Not in the original, where they're as good as new.)
                self.wound(p);
                self.look(passenger, false);
                self.infantry_scatter(p, 0, true, false);
            } else {
                self.record_the_kill(passenger, source);
                self.delete_limbo_object(passenger);
            }
        }
    }

    /// Takes the first passenger out of an aircraft's hold (still in limbo).
    ///
    /// port: CARGO.CPP CargoClass::Detach_Object
    pub(crate) fn aircraft_detach_object(&mut self, carrier: usize) -> Option<ObjectRef> {
        let cargo = &mut self.aircraft[carrier].cargo;
        (!cargo.is_empty()).then(|| cargo.remove(0))
    }

    /// A landed aircraft lets a passenger out: into the first neighbouring
    /// cell it may enter, looking behind first, then the back corners, the
    /// front corners, ahead, and the sides. The passenger is put down at the
    /// aircraft, walks there, and is held (tethered) until it arrives.
    /// False if it can't be put down.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Exit_Object
    pub(crate) fn aircraft_exit_object(&mut self, id: usize, passenger: ObjectRef) -> bool {
        // Facings: S, SW, SE, NW, NE, N, W, E.
        const TOFACE: [u8; 8] = [4, 5, 3, 7, 1, 0, 6, 2];
        let ObjectRef::Infantry(p) = passenger else {
            unreachable!("only soldiers ride in aircraft")
        };
        let coord = self.aircraft[id].coord;
        let here = i32::from(coord_cell(coord));
        let mut found = None;
        for face in TOFACE {
            let cell = adjacent(here, face as i8);
            if self.infantry_can_enter_cell(p, cell) == MoveType::Ok {
                found = Some((face, cell));
                break;
            }
        }
        // (With nowhere to go, the original reads past its table.)
        let Some((face, cell)) = found else {
            debug_assert!(false, "a passenger with nowhere to get out isn't ported");
            return false;
        };
        if !self.infantry_unlimbo(p, coord, facing_dir(face), false) {
            return false;
        }
        self.assign_mission(passenger, Mission::Move);
        self.assign_destination(passenger, Some(Target::Cell(cell as CellNumber)));
        let object = ObjectRef::Aircraft(id);
        if self.transmit(object, Radio::Hello, Some(passenger)) == Radio::Roger {
            self.transmit(object, Radio::Unload, None);
        }
        self.look(passenger, false);
        true
    }

    /// The cargo plane's unload: pick an airstrip (the one it was sent to,
    /// or the nearest that will take it) and call it up, then fly at it at
    /// full speed, coming down as it closes in; over the runway it drops its
    /// vehicle at the airstrip's first free exit cell (keeping it if there
    /// is none), lets the airstrip go, and leaves. With no airstrip to take
    /// it, it circles, trying again every three seconds, unless the house
    /// has none at all, when it leaves.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Unload (fixed-wing)
    pub(crate) fn cargo_plane_unload(&mut self, id: usize) -> i32 {
        const PICK_AIRSTRIP: i32 = 0;
        const FLY_TO_AIRSTRIP: i32 = 1;
        const BUG_OUT: i32 = 2;
        let object = ObjectRef::Aircraft(id);
        let a = &self.aircraft[id];
        let nav_com = a.nav_com;
        let in_contact = a.radio.is_some();
        match a.missions.status {
            PICK_AIRSTRIP => {
                if self.target_legal(nav_com) && in_contact {
                    self.aircraft[id].missions.status = FLY_TO_AIRSTRIP;
                    return 10;
                }
                let sent_to = match nav_com {
                    Some(Target::Object(ObjectRef::Building(b)))
                        if self.buildings[b].class().name == "AFLD" =>
                    {
                        Some(b)
                    }
                    _ => None,
                };
                let building = sent_to.or_else(|| self.find_docking_bay(object, "AFLD"));
                if let Some(b) = building
                    && self.transmit(object, Radio::Hello, Some(ObjectRef::Building(b)))
                        == Radio::Roger
                {
                    self.aircraft_set_speed(id, 0xFF);
                    self.assign_destination(object, Some(Target::Object(ObjectRef::Building(b))));
                    if let Some(team) = self.aircraft[id].foot.team {
                        self.teams[team].target = self.aircraft[id].nav_com;
                    }
                    self.aircraft[id].missions.status = FLY_TO_AIRSTRIP;
                }
                if self.aircraft[id].missions.status == PICK_AIRSTRIP {
                    let house = self.aircraft[id].house;
                    let afld =
                        td_data::BuildingType::from_name("AFLD").expect("the airstrip exists");
                    if self.houses[house as usize].active_bscan & (1 << afld.id) == 0 {
                        self.assign_mission(object, Mission::Retreat);
                    }
                    let dir = self.rand.irandom(0, 254) as u8;
                    let a = &mut self.aircraft[id];
                    a.facing.desired = dir;
                    a.body_facing.desired = dir;
                    return TICKS_PER_SECOND * 3;
                }
            }
            FLY_TO_AIRSTRIP => {
                let Some(contact) = self.aircraft[id]
                    .radio
                    .filter(|_| self.target_legal(nav_com))
                else {
                    self.aircraft[id].missions.status = PICK_AIRSTRIP;
                    return 1;
                };
                if self.aircraft[id].cargo.is_empty() {
                    self.aircraft[id].missions.status = BUG_OUT;
                    return 1;
                }
                let dock = self.movement_coord(nav_com);
                let here = self.center_coord_of(object);
                let a = &mut self.aircraft[id];
                if !a.facing.is_rotating() {
                    a.facing.desired = crate::coord::direction(here, dock);
                }
                a.body_facing.desired = a.facing.desired;
                let navdist = crate::coord::distance(here, dock);
                a.altitude = FLIGHT_LEVEL;
                if navdist < 0x0600 {
                    let fixed = crate::fixed::cardinal_to_fixed(0x0600, navdist as u32);
                    a.altitude = crate::fixed::fixed_to_cardinal(FLIGHT_LEVEL as u32, fixed) as i32;
                }
                if navdist < 0x0080 {
                    if let Some(cargo) = self.aircraft_detach_object(id) {
                        let ObjectRef::Building(airstrip) = contact else {
                            unreachable!("the cargo plane talks to its airstrip")
                        };
                        if let Some(cell) = self.find_exit_cell(airstrip, cargo) {
                            self.scenario_init += 1;
                            let ObjectRef::Unit(u) = cargo else {
                                unreachable!("the cargo plane carries vehicles")
                            };
                            let at = crate::coord::cell_coord(cell as CellNumber);
                            if !self.unit_unlimbo(u, at, 0, true) {
                                self.aircraft_attach(id, &[cargo]);
                            } else {
                                if self.aircraft[id].house == self.scenario.player {
                                    self.speak("REINFORCEMENTS");
                                }
                                self.units[u].is_a_loaner = false;
                                self.units[u].foot.is_locked = true;
                                self.scatter(cargo, 0, true, false);
                                self.rally(airstrip, cargo);
                            }
                            self.scenario_init -= 1;
                            self.transmit(object, Radio::OverOut, None);
                            self.assign_target(object, None);
                        } else {
                            self.aircraft_attach(id, &[cargo]);
                        }
                    }
                    self.aircraft[id].missions.status = BUG_OUT;
                }
                return 1;
            }
            BUG_OUT => {
                self.assign_mission(object, Mission::Retreat);
                return 1;
            }
            _ => {}
        }
        10
    }

    /// A transport helicopter's unload: find a clear landing zone (near the
    /// reinforcement waypoint if its own isn't), fly there, land, let the
    /// passengers out one at a time (each waiting for the last to get
    /// clear), then fall back on its idle mission. Taken off with
    /// passengers still aboard, it looks for a landing zone again.
    ///
    /// The cargo plane flies in to its airstrip instead (see
    /// [`World::cargo_plane_unload`]).
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Unload
    pub(crate) fn aircraft_mission_unload(&mut self, id: usize) -> i32 {
        if self.aircraft[id].class().is_fixed_wing {
            return self.cargo_plane_unload(id);
        }
        const SEARCH_FOR_LZ: i32 = 0;
        const FLY_TO_LZ: i32 = 1;
        const LAND_ON_LZ: i32 = 2;
        const UNLOAD_PASSENGERS: i32 = 3;
        const TAKE_OFF: i32 = 4;
        let object = ObjectRef::Aircraft(id);
        let a = &self.aircraft[id];
        match a.missions.status {
            SEARCH_FOR_LZ => {
                // (The original also unloads where it stands on reaching
                // `As_Coord(NavCom)`, which with no destination is never.)
                if a.altitude == 0 && self.target_legal(a.nav_com) {
                    self.aircraft[id].missions.status = UNLOAD_PASSENGERS;
                } else if !self.is_lz_clear(id, a.nav_com) {
                    // With no reinforcement waypoint, the original looks near
                    // cell -1, which makes a target that is legal but
                    // nowhere; cell 0 (off the map) stands in for it (see
                    // [`World::new_lz`]). A landed transport then unloads
                    // where it is.
                    let reinf = self.waypoints[crate::trigger::WAYPT_REINF];
                    let near = Target::Cell(if reinf >= 0 { reinf as CellNumber } else { 0 });
                    let lz = self.new_lz(id, Some(near), false);
                    self.assign_destination(object, lz);
                } else if a.altitude == FLIGHT_LEVEL {
                    self.aircraft[id].missions.status = FLY_TO_LZ;
                } else {
                    self.aircraft[id].missions.status = TAKE_OFF;
                }
            }
            FLY_TO_LZ => {
                if self.is_lz_clear(id, a.nav_com) {
                    let distance = self.process_fly_to(id, true);
                    let a = &mut self.aircraft[id];
                    if distance < 0x0100 {
                        a.body_facing.desired = a.pose_dir();
                        if distance < 0x0010 {
                            a.missions.status = LAND_ON_LZ;
                        }
                        return 1;
                    }
                    a.body_facing.desired = a.facing.desired;
                    return 5;
                }
                self.aircraft[id].missions.status = SEARCH_FOR_LZ;
            }
            LAND_ON_LZ => {
                if a.is_taking_off {
                    self.aircraft[id].missions.status = TAKE_OFF;
                } else if self.process_landing(id) {
                    self.aircraft[id].missions.status = UNLOAD_PASSENGERS;
                }
                return 1;
            }
            UNLOAD_PASSENGERS => {
                if !a.is_tethered {
                    if let Some(passenger) = self.aircraft_detach_object(id) {
                        // Out of its cell while the passenger gets out.
                        self.pick_up(object);
                        if !self.aircraft_exit_object(id, passenger) {
                            let ObjectRef::Infantry(p) = passenger else {
                                unreachable!("only soldiers ride in aircraft")
                            };
                            self.delete_limbo_infantry(p);
                        }
                        self.place_down(object);
                        if self.aircraft[id].cargo.is_empty() {
                            self.aircraft_enter_idle_mode(id);
                        }
                    } else {
                        self.aircraft_enter_idle_mode(id);
                    }
                }
            }
            TAKE_OFF => {
                if self.process_take_off(id) {
                    if !self.aircraft[id].cargo.is_empty() {
                        self.aircraft[id].missions.status = SEARCH_FOR_LZ;
                        let a = &self.aircraft[id];
                        let cell = coord_cell(a.coord);
                        if let Some(contact) = a.radio
                            && self.cell_building(cell) == Some(contact)
                        {
                            self.transmit(object, Radio::OverOut, None);
                        }
                    } else {
                        self.aircraft_enter_idle_mode(id);
                    }
                }
                return 1;
            }
            _ => unreachable!("no other unload step"),
        }
        10
    }

    /// The hovercraft unloading: once all its passengers are off, it leaves
    /// the map (out of any team).
    ///
    /// port: UNIT.CPP UnitClass::Mission_Unload (the hovercraft)
    fn hovercraft_mission_unload(&mut self, id: usize) -> i32 {
        match self.units[id].missions.status {
            0 => {
                if self.unload_hovercraft_process(id) {
                    self.units[id].missions.status = 1;
                }
            }
            _ => {
                self.leave_team(ObjectRef::Unit(id));
                self.exit_map(id);
            }
        }
        TICKS_PER_SECOND
    }

    /// Once landed (nowhere left to go, not turning, not holding anyone),
    /// the hovercraft puts all its passengers down at once on its own cell,
    /// spread over the five spots, each heading straight on for the cell
    /// ahead of it at half speed; the second out (or the only one) is held
    /// by radio until clear. Nothing happens if the cell ahead is off the
    /// map, holds a vehicle, or the first passenger couldn't go there.
    /// True once it is empty.
    ///
    /// port: UNIT.CPP UnitClass::Unload_Hovercraft_Process
    fn unload_hovercraft_process(&mut self, id: usize) -> bool {
        let object = ObjectRef::Unit(id);
        let unit = &self.units[id];
        if unit.is_tethered || unit.drive.is_rotating {
            return false;
        }
        let Some(&first) = unit.cargo.first() else {
            return true;
        };
        if self.target_legal(unit.nav_com) {
            return false;
        }
        let (coord, facing) = (unit.coord, unit.facing.current);
        let cell = adjacent(i32::from(coord_cell(coord)), dir_facing(facing) as i8);
        self.foot_mark(object, false);
        let has_unit = self
            .occupiers((cell & 0xFFF) as CellNumber)
            .any(|o| matches!(o, ObjectRef::Unit(_)));
        if self.bounds.contains(cell)
            && !has_unit
            && self.can_enter_cell(first, cell) == MoveType::Ok
        {
            let mut count = 0;
            let mut secondary = None;
            while let Some(u) = self.unit_detach_object(id) {
                if u != first && secondary.is_none() {
                    secondary = Some(u);
                }
                debug_assert!(count < 5, "more than five on a hovercraft isn't ported");
                let at = coord_add(
                    coord & 0xFF00_FF00,
                    crate::infantry::STOPPING_COORD_ABS[count],
                );
                self.scenario_init += 1;
                let placed = match u {
                    ObjectRef::Infantry(i) => self.infantry_unlimbo(i, at, DIR_N, true),
                    ObjectRef::Unit(v) => self.unit_unlimbo(v, at, DIR_N, true),
                    _ => unreachable!("only soldiers and vehicles are carried"),
                };
                if placed {
                    self.assign_mission(u, Mission::Move);
                    let target = Some(Target::Cell(cell as CellNumber));
                    let heading = match u {
                        ObjectRef::Infantry(i) => {
                            self.infantry[i].nav_com = target;
                            self.infantry[i].facing
                        }
                        ObjectRef::Unit(v) => {
                            self.units[v].nav_com = target;
                            self.units[v].facing.current
                        }
                        _ => unreachable!(),
                    };
                    let foot = self.foot_mut(u);
                    foot.path[0] = dir_facing(heading) as i8;
                    foot.path[1] = crate::path::END;
                    foot.speed = 0x80;
                    foot.is_unloading = true;
                    self.look(u, false);
                } else {
                    self.delete_limbo_object(u);
                }
                self.scenario_init -= 1;
                count += 1;
            }
            let held = secondary.unwrap_or(first);
            if self.transmit(object, Radio::Hello, Some(held)) == Radio::Roger {
                self.transmit(object, Radio::Unload, None);
            }
            self.foot_mark(object, true);
            for _ in 0..3 {
                self.sort_ground_layer();
            }
            return false;
        }
        self.foot_mark(object, true);
        false
    }

    /// The hovercraft, with nowhere to go and passengers aboard, heads for
    /// a beach.
    ///
    /// port: UNIT.CPP UnitClass::Find_LZ
    pub(crate) fn find_lz(&mut self, id: usize) {
        let unit = &self.units[id];
        if unit.class().name == "LST"
            && !unit.drive.is_rotating
            && !unit.cargo.is_empty()
            && !self.target_legal(unit.nav_com)
        {
            let cell = self.calculated_cell(crate::reinf::Source::Beach);
            self.assign_destination(ObjectRef::Unit(id), Some(Target::Cell(cell)));
        }
    }

    /// The hovercraft, with nowhere to go, heads straight down off the
    /// bottom of the map, once nothing stands in the three columns below
    /// it. (Only the hovercraft does anything.)
    ///
    /// port: DRIVE.CPP DriveClass::Exit_Map
    pub(crate) fn exit_map(&mut self, id: usize) {
        let object = ObjectRef::Unit(id);
        let unit = &self.units[id];
        if unit.class().name != "LST" || self.target_legal(unit.nav_com) {
            return;
        }
        self.foot_mark(object, false);
        let here = i32::from(coord_cell(self.center_coord_of(object)));
        let (cx, cy) = (here & 63, here >> 6);
        let b = self.bounds;
        for x in cx - 1..=cx + 1 {
            for y in cy + 1..b.y + b.height {
                if self
                    .cell_techno(((y * 64 + x) & 0xFFF) as CellNumber)
                    .is_some()
                {
                    self.foot_mark(object, true);
                    return;
                }
            }
        }
        self.foot_mark(object, true);
        let cell = (b.y + b.height) * 64 + (i32::from(self.units[id].cell()) & 63);
        self.units[id].is_returning = true;
        self.assign_destination(object, Some(Target::Cell(cell as CellNumber)));
    }

    /// Deletes a soldier or vehicle that isn't on the map (carried, or never
    /// placed).
    pub(crate) fn delete_limbo_object(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Infantry(i) => self.delete_limbo_infantry(i),
            ObjectRef::Unit(u) => self.delete_unit(u),
            // An aircraft waiting at its helipad.
            ObjectRef::Aircraft(a) => self.delete_aircraft(a),
            // A building waiting in its factory.
            ObjectRef::Building(b) => {
                self.detach_all(object, true);
                self.buildings.free(b);
            }
            _ => unreachable!("only soldiers, vehicles and factories' products are in limbo"),
        }
    }

    /// Deletes a soldier that isn't on the map (carried, or never placed).
    pub(crate) fn delete_limbo_infantry(&mut self, id: usize) {
        self.leave_team(ObjectRef::Infantry(id));
        self.detach_all(ObjectRef::Infantry(id), true);
        self.infantry.free(id);
    }
}
