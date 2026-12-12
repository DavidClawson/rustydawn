//! `td-headless bench`: benchmark battles, to see whether units are worth
//! what they cost, and what a rule changes.
//!
//! Both sides are the computer's: the player is a bystander, a house with
//! nothing on the map. (In a campaign the computer goes only for what the
//! player has or has come across, so here the player has come across
//! Both sides are the computer's: the player is a bystander, a house with
//! nothing on the map. (In a campaign the computer goes only for what the
//! player has or has come across, so here the player has come across
//! everything: else the two sides would ignore each other.) At night, or in
//! fog, only the player's side and everyone else have a sight of their own,
//! so there GDI is the player's, with the same orders.
//!
//! Each layout is fought four ways, so that nothing but the forces decides
//! it: either force in the west or in the east, and listed first or second
//! on the map (the original lets the first listed move first). They take
//! turns at being GDI. The layouts and the random numbers are the same every
//! time it's run.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use td_assets::GameData;
use td_assets::scenario_map::TheaterArt;
use td_brains::{Brain, Doctrine};
use td_data::{INFANTRY, UNITS};
use td_formats::Profile;
use td_sim::fog::Rules;
use td_sim::house::House;
use td_sim::world::World;

/// The ways one layout is fought.
pub(crate) const WAYS: usize = 4;

/// Ticks in a second, at the original's usual speed.
const SECOND: u32 = 15;

/// A battle with no winner by then has none: five minutes.
const LIMIT: u32 = 5 * 60 * SECOND;

/// Cells between the two front lines, unless a battle has its own.
const APART: i32 = 16;

/// What fights in the duels: its name in the data, and for people.
const FIGHTERS: [(&str, &str); 20] = [
    ("E1", "Rifle"),
    ("E2", "Grenad"),
    ("E3", "Rocket"),
    ("E4", "Flame"),
    ("E5", "Chem"),
    ("RMBO", "Commdo"),
    ("JEEP", "Humvee"),
    ("BGGY", "Buggy"),
    ("BIKE", "Bike"),
    ("APC", "APC"),
    ("MRAPMG", "MRAP50"),
    ("MRAPGL", "MRAP19"),
    ("LTNK", "Light"),
    ("MTNK", "Medium"),
    ("HTNK", "Mammth"),
    ("ABRAMS", "Abrams"),
    ("FTNK", "FlameT"),
    ("STNK", "Stealt"),
    ("ARTY", "Artil"),
    // The data has the two launchers' names the other way round.
    ("MSAM", "MLRS"),
];

pub(crate) type Force = Vec<(&'static str, usize)>;

/// What a side does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Attack,
    Hold,
}

pub(crate) struct Battle {
    pub name: String,
    pub forces: [Force; 2],
    pub orders: [Order; 2],
    /// Who commands each, if anyone does: without, they do as ordered.
    pub brains: [Option<Doctrine>; 2],
    /// Cells between the two front lines.
    pub apart: i32,
}

/// The standard forces, GDI's and Nod's, of about the same cost.
pub(crate) fn matches() -> Vec<(&'static str, [Force; 2])> {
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

/// Standard battles of mixed forces.
fn mixed() -> Vec<Battle> {
    let orders = [
        ("", [Order::Attack, Order::Attack]),
        (", GDI holds", [Order::Hold, Order::Attack]),
        (", Nod holds", [Order::Attack, Order::Hold]),
    ];
    let mut all = Vec::new();
    for (name, forces) in matches() {
        for (how, orders) in orders {
            all.push(Battle {
                name: format!("{name}{how}"),
                forces: forces.clone(),
                orders,
                brains: [None; 2],
                apart: APART,
            });
        }
    }
    all
}

/// What one of them costs, and its full strength.
fn figures(name: &str) -> Option<(u32, u32)> {
    UNITS
        .iter()
        .find(|u| u.name == name)
        .map(|u| (u32::from(u.cost), u32::from(u.strength)))
        .or_else(|| {
            INFANTRY
                .iter()
                .find(|i| i.name == name)
                .map(|i| (u32::from(i.cost), u32::from(i.strength)))
        })
}

/// Prices to try out, instead of the data's.
static PRICES: OnceLock<Vec<(&'static str, u32)>> = OnceLock::new();

fn cost(name: &str) -> u32 {
    let tried = PRICES.get().and_then(|p| p.iter().find(|p| p.0 == name));
    tried.map_or_else(|| figures(name).map_or(0, |f| f.0), |p| p.1)
}

/// The fighter by its name in the data, or the table's.
fn fighter_named(name: &str) -> Result<&'static str> {
    FIGHTERS
        .iter()
        .find(|f| f.0.eq_ignore_ascii_case(name) || f.1.eq_ignore_ascii_case(name))
        .map(|f| f.0)
        .with_context(|| {
            let all: Vec<_> = FIGHTERS.iter().map(|f| f.0).collect();
            format!("no fighter {name}; there are {}", all.join(", "))
        })
}

fn is_soldier(name: &str) -> bool {
    INFANTRY.iter().any(|i| i.name == name)
}

fn force_cost(force: &Force) -> u32 {
    force.iter().map(|&(n, count)| cost(n) * count as u32).sum()
}

fn describe(force: &Force) -> String {
    let parts: Vec<String> = force.iter().map(|(n, c)| format!("{c} {n}")).collect();
    parts.join(" + ")
}

/// How many of each to set against the other: as near the same cost as can
/// be, neither over the budget, and of those that are as near, the most.
fn even(a: &str, b: &str, budget: u32) -> (usize, usize) {
    let (ca, cb) = (cost(a).max(1), cost(b).max(1));
    let mut best = (1, 1);
    let mut least = u32::MAX;
    for na in 1..=(budget / ca).max(1) {
        let total = na * ca;
        for nb in [total / cb, total / cb + 1] {
            if nb == 0 || (nb * cb > budget && nb > 1) {
                continue;
            }
            // In thousandths of the dearer side.
            let off = total.abs_diff(nb * cb) * 1000 / total.max(nb * cb);
            // A percent is as good as even; more units make less of luck.
            if off.max(10) <= least {
                least = off.max(10);
                best = (na as usize, nb as usize);
            }
        }
    }
    best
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

/// How a battle went, as force 0 and force 1 (whoever they fought as).
#[derive(Clone, Copy)]
pub(crate) struct Outcome {
    pub winner: Option<usize>,
    pub seconds: u32,
    /// What's left of each, by cost and health, in percent.
    pub left: [f64; 2],
    way: Way,
}

/// Which way it was fought.
#[derive(Clone, Copy)]
struct Way {
    /// The force that fights as GDI, the one in the west, and the one
    /// listed first.
    gdi: usize,
    west: usize,
    first: usize,
}

impl Way {
    fn new(k: usize) -> Self {
        Self {
            west: k & 1,
            first: k >> 1 & 1,
            gdi: k >> 2 & 1,
        }
    }
}

/// The battle's map.
fn map(battle: &Battle, way: Way, dark: bool, dice: &mut Dice) -> String {
    let places = [0, 1].map(|f| layout(&battle.forces[f], dice));
    let (mut units, mut infantry) = (String::new(), String::new());
    let mut counts = [0, 0];
    for f in [way.first, 1 - way.first] {
        let house = if f == way.gdi { "GoodGuy" } else { "BadGuy" };
        let order = match battle.orders[f] {
            Order::Attack => "Hunt",
            Order::Hold => "Guard",
        };
        for &(name, back, row, spot) in &places[f] {
            let (x, facing) = if f == way.west {
                (32 - battle.apart / 2 - back, 64)
            } else {
                (32 + battle.apart / 2 + back, 192)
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
    let player = if dark { "GoodGuy" } else { "Neutral" };
    format!(
        "[Basic]\r\nPlayer={player}\r\n[Map]\r\nTheater=TEMPERATE\r\nX=2\r\nY=2\r\n\
         Width=60\r\nHeight=60\r\n[GoodGuy]\r\nAllies=GoodGuy\r\n[BadGuy]\r\n\
         Allies=BadGuy\r\n[Neutral]\r\nAllies=Neutral\r\n[UNITS]\r\n{units}[INFANTRY]\r\n{infantry}"
    )
}

/// One thing that came to fight (the crews of wrecks don't count, though
/// they fight on): its slot, its worth whole, and its force.
struct Fighter {
    soldier: bool,
    id: usize,
    worth: f64,
    full: f64,
    force: usize,
}

impl Fighter {
    fn strength(&self, world: &World) -> f64 {
        let strength = if self.soldier {
            world.infantry.get(self.id).map(|i| i.strength)
        } else {
            world.units.get(self.id).map(|u| u.strength)
        };
        strength.map_or(0.0, |s| f64::from(s).max(0.0))
    }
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

fn fight(battle: &Battle, k: usize, rules: Rules, art: &TheaterArt) -> Result<Outcome> {
    let way = Way::new(k);
    let layout = (k / WAYS) as u64;
    let ini = map(
        battle,
        way,
        rules.fog_of_war(),
        &mut Dice(layout * 7919 + 1),
    );
    let mut world = World::load(
        "BENCH",
        &Profile::new(ini.as_bytes()),
        None,
        art,
        layout as u32 + 1,
        true,
    )
    .context("loading a benchmark's map")?;
    world.set_rules(rules);
    let force = |house: House| {
        if house == House::Good {
            way.gdi
        } else {
            1 - way.gdi
        }
    };
    let fighter = |soldier, id, house, name: &str| {
        let (_, full) = figures(name).expect("fighters are in the data");
        Fighter {
            soldier,
            id,
            worth: f64::from(cost(name)),
            full: f64::from(full),
            force: force(house),
        }
    };
    let mut alive: Vec<Fighter> = Vec::new();
    for (id, u) in world.units.iter() {
        alive.push(fighter(false, id, u.house, u.class().name));
    }
    for (id, i) in world.infantry.iter() {
        alive.push(fighter(true, id, i.house, i.class().name));
    }
    let came = [0, 1].map(|f| alive.iter().filter(|a| a.force == f).count());
    let meant = [0, 1].map(|f| battle.forces[f].iter().map(|b| b.1).sum::<usize>());
    if came != meant {
        bail!("{}: {came:?} of {meant:?} came to fight", battle.name);
    }
    // Each commander knows which end of the map the enemy starts at.
    let mut brains: Vec<(House, Brain)> = Vec::new();
    for f in [way.first, 1 - way.first] {
        if let Some(doctrine) = battle.brains[f] {
            let house = if f == way.gdi {
                House::Good
            } else {
                House::Bad
            };
            let side = if f == way.west { 1 } else { -1 };
            let goal = (32 + side * battle.apart / 2, 32);
            brains.push((house, Brain::new(doctrine, goal)));
        }
    }
    let mut ticks = 0;
    let standing = |alive: &[Fighter]| [0, 1].map(|f| alive.iter().any(|a| a.force == f));
    while ticks < LIMIT && standing(&alive) == [true, true] {
        // (Each tick: crews climb out of wrecks.)
        discover_all(&mut world);
        for (house, brain) in &mut brains {
            brain.command(&mut world, *house);
        }
        world.tick(&[]);
        world.take_sounds();
        ticks += 1;
        // Every tick, before a slot can be someone else's.
        alive.retain(|a| a.strength(&world) > 0.0);
    }
    let left = [0, 1].map(|f| {
        let worth: f64 = alive
            .iter()
            .filter(|a| a.force == f)
            .map(|a| a.worth * a.strength(&world) / a.full)
            .sum();
        100.0 * worth / f64::from(force_cost(&battle.forces[f])).max(1.0)
    });
    Ok(Outcome {
        winner: match standing(&alive) {
            [true, false] => Some(0),
            [false, true] => Some(1),
            _ => None,
        },
        seconds: ticks / SECOND,
        left,
        way,
    })
}

/// Fights every battle `times` times, on every core.
pub(crate) fn fight_all(
    battles: &[Battle],
    times: usize,
    rules: Rules,
    art: &TheaterArt,
) -> Result<Vec<Vec<Outcome>>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let mut done: BTreeMap<usize, Outcome> = BTreeMap::new();
    std::thread::scope(|scope| -> Result<()> {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| -> Result<Vec<(usize, Outcome)>> {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= battles.len() * times {
                            return Ok(mine);
                        }
                        mine.push((i, fight(&battles[i / times], i % times, rules, art)?));
                    }
                })
            })
            .collect();
        for worker in workers {
            done.extend(worker.join().expect("a battle panicked")?);
        }
        Ok(())
    })?;
    let all: Vec<Outcome> = done.into_values().collect();
    // (Some never meet: stealth tanks don't find each other.)
    if all.iter().all(|o| o.left == [100.0, 100.0]) {
        bail!("nobody was hurt in any battle: something is wrong with the benchmark");
    }
    Ok(all.chunks(times).map(<[_]>::to_vec).collect())
}

/// Of a hundred battles, how many force 0 wins, one without a winner
/// counting as half.
pub(crate) fn score(outcomes: &[Outcome]) -> f64 {
    let points: f64 = outcomes
        .iter()
        .map(|o| match o.winner {
            Some(0) => 1.0,
            None => 0.5,
            _ => 0.0,
        })
        .sum();
    100.0 * points / outcomes.len().max(1) as f64
}

pub(crate) fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, n) = values.fold((0.0, 0.0), |(s, n), v| (s + v, n + 1.0));
    if n > 0.0 { sum / n } else { 0.0 }
}

/// How force 0's share of the wins, and everything else, goes in a CSV.
fn csv_line(battle: &Battle, outcomes: &[Outcome]) -> String {
    let wins = |w| outcomes.iter().filter(|o| o.winner == w).count();
    format!(
        "{},{},{},{},{},{},{},{},{:.0},{:.0},{:.0}\n",
        battle.name.replace(',', ";"),
        describe(&battle.forces[0]),
        force_cost(&battle.forces[0]),
        describe(&battle.forces[1]),
        force_cost(&battle.forces[1]),
        wins(Some(0)),
        wins(Some(1)),
        wins(None),
        mean(outcomes.iter().map(|o| f64::from(o.seconds))),
        mean(outcomes.iter().map(|o| o.left[0])),
        mean(outcomes.iter().map(|o| o.left[1])),
    )
}

fn label(name: &str) -> &str {
    FIGHTERS.iter().find(|f| f.0 == name).map_or(name, |f| f.1)
}

/// What to fight, and how.
pub struct Options<'a> {
    pub duels: bool,
    pub mixed: bool,
    pub fair: bool,
    pub battles: usize,
    pub budget: u32,
    pub units: &'a [String],
    pub prices: &'a [String],
    pub rules: Rules,
    pub csv: Option<&'a Path>,
}

pub fn run(data: &mut GameData, options: &Options) -> Result<()> {
    let art = TheaterArt::load(data, td_data::Theater::Temperate)?;
    let times = options.battles.max(1).div_ceil(2 * WAYS) * 2 * WAYS;
    let rules = options.rules;
    let names: Vec<&'static str> = if options.units.is_empty() {
        FIGHTERS.iter().map(|f| f.0).collect()
    } else {
        options
            .units
            .iter()
            .map(|u| fighter_named(u))
            .collect::<Result<_>>()?
    };
    let mut prices = Vec::new();
    for price in options.prices {
        let (name, dollars) = price
            .split_once('=')
            .with_context(|| format!("{price}: a price is NAME=DOLLARS"))?;
        prices.push((fighter_named(name)?, dollars.parse().context("the price")?));
    }
    let _ = PRICES.set(prices);
    let words = rules.words();
    println!(
        "# rules: {}; {times} battles of each{}",
        if words.is_empty() {
            "1995".to_string()
        } else {
            words.join(" ")
        },
        if rules.fog_of_war() {
            ", GDI's side the player's"
        } else {
            ", both sides the computer's"
        }
    );
    let mut csv = String::from(
        "battle,force a,cost a,force b,cost b,a wins,b wins,no winner,seconds,a left %,b left %\n",
    );
    if options.duels {
        duels(&names, options.budget, times, rules, &art, &mut csv)?;
    }
    if options.mixed {
        let battles = mixed();
        let results = fight_all(&battles, times, rules, &art)?;
        println!("\nMixed battles (GDI's side v Nod's, which both houses take turns at):\n");
        println!(
            "{:26} {:>5} {:>5} {:>5} {:>5}  {:>9} {:>9}",
            "", "GDI", "Nod", "none", "time", "GDI left", "Nod left"
        );
        for (battle, outcomes) in battles.iter().zip(&results) {
            let share =
                |w| 100.0 * outcomes.iter().filter(|o| o.winner == w).count() as f64 / times as f64;
            println!(
                "{:26} {:4.0}% {:4.0}% {:4.0}% {:4.0}s  {:8.0}% {:8.0}%",
                battle.name,
                share(Some(0)),
                share(Some(1)),
                share(None),
                mean(outcomes.iter().map(|o| f64::from(o.seconds))),
                mean(outcomes.iter().map(|o| o.left[0])),
                mean(outcomes.iter().map(|o| o.left[1])),
            );
            csv += &csv_line(battle, outcomes);
        }
    }
    if options.fair {
        fairness(&names, options.budget, times, rules, &art, &mut csv)?;
    }
    if let Some(path) = options.csv {
        std::fs::write(path, csv).with_context(|| format!("writing {}", path.display()))?;
        println!("\n# {}", path.display());
    }
    Ok(())
}

/// Everything against everything else, at the same cost.
fn duels(
    names: &[&'static str],
    budget: u32,
    times: usize,
    rules: Rules,
    art: &TheaterArt,
    csv: &mut String,
) -> Result<()> {
    let mut battles = Vec::new();
    let mut pairs = Vec::new();
    for (i, &a) in names.iter().enumerate() {
        for (j, &b) in names.iter().enumerate().skip(i + 1) {
            let (na, nb) = even(a, b, budget);
            pairs.push((i, j));
            battles.push(Battle {
                name: format!("{} v {}", label(a), label(b)),
                forces: [vec![(a, na)], vec![(b, nb)]],
                orders: [Order::Attack; 2],
                brains: [None; 2],
                apart: APART,
            });
        }
    }
    let results = fight_all(&battles, times, rules, art)?;
    let mut table = vec![vec![None; names.len()]; names.len()];
    let mut undecided = Vec::new();
    for ((&(i, j), outcomes), battle) in pairs.iter().zip(&results).zip(&battles) {
        let s = score(outcomes);
        table[i][j] = Some(s);
        table[j][i] = Some(100.0 - s);
        let none = outcomes.iter().filter(|o| o.winner.is_none()).count();
        if 4 * none >= times {
            undecided.push(format!("{} ({none} of {times})", battle.name));
        }
        *csv += &csv_line(battle, outcomes);
    }
    println!(
        "\nDuels at the same cost, up to ${budget} a side: how many in a hundred the row wins\n\
         (a battle without a winner counts as half).\n"
    );
    print!("{:7} {:>5}", "", "cost");
    for &n in names {
        print!(" {:>6}", label(n));
    }
    println!(" {:>6}", "MEAN");
    let mut means = Vec::new();
    for (i, &n) in names.iter().enumerate() {
        print!("{:7} {:>5}", label(n), cost(n));
        for cell in &table[i] {
            match cell {
                Some(s) => print!(" {s:6.0}"),
                None => print!(" {:>6}", "-"),
            }
        }
        let all = mean(table[i].iter().filter_map(|c| *c));
        println!(" {all:6.0}");
        means.push((all, i));
    }
    means.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("\nBest to worst value, and what beats each (60 in a hundred or more):\n");
    for (all, i) in means {
        let beaten: Vec<_> = table[i]
            .iter()
            .enumerate()
            .filter(|(_, s)| s.is_some_and(|s| s <= 40.0))
            .map(|(j, _)| label(names[j]))
            .collect();
        println!(
            "{:7} {all:4.0}  {}",
            label(names[i]),
            if beaten.is_empty() {
                "NOTHING beats it at its price".to_string()
            } else if beaten.len() + 1 == names.len() {
                "EVERYTHING beats it at its price".to_string()
            } else {
                beaten.join(", ")
            }
        );
    }
    if !undecided.is_empty() {
        println!(
            "\nOften without a winner in {} minutes: {}",
            LIMIT / SECOND / 60,
            undecided.join(", ")
        );
    }
    Ok(())
}

/// Each against its like: whether it matters who is GDI, who is in the
/// west, and who is listed first. It shouldn't; where it does, the duels
/// are right only because they take turns.
fn fairness(
    names: &[&'static str],
    budget: u32,
    times: usize,
    rules: Rules,
    art: &TheaterArt,
    csv: &mut String,
) -> Result<()> {
    let battles: Vec<Battle> = names
        .iter()
        .map(|&n| {
            let force = vec![(n, (budget / cost(n).max(1)).max(1) as usize)];
            Battle {
                name: format!("{} v itself", label(n)),
                forces: [force.clone(), force],
                orders: [Order::Attack; 2],
                brains: [None; 2],
                apart: APART,
            }
        })
        .collect();
    let results = fight_all(&battles, times, rules, art)?;
    println!(
        "\nEach against its like: of a hundred battles won, how many by GDI, by the west, and by\n\
         the side listed first (50 is fair; * is more than luck is likely to do).\n"
    );
    println!(
        "{:7} {:>7} {:>7} {:>7} {:>5} {:>5}",
        "", "GDI", "west", "first", "won", "time"
    );
    let row = |name: &str, outcomes: &[Outcome]| {
        let won: Vec<_> = outcomes
            .iter()
            .filter_map(|o| o.winner.map(|w| (w, o.way)))
            .collect();
        let share = |side: fn(Way) -> usize| {
            let wins = won.iter().filter(|&&(w, way)| w == side(way)).count() as f64;
            let n = won.len().max(1) as f64;
            let luck = 3.0 * 50.0 / n.sqrt();
            let s = 100.0 * wins / n;
            let mark = if (s - 50.0).abs() > luck { '*' } else { ' ' };
            format!("{s:5.0}{mark}")
        };
        println!(
            "{name:7} {:>7} {:>7} {:>7} {:5} {:4.0}s",
            share(|w| w.gdi),
            share(|w| w.west),
            share(|w| w.first),
            won.len(),
            mean(outcomes.iter().map(|o| f64::from(o.seconds)))
        );
    };
    for ((&n, outcomes), battle) in names.iter().zip(&results).zip(&battles) {
        row(label(n), outcomes);
        *csv += &csv_line(battle, outcomes);
    }
    row("ALL", &results.concat());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duels_cost_about_the_same() {
        for (i, a) in FIGHTERS.iter().enumerate() {
            for b in &FIGHTERS[i + 1..] {
                let (na, nb) = even(a.0, b.0, 6000);
                let (ca, cb) = (cost(a.0) * na as u32, cost(b.0) * nb as u32);
                assert!(ca.max(cb) <= 6000, "{} v {}", a.0, b.0);
                let off = f64::from(ca.abs_diff(cb)) / f64::from(ca.max(cb));
                assert!(off < 0.08, "{na} {} v {nb} {}", a.0, b.0);
            }
        }
    }

    #[test]
    fn each_way_is_another_map() {
        let battle = &mixed()[1];
        let one = map(battle, Way::new(0), false, &mut Dice(1));
        assert_eq!(one, map(battle, Way::new(0), false, &mut Dice(1)));
        let all: std::collections::BTreeSet<_> = (0..2 * WAYS)
            .map(|k| map(battle, Way::new(k), false, &mut Dice(1)))
            .collect();
        assert_eq!(all.len(), 2 * WAYS);
        for side in [|w: Way| w.gdi, |w: Way| w.west, |w: Way| w.first] {
            let turns: usize = (0..2 * WAYS).map(|k| side(Way::new(k))).sum();
            assert_eq!(turns, WAYS);
        }
    }

    #[test]
    fn the_mixed_battles_are_even_in_cost() {
        for b in mixed() {
            let [a, b2] = [0, 1].map(|f| f64::from(force_cost(&b.forces[f])));
            assert!((a - b2).abs() / a.max(b2) < 0.05, "{}: {a} v {b2}", b.name);
        }
    }
}
