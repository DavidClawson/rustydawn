//! What soldiers and vehicles share about moving ([`Foot`]: the planned path,
//! where they are heading, the path search), and how soldiers walk.
//!
//! A soldier given somewhere to go finds a path there and walks it one cell at
//! a time, from spot to spot. Each step heads for a free spot in the next cell
//! (preferring the corner nearest where it came from) and claims it at once,
//! so other soldiers route round. On arrival the soldier looks around, and
//! either takes the next step or, at the destination, goes back to its idle
//! mission. Vehicles drive along tracks instead (see [`crate::drive`]).
//!
//! Not ported yet: lying down and crawling, capturing, sabotage, attacking what blocks the way, crates, cell
//! triggers, Tiberium hurting soldiers, and the radio contact a tethered
//! soldier keeps.
//!
//! port: FOOT.CPP FootClass, INFANTRY.CPP InfantryClass (movement)

use td_data::{
    DO_CRAWL, DO_GET_UP, DO_PRONE, DO_STAND_READY, DO_WALK, LandType, OverlayType, WEAPON_NONE,
};

use crate::coord::{
    Coordinate, coord_add, coord_cell, coord_move, direction, direction8, distance, spot_index,
};
use crate::fixed::fixed_to_cardinal;
use crate::harvest::Radio;
use crate::infantry::STOPPING_COORD_ABS;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL};
use crate::mission::{Countdown, Mission};
use crate::path::{self, END, FacingType, MoveType, PathMover};
use crate::target::Target;
use crate::world::World;

/// Moves a soldier keeps planned (C++ `CONQUER_PATH_MAX`).
pub const CONQUER_PATH_MAX: usize = 9;
/// Ticks between path searches (C++ `FootClass::PATH_DELAY`).
pub const PATH_DELAY: i32 = 15;
/// Path searches before a blocked soldier gives up (C++
/// `FootClass::PATH_RETRY`).
pub const PATH_RETRY: i32 = 10;
/// The move buffer `Basic_Path` searches with (C++ `workpath1[200]`).
const WORKPATH_SIZE: usize = 200;
/// The flame tank's weapon (C++ `WEAPON_FLAME_TONGUE`).
const WEAPON_FLAME_TONGUE: i8 = 6;
/// Full throttle (C++ `MPH_LIGHT_SPEED`).
pub(crate) const MPH_LIGHT_SPEED: u32 = 255;

/// The movement state soldiers and vehicles share (C++ FootClass members).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Foot {
    /// The next moves towards the destination, [`END`] after the last (C++
    /// `Path`).
    pub path: [FacingType; CONQUER_PATH_MAX],
    /// Where it is moving to now, 0 when still (C++ `HeadToCoord`).
    pub head_to: Coordinate,
    /// Moving to `head_to` (C++ `IsDriving`).
    pub is_driving: bool,
    /// Throttle, 0-255 (C++ `Speed`).
    pub speed: u8,
    /// When it may look for a path again (C++ `PathDelay`).
    pub path_delay: Countdown,
    /// Path searches left before giving up on a blocked route (C++
    /// `TryTryAgain`).
    pub try_try_again: i32,
    /// The destination is new: a blocked route draws a complaint (C++
    /// `IsNewNavCom`).
    pub is_new_nav_com: bool,
    /// On the map: in its cell's occupier list (C++ `IsDown`).
    pub is_down: bool,
    /// Has been inside the map, and may not leave it (C++ `IsLocked`).
    pub is_locked: bool,
    /// Holds back the computer calling defenders against this one again,
    /// once it has sent enough (C++ `BaseAttackTimer`).
    pub base_attack_timer: Countdown,
    /// The target and destination put aside with the mission, while it deals
    /// with something in the way (C++ `SuspendedTarCom`, `SuspendedNavCom`).
    pub suspended_tar_com: Option<Target>,
    pub suspended_nav_com: Option<Target>,
    /// The team it belongs to (C++ `Team`), and the next member after it
    /// (C++ `Member`): a team's members are a list through this field.
    pub team: Option<usize>,
    pub member: Option<ObjectRef>,
    /// Has joined its team where the team is, and takes part in its
    /// missions (C++ `IsInitiated`).
    pub is_initiated: bool,
    /// Just put down by a hovercraft, until it reaches the next cell (C++
    /// `IsUnloading`).
    pub is_unloading: bool,
    /// An MCV turning to unfold, which it does once turned (C++
    /// `IsDeploying`).
    pub is_deploying: bool,
    /// Where it was told to go, fighting on the way (not in the original:
    /// see [`crate::march`]).
    #[serde(default)]
    pub march: Option<CellNumber>,
    /// Going there as one of a group (see [`crate::formation`]).
    #[serde(default)]
    pub formation: Option<crate::formation::Formation>,
    /// What it does until told otherwise (see [`crate::standing`]).
    #[serde(default)]
    pub standing: Option<crate::standing::Standing>,
}

impl Foot {
    /// Standing still with nowhere to go, made at `frame`; `is_locked` if it
    /// starts inside the map.
    pub fn new(frame: u32, is_locked: bool) -> Self {
        Self {
            base_attack_timer: Countdown::new(frame, 0),
            path: [END; CONQUER_PATH_MAX],
            head_to: 0,
            is_driving: false,
            speed: 0,
            path_delay: Countdown::new(frame, 0),
            try_try_again: PATH_RETRY,
            is_new_nav_com: false,
            is_down: false,
            is_locked,
            suspended_tar_com: None,
            suspended_nav_com: None,
            team: None,
            member: None,
            is_initiated: false,
            is_unloading: false,
            is_deploying: false,
            march: None,
            formation: None,
            standing: None,
        }
    }
}

/// Leptons to whole cells, rounded (C++ `Lepton_To_Cell`).
pub(crate) fn lepton_to_cell(lepton: i32) -> i32 {
    ((lepton + 0x80) as u32 >> 8) as i32
}

/// The centre of the next cell in `facing` from the cell `coord` is in.
///
/// port: FUNCTION.H Adjacent_Cell (COORDINATE), Coord_Snap
pub(crate) fn adjacent_cell_coord(coord: Coordinate, facing: FacingType) -> Coordinate {
    const ADJACENT_COORD: [Coordinate; 8] = [
        0xFF00_0000,
        0xFF00_0100,
        0x0000_0100,
        0x0100_0100,
        0x0100_0000,
        0x0100_FF00,
        0x0000_FF00,
        0xFF00_FF00,
    ];
    (coord_add(ADJACENT_COORD[(facing & 7) as usize], coord) & 0xFF00_FF00) | 0x0080_0080
}

/// What a path search asks of the map for the object searching.
struct FootMover<'a> {
    world: &'a World,
    object: ObjectRef,
    /// Where the search is headed (C++ `DestLocation`).
    dest: i32,
}

/// Cells from the destination within which threat is ignored (C++
/// `THREAT_THRESHOLD`).
const THREAT_THRESHOLD: i32 = 5;

impl PathMover for FootMover<'_> {
    /// Members of round-about teams also keep out of regions their house
    /// rates above `threat`, but for near the destination.
    ///
    /// port: FINDPATH.CPP FootClass::Passable_Cell
    fn passable(
        &mut self,
        cell: i32,
        _face: FacingType,
        threat: i32,
        mut threshold: MoveType,
    ) -> i32 {
        let movement = self.world.can_enter_cell(self.object, cell);
        let here = i32::from(coord_cell(self.world.coord_of(self.object)));
        if movement < MoveType::MovingBlock && cell_distance_i32(here, cell) > 1 {
            threshold = MoveType::MovingBlock;
        }
        if movement > threshold {
            return 0;
        }
        if threat != -1 && cell_distance_i32(cell, self.dest) > THREAT_THRESHOLD {
            let owner = self
                .world
                .owner_of(self.object)
                .expect("movers have owners");
            if self.world.cell_threat(cell as CellNumber, owner) > threat {
                return 0;
            }
        }
        match movement {
            MoveType::Ok | MoveType::Cloak => 1,
            MoveType::MovingBlock => 3,
            MoveType::Destroyable => 8,
            MoveType::Temp => 10,
            MoveType::No => 0,
        }
    }

    fn begin(&mut self, dest: i32) -> i32 {
        self.dest = dest;
        match self.world.foot(self.object).team {
            Some(team) if self.world.team_types[self.world.teams[team].class].is_round_about => {
                self.world.teams[team].risk
            }
            _ => -1,
        }
    }
}

/// `Distance(CELL, CELL)` for cell numbers that may be off the map.
fn cell_distance_i32(a: i32, b: i32) -> i32 {
    let dx = ((a & 63) - (b & 63)).abs();
    let dy = (((a >> 6) & 63) - ((b >> 6) & 63)).abs();
    if dy > dx {
        dy + (dx >> 1)
    } else {
        dx + (dy >> 1)
    }
}

impl World {
    /// A soldier's or vehicle's movement state.
    pub(crate) fn foot(&self, object: ObjectRef) -> &Foot {
        match object {
            ObjectRef::Infantry(i) => &self.infantry[i].foot,
            ObjectRef::Unit(i) => &self.units[i].foot,
            ObjectRef::Aircraft(i) => &self.aircraft[i].foot,
            _ => unreachable!("only soldiers, vehicles and aircraft move"),
        }
    }

    pub(crate) fn foot_mut(&mut self, object: ObjectRef) -> &mut Foot {
        match object {
            ObjectRef::Infantry(i) => &mut self.infantry[i].foot,
            ObjectRef::Unit(i) => &mut self.units[i].foot,
            ObjectRef::Aircraft(i) => &mut self.aircraft[i].foot,
            _ => unreachable!("only soldiers, vehicles and aircraft move"),
        }
    }

    /// Where the object means to go (C++ `NavCom`).
    pub(crate) fn nav_com_of(&self, object: ObjectRef) -> Option<Target> {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].nav_com,
            ObjectRef::Unit(i) => self.units[i].nav_com,
            ObjectRef::Aircraft(i) => self.aircraft[i].nav_com,
            ObjectRef::Building(_)
            | ObjectRef::Terrain(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => None,
        }
    }

    /// What the object means to attack (C++ `TarCom`).
    pub(crate) fn tar_com_of(&self, object: ObjectRef) -> Option<Target> {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].tar_com,
            ObjectRef::Unit(i) => self.units[i].tar_com,
            ObjectRef::Aircraft(i) => self.aircraft[i].tar_com,
            ObjectRef::Building(i) => self.buildings[i].tar_com,
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => None,
        }
    }

    /// Whether the object may move into `cell`, and if not, what's in the way.
    pub(crate) fn can_enter_cell(&self, object: ObjectRef, cell: i32) -> MoveType {
        match object {
            ObjectRef::Infantry(i) => self.infantry_can_enter_cell(i, cell),
            ObjectRef::Unit(i) => self.unit_can_enter_cell(i, cell),
            ObjectRef::Aircraft(i) => self.aircraft_can_enter_cell(i, cell),
            _ => MoveType::No,
        }
    }

    /// Whether an aircraft may land in `cell`: clear ground on the map, and
    /// for the player's, a cell they can see.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Can_Enter_Cell
    fn aircraft_can_enter_cell(&self, id: usize, cell: i32) -> MoveType {
        if !self.bounds.contains(cell) {
            return MoveType::No;
        }
        let c = &self.cells[cell as usize];
        if !c.is_generally_clear(self.scenario_init > 0) {
            return MoveType::No;
        }
        let house = self.aircraft[id].house;
        if house == self.scenario.player && !c.is_visible(house) {
            return MoveType::No;
        }
        MoveType::Ok
    }

    /// Stops moving. Returns whether it was moving.
    pub(crate) fn stop_driver(&mut self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Infantry(i) => self.infantry_stop_driver(i),
            ObjectRef::Unit(i) => self.unit_stop_driver(i),
            _ => false,
        }
    }

    /// Whether a soldier may walk into `cell`, and if not, what's in the way.
    ///
    /// One capturing (or sabotaging) may walk into the building (or
    /// aircraft) it's after, and isn't stopped by an aircraft parked on its
    /// pad.
    ///
    /// Not ported yet: entering a transport, and a flame thrower burning
    /// through trees.
    ///
    /// port: INFANTRY.CPP InfantryClass::Can_Enter_Cell
    pub fn infantry_can_enter_cell(&self, id: usize, cell: i32) -> MoveType {
        if !(0..MAP_CELL_TOTAL as i32).contains(&cell) {
            return MoveType::No;
        }
        let soldier = &self.infantry[id];
        // Once inside the map, a soldier can't leave it. (No soldier is a
        // loaner.)
        if soldier.foot.is_locked && self.scenario_init == 0 && !self.bounds.contains(cell) {
            return MoveType::No;
        }
        let c = &self.cells[cell as usize];
        if let Some(overlay) = OverlayType::get(c.overlay) {
            if overlay.is_crate && !self.is_human(soldier.house) {
                return MoveType::No;
            }
            if overlay.is_wall && c.overlay_data / 16 != overlay.damage_levels {
                return MoveType::No;
            }
        }
        let armed = soldier.class().primary != WEAPON_NONE;
        let mut retval = MoveType::Ok;
        let mission = soldier.missions.current;
        let capturing = matches!(mission, Some(Mission::Capture | Mission::Sabotage));
        for object in self.occupiers(cell as CellNumber) {
            if object == ObjectRef::Infantry(id) {
                continue;
            }
            // A landed aircraft in radio contact (on its pad) doesn't stop a
            // capture.
            if capturing
                && let ObjectRef::Aircraft(a) = object
                && self.aircraft[a].radio.is_some()
            {
                continue;
            }
            // Into the transport it is boarding, once held for it.
            if mission == Some(Mission::Enter)
                && soldier.nav_com == Some(Target::Object(object))
                && soldier.is_tethered
            {
                return MoveType::Ok;
            }
            // Always into the building being captured.
            if capturing
                && matches!(object, ObjectRef::Building(_) | ObjectRef::Aircraft(_))
                && (soldier.nav_com == Some(Target::Object(object))
                    || soldier.tar_com == Some(Target::Object(object)))
            {
                return MoveType::Ok;
            }
            if self.is_ally(soldier.house, self.owner_of(object)) {
                match object {
                    ObjectRef::Unit(u) => {
                        // Still rolling into its last cell counts too.
                        let unit = &self.units[u];
                        let moving = unit.foot.is_driving || unit.nav_com.is_some();
                        // (A stuck one won't get out of the way.)
                        if unit.is_stuck && !moving {
                            return MoveType::No;
                        }
                        retval = retval.max(if moving {
                            MoveType::MovingBlock
                        } else {
                            MoveType::Temp
                        });
                    }
                    ObjectRef::Terrain(_) | ObjectRef::Aircraft(_) | ObjectRef::Building(_) => {
                        return MoveType::No;
                    }
                    ObjectRef::Infantry(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {}
                }
            } else if matches!(object, ObjectRef::Unit(u)
                if self.units[u].cloak == crate::cloak::Cloak::Cloaked)
            {
                retval = retval.max(MoveType::Cloak);
            } else {
                if !armed {
                    return MoveType::No;
                }
                match object {
                    // Only a flame thrower gets through trees (not ported).
                    ObjectRef::Terrain(_) => return MoveType::No,
                    _ => retval = retval.max(MoveType::Destroyable),
                }
            }
        }
        // Water, rock and walls: foot speed 0 in CONST.CPP Ground[].
        let passable_land = !matches!(c.land, LandType::Water | LandType::Rock | LandType::Wall);
        if retval == MoveType::Ok && !passable_land {
            return MoveType::No;
        }
        if retval == MoveType::Ok && c.vehicle {
            return MoveType::No;
        }
        if c.inf_type.is_some() {
            if self.is_ally(soldier.house, c.inf_type) {
                if c.spots_full() {
                    retval = retval.max(MoveType::MovingBlock);
                }
            } else if armed {
                retval = retval.max(MoveType::Destroyable);
            } else {
                return MoveType::No;
            }
        }
        if retval == MoveType::Ok && c.spots_full() {
            return MoveType::No;
        }
        retval
    }

    /// Claims the spot `coord` is in for a soldier.
    ///
    /// port: INFANTRY.CPP InfantryClass::Set_Occupy_Bit
    pub(crate) fn set_occupy_bit(&mut self, id: usize, coord: Coordinate) {
        let cell = usize::from(coord_cell(coord));
        let house = self.infantry[id].house;
        let c = &mut self.cells[cell];
        c.spots |= 1 << spot_index(coord);
        c.inf_type = Some(house);
    }

    /// Frees the spot `coord` is in.
    ///
    /// port: INFANTRY.CPP InfantryClass::Clear_Occupy_Bit
    pub(crate) fn clear_occupy_bit(&mut self, coord: Coordinate) {
        let c = &mut self.cells[usize::from(coord_cell(coord))];
        c.spots &= !(1 << spot_index(coord));
        if c.spots & 0x1F == 0 {
            c.inf_type = None;
        }
    }

    /// The free spot in `cell` nearest `coord`, or 0 if there is none (or a
    /// vehicle or tree fills the cell). With `any`, the nearest spot, free or
    /// not. When the centre is wanted but taken, which corner to try first is
    /// random.
    ///
    /// port: CELL.CPP CellClass::Closest_Free_Spot
    pub(crate) fn closest_free_spot(&mut self, coord: Coordinate, any: bool) -> Coordinate {
        const SEQUENCE: [[u8; 4]; 5] = [
            [1, 2, 3, 4],
            [0, 2, 3, 4],
            [0, 1, 4, 3],
            [0, 1, 4, 2],
            [0, 2, 3, 1],
        ];
        const ALTERNATE: [[u8; 4]; 4] = [[1, 2, 3, 4], [2, 3, 4, 1], [3, 4, 1, 2], [4, 1, 2, 3]];
        let spot = spot_index(coord);
        let corner = coord & 0xFF00_FF00;
        let c = self.cells[usize::from(coord_cell(coord))];
        if !any && (c.vehicle || c.has_terrain) {
            return 0;
        }
        if any || c.is_spot_free(spot) {
            return coord_add(corner, STOPPING_COORD_ABS[usize::from(spot)]);
        }
        let sequence = if spot == 0 {
            ALTERNATE[self.rand.irandom(0, 3) as usize]
        } else {
            SEQUENCE[usize::from(spot)]
        };
        for pos in sequence {
            if c.is_spot_free(pos) {
                return coord_add(corner, STOPPING_COORD_ABS[usize::from(pos)]);
            }
        }
        0
    }

    /// Lifts a soldier or vehicle off the map (out of its cells' lists) or
    /// puts it back. Does nothing if it is already up, or already down, or
    /// in limbo.
    ///
    /// port: FOOT.CPP FootClass::Mark (MARK_UP, MARK_DOWN), OBJECT.CPP
    /// ObjectClass::Mark
    pub(crate) fn foot_mark(&mut self, object: ObjectRef, down: bool) {
        if self.foot(object).is_down == down
            || matches!(object, ObjectRef::Unit(i) if self.units[i].is_in_limbo)
            || matches!(object, ObjectRef::Aircraft(i) if self.aircraft[i].is_in_limbo)
        {
            return;
        }
        self.foot_mut(object).is_down = down;
        self.mark_threat(object, down);
        // Planes are never in a cell's list.
        if matches!(object, ObjectRef::Aircraft(i) if self.aircraft[i].class().is_fixed_wing) {
            return;
        }
        if down {
            self.place_down(object);
        } else {
            self.pick_up(object);
        }
    }

    /// Sets where a soldier is heading. The player's soldier, told again to go
    /// where it is going, gets up to go. One sent to board a transport calls
    /// it up (or, if the transport is busy with another, just heads its way
    /// to call later); turned away, it simply goes there.
    ///
    /// port: INFANTRY.CPP InfantryClass::Assign_Destination, FOOT.CPP
    /// FootClass::Assign_Destination
    pub(crate) fn infantry_assign_destination(&mut self, id: usize, target: Option<Target>) {
        if self.target_legal(target) {
            self.infantry_stop_driver(id);
        }
        let soldier = &self.infantry[id];
        if self.is_human(soldier.house)
            && self.target_legal(target)
            && soldier.nav_com == target
            && soldier.is_prone
            && !soldier.class().is_fraidy_cat
        {
            self.infantry_do_action(id, DO_GET_UP, false);
        }
        let object = ObjectRef::Infantry(id);
        let m = self.infantry[id].missions;
        if m.current == Some(Mission::Enter) || m.queued == Some(Mission::Enter) {
            if self.infantry[id].radio.is_none() {
                if let Some(techno) = self.as_techno(target) {
                    if self.radio_of(techno).is_some() {
                        self.infantry[id].archive_target = target;
                    } else if self.transmit(object, Radio::Hello, Some(techno)) == Radio::Roger {
                        if self.transmit(object, Radio::Docking, None) != Radio::Roger {
                            self.transmit(object, Radio::OverOut, None);
                            self.assign_mission(object, Mission::Move);
                        }
                    } else {
                        self.assign_mission(object, Mission::Move);
                    }
                }
            } else {
                self.infantry[id].foot.path[0] = END;
            }
        } else {
            self.infantry[id].foot.path[0] = END;
        }
        self.infantry[id].nav_com = target;
    }

    /// Picks a soldier's mission when it has nothing to do: attack its target,
    /// go where it was going, or guard.
    ///
    /// port: INFANTRY.CPP InfantryClass::Enter_Idle_Mode
    pub(crate) fn infantry_enter_idle_mode(&mut self, id: usize) {
        let soldier = &self.infantry[id];
        let mission = if soldier.tar_com.is_some() {
            Mission::Attack
        } else if soldier.nav_com.is_some() {
            Mission::Move
        } else {
            Mission::Guard
        };
        self.assign_mission(ObjectRef::Infantry(id), mission);
    }

    /// The move mission: once there is nowhere left to go, fall back to idle.
    /// A computer's soldier or vehicle also looks for something to attack on
    /// the way.
    ///
    /// port: FOOT.CPP FootClass::Mission_Move
    pub(crate) fn foot_mission_move(&mut self, object: ObjectRef) -> i32 {
        let queued = self.missions(object).and_then(|m| m.queued);
        if self.nav_com_of(object).is_none() && !self.foot(object).is_driving && queued.is_none() {
            self.enter_idle_mode(object);
        }
        let house = self.owner_of(object).expect("movers have owners");
        if !self.target_legal(self.tar_com_of(object)) && !self.is_human(house) {
            self.target_something_nearby(object, crate::combat::THREAT_RANGE);
        }
        crate::logic::TICKS_PER_SECOND + 3
    }

    /// A soldier's attack mission: an engineer sent at a building goes to
    /// capture it instead.
    ///
    /// port: INFANTRY.CPP InfantryClass::Mission_Attack
    pub(crate) fn infantry_mission_attack(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Infantry(id);
        let tar_com = self.infantry[id].tar_com;
        if self.infantry[id].class().name == "E6"
            && matches!(tar_com, Some(Target::Object(ObjectRef::Building(_))))
        {
            self.assign_destination(object, tar_com);
            self.assign_mission(object, Mission::Capture);
            return 1;
        }
        self.foot_mission_attack(object)
    }

    /// The capture (and sabotage) mission: the walking in is the movement's,
    /// and the capture happens on arrival (see
    /// [`World::infantry_per_cell_process`]). With nowhere left to go and
    /// nobody to wait for, idle, and get out of any building it's in.
    ///
    /// port: FOOT.CPP FootClass::Mission_Capture
    pub(crate) fn foot_mission_capture(&mut self, object: ObjectRef) -> i32 {
        if !self.target_legal(self.nav_com_of(object)) && self.radio_of(object).is_none() {
            self.enter_idle_mode(object);
            let cell = coord_cell(self.center_coord_of(object));
            if self.cell_building(cell).is_some() {
                self.scatter(object, 0, true, false);
            }
        }
        crate::logic::TICKS_PER_SECOND - 2
    }

    /// The attack mission: close in on the target, or with none left, find
    /// something else to do.
    ///
    /// port: FOOT.CPP FootClass::Mission_Attack
    pub(crate) fn foot_mission_attack(&mut self, object: ObjectRef) -> i32 {
        if self.target_legal(self.tar_com_of(object)) {
            self.approach_target(object);
        } else {
            self.enter_idle_mode(object);
        }
        crate::logic::TICKS_PER_SECOND + 2
    }

    /// The hunt mission: find the most tempting enemy anywhere and go after
    /// it; with none, idle. An engineer goes to capture what he finds.
    ///
    /// port: FOOT.CPP FootClass::Mission_Hunt
    pub(crate) fn foot_mission_hunt(&mut self, object: ObjectRef) -> i32 {
        if !self.target_something_nearby(object, crate::combat::THREAT_NORMAL) {
            if let ObjectRef::Infantry(id) = object {
                self.infantry_random_animate(id);
            }
        } else {
            if matches!(object, ObjectRef::Infantry(i) if self.infantry[i].class().name == "E6") {
                self.assign_destination(object, self.tar_com_of(object));
                self.assign_mission(object, Mission::Capture);
            } else {
                self.approach_target(object);
            }
        }
        crate::logic::TICKS_PER_SECOND + 5
    }

    /// Heads for the target when it is out of range. A soldier walks at it;
    /// a vehicle looks for a cell within range, round the side facing it. A
    /// computer's crusher (other than the flame tank) runs down a soldier
    /// close by instead.
    ///
    /// port: DRIVE.CPP DriveClass::Approach_Target, FOOT.CPP
    /// FootClass::Approach_Target
    pub(crate) fn approach_target(&mut self, object: ObjectRef) {
        if let ObjectRef::Unit(id) = object {
            let unit = &self.units[id];
            let class = unit.class();
            let tar_com = unit.tar_com;
            if !self.is_human(unit.house)
                && self.target_legal(tar_com)
                && !self.target_legal(unit.nav_com)
                && class.primary != WEAPON_FLAME_TONGUE
                && class.is_crusher
                && self.distance_to(object, tar_com.expect("legal targets exist")) < 0x0180
                && let Some(Target::Object(target)) = tar_com
                && self.is_crushable(target)
            {
                self.assign_destination(object, tar_com);
                return;
            }
        }
        let tar_com = self.tar_com_of(object);
        if !self.target_legal(tar_com) {
            return;
        }
        let target = tar_com.expect("legal targets exist");
        if self.target_legal(self.nav_com_of(object))
            || (self.in_range_target(object, tar_com, 0, true)
                && self.is_close_enough(object, tar_com)
                && self.foot(object).is_locked)
        {
            return;
        }
        let mut found = None;
        if !matches!(object, ObjectRef::Infantry(_)) {
            let mut maxrange = self
                .weapon_range(object, 0)
                .max(self.weapon_range(object, 1));
            maxrange = self.closing_range(object, tar_com, maxrange);
            if let Target::Object(ObjectRef::Building(b)) = target {
                let class = self.buildings[b].class();
                maxrange += (i32::from(class.width) + i32::from(class.height)) * (0x100 / 4);
            }
            maxrange = (maxrange - 0x00B7).max(0);
            let tcoord = self.target_coord(target);
            let dir = direction(tcoord, self.center_coord_of(object));
            const ANGLES: [i32; 13] = [0, 8, -8, 16, -16, 24, -24, 32, -32, 48, -48, 64, -64];
            let mut range = maxrange;
            'search: while range > 0x0080 {
                for angle in ANGLES {
                    let trycoord = coord_move(
                        tcoord,
                        (i32::from(dir) + angle) as crate::dir::Dir,
                        range as u16,
                    );
                    if distance(trycoord, tcoord) < range {
                        let trycell = coord_cell(trycoord);
                        if self.can_enter_cell(object, i32::from(trycell)) <= MoveType::Cloak
                            && self.bounds.contains(i32::from(trycell))
                        {
                            found = Some(trycell);
                            break 'search;
                        }
                    }
                }
                range -= 0x0100;
            }
        }
        match found {
            Some(cell) => self.assign_destination(object, Some(Target::Cell(cell))),
            None => self.assign_destination(object, Some(target)),
        }
    }

    /// Stops in its tracks: nowhere to go, nothing to attack, and nothing
    /// refers to it any more.
    ///
    /// port: FOOT.CPP FootClass::Stun
    pub(crate) fn foot_stun(&mut self, object: ObjectRef) {
        self.assign_destination(object, None);
        self.foot_mut(object).path[0] = END;
        self.stop_driver(object);
        self.techno_stun(object);
    }

    /// Puts the mission (and its target and destination) aside to deal with
    /// something, to go back to later.
    ///
    /// port: FOOT.CPP FootClass::Override_Mission, TECHNO.CPP
    /// TechnoClass::Override_Mission, MISSION.CPP MissionClass::Override_Mission
    pub(crate) fn override_mission(
        &mut self,
        object: ObjectRef,
        mission: Mission,
        tarcom: Option<Target>,
        navcom: Option<Target>,
    ) {
        let nav_com = self.nav_com_of(object);
        let tar_com = self.tar_com_of(object);
        let foot = self.foot_mut(object);
        foot.suspended_nav_com = nav_com;
        foot.suspended_tar_com = tar_com;
        let missions = self.missions_mut(object).expect("movers have missions");
        missions.suspended = missions.queued.or(missions.current);
        self.assign_mission(object, mission);
        self.assign_target(object, tarcom);
        self.assign_destination(object, navcom);
    }

    /// Something destroyable is in the way: an enemy there is attacked, or
    /// failing that a wall, putting the move aside until it's dealt with.
    ///
    /// port: DRIVE.CPP DriveClass::Start_Of_Move, INFANTRY.CPP
    /// InfantryClass::AI (MOVE_DESTROYABLE)
    pub(crate) fn attack_in_the_way(&mut self, object: ObjectRef, cell: CellNumber) {
        if let Some(o) = self.cell_object(cell) {
            let house = self.owner_of(object).expect("movers have owners");
            if !self.is_ally(house, self.owner_of(o)) {
                self.override_mission(object, Mission::Attack, Some(Target::Object(o)), None);
            }
        } else if OverlayType::get(self.cells[usize::from(cell)].overlay).is_some_and(|o| o.is_wall)
        {
            self.override_mission(object, Mission::Attack, Some(Target::Cell(cell)), None);
        }
    }

    /// The object in a cell to attack when it is in the way: an aircraft,
    /// else a soldier, vehicle or building, else a tree.
    ///
    /// port: CELL.CPP CellClass::Cell_Object (with no click position)
    pub(crate) fn cell_object(&self, cell: CellNumber) -> Option<ObjectRef> {
        self.occupiers(cell)
            .find(|o| matches!(o, ObjectRef::Aircraft(_)))
            .or_else(|| self.cell_techno(cell))
            .or_else(|| {
                self.occupiers(cell)
                    .find(|o| matches!(o, ObjectRef::Terrain(_)))
            })
    }

    /// Stops walking: frees the spot it was heading for, keeps the one it is
    /// in, and stands. Returns whether it was walking.
    ///
    /// port: INFANTRY.CPP InfantryClass::Stop_Driver, FOOT.CPP
    /// FootClass::Stop_Driver
    pub(crate) fn infantry_stop_driver(&mut self, id: usize) -> bool {
        let head_to = self.infantry[id].foot.head_to;
        if head_to != 0 {
            self.clear_occupy_bit(head_to);
        }
        let coord = self.infantry[id].coord;
        self.set_occupy_bit(id, coord);
        if self.infantry[id].doing != Some(DO_STAND_READY) {
            self.infantry[id].stop_driver_frame = self.frame as i32;
        }
        let todo = if self.infantry[id].is_prone {
            DO_PRONE
        } else {
            DO_STAND_READY
        };
        self.infantry_do_action(id, todo, false);
        self.foot_stop_driver(ObjectRef::Infantry(id))
    }

    /// The common end of stopping: nowhere to head, throttle off.
    ///
    /// port: FOOT.CPP FootClass::Stop_Driver
    pub(crate) fn foot_stop_driver(&mut self, object: ObjectRef) -> bool {
        let foot = self.foot_mut(object);
        if foot.head_to != 0 {
            foot.head_to = 0;
            foot.speed = 0;
            foot.is_driving = false;
            true
        } else {
            false
        }
    }

    /// Starts walking towards the cell `headto` is in: picks a free spot there,
    /// the corner nearest the soldier if it can, and claims it.
    ///
    /// port: INFANTRY.CPP InfantryClass::Start_Driver, FOOT.CPP
    /// FootClass::Start_Driver
    fn infantry_start_driver(&mut self, id: usize, headto: Coordinate) -> bool {
        let old = headto;
        let center = self.infantry[id].coord;
        // Back from the cell's centre towards the soldier.
        let back = direction(center, headto).wrapping_add(crate::dir::DIR_S);
        let mut headto = self.closest_free_spot(coord_move(headto, back, 0x007C), false);
        if headto == 0
            && self.infantry_can_enter_cell(id, i32::from(coord_cell(old))) == MoveType::Ok
        {
            // Direction(headto) with headto 0: towards the map's corner.
            let back = direction(center, 0).wrapping_add(crate::dir::DIR_S);
            headto = self.closest_free_spot(coord_move(old, back, 0x0080), true);
        }
        if headto == 0 {
            return false;
        }
        // FootClass::Start_Driver: stop first, then head off. (A crate in the
        // cell would be picked up here; crates aren't ported.)
        self.infantry_stop_driver(id);
        let soldier = &mut self.infantry[id];
        soldier.foot.head_to = headto;
        soldier.foot.is_driving = true;
        let coord = soldier.coord;
        self.clear_occupy_bit(coord);
        self.set_occupy_bit(id, headto);
        true
    }

    /// Plans the next moves to the destination, trying to route round
    /// friends and enemies before through them. Returns whether there is a
    /// first move.
    ///
    /// port: FOOT.CPP FootClass::Basic_Path (DriveClass::Fixup_Path does
    /// nothing without three-point turns, an option that is off)
    pub(crate) fn basic_path(&mut self, object: ObjectRef) -> bool {
        self.foot_mut(object).path[0] = END;
        let Some(nav) = self.nav_com_of(object) else {
            return false;
        };
        let mut cell = i32::from(coord_cell(self.target_coord(nav)));
        let here = i32::from(coord_cell(self.coord_of(object)));
        // A destination it can't stand on: the nearest cell next to it, if
        // far enough away.
        if self.can_enter_cell(object, cell) == MoveType::No && self.nav_distance(object) > 0x0300 {
            const FACE_ADJUST: [FacingType; 8] = [0, 1, -1, 2, -2, 3, -3, 4];
            let f2 = path::cell_facing(cell, here);
            for adjust in FACE_ADJUST {
                let cell2 = path::adjacent(cell, (f2 + adjust) & 7);
                if self.can_enter_cell(object, cell2) <= MoveType::Cloak {
                    cell = cell2;
                    break;
                }
            }
        }

        self.foot_mark(object, false);
        self.foot_mut(object).path[0] = END;
        let house = self.owner_of(object).expect("movers have owners");
        let mission = self.missions(object).and_then(|m| m.current);
        let maxtype = if !self.is_human(house)
            || (mission == Some(Mission::Move) && self.nav_distance(object) < 0x0280)
        {
            MoveType::Destroyable
        } else {
            MoveType::Temp
        };
        let mut mover = FootMover {
            world: self,
            object,
            dest: cell,
        };
        // Each search's result; Basic_Path copies the best one's moves, but
        // as many as the last search's length (the original reads the length
        // from Find_Path's shared result).
        let first = path::find_path(&mut mover, here, cell, WORKPATH_SIZE, maxtype);
        let mut last_length = first.length;
        let mut best = None;
        if first.cost != 0 {
            let mut best_path = first;
            let path = path::find_path(&mut mover, here, cell, WORKPATH_SIZE, MoveType::Cloak);
            last_length = path.length;
            if path.cost != 0 && path.cost < (best_path.cost + best_path.cost / 2).max(3) {
                best_path = path;
            } else {
                let mut movement = MoveType::MovingBlock;
                while movement < maxtype {
                    let path = path::find_path(&mut mover, here, cell, WORKPATH_SIZE, movement);
                    last_length = path.length;
                    if path.cost != 0 && path.cost < (best_path.cost + best_path.cost / 2).max(3) {
                        best_path = path;
                    }
                    movement = movement.next();
                }
            }
            best = Some(best_path);
        }
        if let Some(best) = best {
            let count = (last_length.max(0) as usize).min(CONQUER_PATH_MAX);
            self.foot_mut(object).path[..count].copy_from_slice(&best.command[..count]);
        }
        self.foot_mark(object, true);

        let frame = self.frame;
        let foot = self.foot_mut(object);
        foot.path_delay = Countdown::new(frame, PATH_DELAY);
        if foot.path[0] != END {
            return true;
        }
        self.stop_driver(object);
        false
    }

    /// Leptons from the object to its destination.
    ///
    /// port: ABSTRACT.CPP AbstractClass::Distance (TARGET)
    pub(crate) fn nav_distance(&self, object: ObjectRef) -> i32 {
        self.nav_com_of(object)
            .map_or(0, |nav| self.distance_to(object, nav))
    }

    /// The walking part of a soldier's turn: plan, start a step, or carry on
    /// with the step under way.
    ///
    /// port: INFANTRY.CPP InfantryClass::AI (the movement at its end)
    pub(crate) fn infantry_movement(&mut self, id: usize) {
        let object = ObjectRef::Infantry(id);
        if !self.infantry[id].foot.is_driving {
            let soldier = &self.infantry[id];
            let mission = soldier.missions.current;
            if mission == Some(Mission::Guard)
                && soldier.missions.queued.is_none()
                && soldier.nav_com.is_some()
            {
                self.infantry_assign_destination(id, None);
            }
            let soldier = &self.infantry[id];
            if soldier.nav_com.is_some()
                && soldier.strength > 0
                && soldier.missions.current != Some(Mission::Guard)
            {
                let here = i32::from(soldier.cell());
                if soldier.foot.path[0] != END
                    && self.infantry_can_enter_cell(id, path::adjacent(here, soldier.foot.path[0]))
                        != MoveType::Ok
                {
                    self.infantry[id].foot.path[0] = END;
                }
                let d = lepton_to_cell(self.nav_distance(object));
                if (d as usize) < CONQUER_PATH_MAX {
                    self.infantry[id].foot.path[d as usize] = END;
                }
                if self.infantry[id].foot.path[0] == END {
                    if !self.infantry[id].foot.path_delay.expired(self.frame) {
                        return;
                    }
                    if !self.basic_path(object) {
                        if self.nav_distance(object) < 0x0280 && !self.infantry[id].is_tethered {
                            self.infantry_assign_destination(id, None);
                        } else if self.infantry[id].foot.try_try_again > 0 {
                            self.infantry[id].foot.try_try_again -= 1;
                        } else {
                            // (The complaint for a new order never plays:
                            // nothing sets IsNewNavCom.)
                            self.infantry[id].foot.is_new_nav_com = false;
                            // One boarding a transport gives up, so others
                            // can board.
                            if self.infantry[id].missions.current == Some(Mission::Enter) {
                                self.infantry[id].missions.current = None;
                                self.assign_mission(object, Mission::Guard);
                                self.commence(object);
                                self.transmit(object, Radio::OverOut, None);
                            }
                        }
                        self.infantry_stop_driver(id);
                        return;
                    }
                    self.infantry[id].foot.try_try_again = PATH_RETRY;
                }

                let soldier = &self.infantry[id];
                let acoord = adjacent_cell_coord(soldier.coord, soldier.foot.path[0]);
                let acell = i32::from(coord_cell(acoord));
                let can = self.infantry_can_enter_cell(id, acell);
                if can != MoveType::Ok {
                    let soldier = &self.infantry[id];
                    if matches!(
                        soldier.missions.current,
                        Some(Mission::Move | Mission::Enter)
                    ) && !soldier.is_tethered
                        && self.is_human(soldier.house)
                        && self.nav_distance(object) < 0x0200
                    {
                        self.infantry_assign_destination(id, None);
                    }
                    if can == MoveType::Destroyable {
                        self.attack_in_the_way(object, acell as CellNumber);
                    }
                    self.infantry[id].foot.path[0] = END;
                    self.infantry_stop_driver(id);
                    self.infantry[id].foot.is_new_nav_com = false;
                } else if self.infantry_start_driver(id, acoord) {
                    let soldier = &mut self.infantry[id];
                    soldier.facing = direction8(soldier.coord, soldier.foot.head_to);
                    soldier.foot.speed = 0xFF;
                    let todo = if soldier.is_prone { DO_CRAWL } else { DO_WALK };
                    self.infantry_do_action(id, todo, false);
                }
            }
        } else {
            self.foot_mark(object, false);
            let soldier = &self.infantry[id];
            if distance(soldier.coord, soldier.foot.head_to) < 0x0010 {
                let soldier = &mut self.infantry[id];
                soldier.foot.path.copy_within(1.., 0);
                soldier.foot.path[CONQUER_PATH_MAX - 1] = END;
                soldier.coord = soldier.foot.head_to;
                self.infantry_stop_driver(id);
                if !self.infantry_per_cell_process(id, true) {
                    return;
                }
                let soldier = &self.infantry[id];
                if let Some(nav) = soldier.nav_com
                    && soldier.cell() == coord_cell(self.target_coord(nav))
                {
                    let soldier = &mut self.infantry[id];
                    soldier.nav_com = None;
                    if soldier.missions.current == Some(Mission::Move) {
                        self.infantry_enter_idle_mode(id);
                    }
                    self.infantry[id].foot.path[0] = END;
                }
            } else {
                // Prone, a soldier crawls at half speed (a civilian runs at
                // double). Every house's ground speed bias is 1 in a campaign.
                let class = soldier.class();
                let mut movespeed = u32::from(soldier.foot.speed);
                if soldier.is_prone {
                    if class.is_fraidy_cat && !class.is_crawling {
                        movespeed *= 2;
                    } else {
                        movespeed /= 2;
                    }
                }
                let max_speed = u32::from(class.max_speed).min(MPH_LIGHT_SPEED);
                let step = fixed_to_cardinal(max_speed, movespeed);
                let step = soldier.foot.kept_pace(step) as u16;
                let soldier = &mut self.infantry[id];
                soldier.coord = coord_move(
                    soldier.coord,
                    direction(soldier.coord, soldier.foot.head_to),
                    step,
                );
            }
            self.foot_mark(object, true);
        }
        self.infantry[id].foot.is_new_nav_com = false;
    }

    /// A soldier has reached the middle of a spot: its mission gets a look in,
    /// and it looks around.
    ///
    /// One held by the transport it got out of tells it it's clear, and
    /// gestures (and those in a full cell scatter).
    ///
    /// Standing on Tiberium hurts (except the chemical warrior).
    ///
    /// An engineer reaching the building it's capturing captures it, and is
    /// gone; one whose building is gone idles (and gets out of any building
    /// it's in). One boarding a transport, reaching the transport's cell,
    /// climbs in.
    ///
    /// Not ported yet: sabotage and crates.
    ///
    /// Whether the soldier is still on the map.
    ///
    /// port: INFANTRY.CPP InfantryClass::Per_Cell_Process, FOOT.CPP
    /// FootClass::Per_Cell_Process, TECHNO.CPP TechnoClass::Per_Cell_Process
    fn infantry_per_cell_process(&mut self, id: usize, center: bool) -> bool {
        let object = ObjectRef::Infantry(id);
        if center && self.infantry[id].missions.current == Some(Mission::Capture) {
            let cell = coord_cell(self.infantry[id].coord);
            let mut nav_com = self.infantry[id].nav_com;
            let mut tech = self.cell_techno(cell);
            // (The Remaster's) a building that can't be taken any more is
            // given up.
            if let Some(ObjectRef::Building(b)) = tech
                && nav_com == Some(Target::Object(ObjectRef::Building(b)))
                && !self.can_capture(b)
            {
                tech = None;
                self.infantry_assign_destination(id, None);
                nav_com = None;
            }
            match tech {
                Some(tech) if nav_com == Some(Target::Object(tech)) => {
                    let house = self.infantry[id].house;
                    self.captured(tech, house);
                    self.delete_infantry(id);
                    return false;
                }
                _ => {
                    if !self.target_legal(nav_com) {
                        self.enter_idle_mode(object);
                        if self.cell_building(cell).is_some() {
                            self.infantry_scatter(id, 0, true, false);
                        }
                    }
                }
            }
        }
        // One boarding a transport, reaching the middle of its cell, climbs
        // in.
        if center
            && self.infantry[id].missions.current == Some(Mission::Enter)
            && let Some(techno) = self.infantry[id].radio
            && coord_cell(self.infantry[id].coord) == coord_cell(self.coord_of(techno))
            && self.infantry[id].nav_com == Some(Target::Object(techno))
        {
            if self.transmit(object, Radio::ImIn, None) == Radio::Attach {
                self.infantry_limbo(id);
                match techno {
                    ObjectRef::Unit(u) => self.unit_attach(u, &[object]),
                    ObjectRef::Aircraft(a) => self.aircraft_attach(a, &[object]),
                    _ => unreachable!("only vehicles and aircraft carry soldiers"),
                }
                return false;
            }
            return true;
        }
        if center && self.infantry[id].is_tethered {
            self.transmit(object, crate::harvest::Radio::Unloaded, None);
            let gesture = if self.infantry[id].house == crate::house::House::Good {
                td_data::DO_GESTURE1
            } else {
                td_data::DO_GESTURE2
            };
            self.infantry_do_action(id, gesture, false);
            // Rambo is gung-ho as he gets out.
            if self.infantry[id].class().name == "RMBO" {
                let coord = self.infantry[id].coord;
                self.sound_effect("RAMBO_ROCK", coord);
            }
            let cell = coord_cell(self.infantry[id].coord);
            if self.cells[usize::from(cell)].spots & 0x1F == 0x1F {
                self.incoming(cell, 0, true, false);
            }
        }
        if center {
            let frame = self.frame;
            self.infantry[id].missions.commence(frame);
        }
        self.look(object, true);
        self.foot_per_cell_process(object);
        if center && self.exists(object) {
            let soldier = &self.infantry[id];
            let cell = usize::from(coord_cell(soldier.coord));
            if self.cells[cell].land == td_data::LandType::Tiberium && soldier.class().name != "E5"
            {
                let mut damage = 2;
                self.take_damage(object, &mut damage, 0, crate::combat::WARHEAD_FIRE, None);
            }
        }
        self.exists(object)
    }

    /// The part of reaching a cell that soldiers and vehicles share: once in
    /// the map it may not leave (except the hovercraft and gunboat), and one
    /// moving into the player's view is revealed.
    ///
    /// One attacking (or hunting, guarding an area, rescuing) stops short
    /// when its target comes in range; against a fast mover it judges by
    /// where the target is heading.
    ///
    /// A house moving into a cell springs the cell's trigger, if it is the
    /// trigger's house.
    ///
    /// A cloaked vehicle shimmers next to an enemy that can detect it.
    ///
    /// Not ported yet: crates.
    ///
    /// port: FOOT.CPP FootClass::Per_Cell_Process, TECHNO.CPP
    /// TechnoClass::Per_Cell_Process
    pub(crate) fn foot_per_cell_process(&mut self, object: ObjectRef) {
        self.foot_mut(object).is_unloading = false;
        self.shimmer_near_scanner(object);
        // FootClass's part first: stop short of a target now in range.
        let gunboat = matches!(object, ObjectRef::Unit(i) if self.units[i].class().name == "BOAT");
        if !gunboat {
            let tar_com = self.tar_com_of(object);
            let mut inrange = self.in_range_target(object, tar_com, 0, true);
            if let Some(Target::Object(o)) = tar_com
                && matches!(
                    o,
                    ObjectRef::Infantry(_) | ObjectRef::Unit(_) | ObjectRef::Aircraft(_)
                )
                && self.exists(o)
            {
                let (speed, head_to) = match o {
                    ObjectRef::Infantry(i) => (
                        self.infantry[i].class().max_speed,
                        self.infantry[i].foot.head_to,
                    ),
                    ObjectRef::Unit(i) => {
                        (self.units[i].class().max_speed, self.units[i].foot.head_to)
                    }
                    // Aircraft don't fly yet, so they head nowhere.
                    ObjectRef::Aircraft(_) => (0, 0),
                    _ => unreachable!("matched above"),
                };
                // MPH_SLOW.
                let rangecoord = if speed > 8 && head_to != 0 {
                    head_to
                } else {
                    self.object_target_coord(o)
                };
                inrange = self.in_range_coord(object, rangecoord, 0);
            }
            let mission = self.missions(object).and_then(|m| m.current);
            if self.target_legal(tar_com)
                && matches!(
                    mission,
                    Some(Mission::Rescue | Mission::GuardArea | Mission::Attack | Mission::Hunt)
                )
                && inrange
                && self.is_close_enough(object, tar_com)
            {
                self.assign_destination(object, None);
                self.foot_mut(object).path[0] = END;
            }
        }
        // A house moving into a cell springs the cell's trigger, if it is the
        // trigger's house (unless cloaked).
        let cell = coord_cell(self.coord_of(object));
        let house = self.owner_of(object).expect("movers have owners");
        let cloaked = matches!(object,
            ObjectRef::Unit(i) if self.units[i].cloak == crate::cloak::Cloak::Cloaked);
        if !cloaked {
            self.spring_cell_trigger(cell, house);
        }
        // Then TechnoClass's.
        if self.bounds.contains(i32::from(cell)) {
            let lockable = match object {
                ObjectRef::Unit(i) => !matches!(self.units[i].class().name, "LST" | "BOAT"),
                _ => true,
            };
            if lockable {
                self.foot_mut(object).is_locked = true;
            }
        }
        if self.discovered_by(object) & self.scenario.player.bit() == 0
            && self.cells[usize::from(cell)].is_visible(house)
        {
            self.revealed(object, house);
        }
    }
}
