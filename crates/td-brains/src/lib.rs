//! Commanders for the computer's side (or anyone's): brains.
//!
//! A brain gets a [`Report`] of what its side knows, once a second, and
//! gives orders to its own soldiers and vehicles. It never gets at the game
//! itself, so it can't know more than a player in its place would. It has
//! no dice and no clock of its own: the same reports always get the same
//! orders, so a battle can be fought again exactly (which multiplayer needs
//! too). Hence, as in td-sim, whole numbers only.
//!
//! What sets one brain apart from another is its [`Doctrine`]: a few numbers
//! that say who goes first, how close they stay, what happens on contact.
//! So a new one is a line in [`ALL`], and the numbers can be tuned by
//! playing doctrines against each other: `td-headless brains`.
#![deny(clippy::float_arithmetic)]

pub mod battle;

use td_sim::house::House;
use td_sim::layer::ObjectRef;
use td_sim::map::CellNumber;
use td_sim::report::{Entry, Order, Own, Report};
use td_sim::world::World;

/// How often a brain thinks, in ticks: once a second.
pub const THINKS: u32 = 15;

/// How long a brain remembers an enemy it saw, in ticks.
const REMEMBERS: u32 = 20 * 15;

/// An enemy this near, in cells, is one to fight now: a little further than
/// anything on the ground reaches. One further off is somewhere to go.
const CONTACT: i32 = 14;

/// An order to go where it's already going isn't given again, unless the
/// place is further off than this, in cells.
const CLOSE_ENOUGH: i32 = 1;

/// A group in formation is sent on when the enemy is further than this from
/// where it's going, in cells.
const FORMS_ANEW: i32 = 4;

/// How a brain fights. Distances are in cells, times in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Doctrine {
    pub name: &'static str,
    pub about: &'static str,
    /// Everyone hunts by themselves: the original computer's order, and
    /// nothing below counts.
    pub hunts: bool,
    /// How far ahead of their middle the force is sent each time: what's
    /// faster waits there for the rest. 0: each goes at its own pace.
    pub bound: i32,
    /// Sent off once, in formation, instead of by bounds.
    pub forms: bool,
    /// How far ahead of the rest the scouts go: soldiers, and what's fast.
    pub scouts_ahead: i32,
    /// Where each stops short of a known enemy, in percent of its weapon's
    /// reach. 0: right up to it.
    pub standoff: i32,
    /// How many in a hundred go round the side, by cost: vehicles that pierce
    /// armour, the fastest first; or if they line up, some of each kind.
    pub flankers: i32,
    /// How far to the side they go.
    pub wide: i32,
    /// In formation: those who go round the side and the rest first line up
    /// this far from the enemy, and then go in together. 0: they don't.
    pub lines_up: i32,
    /// How long it stands and lets the enemy come.
    pub waits: u32,
    /// Those weaker than this (in percent) draw back behind the rest.
    pub withdraws: i32,
}

/// Goes straight there, each at its own pace.
const PLAIN: Doctrine = Doctrine {
    name: "March",
    about: "everyone goes there fighting, each at its own pace",
    hunts: false,
    bound: 0,
    forms: false,
    scouts_ahead: 0,
    standoff: 0,
    flankers: 0,
    wide: 0,
    lines_up: 0,
    waits: 0,
    withdraws: 0,
};

/// Every doctrine there is.
pub const ALL: [Doctrine; 10] = [
    Doctrine {
        name: "Hunt",
        about: "the original computer's order: everyone after the enemy by themselves",
        hunts: true,
        ..PLAIN
    },
    PLAIN,
    Doctrine {
        name: "Together",
        about: "stays together, and fights from as far as it can reach",
        bound: 4,
        standoff: 80,
        ..PLAIN
    },
    Doctrine {
        name: "Scouts",
        about: "soldiers and fast vehicles go ahead, the heavy ones behind them",
        bound: 4,
        scouts_ahead: 4,
        standoff: 80,
        ..PLAIN
    },
    Doctrine {
        name: "Flank",
        about: "most pin the enemy from the front, the fastest go round the side",
        bound: 4,
        standoff: 80,
        flankers: 35,
        wide: 9,
        ..PLAIN
    },
    Doctrine {
        name: "Ambush",
        about: "stands for a minute and a half and lets them come, then goes together",
        bound: 4,
        standoff: 80,
        waits: 90,
        ..PLAIN
    },
    Doctrine {
        name: "Careful",
        about: "as Together, but the badly hurt draw back",
        bound: 4,
        standoff: 80,
        withdraws: 35,
        ..PLAIN
    },
    Doctrine {
        name: "Formation",
        about: "everyone goes there in formation, at one pace, tanks in front",
        forms: true,
        ..PLAIN
    },
    Doctrine {
        name: "Pincer",
        about: "two formations, half of each kind in front and half at the side, at once",
        forms: true,
        flankers: 50,
        wide: 12,
        lines_up: 12,
        ..PLAIN
    },
    Doctrine {
        name: "Trap",
        about: "stands for a minute and a half and lets them come, then goes as Pincer",
        forms: true,
        flankers: 50,
        wide: 12,
        lines_up: 12,
        waits: 90,
        ..PLAIN
    },
];

/// Stands on guard for the whole battle: someone to attack.
pub const DUG_IN: Doctrine = Doctrine {
    name: "Dug in",
    about: "stays on guard where it is",
    waits: u32::MAX / THINKS,
    ..PLAIN
};

/// They line up for no longer than this, in ticks: a minute and a half.
const LINES_UP: u32 = 90 * 15;

/// How far a group in formation has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Going to where they line up, since then, for an enemy there.
    LiningUp { since: u32, goal: (i32, i32) },
    /// Going in.
    In,
}

/// The doctrine of that name.
pub fn named(name: &str) -> Option<Doctrine> {
    let mut all = ALL.into_iter().chain([DUG_IN]);
    all.find(|d| d.name.eq_ignore_ascii_case(name))
}

/// An enemy it has seen.
#[derive(Debug, Clone, Copy)]
struct Sighting {
    entry: Entry,
    time: u32,
}

/// What it last told one of its own.
#[derive(Debug, Clone, Copy)]
struct Told {
    object: ObjectRef,
    order: Order,
}

/// One of its own's place among the rest, kept for the whole battle.
#[derive(Debug, Clone, Copy)]
struct Place {
    object: ObjectRef,
    /// How far to the side of the middle, in cells.
    side: i32,
    flanks: bool,
}

/// A commander.
#[derive(Debug, Clone)]
pub struct Brain {
    doctrine: Doctrine,
    /// Where it expects the enemy.
    goal: (i32, i32),
    places: Vec<Place>,
    sightings: Vec<Sighting>,
    told: Vec<Told>,
    /// Which corner of the map it looks in next, having found nobody.
    looked: usize,
    is_searching: bool,
    stage: Option<Stage>,
}

impl Brain {
    /// A commander who expects the enemy round the cell `goal`.
    pub fn new(doctrine: Doctrine, goal: (i32, i32)) -> Self {
        Self {
            doctrine,
            goal,
            places: Vec::new(),
            sightings: Vec::new(),
            told: Vec::new(),
            looked: 0,
            is_searching: false,
            stage: None,
        }
    }

    pub fn doctrine(&self) -> &Doctrine {
        &self.doctrine
    }

    /// What each of its own was last told.
    pub fn orders(&self) -> impl Iterator<Item = (ObjectRef, Order)> + '_ {
        self.told.iter().map(|t| (t.object, t.order))
    }

    /// Thinks, if it's time, and gives its orders.
    pub fn command(&mut self, world: &mut World, house: House) {
        if !world.frame.is_multiple_of(THINKS) {
            return;
        }
        // Those who go to the same place are a group, but whoever comes in
        // from the side is one apart.
        let mut sides: Vec<bool> = Vec::new();
        let mut together: Vec<(CellNumber, Vec<ObjectRef>)> = Vec::new();
        for (object, order) in self.think(&world.report(house)) {
            if let Order::Form(cell) = order {
                let side = self.places.iter().any(|p| p.object == object && p.flanks);
                let group = (0..sides.len()).find(|&i| together[i].0 == cell && sides[i] == side);
                if let Some(i) = group {
                    together[i].1.push(object);
                } else {
                    sides.push(side);
                    together.push((cell, vec![object]));
                }
            } else {
                world.give(house, object, order);
            }
        }
        world.send_groups(house, &together);
    }

    /// Its orders, given what its side knows: only those that are new.
    pub fn think(&mut self, report: &Report) -> Vec<(ObjectRef, Order)> {
        self.remember(report);
        self.told
            .retain(|t| report.own.iter().any(|o| o.entry.object == t.object));
        if report.own.is_empty() {
            return Vec::new();
        }
        if self.doctrine.hunts {
            let all = report.own.iter().map(|o| (o.entry.object, Order::Hunt));
            return all.filter_map(|(o, order)| self.tell(o, order)).collect();
        }
        let middle = middle(report.own.iter().map(|o| o.entry));
        let enemy = self.nearest_group(middle);
        if report.time < self.doctrine.waits * 15 {
            // Let them come: everyone on guard, where they are, and helping
            // each other.
            let all = report.own.iter().map(|o| (o.entry.object, Order::Post));
            return all.filter_map(|(o, order)| self.tell(o, order)).collect();
        }
        let goal = enemy.unwrap_or_else(|| self.search(report, middle));
        if self.doctrine.lines_up > 0
            && let Some(orders) = self.pincer(report, middle, goal)
        {
            return orders;
        }
        if self.doctrine.forms {
            // All again if the place has changed, so that they stay a group.
            let cell = cell_in(report, goal);
            let at = |c: CellNumber| (i32::from(c % 64), i32::from(c / 64));
            let is_new = !self.told.iter().any(
                |t| matches!(t.order, Order::Form(to) if apart(at(to), at(cell)) <= FORMS_ANEW),
            );
            if !is_new {
                return Vec::new();
            }
            self.told.clear();
            let all = report
                .own
                .iter()
                .map(|o| (o.entry.object, Order::Form(cell)));
            return all.filter_map(|(o, order)| self.tell(o, order)).collect();
        }
        let contact = enemy.is_some() && apart(middle, goal) <= CONTACT;
        let ahead = Way::new(middle, goal);
        if self.places.is_empty() {
            self.places = places(&self.doctrine, report, &ahead);
        }
        let mut orders = Vec::new();
        for own in &report.own {
            let (to, fights) = self.place_for(own, middle, goal, contact, &ahead);
            let cell = cell_in(report, to);
            let order = if !fights {
                Order::Move(cell)
            } else {
                Order::March(cell)
            };
            orders.extend(self.tell(own.entry.object, order));
        }
        orders
    }

    /// Lines up in front of the enemy and at its side, and then goes in from
    /// both. `None` once it's just a formation: in contact, or with nobody to
    /// go round.
    fn pincer(
        &mut self,
        report: &Report,
        middle: (i32, i32),
        goal: (i32, i32),
    ) -> Option<Vec<(ObjectRef, Order)>> {
        let d = self.doctrine;
        if self.places.is_empty() {
            self.places = places(&d, report, &Way::new(middle, goal));
        }
        let flanks = |o: &Own| {
            let place = self.places.iter().find(|p| p.object == o.entry.object);
            place.filter(|p| p.flanks).map(|p| p.side)
        };
        let side = report.own.iter().find_map(flanks)?;
        let (round, front): (Vec<&Own>, Vec<&Own>) =
            report.own.iter().partition(|o| flanks(o).is_some());
        if front.is_empty() {
            return None;
        }
        let at = |group: &[&Own]| self::middle(group.iter().map(|o| o.entry));
        let (front_at, round_at) = (at(&front), at(&round));
        let (since, was) = match self.stage {
            Some(Stage::In) => return None,
            Some(Stage::LiningUp { since, goal }) => (since, goal),
            None => (report.time, goal),
        };
        let ahead = Way::new(front_at, was);
        let wide = if side < 0 { -d.wide } else { d.wide };
        let lines = [
            (ahead.from(was, -d.lines_up, 0), &front, front_at),
            (ahead.from(was, 0, wide), &round, round_at),
        ];
        let met = report.own.iter().any(|o| o.is_fighting)
            || apart(front_at, goal).min(apart(round_at, goal)) < d.lines_up - 3;
        let ready = lines.iter().all(|(to, _, at)| apart(*to, *at) <= 4);
        if met || ready || report.time - since > LINES_UP {
            self.stage = Some(Stage::In);
            self.told.clear();
            return None;
        }
        let is_new = self.stage.is_none() || apart(was, goal) > FORMS_ANEW;
        if !is_new {
            return Some(Vec::new());
        }
        let ahead = Way::new(front_at, goal);
        let orders = [
            (ahead.from(goal, -d.lines_up, 0), front),
            (ahead.from(goal, 0, wide), round),
        ];
        self.stage = Some(Stage::LiningUp { since, goal });
        self.told.clear();
        let mut out = Vec::new();
        for (to, group) in orders {
            let order = Order::Form(cell_in(report, to));
            out.extend(group.into_iter().map(|o| (o.entry.object, order)));
        }
        Some(
            out.into_iter()
                .filter_map(|(o, order)| self.tell(o, order))
                .collect(),
        )
    }

    /// Where one of its own should be, and whether it fights on the way.
    fn place_for(
        &self,
        own: &Own,
        middle: (i32, i32),
        goal: (i32, i32),
        contact: bool,
        ahead: &Way,
    ) -> ((i32, i32), bool) {
        let d = &self.doctrine;
        let me = own.entry;
        let place = self.places.iter().find(|p| p.object == me.object);
        let (side, flanks) = place.map_or((0, false), |p| (p.side, p.flanks));
        if me.health < d.withdraws {
            return (ahead.from(middle, -8, side), false);
        }
        let left = apart(middle, goal);
        if flanks {
            // Out to the side, along past everyone without stopping, and in
            // from there.
            let wide = if side < 0 { -d.wide } else { d.wide };
            let along = ahead.along(middle, (me.x, me.y));
            let out = ahead.across(middle, (me.x, me.y));
            return if along >= left - 3 {
                (goal, true)
            } else if (out - wide).abs() > 3 && left - along > d.wide {
                (ahead.from((me.x, me.y), 2, wide - out), false)
            } else if contact {
                (ahead.from(middle, left, wide), false)
            } else {
                // (Not before the rest are there to pin them.)
                (ahead.from(middle, d.bound.min(left), wide), false)
            };
        }
        if contact {
            // In reach of the enemy, and no nearer than it needs to be.
            let off = me.reach * d.standoff / 100 / 256;
            // Closer together the nearer they get, to bear on one place.
            return (ahead.from(goal, -off, side * 2 / 3), true);
        }
        if d.bound == 0 {
            return (ahead.from(goal, 0, side), true);
        }
        let lead = if is_scout(&me) { d.scouts_ahead } else { 0 };
        (ahead.from(middle, d.bound.min(left) + lead, side), true)
    }

    /// Gives an order, unless it's the same as before (or as good as).
    fn tell(&mut self, object: ObjectRef, order: Order) -> Option<(ObjectRef, Order)> {
        let Some(told) = self.told.iter_mut().find(|t| t.object == object) else {
            self.told.push(Told { object, order });
            return Some((object, order));
        };
        let same = match (told.order, order) {
            (Order::March(a), Order::March(b)) | (Order::Move(a), Order::Move(b)) => {
                let at = |c: u16| (i32::from(c % 64), i32::from(c / 64));
                apart(at(a), at(b)) <= CLOSE_ENOUGH
            }
            (a, b) => a == b,
        };
        if same {
            return None;
        }
        told.order = order;
        Some((object, order))
    }

    /// Notes whom it sees, and forgets those it hasn't seen for long, or who
    /// aren't where it thought.
    fn remember(&mut self, report: &Report) {
        let now = report.time;
        self.sightings.retain(|s| {
            let seen = report.seen.iter().any(|e| e.object == s.entry.object);
            let there = (s.entry.x, s.entry.y);
            let gone = report
                .own
                .iter()
                .any(|o| apart((o.entry.x, o.entry.y), there) <= 2);
            !seen && !gone && now.saturating_sub(s.time) < REMEMBERS
        });
        for &entry in &report.seen {
            self.sightings.push(Sighting { entry, time: now });
        }
        if !self.sightings.is_empty() {
            self.is_searching = false;
        }
    }

    /// The middle of the enemies round the one nearest to `from`.
    fn nearest_group(&self, from: (i32, i32)) -> Option<(i32, i32)> {
        let at = |s: &Sighting| (s.entry.x, s.entry.y);
        let nearest = self.sightings.iter().min_by_key(|s| apart(at(s), from))?;
        let group = self
            .sightings
            .iter()
            .filter(|s| apart(at(s), at(nearest)) <= 6);
        Some(middle(group.map(|s| s.entry)))
    }

    /// Where to look, knowing of no enemy: where they're expected, and then
    /// round the map.
    fn search(&mut self, report: &Report, from: (i32, i32)) -> (i32, i32) {
        let part = |n: i32, d: i32| {
            (
                report.x + report.width * n / d,
                report.y + report.height * n / d,
            )
        };
        let ((x1, y1), (x2, y2), (x3, y3)) = (part(1, 5), part(1, 2), part(4, 5));
        let round = [
            (x2, y2),
            (x1, y1),
            (x3, y1),
            (x3, y3),
            (x1, y3),
            (x1, y2),
            (x3, y2),
        ];
        let goal = if self.is_searching {
            round[self.looked % round.len()]
        } else {
            self.goal
        };
        if apart(from, goal) > 3 {
            return goal;
        }
        if self.is_searching {
            self.looked += 1;
        }
        self.is_searching = true;
        round[self.looked % round.len()]
    }
}

/// Soldiers, and vehicles faster than a tank.
fn is_scout(e: &Entry) -> bool {
    e.is_soldier() || e.speed >= 30
}

/// Who goes where in the line, and who goes round the side.
fn places(doctrine: &Doctrine, report: &Report, ahead: &Way) -> Vec<Place> {
    let middle = middle(report.own.iter().map(|o| o.entry));
    let mut places: Vec<Place> = report
        .own
        .iter()
        .map(|o| Place {
            object: o.entry.object,
            side: ahead.across(middle, (o.entry.x, o.entry.y)).clamp(-8, 8),
            flanks: false,
        })
        .collect();
    let all: i32 = report.own.iter().map(|o| o.entry.cost).sum();
    let cost = |i: usize| report.own[i].entry.cost;
    let mut chosen = Vec::new();
    if doctrine.lines_up > 0 {
        // Some of each kind, so that each group can fight alone: the dearest
        // first, each to whichever is short of its share.
        let mut order: Vec<usize> = (0..places.len()).collect();
        order.sort_by_key(|&i| (-cost(i), report.own[i].entry.name, i));
        let (mut sent, mut so_far) = (0, 0);
        for i in order {
            so_far += cost(i);
            if (sent + cost(i)) * 100 <= so_far * doctrine.flankers {
                sent += cost(i);
                chosen.push(i);
            }
        }
    } else {
        let fit = |e: &Entry| e.pierces && !e.is_soldier();
        let mut fastest: Vec<usize> = (0..places.len())
            .filter(|&i| fit(&report.own[i].entry))
            .collect();
        fastest.sort_by_key(|&i| (-report.own[i].entry.speed, i));
        let mut left = all * doctrine.flankers / 100;
        for i in fastest {
            if cost(i) <= left {
                left -= cost(i);
                chosen.push(i);
            }
        }
    }
    // All round the same side, which is the one most of them are on.
    let sum: i32 = chosen.iter().map(|&i| places[i].side).sum();
    for i in chosen {
        let side = places[i].side.abs().max(1);
        places[i].side = if sum < 0 { -side } else { side };
        places[i].flanks = true;
    }
    places
}

/// The way from one cell to another, as a direction in 256ths of a cell.
#[derive(Debug, Clone, Copy)]
struct Way {
    x: i32,
    y: i32,
}

impl Way {
    fn new(from: (i32, i32), to: (i32, i32)) -> Self {
        let (x, y) = (to.0 - from.0, to.1 - from.1);
        let length = ((x * x + y * y) * 256 * 256).unsigned_abs().isqrt() as i32;
        if length == 0 {
            return Self { x: 256, y: 0 };
        }
        Self {
            x: x * 256 * 256 / length,
            y: y * 256 * 256 / length,
        }
    }

    /// The cell that far along, and that far to the right, of `from`.
    fn from(&self, from: (i32, i32), along: i32, across: i32) -> (i32, i32) {
        let round = |n: i32| (n + 128).div_euclid(256);
        (
            from.0 + round(self.x * along - self.y * across),
            from.1 + round(self.y * along + self.x * across),
        )
    }

    fn along(&self, from: (i32, i32), to: (i32, i32)) -> i32 {
        ((to.0 - from.0) * self.x + (to.1 - from.1) * self.y) / 256
    }

    fn across(&self, from: (i32, i32), to: (i32, i32)) -> i32 {
        ((to.1 - from.1) * self.x - (to.0 - from.0) * self.y) / 256
    }
}

/// Cells from one to the other, near enough, as the original measures.
fn apart(a: (i32, i32), b: (i32, i32)) -> i32 {
    let (x, y) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
    x.max(y) + x.min(y) / 2
}

fn middle(entries: impl Iterator<Item = Entry>) -> (i32, i32) {
    let (mut x, mut y, mut n) = (0, 0, 0);
    for e in entries {
        (x, y, n) = (x + e.x, y + e.y, n + 1);
    }
    (x / n.max(1), y / n.max(1))
}

/// The nearest playable cell.
fn cell_in(report: &Report, (x, y): (i32, i32)) -> u16 {
    let x = x.clamp(report.x, report.x + report.width - 1);
    let y = y.clamp(report.y, report.y + report.height - 1);
    (y * 64 + x) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: usize, name: &'static str, x: i32, y: i32) -> Entry {
        let soldier = name.starts_with('E');
        Entry {
            object: if soldier {
                ObjectRef::Infantry(id)
            } else {
                ObjectRef::Unit(id)
            },
            name,
            x,
            y,
            health: 100,
            reach: 5 * 256,
            pierces: name != "JEEP",
            cost: 500,
            speed: if soldier { 8 } else { 18 },
        }
    }

    fn report(own: &[Entry], seen: &[Entry], time: u32) -> Report {
        Report {
            time,
            x: 1,
            y: 1,
            width: 62,
            height: 62,
            own: own
                .iter()
                .map(|&entry| Own {
                    entry,
                    is_moving: false,
                    is_fighting: false,
                    is_held: false,
                })
                .collect(),
            seen: seen.to_vec(),
        }
    }

    fn column(order: Order) -> i32 {
        match order {
            Order::March(c) | Order::Move(c) => i32::from(c % 64),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_way_there_and_back() {
        let way = Way::new((10, 10), (10, 30));
        assert_eq!(way.from((10, 10), 5, 0), (10, 15));
        assert_eq!(way.from((10, 10), 5, 3), (7, 15));
        assert_eq!(way.across((10, 10), (7, 15)), 3);
        assert_eq!(way.along((10, 10), (7, 15)), 5);
    }

    #[test]
    fn scouts_go_ahead_of_the_tank() {
        let own = [entry(0, "MTNK", 10, 30), entry(0, "E1", 10, 32)];
        let mut brain = Brain::new(named("Scouts").unwrap(), (50, 31));
        let orders = brain.think(&report(&own, &[], 0));
        assert_eq!(orders.len(), 2);
        assert_eq!(column(orders[1].1) - column(orders[0].1), 4);
    }

    #[test]
    fn it_stops_where_its_guns_reach() {
        let own = [entry(0, "MTNK", 10, 30)];
        let mut brain = Brain::new(named("Together").unwrap(), (50, 30));
        let orders = brain.think(&report(&own, &[entry(1, "LTNK", 22, 30)], 0));
        assert_eq!(column(orders[0].1), 18);
    }

    #[test]
    fn it_stays_together_until_the_enemy_is_near() {
        // Seen from afar, as by day, isn't met.
        let own = [entry(0, "MTNK", 10, 30), entry(1, "MTNK", 10, 32)];
        let mut brain = Brain::new(named("Together").unwrap(), (50, 30));
        let orders = brain.think(&report(&own, &[entry(2, "LTNK", 50, 31)], 0));
        assert_eq!(column(orders[0].1), 14);
    }

    #[test]
    fn flankers_go_wide_without_stopping() {
        let mut fast = entry(1, "BIKE", 10, 32);
        fast.speed = 40;
        let own = [entry(0, "MTNK", 10, 30), entry(2, "MTNK", 10, 28), fast];
        let mut brain = Brain::new(named("Flank").unwrap(), (50, 30));
        let orders = brain.think(&report(&own, &[], 0));
        assert!(matches!(orders[0].1, Order::March(_)));
        assert!(matches!(orders[2].1, Order::Move(c) if c / 64 > 36));
    }

    #[test]
    fn it_does_not_repeat_itself() {
        let own = [entry(0, "MTNK", 10, 30)];
        for doctrine in ALL {
            let mut brain = Brain::new(doctrine, (50, 30));
            assert_eq!(brain.think(&report(&own, &[], 0)).len(), 1);
            assert_eq!(
                brain.think(&report(&own, &[], 15)).len(),
                0,
                "{}",
                doctrine.name
            );
        }
    }

    #[test]
    fn a_pincer_lines_up_in_front_and_at_the_side_and_then_goes_in() {
        let foe = [entry(9, "LTNK", 50, 30)];
        let mut brain = Brain::new(named("Pincer").unwrap(), (50, 30));
        let kinds = ["MTNK", "MTNK", "JEEP", "JEEP"];
        let own = |at: [(i32, i32); 4]| {
            let one = |(i, (x, y)): (usize, (i32, i32))| entry(i, kinds[i], x, y);
            at.into_iter().enumerate().map(one).collect::<Vec<_>>()
        };
        let start = own([(10, 29), (10, 31), (10, 30), (10, 32)]);
        let orders = brain.think(&report(&start, &foe, 0));
        let to = |object| {
            let order = orders.iter().find(|o| o.0 == object);
            match order.expect("an order for each").1 {
                Order::Form(c) => (i32::from(c % 64), i32::from(c / 64)),
                other => panic!("{other:?}"),
            }
        };
        let to = [0, 1, 2, 3].map(|i| to(ObjectRef::Unit(i)));
        // One tank and one Humvee each way.
        let in_front = |p: &(i32, i32)| (p.0 - 38).abs() <= 1 && (p.1 - 30).abs() <= 1;
        let at_side = |p: &(i32, i32)| (p.0 - 50).abs() <= 1 && (p.1 - 30).abs() >= 11;
        for pair in to.chunks(2) {
            assert_eq!(pair.iter().filter(|p| in_front(p)).count(), 1, "{to:?}");
            assert_eq!(pair.iter().filter(|p| at_side(p)).count(), 1, "{to:?}");
        }
        // Not before both halves are there.
        let mut half = to;
        half[if in_front(&to[0]) { 1 } else { 0 }] = (10, 30);
        half[if in_front(&to[2]) { 3 } else { 2 }] = (10, 30);
        assert!(brain.think(&report(&own(half), &foe, 15)).is_empty());
        let orders = brain.think(&report(&own(to), &foe, 30));
        assert_eq!(orders.len(), 4);
        assert!(
            orders
                .iter()
                .all(|o| matches!(o.1, Order::Form(c) if c == 30 * 64 + 50))
        );
    }

    #[test]
    fn an_ambush_waits_and_then_goes() {
        let own = [entry(0, "MTNK", 10, 30)];
        let mut brain = Brain::new(named("Ambush").unwrap(), (50, 30));
        assert_eq!(brain.think(&report(&own, &[], 0))[0].1, Order::Post);
        assert!(column(brain.think(&report(&own, &[], 90 * 15))[0].1) > 10);
    }

    #[test]
    fn it_remembers_for_a_while_and_then_looks_elsewhere() {
        let own = [entry(0, "MTNK", 10, 30)];
        let mut brain = Brain::new(named("Together").unwrap(), (50, 30));
        brain.think(&report(&own, &[entry(1, "LTNK", 30, 10)], 0));
        assert_eq!(brain.nearest_group((10, 30)), Some((30, 10)));
        brain.think(&report(&own, &[], REMEMBERS - 1));
        assert_eq!(brain.nearest_group((10, 30)), Some((30, 10)));
        brain.think(&report(&own, &[], REMEMBERS));
        assert_eq!(brain.nearest_group((10, 30)), None);
    }
}
