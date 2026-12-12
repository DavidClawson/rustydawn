//! The drone team: part of the new units, and nothing the original had. Two
//! soldiers, one to the game, with a small drone that shows its side the
//! ground below it, by day or night. On either side:
//!
//! - told where ([`World::send_drone`]), they stop, throw it up, and kneel to
//!   fly it. It goes out to [`REACH`] and hovers there, seeing
//!   [`SIGHT`] cells round it in any light;
//! - it can be flown about by hand: selected, it goes where the player
//!   clicks (sent up by a team selected alone, it's selected by itself), and
//!   home with a click on its team;
//! - its battery lasts [`BATTERY`] ticks. With only enough left to get home
//!   on, and [`RESERVE`], it comes home by itself, the straight way, unless
//!   the player flies it round; if the battery runs out on the way, it falls;
//! - with a fresh battery ([`SWAP`]) it goes back to where it was sent, or if
//!   it was flown by hand, waits to be sent again;
//! - walking, they can't fly it: it comes home to them. If they die, it
//!   falls;
//! - it's too small for rockets and missiles, but for those of buildings
//!   (a SAM site, an advanced guard tower). Anyone with a rifle or a machine
//!   gun shoots at one in range when there's nobody else to shoot at;
//! - shot down, it takes them [`REBUILD`] ticks to put another together.
//!
//! The drone is an aircraft, with its own turn in place of EA's missions: it
//! never lands, carries nothing, and isn't in any cell's list.

use crate::aircraft::{Aircraft, FLIGHT_LEVEL};
use crate::combat::WARHEAD_SA;
use crate::coord::{
    Coordinate, cell_coord, coord_cell, coord_move, direction, direction8, distance,
};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;
use td_data::{AircraftType, DO_FIRE_WEAPON, DO_READY_WEAPON};

const SECOND: u32 = TICKS_PER_SECOND as u32;

/// How far from the team it flies, in leptons: 14 cells.
pub const REACH: i32 = 14 * 256;
/// How far round it sees, in cells, day or night.
pub const SIGHT: u8 = 5;
/// How long a battery lasts.
pub const BATTERY: u32 = 75 * SECOND;
/// What's left of that, beyond the straight way home, when it turns back.
pub const RESERVE: u32 = 15 * SECOND;
/// How long a fresh battery takes.
pub const SWAP: u32 = 10 * SECOND;
/// How long another drone takes.
pub const REBUILD: u32 = 60 * SECOND;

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

/// A drone team's state.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Pilot {
    /// Where they keep the drone, if anywhere.
    pub post: Option<CellNumber>,
    /// The aircraft it is, while it's up.
    pub drone: Option<usize>,
    /// Ticks left of throwing it.
    pub throwing: u32,
    /// The frame they have one ready.
    pub ready: u32,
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
    /// Where it's to hover.
    pub post: Coordinate,
    /// The frame its battery runs out.
    pub empty: u32,
    /// The player has flown it by hand since it went up.
    pub by_hand: bool,
    /// Its battery is low: it has had to turn back.
    pub is_low: bool,
    /// With the battery low: until when it still does as it's told.
    pub steered: u32,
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

    /// Whether the drone's battery is low.
    pub fn drone_is_low(&self, id: usize) -> bool {
        let drone = self.aircraft.get(id).and_then(|a| a.drone.as_ref());
        drone.is_some_and(|d| d.is_low)
    }

    /// Whether there's only enough left in its battery for the straight way
    /// home, and a little over.
    fn must_turn_back(&self, id: usize, team: usize) -> bool {
        let Some(drone) = &self.aircraft[id].drone else {
            return false;
        };
        let away = distance(self.aircraft[id].coord, self.infantry[team].coord);
        // It slows down at the end, and comes down to their hands.
        let trip = away as u32 / 24 + SECOND;
        drone.empty.saturating_sub(self.frame) <= trip + RESERVE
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

    /// The selected team that would send its drone to the cell: the nearest
    /// in reach with one ready, or else with one up, or else the one that has
    /// one ready soonest.
    pub fn drone_sender(&self, cell: CellNumber) -> Option<usize> {
        let to = cell_coord(cell);
        if !self.bounds.contains(i32::from(cell)) {
            return None;
        }
        self.selected_drone_teams()
            .map(|i| (distance(self.infantry[i].coord, to), i))
            .filter(|&(away, _)| away <= REACH)
            .min_by_key(|&(away, i)| {
                let pilot = &self.infantry[i].pilot;
                let wait = pilot.ready.saturating_sub(self.frame);
                (wait, pilot.drone.is_some(), away)
            })
            .map(|(_, i)| i)
    }

    /// The player sends a selected team's drone to look at the cell.
    pub(crate) fn send_drone(&mut self, cell: CellNumber) {
        if let Some(id) = self.drone_sender(cell) {
            self.order_drone(id, cell);
            let team = ObjectRef::Infantry(id);
            self.respond(team, crate::sound::Reply::Move, false);
        }
    }

    /// The team keeps its drone at the cell from now on.
    pub(crate) fn order_drone(&mut self, id: usize, cell: CellNumber) {
        let object = ObjectRef::Infantry(id);
        self.infantry[id].pilot.post = Some(cell);
        if self.infantry[id].nav_com.is_some() {
            self.assign_destination(object, None);
            self.assign_mission(object, Mission::Guard);
        }
        if let Some(drone) = self.infantry[id].pilot.drone
            && let Some(drone) = self.aircraft.get_mut(drone).and_then(|a| a.drone.as_mut())
        {
            drone.post = cell_coord(cell);
            drone.by_hand = false;
        }
    }

    /// The player flies the drone itself: to the cell, or home.
    fn fly_drone(&mut self, id: usize, team: usize, cell: CellNumber) {
        let home = self.infantry[team].coord;
        if cell == coord_cell(home) {
            self.recall_drone(team);
            if let Some(drone) = &mut self.aircraft[id].drone {
                drone.steered = 0;
            }
            return;
        }
        let is_low = self.drone_is_low(id);
        let cell = self.in_drones_reach(home, cell);
        self.order_drone(team, cell);
        let frame = self.frame;
        if let Some(drone) = &mut self.aircraft[id].drone {
            drone.by_hand = true;
            if is_low {
                drone.steered = frame + LINGER;
            }
        }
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
        let Some(post) = soldier.pilot.post else {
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
            soldier.facing = direction8(soldier.coord, cell_coord(post));
        }
        soldier.pilot.throwing -= 1;
        if soldier.pilot.throwing == LET_GO {
            self.launch_drone(id, post);
        }
    }

    /// It leaves their hands.
    fn launch_drone(&mut self, team: usize, post: CellNumber) {
        let class = AircraftType::from_name("UAV").expect("it's one of the new aircraft");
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
            post: cell_coord(post),
            empty: self.frame + BATTERY,
            by_hand: false,
            is_low: false,
            steered: 0,
        });
        // (With no room for another aircraft, they try again.)
        let Ok(id) = self.aircraft.alloc(drone) else {
            self.infantry[team].pilot.ready = self.frame + SWAP;
            return;
        };
        self.infantry[team].pilot.drone = Some(id);
        let object = ObjectRef::Aircraft(id);
        self.top_layer.push(object);
        self.logic.push(object);
        self.revealed(object, house);
        self.look(object, false);
        // The next clicks fly it, rather than walk the team off.
        if self.selection == [ObjectRef::Infantry(team)] {
            self.selection = vec![object];
            self.mark_overlap_down(ObjectRef::Infantry(team));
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
            self.fly_drone(id, team, coord_cell(self.target_coord(to)));
        }
        let must_turn_back = self.must_turn_back(id, team);
        let wanted = self.infantry[team].pilot.post.is_some();
        let was = self.aircraft[id].cell();
        let a = &mut self.aircraft[id];
        let drone = a.drone.as_mut().expect("it's a drone");
        // (Once low, it stays so: on the way home there's always about
        // enough left to get there.)
        drone.is_low |= must_turn_back;
        let is_low = drone.is_low;
        let obeys = frame < drone.steered;
        if obeys && distance(a.coord, drone.post) > THERE {
            drone.steered = frame + LINGER;
        }
        let is_homing = !can_fly || !wanted || (is_low && !obeys);
        let by_hand = drone.by_hand;
        let to = if is_homing { home } else { drone.post };
        let away = distance(a.coord, to);
        if is_homing && away <= CATCH && a.altitude <= HANDS {
            let pilot = &mut self.infantry[team].pilot;
            pilot.drone = None;
            pilot.ready = frame + SWAP;
            // (The player may have flown it round something, and the
            // straight way back there isn't safe.)
            if by_hand {
                pilot.post = None;
            }
            self.delete_aircraft(id);
            return;
        }
        // Up, or down to their hands.
        let level = if is_homing && away < DESCEND {
            HANDS
        } else {
            FLIGHT_LEVEL
        };
        a.altitude += (level - a.altitude).signum();
        // It flies any way it likes, whichever way it points; hovering, it
        // looks about.
        let speed = if away > THERE {
            let dir = direction(a.coord, to);
            a.facing.set(dir);
            a.body_facing.desired = dir;
            (away / 2).clamp(0x30, 0xFF)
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
        if let Some(team) = self.team_of_drone(id) {
            let ready = self.frame + REBUILD;
            let pilot = &mut self.infantry[team].pilot;
            *pilot = Pilot {
                ready,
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
            self.fly_drone(id, team, cell);
        }
    }

    /// The cell, or as far towards it as the drone goes.
    fn in_drones_reach(&self, home: Coordinate, cell: CellNumber) -> CellNumber {
        let to = cell_coord(cell);
        if distance(home, to) <= REACH {
            return cell;
        }
        let short = coord_cell(coord_move(
            home,
            direction(home, to),
            (REACH - 0x100) as u16,
        ));
        if self.bounds.contains(i32::from(short)) {
            short
        } else {
            coord_cell(home)
        }
    }

    /// Whether the player may send this drone to the cell.
    pub(crate) fn drone_may_go(&self, id: usize, cell: CellNumber) -> bool {
        self.bounds.contains(i32::from(cell))
            && self
                .team_of_drone(id)
                .is_some_and(|team| distance(self.infantry[team].coord, cell_coord(cell)) <= REACH)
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
        world.tick(&[Command::Select(TEAM), Command::Drone(cell)]);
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
        world.tick(&[Command::Select(TEAM), Command::Drone(HOME + 7)]);
        // They throw it first.
        assert!(world.aircraft.ids().is_empty());
        assert!(world.infantry[0].pilot.pose(0).is_some());
        run(&mut world, 200);
        let drone = world.infantry[0].pilot.drone.unwrap();
        assert_eq!(world.aircraft[drone].cell(), HOME + 7);
        assert_eq!(world.aircraft[drone].altitude, FLIGHT_LEVEL);
        assert!(world.player_knows(foe));
        // Somewhere else, and it's dark there again.
        world.tick(&[Command::Drone(HOME + 7 * 64)]);
        run(&mut world, 200);
        assert_eq!(world.aircraft[drone].cell(), HOME + 7 * 64);
        assert!(!world.player_knows(foe));
    }

    #[test]
    fn it_maps_the_shroud_without_fog() {
        let mut world = field("", Rules::default());
        let there = HOME + 12 + usize::from(SIGHT) as CellNumber - 1;
        let player = world.scenario.player;
        assert!(!world.cells[usize::from(there)].is_mapped(player));
        send(&mut world, HOME + 12);
        assert!(world.cells[usize::from(there)].is_mapped(player));
    }

    #[test]
    fn only_so_far() {
        let mut world = field("", Rules::default());
        world.tick(&[Command::Select(TEAM)]);
        assert_eq!(world.drone_sender(HOME + 14), Some(0));
        assert_eq!(world.drone_sender(HOME + 15), None);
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
        assert!((REACH - 0x200..=REACH).contains(&away), "{away}");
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
    fn kept_out_too_long_it_falls() {
        let mut world = field("", Rules::default());
        let drone = send(&mut world, HOME + 12);
        while world.infantry[0].pilot.drone.is_some() {
            let away = if world.frame % 100 < 50 { 12 } else { 13 };
            fly(&mut world, drone, HOME + away);
            assert!(world.frame < 2 * BATTERY);
        }
        // A new one to make, not a battery to change.
        assert!(world.infantry[0].pilot.ready > world.frame + SWAP);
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
                world.tick(&[Command::Select(TEAM), Command::Drone(HOME + 12)]);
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
        world.tick(&[Command::Select(TEAM), Command::Drone(HOME + 10)]);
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
