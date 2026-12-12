//! Helicopters flying: each tick's turn (turning, moving at their airspeed,
//! climbing and descending), and their missions so far: guarding, flying to
//! a landing zone, and flying home to a helipad.
//!
//! port: AIRCRAFT.CPP AircraftClass (AI, missions, landing zones, radio),
//! FLY.CPP FlyClass

use td_data::{AircraftType, WEAPON_NONE};
use td_formats::{Profile, atoi, strtok};

use crate::aircraft::{Aircraft, FLIGHT_LEVEL};
use crate::combat::{DamageResult, FireError, THREAT_NORMAL};
use crate::coord::{
    Coordinate, cell_coord, coord_add, coord_cell, coord_move, coord_sub, direction, distance,
    xyp_coord,
};
use crate::dir::Facing;
use crate::dir::{Dir, facing_dir};
use crate::fixed::fixed_to_cardinal;
use crate::harvest::{MAX_PASSENGERS, Radio};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// Leptons in a pixel (C++ `PIXEL_LEPTON_W`): an aircraft moves in whole
/// pixels, carrying the rest over.
const PIXEL_LEPTON_W: i32 = 256 / 24;

/// Where a helicopter is in a move (C++ `Mission_Move`'s `Status`).
const VALIDATE_LZ: i32 = 0;
const TAKE_OFF: i32 = 1;
const FLY_TO_LZ: i32 = 2;
const LAND: i32 = 3;

/// Where a helicopter is in an attack (C++ `Mission_Attack`'s `Status`).
const VALIDATE_AZ: i32 = 0;
const PICK_ATTACK_LOCATION: i32 = 1;
const ATTACK_TAKE_OFF: i32 = 2;
const FLY_TO_POSITION: i32 = 3;
const FIRE_AT_TARGET: i32 = 4;
const FIRE_AT_TARGET2: i32 = 5;
const RETURN_TO_BASE: i32 = 6;

/// Where a plane is in a bombing run (C++ `Mission_Hunt`'s `Status`).
const LOOK_FOR_TARGET: i32 = 0;
const FLY_TO_TARGET: i32 = 1;
const DROP_BOMBS: i32 = 2;

/// C++ `ANIM_FBALL1`.
const ANIM_FBALL1: i8 = 0;

/// Where a helicopter is in flying home (C++ `Mission_Enter`'s `Status`).
const ENTER_INITIAL: i32 = 0;
const ENTER_TAKEOFF: i32 = 1;
const ENTER_ALTITUDE: i32 = 2;
const ENTER_TRAVEL: i32 = 3;
const ENTER_LANDING: i32 = 4;

/// Places the scenario's aircraft, in flight.
///
/// port: AIRCRAFT.CPP AircraftClass::Read_INI, AircraftClass::Unlimbo
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("AIRCRAFT") {
        let value = ini.string("AIRCRAFT", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let Some(house) = tokens.next().and_then(House::from_name) else {
            continue;
        };
        let Some(class) = tokens.next().and_then(AircraftType::from_name) else {
            continue;
        };
        // (A drone comes from its team.)
        if class.is_drone() {
            continue;
        }
        // `new AircraftClass`: a heap slot, then the constructor's lemon roll.
        let Ok(id) = world
            .aircraft
            .alloc(Aircraft::new(class, house, world.frame))
        else {
            continue;
        };
        world.aircraft[id].is_a_lemon = world.roll_lemon(house);
        let strength = atoi(tokens.next().unwrap_or_default());
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let dir = atoi(tokens.next().unwrap_or_default()) as Dir;
        if !world.bounds.contains(i32::from(cell)) {
            world.aircraft.free(id);
            continue;
        }
        world.aircraft[id].strength =
            fixed_to_cardinal(u32::from(class.strength), strength as u32) as i16;
        world.aircraft_unlimbo(id, cell_coord(cell), dir);
        if let Some(mission) = Mission::from_name(tokens.next().unwrap_or_default()) {
            world.assign_mission(ObjectRef::Aircraft(id), mission);
        }
    }
}

impl World {
    /// Puts an aircraft on the map: into its cell (even in flight, where it
    /// stays listed in that cell after flying off), onto its layer and into
    /// the logic, with nothing to do yet but fall back on its idle mission.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Unlimbo, FOOT.CPP FootClass::Unlimbo,
    /// TECHNO.CPP TechnoClass::Unlimbo, OBJECT.CPP ObjectClass::Unlimbo (while
    /// a scenario loads)
    pub(crate) fn aircraft_unlimbo(&mut self, id: usize, coord: Coordinate, dir: Dir) {
        let object = ObjectRef::Aircraft(id);
        let a = &mut self.aircraft[id];
        a.is_in_limbo = false;
        a.coord = coord;
        a.foot.is_down = true;
        if !a.class().is_fixed_wing {
            self.place_down(object);
        }
        self.mark_threat(object, true);
        self.submit_to_layer(object);
        self.logic.push(object);
        self.aircraft[id].facing.set(dir);
        self.aircraft_enter_idle_mode(id);
        self.commence(object);
        let a = &mut self.aircraft[id];
        a.foot.is_locked = self.bounds.contains(i32::from(coord_cell(coord)));
        let house = a.house;
        self.revealed(object, house);
        let a = &mut self.aircraft[id];
        a.body_facing.set(dir);
        let (atype, house) = (a.atype, a.house);
        let h = &mut self.houses[house as usize];
        h.ascan |= 1 << atype;
        h.active_ascan |= 1 << atype;
        let a = &mut self.aircraft[id];
        a.stage.set_rate(1);
        a.stage.stage = 0;
        let speed = if a.altitude == FLIGHT_LEVEL { 0xFF } else { 0 };
        self.aircraft_set_speed(id, speed);
    }

    /// Puts an aircraft on the layer its altitude calls for: the ground
    /// layer, sorted, or the top layer.
    ///
    /// port: MAP.CPP MapClass::Submit
    fn submit_to_layer(&mut self, object: ObjectRef) {
        let ObjectRef::Aircraft(id) = object else {
            unreachable!("only aircraft change layers");
        };
        if self.aircraft[id].is_on_ground_layer() {
            self.layer_add(object);
        } else {
            self.top_layer.push(object);
        }
    }

    /// Sets the airspeed, as a fraction (0-255) of the top speed.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Set_Speed, FLY.CPP FlyClass::Fly_Speed
    pub(crate) fn aircraft_set_speed(&mut self, id: usize, speed: i32) {
        let a = &mut self.aircraft[id];
        let max = u32::from(a.class().max_speed);
        a.speed_add = fixed_to_cardinal(max, speed as u32) as u8;
    }

    /// Moves the aircraft at its airspeed the way it flies, a pixel at a
    /// time. Returns whether it moved (or hit the edge of the world, where it
    /// stays).
    ///
    /// port: FLY.CPP FlyClass::Physics
    pub(crate) fn aircraft_physics(&mut self, id: usize) -> bool {
        let a = &mut self.aircraft[id];
        if a.speed_add == 0 {
            return false;
        }
        let actual = i32::from(a.speed_add) + a.speed_accum;
        let rem = actual % PIXEL_LEPTON_W;
        a.speed_accum = rem;
        if actual / PIXEL_LEPTON_W == 0 {
            return false;
        }
        let old = a.coord;
        let new = coord_move(old, a.facing.current, (actual - rem) as u16);
        if new == old {
            return false;
        }
        a.coord = if new & 0xC000_C000 != 0 { old } else { new };
        true
    }

    /// An aircraft's turn: its mission (unless landing or taking off), the
    /// door, reloading, the rotor, then turning, flying, and climbing or
    /// descending, which moves it between the ground and top layers. Coming
    /// down to the ground it is held by its radio contact and goes into its
    /// cell; leaving it, it is let go and comes out. Once inside the map it
    /// may not leave.
    ///
    /// Not ported yet: aircraft that see (none can), the cargo plane's late
    /// start, leaving the map on retreat, and transports' passengers.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::AI, TECHNO.CPP TechnoClass::AI
    pub(crate) fn aircraft_ai(&mut self, id: usize) {
        let object = ObjectRef::Aircraft(id);
        // Not in the original.
        if self.aircraft[id].drone.is_some() {
            self.drone_ai(id);
            return;
        }
        if !self.aircraft[id].is_landing && !self.aircraft[id].is_taking_off {
            self.commence(object);
        }
        self.mission_ai(object);
        let Some(a) = self.aircraft.get_mut(id) else {
            return;
        };
        a.door.ai();
        if a.arms.arm != 0 {
            a.arms.arm -= 1;
        }
        a.stage.graphic_logic();
        if !a.is_landing && !a.is_taking_off {
            self.commence(object);
        }

        let a = &mut self.aircraft[id];
        let class = a.class();
        debug_assert_eq!(class.sight_range, 0, "aircraft that see aren't ported");
        let rot = i32::from(class.rot);
        a.facing.rotation_adjust(rot);
        if class.is_fixed_wing {
            a.body_facing = a.facing;
        }
        a.body_facing.rotation_adjust(rot);
        let was = self.aircraft[id].cell();
        self.aircraft_physics(id);
        // Not in the original: with the aircraft sight extra, a move into
        // a new cell looks around (as a vehicle does).
        if self.rules.aircraft_sight && self.aircraft[id].cell() != was {
            self.look(object, false);
        }

        let a = &self.aircraft[id];
        if a.door.is_closed() && (a.is_landing || a.is_taking_off) {
            let was_ground = a.is_on_ground_layer();
            let a = &mut self.aircraft[id];
            if a.is_landing {
                if a.altitude != 0 {
                    a.altitude -= 1;
                }
                if a.altitude == 0 {
                    a.is_landing = false;
                    self.aircraft_set_speed(id, 0);
                    let a = &self.aircraft[id];
                    let contact = a.radio;
                    if self.target_legal(a.nav_com)
                        && self.as_techno(a.nav_com) == contact
                        && contact.is_some()
                        && self.transmit(object, Radio::ImIn, None) != Radio::Roger
                    {
                        self.aircraft_scatter(id);
                    }
                }
            }
            let a = &mut self.aircraft[id];
            if a.is_taking_off {
                a.altitude += 1;
                if a.altitude >= FLIGHT_LEVEL {
                    a.altitude = FLIGHT_LEVEL;
                    a.is_taking_off = false;
                }
            }
            let now_ground = self.aircraft[id].is_on_ground_layer();
            if was_ground != now_ground {
                let cell = self.aircraft[id].cell();
                if now_ground && !self.is_lz_clear(id, Some(Target::Cell(cell))) {
                    let a = &mut self.aircraft[id];
                    a.is_taking_off = true;
                    a.altitude += 1;
                } else {
                    if was_ground {
                        self.layer.remove(object);
                    } else {
                        self.top_layer.retain(|&o| o != object);
                    }
                    self.submit_to_layer(object);
                    if now_ground {
                        self.assign_destination(object, None);
                        self.transmit(object, Radio::Tether, None);
                        self.place_down(object);
                        let house = self.aircraft[id].house;
                        if self.is_human(house) {
                            self.sight_from(house, cell, 1, false);
                        }
                    } else {
                        self.transmit(object, Radio::Untether, None);
                        self.pick_up(object);
                        let a = &self.aircraft[id];
                        if let Some(contact) = a.radio
                            && self.target_legal(a.nav_com)
                            && a.nav_com != Some(Target::Object(contact))
                        {
                            self.transmit(object, Radio::OverOut, None);
                        }
                    }
                }
            }
        }

        let a = &mut self.aircraft[id];
        if self.bounds.contains(i32::from(a.cell())) {
            a.foot.is_locked = true;
        } else if a.missions.current == Some(Mission::Retreat) {
            // Off the map on its way out, it is gone, with its passengers.
            // A civilian aboard (not the technician) counts as evacuated.
            let evacuated = self.aircraft[id].cargo.iter().any(|&p| {
                matches!(p, ObjectRef::Infantry(i)
                    if self.infantry[i].class().is_civilian && !self.infantry[i].is_technician)
            });
            if evacuated {
                let house = self.aircraft[id].house;
                self.houses[house as usize].is_civ_evacuated = true;
            }
            // The cargo plane's house gets back what it couldn't deliver.
            if self.aircraft[id].class().name == "C17" {
                let house = self.aircraft[id].house;
                let cost: i32 = self.aircraft[id]
                    .cargo
                    .iter()
                    .map(|&p| match p {
                        ObjectRef::Unit(u) => i32::from(self.units[u].class().cost),
                        ObjectRef::Infantry(i) => i32::from(self.infantry[i].class().cost),
                        _ => 0,
                    })
                    .sum();
                self.credits[house as usize] += cost;
            }
            self.stun(object);
            self.delete_aircraft(id);
        }
    }

    /// What an aircraft does with nothing else to do. On the ground, a
    /// loaned one unloads its passengers, or (empty) leaves its team and
    /// goes home; any other guards. In the air: with passengers, a loaned
    /// one unloads at a good landing zone (or, in a team, waits), and any
    /// other flies there; empty, a loaned one leaves its team, and then an
    /// armed one flies home to a helipad (or, with none to take it, lands
    /// by its base; a computer's loaned one out of ammunition goes home),
    /// and an unarmed one lands by its base (unless in a team, which leads
    /// it).
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Enter_Idle_Mode
    pub(crate) fn aircraft_enter_idle_mode(&mut self, id: usize) {
        let object = ObjectRef::Aircraft(id);
        if self.is_drone(object) {
            self.drone_stops(id);
            return;
        }
        let a = &self.aircraft[id];
        let class = a.class();
        let loaner = a.is_a_loaner;
        let attached = !a.cargo.is_empty();
        let team = a.foot.team;
        let mission = if a.is_on_ground_layer() {
            if loaner {
                if attached {
                    Mission::Unload
                } else {
                    self.leave_team(object);
                    Mission::Retreat
                }
            } else {
                self.assign_destination(object, None);
                self.assign_target(object, None);
                Mission::Guard
            }
        } else if attached {
            if loaner {
                if team.is_some() {
                    Mission::Guard
                } else {
                    let lz = self.good_lz(id);
                    self.assign_destination(object, Some(lz));
                    Mission::Unload
                }
            } else {
                let lz = self.good_lz(id);
                self.assign_destination(object, Some(lz));
                Mission::Move
            }
        } else {
            if loaner {
                self.leave_team(object);
            }
            let a = &self.aircraft[id];
            if class.primary != WEAPON_NONE {
                if a.arms.ammo == 0 && !self.is_human(a.house) && loaner {
                    Mission::Retreat
                } else {
                    let on_pad = matches!(a.radio, Some(ObjectRef::Building(b))
                        if self.buildings[b].class().name == "HPAD");
                    if on_pad {
                        Mission::Enter
                    } else {
                        let pad = self.find_docking_bay(object, "HPAD");
                        self.assign_destination(object, None);
                        if let Some(pad) = pad
                            && self.transmit(object, Radio::Hello, Some(ObjectRef::Building(pad)))
                                == Radio::Roger
                        {
                            Mission::Enter
                        } else {
                            let lz = self.good_lz(id);
                            self.assign_destination(object, Some(lz));
                            Mission::Move
                        }
                    }
                }
            } else {
                if self.aircraft[id].foot.team.is_some() {
                    return;
                }
                let lz = self.good_lz(id);
                self.assign_destination(object, Some(lz));
                Mission::Move
            }
        };
        self.assign_mission(object, mission);
        self.commence(object);
    }

    /// Guarding. In the air, one in a team waits for the team to send it
    /// somewhere; any other finds somewhere to land (an unarmed one right
    /// where it is). The player's aircraft do nothing more; the
    /// computer's, landed, go to a repair bay when badly hurt (with money to
    /// pay it), rearm at a helipad when out of ammunition,
    /// attack their target, and off a helipad take off again; on one they
    /// guard as soldiers do.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Guard
    pub(crate) fn aircraft_mission_guard(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Aircraft(id);
        let a = &self.aircraft[id];
        let class = a.class();
        if a.altitude == FLIGHT_LEVEL {
            // In a team, it waits for the team to send it somewhere.
            if a.foot.team.is_some() {
                if self.target_legal(a.nav_com) {
                    self.assign_mission(object, Mission::Move);
                }
                return TICKS_PER_SECOND;
            }
            if class.primary == WEAPON_NONE {
                let here = Target::Cell(a.cell());
                self.assign_destination(object, Some(here));
                self.assign_mission(object, Mission::Move);
            } else {
                self.aircraft_enter_idle_mode(id);
            }
            return 1;
        }
        if self.is_human(a.house) {
            return TICKS_PER_SECOND;
        }
        // Nod mission 7's GDI helicopter is meant to be captured, so it stays put.
        if self.scenario.number == 7 && a.house == House::Good {
            return TICKS_PER_SECOND * 20;
        }
        let strength = i32::from(a.strength) as u32;
        if self.available_money(a.house) >= 100
            && crate::fixed::cardinal_to_fixed(u32::from(class.strength), strength) <= 0x80
            && a.radio
                .is_none_or(|contact| a.altitude == 0 && !self.is_repair_bay(contact))
            && let Some(bay) = self.find_friendly_docking_bay(object, "FIX", true)
        {
            let bay = Target::Object(ObjectRef::Building(bay));
            self.assign_destination(object, Some(bay));
            self.assign_target(object, None);
            self.assign_mission(object, Mission::Enter);
            return 1;
        }
        let a = &self.aircraft[id];
        if a.arms.ammo == 0
            && class.primary != WEAPON_NONE
            && a.radio.is_none()
            && let Some(pad) = self.find_docking_bay(object, "HPAD")
        {
            self.assign_destination(object, Some(Target::Object(ObjectRef::Building(pad))));
            self.assign_target(object, None);
            self.assign_mission(object, Mission::Enter);
            return 1;
        }
        let a = &self.aircraft[id];
        if self.target_legal(a.tar_com) {
            self.assign_mission(object, Mission::Attack);
            return 1;
        }
        if class.primary == WEAPON_NONE {
            return TICKS_PER_SECOND * 3;
        }
        if a.altitude == 0 && a.radio.is_none() {
            self.aircraft_scatter(id);
            return TICKS_PER_SECOND * 3;
        }
        self.foot_mission_guard(object)
    }

    /// Flying to a landing zone: check it (finding another if it is taken),
    /// take off, fly there slowing down, turn to face the target or park,
    /// and land.
    ///
    /// Not ported yet: planes.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Move
    pub(crate) fn aircraft_mission_move(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Aircraft(id);
        if self.aircraft[id].class().is_fixed_wing {
            // A fixed-wing plane has nowhere to land, so it leaves. (The
            // cargo plane is sent to its airstrip with an unload mission.)
            self.assign_mission(object, Mission::Retreat);
            self.commence(object);
            return 1;
        }
        let nav_com = self.aircraft[id].nav_com;
        match self.aircraft[id].missions.status {
            VALIDATE_LZ => {
                if !self.target_legal(nav_com) {
                    self.aircraft_enter_idle_mode(id);
                } else if !self.is_lz_clear(id, nav_com)
                    || !self.cell_seems_ok(id, self.target_cell(nav_com))
                {
                    let lz = self.new_lz(id, nav_com, false);
                    self.assign_destination(object, lz);
                } else {
                    self.aircraft[id].missions.status = TAKE_OFF;
                }
            }
            TAKE_OFF => {
                if !self.target_legal(nav_com) {
                    self.aircraft[id].missions.status = VALIDATE_LZ;
                } else {
                    if self.process_take_off(id) {
                        self.over_out_leaving_pad(id);
                        self.aircraft[id].missions.status = FLY_TO_LZ;
                    }
                    return 1;
                }
            }
            FLY_TO_LZ => {
                if self.is_lz_clear(id, nav_com) {
                    let distance = self.process_fly_to(id, true);
                    if distance < 0x0080 {
                        self.face_target_or_pose(id);
                        if distance < 0x0010 {
                            self.aircraft[id].missions.status = LAND;
                        }
                        return 1;
                    }
                    self.face_destination(id);
                } else {
                    let lz = self.new_lz(id, nav_com, false);
                    self.assign_destination(object, lz);
                    if !self.target_legal(self.aircraft[id].nav_com) {
                        self.aircraft[id].missions.status = LAND;
                    }
                }
                return 1;
            }
            LAND => {
                if self.aircraft[id].is_taking_off {
                    let lz = self.new_lz(id, nav_com, false);
                    self.assign_destination(object, lz);
                    self.aircraft[id].missions.status = TAKE_OFF;
                }
                if self.process_landing(id) && self.aircraft[id].missions.queued.is_none() {
                    self.aircraft_enter_idle_mode(id);
                }
                return 1;
            }
            _ => {}
        }
        TICKS_PER_SECOND
    }

    /// Flying home to a helipad, or to a repair bay: take off if landed, make
    /// contact (giving up if refused), fly there as it directs, and land; the
    /// pad then rearms it, or the bay repairs it.
    ///
    /// Not ported yet: landing in a transport.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Enter
    pub(crate) fn aircraft_mission_enter(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Aircraft(id);
        match self.aircraft[id].missions.status {
            ENTER_INITIAL => {
                let a = &self.aircraft[id];
                self.aircraft[id].missions.status = if a.altitude < FLIGHT_LEVEL || a.is_landing {
                    ENTER_TAKEOFF
                } else {
                    ENTER_ALTITUDE
                };
            }
            ENTER_TAKEOFF => {
                if self.process_take_off(id) {
                    self.over_out_leaving_pad(id);
                    self.aircraft[id].missions.status = ENTER_ALTITUDE;
                }
            }
            ENTER_ALTITUDE => {
                if self.aircraft[id].radio.is_some() {
                    self.aircraft[id].missions.status = ENTER_TRAVEL;
                } else {
                    let tech = self.as_techno(self.aircraft[id].nav_com);
                    if let Some(tech) = tech
                        && self.transmit(object, Radio::CanLoad, Some(tech)) == Radio::Roger
                    {
                        self.transmit(object, Radio::Hello, Some(tech));
                        self.transmit(object, Radio::Docking, None);
                        self.aircraft[id].missions.status = ENTER_TRAVEL;
                    } else {
                        self.assign_destination(object, None);
                        self.aircraft_enter_idle_mode(id);
                    }
                }
            }
            ENTER_TRAVEL => {
                self.transmit(object, Radio::Docking, None);
                if self.aircraft[id].radio.is_none() {
                    self.assign_destination(object, None);
                    self.aircraft_enter_idle_mode(id);
                } else {
                    let distance = self.process_fly_to(id, true);
                    if distance < 0x0080 {
                        self.face_target_or_pose(id);
                        if distance < 0x0010 {
                            self.aircraft[id].missions.status = ENTER_LANDING;
                        }
                    } else {
                        self.face_destination(id);
                        return 3;
                    }
                }
            }
            ENTER_LANDING => {
                if self.aircraft[id].is_taking_off {
                    self.assign_destination(object, None);
                    self.aircraft_enter_idle_mode(id);
                }
                if self.process_landing(id) {
                    match self.transmit(object, Radio::ImIn, None) {
                        Radio::Roger => self.assign_mission(object, Mission::Guard),
                        Radio::Attach => {
                            debug_assert!(false, "landing in a transport isn't ported");
                        }
                        _ => self.aircraft_enter_idle_mode(id),
                    }
                }
            }
            _ => {}
        }
        1
    }

    /// Having taken off from its radio contact's pad, it ends the contact.
    fn over_out_leaving_pad(&mut self, id: usize) {
        let a = &self.aircraft[id];
        if a.radio.is_some() && self.cell_building(a.cell()) == a.radio {
            self.transmit(ObjectRef::Aircraft(id), Radio::OverOut, None);
        }
    }

    /// Near the landing zone, it turns to face its target, or to park.
    fn face_target_or_pose(&mut self, id: usize) {
        let object = ObjectRef::Aircraft(id);
        let a = &self.aircraft[id];
        let dir = if self.target_legal(a.tar_com) {
            self.direction_to(object, a.tar_com.expect("a legal target"))
        } else {
            a.pose_dir()
        };
        self.aircraft[id].body_facing.desired = dir;
    }

    /// On the way, its body points from its nose towards the destination.
    fn face_destination(&mut self, id: usize) {
        let to = self.as_coord(self.aircraft[id].nav_com);
        let dir = direction(self.aircraft_fire_coord(id), to);
        self.aircraft[id].body_facing.desired = dir;
    }

    /// Where its shots come from: a quarter cell ahead of its body, at its
    /// altitude.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Fire_Coord
    pub(crate) fn aircraft_fire_coord(&self, id: usize) -> Coordinate {
        let a = &self.aircraft[id];
        let up = coord_add(xyp_coord(0, -a.altitude), a.coord);
        coord_move(up, a.body_facing.current, 0x40)
    }

    /// Heads for its destination (a building's landing spot, or a place),
    /// slowing down on the approach if asked, and stopping once there.
    /// Returns the distance left, 0 once there.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Process_Fly_To
    pub(crate) fn process_fly_to(&mut self, id: usize, slowdown: bool) -> i32 {
        let a = &self.aircraft[id];
        let coord = match a.nav_com {
            Some(Target::Object(ObjectRef::Building(b))) => self.docking_coord(b),
            target => self.as_coord(target),
        };
        let mut distance = distance(a.coord, coord);
        let dir = direction(a.coord, coord);
        self.aircraft[id].facing.desired = dir;
        if slowdown {
            let speed = (distance.min(0x0300) / 3).clamp(0x0020, 0x00FF);
            // The original compares against the ground speed, which aircraft
            // never change, so this always happens.
            if i32::from(self.aircraft[id].foot.speed) != speed {
                self.aircraft_set_speed(id, speed);
            }
        }
        if distance < 0x0010 {
            if slowdown {
                self.aircraft_set_speed(id, 0);
            }
            distance = 0;
        }
        distance
    }

    /// Where an aircraft comes to on a building: the helipad's pad, the
    /// airstrip's runway.
    ///
    /// port: BUILDING.CPP BuildingClass::Docking_Coord
    pub(crate) fn docking_coord(&self, id: usize) -> Coordinate {
        let b = &self.buildings[id];
        match b.class().name {
            "HPAD" => coord_add(b.coord, xyp_coord(24, 18)),
            "AFLD" => coord_add(b.coord, xyp_coord(18, 30)),
            // port: OBJECT.CPP ObjectClass::Docking_Coord
            _ => b.center_coord(),
        }
    }

    /// One step of taking off: the door shut, then climbing (in the AI),
    /// turning towards the destination halfway up and speeding up near the
    /// top. Returns true at flight level.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Process_Take_Off
    pub(crate) fn process_take_off(&mut self, id: usize) -> bool {
        let object = ObjectRef::Aircraft(id);
        let a = &mut self.aircraft[id];
        a.is_landing = false;
        a.is_taking_off = true;
        match a.altitude {
            0 => {
                a.door.close(5, 4);
                a.facing = a.body_facing;
            }
            12 => {
                let nav_com = a.nav_com;
                let to = self.as_coord(nav_com);
                let dir = direction(self.center_coord_of(object), to);
                self.aircraft[id].facing.desired = dir;
            }
            16 => {
                a.body_facing.desired = a.facing.desired;
                self.aircraft_set_speed(id, 0x20);
            }
            20 => self.aircraft_set_speed(id, 0x40),
            FLIGHT_LEVEL => {
                self.aircraft_set_speed(id, 0xFF);
                self.aircraft[id].is_taking_off = false;
                return true;
            }
            _ => {}
        }
        false
    }

    /// One step of landing: descending (in the AI), stopping halfway down.
    /// Returns true once on the ground.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Process_Landing
    pub(crate) fn process_landing(&mut self, id: usize) -> bool {
        let a = &mut self.aircraft[id];
        a.is_taking_off = false;
        a.is_landing = true;
        match a.altitude {
            0 => {
                a.is_landing = false;
                return true;
            }
            12 => self.aircraft_set_speed(id, 0),
            _ => {}
        }
        false
    }

    /// Takes off (if landed) and finds something else to do.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Scatter
    pub(crate) fn aircraft_scatter(&mut self, id: usize) {
        let a = &mut self.aircraft[id];
        if a.is_landing || a.altitude == 0 {
            a.is_landing = false;
            a.is_taking_off = true;
        }
        self.aircraft_enter_idle_mode(id);
    }

    /// Where a target is, or 0 for none (C++ `As_Coord`).
    fn as_coord(&self, target: Option<Target>) -> Coordinate {
        target.map_or(0, |t| self.target_coord(t))
    }

    /// The cell a target is in (C++ `As_Cell`).
    pub(crate) fn target_cell(&self, target: Option<Target>) -> CellNumber {
        match target {
            Some(Target::Cell(cell)) => cell,
            Some(target) => coord_cell(self.target_coord(target)),
            None => 0,
        }
    }

    /// Whether the aircraft can land at a target: a cell on the map with
    /// nothing in it but itself or its radio contact, and clear ground.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Is_LZ_Clear
    pub(crate) fn is_lz_clear(&self, id: usize, target: Option<Target>) -> bool {
        if !self.target_legal(target) {
            return false;
        }
        let cell = self.target_cell(target);
        if !self.bounds.contains(i32::from(cell)) {
            return false;
        }
        if let Some(object) = self.cell_object(cell) {
            let a = &self.aircraft[id];
            return object == ObjectRef::Aircraft(id) || a.radio == Some(object);
        }
        self.cells[usize::from(cell)].is_generally_clear(self.scenario_init > 0)
    }

    /// Whether no other aircraft is in the cell or heading for it.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Cell_Seems_Ok
    fn cell_seems_ok(&self, id: usize, cell: CellNumber) -> bool {
        self.cell_seems_ok_strict(id, cell, false)
    }

    /// [`World::cell_seems_ok`], counting the aircraft itself if `strict`.
    fn cell_seems_ok_strict(&self, id: usize, cell: CellNumber, strict: bool) -> bool {
        let target = Some(Target::Cell(cell));
        !self.aircraft.iter().any(|(other, air)| {
            (strict || other != id)
                && !air.is_in_limbo
                && (air.cell() == cell || air.nav_com == target)
        })
    }

    /// Where to land with nowhere better: by the nearest of its own
    /// buildings (helipads count as four times nearer), or where it is.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Good_LZ
    fn good_lz(&self, id: usize) -> Target {
        let a = &self.aircraft[id];
        let mut best = None;
        let mut bestdist = -1;
        for (b, building) in self.buildings.iter() {
            if building.is_in_limbo || building.house != a.house {
                continue;
            }
            let mut dist = distance(a.coord, self.object_target_coord(ObjectRef::Building(b)));
            if building.class().name == "HPAD" {
                dist /= 4;
            }
            if bestdist == -1 || dist < bestdist {
                bestdist = dist;
                best = Some(coord_cell(building.center_coord()));
            }
        }
        Target::Cell(best.unwrap_or_else(|| a.cell()))
    }

    /// A clear landing zone near a taken one: rings of eight points a cell
    /// further out each time, starting from a random compass point (north,
    /// if `stable`). The old one if it is fine, or nothing is found.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::New_LZ
    pub(crate) fn new_lz(
        &mut self,
        id: usize,
        oldlz: Option<Target>,
        stable: bool,
    ) -> Option<Target> {
        if !self.target_legal(oldlz)
            || (self.is_lz_clear(id, oldlz) && self.cell_seems_ok(id, self.target_cell(oldlz)))
        {
            return oldlz;
        }
        // Cell 0 stands for the original's cell -1 target, whose coordinate
        // is 0 (see [`World::aircraft_mission_unload`]).
        let coord = if oldlz == Some(Target::Cell(0)) {
            0
        } else {
            self.as_coord(oldlz)
        };
        for radius in 0..16 {
            let modifier = if stable {
                0
            } else {
                self.rand.irandom(0, 7) as u8
            };
            let mut lastcell = None;
            for facing in 0..8u8 {
                let dir = facing_dir(facing.wrapping_add(modifier));
                let newcell = coord_cell(coord_move(coord, dir, (radius * 256) as u16));
                if self.bounds.contains(i32::from(newcell)) {
                    let target = Some(Target::Cell(newcell));
                    if Some(newcell) != lastcell
                        && self.is_lz_clear(id, target)
                        && self.cell_seems_ok(id, newcell)
                    {
                        return target;
                    }
                    lastcell = Some(newcell);
                }
            }
        }
        oldlz
    }

    /// How an aircraft answers the radio: whether it is ready (armed and
    /// with nothing to attack), whether it has somewhere to go, and a
    /// transport taking on passengers.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Receive_Message
    pub(crate) fn aircraft_receive(
        &mut self,
        id: usize,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
    ) -> Radio {
        let object = ObjectRef::Aircraft(id);
        match message {
            Radio::Prepared => {
                let a = &self.aircraft[id];
                if self.target_legal(a.tar_com) {
                    return Radio::Negative;
                }
                let full = i32::from(a.class().ammo);
                return if (a.altitude == 0 && a.arms.ammo == full)
                    || (a.altitude > 0 && a.arms.ammo > 0)
                {
                    Radio::Roger
                } else {
                    Radio::Negative
                };
            }
            Radio::RunAway => {
                let a = &mut self.aircraft[id];
                if a.is_landing {
                    a.is_landing = false;
                    a.is_taking_off = true;
                }
                self.aircraft_scatter(id);
                return self.foot_receive(object, from, message, param);
            }
            Radio::MoveHere => {
                self.foot_receive(object, from, message, param);
                if let Some(Target::Object(ObjectRef::Building(b))) = *param {
                    if self.transmit(object, Radio::CanLoad, Some(ObjectRef::Building(b)))
                        != Radio::Roger
                    {
                        return Radio::Negative;
                    }
                    self.assign_mission(object, Mission::Enter);
                } else {
                    self.assign_mission(object, Mission::Move);
                }
                self.assign_destination(object, *param);
                self.commence(object);
                return Radio::Roger;
            }
            Radio::NeedToMove => {
                self.foot_receive(object, from, message, param);
                let a = &self.aircraft[id];
                return if !self.target_legal(a.nav_com) && !a.is_taking_off && !a.is_landing {
                    Radio::Roger
                } else {
                    Radio::Negative
                };
            }
            // A passenger is aboard; the door shuts once the hold is full. A
            // civilian (not the technician) aboard is flown off the map.
            Radio::ImIn => {
                if self.aircraft[id].cargo.len() == MAX_PASSENGERS {
                    self.aircraft[id].door.close(5, 4);
                }
                if let ObjectRef::Infantry(i) = from
                    && self.infantry[i].class().is_civilian
                    && !self.infantry[i].is_technician
                {
                    self.assign_mission(object, Mission::Retreat);
                }
                return Radio::Attach;
            }
            // A passenger checking in: a landed transport with room opens
            // its door, and sends it to a clear cell beside it; once it's
            // there, holds it and calls it aboard.
            Radio::Docking => {
                let a = &self.aircraft[id];
                if a.class().is_transporter && a.cargo.len() < MAX_PASSENGERS {
                    self.foot_receive(object, from, message, param);
                    let a = &mut self.aircraft[id];
                    if !a.is_tethered && !a.is_landing && !a.is_taking_off && a.altitude == 0 {
                        a.door.open(5, 4);
                        if self.transmit(object, Radio::NeedToMove, Some(from)) == Radio::Roger {
                            match self.aircraft_desired_load_dir(id, from) {
                                None => {
                                    self.transmit(object, Radio::OverOut, Some(from));
                                }
                                Some(cell) => {
                                    *param = Some(Target::Cell(cell));
                                    if self.transmit_message(
                                        object,
                                        Radio::MoveHere,
                                        param,
                                        Some(from),
                                    ) == Radio::YeaNowWhat
                                    {
                                        *param = Some(Target::Object(object));
                                        self.transmit(object, Radio::Tether, None);
                                        if self.transmit_message(
                                            object,
                                            Radio::MoveHere,
                                            param,
                                            Some(from),
                                        ) != Radio::Roger
                                        {
                                            self.transmit(object, Radio::OverOut, Some(from));
                                        } else if let Some(contact) = self.aircraft[id].radio {
                                            self.selection.retain(|&o| o != contact);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Radio::Roger;
                }
            }
            // May the sender come aboard? A landed transport with room, not
            // busy with another, says yes to its own side.
            Radio::CanLoad => {
                return if self.aircraft_can_load(id, from) {
                    Radio::Roger
                } else {
                    Radio::Negative
                };
            }
            _ => {}
        }
        self.foot_receive(object, from, message, param)
    }

    /// Whether the aircraft would take the object aboard.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Receive_Message (RADIO_CAN_LOAD)
    pub(crate) fn aircraft_can_load(&self, id: usize, from: ObjectRef) -> bool {
        let a = &self.aircraft[id];
        a.radio.is_none()
            && a.class().is_transporter
            && a.cargo.len() < MAX_PASSENGERS
            && self.owner_of(from) == Some(a.house)
            && a.altitude == 0
    }

    /// Where passengers line up to board: the first cell around the
    /// helicopter, from the south both ways round to the north, on the map
    /// and clear (or where the passenger already is).
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Desired_Load_Dir
    fn aircraft_desired_load_dir(&self, id: usize, passenger: ObjectRef) -> Option<CellNumber> {
        const FACING_S: i8 = 4;
        let center = i32::from(coord_cell(self.center_coord_of(ObjectRef::Aircraft(id))));
        let at = i32::from(coord_cell(self.center_coord_of(passenger)));
        let init = self.scenario_init > 0;
        let mut moveto = 0;
        for sweep in 0..FACING_S {
            for face in [FACING_S + sweep, FACING_S - sweep] {
                moveto = crate::path::adjacent(center, face);
                if self.bounds.contains(moveto)
                    && (at == moveto || self.cells[moveto as usize].is_generally_clear(init))
                {
                    return Some(moveto as CellNumber);
                }
            }
        }
        // (The original leaves the last cell tried, north-east of the
        // helicopter, whether it's any good or not.)
        (moveto != 0).then_some(moveto as CellNumber)
    }

    /// Attacking its target: pick a spot within range (one of the two
    /// nearest, at random), take off, fly there, turn on the target and fire
    /// twice, then pick another spot while it has ammunition left; out of
    /// it, or with the target gone, fall back on its idle mission (home to
    /// rearm).
    ///
    /// Not ported yet: planes, and cloaked targets.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Attack
    pub(crate) fn aircraft_mission_attack(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Aircraft(id);
        if self.aircraft[id].class().is_fixed_wing {
            self.assign_mission(object, Mission::Hunt);
            return 1;
        }
        let tar_com = self.aircraft[id].tar_com;
        let legal = self.target_legal(tar_com);
        match self.aircraft[id].missions.status {
            VALIDATE_AZ => {
                self.aircraft[id].missions.status = if legal {
                    PICK_ATTACK_LOCATION
                } else {
                    RETURN_TO_BASE
                };
            }
            PICK_ATTACK_LOCATION => {
                if !legal {
                    self.aircraft[id].missions.status = RETURN_TO_BASE;
                } else {
                    let spot = self.good_fire_location(id, tar_com);
                    self.assign_destination(object, spot);
                    self.aircraft[id].missions.status =
                        if self.target_legal(self.aircraft[id].nav_com) {
                            ATTACK_TAKE_OFF
                        } else {
                            RETURN_TO_BASE
                        };
                }
            }
            ATTACK_TAKE_OFF => {
                if !legal {
                    self.aircraft[id].missions.status = RETURN_TO_BASE;
                } else {
                    if self.process_take_off(id) {
                        self.aircraft[id].missions.status = FLY_TO_POSITION;
                        self.over_out_leaving_pad(id);
                        // Head off whichever way the body is turning to.
                        let to = self.as_coord(self.aircraft[id].nav_com);
                        let dir = direction(self.center_coord_of(object), to);
                        let body = self.aircraft[id].body_facing.current;
                        let diff = self.aircraft[id].body_facing.difference_to(dir);
                        self.aircraft[id].facing = Facing::new(body.wrapping_add(diff as u8));
                    }
                    return 1;
                }
            }
            FLY_TO_POSITION => {
                if legal {
                    if !self.target_legal(self.aircraft[id].nav_com) {
                        self.aircraft[id].missions.status = PICK_ATTACK_LOCATION;
                        return 1;
                    }
                    let distance = self.process_fly_to(id, true);
                    if distance < 0x0200 {
                        let dir = self.direction_to(object, tar_com.expect("a legal target"));
                        self.aircraft[id].body_facing.desired = dir;
                        if distance < 0x0010 {
                            self.aircraft[id].missions.status = FIRE_AT_TARGET;
                            self.assign_destination(object, None);
                        }
                    } else {
                        self.face_destination(id);
                        return 1;
                    }
                } else {
                    self.aircraft[id].missions.status = RETURN_TO_BASE;
                }
                return 1;
            }
            FIRE_AT_TARGET => {
                if !legal {
                    self.aircraft[id].missions.status = RETURN_TO_BASE;
                    return 1;
                }
                self.aircraft[id].arms.is_second_shot = false;
                self.face_target(id);
                self.aircraft[id].missions.status = match self.can_fire(object, tar_com, 0) {
                    FireError::Ok => {
                        self.aircraft_fire_volley(id);
                        FIRE_AT_TARGET2
                    }
                    _ if self.aircraft[id].arms.ammo == 0 => RETURN_TO_BASE,
                    _ => FIRE_AT_TARGET2,
                };
                return 1;
            }
            FIRE_AT_TARGET2 => {
                if !legal {
                    self.aircraft[id].missions.status = RETURN_TO_BASE;
                    return 1;
                }
                self.face_target(id);
                match self.can_fire(object, tar_com, 0) {
                    FireError::Rearm => {}
                    FireError::Ok => {
                        self.aircraft_fire_volley(id);
                        self.aircraft[id].missions.status = if self.aircraft[id].arms.ammo != 0 {
                            PICK_ATTACK_LOCATION
                        } else {
                            RETURN_TO_BASE
                        };
                    }
                    _ => {
                        self.aircraft[id].missions.status = if self.aircraft[id].arms.ammo == 0 {
                            RETURN_TO_BASE
                        } else {
                            PICK_ATTACK_LOCATION
                        };
                    }
                }
            }
            RETURN_TO_BASE => {
                self.assign_destination(object, None);
                self.aircraft_enter_idle_mode(id);
            }
            _ => {}
        }
        TICKS_PER_SECOND / 2
    }

    /// Turns to fly and point at the target.
    fn face_target(&mut self, id: usize) {
        let object = ObjectRef::Aircraft(id);
        let target = self.aircraft[id].tar_com.expect("a legal target");
        let dir = self.direction_to(object, target);
        let a = &mut self.aircraft[id];
        a.facing.desired = dir;
        a.body_facing.desired = dir;
    }

    /// Fires at the target and warns whoever is in its cell.
    fn aircraft_fire_volley(&mut self, id: usize) {
        let object = ObjectRef::Aircraft(id);
        let target = self.aircraft[id].tar_com;
        self.fire_at(object, target, 0);
        let cell = self.target_cell(target);
        let coord = self.aircraft[id].coord;
        self.incoming(cell, coord, true, false);
    }

    /// Hunting: a helicopter with ammunition attacks; without, it goes home.
    /// A plane picks the greatest threat anywhere, turns onto it, and drops
    /// a bomb every 5 ticks once within 3.5 cells; out of bombs, it loads up
    /// again for another run (three in all) and then leaves.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Hunt
    pub(crate) fn aircraft_mission_hunt(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Aircraft(id);
        let class = self.aircraft[id].class();
        if class.is_fixed_wing {
            if class.primary == WEAPON_NONE {
                self.assign_mission(object, Mission::Retreat);
                return 1;
            }
            let tar_com = self.aircraft[id].tar_com;
            match self.aircraft[id].missions.status {
                LOOK_FOR_TARGET => {
                    if self.target_legal(tar_com) {
                        self.aircraft[id].missions.status = FLY_TO_TARGET;
                        return 1;
                    }
                    let target = self.greatest_threat(object, THREAT_NORMAL);
                    self.assign_target(object, target);
                    if !self.target_legal(self.aircraft[id].tar_com) {
                        self.aircraft_enter_idle_mode(id);
                    }
                }
                FLY_TO_TARGET => {
                    if let Some(target) = tar_com.filter(|&t| self.target_legal(Some(t))) {
                        if !self.aircraft[id].facing.is_rotating() {
                            let dir = self.direction_to(object, target);
                            self.aircraft[id].facing.desired = dir;
                        }
                        if self.distance_to(object, target) < 0x0380 {
                            self.aircraft[id].missions.status = DROP_BOMBS;
                            return 1;
                        }
                    } else {
                        self.aircraft[id].missions.status = LOOK_FOR_TARGET;
                    }
                }
                DROP_BOMBS => {
                    if self.aircraft[id].arms.ammo == 0 {
                        let a = &mut self.aircraft[id];
                        a.attacks_remaining = a.attacks_remaining.wrapping_sub(1);
                        if a.attacks_remaining == 0 {
                            self.assign_mission(object, Mission::Retreat);
                            self.commence(object);
                        } else {
                            let a = &mut self.aircraft[id];
                            a.arms.ammo = i32::from(a.class().ammo);
                            a.missions.status = LOOK_FOR_TARGET;
                        }
                    }
                    // (It drops another even after giving up, out of bombs.)
                    if !self.target_legal(self.aircraft[id].tar_com) {
                        self.aircraft[id].missions.status = LOOK_FOR_TARGET;
                    } else {
                        self.aircraft_fire_volley(id);
                        return 5;
                    }
                }
                _ => {}
            }
            return TICKS_PER_SECOND;
        }
        if self.aircraft[id].arms.ammo == 0 {
            self.aircraft_enter_idle_mode(id);
            TICKS_PER_SECOND
        } else {
            self.assign_mission(ObjectRef::Aircraft(id), Mission::Attack);
            1
        }
    }

    /// Leaving: a plane climbs back to flight level and flies on until it
    /// is off the map (the cargo plane turns west first). A helicopter
    /// takes off, turns towards its house's edge, and flies on.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Mission_Retreat
    pub(crate) fn aircraft_mission_retreat(&mut self, id: usize) -> i32 {
        const TAKE_OFF: i32 = 0;
        const FACE_MAP_EDGE: i32 = 1;
        let a = &mut self.aircraft[id];
        if a.class().is_fixed_wing {
            if a.class().name == "C17" {
                a.facing.desired = crate::dir::DIR_W;
                a.body_facing.desired = crate::dir::DIR_W;
            }
            if a.altitude < FLIGHT_LEVEL {
                a.altitude += 1;
                return 1;
            }
            return TICKS_PER_SECOND * 10;
        }
        match a.missions.status {
            TAKE_OFF => {
                if self.process_take_off(id) {
                    self.aircraft[id].missions.status = FACE_MAP_EDGE;
                }
                return 1;
            }
            FACE_MAP_EDGE => {
                self.aircraft_set_speed(id, 0xFF);
                let edge = self.houses[self.aircraft[id].house as usize].edge;
                let a = &mut self.aircraft[id];
                a.facing.desired = ((edge as u8) & 3) << 6;
                a.body_facing.desired = a.facing.desired;
                a.missions.status = 2;
            }
            // KEEP_FLYING.
            _ => {}
        }
        TICKS_PER_SECOND
    }

    /// A spot to fire on a target from: in rings a cell apart from just
    /// inside weapon range inwards, every sixteenth of the compass, a cell
    /// the player can see that no aircraft is in or heading for, and whose
    /// ground below flight level is on the map; of the nearest two in the
    /// first ring with any, one at random.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Good_Fire_Location
    fn good_fire_location(&mut self, id: usize, target: Option<Target>) -> Option<Target> {
        if !self.target_legal(target) {
            return None;
        }
        let object = ObjectRef::Aircraft(id);
        let range = self.weapon_range(object, 0);
        let tcoord = self.as_coord(target);
        let center = self.center_coord_of(object);
        let player = self.scenario.player;
        let (mut bestcell, mut best2cell) = (0, 0);
        let (mut bestval, mut best2val) = (-1, -1);
        let mut r = range - 0x0180;
        while r > 0x0180 {
            for face in (0..255).step_by(16) {
                let newcoord = coord_move(tcoord, face as Dir, r as u16);
                let newcell = coord_cell(newcoord);
                let actualcell = coord_cell(coord_sub(newcoord, 0x0100_0000));
                if self.bounds.contains(i32::from(actualcell))
                    && self
                        .cells
                        .get(usize::from(newcell))
                        .is_some_and(|c| c.is_visible(player))
                    && self.cell_seems_ok_strict(id, newcell, true)
                {
                    let dist = distance(center, newcoord);
                    if bestval == -1 || dist < bestval {
                        best2val = bestval;
                        best2cell = bestcell;
                        bestval = dist;
                        bestcell = newcell;
                    }
                }
            }
            if bestval != -1 {
                break;
            }
            r -= 0x0100;
        }
        if best2val == -1 {
            best2cell = bestcell;
        }
        if bestval == -1 {
            return None;
        }
        let cell = if self.rand.irandom(0, 1) == 0 {
            bestcell
        } else {
            best2cell
        };
        Some(Target::Cell(cell))
    }

    /// Fires; the player's aircraft sees around itself as it does.
    ///
    /// Not ported yet: bombs (dropped from planes).
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Fire_At
    pub(crate) fn aircraft_fire_at(
        &mut self,
        id: usize,
        target: Option<Target>,
        which: i32,
    ) -> Option<usize> {
        let object = ObjectRef::Aircraft(id);
        let bullet = self.techno_fire_at(object, target, which)?;
        let house = self.aircraft[id].house;
        if self.is_human(house) {
            let cell = coord_cell(self.center_coord_of(object));
            self.sight_from(house, cell, 1, false);
        }
        let b = &mut self.bullets[bullet];
        if b.class().is_dropping {
            b.speed_add = fixed_to_cardinal(u32::from(b.class().max_speed), 40) as u8;
        }
        Some(bullet)
    }

    /// Damage to an aircraft: half in the air. One destroyed bursts into a
    /// fireball and is gone.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Take_Damage
    pub(crate) fn aircraft_take_damage(
        &mut self,
        id: usize,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let object = ObjectRef::Aircraft(id);
        if self.aircraft[id].altitude != 0 {
            *damage /= 2;
        }
        let res = self.foot_take_damage(object, damage, distance, warhead, source);
        if res == DamageResult::Destroyed {
            // Kill_Cargo: the passengers die with it.
            while let Some(passenger) = self.aircraft_detach_object(id) {
                self.record_the_kill(passenger, source);
                let ObjectRef::Infantry(p) = passenger else {
                    unreachable!("only soldiers ride in aircraft")
                };
                self.delete_limbo_infantry(p);
            }
            self.death_announcement(object, None);
            let coord = self.aircraft[id].target_coord();
            if self.is_drone(object) {
                self.drone_breaks(coord);
            } else if coord & 0xC000_C000 == 0 {
                self.create_anim(ANIM_FBALL1, coord, 0, 1);
            }
            self.delete_aircraft(id);
        }
        res
    }

    /// Takes an aircraft off the map without deleting it: it says goodbye
    /// on the radio, everything lets go of it, and it leaves its cell, its
    /// layer and the logic.
    ///
    /// port: FOOT.CPP FootClass::Limbo, RADIO.CPP RadioClass::Limbo, OBJECT.CPP
    /// ObjectClass::Limbo
    pub(crate) fn aircraft_limbo(&mut self, id: usize) {
        if self.aircraft[id].is_in_limbo {
            return;
        }
        let object = ObjectRef::Aircraft(id);
        self.transmit(object, Radio::OverOut, None);
        self.detach_all(object, true);
        self.layer.remove(object);
        self.top_layer.retain(|&o| o != object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
        if self.aircraft[id].foot.is_down {
            self.foot_mark(object, false);
        }
        self.aircraft[id].is_in_limbo = true;
    }

    /// Deletes an aircraft. Its slot keeps what it last was: one that came
    /// onto the map in flight is still in its first cell's list (flying
    /// doesn't move it between cells), and that list goes on reading it.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::~AircraftClass, AircraftClass::operator
    /// delete
    pub(crate) fn delete_aircraft(&mut self, id: usize) {
        self.drone_lost(id);
        while let Some(passenger) = self.aircraft_detach_object(id) {
            self.delete_limbo_object(passenger);
        }
        self.leave_team(ObjectRef::Aircraft(id));
        self.aircraft_limbo(id);
        self.aircraft.retire(id);
    }

    /// The construction yard's turn while a building it made goes up: it
    /// acts busy until the building stops talking to it. The helipad's
    /// while it holds an aircraft: if it needs rearming, put it to sleep
    /// and load a shot every few seconds (faster with more power) until
    /// full, then send it back to guarding.
    ///
    /// The repair bay's is [`World::repair_bay_mission`].
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Repair (the construction
    /// yard, the helipad)
    pub(crate) fn building_mission_repair(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Building(id);
        const INITIAL: i32 = 0;
        const DURING: i32 = 1;
        if self.buildings[id].class().name == "FACT" {
            match self.buildings[id].missions.status {
                INITIAL => {
                    self.begin_mode(id, td_data::BSTATE_ACTIVE, false);
                    self.buildings[id].missions.status = DURING;
                }
                _ => {
                    if self.buildings[id].radio.is_none() {
                        self.assign_mission(object, Mission::Guard);
                    }
                }
            }
            return 1;
        }
        if self.is_repair_bay(object) {
            return self.repair_bay_mission(id);
        }
        debug_assert!(
            self.buildings[id].class().name == "HPAD",
            "repairing isn't ported"
        );
        match self.buildings[id].missions.status {
            INITIAL => {
                if self.transmit(object, Radio::NeedToMove, None) == Radio::Roger
                    && self.transmit(object, Radio::Prepared, None) == Radio::Negative
                {
                    self.begin_mode(id, td_data::BSTATE_ACTIVE, false);
                    if let Some(contact) = self.buildings[id].radio {
                        self.assign_mission(contact, Mission::Sleep);
                    }
                    self.buildings[id].missions.status = DURING;
                    return 1;
                }
                self.assign_mission(object, Mission::Guard);
            }
            DURING if self.buildings[id].ready_to_commence => {
                let contact = self.buildings[id].radio;
                if contact.is_none()
                    || self.transmit(object, Radio::NeedToMove, None) == Radio::Negative
                {
                    self.assign_mission(object, Mission::Guard);
                    return 1;
                }
                let contact = contact.expect("in contact");
                if self.transmit(object, Radio::Prepared, None) == Radio::Roger {
                    self.assign_mission(contact, Mission::Guard);
                    self.assign_mission(object, Mission::Guard);
                    return 1;
                }
                if self.transmit(object, Radio::Reload, None) != Radio::Roger {
                    self.assign_mission(object, Mission::Guard);
                    self.assign_mission(contact, Mission::Guard);
                    return 1;
                }
                let house = self.buildings[id].house;
                let time =
                    (fixed_to_cardinal(TICKS_PER_SECOND as u32, self.power_fraction(house) as u32)
                        as i32)
                        .clamp(0, TICKS_PER_SECOND);
                self.buildings[id].ready_to_commence = false;
                return TICKS_PER_SECOND * 3 - time;
            }
            _ => {}
        }
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::Theater;

    fn world_with(aircraft: &str) -> World {
        let text = format!("[Basic]\r\nPlayer=GoodGuy\r\n[AIRCRAFT]\r\n{aircraft}");
        let ini = Profile::new(text.as_bytes());
        let mut world = World::for_scenario("SCG01EA", &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn a_helicopter_read_in_flight_flies_at_full_speed_but_sits_in_its_cell() {
        let world = world_with("0=BadGuy,HELI,256,2080,64,Guard\r\n");
        let heli = &world.aircraft[0];
        assert_eq!(heli.altitude, FLIGHT_LEVEL);
        assert_eq!(
            heli.speed_add,
            fixed_to_cardinal(u32::from(heli.class().max_speed), 0xFF) as u8
        );
        assert!(world.top_layer.contains(&ObjectRef::Aircraft(0)));
        // Flying doesn't move it between cells, but it starts in one.
        assert!(world.occupiers(2080).any(|o| o == ObjectRef::Aircraft(0)));
    }

    #[test]
    fn a_plane_is_never_in_a_cell() {
        let world = world_with("0=BadGuy,A10,256,2080,64,Hunt\r\n");
        assert_eq!(world.aircraft[0].attacks_remaining, 3);
        assert!(world.occupiers(2080).next().is_none());
    }

    #[test]
    fn a_destroyed_aircraft_stays_readable_in_the_cell_it_started_in() {
        let mut world = world_with("0=BadGuy,HELI,256,2080,64,Guard\r\n");
        world.aircraft[0].coord = cell_coord(2400);
        let mut damage = 1000;
        let result = world.take_damage(ObjectRef::Aircraft(0), &mut damage, 0, 0, None);
        assert_eq!(result, DamageResult::Destroyed);
        assert!(!world.exists(ObjectRef::Aircraft(0)));
        // The original's freed object is still linked from its first cell.
        assert!(world.occupiers(2080).any(|o| o == ObjectRef::Aircraft(0)));
        assert!(world.aircraft[0].is_in_limbo);
    }

    #[test]
    fn damage_in_the_air_is_halved() {
        let loss = |altitude| {
            let mut world = world_with("0=BadGuy,HELI,256,2080,64,Guard\r\n");
            world.aircraft[0].altitude = altitude;
            let mut damage = 80;
            world.take_damage(ObjectRef::Aircraft(0), &mut damage, 0, 0, None);
            125 - world.aircraft[0].strength
        };
        assert!(loss(FLIGHT_LEVEL) > 0);
        assert_eq!(loss(0), 2 * loss(FLIGHT_LEVEL));
    }
}
