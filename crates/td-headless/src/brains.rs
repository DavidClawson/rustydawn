//! `td-headless brains`: a tournament of the computer's commanders (see the
//! td-brains crate).
//!
//! First, who commands best: every brain against every other, both with the
//! same force (each of the standard battles' in turn), on the same maps with
//! the same random numbers, and both ways round: as the two sides of a battle
//! don't start in quite the same places, each gets the other's too. So the
//! points come from the orders alone.
//!
//! Then, who commands what best: the standard battles of one force against
//! another, every brain on the one side against every brain on the other,
//! itself too. So a pair of forces can be judged by how it goes when both
//! are well led.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use td_assets::GameData;
use td_assets::scenario_map::TheaterArt;
use td_brains::Doctrine;
use td_sim::fog::Rules;

use td_brains::battle::{Order, WAYS, matches};

use crate::bench::{Battle, Outcome, fight_all, mean, score};

pub struct Options<'a> {
    pub names: &'a [String],
    pub battles: usize,
    pub apart: i32,
    pub rules: Rules,
    pub csv: Option<&'a Path>,
    /// Not against each other, but each against the same force dug in.
    pub dug_in: bool,
}

/// Give or take how many points, 19 times in 20, going by how much they
/// differ from one layout to the next: `points` has them for each force, by
/// layout. (Battles on the same layout go alike, so they don't count as
/// many.)
fn luck(points: &[Vec<f64>]) -> f64 {
    let error = |of: &Vec<f64>| {
        let (n, m) = (of.len() as f64, mean(of.iter().copied()));
        let spread = of.iter().map(|p| (p - m).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
        spread / n
    };
    1.96 * points.iter().map(error).sum::<f64>().sqrt() / points.len().max(1) as f64
}

/// Each brain sends every force against the same one on guard.
fn against_dug_in(
    forces: &[&td_brains::battle::Force],
    brains: &[Doctrine],
    times: usize,
    options: &Options,
    art: &TheaterArt,
) -> Result<()> {
    let mut battles = Vec::new();
    for brain in brains {
        for force in forces {
            battles.push(Battle {
                name: brain.name.to_string(),
                forces: [(*force).clone(), (*force).clone()],
                orders: [Order::Hold; 2],
                brains: [Some(*brain), Some(td_brains::DUG_IN)],
                apart: options.apart,
            });
        }
    }
    let results = fight_all(&battles, times, options.rules, art)?;
    println!(
        "# rules: {}; {times} battles of each\n\nAttacks won in a hundred on the same force \
         on guard (a draw isn't one), with each force (GDI's and Nod's of each pair):\n",
        options.rules.words().join(" ")
    );
    let mut board: Vec<_> = brains.iter().zip(results.chunks(forces.len())).collect();
    let won = |o: &[Outcome]| 100.0 * mean(o.iter().map(|o| f64::from(o.winner == Some(0))));
    let total = |r: &[Vec<Outcome>]| mean(r.iter().map(|o| won(o)));
    board.sort_by(|a, b| total(b.1).total_cmp(&total(a.1)));
    for (brain, results) in board {
        print!("{:9} {:5.1}  ", brain.name, total(results));
        for outcomes in results {
            print!("{:4.0}", won(outcomes));
        }
        println!();
    }
    Ok(())
}

pub fn run(data: &mut GameData, options: &Options) -> Result<()> {
    let art = TheaterArt::load(data, td_data::Theater::Temperate)?;
    let brains: Vec<Doctrine> = if options.names.is_empty() {
        td_brains::ALL.to_vec()
    } else {
        let find = |n: &String| {
            td_brains::named(n).with_context(|| {
                let all: Vec<_> = td_brains::ALL.iter().map(|d| d.name).collect();
                format!("no brain {n}; there are {}", all.join(", "))
            })
        };
        options.names.iter().map(find).collect::<Result<_>>()?
    };
    if brains.len() < 2 {
        bail!("a tournament takes two brains at least");
    }
    if !(2..=44).contains(&options.apart) {
        bail!("the two sides start 2 to 44 cells apart");
    }
    let times = options.battles.max(1).div_ceil(2 * WAYS) * 2 * WAYS;
    let forces = matches();
    let n = brains.len();
    // The same force on both sides, for each two of the brains.
    let alike: Vec<_> = forces.iter().flat_map(|(_, f)| f).collect();
    let mut battles = Vec::new();
    let battle = |name: String, forces, a: &Doctrine, b: &Doctrine| Battle {
        name,
        forces,
        orders: [Order::Hold; 2],
        brains: [Some(*a), Some(*b)],
        apart: options.apart,
    };
    for (i, force) in alike.iter().enumerate() {
        for a in 0..n {
            for b in (0..n).filter(|&b| b != a) {
                let name = format!("mirror {i}; {} v {}", brains[a].name, brains[b].name);
                let forces = [(*force).clone(), (*force).clone()];
                battles.push(battle(name, forces, &brains[a], &brains[b]));
            }
        }
    }
    if options.dug_in {
        return against_dug_in(&alike, &brains, times, options, &art);
    }
    let mirrors = battles.len();
    for (name, forces) in &forces {
        for a in &brains {
            for b in &brains {
                let name = format!("{name}; {} v {}", a.name, b.name);
                battles.push(battle(name, forces.clone(), a, b));
            }
        }
    }
    let results = fight_all(&battles, times, options.rules, &art)?;
    // What each gets against each, with the same force.
    let mut table = vec![vec![Vec::new(); n]; n];
    // And each, by force and layout.
    let layouts = times / WAYS;
    let mut by_layout = vec![vec![vec![Vec::new(); layouts]; alike.len()]; n];
    let pairs = (0..n).flat_map(|a| (0..n).filter(move |&b| b != a).map(move |b| (a, b)));
    for (i, (outcomes, (a, b))) in results[..mirrors].iter().zip(pairs.cycle()).enumerate() {
        table[a][b].push(score(outcomes));
        table[b][a].push(100.0 - score(outcomes));
        for (layout, outcomes) in outcomes.chunks(WAYS).enumerate() {
            let points = score(outcomes);
            by_layout[a][i / (n * (n - 1))][layout].push(points);
            by_layout[b][i / (n * (n - 1))][layout].push(100.0 - points);
        }
    }
    let against = |a: usize, b: usize| mean(table[a][b].iter().copied());
    // GDI's points, with GDI led by `a` and Nod by `b`.
    let at =
        |m: usize, a: usize, b: usize| -> &Vec<Outcome> { &results[mirrors + (m * n + a) * n + b] };
    let words = options.rules.words();
    println!(
        "# rules: {}; {} battles, {} of each; a draw counts as half",
        if words.is_empty() {
            "1995".to_string()
        } else {
            words.join(" ")
        },
        battles.len() * times,
        times
    );

    let mut board: Vec<(f64, usize)> = (0..n)
        .map(|a| (mean((0..n).filter(|&b| b != a).map(|b| against(a, b))), a))
        .collect();
    board.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("\nPoints in a hundred battles against the others, both with the same force:\n");
    for (place, &(points, a)) in board.iter().enumerate() {
        println!(
            "{}. {:9} {points:5.1} +-{:.1}  {}",
            place + 1,
            brains[a].name,
            luck(
                &by_layout[a]
                    .iter()
                    .map(|force| force.iter().map(|p| mean(p.iter().copied())).collect())
                    .collect::<Vec<_>>()
            ),
            brains[a].about
        );
    }

    println!("\nThe row against the column:\n");
    print!("{:9}", "");
    for &(_, b) in &board {
        print!(" {:>8}", brains[b].name);
    }
    println!();
    for &(_, a) in &board {
        print!("{:9}", brains[a].name);
        for &(_, b) in &board {
            if a == b {
                print!(" {:>8}", "-");
            } else {
                print!(" {:8.0}", against(a, b));
            }
        }
        println!();
    }

    if options.rules.fog_of_war() && brains.iter().any(|b| b.hunts) {
        println!(
            "\n(In the dark, Hunt isn't a fair one: as the computer it knows where the enemy\n\
             is, and as the player's it stands until it sees somebody.)"
        );
    }

    println!(
        "\nEach pair of forces: which brain does best with it (on average against them\n\
         all), and GDI's points with both led by the first brain, and both by their best:\n"
    );
    println!(
        "{:14} {:>9} {:>6}  {:>9} {:>6}  {:>6} {:>6} {:>6} {:>6}",
        "", "GDI best", "points", "Nod best", "points", brains[0].name, "best", "draws", "time"
    );
    for (m, (name, _)) in forces.iter().enumerate() {
        let best = |points: &dyn Fn(usize) -> f64| {
            let all = (0..n).map(|a| (points(a), a));
            all.max_by(|a, b| a.0.total_cmp(&b.0)).expect("brains")
        };
        let gdi = best(&|a| mean((0..n).map(|b| score(at(m, a, b)))));
        let nod = best(&|b| mean((0..n).map(|a| 100.0 - score(at(m, a, b)))));
        let every = || (0..n * n).flat_map(|i| at(m, i / n, i % n));
        println!(
            "{name:14} {:>9} {:6.0}  {:>9} {:6.0}  {:6.0} {:6.0} {:5.0}% {:5.0}s",
            brains[gdi.1].name,
            gdi.0,
            brains[nod.1].name,
            nod.0,
            score(at(m, 0, 0)),
            score(at(m, gdi.1, nod.1)),
            100.0 * mean(every().map(|o| f64::from(u8::from(o.winner.is_none())))),
            mean(every().map(|o| f64::from(o.seconds))),
        );
    }

    if let Some(path) = options.csv {
        let mut csv =
            String::from("forces,gdi brain,nod brain,gdi points,seconds,gdi left %,nod left %\n");
        for (m, (name, _)) in forces.iter().enumerate() {
            for i in 0..n * n {
                let o = at(m, i / n, i % n);
                let _ = writeln!(
                    csv,
                    "{name},{},{},{:.1},{:.0},{:.0},{:.0}",
                    brains[i / n].name,
                    brains[i % n].name,
                    score(o),
                    mean(o.iter().map(|o| f64::from(o.seconds))),
                    mean(o.iter().map(|o| o.left[0])),
                    mean(o.iter().map(|o| o.left[1])),
                );
            }
        }
        std::fs::write(path, csv).with_context(|| format!("writing {}", path.display()))?;
        println!("\n# {}", path.display());
    }
    Ok(())
}
