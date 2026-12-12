//! Harvesting: harvesters finding and scooping Tiberium, finding a refinery,
//! docking and unloading, and the radio messages objects pass to arrange it.
//!
//! port: RADIO.CPP RadioClass, UNIT.CPP UnitClass::Mission_Harvest and its
//! helpers, BUILDING.CPP BuildingClass::Mission_Harvest, Receive_Message,
//! Exit_Object, CARGO.CPP CargoClass, HOUSE.CPP HouseClass::Harvested

use td_data::{
    BSTATE_ACTIVE, BSTATE_AUX1, BSTATE_AUX2, BSTATE_CONSTRUCTION, BSTATE_FULL, BSTATE_IDLE,
    LandType, WEAPON_NONE,
};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, distance, xy_cell};
use crate::dir::{Dir, facing_dir};
use crate::fixed::cardinal_to_fixed;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::{CellNumber, Facing, adjacent_cell};
use crate::mission::{Countdown, Mission};
use crate::target::Target;
use crate::world::World;

/// South-west (C++ `DIR_SW`).
pub(crate) const DIR_SW: Dir = 160;
/// The way a harvester faces while it unloads (C++ `DIR_SW_X2`).
const DIR_SW_X2: Dir = 160 - 16;
/// The tracks into and out of a refinery (C++ `BACKUP_INTO_REFINERY`,
/// `OUT_OF_REFINERY`).
const BACKUP_INTO_REFINERY: i32 = 64;
const OUT_OF_REFINERY: i32 = 65;
/// How many scoops a harvester holds, and what each is worth (C++
/// `UnitTypeClass::STEP_COUNT`, `TIBERIUM_STEP`).
const STEP_COUNT: u8 = 28;
pub(crate) const FULL_LOAD_CREDITS: i32 = 25 * STEP_COUNT as i32;
/// How many a transport carries (C++ `TechnoTypeClass::Max_Passengers`).
pub(crate) const MAX_PASSENGERS: usize = 5;
/// The C runtime's largest `rand()`.
const RAND_MAX: i32 = 0x7FFF;

/// What one object says to another over the radio.
///
/// port: DEFINES.H RadioMessageType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radio {
    /// "hisssss": nobody there.
    Static,
    Roger,
    /// "Come in. I wish to talk."
    Hello,
    /// "Something came up, bye."
    OverOut,
    /// "Attach to transport."
    Attach,
    /// "I'm clear."
    Unloaded,
    Negative,
    /// "I'm starting construction now... act busy."
    Building,
    /// "I've finished construction. You are free."
    Complete,
    /// "Oops, sorry. I might have bumped you a little."
    Redraw,
    /// "I'm trying to load up now."
    Docking,
    /// "May I become a passenger?"
    CanLoad,
    /// "Are you a refinery ready to take shipment?"
    AreRefinery,
    /// "Are you trying to become a passenger?"
    TryingToLoad,
    /// "Move to location X."
    MoveHere,
    /// "Do you need to move somewhere?"
    NeedToMove,
    /// "All right already. Now what?"
    YeaNowWhat,
    /// "I'm a passenger now."
    ImIn,
    /// "Begin backup into refinery now."
    BackupNow,
    /// "You are clear to unload. Please start driving off now."
    Unload,
    /// "Hold still."
    HoldStill,
    /// "Run away! Run away!"
    RunAway,
    /// "Establish tether contact."
    Tether,
    /// "Break tether contact."
    Untether,
    /// "Attack this target please."
    AttackThis,
    /// "Are you prepared to fight?"
    Prepared,
    /// "Take this ammo, please."
    Reload,
    /// "Repair one step."
    Repair,
    /// "Are you in need of service depot work?"
    NeedRepair,
    /// "Are you sitting on a service depot?"
    OnDepot,
}

/// Where a harvester is in its round (C++ `Mission_Harvest`'s `Status`).
const LOOKING: i32 = 0;
const HARVESTING: i32 = 1;
const FINDHOME: i32 = 2;
const HEADINGHOME: i32 = 3;
const GOINGTOIDLE: i32 = 4;

/// Where a refinery is in taking a harvester's load (C++
/// `BuildingClass::Mission_Harvest`'s `Status`).
const INITIAL: i32 = 0;
const WAIT_FOR_DOCK: i32 = 1;
const MIDDLE: i32 = 2;
const WAIT_FOR_UNDOCK: i32 = 3;

impl World {
    /// Who the object is in radio contact with (C++ `Contact_With_Whom`).
    pub(crate) fn radio_of(&self, object: ObjectRef) -> Option<ObjectRef> {
        match object {
            ObjectRef::Unit(i) => self.units[i].radio,
            ObjectRef::Building(i) => self.buildings[i].radio,
            ObjectRef::Aircraft(i) => self.aircraft[i].radio,
            ObjectRef::Infantry(i) => self.infantry[i].radio,
            _ => None,
        }
    }

    fn set_radio(&mut self, object: ObjectRef, contact: Option<ObjectRef>) {
        match object {
            ObjectRef::Unit(i) => self.units[i].radio = contact,
            ObjectRef::Building(i) => self.buildings[i].radio = contact,
            ObjectRef::Aircraft(i) => self.aircraft[i].radio = contact,
            ObjectRef::Infantry(i) => self.infantry[i].radio = contact,
            _ => {}
        }
    }

    pub(crate) fn is_tethered(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => self.units[i].is_tethered,
            ObjectRef::Building(i) => self.buildings[i].is_tethered,
            ObjectRef::Aircraft(i) => self.aircraft[i].is_tethered,
            ObjectRef::Infantry(i) => self.infantry[i].is_tethered,
            _ => false,
        }
    }

    fn set_tethered(&mut self, object: ObjectRef, tethered: bool) {
        match object {
            ObjectRef::Unit(i) => self.units[i].is_tethered = tethered,
            ObjectRef::Building(i) => self.buildings[i].is_tethered = tethered,
            ObjectRef::Aircraft(i) => self.aircraft[i].is_tethered = tethered,
            ObjectRef::Infantry(i) => self.infantry[i].is_tethered = tethered,
            _ => debug_assert!(false, "only technos tether"),
        }
    }

    /// A soldier, vehicle, aircraft or building that is still there (C++
    /// `As_Techno`).
    pub(crate) fn as_techno(&self, target: Option<Target>) -> Option<ObjectRef> {
        match target {
            Some(Target::Object(object)) if World::is_techno(object) && self.exists(object) => {
                Some(object)
            }
            _ => None,
        }
    }

    /// The building in a cell, if any (C++ `CellClass::Cell_Building`).
    pub fn cell_building(&self, cell: CellNumber) -> Option<ObjectRef> {
        self.occupiers(cell)
            .find(|o| matches!(o, ObjectRef::Building(_)))
    }

    /// Sends a message to `to`, or to whoever `from` is in contact with.
    /// Saying goodbye to the contact ends the contact; saying hello first
    /// says goodbye to the old contact, and on a "roger" makes the new one.
    ///
    /// port: RADIO.CPP RadioClass::Transmit_Message
    pub(crate) fn transmit_message(
        &mut self,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
        to: Option<ObjectRef>,
    ) -> Radio {
        let contact = self.radio_of(from);
        let Some(to) = to.or(contact) else {
            return Radio::Static;
        };
        if Some(to) == contact && message == Radio::OverOut {
            self.set_radio(from, None);
        }
        if message == Radio::Hello {
            self.transmit(from, Radio::OverOut, None);
            if self.receive_message(to, from, message, param) == Radio::Roger {
                self.set_radio(from, Some(to));
                return Radio::Roger;
            }
            return Radio::Negative;
        }
        self.receive_message(to, from, message, param)
    }

    /// [`World::transmit_message`] with no parameter to pass. (The original
    /// passes the sender's own `LParam`, which no reply here reads.)
    pub(crate) fn transmit(
        &mut self,
        from: ObjectRef,
        message: Radio,
        to: Option<ObjectRef>,
    ) -> Radio {
        let mut param = None;
        self.transmit_message(from, message, &mut param, to)
    }

    /// `to` hears a message from `from`, and answers.
    fn receive_message(
        &mut self,
        to: ObjectRef,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
    ) -> Radio {
        match to {
            ObjectRef::Building(i) => self.building_receive(i, from, message, param),
            ObjectRef::Unit(i) => self.unit_receive(i, from, message, param),
            ObjectRef::Aircraft(i) => self.aircraft_receive(i, from, message, param),
            // (InfantryClass::Receive_Message adds only boxing, which never
            // happens.)
            ObjectRef::Infantry(_) => self.foot_receive(to, from, message, param),
            _ => Radio::Static,
        }
    }

    /// port: OBJECT.CPP ObjectClass::Receive_Message
    fn object_receive(message: Radio) -> Radio {
        if message == Radio::Redraw {
            Radio::Roger
        } else {
            Radio::Static
        }
    }

    /// Goodbye from the contact ends the contact; hello from anyone, while
    /// free (and alive), starts one.
    ///
    /// port: RADIO.CPP RadioClass::Receive_Message
    fn radio_receive(&mut self, to: ObjectRef, from: ObjectRef, message: Radio) -> Radio {
        let contact = self.radio_of(to);
        if contact == Some(from) && message == Radio::OverOut {
            self.set_radio(to, None);
            return Radio::Roger;
        }
        if message == Radio::Hello && self.strength_of(to) != 0 {
            if contact == Some(from) || contact.is_none() {
                self.set_radio(to, Some(from));
                return Radio::Roger;
            }
            return Radio::Negative;
        }
        Self::object_receive(message)
    }

    /// port: TECHNO.CPP TechnoClass::Receive_Message
    fn techno_receive(
        &mut self,
        to: ObjectRef,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
    ) -> Radio {
        match message {
            Radio::AttackThis => {
                if self.primary_of(to) != WEAPON_NONE {
                    self.assign_target(to, *param);
                    self.assign_mission(to, Mission::Attack);
                    return Radio::Roger;
                }
            }
            Radio::Tether => {
                if !self.is_tethered(to) {
                    self.set_tethered(to, true);
                    self.transmit(to, Radio::Tether, Some(from));
                    return Radio::Roger;
                }
            }
            Radio::Untether => {
                if self.is_tethered(to) {
                    self.set_tethered(to, false);
                    self.transmit(to, Radio::Untether, Some(from));
                    return Radio::Roger;
                }
            }
            Radio::Unloaded => {
                self.transmit(to, Radio::Untether, Some(from));
                return self.transmit(to, Radio::OverOut, Some(from));
            }
            Radio::OverOut => {
                self.transmit(to, Radio::Untether, Some(from));
                self.radio_receive(to, from, message);
                return Radio::Roger;
            }
            Radio::Unload | Radio::BackupNow | Radio::HoldStill => {
                self.transmit(to, Radio::Tether, Some(from));
                self.radio_receive(to, from, message);
                return Radio::Roger;
            }
            Radio::Reload => {
                let (ammo, full) = match to {
                    ObjectRef::Aircraft(i) => {
                        let full = i32::from(self.aircraft[i].class().ammo);
                        (&mut self.aircraft[i].arms.ammo, full)
                    }
                    ObjectRef::Unit(i) => {
                        let full = i32::from(self.units[i].class().ammo);
                        (&mut self.units[i].arms.ammo, full)
                    }
                    _ => {
                        debug_assert!(false, "only aircraft and vehicles reload");
                        return Radio::Negative;
                    }
                };
                if *ammo == full {
                    return Radio::Negative;
                }
                *ammo += 1;
                return Radio::Roger;
            }
            Radio::Repair if self.repair_one_step(to) => return Radio::Roger,
            _ => {}
        }
        self.radio_receive(to, from, message)
    }

    /// port: FOOT.CPP FootClass::Receive_Message
    pub(crate) fn foot_receive(
        &mut self,
        to: ObjectRef,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
    ) -> Radio {
        let nav_com = self.nav_com_of(to);
        match message {
            Radio::OnDepot => {
                let cell = coord_cell(self.center_coord_of(to));
                return match self.cell_building(cell) {
                    Some(b) if self.is_repair_bay(b) => Radio::Roger,
                    _ => Radio::Negative,
                };
            }
            // Not on the move.
            Radio::Repair if self.target_legal(nav_com) => return Radio::Negative,
            Radio::RunAway => {
                let contact = self.radio_of(to);
                if contact.is_some() && nav_com == contact.map(Target::Object) {
                    self.assign_destination(to, None);
                }
                let mission = self.missions(to).and_then(|m| m.current);
                if mission == Some(Mission::Sleep) {
                    self.assign_mission(to, Mission::Guard);
                    self.commence(to);
                }
                if mission == Some(Mission::Enter) {
                    self.assign_mission(to, Mission::Guard);
                }
                let rotating = matches!(to, ObjectRef::Unit(i) if self.units[i].drive.is_rotating);
                if !rotating && self.nav_com_of(to).is_none() {
                    self.scatter(to, 0, true, true);
                }
            }
            Radio::NeedToMove => {
                *param = nav_com;
                return if nav_com.is_none() {
                    Radio::Roger
                } else {
                    Radio::Negative
                };
            }
            Radio::MoveHere => {
                if nav_com != *param {
                    let here = Target::Cell(coord_cell(self.coord_of(to)));
                    if *param == Some(here) {
                        return Radio::YeaNowWhat;
                    }
                    let m = self.missions(to);
                    if m.is_some_and(|m| m.current == Some(Mission::Guard) && m.queued.is_none()) {
                        self.assign_mission(to, Mission::Move);
                    }
                    self.assign_destination(to, *param);
                }
                return Radio::Roger;
            }
            Radio::TryingToLoad => {
                let m = self.missions(to);
                if m.is_some_and(|m| {
                    m.current == Some(Mission::Enter) || m.queued == Some(Mission::Enter)
                }) {
                    self.techno_receive(to, from, message, param);
                    return Radio::Roger;
                }
            }
            _ => {}
        }
        self.techno_receive(to, from, message, param)
    }

    /// port: UNIT.CPP UnitClass::Receive_Message
    fn unit_receive(
        &mut self,
        id: usize,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
    ) -> Radio {
        let object = ObjectRef::Unit(id);
        let class = self.units[id].class();
        match message {
            Radio::NeedRepair => {
                let unit = &self.units[id];
                if !unit.foot.is_driving
                    && !self.target_legal(unit.nav_com)
                    && !self.needs_repair(object)
                {
                    return Radio::Negative;
                }
            }
            // May the sender come aboard? A transport with room says yes to
            // its own side.
            Radio::CanLoad => {
                return if self.unit_can_load(id, from) {
                    Radio::Roger
                } else {
                    Radio::Negative
                };
            }
            Radio::BackupNow => {
                self.foot_receive(object, from, message, param);
                let unit = &self.units[id];
                if !unit.drive.is_rotating && unit.facing.current != DIR_SW {
                    self.do_turn(id, DIR_SW);
                } else if !unit.foot.is_driving {
                    let north = adjacent_cell(coord_cell(unit.coord), Facing::N)
                        .expect("a refinery isn't on the map's top row");
                    self.force_track(id, BACKUP_INTO_REFINERY, cell_coord(north));
                    self.units[id].foot.speed = 128;
                }
                return Radio::Roger;
            }
            // A passenger is aboard; the door shuts once the hold is full.
            Radio::ImIn => {
                if self.units[id].cargo.len() == MAX_PASSENGERS {
                    self.apc_close_door(id);
                }
                return Radio::Attach;
            }
            Radio::Docking => {
                if let Some(answer) = self.unit_docking(id, from, param) {
                    return answer;
                }
            }
            Radio::RunAway => {
                let contact = self.units[id].radio;
                if class.is_harvester
                    && self.units[id].missions.current == Some(Mission::Enter)
                    && let Some(ObjectRef::Building(b)) = contact
                    && self.buildings[b].class().name == "PROC"
                {
                    self.assign_mission(object, Mission::Harvest);
                    self.units[id].tar_com = Some(Target::Object(object));
                    return Radio::Roger;
                }
                return self.foot_receive(object, from, message, param);
            }
            Radio::OverOut => {
                if self.units[id].missions.current == Some(Mission::Return) {
                    self.assign_mission(object, Mission::Guard);
                }
                self.foot_receive(object, from, message, param);
                return Radio::Roger;
            }
            _ => {}
        }
        self.foot_receive(object, from, message, param)
    }

    /// Whether the vehicle would take the object aboard: it's a transport
    /// with room, and the object is its own side's.
    ///
    /// port: UNIT.CPP UnitClass::Receive_Message (RADIO_CAN_LOAD)
    pub(crate) fn unit_can_load(&self, id: usize, from: ObjectRef) -> bool {
        let unit = &self.units[id];
        unit.class().is_transporter
            && !unit.is_stuck
            && unit.cargo.len() < MAX_PASSENGERS
            && self.owner_of(from) == Some(unit.house)
    }

    /// A would-be passenger checking in with the APC. One the APC isn't yet
    /// talking to is taken on if the APC is free (and bid to wait if not, or
    /// sent off if the hold is full). The APC then turns its door to a free
    /// cell beside it, the passenger's way, and opens it, and sends the
    /// passenger there; once it's there, with the door open, the APC holds
    /// it and calls it aboard. `None` for "the base class answers".
    ///
    /// port: UNIT.CPP UnitClass::Receive_Message (RADIO_DOCKING)
    fn unit_docking(
        &mut self,
        id: usize,
        from: ObjectRef,
        param: &mut Option<Target>,
    ) -> Option<Radio> {
        let object = ObjectRef::Unit(id);
        if self.units[id].radio != Some(from) {
            if self.units[id].cargo.len() >= MAX_PASSENGERS {
                return Some(Radio::Negative);
            }
            if self.units[id].radio.is_none() {
                self.transmit(object, Radio::Hello, Some(from));
            } else {
                return Some(Radio::Roger);
            }
        }
        let unit = &self.units[id];
        if !(unit.class().is_transporter
            && unit.class().has_back_door()
            && unit.cargo.len() < MAX_PASSENGERS)
        {
            return None;
        }
        self.techno_receive(object, from, Radio::Docking, param);
        let unit = &self.units[id];
        let busy = unit.missions.current == Some(Mission::Move);
        let targeting = self.target_legal(unit.tar_com);
        if (!unit.drive.is_rotating || targeting)
            && !unit.is_tethered
            && self.transmit(object, Radio::NeedToMove, Some(from)) == Radio::Roger
        {
            let (dir, cell) = if targeting {
                let unit = &self.units[id];
                let toward = self.direction_to(object, Target::Object(from));
                let here = i32::from(coord_cell(unit.coord));
                let cell = crate::path::adjacent(here, crate::dir::dir_facing(toward) as i8);
                (unit.facing.current, Some(cell as CellNumber))
            } else {
                self.desired_load_dir(id, Some(from))
            };
            match cell {
                None => {
                    self.transmit(object, Radio::OverOut, Some(from));
                }
                Some(cell) => {
                    *param = Some(Target::Cell(cell));
                    if !busy && !self.units[id].foot.is_driving {
                        self.do_turn(id, dir);
                        if self.units[id].drive.is_rotating {
                            if !self.units[id].door.is_closed() {
                                self.apc_close_door(id);
                            }
                        } else if !self.units[id].door.is_open() {
                            self.apc_open_door(id);
                        }
                    }
                    if self.transmit_message(object, Radio::MoveHere, param, Some(from))
                        == Radio::YeaNowWhat
                        && (self.units[id].door.is_open() || targeting)
                    {
                        *param = Some(Target::Object(object));
                        self.transmit(object, Radio::Tether, None);
                        if self.transmit_message(object, Radio::MoveHere, param, Some(from))
                            != Radio::Roger
                        {
                            self.transmit(object, Radio::OverOut, Some(from));
                        } else if let Some(contact) = self.units[id].radio {
                            self.selection.retain(|&o| o != contact);
                        }
                    }
                }
            }
        }
        Some(Radio::Roger)
    }

    /// Whether the building would take the object in: not while going up,
    /// nor (but a refinery) while busy with another; an airstrip takes the
    /// cargo plane, a helipad a helicopter, a repair bay any vehicle or
    /// aircraft (damaged or not), a refinery a harvester (one at a time, and
    /// not the one it's talking to).
    ///
    /// port: BUILDING.CPP BuildingClass::Receive_Message (RADIO_CAN_LOAD)
    pub(crate) fn building_can_load(&self, id: usize, from: ObjectRef) -> bool {
        let b = &self.buildings[id];
        let class = b.class();
        let refinery = class.name == "PROC";
        if b.bstate == Some(BSTATE_CONSTRUCTION)
            || (self.scenario_init == 0 && !refinery && b.radio.is_some())
        {
            return false;
        }
        match class.name {
            "AFLD" => {
                matches!(from, ObjectRef::Aircraft(a) if self.aircraft[a].class().name == "C17")
            }
            "HPAD" => {
                matches!(from, ObjectRef::Aircraft(a) if !self.aircraft[a].class().is_fixed_wing)
            }
            // (A drone isn't the original's: its team changes its battery.)
            "FIX" => {
                matches!(from, ObjectRef::Unit(_) | ObjectRef::Aircraft(_)) && !self.is_drone(from)
            }
            "PROC" => {
                matches!(from, ObjectRef::Unit(u) if self.units[u].class().name == "HARV")
                    && (self.scenario_init > 0 || b.cargo.is_empty())
                    && b.radio != Some(from)
            }
            _ => false,
        }
    }

    /// port: BUILDING.CPP BuildingClass::Receive_Message
    fn building_receive(
        &mut self,
        id: usize,
        from: ObjectRef,
        message: Radio,
        param: &mut Option<Target>,
    ) -> Radio {
        let object = ObjectRef::Building(id);
        let class = self.buildings[id].class();
        let refinery = class.name == "PROC";
        match message {
            Radio::Hello => {
                if self.buildings[id].missions.current == Some(Mission::Harvest) {
                    return Radio::Negative;
                }
            }
            Radio::CanLoad => {
                self.techno_receive(object, from, message, param);
                return if self.building_can_load(id, from) {
                    Radio::Roger
                } else {
                    Radio::Negative
                };
            }
            // A building going up has its construction yard act busy until
            // it is done.
            Radio::Building => {
                self.assign_mission(object, Mission::Repair);
                self.techno_receive(object, from, message, param);
                return Radio::Roger;
            }
            Radio::Complete => {
                if self.buildings[id].missions.current != Some(Mission::Deconstruction) {
                    self.assign_mission(object, Mission::Guard);
                }
                self.techno_receive(object, from, message, param);
                return Radio::Roger;
            }
            Radio::ImIn => {
                if self.buildings[id].missions.current == Some(Mission::Deconstruction) {
                    return Radio::Negative;
                }
                if matches!(class.name, "HPAD" | "FIX") {
                    if class.name == "FIX" {
                        self.buildings[id].ready_to_commence = true;
                    }
                    self.assign_mission(object, Mission::Repair);
                    self.assign_mission(from, Mission::Sleep);
                    return Radio::Roger;
                }
                if refinery {
                    self.begin_mode(id, BSTATE_ACTIVE, true);
                    self.assign_mission(object, Mission::Harvest);
                    return Radio::Attach;
                }
            }
            Radio::Docking => {
                self.techno_receive(object, from, message, param);
                let b = &self.buildings[id];
                if refinery
                    && b.bstate != Some(BSTATE_FULL)
                    && b.missions.current != Some(Mission::Harvest)
                {
                    self.begin_mode(id, BSTATE_FULL, false);
                }
                let repair_bay = class.name == "FIX";
                // A vehicle on the bay that is whole makes way for this one.
                if repair_bay
                    && self.buildings[id].radio != Some(from)
                    && self.transmit(object, Radio::OnDepot, None) == Radio::Roger
                    && self.transmit(object, Radio::NeedRepair, None) == Radio::Negative
                {
                    self.transmit(object, Radio::RunAway, None);
                    self.transmit(object, Radio::OverOut, None);
                    return Radio::Roger;
                }
                if self.buildings[id].radio.is_none() {
                    self.transmit(object, Radio::Hello, Some(from));
                }
                if self.transmit(object, Radio::NeedToMove, None) == Radio::Roger {
                    if class.name == "HPAD" {
                        *param = Some(Target::Object(object));
                    } else if repair_bay {
                        self.transmit(object, Radio::Tether, None);
                        let center = coord_cell(self.buildings[id].center_coord());
                        *param = Some(Target::Cell(center));
                    } else {
                        let center = coord_cell(self.buildings[id].center_coord());
                        let cell =
                            adjacent_cell(center, Facing::SW).expect("buildings are on the map");
                        *param = Some(Target::Cell(cell));
                    }
                    if self.transmit_message(object, Radio::MoveHere, param, None)
                        == Radio::YeaNowWhat
                    {
                        self.transmit(object, Radio::Tether, None);
                        if refinery
                            && self.transmit(object, Radio::BackupNow, Some(from)) != Radio::Roger
                        {
                            self.scatter(from, 0, true, false);
                        }
                    }
                }
                return Radio::Roger;
            }
            Radio::AreRefinery => {
                let b = &self.buildings[id];
                if !b.cargo.is_empty()
                    || b.radio.is_some()
                    || Some(b.house) != self.owner_of(from)
                    || !refinery
                {
                    return Radio::Negative;
                }
                return Radio::Roger;
            }
            Radio::OverOut => {
                self.begin_mode(id, BSTATE_IDLE, false);
                self.techno_receive(object, from, message, param);
                return Radio::Roger;
            }
            Radio::Unloaded => {
                // Not clear of the bay yet.
                if class.name == "FIX"
                    && distance(
                        self.buildings[id].center_coord(),
                        self.object_target_coord(from),
                    ) < 0x0180
                {
                    return Radio::Roger;
                }
                if refinery {
                    self.begin_mode(id, BSTATE_IDLE, false);
                }
                self.techno_receive(object, from, message, param);
                if matches!(class.name, "WEAP" | "AFLD" | "FIX") {
                    return Radio::RunAway;
                }
                return Radio::Roger;
            }
            _ => {}
        }
        self.techno_receive(object, from, message, param)
    }

    /// A harvester's round: find Tiberium and drive to it, scoop until full
    /// (or the field runs out), then find a refinery and head in. With no
    /// Tiberium anywhere it goes back to where it last harvested, or goes
    /// on guard.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Harvest
    pub(crate) fn unit_mission_harvest(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Unit(id);
        if !self.units[id].class().is_harvester {
            return TICKS_PER_SECOND * 30;
        }
        match self.units[id].missions.status {
            LOOKING => {
                self.units[id].is_harvesting = false;
                if self.units[id].tar_com.is_some() {
                    self.assign_target(object, None);
                    self.units[id].missions.status = FINDHOME;
                    return 1;
                } else if self.goto_tiberium(id) {
                    let unit = &mut self.units[id];
                    unit.is_harvesting = true;
                    unit.stage.set_rate(2);
                    unit.stage.stage = 0;
                    unit.missions.status = HARVESTING;
                    unit.archive_target = Some(Target::Cell(unit.cell()));
                    return 1;
                } else if self.units[id].nav_com.is_none() {
                    // Head back to the last field.
                    let archive = self.units[id].archive_target;
                    if archive.is_some() {
                        self.assign_destination(object, archive);
                    } else {
                        self.units[id].missions.status = GOINGTOIDLE;
                        return TICKS_PER_SECOND * 15;
                    }
                }
            }
            HARVESTING => {
                if !self.harvesting(id) {
                    self.units[id].is_harvesting = false;
                    if self.tiberium_load(id) == 0x0100 {
                        self.units[id].missions.status = FINDHOME;
                    } else if !self.goto_tiberium(id) && self.units[id].nav_com.is_none() {
                        self.units[id].archive_target = None;
                        self.units[id].missions.status = FINDHOME;
                    } else {
                        self.units[id].missions.status = HARVESTING;
                        self.units[id].is_harvesting = true;
                    }
                    return 1;
                }
                let unit = &mut self.units[id];
                if unit.nav_com.is_none() && unit.archive_target.is_none() {
                    unit.archive_target = Some(Target::Cell(unit.cell()));
                }
            }
            FINDHOME => {
                if self.units[id].nav_com.is_none() {
                    let nearest = self.find_best_refinery(id);
                    if let Some(b) = nearest
                        && self.transmit(object, Radio::Hello, Some(ObjectRef::Building(b)))
                            == Radio::Roger
                    {
                        self.units[id].missions.status = HEADINGHOME;
                    } else {
                        // Any refinery, busy or not: drive up to it and wait.
                        self.scenario_init += 1;
                        let nearest = self.find_best_refinery(id);
                        self.scenario_init -= 1;
                        if let Some(b) = nearest {
                            let cell = self.techno_nearby_location(ObjectRef::Building(b));
                            self.assign_destination(object, Some(Target::Cell(cell)));
                        }
                    }
                }
            }
            HEADINGHOME => {
                self.assign_mission(object, Mission::Enter);
                return 1;
            }
            GOINGTOIDLE => self.assign_mission(object, Mission::Guard),
            _ => {}
        }
        TICKS_PER_SECOND
    }

    /// Finds Tiberium: true if standing on some. Otherwise it searches
    /// square rings outwards for the richest cell nobody stands in, taking
    /// each ring's four sides in a shuffled order, and heads for the first
    /// ring's best. A player's harvester only considers cells the player can
    /// see.
    ///
    /// port: UNIT.CPP UnitClass::Goto_Tiberium
    fn goto_tiberium(&mut self, id: usize) -> bool {
        if self.units[id].nav_com.is_some() {
            return false;
        }
        let center = coord_cell(self.units[id].coord);
        if self.cells[usize::from(center)].land == LandType::Tiberium {
            return true;
        }
        for radius in 1..64 {
            let mut bestcell: CellNumber = 0;
            let mut besttiberium = 0;
            for x in -radius..=radius {
                let mut corners = [[x, -radius], [x, radius], [-radius, x], [radius, x]];
                for i in 0..3 {
                    let j = i + (self.rand.rand() / (RAND_MAX / (4 - i as i32) + 1)) as usize;
                    corners.swap(i, j);
                }
                for [dx, dy] in corners {
                    let mut cell = center;
                    let tiberium = self.tiberium_check(id, &mut cell, dx, dy);
                    if tiberium > besttiberium {
                        bestcell = cell;
                        besttiberium = tiberium;
                    }
                }
            }
            if bestcell != 0 {
                self.assign_destination(ObjectRef::Unit(id), Some(Target::Cell(bestcell)));
                return false;
            }
        }
        false
    }

    /// How rich the cell `(x, y)` away is (its density plus one), 0 if off
    /// the map, unseen by the player when it is their harvester, occupied,
    /// or without Tiberium. `center` becomes that cell unless it is off the
    /// map.
    ///
    /// port: UNIT.CPP UnitClass::Tiberium_Check
    fn tiberium_check(&self, id: usize, center: &mut CellNumber, x: i32, y: i32) -> i32 {
        let cx = i32::from(*center) & 63;
        let cy = i32::from(*center) >> 6;
        let b = self.bounds;
        if cx + x < b.x || cx + x >= b.x + b.width || cy + y < b.y || cy + y >= b.y + b.height {
            return 0;
        }
        *center = ((cy + y) * 64 + cx + x) as CellNumber;
        let c = &self.cells[usize::from(*center)];
        let player = self.scenario.player;
        if (self.units[id].house != player || c.is_visible(player))
            && self.cell_techno(*center).is_none()
            && c.land == LandType::Tiberium
        {
            return i32::from(c.overlay_data) + 1;
        }
        0
    }

    /// Scoops while standing on Tiberium: one scoop a second, up to the
    /// cell's density mod 6 plus one steps, until full. Returns false once
    /// done here (full, or the cell is empty); true while busy (still
    /// moving, or waiting for the next scoop).
    ///
    /// port: UNIT.CPP UnitClass::Harvesting
    fn harvesting(&mut self, id: usize) -> bool {
        let frame = self.frame;
        let unit = &self.units[id];
        let cell = usize::from(unit.cell());
        if unit.nav_com.is_some()
            || !unit.harvest_timer.expired(frame)
            || unit.foot.is_driving
            || unit.drive.is_rotating
        {
            return true;
        }
        if self.tiberium_load(id) < 0x0100 && self.cells[cell].land == LandType::Tiberium {
            let reducer = (self.cells[cell].overlay_data % 6) + 1;
            let room = STEP_COUNT - self.units[id].tiberium;
            let reducer = self.cells[cell].reduce_tiberium(reducer.min(room));
            let unit = &mut self.units[id];
            unit.tiberium += reducer;
            unit.stage.stage = 0;
            unit.stage.set_rate(2);
            unit.harvest_timer = Countdown::new(frame, TICKS_PER_SECOND);
        } else {
            let unit = &mut self.units[id];
            unit.stage.stage = 0;
            unit.stage.set_rate(0);
            return false;
        }
        true
    }

    /// How full a harvester is, as a fixed-point fraction (0x100 is full).
    ///
    /// port: DRIVE.CPP DriveClass::Tiberium_Load
    pub fn tiberium_load(&self, id: usize) -> u32 {
        let unit = &self.units[id];
        if unit.class().name == "HARV" {
            cardinal_to_fixed(u32::from(STEP_COUNT), u32::from(unit.tiberium))
        } else {
            0
        }
    }

    /// The refinery to unload at: the one it last headed for, if still its
    /// house's, else the nearest that will take it.
    ///
    /// port: UNIT.CPP UnitClass::Find_Best_Refinery
    fn find_best_refinery(&mut self, id: usize) -> Option<usize> {
        if let Some(b) = self.units[id].tiberium_unload_refinery {
            let building = self.buildings.get(b);
            if building.is_some_and(|r| {
                r.house == self.units[id].house
                    && r.missions.current != Some(Mission::Deconstruction)
                    && r.class().name == "PROC"
            }) {
                return Some(b);
            }
            self.units[id].tiberium_unload_refinery = None;
        }
        self.find_docking_bay(ObjectRef::Unit(id), "PROC")
    }

    /// The nearest of the house's buildings of a kind that will take the
    /// object, if the house had one at its last turn. (No refinery is ever
    /// made the leader.)
    pub(crate) fn find_docking_bay(&mut self, object: ObjectRef, name: &str) -> Option<usize> {
        self.find_friendly_docking_bay(object, name, false)
    }

    /// [`World::find_docking_bay`], among its allies' too if `friendly`.
    ///
    /// port: TECHNO.CPP TechnoClass::Find_Docking_Bay
    pub(crate) fn find_friendly_docking_bay(
        &mut self,
        object: ObjectRef,
        name: &str,
        friendly: bool,
    ) -> Option<usize> {
        let house = self.owner_of(object).expect("technos have owners");
        let btype = td_data::BuildingType::from_name(name)
            .expect("a building type")
            .id;
        if self.bscan[house as usize] & (1 << btype) == 0 {
            return None;
        }
        let mut best = None;
        let mut bestval = -1;
        let ids: Vec<usize> = self.buildings.ids().to_vec();
        for b in ids {
            let Some(building) = self.buildings.get(b) else {
                continue;
            };
            let its_side = if friendly {
                self.is_ally(building.house, Some(house))
            } else {
                building.house == house
            };
            if !its_side || building.is_in_limbo || building.btype != btype {
                continue;
            }
            if self.transmit(object, Radio::CanLoad, Some(ObjectRef::Building(b))) == Radio::Roger {
                let dist = distance(
                    self.center_coord_of(object),
                    self.object_target_coord(ObjectRef::Building(b)),
                );
                if bestval == -1 || dist < bestval {
                    best = Some(b);
                    bestval = dist;
                }
            }
        }
        best
    }

    /// A clear cell near the object: the last clear one in the nearest ring
    /// with any. Cell 0 if none. As in the original, cells left of the
    /// object are taken on its own row whatever the ring's row (see
    /// [`xy_cell`]).
    ///
    /// port: TECHNO.CPP TechnoClass::Nearby_Location
    pub(crate) fn techno_nearby_location(&self, object: ObjectRef) -> CellNumber {
        let cell = i32::from(coord_cell(self.center_coord_of(object)));
        let clear = |n: i32| {
            self.bounds.contains(n)
                && self.cells[n as usize].is_generally_clear(self.scenario_init > 0)
        };
        let mut best = 0;
        for radius in 0..32 {
            for x in -radius..=radius {
                for n in [cell + xy_cell(x, -radius), cell + xy_cell(x, radius)] {
                    if clear(n) {
                        best = n;
                    }
                }
            }
            for y in -(radius - 1)..radius {
                for n in [cell + xy_cell(-radius, y), cell + xy_cell(radius, y)] {
                    if clear(n) {
                        best = n;
                    }
                }
            }
            if best != 0 {
                break;
            }
        }
        best as CellNumber
    }

    /// Heading into a building or transport: a harvester heading for a
    /// refinery takes it as the one to unload at; then as
    /// [`World::foot_mission_enter`].
    ///
    /// port: UNIT.CPP UnitClass::Mission_Enter
    pub(crate) fn unit_mission_enter(&mut self, id: usize) -> i32 {
        let unit = &self.units[id];
        let contact = unit
            .radio
            .or_else(|| self.as_techno(unit.archive_target))
            .or_else(|| self.as_techno(unit.nav_com));
        if self.units[id].class().is_harvester
            && let Some(ObjectRef::Building(b)) = contact
            && self.buildings[b].class().name == "PROC"
        {
            self.units[id].tiberium_unload_refinery = Some(b);
        }
        self.foot_mission_enter(ObjectRef::Unit(id))
    }

    /// Going into a transport (or a building): keep checking in with it,
    /// and give up if it says no (unless already held by it). With nothing
    /// to go into, a harvester goes back to harvesting and anything else
    /// idles.
    ///
    /// port: FOOT.CPP FootClass::Mission_Enter
    pub(crate) fn foot_mission_enter(&mut self, object: ObjectRef) -> i32 {
        let archive = match object {
            ObjectRef::Unit(i) => self.units[i].archive_target,
            ObjectRef::Infantry(i) => self.infantry[i].archive_target,
            _ => unreachable!("only soldiers and vehicles enter on foot"),
        };
        let contact = self
            .radio_of(object)
            .or_else(|| self.as_techno(archive))
            .or_else(|| self.as_techno(self.nav_com_of(object)));
        match contact {
            Some(contact) => {
                if self.transmit(object, Radio::Docking, Some(contact)) != Radio::Roger
                    && !self.is_tethered(object)
                {
                    self.transmit(object, Radio::OverOut, None);
                    self.enter_idle_mode(object);
                }
            }
            None => {
                if self.missions(object).is_some_and(|m| m.queued.is_none()) {
                    if let ObjectRef::Unit(i) = object
                        && self.units[i].class().is_harvester
                    {
                        self.assign_mission(object, Mission::Harvest);
                        self.assign_target(object, Some(Target::Object(object)));
                        self.assign_destination(object, None);
                    } else {
                        match object {
                            ObjectRef::Unit(i) => self.units[i].archive_target = None,
                            ObjectRef::Infantry(i) => self.infantry[i].archive_target = None,
                            _ => {}
                        }
                        self.enter_idle_mode(object);
                    }
                }
            }
        }
        TICKS_PER_SECOND / 2
    }

    /// Reaching the middle of a cell while tethered: inside the building it
    /// is docking at, it goes in; out of it again (and not entering), it
    /// says it's clear and a harvester heads back to its field.
    ///
    /// port: UNIT.CPP UnitClass::Per_Cell_Process (the radio part). Returns
    /// false if it went into the building.
    pub(crate) fn unit_per_cell_dock(&mut self, id: usize, center: bool) -> bool {
        let object = ObjectRef::Unit(id);
        let cell = self.units[id].cell();
        let whom = self.units[id].radio;
        if self.units[id].is_tethered
            && center
            && let Some(whom) = whom
            && let ObjectRef::Building(b) = whom
            && self.units[id].missions.current == Some(Mission::Enter)
            && self.cell_building(cell) == Some(whom)
        {
            match self.transmit(object, Radio::ImIn, Some(whom)) {
                Radio::Roger => {}
                Radio::Attach => {
                    self.foot_mark(object, false);
                    self.special_flag = true;
                    self.unit_limbo(id);
                    self.special_flag = false;
                    self.attach(b, object);
                    return false;
                }
                _ => self.unit_scatter(id, 0, true, false),
            }
        }
        let unit = &self.units[id];
        let mission = unit.missions.current;
        let nav_object = self.as_techno(unit.nav_com);
        if unit.is_tethered
            && center
            && (mission != Some(Mission::Enter)
                || (nav_object.is_some() && unit.radio != nav_object))
            && mission != Some(Mission::Unload)
        {
            if self.cell_building(cell).is_some() && self.units[id].nav_com.is_none() {
                self.unit_scatter(id, 0, true, true);
            } else {
                let contact = self.units[id].radio;
                let harvester = self.units[id].class().name == "HARV";
                if self.transmit(object, Radio::Unloaded, None) == Radio::RunAway {
                    let repair_bay = matches!(contact, Some(ObjectRef::Building(b))
                        if self.buildings.get(b).is_some_and(|r| r.class().name == "FIX"));
                    if harvester && matches!(contact, Some(ObjectRef::Building(_))) && !repair_bay {
                        self.assign_mission(object, Mission::Harvest);
                    } else if self.units[id].nav_com.is_none() {
                        self.unit_scatter(id, 0, true, false);
                    }
                } else if harvester {
                    let archive = self.units[id].archive_target;
                    if archive.is_some() {
                        self.assign_mission(object, Mission::Harvest);
                        self.assign_destination(object, archive);
                        self.units[id].archive_target = None;
                    } else if self.units[id].nav_com.is_none() {
                        self.unit_scatter(id, 0, true, false);
                    }
                }
            }
        }
        true
    }

    /// Drives a fixed track: into or out of a refinery.
    ///
    /// port: DRIVE.CPP DriveClass::Force_Track
    pub(crate) fn force_track(&mut self, id: usize, track: i32, coord: Coordinate) {
        let drive = &mut self.units[id].drive;
        drive.track_number = track;
        drive.track_index = 0;
        self.unit_start_driver(id, coord);
    }

    /// Takes a vehicle off the map without deleting it: it stops, says
    /// goodbye on the radio, everything lets go of it, and it leaves its
    /// cells, its layer and the logic.
    ///
    /// port: UNIT.CPP UnitClass::Limbo, FOOT.CPP FootClass::Limbo,
    /// RADIO.CPP RadioClass::Limbo, OBJECT.CPP ObjectClass::Limbo
    pub(crate) fn unit_limbo(&mut self, id: usize) {
        if self.units[id].is_in_limbo {
            return;
        }
        let object = ObjectRef::Unit(id);
        self.unit_stop_driver(id);
        self.transmit(object, Radio::OverOut, None);
        self.detach_all(object, true);
        if self.units[id].foot.is_down {
            self.foot_mark(object, false);
        }
        self.layer.remove(object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
        self.units[id].is_in_limbo = true;
    }

    /// Puts a vehicle from limbo back on the map, at the end of the logic.
    /// While a scenario loads (`scenario_init`) it goes in regardless of
    /// what is there.
    ///
    /// port: UNIT.CPP UnitClass::Unlimbo, TURRET.CPP TurretClass::Unlimbo,
    /// FOOT.CPP FootClass::Unlimbo, TECHNO.CPP TechnoClass::Unlimbo,
    /// OBJECT.CPP ObjectClass::Unlimbo
    pub(crate) fn unit_unlimbo(
        &mut self,
        id: usize,
        coord: Coordinate,
        dir: Dir,
        scenario_init: bool,
    ) -> bool {
        let dir = facing_dir(crate::dir::dir_facing(dir));
        let object = ObjectRef::Unit(id);
        if !self.units[id].is_in_limbo || self.units[id].foot.is_down {
            return false;
        }
        if !scenario_init
            && self.unit_can_enter_cell(id, i32::from(coord_cell(coord)))
                != crate::path::MoveType::Ok
        {
            return false;
        }
        let unit = &mut self.units[id];
        unit.is_in_limbo = false;
        unit.coord = coord;
        self.foot_mark(object, true);
        self.layer_add(object);
        self.logic.push(object);
        // TechnoClass::Unlimbo.
        self.units[id].facing.set(dir);
        self.unit_enter_idle_mode(id, true);
        self.commence(object);
        let cell = i32::from(coord_cell(coord));
        self.units[id].foot.is_locked = self.bounds.contains(cell);
        // FootClass::Unlimbo.
        let house = self.units[id].house;
        self.revealed(object, house);
        self.units[id].foot.path[0] = crate::path::END;
        // TurretClass::Unlimbo, UnitClass::Unlimbo.
        let unit = &mut self.units[id];
        unit.turret_facing.set(dir);
        let (utype, house) = (unit.utype, unit.house);
        // Placed outside the playable area, it starts cloaked.
        if unit.is_cloakable && !unit.foot.is_locked {
            unit.cloak = crate::cloak::Cloak::Cloaked;
        }
        unit.stage.set_rate(0);
        unit.stage.stage = 0;
        if matches!(unit.class().name, "BOAT" | "LST") {
            unit.is_a_loaner = true;
        }
        // The gunboat's wake animates.
        if unit.class().name == "BOAT" {
            unit.stage.set_rate(2);
        }
        let h = &mut self.houses[house as usize];
        h.uscan |= 1 << utype;
        h.active_uscan |= 1 << utype;
        true
    }

    /// Takes a vehicle in: into limbo, and to the front of the hold.
    ///
    /// port: CARGO.CPP CargoClass::Attach
    fn attach(&mut self, building: usize, object: ObjectRef) {
        if let ObjectRef::Unit(u) = object {
            self.unit_limbo(u);
        }
        self.buildings[building].cargo.insert(0, object);
    }

    /// A refinery's part: start up as the harvester arrives, then take one
    /// scoop's worth of credits each time the unloading animation comes
    /// round, and once it is empty, let it out. Each scoop clears the cell
    /// it comes out into.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Harvest
    pub(crate) fn building_mission_harvest(&mut self, id: usize) -> i32 {
        let b = &self.buildings[id];
        match b.missions.status {
            INITIAL => {
                self.begin_mode(id, BSTATE_ACTIVE, false);
                self.buildings[id].missions.status = WAIT_FOR_DOCK;
            }
            WAIT_FOR_DOCK if b.ready_to_commence => {
                self.buildings[id].ready_to_commence = false;
                self.buildings[id].missions.status = MIDDLE;
                self.begin_mode(id, BSTATE_AUX1, false);
            }
            MIDDLE if b.ready_to_commence => {
                self.buildings[id].ready_to_commence = false;
                let center = coord_cell(self.buildings[id].center_coord());
                let exit = adjacent_cell(center, Facing::SW).expect("buildings are on the map");
                self.special_is_scatter = true;
                self.incoming(exit, 0, true, false);
                self.special_is_scatter = false;
                if let Some(&ObjectRef::Unit(u)) = self.buildings[id].cargo.first() {
                    let bail = self.offload_tiberium_bail(u);
                    if bail != 0 {
                        let house = self.buildings[id].house;
                        self.harvested(house, bail);
                        if self.tiberium_load(u) != 0 {
                            return 1;
                        }
                    }
                }
                self.begin_mode(id, BSTATE_AUX2, false);
                self.buildings[id].missions.status = WAIT_FOR_UNDOCK;
            }
            WAIT_FOR_UNDOCK if b.ready_to_commence => {
                if !self.buildings[id].cargo.is_empty() {
                    let object = self.buildings[id].cargo.remove(0);
                    self.exit_object(id, object);
                }
                self.assign_mission(ObjectRef::Building(id), Mission::Guard);
            }
            _ => {}
        }
        1
    }

    /// One scoop out of a harvester, in credits: 25 for the player's; the
    /// computer's are worth far more, from a slip in the original's
    /// arithmetic.
    ///
    /// port: DRIVE.CPP DriveClass::Offload_Tiberium_Bail (campaign)
    fn offload_tiberium_bail(&mut self, id: usize) -> i32 {
        let unit = &mut self.units[id];
        if unit.tiberium == 0 {
            return 0;
        }
        unit.tiberium -= 1;
        if self.is_human(self.units[id].house) {
            FULL_LOAD_CREDITS / i32::from(STEP_COUNT)
        } else {
            FULL_LOAD_CREDITS + (FULL_LOAD_CREDITS / 3) / i32::from(STEP_COUNT)
        }
    }

    /// The house stores Tiberium, up to its capacity.
    ///
    /// port: HOUSE.CPP HouseClass::Harvested
    pub(crate) fn harvested(&mut self, house: crate::house::House, tiberium: i32) {
        let h = house as usize;
        self.tiberium[h] += tiberium;
        if self.tiberium[h] > self.capacity[h] {
            self.tiberium[h] = self.capacity[h];
            self.houses[h].is_maxed_out = true;
        }
        self.harvested_credits[h] += tiberium;
    }

    /// Changes how much Tiberium the house can store; what no longer fits
    /// is returned. Not in anger (a building opening or sold), it is
    /// refunded as money.
    ///
    /// port: HOUSE.CPP HouseClass::Adjust_Capacity
    pub(crate) fn adjust_capacity(
        &mut self,
        house: crate::house::House,
        adjust: i32,
        inanger: bool,
    ) -> i32 {
        let h = house as usize;
        self.capacity[h] = (self.capacity[h] + adjust).max(0);
        let mut spill = 0;
        if self.tiberium[h] > self.capacity[h] {
            spill = self.tiberium[h] - self.capacity[h];
            self.tiberium[h] = self.capacity[h];
            if !inanger {
                self.credits[h] += spill;
                spill = 0;
            } else {
                self.houses[h].is_maxed_out = true;
            }
        }
        spill
    }

    /// Lets a harvester out of a refinery: it reappears in the doorway,
    /// facing out, held by the refinery, and drives out to harvest.
    ///
    /// port: BUILDING.CPP BuildingClass::Exit_Object (a refinery's harvester)
    fn exit_object(&mut self, id: usize, object: ObjectRef) {
        let building = ObjectRef::Building(id);
        let ObjectRef::Unit(u) = object else {
            debug_assert!(false, "only harvesters come out of buildings so far");
            return;
        };
        debug_assert!(
            self.buildings[id].class().name == "PROC",
            "factories aren't ported"
        );
        self.units[u].foot.is_locked = true;
        let center = coord_cell(self.buildings[id].center_coord());
        let cell = adjacent_cell(center, Facing::SW).expect("buildings are on the map");
        self.scenario_init += 1;
        let at = coord_add(self.units[u].coord, 0x0055_0060);
        if self.unit_unlimbo(u, at, DIR_SW_X2, true) {
            self.units[u].facing.set(DIR_SW_X2);
            self.transmit(building, Radio::Hello, Some(object));
            self.transmit(building, Radio::Tether, None);
            self.assign_mission(object, Mission::Harvest);
            self.force_track(u, OUT_OF_REFINERY, cell_coord(cell));
            self.units[u].foot.speed = 128;
        }
        self.scenario_init -= 1;
    }

    /// The object's weapon.
    pub(crate) fn primary_of(&self, object: ObjectRef) -> i8 {
        match object {
            ObjectRef::Unit(i) => self.units[i].class().primary,
            ObjectRef::Infantry(i) => self.infantry[i].class().primary,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().primary,
            ObjectRef::Building(i) => self.buildings[i].class().primary,
            _ => WEAPON_NONE,
        }
    }

    /// Gets out of the way: soldiers and vehicles.
    pub(crate) fn scatter(
        &mut self,
        object: ObjectRef,
        threat: Coordinate,
        forced: bool,
        nokidding: bool,
    ) {
        match object {
            ObjectRef::Unit(i) => self.unit_scatter(i, threat, forced, nokidding),
            ObjectRef::Infantry(i) => self.infantry_scatter(i, threat, forced, nokidding),
            ObjectRef::Aircraft(i) => self.aircraft_scatter(i),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use crate::house::House;
    use crate::world::World;

    /// A world with one harvester each for the player and the computer.
    fn two_harvesters() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,HARV,256,1942,0,Guard,None\r\n1=BadGuy,HARV,256,1950,0,Guard,None\r\n",
        );
        let mut world = World::for_scenario("HARVEST", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn a_scoop_is_worth_far_more_to_the_computer() {
        let mut world = two_harvesters();
        world.units[0].tiberium = 2;
        world.units[1].tiberium = 1;
        assert_eq!(world.tiberium_load(0), 0x100 * 2 / 28);
        assert_eq!(world.offload_tiberium_bail(0), 25);
        assert_eq!(world.offload_tiberium_bail(1), 708);
        assert_eq!(world.offload_tiberium_bail(1), 0, "empty");
        assert_eq!(world.units[0].tiberium, 1);
    }

    #[test]
    fn stored_tiberium_is_capped_and_a_lost_silo_spills_it() {
        let mut world = two_harvesters();
        let h = House::Good as usize;
        world.adjust_capacity(House::Good, 1000, false);
        world.harvested(House::Good, 1200);
        assert_eq!(world.tiberium[h], 1000);
        assert_eq!(world.harvested_credits[h], 1200);
        let credits = world.credits[h];
        // Destroyed: what no longer fits is lost.
        assert_eq!(world.adjust_capacity(House::Good, -400, true), 400);
        assert_eq!(world.credits[h], credits);
        // Sold: it is paid out.
        assert_eq!(world.adjust_capacity(House::Good, -100, false), 0);
        assert_eq!(world.tiberium[h], 500);
        assert_eq!(world.credits[h], credits + 100);
    }
}
