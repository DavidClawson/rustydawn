//! The drone team: part of the new units, and nothing the original had. Two
//! soldiers, one to the game, with three kinds of small drone
//! ([`DroneKind`]), of which they fly one at a time. On either side:
//!
//! - told where ([`World::send_drone`]), they stop, throw it up, and kneel to
//!   fly it. At another kind's turn, the one that's up comes home first;
//! - the recon drone flies furthest and fastest, and shows its side the
//!   ground below it, by day or night. With a fresh battery it goes back to
//!   where it was sent;
//! - the attack drone is for tanks, and doesn't come back. It flies into what
//!   it was sent at, or waits where it was sent for the first vehicle to come
//!   near, and hurts nobody else;
//! - the bomber is slow and sees little. It lets go of its grenades one after
//!   another, over a place or whoever it was sent at, and comes home for more;
//! - they can be flown about by hand: selected, a drone goes where the player
//!   clicks, at an enemy clicked on (the armed ones, to use what they carry),
//!   and home with a click on its team. Sent up by a team selected alone, it's
//!   selected by itself;
//! - with only enough left in its battery to get home on, and [`RESERVE`], a
//!   drone comes home by itself (but for the attack drone), the straight way,
//!   unless the player flies it round; if the battery runs out, it falls.
//!   The player hears when theirs is low;
//! - walking, they can't fly it: it comes home to them. If they die, it
//!   falls;
//! - it's too small for rockets and missiles, but for those of buildings
//!   (a SAM site, an advanced guard tower). Anyone with a rifle or a machine
//!   gun shoots at one in range when there's nobody else to shoot at, and
//!   mostly misses;
//! - lost, it takes them a while to put another together
//!   ([`DroneKind::rebuild`]).
//!
//! The drone is an aircraft, with its own turn in place of EA's missions: it
//! never lands, carries nothing, and isn't in any cell's list.

use crate::aircraft::{Aircraft, FLIGHT_LEVEL};
use crate::combat::WARHEAD_SA;
use crate::coord::{
    Coordinate, cell_coord, coord_add, coord_cell, coord_move, direction, direction8, distance,
    pixel_to_lepton, xy_coord,
};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;
use td_data::{AIMED_ROCKET, AircraftType, DO_FIRE_WEAPON, DO_READY_WEAPON, MK19, WeaponType};

const SECOND: u32 = TICKS_PER_SECOND as u32;

/// What's left in the battery, beyond the straight way home, when it turns
/// back.
pub const RESERVE: u32 = 15 * SECOND;
/// When an attack drone's battery is low: it doesn't come home, so it's just
/// that it's about to fall.
const ATTACK_LOW: u32 = 10 * SECOND;
/// How long a fresh battery takes.
pub const SWAP: u32 = 10 * SECOND;

/// The grenades a bomber carries, each half as hard again as a grenadier's
/// (they fall from above), and the ticks between them.
pub const GRENADES: u8 = 4;
const GRENADE_STRENGTH: i16 = 75;
const BETWEEN: u32 = 5;
/// Where each falls, round the middle of the cell, in leptons: about as far apart as
/// soldiers in a cell stand.
const SPREAD: [(i16, i16); GRENADES as usize] = [(-64, -56), (56, -64), (-56, 64), (64, 56)];
/// How near the bomber has to be to let go.
const OVER: i32 = 0x60;

/// What the attack drone does to the vehicle or building it hits, before its
/// armour. It's made for tanks: half as much again as a rocket soldier's
/// aimed rocket, and with long guns, likely to stop what it doesn't destroy
/// (see [`crate::stuck`]). Whoever is beside it is spared.
const STRIKE: i32 = 150;
/// What it does to a soldier, in hundredths of his full strength: one who
/// wasn't hurt yet lives.
const STRIKE_ON_SOLDIER: i32 = 75;
/// How near it has to be for that.
const TOUCH: i32 = 0x40;
/// How near to where it was sent it looks for a vehicle: three cells.
const HUNT: i32 = 3 * 256;

/// Of a hundred shots at a drone with small arms, how many hit, from so far
/// off in leptons at most; and from further.
const HITS: [(i32, i32); 2] = [(2 * 256, 15), (4 * 256, 10)];
const HITS_FAR_OFF: i32 = 5;

/// The kinds of drone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum DroneKind {
    /// It looks.
    #[default]
    Recon,
    /// It flies into things, once.
    Attack,
    /// It drops grenades.
    Bomber,
}

impl DroneKind {
    /// The aircraft it is.
    fn class(self) -> &'static AircraftType {
        let name = match self {
            DroneKind::Recon => "UAV",
            DroneKind::Attack => "UAVATK",
            DroneKind::Bomber => "UAVBOMB",
        };
        AircraftType::from_name(name).expect("it's one of the new aircraft")
    }

    /// How far from the team it's sent, in leptons.
    pub fn reach(self) -> i32 {
        256 * match self {
            DroneKind::Recon => 14,
            DroneKind::Attack => 12,
            DroneKind::Bomber => 9,
        }
    }

    /// How far round it sees, in cells, day or night.
    pub fn sight(self) -> u8 {
        match self {
            DroneKind::Recon => 5,
            DroneKind::Attack => 4,
            DroneKind::Bomber => 3,
        }
    }

    /// How long its battery lasts.
    pub fn battery(self) -> u32 {
        SECOND
            * match self {
                DroneKind::Recon => 75,
                DroneKind::Attack | DroneKind::Bomber => 45,
            }
    }

    /// How long another takes, when it's lost (or has done its work, for an
    /// attack drone).
    pub fn rebuild(self) -> u32 {
        SECOND
            * match self {
                DroneKind::Recon | DroneKind::Bomber => 60,
                DroneKind::Attack => 30,
            }
    }
}

/// How long a bomber's next load takes.
const REARM: u32 = 25 * SECOND;

/// How long they take to throw it, and when it leaves their hands.
const THROW: u32 = 18;
const LET_GO: u32 = 6;
/// How high it leaves them, and they catch it, in pixels.
const HANDS: i32 = 8;
/// How near it has to be for that.
const CATCH: i32 = 0x50;
/// From how far off it starts down.
const DESCEND: i32 = 0x180;
/// Near enough to be there.
const THERE: i32 = 0x18;
/// How long, turning back, it waits where the player flew it for another
/// click.
const LINGER: u32 = 3 * SECOND;

/// What a team's drone is to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Order {
    pub kind: DroneKind,
    /// Where it's to go and hover.
    pub cell: CellNumber,
    /// Who it's after, while they're seen.
    pub prey: Option<Target>,
    /// It's to use what it carries there.
    pub to_use: bool,
}

/// A drone team's state.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Pilot {
    /// What they have their drone do, if anything.
    pub post: Option<Order>,
    /// The aircraft it is, while it's up.
    pub drone: Option<usize>,
    /// Ticks left of throwing it.
    pub throwing: u32,
    /// The frame they have one ready, and how long that takes in all.
    pub ready: u32,
    pub wait: u32,
    /// The last one was selected when it came home: so is the next.
    pub picked: bool,
}

impl Pilot {
    /// The animation they're shown in, standing, and its frame, if they're
    /// busy with the drone.
    pub(crate) fn pose(&self, frame: u32) -> Option<(usize, i32)> {
        if self.throwing > 0 {
            // It's in the last frame that it has left their hands.
            let step = if self.throwing <= LET_GO {
                2
            } else {
                i32::from(self.throwing <= (THROW + LET_GO) / 2)
            };
            Some((DO_READY_WEAPON, step))
        } else {
            self.drone.map(|_| (DO_FIRE_WEAPON, (frame / 8 % 2) as i32))
        }
    }
}

/// What a drone carries that other aircraft don't.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Drone {
    /// Whose it is.
    pub team: usize,
    #[serde(default)]
    pub kind: DroneKind,
    /// The frame its battery runs out.
    pub empty: u32,
    /// The player has flown it by hand since it was last sent.
    pub by_hand: bool,
    /// Its battery is low: it has had to turn back (or is about to fall).
    pub is_low: bool,
    /// With the battery low: until when it still does as it's told.
    pub steered: u32,
    /// It's on its way home for that.
    #[serde(default)]
    pub has_turned: bool,
    /// The grenades it has left, and the frame it can let go of the next.
    #[serde(default)]
    pub grenades: u8,
    #[serde(default)]
    pub next: u32,
}

impl World {
    /// The object is a drone.
    pub fn is_drone(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Aircraft(i)
            if self.aircraft.get(i).is_some_and(|a| a.drone.is_some()))
    }

    /// The object is a drone team.
    pub fn is_drone_team(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Infantry(i)
            if self.infantry.get(i).is_some_and(|s| s.class().is_drone_team()))
    }

    /// The team flying the drone, if it's still there.
    pub fn team_of_drone(&self, id: usize) -> Option<usize> {
        let team = self.aircraft.get(id)?.drone.as_ref()?.team;
        self.infantry
            .get(team)
            .is_some_and(|s| s.pilot.drone == Some(id) && s.strength > 0)
            .then_some(team)
    }

    /// Which kind of drone the object is, if it's one.
    pub fn drone_kind(&self, object: ObjectRef) -> Option<DroneKind> {
        match object {
            ObjectRef::Aircraft(i) => Some(self.aircraft.get(i)?.drone.as_ref()?.kind),
            _ => None,
        }
    }

    /// Whether the drone's battery is low.
    pub fn drone_is_low(&self, id: usize) -> bool {
        let drone = self.aircraft.get(id).and_then(|a| a.drone.as_ref());
        drone.is_some_and(|d| d.is_low)
    }

    /// Whether there's only enough left in its battery for the straight way
    /// home, and a little over; or for an attack drone, [`ATTACK_LOW`].
    fn must_turn_back(&self, id: usize, team: usize) -> bool {
        let Some(drone) = &self.aircraft[id].drone else {
            return false;
        };
        let left = drone.empty.saturating_sub(self.frame);
        if drone.kind == DroneKind::Attack {
            return left <= ATTACK_LOW;
        }
        let away = distance(self.aircraft[id].coord, self.infantry[team].coord);
        // It slows down at the end, and comes down to their hands.
        let speed = u32::from(drone.kind.class().max_speed) - 1;
        let trip = away as u32 / speed + SECOND;
        left <= trip + RESERVE
    }

    /// The player's selected drone teams, and those of selected drones.
    pub fn selected_drone_teams(&self) -> impl Iterator<Item = usize> + '_ {
        let player = self.scenario.player;
        self.selection
            .iter()
            .filter_map(|&o| match o {
                ObjectRef::Infantry(i) if self.is_drone_team(o) => Some(i),
                ObjectRef::Aircraft(i) => self.team_of_drone(i),
                _ => None,
            })
            .filter(move |&i| self.infantry[i].house == player && self.infantry[i].strength > 0)
    }

    /// The selected team that would send that kind of drone to the cell: the
    /// nearest in reach with one ready, or else with one up, or else the one
    /// that has one ready soonest.
    pub fn drone_sender(&self, kind: DroneKind, cell: CellNumber) -> Option<usize> {
        let to = cell_coord(cell);
        if !self.bounds.contains(i32::from(cell)) {
            return None;
        }
        self.selected_drone_teams()
            .map(|i| (distance(self.infantry[i].coord, to), i))
            .filter(|&(away, _)| away <= kind.reach())
            .min_by_key(|&(away, i)| {
                let pilot = &self.infantry[i].pilot;
                let wait = pilot.ready.saturating_sub(self.frame);
                (wait, pilot.drone.is_some(), away)
            })
            .map(|(_, i)| i)
    }

    /// The player sends a selected team's drone to the cell: to look at it,
    /// or to use what it carries on who's there.
    pub(crate) fn send_drone(&mut self, kind: DroneKind, cell: CellNumber) {
        if let Some(id) = self.drone_sender(kind, cell) {
            let prey = (kind != DroneKind::Recon)
                .then(|| self.prey_at(id, kind, cell))
                .flatten();
            let order = Order {
                kind,
                cell,
                prey,
                to_use: kind != DroneKind::Recon,
            };
            self.order_drone(id, order);
            let team = ObjectRef::Infantry(id);
            self.respond(team, crate::sound::Reply::Move, false);
        }
    }

    /// The team has its drone do this from now on.
    pub(crate) fn order_drone(&mut self, id: usize, order: Order) {
        let object = ObjectRef::Infantry(id);
        self.infantry[id].pilot.post = Some(order);
        if self.infantry[id].nav_com.is_some() {
            self.assign_destination(object, None);
            self.assign_mission(object, Mission::Guard);
        }
        if let Some(drone) = self.infantry[id].pilot.drone
            && let Some(drone) = self.aircraft.get_mut(drone).and_then(|a| a.drone.as_mut())
        {
            drone.by_hand = false;
        }
    }

    /// The player flies the drone itself: over the target, or home. An armed
    /// one goes for an enemy.
    fn fly_drone(&mut self, id: usize, team: usize, to: Target) {
        let home = self.infantry[team].coord;
        let cell = coord_cell(self.target_coord(to));
        if cell == coord_cell(home) {
            self.recall_drone(team);
            if let Some(drone) = &mut self.aircraft[id].drone {
                drone.steered = 0;
            }
            return;
        }
        let Some(kind) = self.drone_kind(ObjectRef::Aircraft(id)) else {
            return;
        };
        let is_low = self.drone_is_low(id);
        let prey = Some(to).filter(|&t| {
            kind != DroneKind::Recon
                && matches!(t, Target::Object(o) if self.is_prey(team, o))
                && distance(home, self.target_coord(t)) <= kind.reach()
        });
        let order = Order {
            kind,
            cell: self.in_drones_reach(kind, home, cell),
            prey,
            to_use: prey.is_some(),
        };
        self.order_drone(team, order);
        let frame = self.frame;
        if let Some(drone) = &mut self.aircraft[id].drone {
            drone.by_hand = true;
            if is_low {
                drone.steered = frame + LINGER;
            }
        }
    }

    /// Whether the team's armed drones can go for the object: an enemy on the
    /// ground that its side sees.
    fn is_prey(&self, team: usize, object: ObjectRef) -> bool {
        let on_the_ground = match object {
            ObjectRef::Unit(i) => self.units.get(i).is_some_and(|u| !u.is_in_limbo),
            ObjectRef::Infantry(i) => self.infantry.get(i).is_some_and(|s| s.foot.is_down),
            ObjectRef::Building(i) => self.buildings.get(i).is_some_and(|b| !b.is_in_limbo),
            _ => false,
        };
        on_the_ground
            && self.strength_of(object) > 0
            && self.owner_of(object) != Some(House::Neutral)
            && !self.is_ally(self.infantry[team].house, self.owner_of(object))
            && self.fog_allows(ObjectRef::Infantry(team), object)
    }

    /// Who's at the cell, or just beside it, for an armed drone: what stands
    /// in the cell first. The attack drone would sooner have a vehicle.
    fn prey_at(&self, team: usize, kind: DroneKind, cell: CellNumber) -> Option<Target> {
        let here = self.occupiers(cell).find(|&o| {
            self.is_prey(team, o)
                && (kind == DroneKind::Bomber || !matches!(o, ObjectRef::Infantry(_)))
        });
        let vehicle = || self.vehicle_near(team, cell_coord(cell), 0x180);
        let soldier = || {
            self.infantry
                .iter()
                .map(|(i, s)| (distance(s.coord, cell_coord(cell)), ObjectRef::Infantry(i)))
                .filter(|&(away, o)| away <= 0x180 && self.is_prey(team, o))
                .min_by_key(|&(away, _)| away)
                .map(|(_, o)| o)
        };
        here.or_else(vehicle).or_else(soldier).map(Target::Object)
    }

    /// The enemy vehicle nearest the place, so far from it at most.
    fn vehicle_near(&self, team: usize, at: Coordinate, reach: i32) -> Option<ObjectRef> {
        self.units
            .iter()
            .map(|(i, u)| (distance(u.coord, at), ObjectRef::Unit(i)))
            .filter(|&(away, o)| away <= reach && self.is_prey(team, o))
            .min_by_key(|&(away, _)| away)
            .map(|(_, o)| o)
    }

    /// They bring it home, and keep it.
    pub(crate) fn recall_drone(&mut self, id: usize) {
        self.infantry[id].pilot.post = None;
        self.infantry[id].pilot.throwing = 0;
    }

    /// A drone team's turn: they throw the drone up when it's wanted.
    pub(crate) fn pilot_ai(&mut self, id: usize) {
        if !self.infantry[id].class().is_drone_team() || self.infantry[id].strength <= 0 {
            return;
        }
        // Off somewhere else.
        if self.infantry[id].nav_com.is_some() {
            self.recall_drone(id);
            return;
        }
        let frame = self.frame;
        let soldier = &mut self.infantry[id];
        let Some(order) = soldier.pilot.post else {
            return;
        };
        if soldier.foot.is_driving || soldier.is_prone {
            soldier.pilot.throwing = 0;
            return;
        }
        if soldier.pilot.drone.is_some() || frame < soldier.pilot.ready {
            return;
        }
        if soldier.pilot.throwing == 0 {
            soldier.pilot.throwing = THROW;
            soldier.facing = direction8(soldier.coord, cell_coord(order.cell));
        }
        soldier.pilot.throwing -= 1;
        if soldier.pilot.throwing == LET_GO {
            self.launch_drone(id, order.kind);
        }
    }

    /// It leaves their hands.
    fn launch_drone(&mut self, team: usize, kind: DroneKind) {
        let class = kind.class();
        let soldier = &self.infantry[team];
        let (house, coord, dir) = (soldier.house, soldier.coord, soldier.facing);
        let mut drone = Aircraft::new(class, house, self.frame);
        drone.is_in_limbo = false;
        drone.coord = coord;
        drone.altitude = HANDS;
        drone.facing.set(dir);
        drone.body_facing.set(dir);
        drone.foot.is_locked = true;
        drone.foot.is_down = false;
        drone.drone = Some(Drone {
            team,
            kind,
            empty: self.frame + kind.battery(),
            by_hand: false,
            is_low: false,
            steered: 0,
            has_turned: false,
            grenades: if kind == DroneKind::Bomber {
                GRENADES
            } else {
                0
            },
            next: 0,
        });
        // (With no room for another aircraft, they try again.)
        let Ok(id) = self.aircraft.alloc(drone) else {
            self.infantry[team].pilot.ready = self.frame + SWAP;
            return;
        };
        let pilot = &mut self.infantry[team].pilot;
        pilot.drone = Some(id);
        let was_picked = std::mem::take(&mut pilot.picked);
        let object = ObjectRef::Aircraft(id);
        self.top_layer.push(object);
        self.logic.push(object);
        self.revealed(object, house);
        self.look(object, false);
        // The next clicks fly it, rather than walk the team off.
        if self.selection == [ObjectRef::Infantry(team)] {
            self.selection = vec![object];
            self.mark_overlap_down(ObjectRef::Infantry(team));
        } else if self.selection.is_empty() && was_picked {
            self.selection = vec![object];
        }
    }

    /// A drone's turn, in place of an aircraft's.
    pub(crate) fn drone_ai(&mut self, id: usize) {
        let object = ObjectRef::Aircraft(id);
        let Some(team) = self.team_of_drone(id) else {
            self.drone_falls(id);
            return;
        };
        let frame = self.frame;
        if self.aircraft[id]
            .drone
            .as_ref()
            .is_some_and(|d| frame >= d.empty)
        {
            self.drone_falls(id);
            return;
        }
        let (home, can_fly) = {
            let s = &self.infantry[team];
            let can_fly = s.foot.is_down && !s.foot.is_driving && s.nav_com.is_none();
            (s.coord, can_fly)
        };
        // The player's own orders to it.
        if let Some(to) = self.aircraft[id].nav_com.take()
            && can_fly
        {
            self.fly_drone(id, team, to);
        }
        let must_turn_back = self.must_turn_back(id, team);
        // (Told once; and not of one that's coming home anyway.)
        if must_turn_back
            && !self.drone_is_low(id)
            && self.infantry[team].pilot.post.is_some()
            && self.infantry[team].house == self.scenario.player
        {
            self.sound_effect_unplaced("DRONE_LOW");
        }
        let drone = self.aircraft[id].drone.as_mut().expect("it's a drone");
        let kind = drone.kind;
        // (Once low, it stays so: on the way home there's always about
        // enough left to get there.)
        drone.is_low |= must_turn_back;
        let obeys = frame < drone.steered;
        let turns = drone.is_low && !obeys && kind != DroneKind::Attack;
        // What it was doing then is over, unless it was to look on: the
        // player may have flown it round something, and the straight way back
        // there isn't safe.
        if turns && !drone.has_turned && (drone.by_hand || kind != DroneKind::Recon) {
            self.infantry[team].pilot.post = None;
        }
        drone.has_turned = turns;
        let is_spent = kind == DroneKind::Bomber && drone.grenades == 0;
        self.drone_looks_for_prey(id, team);
        let order = self.infantry[team]
            .pilot
            .post
            .filter(|o| o.kind == kind && can_fly && !turns && !is_spent);
        let goal = match order {
            Some(order) => match order.prey {
                // (Grenades are for everyone in the cell.)
                Some(prey) if kind != DroneKind::Bomber => self.target_coord(prey),
                _ => cell_coord(order.cell),
            },
            None => home,
        };
        let is_homing = order.is_none();
        let was = self.aircraft[id].cell();
        let away = distance(self.aircraft[id].coord, goal);
        if is_homing && away <= CATCH && self.aircraft[id].altitude <= HANDS {
            self.drone_caught(id, team, if is_spent { REARM } else { SWAP });
            return;
        }
        let dives = kind == DroneKind::Attack && order.is_some_and(|o| o.prey.is_some());
        if dives
            && away <= TOUCH
            && let Some(Target::Object(prey)) = order.and_then(|o| o.prey)
        {
            self.drone_strikes(id, team, prey);
            return;
        }
        let is_bombing = kind == DroneKind::Bomber && order.is_some_and(|o| o.to_use);
        if is_bombing && away <= OVER {
            self.drone_drops(id, team, goal);
        }
        let a = &mut self.aircraft[id];
        if obeys
            && away > THERE
            && let Some(drone) = &mut a.drone
        {
            drone.steered = frame + LINGER;
        }
        // Up, or down to their hands (or somebody's neck).
        let level = if (is_homing || dives) && away < DESCEND {
            HANDS
        } else {
            FLIGHT_LEVEL
        };
        a.altitude += (level - a.altitude).signum();
        // It flies any way it likes, whichever way it points; hovering, it
        // looks about.
        let speed = if away > THERE {
            let dir = direction(a.coord, goal);
            a.facing.set(dir);
            a.body_facing.desired = dir;
            // (To whom it's to hit, it doesn't slow down.)
            if dives || is_bombing {
                0xFF
            } else {
                (away / 2).clamp(0x30, 0xFF)
            }
        } else {
            a.body_facing.desired = a.body_facing.current.wrapping_add(1);
            0
        };
        let rot = i32::from(a.class().rot);
        a.body_facing.rotation_adjust(rot);
        self.aircraft_set_speed(id, speed);
        self.aircraft_physics(id);
        if self.aircraft[id].cell() != was {
            self.look(object, false);
        }
    }

    /// An armed drone keeps after its prey while it's seen, and goes on to
    /// where that was last. An attack drone waiting somewhere takes the first
    /// vehicle to come near.
    fn drone_looks_for_prey(&mut self, id: usize, team: usize) {
        let Some(mut order) = self.infantry[team].pilot.post else {
            return;
        };
        if self.drone_kind(ObjectRef::Aircraft(id)) != Some(order.kind) || !order.to_use {
            return;
        }
        if let Some(prey) = order.prey {
            let is_prey = matches!(prey, Target::Object(o) if self.is_prey(team, o));
            if is_prey {
                order.cell = coord_cell(self.target_coord(prey));
            } else {
                order.prey = None;
            }
        }
        let there = cell_coord(order.cell);
        if order.prey.is_none()
            && order.kind == DroneKind::Attack
            && distance(self.aircraft[id].coord, there) <= HUNT
        {
            order.prey = self.vehicle_near(team, there, HUNT).map(Target::Object);
        }
        self.infantry[team].pilot.post = Some(order);
    }

    /// It's back in their hands, and the next is ready in so many ticks.
    fn drone_caught(&mut self, id: usize, team: usize, wait: u32) {
        let is_picked = self.selection == [ObjectRef::Aircraft(id)];
        let pilot = &mut self.infantry[team].pilot;
        pilot.drone = None;
        pilot.ready = self.frame + wait;
        pilot.wait = wait;
        pilot.picked = is_picked;
        self.delete_aircraft(id);
    }

    /// An attack drone flies into its prey, and is gone.
    fn drone_strikes(&mut self, id: usize, team: usize, prey: ObjectRef) {
        let source = Some(ObjectRef::Infantry(team));
        let at = self.object_target_coord(prey);
        let rocket = WeaponType::get(AIMED_ROCKET)
            .expect("it's one of the new weapons")
            .bullet();
        let (mut damage, warhead) = match prey {
            ObjectRef::Infantry(i) => {
                let full = i32::from(self.infantry[i].class().strength);
                (full * STRIKE_ON_SOLDIER / 100, WARHEAD_SA)
            }
            _ => (STRIKE, rocket.warhead),
        };
        self.take_damage(prey, &mut damage, 0, warhead, source);
        self.suppress(at, source);
        self.create_anim(rocket.explosion, at, 0, 1);
        self.delete_aircraft(id);
    }

    /// A bomber lets go of its next grenade, if it's time. After the last,
    /// it's done.
    fn drone_drops(&mut self, id: usize, team: usize, below: Coordinate) {
        let frame = self.frame;
        let a = &mut self.aircraft[id];
        let altitude = a.altitude;
        let drone = a.drone.as_mut().expect("it's a drone");
        if frame < drone.next || drone.grenades == 0 {
            return;
        }
        drone.grenades -= 1;
        drone.next = frame + BETWEEN;
        let left = drone.grenades;
        if left == 0 {
            self.infantry[team].pilot.post = None;
        }
        let (x, y) = SPREAD[usize::from(left)];
        let at = coord_add(below, xy_coord(x as u16, y as u16));
        let grenade = WeaponType::get(MK19).expect("it's one of the new weapons");
        let team = ObjectRef::Infantry(team);
        let target = Target::Cell(coord_cell(at));
        // (With no room for another, it's a dud.)
        if let Some(b) = self.create_bullet(grenade.fires, target, team, GRENADE_STRENGTH) {
            let bullet = &mut self.bullets[b];
            bullet.coord = at;
            bullet.altitude = pixel_to_lepton(altitude);
            // It goes off when it lands, and not before.
            bullet.fuse_arming = u8::MAX;
            self.top_layer.push(ObjectRef::Bullet(b));
            self.logic.push(ObjectRef::Bullet(b));
        }
    }

    /// With nobody to fly it, it comes down, and breaks.
    fn drone_falls(&mut self, id: usize) {
        let a = &mut self.aircraft[id];
        a.nav_com = None;
        a.speed_add = 0;
        a.altitude -= 2;
        if a.altitude <= 0 {
            let coord = a.coord;
            self.drone_breaks(coord);
            self.delete_aircraft(id);
        }
    }

    /// A small bang and a puff of smoke.
    pub(crate) fn drone_breaks(&mut self, at: Coordinate) {
        /// The smallest of the blasts in the air, which leaves no crater.
        const VEH_HIT2: i8 = 5;
        self.create_anim(VEH_HIT2, at, 0, 1);
    }

    /// The drone is gone for good: its team starts on another.
    pub(crate) fn drone_lost(&mut self, id: usize) {
        if let Some(team) = self.team_of_drone(id)
            && let Some(kind) = self.drone_kind(ObjectRef::Aircraft(id))
        {
            let wait = kind.rebuild();
            let ready = self.frame + wait;
            let pilot = &mut self.infantry[team].pilot;
            *pilot = Pilot {
                ready,
                wait,
                ..Pilot::default()
            };
        }
    }

    /// It stays where it is (the player told it to stop).
    pub(crate) fn drone_stops(&mut self, id: usize) {
        let cell = self.aircraft[id].cell();
        if let Some(team) = self.team_of_drone(id)
            && self.infantry[team].pilot.post.is_some()
        {
            self.fly_drone(id, team, Target::Cell(cell));
        }
    }

    /// The cell, or as far towards it as the drone goes.
    fn in_drones_reach(&self, kind: DroneKind, home: Coordinate, cell: CellNumber) -> CellNumber {
        let to = cell_coord(cell);
        if distance(home, to) <= kind.reach() {
            return cell;
        }
        let short = coord_cell(coord_move(
            home,
            direction(home, to),
            (kind.reach() - 0x100) as u16,
        ));
        if self.bounds.contains(i32::from(short)) {
            short
        } else {
            coord_cell(home)
        }
    }

    /// Whether the player may send this drone to the cell.
    pub(crate) fn drone_may_go(&self, id: usize, cell: CellNumber) -> bool {
        let Some((team, kind)) = self
            .team_of_drone(id)
            .zip(self.drone_kind(ObjectRef::Aircraft(id)))
        else {
            return false;
        };
        self.bounds.contains(i32::from(cell))
            && distance(self.infantry[team].coord, cell_coord(cell)) <= kind.reach()
    }

    /// Whether an armed drone of the player's would go for the object.
    pub(crate) fn drone_would_hit(&self, id: usize, object: ObjectRef) -> bool {
        self.drone_kind(ObjectRef::Aircraft(id)) != Some(DroneKind::Recon)
            && self
                .team_of_drone(id)
                .is_some_and(|team| self.is_prey(team, object))
            && self.drone_may_go(id, coord_cell(self.center_coord_of(object)))
    }

    /// Whether weapon `which` of the object's can hit a drone: small arms, and
    /// what a building has against aircraft.
    pub(crate) fn can_hit_drones(&self, object: ObjectRef, which: i32) -> bool {
        !matches!(object, ObjectRef::Aircraft(_))
            && self.weapon(object, which).is_some_and(|w| {
                let bullet = w.bullet();
                bullet.warhead == WARHEAD_SA
                    || (bullet.is_antiaircraft && matches!(object, ObjectRef::Building(_)))
            })
    }

    /// Whether a shot at the aircraft goes past: it's a drone, which is hard
    /// to hit with small arms, the more so from further off.
    pub(crate) fn misses_drone(
        &mut self,
        id: usize,
        warhead: u8,
        shooter: Option<ObjectRef>,
    ) -> bool {
        if self.aircraft[id].drone.is_none() || warhead != WARHEAD_SA {
            return false;
        }
        let away = shooter.filter(|&o| self.exists(o)).map_or(0, |o| {
            distance(self.center_coord_of(o), self.aircraft[id].coord)
        });
        let hits = HITS
            .iter()
            .find(|&&(within, _)| away <= within)
            .map_or(HITS_FAR_OFF, |&(_, hits)| hits);
        self.rand.irandom(1, 100) > hits
    }

    /// The nearest enemy drone the object can shoot at from here. (Nobody
    /// looks for one with somebody else to shoot at.)
    pub(crate) fn drone_to_shoot(&self, me: ObjectRef) -> Option<Target> {
        if !self.aircraft.values().any(|a| a.drone.is_some()) || !self.can_hit_drones(me, 0) {
            return None;
        }
        let house = self.owner_of(me).filter(|&h| h != House::Neutral)?;
        let here = self.center_coord_of(me);
        self.aircraft
            .iter()
            .filter(|(_, a)| a.drone.is_some() && !self.is_ally(house, Some(a.house)))
            .map(|(i, _)| ObjectRef::Aircraft(i))
            .filter(|&o| {
                self.in_range_target(me, Some(Target::Object(o)), 0, true) && self.fog_allows(me, o)
            })
            .min_by_key(|&o| distance(here, self.object_target_coord(o)))
            .map(Target::Object)
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use super::*;
    use crate::command::Command;
    use crate::fog::Rules;

    const TEAM: ObjectRef = ObjectRef::Infantry(0);
    /// Row 20, column 20.
    const HOME: CellNumber = 20 * 64 + 20;

    /// A drone team at [`HOME`], and what else there is, under `rules`.
    fn field(more: &str, rules: Rules) -> World {
        let ini = format!(
            "[Basic]\r\nPlayer=GoodGuy\r\n[MAP]\r\nX=1\r\nY=1\r\nWidth=62\r\nHeight=62\r\n\
             [INFANTRY]\r\n0=GoodGuy,UAVTEAM,256,{HOME},0,Guard,0,None\r\n{more}"
        );
        let ini = Profile::new(ini.as_bytes());
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.set_rules(rules);
        world
    }

    fn run(world: &mut World, ticks: u32) {
        for _ in 0..ticks {
            world.tick(&[]);
        }
    }

    /// Sends the drone, and gives it time to get there.
    fn send(world: &mut World, cell: CellNumber) -> usize {
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Recon, cell),
        ]);
        run(world, 200);
        world.infantry[0].pilot.drone.expect("it's up")
    }

    #[test]
    fn it_flies_out_and_shows_what_is_there_at_night() {
        // A rocket soldier ten cells off, in the dark.
        let mut world = field(
            &format!("1=BadGuy,E3,256,{},0,Sleep,0,None\r\n", HOME + 10),
            Rules {
                night: true,
                ..Rules::default()
            },
        );
        let foe = ObjectRef::Infantry(1);
        run(&mut world, 5);
        assert!(!world.player_knows(foe));
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Recon, HOME + 7),
        ]);
        // They throw it first.
        assert!(world.aircraft.ids().is_empty());
        assert!(world.infantry[0].pilot.pose(0).is_some());
        run(&mut world, 200);
        let drone = world.infantry[0].pilot.drone.unwrap();
        assert_eq!(world.aircraft[drone].cell(), HOME + 7);
        assert_eq!(world.aircraft[drone].altitude, FLIGHT_LEVEL);
        assert!(world.player_knows(foe));
        // Somewhere else, and it's dark there again.
        world.tick(&[Command::Drone(DroneKind::Recon, HOME + 7 * 64)]);
        run(&mut world, 200);
        assert_eq!(world.aircraft[drone].cell(), HOME + 7 * 64);
        assert!(!world.player_knows(foe));
    }

    #[test]
    fn it_maps_the_shroud_without_fog() {
        let mut world = field("", Rules::default());
        let there = HOME + 12 + usize::from(DroneKind::Recon.sight()) as CellNumber - 1;
        let player = world.scenario.player;
        assert!(!world.cells[usize::from(there)].is_mapped(player));
        send(&mut world, HOME + 12);
        assert!(world.cells[usize::from(there)].is_mapped(player));
    }

    #[test]
    fn only_so_far() {
        let mut world = field("", Rules::default());
        world.tick(&[Command::Select(TEAM)]);
        assert_eq!(world.drone_sender(DroneKind::Recon, HOME + 14), Some(0));
        assert_eq!(world.drone_sender(DroneKind::Recon, HOME + 15), None);
        let drone = send(&mut world, HOME + 5);
        // Clicked on and sent further than it goes, it goes as far as it can.
        let object = ObjectRef::Aircraft(drone);
        world.tick(&[
            Command::ClearSelection,
            Command::Select(object),
            Command::Move(HOME + 25),
        ]);
        assert!(!world.drone_may_go(drone, HOME + 25));
        run(&mut world, 250);
        let away = distance(world.aircraft[drone].coord, world.infantry[0].coord);
        let reach = DroneKind::Recon.reach();
        assert!((reach - 0x200..=reach).contains(&away), "{away}");
    }

    #[test]
    fn its_battery_is_changed_and_it_goes_back() {
        let mut world = field("", Rules::default());
        send(&mut world, HOME + 6);
        while world.infantry[0].pilot.drone.is_some() {
            world.tick(&[]);
        }
        assert!(world.aircraft.ids().is_empty(), "it's home");
        assert!(world.frame < world.infantry[0].pilot.ready);
        run(&mut world, SWAP + 100);
        let drone = world.infantry[0].pilot.drone.expect("it's up again");
        assert_eq!(world.aircraft[drone].cell(), HOME + 6);
        // Told to stop, they bring it home, and that's that.
        world.tick(&[
            Command::ClearSelection,
            Command::Select(TEAM),
            Command::Stop,
        ]);
        run(&mut world, 300);
        assert!(world.aircraft.ids().is_empty());
    }

    /// Its team is let go, and it's sent somewhere by clicks of its own.
    fn fly(world: &mut World, drone: usize, cell: CellNumber) {
        world.tick(&[
            Command::ClearSelection,
            Command::Select(ObjectRef::Aircraft(drone)),
            Command::Move(cell),
        ]);
    }

    #[test]
    fn thrown_up_it_is_the_one_selected() {
        let mut world = field("", Rules::default());
        let drone = send(&mut world, HOME + 6);
        assert_eq!(world.selection, [ObjectRef::Aircraft(drone)]);
        // The next click flies it; the team stays.
        world.tick(&[Command::Move(HOME + 6 * 64)]);
        run(&mut world, 200);
        assert_eq!(world.aircraft[drone].cell(), HOME + 6 * 64);
        assert_eq!(world.infantry[0].cell(), HOME);
        // A click on the team brings it home, and it stays there.
        let team = world.center_coord_of(TEAM);
        let orders = world.left_click(team, false).orders;
        world.tick(&orders);
        run(&mut world, 200 + SWAP + 50);
        assert!(world.aircraft.ids().is_empty());
        assert_eq!(world.infantry[0].cell(), HOME);
    }

    #[test]
    fn it_turns_back_in_time_from_as_far_as_it_goes() {
        let mut world = field("", Rules::default());
        let drone = send(&mut world, HOME + 14);
        assert_eq!(world.aircraft[drone].cell(), HOME + 14);
        let empty = world.aircraft[drone].drone.as_ref().unwrap().empty;
        while world.infantry[0].pilot.drone.is_some() {
            world.tick(&[]);
        }
        assert!(world.infantry[0].pilot.post.is_some(), "it didn't fall");
        let left = empty - world.frame;
        assert!((RESERVE - 45..RESERVE + 45).contains(&left), "{left}");
    }

    #[test]
    fn low_it_can_still_be_flown_round() {
        let mut world = field("", Rules::default());
        let drone = send(&mut world, HOME + 10);
        while !world.drone_is_low(drone) {
            world.tick(&[]);
        }
        run(&mut world, 20);
        assert!(world.aircraft[drone].cell() < HOME + 10, "on its way");
        // Whenever the click comes.
        for later in 0..10 {
            let mut world = world.clone();
            run(&mut world, later);
            fly(&mut world, drone, HOME + 8 + 5 * 64);
            run(&mut world, 60);
            assert_eq!(world.aircraft[drone].cell(), HOME + 8 + 5 * 64, "{later}");
        }
        // Round by the south, then left alone.
        fly(&mut world, drone, HOME + 8 + 5 * 64);
        run(&mut world, 60);
        run(&mut world, 250);
        assert!(world.aircraft.ids().is_empty(), "home by itself");
        assert!(world.infantry[0].pilot.ready <= world.frame + SWAP);
        // Flown by hand, it isn't sent back the straight way.
        run(&mut world, SWAP + 50);
        assert!(world.aircraft.ids().is_empty());
    }

    #[test]
    fn the_player_hears_once_that_its_battery_is_low() {
        let low = |world: &mut World| {
            let sounds = world.take_sounds();
            let names = sounds.iter().map(|s| s.file_name());
            names.filter(|n| n == "DRONELOW1.WAV").count()
        };
        for kind in [DroneKind::Recon, DroneKind::Attack] {
            let mut world = field("", Rules::default());
            world.tick(&[Command::Select(TEAM), Command::Drone(kind, HOME + 8)]);
            run(&mut world, THROW);
            let drone = world.infantry[0].pilot.drone.expect("it's up");
            let mut heard = 0;
            while world.infantry[0].pilot.drone.is_some() {
                world.tick(&[]);
                let now = low(&mut world);
                heard += now;
                if now > 0 {
                    assert!(world.drone_is_low(drone), "{kind:?}");
                }
                if kind == DroneKind::Attack && heard == 0 {
                    let up = world.aircraft[drone].drone.as_ref().unwrap();
                    assert!(up.empty + 1 >= world.frame + ATTACK_LOW);
                }
            }
            assert_eq!(heard, 1, "{kind:?}");
        }
        // Called home before that, nothing's said.
        let mut world = field("", Rules::default());
        send(&mut world, HOME + 14);
        world.recall_drone(0);
        run(&mut world, 1200);
        assert_eq!(low(&mut world), 0);
    }

    #[test]
    fn kept_out_too_long_it_falls() {
        let mut world = field("", Rules::default());
        let drone = send(&mut world, HOME + 12);
        while world.infantry[0].pilot.drone.is_some() {
            let away = if world.frame % 100 < 50 { 12 } else { 13 };
            fly(&mut world, drone, HOME + away);
            assert!(world.frame < 2 * DroneKind::Recon.battery());
        }
        // A new one to make, not a battery to change.
        assert!(world.infantry[0].pilot.ready > world.frame + SWAP);
    }

    /// A Nod light tank asleep, with other soldiers of its side.
    fn tank(cell: CellNumber, soldiers: &str) -> String {
        format!("{soldiers}[UNITS]\r\n0=BadGuy,LTNK,256,{cell},0,Sleep,None\r\n")
    }

    /// Everyone's seen.
    fn seen(world: &mut World) {
        for id in world.units.ids().to_vec() {
            world.units[id].discovered = u16::MAX;
        }
        for id in world.infantry.ids().to_vec() {
            world.infantry[id].discovered = u16::MAX;
        }
    }

    #[test]
    fn the_attack_drone_flies_into_a_tank() {
        let mut world = field(&tank(HOME + 8, ""), Rules::default());
        seen(&mut world);
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Attack, HOME + 8),
        ]);
        run(&mut world, 200);
        assert_eq!(world.units[0].strength, 300 - STRIKE as i16);
        // It's gone, and there's another to make; they don't send it
        // without being told.
        let pilot = &world.infantry[0].pilot;
        assert!(world.aircraft.ids().is_empty());
        assert!(pilot.drone.is_none() && pilot.post.is_none());
        assert_eq!(pilot.wait, DroneKind::Attack.rebuild());
        run(&mut world, 1000);
        assert!(world.aircraft.ids().is_empty());
        // Out of its reach, though not of the recon drone's.
        world.tick(&[Command::Select(TEAM)]);
        assert_eq!(
            world.drone_sender(DroneKind::Attack, HOME + 13),
            None,
            "too far"
        );
        assert_eq!(world.drone_sender(DroneKind::Recon, HOME + 13), Some(0));
    }

    #[test]
    fn it_hurts_a_soldier_badly_and_nobody_beside_him() {
        let squad: String = (0..4)
            .map(|i| format!("{}=BadGuy,E1,256,{},{i},Sleep,0,None\r\n", i + 1, HOME + 7))
            .collect();
        let mut world = field(&squad, Rules::default());
        seen(&mut world);
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Attack, HOME + 7),
        ]);
        run(&mut world, 200);
        assert!(world.aircraft.ids().is_empty());
        let mut left: Vec<i16> = (1..5).map(|i| world.infantry[i].strength).collect();
        left.sort();
        assert_eq!(left, [13, 50, 50, 50]);
    }

    #[test]
    fn it_follows_a_tank_that_drives_off() {
        let mut world = field(&tank(HOME + 10, ""), Rules::default());
        seen(&mut world);
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Attack, HOME + 10),
        ]);
        let foe = ObjectRef::Unit(0);
        world.assign_mission(foe, Mission::Move);
        world.assign_destination(foe, Some(Target::Cell(HOME + 10 + 8 * 64)));
        run(&mut world, 250);
        assert_ne!(world.units[0].cell(), HOME + 10);
        assert!(world.units[0].strength <= 300 - STRIKE as i16 / 2);
    }

    #[test]
    fn it_waits_for_the_first_vehicle_to_come_near() {
        let mut world = field(&tank(HOME + 16, ""), Rules::default());
        seen(&mut world);
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Attack, HOME + 8),
        ]);
        run(&mut world, 250);
        assert_eq!(world.aircraft.values().next().unwrap().cell(), HOME + 8);
        assert_eq!(world.units[0].strength, 300);
        let foe = ObjectRef::Unit(0);
        world.assign_mission(foe, Mission::Move);
        world.assign_destination(foe, Some(Target::Cell(HOME + 10)));
        run(&mut world, 300);
        assert!(world.units[0].strength < 300);
        assert!(world.aircraft.ids().is_empty());
        // With nobody to fly into, its battery runs out in the end.
        let mut world = field("", Rules::default());
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Attack, HOME + 8),
        ]);
        run(&mut world, DroneKind::Attack.battery() + 60);
        assert!(world.aircraft.ids().is_empty());
        assert!(world.infantry[0].pilot.ready > world.frame + SWAP);
    }

    #[test]
    fn the_bomber_drops_its_grenades_and_comes_home() {
        let squad: String = (0..4)
            .map(|i| format!("{}=BadGuy,E1,256,{},{i},Sleep,0,None\r\n", i + 1, HOME + 7))
            .collect();
        let mut world = field(&squad, Rules::default());
        seen(&mut world);
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Bomber, HOME + 7),
        ]);
        let mut falling = 0;
        for _ in 0..400 {
            world.tick(&[]);
            falling = falling.max(world.bullets.len());
        }
        assert!(falling >= 2, "one after another");
        let left = world.infantry.values().filter(|s| s.house == House::Bad);
        assert!(left.count() <= 1, "they were close together");
        // Home again, with another load to fetch.
        assert!(world.aircraft.ids().is_empty());
        assert_eq!(world.infantry[0].pilot.wait, REARM);
        assert!(world.infantry[0].pilot.post.is_none());
    }

    #[test]
    fn flown_by_hand_they_use_what_they_carry_on_an_enemy_only() {
        let mut world = field(&tank(HOME + 8, ""), Rules::default());
        seen(&mut world);
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Bomber, HOME + 8 * 64),
        ]);
        run(&mut world, 40);
        let drone = world.infantry[0].pilot.drone.unwrap();
        // Over the open ground beside the tank, it just hovers.
        world.tick(&[Command::Move(HOME + 5)]);
        run(&mut world, 150);
        assert_eq!(world.aircraft[drone].cell(), HOME + 5);
        let grenades = |world: &World| world.aircraft[drone].drone.as_ref().unwrap().grenades;
        assert_eq!(grenades(&world), GRENADES);
        // A click on the tank, and it goes for it.
        let click = world.left_click(world.center_coord_of(ObjectRef::Unit(0)), false);
        assert_eq!(click.orders, [Command::Click(ObjectRef::Unit(0))]);
        world.tick(&click.orders);
        run(&mut world, 100);
        assert_eq!(grenades(&world), 0);
        assert!(world.units[0].strength < 300);
    }

    #[test]
    fn at_anothers_turn_the_one_thats_up_comes_home_first() {
        let mut world = field("", Rules::default());
        let recon = send(&mut world, HOME + 5);
        assert_eq!(world.selection, [ObjectRef::Aircraft(recon)]);
        world.tick(&[Command::Drone(DroneKind::Bomber, HOME + 5)]);
        let kind = |world: &World| {
            let drone = world.infantry[0].pilot.drone?;
            world.drone_kind(ObjectRef::Aircraft(drone))
        };
        assert_eq!(kind(&world), Some(DroneKind::Recon));
        while world.infantry[0].pilot.drone.is_some() {
            world.tick(&[]);
        }
        assert!(world.selection.is_empty());
        run(&mut world, SWAP + 30);
        assert_eq!(kind(&world), Some(DroneKind::Bomber));
        // The one before was selected, so this one is.
        assert_eq!(world.selection.len(), 1);
    }

    #[test]
    fn it_comes_home_when_they_walk() {
        let mut world = field("", Rules::default());
        send(&mut world, HOME + 6);
        world.tick(&[
            Command::ClearSelection,
            Command::Select(TEAM),
            Command::Move(HOME + 5 * 64),
        ]);
        run(&mut world, 400);
        assert_eq!(world.infantry[0].cell(), HOME + 5 * 64);
        assert!(world.aircraft.ids().is_empty());
        assert_eq!(world.infantry[0].pilot.post, None);
    }

    #[test]
    fn it_falls_when_they_die() {
        let mut world = field("", Rules::default());
        let drone = send(&mut world, HOME + 6);
        world.take_damage(TEAM, &mut 500, 0, WARHEAD_SA, None);
        world.tick(&[]);
        assert!(world.aircraft.get(drone).is_some());
        run(&mut world, 20);
        assert!(world.aircraft.ids().is_empty());
    }

    #[test]
    fn rifles_bring_it_down_and_rockets_leave_it_alone() {
        for (name, falls) in [("E1", true), ("E3", false)] {
            for long_guns in [false, true] {
                let foe = format!("1=BadGuy,{name},256,{},0,Guard,0,None\r\n", HOME + 12);
                let mut world = field(
                    &foe,
                    Rules {
                        long_guns,
                        ..Rules::default()
                    },
                );
                world.tick(&[
                    Command::Select(TEAM),
                    Command::Drone(DroneKind::Recon, HOME + 12),
                ]);
                run(&mut world, 500);
                let up = world.infantry[0].pilot.drone.is_some();
                assert_eq!(!up, falls, "{name} {long_guns}");
                if falls {
                    // They need a while to make another, and don't send it
                    // without being told.
                    assert!(world.infantry[0].pilot.ready > world.frame);
                    assert_eq!(world.infantry[0].pilot.post, None);
                }
            }
        }
    }

    #[test]
    fn a_sam_site_shoots_it_down() {
        let mut world = field(
            &format!(
                "[STRUCTURES]\r\n0=BadGuy,SAM,256,{},0,None\r\n1=BadGuy,NUKE,256,{},0,None\r\n",
                HOME + 14,
                HOME + 20
            ),
            Rules::default(),
        );
        world.tick(&[
            Command::Select(TEAM),
            Command::Drone(DroneKind::Recon, HOME + 10),
        ]);
        run(&mut world, 600);
        assert!(world.aircraft.ids().is_empty());
        assert!(world.infantry[0].pilot.ready > world.frame);
    }

    #[test]
    fn a_rifleman_turns_from_it_to_a_soldier() {
        let mut world = field(
            &format!(
                "1=BadGuy,E1,256,{},0,Sleep,0,None\r\n2=GoodGuy,E1,256,{},0,Sleep,0,None\r\n",
                HOME + 12,
                HOME + 13
            ),
            Rules::default(),
        );
        let drone = send(&mut world, HOME + 3);
        let foe = ObjectRef::Infantry(1);
        world.aircraft[drone].coord = cell_coord(HOME + 12);
        world.assign_target(foe, Some(Target::Object(ObjectRef::Aircraft(drone))));
        world.target_something_nearby(foe, crate::combat::THREAT_RANGE);
        assert_eq!(
            world.infantry[1].tar_com,
            Some(Target::Object(ObjectRef::Infantry(2)))
        );
    }
}
