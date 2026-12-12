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
    fn theme(&mut self, song: td_assets::theme::Song) {
        println!("# music: {song:?} at tick {}", self.now);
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
        let mut parse = || -> Option<(u32, Key)> {
            let (tick, at) = spec.split_once(':')?;
            let key = match at {
                "up" => Key::Up,
                "down" => Key::Down,
                "left" => Key::Left,
                "right" => Key::Right,
                "return" => Key::Return,
                "escape" => Key::Escape,
                "backspace" => Key::Backspace,
                "rclick" => Key::RightClick,
                "release" => Key::Release,
                "space" => Key::Char(b' '),
                _ if at.starts_with("hold=") => {
                    let (x, y) = at["hold=".len()..].split_once(',')?;
                    Key::Hold(x.parse().ok()?, y.parse().ok()?)
                }
                _ if at.starts_with("type=") => {
                    let tick: u32 = tick.parse().ok()?;
                    for (i, c) in at["type=".len()..].bytes().enumerate() {
                        keys.push((tick + i as u32, Key::Char(c)));
                    }
                    return Some((tick, Key::Other));
                }
                _ => {
                    let (x, y) = at.split_once(',')?;
                    Key::Click(x.parse().ok()?, y.parse().ok()?)
                }
            };
            Some((tick.parse().ok()?, key))
        };
        let key = parse().with_context(|| format!("a click is TICK:X,Y, not {spec:?}"))?;
        if key.1 != Key::Other {
            keys.push(key);
        }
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

/// Plays `scenario` for `ticks`, then opens the Options menu over it
/// without a window, saving frames; games are saved to and loaded from
/// `saves`.
#[allow(clippy::too_many_arguments)]
pub fn options(
    data: &mut GameData,
    scenario: &str,
    ticks: u32,
    saves: &Path,
    out: &Path,
    shots: &[u32],
    clicks: &[String],
    extras: bool,
    jukebox: Option<&td_assets::jukebox::Jukebox>,
) -> Result<()> {
    use td_assets::controls::{Controls, ListedTune};
    use td_assets::options::{Choice, Mission, OptionsArt, Playing, game_options};
    use td_assets::save::{FORMAT, SaveInfo, SavedGame};
    use td_assets::settings::Settings;
    let ui = td_assets::ui::UiArt::load(data)?;
    let art = OptionsArt::load(data)?;
    let (_, world, theater) = crate::run::run_lines(
        data,
        scenario,
        ticks,
        false,
        ticks.max(1),
        &CommandLog::default(),
        None,
    )?;
    let briefing = td_assets::scenario_map::briefing(data, scenario)?;
    let game = SavedGame {
        seed: 1,
        carry: 0,
        ticks,
        world,
        view: None,
    };
    let mission = Mission {
        playing: Playing {
            info: SaveInfo {
                format: FORMAT,
                description: String::new(),
                scenario: scenario.to_string(),
                number: game.world.scenario.number,
                house: game.world.scenario.player,
            },
            game: &game,
        },
        briefing: briefing.as_bytes(),
        has_movie: true,
    };
    let mut host = Recorder {
        now: 0,
        shots,
        out,
        keys: parse_clicks(clicks)?,
        limit: 100_000,
        limit_key: Key::Other,
        sounds: Vec::new(),
    };
    let tracks = (0..td_assets::theme::THEMES.len())
        .filter(|&i| {
            let theme = td_assets::theme::THEMES[i];
            theme.normal
                && data
                    .try_read(&td_assets::theme::file_name(theme))
                    .ok()
                    .flatten()
                    .is_some()
        })
        .collect();
    let mut controls = Controls::new(
        Settings::default(),
        theater.palette.clone(),
        tracks,
        td_assets::theme::Song::Theme(td_assets::theme::AOI),
    );
    if extras {
        let map = game.world.scenario.rules;
        controls.tunes = jukebox.map_or_else(Vec::new, ListedTune::all);
        controls.extras = Some(td_assets::controls::Extras {
            has_tunes: jukebox.is_some(),
            by_map: [
                false,
                map.fog_of_war(),
                map.is_night(),
                map.suppression,
                map.aircraft_sight,
                map.new_units,
                map.sees_far(),
                map.long_guns,
                map.side_armour,
                false,
            ],
            ..Default::default()
        });
    }
    let choice = game_options(&ui, &art, &mut controls, saves, &mission, &mut host);
    let what = match choice {
        Choice::Resume => "resume".to_string(),
        Choice::Restate => "restate".to_string(),
        Choice::Abort => "abort".to_string(),
        Choice::Restart => "restart".to_string(),
        Choice::Load(loaded) => {
            let (info, saved) = *loaded;
            format!(
                "load {:?} ({}, tick {}, the same world as now: {})",
                info.description,
                info.scenario,
                saved.ticks,
                saved.world == game.world
            )
        }
    };
    println!("# {what} at tick {}", host.now);
    if controls.settings != Settings::default() {
        println!("# settings changed: {:?}", controls.settings);
    }
    if let Some(extras) = controls.extras {
        println!("# extras: {extras:?}");
    }
    host.report();
    Ok(())
}
