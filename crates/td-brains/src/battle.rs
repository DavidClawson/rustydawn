//! Battles for brains to fight: the standard forces, the map they meet on,
//! and the commanders on both sides. `td-headless bench` and `brains` fight
//! them by the thousand, and td-game shows one, exactly as it went there.
//!
//! The player is a bystander by day, a house with nothing on the map, so
//! that both sides are the computer's. At night, or in fog, GDI is the
//! player's: only the player's side and everyone else have a sight of their
//! own.

use std::fmt::Write as _;

use td_data::INFANTRY;
use td_sim::fog::Rules;
use td_sim::house::House;
use td_sim::layer::ObjectRef;
use td_sim::world::World;

use crate::{Brain, Doctrine};

/// The ways one layout is fought.
pub const WAYS: usize = 4;

pub type Force = Vec<(&'static str, usize)>;

/// What a side does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Attack,
    Hold,
}

/// The standard forces, GDI's and Nod's, of about the same cost.
pub fn matches() -> Vec<(&'static str, [Force; 2])> {
    type Units = &'static [(&'static str, usize)];
    let battles: [(&str, Units, Units); 8] = [
        (
            "Armour",
            &[("MTNK", 4), ("JEEP", 2)],
            &[("LTNK", 5), ("BGGY", 3)],
        ),
        (
            "Combined arms",
            &[("MTNK", 2), ("JEEP", 1), ("E1", 6), ("E3", 3)],
            &[("LTNK", 3), ("BIKE", 1), ("E1", 6), ("E3", 2)],
        ),
        (
            "Infantry",
            &[("E1", 12), ("E2", 6)],
            &[("E1", 10), ("E3", 2), ("E4", 3)],
        ),
        (
            "Heavy",
            &[("HTNK", 2), ("MSAM", 1)],
            &[("LTNK", 3), ("STNK", 2), ("BGGY", 1)],
        ),
        (
            "Abrams",
            &[("ABRAMS", 2), ("E1", 6)],
            &[("LTNK", 4), ("E3", 2)],
        ),
        (
            "Artillery",
            &[("MSAM", 2), ("E1", 8)],
            &[("ARTY", 3), ("E1", 10)],
        ),
        (
            "Raiders",
            &[("JEEP", 4), ("APC", 2)],
            &[("BGGY", 3), ("BIKE", 4)],
        ),
        (
            "Trucks",
            &[("MRAPMG", 1), ("MRAPGL", 1), ("E1", 5)],
            &[("BGGY", 2), ("E1", 7), ("E3", 3)],
        ),
    ];
    battles
        .into_iter()
        .map(|(name, gdi, nod)| (name, [gdi.to_vec(), nod.to_vec()]))
        .collect()
}

fn is_soldier(name: &str) -> bool {
    INFANTRY.iter().any(|i| i.name == name)
}

/// Small and repeatable: which slot each thing gets.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(0x5851_F42D_4C95_7F2D)
            .wrapping_add(0x1405_7B7E_F767_814F);
        ((self.0 >> 33) as usize) % sides.max(1)
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.roll(i + 1));
        }
    }
}

/// Where a force's things stand: how far behind the front line, which row,
/// and for a soldier which spot in the cell.
fn layout(force: &Force, dice: &mut Dice) -> Vec<(&'static str, i32, i32, usize)> {
    // Each slot is a vehicle or up to four soldiers.
    let mut slots: Vec<Vec<&'static str>> = Vec::new();
    for &(name, count) in force {
        let size = if is_soldier(name) { 4 } else { 1 };
        let all = vec![name; count];
        slots.extend(all.chunks(size).map(<[_]>::to_vec));
    }
    dice.shuffle(&mut slots);
    let rows = 10.min(slots.len().max(1));
    let top = 32 - rows as i32 + dice.roll(3) as i32 - 1;
    let mut out = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        let back = 2 * (i / rows) as i32 + dice.roll(2) as i32;
        let row = top + 2 * (i % rows) as i32;
        for (spot, &name) in slot.iter().enumerate() {
            out.push((name, back, row, spot + 1));
        }
    }
    out
}

/// Which way it was fought.
#[derive(Clone, Copy)]
pub struct Way {
    /// The force that fights as GDI, the one in the west, and the one
    /// listed first.
    pub gdi: usize,
    pub west: usize,
    pub first: usize,
}

impl Way {
    pub fn new(k: usize) -> Self {
        Self {
            west: k & 1,
            first: k >> 1 & 1,
            gdi: k >> 2 & 1,
        }
    }
}

/// The battle's map, as a scenario's `.INI`: the `number`th layout of these
/// forces, with `player`'s house the player's.
pub fn map(
    forces: &[Force; 2],
    orders: [Order; 2],
    apart: i32,
    way: Way,
    player: &str,
    number: usize,
) -> String {
    let dice = &mut Dice((number / WAYS) as u64 * 7919 + 1);
    let places = [0, 1].map(|f| layout(&forces[f], dice));
    let (mut units, mut infantry) = (String::new(), String::new());
    let mut counts = [0, 0];
    for f in [way.first, 1 - way.first] {
        let house = if f == way.gdi { "GoodGuy" } else { "BadGuy" };
        let order = match orders[f] {
            Order::Attack => "Hunt",
            Order::Hold => "Guard",
        };
        for &(name, back, row, spot) in &places[f] {
            let (x, facing) = if f == way.west {
                (32 - apart / 2 - back, 64)
            } else {
                (32 + apart / 2 + back, 192)
            };
            let cell = row * 64 + x;
            if is_soldier(name) {
                let i = counts[1];
                counts[1] += 1;
                let _ = write!(
                    infantry,
                    "{i:03}={house},{name},256,{cell},{spot},{order},{facing},None\r\n"
                );
            } else {
                let i = counts[0];
                counts[0] += 1;
                let _ = write!(
                    units,
                    "{i:03}={house},{name},256,{cell},{facing},{order},None\r\n"
                );
            }
        }
    }
    format!(
        "[Basic]\r\nPlayer={player}\r\n[Map]\r\nTheater=TEMPERATE\r\nX=2\r\nY=2\r\n\
         Width=60\r\nHeight=60\r\n[GoodGuy]\r\nAllies=GoodGuy\r\n[BadGuy]\r\n\
         Allies=BadGuy\r\n[Neutral]\r\nAllies=Neutral\r\n[UNITS]\r\n{units}[INFANTRY]\r\n{infantry}"
    )
}

/// Whose map it is when nobody plays: see the module's notes.
pub fn bystander(rules: Rules) -> &'static str {
    if rules.fog_of_war() {
        "GoodGuy"
    } else {
        "Neutral"
    }
}

/// The random numbers' seed for the `number`th battle.
pub fn seed(number: usize) -> u32 {
    (number / WAYS) as u32 + 1
}

/// The player has come across everything there is, so it's all a target.
fn discover_all(world: &mut World) {
    let player = world.scenario.player.bit();
    for id in world.units.ids().to_vec() {
        world.units[id].discovered |= player;
    }
    for id in world.infantry.ids().to_vec() {
        world.infantry[id].discovered |= player;
    }
}

/// One thing that came to fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fighter {
    pub object: ObjectRef,
    pub name: &'static str,
    /// Its strength whole.
    pub full: i32,
    /// The force it's of, 0 or 1.
    pub force: usize,
}

impl Fighter {
    pub fn strength(&self, world: &World) -> i32 {
        let strength = match self.object {
            ObjectRef::Infantry(i) => world.infantry.get(i).map(|i| i.strength),
            ObjectRef::Unit(i) => world.units.get(i).map(|u| u.strength),
            _ => None,
        };
        i32::from(strength.unwrap_or(0)).max(0)
    }
}

/// Those who came to fight and still stand. (The crews of wrecks don't
/// count, though they fight on.)
#[derive(Debug, Clone)]
pub struct Roster(pub Vec<Fighter>);

impl Roster {
    pub fn new(world: &World, way: Way) -> Self {
        let force = |house| {
            if house == House::Good {
                way.gdi
            } else {
                1 - way.gdi
            }
        };
        let vehicles = world.units.iter().map(|(i, u)| Fighter {
            object: ObjectRef::Unit(i),
            name: u.class().name,
            full: i32::from(u.class().strength),
            force: force(u.house),
        });
        let soldiers = world.infantry.iter().map(|(i, s)| Fighter {
            object: ObjectRef::Infantry(i),
            name: s.class().name,
            full: i32::from(s.class().strength),
            force: force(s.house),
        });
        Self(vehicles.chain(soldiers).collect())
    }

    /// Strikes off the fallen: every tick, before a slot can be someone
    /// else's.
    pub fn after_tick(&mut self, world: &World) {
        self.0.retain(|f| f.strength(world) > 0);
    }

    /// How many of each force are left.
    pub fn left(&self) -> [usize; 2] {
        [0, 1].map(|force| self.0.iter().filter(|f| f.force == force).count())
    }

    /// The force that has won, if the other is gone.
    pub fn winner(&self) -> Option<usize> {
        match self.left() {
            [1..=usize::MAX, 0] => Some(0),
            [0, 1..=usize::MAX] => Some(1),
            _ => None,
        }
    }
}

/// The commanders of a battle under way.
#[derive(Debug, Clone)]
pub struct Commanders {
    pub sides: Vec<(House, Brain)>,
}

impl Commanders {
    /// The brains that lead force 0 and force 1, if any do. Each knows which
    /// end of the map the enemy starts at. Whoever is listed first on the
    /// map gives orders first.
    pub fn new(brains: [Option<Doctrine>; 2], way: Way, apart: i32) -> Self {
        let mut sides = Vec::new();
        for f in [way.first, 1 - way.first] {
            if let Some(doctrine) = brains[f] {
                let house = if f == way.gdi {
                    House::Good
                } else {
                    House::Bad
                };
                let side = if f == way.west { 1 } else { -1 };
                let goal = (32 + side * apart / 2, 32);
                sides.push((house, Brain::new(doctrine, goal)));
            }
        }
        Self { sides }
    }

    /// Before the battle: they know the ground.
    pub fn start(&self, world: &mut World) {
        if !self.sides.is_empty() {
            world.map_ground();
        }
    }

    /// Their orders, before each tick. (In a campaign the computer goes only
    /// for what the player has or has come across, so here the player has
    /// come across everything: else two computers would ignore each other.
    /// Each tick, as crews climb out of wrecks.)
    pub fn before_tick(&mut self, world: &mut World) {
        discover_all(world);
        for (house, brain) in &mut self.sides {
            brain.command(world, *house);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_is_another_map() {
        let forces = &matches()[1].1;
        let map = |k| {
            map(
                forces,
                [Order::Attack; 2],
                16,
                Way::new(k),
                "Neutral",
                k % WAYS,
            )
        };
        assert_eq!(map(0), map(0));
        let all: std::collections::BTreeSet<_> = (0..2 * WAYS).map(map).collect();
        assert_eq!(all.len(), 2 * WAYS);
        for side in [|w: Way| w.gdi, |w: Way| w.west, |w: Way| w.first] {
            let turns: usize = (0..2 * WAYS).map(|k| side(Way::new(k))).sum();
            assert_eq!(turns, WAYS);
        }
    }
}
