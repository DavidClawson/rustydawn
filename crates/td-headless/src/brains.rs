//! `td-headless brains`: a tournament of the computer's commanders (see the
//! td-brains crate).
//!
//! First, who commands best: every brain against every other, both with the
//! same force (each of the standard battles' in turn), on the same maps with
//! the same random numbers. So the points come from the orders alone.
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

use crate::bench::{Battle, Order, Outcome, WAYS, fight_all, matches, mean, score};

pub struct Options<'a> {
    pub names: &'a [String],
    pub battles: usize,
    pub apart: i32,
    pub rules: Rules,
    pub csv: Option<&'a Path>,
}

/// Of a hundred, how many: give or take this many, 19 times in 20.
fn luck(points: f64, n: usize) -> f64 {
    let p = points / 100.0;
    196.0 * (p * (1.0 - p) / n.max(1) as f64).sqrt()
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
            for b in a + 1..n {
                let name = format!("mirror {i}; {} v {}", brains[a].name, brains[b].name);
                let forces = [(*force).clone(), (*force).clone()];
                battles.push(battle(name, forces, &brains[a], &brains[b]));
            }
        }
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
    let pairs = (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b)));
    for (outcomes, (a, b)) in results[..mirrors].iter().zip(pairs.cycle()) {
        table[a][b].push(score(outcomes));
        table[b][a].push(100.0 - score(outcomes));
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
    let played = (n - 1) * alike.len() * times;
    println!("\nPoints in a hundred battles against the others, both with the same force:\n");
    for (place, &(points, a)) in board.iter().enumerate() {
        println!(
            "{}. {:9} {points:5.1} +-{:.1}  {}",
            place + 1,
            brains[a].name,
            luck(points, played),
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
