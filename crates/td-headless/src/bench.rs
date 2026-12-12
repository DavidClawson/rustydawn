//! `td-headless bench`: benchmark battles, to see whether units are worth
//! what they cost, and what a rule changes.
//!
//! Both sides are the computer's, or at night GDI the player's, with the
//! same orders (see `td_brains::battle`).
//!
//! Each layout is fought four ways, so that nothing but the forces decides
//! it: either force in the west or in the east, and listed first or second
//! on the map (the original lets the first listed move first). They take
//! turns at being GDI. The layouts and the random numbers are the same every
//! time it's run.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use td_assets::GameData;
use td_assets::scenario_map::TheaterArt;
use td_brains::Doctrine;
use td_brains::battle::{self, Commanders, Fighter, Force, Order, Roster, WAYS, Way, matches};
use td_data::{INFANTRY, UNITS};
use td_formats::Profile;
use td_sim::fog::Rules;
use td_sim::world::World;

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

pub(crate) struct Battle {
    pub name: String,
    pub forces: [Force; 2],
    pub orders: [Order; 2],
    /// Who commands each, if anyone does: without, they do as ordered.
    pub brains: [Option<Doctrine>; 2],
    /// Cells between the two front lines.
    pub apart: i32,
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

/// How a battle went, as force 0 and force 1 (whoever they fought as).
#[derive(Clone, Copy)]
pub(crate) struct Outcome {
    pub winner: Option<usize>,
    pub seconds: u32,
    /// What's left of each, by cost and health, in percent.
    pub left: [f64; 2],
    way: Way,
}

fn fight(battle: &Battle, k: usize, rules: Rules, art: &TheaterArt) -> Result<Outcome> {
    let way = Way::new(k);
    let ini = battle::map(
        &battle.forces,
        battle.orders,
        battle.apart,
        way,
        battle::bystander(rules),
        k,
    );
    let mut world = World::load(
        "BENCH",
        &Profile::new(ini.as_bytes()),
        None,
        art,
        battle::seed(k),
        true,
    )
    .context("loading a benchmark's map")?;
    world.set_rules(rules);
    let mut roster = Roster::new(&world, way);
    let came = roster.left();
    let meant = [0, 1].map(|f| battle.forces[f].iter().map(|b| b.1).sum::<usize>());
    if came != meant {
        bail!("{}: {came:?} of {meant:?} came to fight", battle.name);
    }
    let mut commanders = Commanders::new(battle.brains, way, battle.apart);
    commanders.start(&mut world);
    let mut ticks = 0;
    while ticks < LIMIT && roster.left().iter().all(|&n| n > 0) {
        commanders.before_tick(&mut world);
        world.tick(&[]);
        world.take_sounds();
        ticks += 1;
        roster.after_tick(&world);
    }
    let left = [0, 1].map(|f| {
        let worth = |a: &Fighter| {
            f64::from(cost(a.name)) * f64::from(a.strength(&world)) / f64::from(a.full)
        };
        let worth: f64 = roster.0.iter().filter(|a| a.force == f).map(worth).sum();
        100.0 * worth / f64::from(force_cost(&battle.forces[f])).max(1.0)
    });
    Ok(Outcome {
        winner: roster.winner(),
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
    fn the_mixed_battles_are_even_in_cost() {
        for b in mixed() {
            let [a, b2] = [0, 1].map(|f| f64::from(force_cost(&b.forces[f])));
            assert!((a - b2).abs() / a.max(b2) < 0.05, "{}: {a} v {b2}", b.name);
        }
    }
}
