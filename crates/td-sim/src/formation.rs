//! Going together: part of attack-move (see [`crate::march`]), and nothing
//! the original had, where a Humvee gets there long before the tanks.
//!
//! Each of a group has its own place round where they're sent: tanks in
//! front, then other armed vehicles, then soldiers, and at the back those
//! who fight from afar or not at all ([`World::places`]). On the way they go
//! at the pace of the slowest, and one who's ahead of the others waits, so
//! they take up their places as they go. Whoever meets an enemy fights, and
//! the rest come up or wait for them.

use crate::coord::{cell_coord, coord_move, direction, distance};
use crate::dir::Dir;
use crate::fixed::fixed_to_cardinal;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::path::MoveType;
use crate::world::World;

/// One who is this much nearer to its place than the last is to theirs
/// slows down, and from [`AHEAD`] on waits until it's level again, in
/// leptons. Each other in the group allows it [`MORE`], as they go in a line
/// through a pass, where those in front mustn't stand in the way.
const LEVEL: i32 = 0x0100;
const AHEAD: i32 = 0x0280;
const MORE: i32 = 0x40;

/// Nobody waits for one who hasn't got nearer for so many ticks (2 seconds):
/// it may be stuck.
const STUCK: u32 = 2 * crate::logic::TICKS_PER_SECOND as u32;

/// Places are this far apart, in leptons: a cell and a half.
const APART: i32 = 0x0180;

/// As many soldiers to a place. (A cell holds five.)
const SQUAD: usize = 3;

/// How far from where they're sent a place may be, in cells.
const ROUND: i32 = 12;

/// One of a group that goes together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Formation {
    /// Whose order it was: the same for all of a group, with its house.
    pub group: u32,
    /// The pace it keeps to, in leptons a tick; 0 for its own.
    pub pace: u8,
    /// How near its place it has been, in leptons, and when it last got
    /// nearer.
    nearest: i32,
    since: u32,
    /// Standing until the others are level with it.
    pub is_waiting: bool,
}

impl Formation {
    pub(crate) fn new(group: u32, now: u32) -> Self {
        Self {
            group,
            pace: 0,
            nearest: i32::MAX,
            since: now,
            is_waiting: false,
        }
    }
}

impl World {
    /// How far back its place is: 0 for tanks, 1 for other armed vehicles, 2
    /// for soldiers, and 3 for who fights from afar or not at all.
    fn rank(&self, object: ObjectRef) -> u8 {
        let is_armed = self.is_armed(object);
        match object {
            ObjectRef::Infantry(i) => {
                if is_armed && self.infantry[i].class().name != "E3" {
                    2
                } else {
                    3
                }
            }
            ObjectRef::Unit(i) => {
                let class = self.units[i].class();
                if !is_armed || matches!(class.name, "ARTY" | "MSAM" | "MLRS") {
                    3
                } else if class.armor == td_data::ArmorType::Steel && !class.is_transporter {
                    0
                } else {
                    1
                }
            }
            _ => 3,
        }
    }

    /// Where each would stand, sent to `goal` as a group: in rows facing the
    /// way they go, the front one at `goal`, each in its rank (see
    /// [`World::rank`]) and on the side it's on now. All are places that can
    /// be walked to from `goal`.
    pub fn places(&self, group: &[ObjectRef], goal: CellNumber) -> Vec<(ObjectRef, CellNumber)> {
        if group.len() < 2 {
            return group.iter().map(|&o| (o, goal)).collect();
        }
        let split = |c| {
            (
                i64::from(crate::coord::coord_x(c)),
                i64::from(crate::coord::coord_y(c)),
            )
        };
        let at: Vec<(i64, i64)> = group
            .iter()
            .map(|&o| split(self.center_coord_of(o)))
            .collect();
        let n = group.len() as i64;
        let middle = (
            at.iter().map(|p| p.0).sum::<i64>() / n,
            at.iter().map(|p| p.1).sum::<i64>() / n,
        );
        let front = cell_coord(goal);
        let (x, y) = split(front);
        let way = (x - middle.0, y - middle.1);
        let from = crate::coord::xy_coord(middle.0 as u16, middle.1 as u16);
        let dir = direction(from, front);
        // Left to right, as they are now.
        let across = |i: usize| (at[i].1 - middle.1) * way.0 - (at[i].0 - middle.0) * way.1;
        let mut order: Vec<usize> = (0..group.len()).collect();
        order.sort_by_key(|&i| (self.rank(group[i]), across(i), i));

        // Soldiers of a rank share places.
        let mut squads: Vec<(u8, Vec<ObjectRef>)> = Vec::new();
        for i in order {
            let (object, rank) = (group[i], self.rank(group[i]));
            let is_soldier = |o: &ObjectRef| matches!(o, ObjectRef::Infantry(_));
            match squads.last_mut() {
                Some((r, squad))
                    if *r == rank
                        && squad.len() < SQUAD
                        && is_soldier(&object)
                        && squad.iter().all(is_soldier) =>
                {
                    squad.push(object);
                }
                _ => squads.push((rank, vec![object])),
            }
        }
        // About three times as wide as deep.
        let width = ((squads.len() * 3) as u32).isqrt().max(3) as usize;
        let mut free = self.ground_round(group, goal);
        let mut places = Vec::new();
        let mut row = 0;
        for rank in squads.chunk_by(|a, b| a.0 == b.0) {
            for line in rank.chunks(width) {
                for (n, (_, squad)) in line.iter().enumerate() {
                    let side = (2 * n as i32 + 1 - line.len() as i32) * APART / 2;
                    let turn: Dir = if side < 0 { 192 } else { 64 };
                    let back = coord_move(front, dir.wrapping_add(128), (row * APART) as u16);
                    let spot = coord_move(back, dir.wrapping_add(turn), side.unsigned_abs() as u16);
                    let nearest = free
                        .iter()
                        .enumerate()
                        .filter(|&(_, &c)| {
                            self.can_enter_cell(squad[0], i32::from(c)) != MoveType::No
                        })
                        .min_by_key(|&(n, &c)| (distance(cell_coord(c), spot), n))
                        .map(|(n, _)| n);
                    let cell = nearest.map_or(goal, |n| free.remove(n));
                    places.extend(squad.iter().map(|&o| (o, cell)));
                }
                row += 1;
            }
        }
        places
    }

    /// The ground round `goal` that can be walked to from there, by the
    /// group's vehicles if it has any, nearest first.
    pub(crate) fn ground_round(&self, group: &[ObjectRef], goal: CellNumber) -> Vec<CellNumber> {
        let walker = group
            .iter()
            .find(|o| matches!(o, ObjectRef::Unit(_)))
            .unwrap_or(&group[0]);
        let mut found = vec![goal];
        let mut next = 0;
        while let Some(&cell) = found.get(next) {
            next += 1;
            for step in [-64, 1, 64, -1] {
                let to = i32::from(cell) + step;
                let (dx, dy) = (
                    to % 64 - i32::from(goal % 64),
                    to / 64 - i32::from(goal / 64),
                );
                if self.bounds.contains(to)
                    && dx.abs().max(dy.abs()) <= ROUND
                    && !found.contains(&(to as CellNumber))
                    && self.can_enter_cell(*walker, to) != MoveType::No
                {
                    found.push(to as CellNumber);
                }
            }
        }
        found
    }

    /// Sends `house`'s off to fight their way to `goal`: each to a place of
    /// its own, and `together` as a group, at one pace. Those who can't
    /// aren't sent.
    pub fn send_fighting(
        &mut self,
        house: crate::house::House,
        group: &[ObjectRef],
        goal: CellNumber,
        together: bool,
    ) {
        self.send_group(house, group, goal, together.then_some(self.frame));
    }

    fn send_group(
        &mut self,
        house: crate::house::House,
        group: &[ObjectRef],
        goal: CellNumber,
        number: Option<u32>,
    ) {
        let group: Vec<ObjectRef> = group
            .iter()
            .copied()
            .filter(|&o| self.can_march(o) && self.owner_of(o) == Some(house))
            .collect();
        let formation = number.filter(|_| group.len() > 1);
        for (whom, cell) in self.places(&group, goal) {
            self.queue_event(crate::command::Event::March {
                whom,
                cell,
                formation,
            });
        }
    }

    /// Sends several groups off at once, each in a formation of its own.
    pub fn send_groups(
        &mut self,
        house: crate::house::House,
        groups: &[(CellNumber, Vec<ObjectRef>)],
    ) {
        for (n, (goal, group)) in groups.iter().enumerate() {
            // (A number no other order's group has.)
            let number = self.frame.wrapping_sub((n as u32) << 28);
            self.send_group(house, group, *goal, Some(number));
        }
    }

    /// One of a group is on its way to its place, or `is_fighting`: whether
    /// it should wait where it is for the others. Sets its pace.
    pub(crate) fn keep_together(&mut self, me: ObjectRef, is_fighting: bool) -> bool {
        let Some(mut mine) = self.foot(me).formation else {
            return false;
        };
        let now = self.frame;
        let Some(left) = self.left_to_go(me) else {
            return false;
        };
        if left < mine.nearest.saturating_sub(0x40) || mine.is_waiting || is_fighting {
            mine.nearest = left.min(mine.nearest);
            mine.since = now;
        }
        let house = self.owner_of(me);
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        let vehicles = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let (mut last, mut first, mut pace) = (0, left, self.own_pace(me));
        let mut more = 0;
        for o in soldiers.chain(vehicles).filter(|&o| o != me) {
            let Some(theirs) = self.foot(o).formation else {
                continue;
            };
            if theirs.group != mine.group
                || self.owner_of(o) != house
                || self.strength_of(o) <= 0
                || self.in_limbo(o)
                || now.saturating_sub(theirs.since) > STUCK
            {
                continue;
            }
            if let Some(left) = self.left_to_go(o) {
                more += MORE;
                last = last.max(left);
                first = first.min(left);
                pace = pace.min(self.own_pace(o));
            }
        }
        let ahead = last - left;
        mine.is_waiting =
            !is_fighting && ahead > if mine.is_waiting { LEVEL } else { AHEAD } + more;
        mine.pace = if is_fighting || left > first + LEVEL {
            // Whoever is behind catches up.
            0
        } else if ahead > LEVEL + more {
            (pace * 3 / 4).max(1)
        } else {
            // (A little over the slowest's, which never quite keeps to its
            // own.)
            pace + 1
        };
        let waits = mine.is_waiting;
        self.foot_mut(me).formation = Some(mine);
        waits
    }

    /// How far it still is from its place, if it's going to one.
    fn left_to_go(&self, object: ObjectRef) -> Option<i32> {
        let goal = self.foot(object).march?;
        Some(distance(self.center_coord_of(object), cell_coord(goal)))
    }

    /// How fast it goes on the ground it's on, in leptons a tick.
    fn own_pace(&self, object: ObjectRef) -> u8 {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].class().max_speed,
            ObjectRef::Unit(i) => {
                let unit = &self.units[i];
                let class = unit.class();
                let ground = self.cells[usize::from(unit.cell())].land;
                let mut speed = u32::from(ground.speed(class.speed));
                if i32::from(class.strength >> 1) > i32::from(unit.strength) {
                    speed -= speed >> 2;
                }
                fixed_to_cardinal(u32::from(class.max_speed), speed).max(1) as u8
            }
            _ => u8::MAX,
        }
    }
}

impl crate::foot::Foot {
    /// How far it goes this tick, of the `most` it can: a group's pace.
    pub(crate) fn kept_pace(&self, most: u32) -> u32 {
        match self.formation {
            Some(f) if f.pace != 0 => most.min(u32::from(f.pace)),
            _ => most,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, Event};
    use td_data::Theater;
    use td_formats::Profile;

    /// A Mammoth, a Humvee, an artillery piece and three riflemen of GDI's,
    /// the Humvee in front, with nobody about.
    fn column() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[Map]\r\nX=1\r\nY=1\r\nWidth=62\r\nHeight=62\r\n\
              [UNITS]\r\n0=GoodGuy,HTNK,256,1286,64,Guard,None\r\n\
              1=GoodGuy,JEEP,256,1290,64,Guard,None\r\n\
              2=GoodGuy,ARTY,256,1350,64,Guard,None\r\n\
              [INFANTRY]\r\n0=GoodGuy,E1,256,1351,0,Guard,64,None\r\n\
              1=GoodGuy,E1,256,1351,1,Guard,64,None\r\n\
              2=GoodGuy,E1,256,1351,2,Guard,64,None\r\n",
        );
        let mut world = World::for_scenario("COLUMN", &ini, Theater::Temperate);
        world.bounds = crate::map::MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world
    }

    fn all(world: &World) -> Vec<ObjectRef> {
        let vehicles = world.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let soldiers = world.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        vehicles.chain(soldiers).collect()
    }

    const GOAL: CellNumber = 20 * 64 + 45;

    fn x(world: &World, object: ObjectRef) -> i32 {
        i32::from(crate::coord::coord_x(world.center_coord_of(object)))
    }

    /// How far apart first and last are after so many ticks, in cells.
    fn strung_out(command: Command, ticks: u32) -> i32 {
        let mut world = column();
        let group = all(&world);
        let mut orders: Vec<Command> = group.iter().map(|&o| Command::Select(o)).collect();
        orders.push(command);
        world.tick(&orders);
        for _ in 0..ticks {
            world.tick(&[]);
        }
        let at = || group.iter().map(|&o| x(&world, o));
        (at().max().unwrap() - at().min().unwrap()) / 256
    }

    #[test]
    fn they_go_at_one_pace() {
        let apart = strung_out(Command::March(GOAL), 300);
        let together = strung_out(Command::Form(GOAL), 300);
        assert!(apart >= 10, "each at its own pace: {apart}");
        assert!(together <= 7, "together: {together}");
    }

    #[test]
    fn they_arrive_tanks_in_front() {
        let mut world = column();
        let group = all(&world);
        let mut orders: Vec<Command> = group.iter().map(|&o| Command::Select(o)).collect();
        orders.push(Command::Form(GOAL));
        world.tick(&orders);
        for _ in 0..3000 {
            world.tick(&[]);
        }
        for &o in &group {
            assert_eq!(world.foot(o).march, None, "{o:?} is there");
            assert_eq!(world.foot(o).formation, None);
        }
        let at: Vec<i32> = group.iter().map(|&o| x(&world, o)).collect();
        assert!(at[0] > at[1], "the tank is ahead of the Humvee: {at:?}");
        assert!(
            at[1] > at[3] && at[3] > at[2],
            "then soldiers, then artillery: {at:?}"
        );
    }

    #[test]
    fn places_are_apart_and_another_order_breaks_it_up() {
        let mut world = column();
        let group = all(&world);
        let places = world.places(&group, GOAL);
        let cells: std::collections::BTreeSet<_> = places.iter().map(|p| p.1).collect();
        // (The three riflemen share one.)
        assert_eq!((places.len(), cells.len()), (6, 4));
        world.send_fighting(crate::house::House::Good, &group, GOAL, true);
        world.tick(&[]);
        world.tick(&[]);
        assert!(world.foot(group[0]).formation.is_some());
        world.queue_event(Event::Idle(group[0]));
        world.tick(&[]);
        world.tick(&[]);
        assert!(world.foot(group[0]).formation.is_none());
    }
}
