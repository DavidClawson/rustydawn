//! Moving on foot: a soldier given somewhere to go finds a path there and walks
//! it one cell at a time, from spot to spot.
//!
//! Each step heads for a free spot in the next cell (preferring the corner
//! nearest where it came from) and claims it at once, so other soldiers route
//! round. On arrival the soldier looks around, and either takes the next step
//! or, at the destination, goes back to its idle mission.
//!
//! Not ported yet: vehicles (which drive along tracks), lying down and
//! crawling, entering transports and buildings, capturing, sabotage, attacking
//! what blocks the way, crates, cell triggers, Tiberium hurting soldiers, and
//! the radio contact a tethered soldier keeps.
//!
//! port: FOOT.CPP FootClass, INFANTRY.CPP InfantryClass (movement)

use td_data::{DO_STAND_READY, DO_WALK, LandType, OverlayType, WEAPON_NONE};

use crate::coord::{
    Coordinate, coord_add, coord_cell, coord_move, direction, direction8, distance, spot_index,
};
use crate::fixed::fixed_to_cardinal;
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
/// Full throttle (C++ `MPH_LIGHT_SPEED`).
const MPH_LIGHT_SPEED: u32 = 255;

/// Leptons to whole cells, rounded (C++ `Lepton_To_Cell`).
fn lepton_to_cell(lepton: i32) -> i32 {
    ((lepton + 0x80) as u32 >> 8) as i32
}

/// The centre of the next cell in `facing` from the cell `coord` is in.
///
/// port: FUNCTION.H Adjacent_Cell (COORDINATE), Coord_Snap
fn adjacent_cell_coord(coord: Coordinate, facing: FacingType) -> Coordinate {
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

/// What a soldier's path search asks of the map.
struct SoldierMover<'a> {
    world: &'a World,
    id: usize,
}

impl PathMover for SoldierMover<'_> {
    /// port: FINDPATH.CPP FootClass::Passable_Cell (threat ignored: it is
    /// always -1 for now)
    fn passable(
        &mut self,
        cell: i32,
        _face: FacingType,
        _threat: i32,
        mut threshold: MoveType,
    ) -> i32 {
        let movement = self.world.infantry_can_enter_cell(self.id, cell);
        let here = i32::from(self.world.infantry[self.id].cell());
        if movement < MoveType::MovingBlock && cell_distance_i32(here, cell) > 1 {
            threshold = MoveType::MovingBlock;
        }
        if movement > threshold {
            return 0;
        }
        match movement {
            MoveType::Ok | MoveType::Cloak => 1,
            MoveType::MovingBlock => 3,
            MoveType::Destroyable => 8,
            MoveType::Temp => 10,
            MoveType::No => 0,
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
    /// Whether a soldier may walk into `cell`, and if not, what's in the way.
    ///
    /// Not ported yet: entering, capturing and sabotage (which let a soldier
    /// into the building or transport it is after), cloaked enemies, and a
    /// flame thrower burning through trees.
    ///
    /// port: INFANTRY.CPP InfantryClass::Can_Enter_Cell
    pub fn infantry_can_enter_cell(&self, id: usize, cell: i32) -> MoveType {
        if !(0..MAP_CELL_TOTAL as i32).contains(&cell) {
            return MoveType::No;
        }
        let soldier = &self.infantry[id];
        // Once inside the map, a soldier can't leave it (scenario start is over
        // by the time anything moves).
        if soldier.is_locked && !self.bounds.contains(cell) {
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
        for object in self.occupiers(cell as CellNumber) {
            if object == ObjectRef::Infantry(id) {
                continue;
            }
            if self.is_ally(soldier.house, self.owner_of(object)) {
                match object {
                    ObjectRef::Unit(u) => {
                        // Units don't drive yet; one with somewhere to go
                        // would be about to.
                        let moving = self.units[u].nav_com.is_some();
                        retval = retval.max(if moving {
                            MoveType::MovingBlock
                        } else {
                            MoveType::Temp
                        });
                    }
                    ObjectRef::Terrain(_) | ObjectRef::Aircraft(_) | ObjectRef::Building(_) => {
                        return MoveType::No;
                    }
                    ObjectRef::Infantry(_) | ObjectRef::Anim(_) => {}
                }
            } else {
                // Nothing cloaks yet.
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

    /// Lifts a soldier off the map (out of its cell's list) or puts it back.
    /// Does nothing if it is already up, or already down.
    ///
    /// port: FOOT.CPP FootClass::Mark (MARK_UP, MARK_DOWN), OBJECT.CPP
    /// ObjectClass::Mark
    fn infantry_mark(&mut self, id: usize, down: bool) {
        if self.infantry[id].is_down == down {
            return;
        }
        self.infantry[id].is_down = down;
        let object = ObjectRef::Infantry(id);
        if down {
            self.place_down(object);
        } else {
            self.pick_up(object);
        }
    }

    /// Sets where a soldier is heading.
    ///
    /// Not ported yet: getting up to go, and making contact with a building or
    /// transport to enter.
    ///
    /// port: INFANTRY.CPP InfantryClass::Assign_Destination, FOOT.CPP
    /// FootClass::Assign_Destination
    pub(crate) fn infantry_assign_destination(&mut self, id: usize, target: Option<Target>) {
        if target.is_some() {
            self.infantry_stop_driver(id);
        }
        let soldier = &mut self.infantry[id];
        soldier.path[0] = END;
        soldier.nav_com = target;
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
    /// A computer's soldier also looks for something to attack on the way.
    ///
    /// port: FOOT.CPP FootClass::Mission_Move
    pub(crate) fn foot_mission_move(&mut self, object: ObjectRef) -> i32 {
        let ObjectRef::Infantry(id) = object else {
            return 450;
        };
        let soldier = &self.infantry[id];
        if soldier.nav_com.is_none() && !soldier.is_driving && soldier.missions.queued.is_none() {
            self.infantry_enter_idle_mode(id);
        }
        let soldier = &self.infantry[id];
        if soldier.tar_com.is_none() && !self.is_human(soldier.house) {
            self.target_something_nearby(object);
        }
        crate::logic::TICKS_PER_SECOND + 3
    }

    /// Stops walking: frees the spot it was heading for, keeps the one it is
    /// in, and stands. Returns whether it was walking.
    ///
    /// port: INFANTRY.CPP InfantryClass::Stop_Driver, FOOT.CPP
    /// FootClass::Stop_Driver
    pub(crate) fn infantry_stop_driver(&mut self, id: usize) -> bool {
        let head_to = self.infantry[id].head_to;
        if head_to != 0 {
            self.clear_occupy_bit(head_to);
        }
        let coord = self.infantry[id].coord;
        self.set_occupy_bit(id, coord);
        if self.infantry[id].doing != Some(DO_STAND_READY) {
            self.infantry[id].stop_driver_frame = self.frame as i32;
        }
        self.infantry_do_action(id, DO_STAND_READY, false);
        let soldier = &mut self.infantry[id];
        if soldier.head_to != 0 {
            soldier.head_to = 0;
            soldier.speed = 0;
            soldier.is_driving = false;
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
        soldier.head_to = headto;
        soldier.is_driving = true;
        let coord = soldier.coord;
        self.clear_occupy_bit(coord);
        self.set_occupy_bit(id, headto);
        true
    }

    /// Plans the next moves to the destination, trying to route round
    /// friends and enemies before through them. Returns whether there is a
    /// first move.
    ///
    /// port: FOOT.CPP FootClass::Basic_Path
    fn infantry_basic_path(&mut self, id: usize) -> bool {
        self.infantry[id].path[0] = END;
        let Some(nav) = self.infantry[id].nav_com else {
            return false;
        };
        let mut cell = i32::from(coord_cell(self.target_coord(nav)));
        let here = i32::from(self.infantry[id].cell());
        // A destination it can't stand on: the nearest cell next to it, if
        // far enough away.
        if self.infantry_can_enter_cell(id, cell) == MoveType::No && self.nav_distance(id) > 0x0300
        {
            const FACE_ADJUST: [FacingType; 8] = [0, 1, -1, 2, -2, 3, -3, 4];
            let f2 = path::cell_facing(cell, here);
            for adjust in FACE_ADJUST {
                let cell2 = path::adjacent(cell, (f2 + adjust) & 7);
                if self.infantry_can_enter_cell(id, cell2) <= MoveType::Cloak {
                    cell = cell2;
                    break;
                }
            }
        }

        self.infantry_mark(id, false);
        self.infantry[id].path[0] = END;
        let human = self.is_human(self.infantry[id].house);
        let maxtype = if !human
            || (self.infantry[id].missions.current == Some(Mission::Move)
                && self.nav_distance(id) < 0x0280)
        {
            MoveType::Destroyable
        } else {
            MoveType::Temp
        };
        let mut mover = SoldierMover { world: self, id };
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
            self.infantry[id].path[..count].copy_from_slice(&best.command[..count]);
        }
        self.infantry_mark(id, true);

        let soldier = &mut self.infantry[id];
        soldier.path_delay = Countdown::new(self.frame, PATH_DELAY);
        if soldier.path[0] != END {
            return true;
        }
        self.infantry_stop_driver(id);
        false
    }

    /// Leptons from the soldier to its destination.
    ///
    /// port: ABSTRACT.CPP AbstractClass::Distance (TARGET); buildings as
    /// destinations aren't ported
    fn nav_distance(&self, id: usize) -> i32 {
        let soldier = &self.infantry[id];
        soldier
            .nav_com
            .map_or(0, |nav| distance(soldier.coord, self.target_coord(nav)))
    }

    /// The walking part of a soldier's turn: plan, start a step, or carry on
    /// with the step under way.
    ///
    /// port: INFANTRY.CPP InfantryClass::AI (the movement at its end)
    pub(crate) fn infantry_movement(&mut self, id: usize) {
        // Nothing fires yet, so IsFiring is always false.
        if !self.infantry[id].is_driving {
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
                if soldier.path[0] != END
                    && self.infantry_can_enter_cell(id, path::adjacent(here, soldier.path[0]))
                        != MoveType::Ok
                {
                    self.infantry[id].path[0] = END;
                }
                let d = lepton_to_cell(self.nav_distance(id));
                if (d as usize) < CONQUER_PATH_MAX {
                    self.infantry[id].path[d as usize] = END;
                }
                if self.infantry[id].path[0] == END {
                    if !self.infantry[id].path_delay.expired(self.frame) {
                        return;
                    }
                    if !self.infantry_basic_path(id) {
                        if self.nav_distance(id) < 0x0280 {
                            self.infantry_assign_destination(id, None);
                        } else if self.infantry[id].try_try_again > 0 {
                            self.infantry[id].try_try_again -= 1;
                        } else {
                            // (A complaint is heard, and one trying to enter
                            // something gives up; entering isn't ported.)
                            self.infantry[id].is_new_nav_com = false;
                        }
                        self.infantry_stop_driver(id);
                        return;
                    }
                    self.infantry[id].try_try_again = PATH_RETRY;
                }

                let soldier = &self.infantry[id];
                let acoord = adjacent_cell_coord(soldier.coord, soldier.path[0]);
                let acell = i32::from(coord_cell(acoord));
                let can = self.infantry_can_enter_cell(id, acell);
                if can != MoveType::Ok {
                    let soldier = &self.infantry[id];
                    if soldier.missions.current == Some(Mission::Move)
                        && self.is_human(soldier.house)
                        && self.nav_distance(id) < 0x0200
                    {
                        self.infantry_assign_destination(id, None);
                    }
                    // Not ported yet: attacking an enemy (or wall) in the way.
                    self.infantry[id].path[0] = END;
                    self.infantry_stop_driver(id);
                    self.infantry[id].is_new_nav_com = false;
                } else if self.infantry_start_driver(id, acoord) {
                    let soldier = &mut self.infantry[id];
                    soldier.facing = direction8(soldier.coord, soldier.head_to);
                    soldier.speed = 0xFF;
                    self.infantry_do_action(id, DO_WALK, false);
                }
            }
        } else {
            self.infantry_mark(id, false);
            let soldier = &self.infantry[id];
            if distance(soldier.coord, soldier.head_to) < 0x0010 {
                let soldier = &mut self.infantry[id];
                soldier.path.copy_within(1.., 0);
                soldier.path[CONQUER_PATH_MAX - 1] = END;
                soldier.coord = soldier.head_to;
                self.infantry_stop_driver(id);
                self.infantry_per_cell_process(id, true);
                let soldier = &self.infantry[id];
                if let Some(nav) = soldier.nav_com
                    && soldier.cell() == coord_cell(self.target_coord(nav))
                {
                    let soldier = &mut self.infantry[id];
                    soldier.nav_com = None;
                    if soldier.missions.current == Some(Mission::Move) {
                        self.infantry_enter_idle_mode(id);
                    }
                    self.infantry[id].path[0] = END;
                }
            } else {
                // Lying down isn't ported, so it walks at full speed. Every
                // house's ground speed bias is 1 in a campaign.
                let max_speed = u32::from(soldier.class().max_speed).min(MPH_LIGHT_SPEED);
                let step = fixed_to_cardinal(max_speed, u32::from(soldier.speed)) as u16;
                let soldier = &mut self.infantry[id];
                soldier.coord = coord_move(
                    soldier.coord,
                    direction(soldier.coord, soldier.head_to),
                    step,
                );
            }
            self.infantry_mark(id, true);
        }
        self.infantry[id].is_new_nav_com = false;
    }

    /// A soldier has reached the middle of a spot: its mission gets a look in,
    /// and it looks around.
    ///
    /// Not ported yet: capturing, entering, sabotage, unloading from a
    /// transport, cell triggers, crates, and Tiberium hurting soldiers.
    ///
    /// port: INFANTRY.CPP InfantryClass::Per_Cell_Process, FOOT.CPP
    /// FootClass::Per_Cell_Process, TECHNO.CPP TechnoClass::Per_Cell_Process
    fn infantry_per_cell_process(&mut self, id: usize, center: bool) {
        let object = ObjectRef::Infantry(id);
        if center {
            let frame = self.frame;
            self.infantry[id].missions.commence(frame);
        }
        self.look(object, true);
        let soldier = &self.infantry[id];
        let cell = soldier.cell();
        let house = soldier.house;
        if self.bounds.contains(i32::from(cell)) {
            self.infantry[id].is_locked = true;
        }
        if self.discovered_by(object) & self.scenario.player.bit() == 0
            && self.cells[usize::from(cell)].is_visible(house)
        {
            self.revealed(object, house);
        }
    }
}
