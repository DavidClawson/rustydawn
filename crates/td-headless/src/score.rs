//! `score`: plays a scenario, then runs the score screen without a window,
//! saving frames of it as PNG files; `map`: the same for the map where the
//! next mission is picked.

use std::path::Path;

use anyhow::{Context, Result, bail};
use td_assets::GameData;
use td_assets::front::{MenuArt, MenuChoice, SideArt, choose_side, fade_in_title, main_menu};
use td_assets::map_select::{MapArt, map_selection};
use td_assets::score_screen::{Fame, Host, Key, NUM_FAME, ScoreArt, presentation};
use td_formats::{Palette, StringTable};
use td_sim::command::CommandLog;
use td_sim::house::House;
use td_sim::score::Score;

/// Records frames, plays keys at set ticks, and hurries the show to its
/// end after `limit` ticks by pressing `limit_key` every tick.
struct Recorder<'a> {
    now: u32,
    shots: &'a [u32],
    out: &'a Path,
    keys: Vec<(u32, Key)>,
    limit: u32,
    limit_key: Key,
    sounds: Vec<(u32, &'static str)>,
}

impl Host for Recorder<'_> {
    fn tick(&mut self, screen: &[u8], palette: &Palette) -> Vec<Key> {
        if self.shots.contains(&self.now) {
            let path = self.out.with_file_name(format!(
                "{}-{:05}.png",
                self.out.file_stem().unwrap_or_default().to_string_lossy(),
                self.now
            ));
            let rgba = palette.to_rgba(screen, false);
            if let Err(e) = crate::shapes::write_png(&path, 640, 400, &rgba) {
                eprintln!("{}: {e}", path.display());
            } else {
                println!("# {}: tick {}", path.display(), self.now);
            }
        }
        self.now += 1;
        let mut keys: Vec<Key> = self
            .keys
            .iter()
            .filter(|&&(t, _)| t == self.now)
            .map(|&(_, k)| k)
            .collect();
        if self.now >= self.limit {
            keys.push(self.limit_key);
        }
        if self.now > self.limit + 600 {
            eprintln!(
                "the show is still waiting at tick {} (for a click?)",
                self.now
            );
            std::process::exit(1);
        }
        keys
    }

    fn play(&mut self, sound: &'static str, _volume: u8) {
        self.sounds.push((self.now, sound));
    }
}

/// Parses `TICK:TEXT`, typing TEXT a letter a tick from TICK, then Return;
/// a bare TICK is a click.
fn parse_keys(specs: &[String]) -> Result<Vec<(u32, Key)>> {
    let mut keys = Vec::new();
    for spec in specs {
        let (tick, text) = spec.split_once(':').unwrap_or((spec, ""));
        let tick: u32 = tick
            .parse()
            .with_context(|| format!("a tick in {spec:?}"))?;
        if text.is_empty() {
            keys.push((tick, Key::Other));
            continue;
        }
        let mut t = tick;
        for c in text.bytes() {
            keys.push((t, Key::Char(c)));
            t += 30;
        }
        keys.push((t, Key::Return));
    }
    Ok(keys)
}

/// Plays `scenario` with `log` to its win, and works out its score.
pub fn won(data: &mut GameData, scenario: &str, ticks: u32, log: &CommandLog) -> Result<Score> {
    let (_, world, _) =
        crate::run::run_lines(data, scenario, ticks, false, ticks.max(1), log, None)?;
    if world.game_over != Some(true) {
        bail!("the scenario wasn't won by tick {ticks}");
    }
    Ok(world.score())
}

/// A score made up from `figures` (see the command's `--made-up`), for the
/// side and level of `scenario` (a name such as `SCB03EA`).
pub fn made_up(scenario: &str, figures: &str) -> Result<Score> {
    let v: Vec<i64> = figures
        .split(',')
        .map(|f| {
            f.trim()
                .parse()
                .with_context(|| format!("bad figure {f:?}"))
        })
        .collect::<Result<_>>()?;
    let [
        minutes,
        leadership,
        efficiency,
        total,
        g,
        n,
        c,
        gb,
        nb,
        cb,
        money,
    ] = v[..]
    else {
        bail!("--made-up wants 11 figures, not {}", v.len());
    };
    let name = scenario.as_bytes();
    let house = match name.get(2) {
        Some(b'G') => House::Good,
        Some(b'B') => House::Bad,
        _ => bail!("{scenario} isn't a campaign scenario's name (SCG01EA)"),
    };
    let level = scenario
        .get(3..5)
        .and_then(|l| l.parse().ok())
        .with_context(|| format!("{scenario} has no scenario number"))?;
    Ok(Score {
        house,
        minutes: minutes as u32,
        leadership: leadership as u32,
        efficiency: efficiency as u32,
        total: total as u32,
        units_lost: [g as u32, n as u32, c as u32],
        buildings_lost: [gb as u32, nb as u32, cb as u32],
        money: money as i32,
        level,
    })
}

/// Runs the score screen for `score`.
pub fn score(
    data: &mut GameData,
    score: &Score,
    out: &Path,
    shots: &[u32],
    keys: &[String],
    limit: u32,
) -> Result<()> {
    println!("# {score:?}");
    let strings = StringTable::from_bytes(data.read("CONQUER.ENG")?);
    let art = ScoreArt::load(data, &strings, score.house)?;
    let mut fame: [Fame; NUM_FAME] = Default::default();
    let mut host = Recorder {
        now: 0,
        shots,
        out,
        keys: parse_keys(keys)?,
        limit,
        limit_key: Key::Return,
        sounds: Vec::new(),
    };
    presentation(&art, score, &mut fame, &mut host);
    host.report();
    for f in &fame {
        if f.score != 0 {
            println!(
                "# fame: {:?} {} {}",
                String::from_utf8_lossy(f.name()),
                f.score,
                f.level
            );
        }
    }
    Ok(())
}

impl Recorder<'_> {
    fn report(&self) {
        println!("# the show took {} ticks", self.now);
        let mut counts = std::collections::BTreeMap::new();
        for (_, s) in &self.sounds {
            *counts.entry(*s).or_insert(0) += 1;
        }
        println!("# sounds: {counts:?}");
    }
}

/// Runs the map shown after `scenario` (a name such as `SCG03EA`: only its
/// side, number and direction matter), clicking at `TICK:X,Y` (on the
/// 640×400 screen) and pressing a key every tick from `limit` on.
pub fn map(
    data: &mut GameData,
    scenario: &str,
    out: &Path,
    shots: &[u32],
    clicks: &[String],
    limit: u32,
) -> Result<()> {
    let name = scenario.as_bytes();
    let (house, number, west) = match name {
        [b'S', b'C', side, d1, d2, dir, ..] if d1.is_ascii_digit() && d2.is_ascii_digit() => {
            let house = match side {
                b'G' => House::Good,
                b'B' => House::Bad,
                _ => bail!("{scenario} is neither GDI's (SCG) nor Nod's (SCB)"),
            };
            (
                house,
                u16::from((d1 - b'0') * 10 + (d2 - b'0')),
                *dir == b'W',
            )
        }
        _ => bail!("{scenario} isn't a campaign scenario's name"),
    };
    let strings = StringTable::from_bytes(data.read("CONQUER.ENG")?);
    let Some(art) = MapArt::load(data, &strings, house, number, west)? else {
        bail!("there's no map after {scenario}");
    };
    let keys = parse_clicks(clicks)?;
    let mut host = Recorder {
        now: 0,
        shots,
        out,
        keys,
        limit,
        limit_key: Key::Other,
        sounds: Vec::new(),
    };
    let choice = map_selection(&art, &mut host);
    host.report();
    println!("# picked choice {choice}");
    Ok(())
}

/// Parses clicks, `TICK:X,Y` on the 640×400 screen; also `TICK:up`,
/// `TICK:down` and `TICK:return` for those keys.
fn parse_clicks(clicks: &[String]) -> Result<Vec<(u32, Key)>> {
    let mut keys = Vec::new();
    for spec in clicks {
        let parse = || -> Option<(u32, Key)> {
            let (tick, at) = spec.split_once(':')?;
            let key = match at {
                "up" => Key::Up,
                "down" => Key::Down,
                "return" => Key::Return,
                _ => {
                    let (x, y) = at.split_once(',')?;
                    Key::Click(x.parse().ok()?, y.parse().ok()?)
                }
            };
            Some((tick.parse().ok()?, key))
        };
        keys.push(parse().with_context(|| format!("a click is TICK:X,Y, not {spec:?}"))?);
    }
    Ok(keys)
}

/// Runs the front of the game: the title fading in and the main menu, then
/// (if Start New Game is picked) the choice of side.
pub fn front(data: &mut GameData, out: &Path, shots: &[u32], clicks: &[String]) -> Result<()> {
    let strings = StringTable::from_bytes(data.read("CONQUER.ENG")?);
    let ui = td_assets::ui::UiArt::load(data)?;
    let art = MenuArt::load(data, &strings)?;
    let mut host = Recorder {
        now: 0,
        shots,
        out,
        keys: parse_clicks(clicks)?,
        limit: 100_000,
        limit_key: Key::Other,
        sounds: Vec::new(),
    };
    fade_in_title(&art, &mut host);
    let choice = main_menu(&art, &ui, &mut host);
    println!("# picked {choice:?} at tick {}", host.now);
    if choice == MenuChoice::StartNewGame {
        let sides = SideArt::load(data, &strings)?;
        let house = choose_side(&sides, &mut host);
        println!("# chose {house:?} at tick {}", host.now);
    }
    host.report();
    Ok(())
}

/// Runs Nod's choice of target, at the end of its campaign, without a
/// window, saving frames as PNG files.
pub fn finale(data: &mut GameData, out: &Path, shots: &[u32], clicks: &[String]) -> Result<()> {
    let strings = StringTable::from_bytes(data.read("CONQUER.ENG")?);
    let art = td_assets::finale::TargetArt::load(data, &strings)?;
    let mut host = Recorder {
        now: 0,
        shots,
        out,
        keys: parse_clicks(clicks)?,
        limit: 100_000,
        limit_key: Key::Other,
        sounds: Vec::new(),
    };
    let target = td_assets::finale::choose_target(&art, &mut host);
    println!("# target {target} (NODEND{target}) at tick {}", host.now);
    host.report();
    Ok(())
}
