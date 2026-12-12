//! Driving: how vehicles move. A vehicle given somewhere to go plans a path
//! (as soldiers do, see [`crate::foot`]), turns on the spot to face its first
//! move, then drives along a track: a list of steps, one per 10 leptons
//! travelled, that carry its centre into the next cell, or round a corner
//! across two cells when the path turns. It reserves the cells it is driving
//! into, looks around as it enters each, and at the destination goes back to
//! its idle mission. The turret swings to face where it is going.
//!
//! A heavy vehicle crushes the enemy soldiers it drives over, and an armed
//! one aims and fires as it goes (`tarcom_ai`).
//!
//! Not ported yet: three-point turns (an option that is off), the hovercraft,
//! harvesters docking, asking friends in the way to move,
//! attacking what blocks the way, stealth tanks, crates, and the render's
//! sub-step interpolation (`SimLeptonX`/`Y`).
//!
//! port: DRIVE.CPP DriveClass, TURRET.CPP TurretClass, TARCOM.CPP
//! TarComClass, UNIT.CPP UnitClass (movement)

use td_data::{
    OverlayType, RAW_TRACKS, SpeedType, TRACK_CONTROL, TRACK_DOUBLE, TRACK_FLIP_X, TRACK_FLIP_Y,
    TRACK_TRANSPOSE, WEAPON_NONE,
};

use crate::combat::FireError;
use crate::coord::{Coordinate, coord_cell, coord_x, coord_y, direction, distance, xy_coord};
use crate::dir::{DIR_E, DIR_S, DIR_W, Dir, dir_facing, facing_dir};
use crate::fixed::fixed_to_cardinal;
use crate::foot::{CONQUER_PATH_MAX, MPH_LIGHT_SPEED, PATH_RETRY, adjacent_cell_coord};
use crate::layer::ObjectRef;
use crate::map::{CellNumber, Facing, MAP_CELL_TOTAL, adjacent_cell};
use crate::mission::Mission;
use crate::path::{END, MoveType};
use crate::shroud::cell_distance;
use crate::target::Target;
use crate::world::World;

/// Leptons a vehicle travels for each step along a track (C++
/// `PIXEL_LEPTON_W`).
const PIXEL_LEPTON_W: i32 = 10;

/// A vehicle's progress along its track (C++ DriveClass and TurretClass
/// members).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Drive {
    /// Which entry of [`TRACK_CONTROL`] it is driving, -1 for none (C++
    /// `TrackNumber`).
    pub track_number: i32,
    /// The next step along the track (C++ `TrackIndex`).
    pub track_index: i32,
    /// Leptons of travel not yet stepped (C++ `SpeedAccum`).
    pub speed_accum: u8,
    /// Driving the start-from-standstill version of the track (C++
    /// `IsOnShortTrack`).
    pub is_on_short_track: bool,
    /// The turret is held facing forward while driving (C++
    /// `IsTurretLockedDown`).
    pub is_turret_locked_down: bool,
    /// The turret is turning (C++ `IsRotating`).
    pub is_rotating: bool,
    /// Look all around (not just at the edge of its sight) on reaching the
    /// next cell, after a track that covered two (C++ `IsPlanningToLook`).
    pub is_planning_to_look: bool,
}

impl Default for Drive {
    fn default() -> Self {
        Self {
            track_number: -1,
            track_index: 0,
            speed_accum: 0,
            is_on_short_track: false,
            is_turret_locked_down: false,
            is_rotating: false,
            is_planning_to_look: false,
        }
    }
}

impl World {
    /// Whether a vehicle may drive into `cell`, and if not, what's in the way.
    ///
    /// Not ported yet: walls a computer's vehicle could shoot through, and
    /// trees a flame tank could burn (both taken as blocking).
    ///
    /// port: UNIT.CPP UnitClass::Can_Enter_Cell
    pub fn unit_can_enter_cell(&self, id: usize, cell: i32) -> MoveType {
        if !(0..MAP_CELL_TOTAL as i32).contains(&cell) {
            return MoveType::No;
        }
        let unit = &self.units[id];
        let class = unit.class();
        if class.name == "BOAT" {
            return MoveType::Ok;
        }
        if unit.foot.is_locked
            && !unit.is_a_loaner
            && self.scenario_init == 0
            && !self.bounds.contains(cell)
        {
            return MoveType::No;
        }
        let c = &self.cells[cell as usize];
        if let Some(overlay) = OverlayType::get(c.overlay) {
            if overlay.is_crate && !self.is_human(unit.house) {
                return MoveType::No;
            }
            if overlay.is_wall {
                return MoveType::No;
            }
        }
        if c.land.speed(class.speed) == 0 {
            return MoveType::No;
        }

        let armed = class.primary != WEAPON_NONE;
        let mut retval = MoveType::Ok;
        let mut crushable = false;
        for object in self.occupiers(cell as CellNumber) {
            if object == ObjectRef::Unit(id) {
                continue;
            }
            // Let in by what's there: what holds it, or the repair bay.
            if unit.radio == Some(object) && (unit.is_tethered || self.is_repair_bay(object)) {
                return MoveType::Ok;
            }
            if self.is_ally(unit.house, self.owner_of(object)) {
                let moving = match object {
                    ObjectRef::Infantry(i) => self.infantry[i].nav_com.is_some(),
                    ObjectRef::Unit(i) => self.units[i].nav_com.is_some(),
                    _ => false,
                };
                if moving {
                    let face = dir_facing(unit.facing.current);
                    let techface = dir_facing(self.primary_facing(object)) ^ 4;
                    if face == techface && distance(unit.coord, self.coord_of(object)) <= 0x01FF {
                        return MoveType::No;
                    }
                    retval = retval.max(MoveType::MovingBlock);
                } else {
                    // (A stuck vehicle won't get out of the way either.)
                    if matches!(object, ObjectRef::Building(_)) || self.is_stuck(object) {
                        return MoveType::No;
                    }
                    retval = retval.max(MoveType::Temp);
                }
            } else if let ObjectRef::Unit(u) = object
                && self.units[u].cloak == crate::cloak::Cloak::Cloaked
            {
                retval = retval.max(MoveType::Cloak);
            } else if !class.is_crusher || !self.is_crushable(object) {
                if !armed {
                    return MoveType::No;
                }
                match object {
                    ObjectRef::Terrain(_) => return MoveType::No,
                    _ => retval = retval.max(MoveType::Destroyable),
                }
            } else {
                crushable = true;
            }
        }

        let composite = c.spots != 0 || c.vehicle || c.has_terrain || c.building;
        if retval == MoveType::Ok && !crushable && composite {
            // A vehicle there or on its way in, or friendly soldiers.
            if c.vehicle || (c.inf_type.is_some() && self.is_ally(unit.house, c.inf_type)) {
                retval = MoveType::MovingBlock;
            } else if !class.is_crusher {
                if armed {
                    retval = MoveType::Destroyable;
                } else {
                    return MoveType::No;
                }
            }
        }
        if retval == MoveType::Ok && crushable && c.vehicle {
            return MoveType::MovingBlock;
        }
        retval
    }

    /// Whether a heavy vehicle can drive over the object: every soldier,
    /// and no vehicle.
    ///
    /// port: TECHNO.CPP TechnoTypeClass::IsCrushable (as IDATA.CPP and
    /// UDATA.CPP set it)
    pub(crate) fn is_crushable(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Infantry(_) => true,
            ObjectRef::Unit(i) => self.units[i].class().is_crushable,
            _ => false,
        }
    }

    /// The direction a soldier or vehicle body faces (C++ `PrimaryFacing`).
    fn primary_facing(&self, object: ObjectRef) -> Dir {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].facing,
            ObjectRef::Unit(i) => self.units[i].facing.current,
            ObjectRef::Aircraft(i) => self.aircraft[i].facing.current,
            _ => 0,
        }
    }

    /// Where a track step puts the vehicle, and which way it faces there: the
    /// step's offset from the cell it is heading for, mirrored as the track
    /// control says.
    ///
    /// port: DRIVE.CPP DriveClass::Smooth_Turn
    fn smooth_turn(&self, id: usize, offset: u32, dir: Dir) -> (Coordinate, Dir) {
        let unit = &self.units[id];
        let flags = TRACK_CONTROL[unit.drive.track_number as usize].flag;
        let mut x = i32::from(coord_x(offset));
        let mut y = i32::from(coord_y(offset));
        let mut workdir = dir;
        if flags & TRACK_TRANSPOSE != 0 {
            std::mem::swap(&mut x, &mut y);
            workdir = DIR_W.wrapping_sub(workdir);
        }
        if flags & TRACK_FLIP_X != 0 {
            x = -x;
            workdir = workdir.wrapping_neg();
        }
        if flags & TRACK_FLIP_Y != 0 {
            y = -y;
            workdir = DIR_S.wrapping_sub(workdir);
        }
        let head_to = unit.foot.head_to;
        let coord = xy_coord(
            (i32::from(coord_x(head_to)) + x) as u16,
            (i32::from(coord_y(head_to)) + y) as u16,
        );
        (coord, workdir)
    }

    /// Reserves (or frees) the cells a vehicle is driving into: the one it is
    /// heading for, and the cell a corner track cuts through on the way.
    ///
    /// port: DRIVE.CPP DriveClass::Mark_Track
    fn mark_track(&mut self, id: usize, headto: Coordinate, down: bool) {
        if headto == 0 {
            return;
        }
        let drive = &self.units[id].drive;
        if !drive.is_on_short_track && drive.track_number != -1 {
            let tracknum = TRACK_CONTROL[drive.track_number as usize].track;
            if tracknum != 0 {
                let raw = &RAW_TRACKS[(tracknum - 1) as usize];
                if raw.cell > -1 && drive.track_index < raw.cell {
                    let step = raw.steps[raw.cell as usize];
                    let (offset, _) = self.smooth_turn(id, step.offset, step.facing);
                    let cell = usize::from(coord_cell(offset));
                    if cell < MAP_CELL_TOTAL {
                        self.cells[cell].vehicle = down;
                    }
                }
            }
        }
        let cell = usize::from(coord_cell(headto));
        if cell < MAP_CELL_TOTAL {
            self.cells[cell].vehicle = down;
        }
    }

    /// Stops driving, freeing the cells it had reserved ahead. Returns whether
    /// it was driving.
    ///
    /// port: UNIT.CPP UnitClass::Stop_Driver, FOOT.CPP FootClass::Stop_Driver
    pub(crate) fn unit_stop_driver(&mut self, id: usize) -> bool {
        let object = ObjectRef::Unit(id);
        let head_to = self.units[id].foot.head_to;
        if head_to != 0 {
            // Lifted off its own cell first, so freeing a reservation there
            // doesn't clear its own mark.
            let down = self.units[id].foot.is_down;
            if down {
                self.foot_mark(object, false);
            }
            self.mark_track(id, head_to, false);
            if down {
                self.foot_mark(object, true);
            }
        }
        self.foot_stop_driver(object)
    }

    /// Starts driving towards `headto`, reserving the cells on the way.
    ///
    /// port: UNIT.CPP UnitClass::Start_Driver, FOOT.CPP FootClass::Start_Driver
    /// (a crate in the cell isn't ported)
    pub(crate) fn unit_start_driver(&mut self, id: usize, headto: Coordinate) -> bool {
        self.unit_stop_driver(id);
        if headto == 0 {
            return false;
        }
        let foot = &mut self.units[id].foot;
        foot.head_to = headto;
        foot.is_driving = true;
        self.mark_track(id, headto, true);
        true
    }

    /// Sets where a vehicle is heading, and sets off at once if it is
    /// standing still.
    ///
    /// One sent to a repair bay docks with it ([`World::call_repair_bay`]).
    ///
    /// Not ported yet: a transport dropping radio contact with its
    /// passengers.
    ///
    /// port: DRIVE.CPP DriveClass::Assign_Destination
    pub(crate) fn drive_assign_destination(&mut self, id: usize, target: Option<Target>) {
        let unit = &mut self.units[id];
        // Not in the original: one that's stuck goes nowhere.
        let target = target.filter(|_| !unit.is_stuck);
        if target == unit.nav_com {
            return;
        }
        // (Docking, it has set off already.)
        let docking = self.call_repair_bay(id, target);
        let unit = &mut self.units[id];
        unit.nav_com = target;
        unit.foot.path[0] = END;
        if !docking && !unit.foot.is_driving {
            self.start_of_move(id);
        }
    }

    /// Between cells: plans a path if it needs one, turns to face its next
    /// move, or picks the track for it and sets off. Returns true while it
    /// is busy turning or blocked (and so isn't driving yet).
    ///
    /// Whatever is in the cell is asked to move out of the way (the player's
    /// too, for this).
    ///
    /// port: DRIVE.CPP (`Special.IsScatter = true; Map[cell].Incoming(0, true)`)
    fn ask_to_move(&mut self, cell: CellNumber) {
        let old = self.special_is_scatter;
        self.special_is_scatter = true;
        self.incoming(cell, 0, true, false);
        self.special_is_scatter = old;
    }

    /// A friend standing still in the cell is asked to move.
    ///
    /// port: DRIVE.CPP DriveClass::Start_Of_Move (the friendly temporary
    /// blockage)
    fn ask_ally_to_move(&mut self, id: usize, cell: CellNumber) {
        if !self.bounds.contains(i32::from(cell))
            || self.unit_can_enter_cell(id, i32::from(cell)) != MoveType::Temp
        {
            return;
        }
        if let Some(blockage) = self.cell_techno(cell)
            && self.is_ally(self.units[id].house, self.owner_of(blockage))
        {
            self.ask_to_move(cell);
        }
    }

    /// port: DRIVE.CPP DriveClass::Start_Of_Move
    fn start_of_move(&mut self, id: usize) -> bool {
        let object = ObjectRef::Unit(id);
        let unit = &self.units[id];
        let mut facing = unit.foot.path[0];
        if unit.nav_com.is_none() && facing == END {
            self.units[id].drive.is_turret_locked_down = false;
            self.unit_stop_driver(id);
            if self.units[id].missions.current == Some(Mission::Move) {
                self.enter_idle_mode(object);
            }
            return false;
        }
        // Following a soldier or vehicle, the path is cut to the distance to
        // it, since it will have moved on.
        if facing != END
            && matches!(
                unit.nav_com,
                Some(Target::Object(ObjectRef::Unit(_) | ObjectRef::Infantry(_)))
            )
        {
            let dist = crate::foot::lepton_to_cell(self.nav_distance(object));
            if (dist as usize) < CONQUER_PATH_MAX {
                let unit = &mut self.units[id];
                unit.foot.path[dist as usize] = END;
                facing = unit.foot.path[0];
            }
        }

        if facing == END {
            if !self.units[id].foot.path_delay.expired(self.frame) {
                return false;
            }
            if !self.basic_path(object) {
                let mission = self.units[id].missions.current;
                if self.nav_distance(object) < 0x0280
                    && matches!(mission, Some(Mission::Move | Mission::GuardArea))
                {
                    self.drive_assign_destination(id, None);
                } else {
                    // A friend in the way, beside it or at the destination
                    // close by, is asked to move.
                    let ourcell = coord_cell(self.center_coord_of(object));
                    let navcell = self.target_cell(self.units[id].nav_com);
                    let cell = if cell_distance(ourcell, navcell) < 2 {
                        Some(navcell)
                    } else {
                        adjacent_cell(
                            ourcell,
                            Facing::ALL[usize::from(dir_facing(self.units[id].facing.current))],
                        )
                    };
                    if let Some(cell) = cell {
                        self.ask_ally_to_move(id, cell);
                    }
                    let foot = &mut self.units[id].foot;
                    if foot.try_try_again > 0 {
                        foot.try_try_again -= 1;
                    } else {
                        // (The complaint for a new order never plays:
                        // nothing sets IsNewNavCom.)
                        self.drive_assign_destination(id, None);
                        self.units[id].foot.is_new_nav_com = false;
                    }
                }
                self.unit_stop_driver(id);
                let unit = &mut self.units[id];
                unit.drive.track_number = -1;
                unit.drive.is_turret_locked_down = false;
                return false;
            }
            // A friend in the way of the first move is asked to move.
            let first = self.units[id].foot.path[0];
            if let Some(cell) = adjacent_cell(
                coord_cell(self.center_coord_of(object)),
                Facing::ALL[first as usize & 7],
            ) {
                self.ask_ally_to_move(id, cell);
            }
            let unit = &mut self.units[id];
            unit.foot.try_try_again = PATH_RETRY;
            facing = unit.foot.path[0];
        }

        let unit = &mut self.units[id];
        let class = unit.class();
        if class.is_lock_turret || !class.is_turret_equipped {
            unit.drive.is_turret_locked_down = true;
        }

        let mut dest = adjacent_cell_coord(unit.coord, facing);
        let dir = facing_dir(facing as u8);
        if unit.facing.difference_to(dir) != 0 {
            self.do_turn(id, dir);
            return true;
        }

        let mut destcell = coord_cell(dest);
        self.foot_mark(object, false);
        let cando = self.unit_can_enter_cell(id, i32::from(destcell));
        self.foot_mark(object, true);
        if cando != MoveType::Ok {
            let unit = &self.units[id];
            if unit.missions.current == Some(Mission::Move)
                && self.is_human(unit.house)
                && self.nav_distance(object) < 0x0200
            {
                self.drive_assign_destination(id, None);
            }
            // A friend in the way is asked to move; a cloaked enemy in the way
            // shimmers.
            if cando == MoveType::Temp {
                self.ask_to_move(destcell);
            }
            if cando == MoveType::Cloak {
                self.cell_shimmer(destcell);
            }
            self.unit_stop_driver(id);
            let unit = &mut self.units[id];
            if cando != MoveType::MovingBlock {
                unit.foot.path[0] = END;
            }
            // An enemy or wall in the way is attacked. (Otherwise a
            // complaint is heard if the order was new.)
            if cando == MoveType::Destroyable {
                self.attack_in_the_way(object, destcell);
            }
            let unit = &mut self.units[id];
            unit.foot.is_new_nav_com = false;
            unit.drive.track_number = -1;
            return true;
        }

        // How fast the ground lets it go, slowed further if badly damaged.
        let unit = &mut self.units[id];
        let class = unit.class();
        let ground = self.cells[usize::from(destcell)].land;
        let mut speed = i32::from(ground.speed(class.speed));
        if speed == 0 {
            speed = 128;
        }
        if i32::from(class.strength >> 1) > i32::from(unit.strength) {
            speed -= speed >> 2;
        }
        if speed != i32::from(unit.foot.speed) {
            unit.foot.speed = speed as u8;
        }
        // (The original then works out a slower approach speed near the
        // destination, but never uses it.)

        self.overrun_square(id, destcell, true);
        let unit = &mut self.units[id];
        let mut nextface = unit.foot.path[1];
        if nextface == END {
            nextface = facing;
        }
        unit.drive.is_on_short_track = false;
        unit.drive.track_number = i32::from(facing) * 8 + i32::from(nextface);
        let control = TRACK_CONTROL[unit.drive.track_number as usize];
        if control.track == 0 {
            unit.foot.path[0] = END;
            unit.drive.track_number = -1;
            return true;
        }
        if control.flag & TRACK_DOUBLE != 0 {
            // A corner: the track covers this move and the next.
            dest = adjacent_cell_coord(dest, nextface);
            destcell = coord_cell(dest);
            let cando = self.unit_can_enter_cell(id, i32::from(destcell));
            if cando != MoveType::Ok {
                // A friend in the way is asked to move; a cloaked enemy in
                // the way shimmers.
                if cando == MoveType::Temp {
                    self.ask_to_move(destcell);
                }
                if cando == MoveType::Cloak {
                    self.cell_shimmer(destcell);
                }
                let unit = &mut self.units[id];
                unit.foot.path[0] = END;
                unit.drive.track_number = -1;
                dest = 0;
                if cando == MoveType::Destroyable {
                    self.attack_in_the_way(object, destcell);
                    let unit = &mut self.units[id];
                    unit.foot.is_new_nav_com = false;
                    unit.drive.track_index = 0;
                    return true;
                }
            } else {
                let unit = &mut self.units[id];
                unit.foot.path.copy_within(2.., 0);
                unit.foot.path[CONQUER_PATH_MAX - 2] = END;
                unit.drive.is_planning_to_look = true;
            }
        } else {
            unit.foot.path.copy_within(1.., 0);
        }
        let unit = &mut self.units[id];
        unit.foot.path[CONQUER_PATH_MAX - 1] = END;

        unit.foot.is_new_nav_com = false;
        unit.drive.track_index = 0;
        if !self.unit_start_driver(id, dest) {
            let unit = &mut self.units[id];
            unit.drive.track_number = -1;
            unit.foot.path[0] = END;
            unit.foot.speed = 0;
        }
        false
    }

    /// Turns to face `dir`, a little each tick.
    ///
    /// port: DRIVE.CPP DriveClass::Do_Turn (without three-point turns)
    pub(crate) fn do_turn(&mut self, id: usize, dir: Dir) {
        let unit = &mut self.units[id];
        if dir != unit.facing.current {
            unit.facing.desired = dir;
            // Dinosaurs turn at once.
            if unit.class().is_piece_of_eight {
                unit.facing.current = dir;
            }
        }
    }

    /// Drives along the track: one step per 10 leptons of travel this tick,
    /// carrying the remainder over. Near the end of a straight track it may
    /// switch onto the turning track for its next move. Returns false if it
    /// isn't on a track.
    ///
    /// port: DRIVE.CPP DriveClass::While_Moving (without the render's
    /// SimLeptonX/Y)
    fn while_moving(&mut self, id: usize) -> bool {
        let object = ObjectRef::Unit(id);
        let unit = &mut self.units[id];
        let class = unit.class();
        if !unit.foot.is_driving
            || unit.drive.track_number == -1
            || (unit.drive.is_rotating && !class.is_turret_equipped)
        {
            unit.drive.speed_accum = 0;
            return false;
        }
        // Every house's ground speed bias is 1 in a campaign; nothing carries
        // a flag (which halves the speed) outside multiplayer.
        let maxspeed = u32::from(class.max_speed).min(MPH_LIGHT_SPEED);
        let speed = fixed_to_cardinal(maxspeed, u32::from(unit.foot.speed));
        let mut actual = i32::from(unit.drive.speed_accum) + unit.foot.kept_pace(speed) as i32;

        if actual > PIXEL_LEPTON_W {
            let mut control = TRACK_CONTROL[unit.drive.track_number as usize];
            let mut tracknum = if unit.drive.is_on_short_track {
                control.start_track
            } else {
                control.track
            };
            let mut raw = &RAW_TRACKS[(tracknum - 1) as usize];
            let nextface = unit.foot.path[0];
            let mut adj =
                nextface != END && i32::from(dir_facing(control.facing)) != i32::from(nextface);

            self.foot_mark(object, false);
            while actual > PIXEL_LEPTON_W {
                actual -= PIXEL_LEPTON_W;
                let index = self.units[id].drive.track_index;
                let step = raw.steps[index as usize];
                if step.offset != 0 || index == 0 {
                    let (coord, dir) = self.smooth_turn(id, step.offset, step.facing);
                    let unit = &mut self.units[id];
                    unit.coord = coord;
                    unit.facing.set(dir);

                    // Entering the next cell part way along a corner.
                    if index != 0 && raw.cell == index {
                        self.unit_per_cell_process(id, false);
                        if self.units.get(id).is_none() {
                            return false;
                        }
                    }

                    // Switching onto the turning track for the next move.
                    let unit = &self.units[id];
                    if unit.class().name != "BOAT"
                        && nextface != END
                        && adj
                        && raw.jump == index
                        && index != 0
                    {
                        let tnum = i32::from(dir_facing(control.facing)) * 8 + i32::from(nextface);
                        let newtrack = TRACK_CONTROL[tnum as usize];
                        if newtrack.track != 0
                            && RAW_TRACKS[(newtrack.track - 1) as usize].entry != 0
                        {
                            let c = adjacent_cell_coord(unit.foot.head_to, nextface);
                            let oldspeed = unit.foot.speed;
                            let may_ask = unit.class().name == "HARV" || !self.is_human(unit.house);
                            let cando = self.unit_can_enter_cell(id, i32::from(coord_cell(c)));
                            // A harvester or a computer's vehicle asks a
                            // friend in the way to move.
                            if cando == MoveType::Temp && may_ask {
                                self.ask_to_move(coord_cell(c));
                            }
                            if cando == MoveType::Cloak {
                                self.cell_shimmer(coord_cell(c));
                            }
                            if cando == MoveType::Ok {
                                let unit = &mut self.units[id];
                                unit.drive.is_on_short_track = false;
                                unit.drive.track_number = tnum;
                                control = newtrack;
                                tracknum = control.track;
                                raw = &RAW_TRACKS[(tracknum - 1) as usize];
                                unit.drive.track_index = raw.entry - 1;
                                adj = false;

                                self.unit_stop_driver(id);
                                self.unit_per_cell_process(id, true);
                                // (The original carries on with a vehicle
                                // deleted here.)
                                debug_assert!(
                                    self.units.get(id).is_some(),
                                    "a vehicle deleted turning into a cell isn't ported"
                                );
                                if self.unit_start_driver(id, c) {
                                    let foot = &mut self.units[id].foot;
                                    foot.speed = oldspeed;
                                    foot.path.copy_within(1.., 0);
                                    foot.path[CONQUER_PATH_MAX - 1] = END;
                                } else {
                                    let unit = &mut self.units[id];
                                    unit.foot.path[0] = END;
                                    unit.drive.track_number = -1;
                                    actual = 0;
                                }
                            }
                        }
                    }
                    self.units[id].drive.track_index += 1;
                } else {
                    // The end of the track: in the middle of the cell.
                    actual = 0;
                    let unit = &mut self.units[id];
                    unit.coord = unit.foot.head_to;
                    self.unit_stop_driver(id);
                    let unit = &mut self.units[id];
                    unit.drive.track_number = -1;
                    unit.drive.track_index = 0;
                    self.unit_per_cell_process(id, true);
                    break;
                }
            }
            if self.units.get(id).is_none() {
                return false;
            }
            self.foot_mark(object, true);
        }
        self.units[id].drive.speed_accum = actual as u8;
        true
    }

    /// A vehicle has reached a cell (its middle, if `center`): it looks
    /// around, its mission gets a look in, and at its destination it stops
    /// heading anywhere.
    ///
    /// Docking and leaving a refinery or repair bay is in
    /// [`crate::harvest`].
    ///
    /// Not ported yet: deploying the MCV, loaned units leaving the map, crushing soldiers,
    /// capture-the-flag, and artillery's defender advantage (which only
    /// delays firing).
    ///
    /// port: UNIT.CPP UnitClass::Per_Cell_Process, DRIVE.CPP
    /// DriveClass::Per_Cell_Process
    fn unit_per_cell_process(&mut self, id: usize, center: bool) {
        let object = ObjectRef::Unit(id);
        if !self.unit_per_cell_dock(id, center) {
            return;
        }
        // An MCV that has turned to unfold, unfolds.
        if center && self.units[id].foot.is_deploying {
            self.try_to_deploy(id);
            if self.units.get(id).is_none() {
                return;
            }
        }
        // A loaned gunboat that has sailed off the map turns back across it;
        // a loaned hovercraft, done, is gone.
        let unit = &self.units[id];
        let cell = unit.cell();
        if center
            && unit.is_a_loaner
            && !self.bounds.contains(i32::from(cell))
            && (unit.is_returning || unit.cargo.is_empty())
        {
            if unit.class().name != "BOAT" {
                self.stun(object);
                self.delete_unit(id);
                return;
            }
            let row = i32::from(cell) >> 6;
            let (edge, dir) = if i32::from(cell) & 63 <= self.bounds.x {
                (row * 64 + self.bounds.x + self.bounds.width, DIR_E)
            } else {
                (row * 64 + self.bounds.x - 1, DIR_W)
            };
            self.assign_mission(object, Mission::Hunt);
            self.assign_destination(object, Some(Target::Cell(edge as CellNumber)));
            let unit = &mut self.units[id];
            unit.foot.speed = 255;
            unit.facing.set(dir);
        }
        self.overrun_square(id, self.units[id].cell(), false);
        let unit = &mut self.units[id];
        let boat = unit.class().name == "BOAT";
        if unit.drive.is_planning_to_look {
            unit.drive.is_planning_to_look = false;
            self.look(object, false);
        } else {
            self.look(object, !boat);
        }
        if center {
            let frame = self.frame;
            self.units[id].missions.commence(frame);
        }

        // DriveClass::Per_Cell_Process: arrived.
        let nav_com = self.units[id].nav_com;
        let arrived =
            self.target_legal(nav_com) && self.target_cell(nav_com) == self.units[id].cell();
        let unit = &mut self.units[id];
        if center && arrived {
            unit.drive.is_turret_locked_down = false;
            unit.nav_com = None;
            unit.foot.path[0] = END;
        }
        self.foot_per_cell_process(object);
    }

    /// Drives out of the way of `threat`: to a free neighbouring cell roughly
    /// away from it (the last free one tried wins), or with no threat to a
    /// clear cell nearby. A vehicle turning, or with somewhere to go, stays;
    /// one busy attacking only goes when forced, or one time in four.
    ///
    /// port: UNIT.CPP UnitClass::Scatter
    pub(crate) fn unit_scatter(
        &mut self,
        id: usize,
        threat: Coordinate,
        forced: bool,
        nokidding: bool,
    ) {
        let object = ObjectRef::Unit(id);
        let unit = &self.units[id];
        if matches!(unit.class().name, "BOAT" | "LST") || unit.facing.is_rotating() {
            return;
        }
        if self.target_legal(unit.nav_com) && !nokidding {
            return;
        }
        let cell = unit.cell();
        if threat == 0 {
            let near = self.nearby_location(cell);
            self.assign_destination(object, Some(Target::Cell(near)));
            return;
        }
        let idle = !self.target_legal(unit.tar_com) && !self.target_legal(unit.nav_com);
        if !(idle || forced || nokidding || self.rand.irandom(1, 4) == 1) {
            return;
        }
        let toface = i32::from(dir_facing(crate::coord::direction8(threat, unit.coord)))
            + (self.rand.irandom(0, 2) - 1);
        for face in 0..8 {
            let newcell = crate::path::adjacent(i32::from(cell), ((toface + face) & 7) as i8);
            if self.bounds.contains(newcell)
                && self.unit_can_enter_cell(id, newcell) == MoveType::Ok
            {
                self.assign_destination(object, Some(Target::Cell(newcell as CellNumber)));
            }
        }
    }

    /// A clear cell near `cell`: the first ring around it with any (up to ten
    /// of them) gives one, picked by the frame number. Cell 0 if none.
    ///
    /// port: MAP.CPP MapClass::Nearby_Location, CELL.CPP
    /// CellClass::Is_Clear_To_Move (nothing ignored)
    pub(crate) fn nearby_location(&self, cell: CellNumber) -> CellNumber {
        let clear = |n: i32| {
            let c = &self.cells[n as usize];
            self.bounds.contains(n)
                && !c.is_occupied()
                && !c.overlay_type().is_some_and(|o| o.is_wall)
        };
        let (xx, yy) = (i32::from(cell) & 63, i32::from(cell) >> 6);
        let b = self.bounds;
        let (left, right, top, bottom) = (b.x, b.x + b.width - 1, b.y, b.y + b.height - 1);
        let mut topten: Vec<i32> = Vec::with_capacity(10);
        'radius: for radius in 0..64 {
            for x in xx - radius..=xx + radius {
                if x >= left && x <= right {
                    for y in [yy - radius, yy + radius] {
                        let inside = if y == yy - radius {
                            y >= top
                        } else {
                            y <= bottom
                        };
                        if inside && clear(y * 64 + x) {
                            topten.push(y * 64 + x);
                        }
                        if topten.len() == 10 {
                            break 'radius;
                        }
                    }
                }
            }
            for y in yy - radius..=yy + radius {
                if y >= top && y <= bottom {
                    for x in [xx - radius, xx + radius] {
                        let inside = if x == xx - radius {
                            x >= left
                        } else {
                            x <= right
                        };
                        if inside && clear(y * 64 + x) {
                            topten.push(y * 64 + x);
                        }
                        if topten.len() == 10 {
                            break 'radius;
                        }
                    }
                }
            }
            if !topten.is_empty() {
                break;
            }
        }
        if topten.is_empty() {
            return 0;
        }
        topten[self.frame as usize % topten.len()] as CellNumber
    }

    /// A heavy vehicle about to drive into a cell warns the soldiers there
    /// (`threaten`), so the computer's scatter (from the ninth mission on, on
    /// normal difficulty); one that has arrived crushes the enemy soldiers
    /// within half a cell of it.
    ///
    /// port: DRIVE.CPP DriveClass::Overrun_Square
    fn overrun_square(&mut self, id: usize, cell: CellNumber, threaten: bool) {
        let unit = &self.units[id];
        if !unit.class().is_crusher {
            return;
        }
        if threaten {
            if self.cells[usize::from(cell)].spots != 0 && self.scenario.number > 8 {
                self.incoming(cell, 0, true, false);
            }
            return;
        }
        let house = unit.house;
        let center = unit.coord;
        let crushed: Vec<ObjectRef> = self
            .occupiers(cell)
            .filter(|&o| {
                self.is_crushable(o)
                    && !self.is_ally(house, self.owner_of(o))
                    && distance(center, self.center_coord_of(o)) < 0x80
            })
            .collect();
        for &object in &crushed {
            let ObjectRef::Infantry(i) = object else {
                unreachable!("only soldiers can be crushed");
            };
            // (The squish mark is only left with the "gross" option, which
            // is off.)
            let coord = self.units[id].coord;
            self.sound_effect("SQUISH2", coord);
            self.record_the_kill(object, Some(ObjectRef::Unit(id)));
            self.delete_infantry(i);
        }
        // Crushing someone gives a stealth tank away.
        if !crushed.is_empty() {
            self.do_uncloak(ObjectRef::Unit(id));
        }
    }

    /// The vehicle's own part of its turn, after its mission: carry on along
    /// its track, turn on the spot, or set off.
    ///
    /// port: DRIVE.CPP DriveClass::AI (after FootClass::AI)
    pub(crate) fn drive_ai(&mut self, id: usize) {
        if self.units[id].drive.track_number != -1 {
            self.while_moving(id);
            let Some(unit) = self.units.get(id) else {
                return;
            };
            if unit.drive.track_number == -1 && (unit.nav_com.is_some() || unit.foot.path[0] != END)
            {
                self.start_of_move(id);
                self.while_moving(id);
            }
            return;
        }
        let unit = &mut self.units[id];
        let class = unit.class();
        // Wheeled vehicles would make three-point turns if that option were on.
        let turns_on_the_spot = matches!(
            class.speed,
            SpeedType::Float | SpeedType::Hover | SpeedType::Track | SpeedType::Wheel
        );
        if turns_on_the_spot && unit.facing.is_rotating() {
            unit.facing.rotation_adjust(i32::from(class.rot));
            if !unit.drive.is_rotating {
                self.unit_per_cell_process(id, true);
            }
        } else if unit.missions.current != Some(Mission::Guard) || unit.nav_com.is_some() {
            if unit.nav_com.is_some() || unit.foot.path[0] != END {
                self.start_of_move(id);
                self.while_moving(id);
            } else {
                self.unit_stop_driver(id);
            }
        }
    }

    /// The turret's part of a vehicle's turn: a radar dish spins; a turret
    /// turns towards where it is going (or forward, when locked down or with
    /// nowhere to go).
    ///
    /// port: TURRET.CPP TurretClass::AI (after DriveClass::AI)
    pub(crate) fn turret_ai(&mut self, id: usize) {
        let coord = self.units[id].coord;
        let nav = self.units[id].nav_com.map(|t| self.target_coord(t));
        let scan = if nav.is_none() && self.units[id].tar_com.is_none() {
            self.scan(ObjectRef::Unit(id))
        } else {
            None
        };
        let unit = &mut self.units[id];
        let class = unit.class();
        if class.is_radar_equipped {
            unit.turret_facing
                .set(unit.turret_facing.current.wrapping_add(8));
            return;
        }
        unit.drive.is_rotating = false;
        if !class.is_turret_equipped {
            return;
        }
        if unit.drive.is_turret_locked_down {
            unit.turret_facing.desired = unit.facing.current;
        }
        if unit.turret_facing.is_rotating() {
            unit.turret_facing.rotation_adjust(i32::from(class.rot) + 1);
            // (A thermal sight's sweep holds nothing else up.)
            unit.drive.is_rotating = scan.is_none() && unit.turret_facing.is_rotating();
        } else if !unit.drive.is_turret_locked_down && unit.tar_com.is_none() {
            unit.turret_facing.desired = match nav {
                // Not in the original: a thermal sight keeps looking.
                None => scan.unwrap_or(unit.facing.current),
                Some(to) => direction(coord, to),
            };
        }
    }

    /// An armed vehicle fires at its target when it can, else turns its
    /// turret (or a turretless tracked vehicle, standing still, its body)
    /// towards it.
    ///
    /// A cloaked one uncloaks first.
    ///
    /// port: TARCOM.CPP TarComClass::AI (after TurretClass::AI)
    pub(crate) fn tarcom_ai(&mut self, id: usize) {
        let object = ObjectRef::Unit(id);
        let class = self.units[id].class();
        // Not in the original.
        if class.has_coax() && self.coax_ai(id) {
            return;
        }
        self.burst_ai(id);
        if class.primary != WEAPON_NONE {
            let tar_com = self.units[id].tar_com;
            let mut which = 0;
            let mut ok = self.can_fire(object, tar_com, 0);
            if ok != FireError::Ok && self.can_fire(object, tar_com, 1) == FireError::Ok {
                ok = FireError::Ok;
                which = 1;
            }
            match ok {
                FireError::Ok => {
                    if !class.is_fire_anim {
                        self.units[id].is_firing = false;
                    }
                    // (Turret::Fire_At checks Can_Fire again, and the
                    // rocket launcher's reload starts.)
                    if self.can_fire(object, tar_com, which) == FireError::Ok {
                        self.fire_at(object, tar_com, which);
                        debug_assert!(
                            class.name != "MLRS",
                            "the rocket launcher's reload isn't ported"
                        );
                    }
                }
                FireError::Facing => {
                    let dir = self.direction_to(object, tar_com.expect("it can't face nothing"));
                    let nav_legal = self.target_legal(self.units[id].nav_com);
                    let unit = &mut self.units[id];
                    if class.is_lock_turret {
                        if !nav_legal && !unit.foot.is_driving {
                            unit.facing.desired = dir;
                            unit.turret_facing.desired = unit.facing.desired;
                        }
                    } else if class.name == "FTNK" {
                        unit.turret_facing.desired = facing_dir(dir_facing(dir));
                    } else {
                        unit.turret_facing.desired = dir;
                    }
                }
                FireError::Cloaked => {
                    self.units[id].is_firing = false;
                    self.do_uncloak(object);
                }
                _ => {}
            }
        }
        let tar_com = self.units[id].tar_com;
        if self.target_legal(tar_com) && !self.units[id].drive.is_rotating {
            let dir = self.direction_to(object, tar_com.expect("legal targets exist"));
            let nav_legal = self.target_legal(self.units[id].nav_com);
            let unit = &mut self.units[id];
            if class.is_turret_equipped {
                unit.turret_facing.desired = dir;
            } else if (class.speed == SpeedType::Track || class.name == "BIKE")
                && !nav_legal
                && !unit.foot.is_driving
                && unit.facing.difference_to(dir) != 0
            {
                unit.facing.desired = if class.name == "FTNK" {
                    facing_dir(dir_facing(dir))
                } else {
                    dir
                };
            }
        }
    }

    /// The move mission for a vehicle: a harvester stops harvesting, and a
    /// transport closes its door. The gunboat hunts instead.
    ///
    /// port: UNIT.CPP UnitClass::Mission_Move
    pub(crate) fn unit_mission_move(&mut self, id: usize) -> i32 {
        self.units[id].is_harvesting = false;
        if !self.units[id].door.is_closed() {
            self.apc_close_door(id);
        }
        if self.units[id].class().name == "BOAT" {
            self.assign_mission(ObjectRef::Unit(id), Mission::Hunt);
            return crate::logic::TICKS_PER_SECOND;
        }
        self.foot_mission_move(ObjectRef::Unit(id))
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use td_data::LandType;

    use super::*;
    use crate::coord::cell_coord;

    fn world_with(units: &[u8]) -> World {
        let mut ini = b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n".to_vec();
        ini.extend_from_slice(units);
        let ini = Profile::new(&ini);
        let mut world = World::for_scenario("DRIVE", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn straight_tracks_end_in_the_next_cell() {
        // Track 1 north: 24 steps, the last at the cell's centre.
        let raw = &RAW_TRACKS[0];
        assert_eq!(raw.steps.len(), 24);
        assert_eq!(raw.steps[0].offset, 0x00F5_0000);
        assert_eq!(raw.steps[23].offset, 0);
    }

    #[test]
    fn a_tank_turns_then_drives_one_cell_north() {
        let mut world = world_with(b"0=GoodGuy,MTNK,256,1300,64,Guard,None\r\n");
        world.drive_assign_destination(0, Some(Target::Cell(1236)));
        // Facing east, it turns north first.
        let unit = &world.units[0];
        assert_eq!(unit.facing.desired, 0);
        assert_eq!(unit.foot.path[0], 0);
        assert!(!unit.foot.is_driving);
        // 13 ticks to turn a quarter at 5 a tick, then about 32 to cover a
        // cell at 18 leptons a tick slowed to 0x70/256 on clear ground.
        for _ in 0..50 {
            world.drive_ai(0);
            world.turret_ai(0);
        }
        let unit = &world.units[0];
        assert_eq!(unit.coord, cell_coord(1236));
        assert_eq!(unit.facing.current, 0);
        assert_eq!(unit.nav_com, None);
        assert!(!unit.foot.is_driving);
        assert!(world.cells[1236].vehicle);
        assert!(!world.cells[1300].vehicle);
    }

    #[test]
    fn ground_speeds() {
        assert_eq!(LandType::Clear.speed(SpeedType::Track), 0x70);
        assert_eq!(LandType::Road.speed(SpeedType::Wheel), 0xA0);
        assert_eq!(LandType::Water.speed(SpeedType::Track), 0);
    }

    /// A friend's vehicle rolling into its last cell still counts as on the
    /// move for a soldier looking for a way past.
    #[test]
    fn a_soldier_waits_for_a_vehicle_still_rolling() {
        let mut world = world_with(b"0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n");
        let ini = Profile::new(b"[INFANTRY]\r\n0=GoodGuy,E1,256,1302,0,Guard,0,None\r\n");
        crate::infantry::read_ini(&ini, &mut world);
        assert_eq!(world.infantry_can_enter_cell(0, 1300), MoveType::Temp);
        world.units[0].foot.is_driving = true;
        assert_eq!(
            world.infantry_can_enter_cell(0, 1300),
            MoveType::MovingBlock
        );
    }
}
