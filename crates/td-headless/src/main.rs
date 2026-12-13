//! `td-headless`: command-line tools for rustydawn.
//!
//! Inspecting the file formats in your own copy of the game, and running
//! scenarios headless in the oracle's output format (tools/oracle).

mod bench;
mod brains;
mod movie;
mod run;
mod score;
mod shapes;
mod terrain;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use td_formats::{MixArchive, filename_id};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The game's classic data folder: `.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN`
    /// (its CD1 folder is used), or any folder of MIX archives. Found in the
    /// usual Steam libraries if not given.
    #[arg(long, global = true, env = "RUSTYDAWN_TD_DATA")]
    data: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Inspect MIX archives.
    #[command(subcommand)]
    Mix(MixCommand),
    /// Inspect and render keyframe shapes (.SHP and theater shapes), searched for in
    /// the game data.
    #[command(subcommand)]
    Shp(ShpCommand),
    /// A frame of the Remastered Collection's art (`MTNK 0`, `T01 0`,
    /// `CLEAR1 5`), read from the player's install: print where it sits on
    /// its canvas, and optionally save it as a PNG.
    Hd {
        /// The classic shape's name, without its extension.
        name: String,
        frame: u16,
        /// The theater, for terrain.
        #[arg(long, default_value = "TEMPERATE")]
        theater: String,
        /// A team colour to paint it in (`GOOD`, `BAD_UNIT`, ...).
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        png: Option<PathBuf>,
    },
    /// Load and render scenario maps (terrain templates so far).
    #[command(subcommand)]
    Map(MapCommand),
    /// Decode a sound (.AUD, e.g. `ACCOM1.AUD` or `MGUN2.AUD`) from the game
    /// data: print its length, and optionally save it as a WAV file.
    Aud {
        /// The sound's file name.
        name: String,
        /// Where to write a WAV file.
        #[arg(long)]
        wav: Option<PathBuf>,
    },
    /// Decode a movie (`GDI1` for GDI1.VQA) as the game shows it: print its
    /// header, and save frames as PNGs and the sound as a WAV.
    Vqa {
        /// The movie's name.
        name: String,
        /// Where to save frames: OUT-FRAME.png for each `--at`.
        #[arg(long, default_value = "movie.png")]
        png: PathBuf,
        /// The frames to save.
        #[arg(long, value_delimiter = ',')]
        at: Vec<usize>,
        /// Save the sound track here.
        #[arg(long)]
        wav: Option<PathBuf>,
    },
    /// Decode an animation (.WSA, e.g. `SCRSCN1.WSA`) from the game data: print
    /// its size and frame count, and optionally save frames as a PNG strip.
    Wsa {
        /// The animation's file name.
        name: String,
        /// The palette (.PAL) to draw with when the animation has none of its own.
        #[arg(long, default_value = "TEMPERAT.PAL")]
        pal: String,
        /// Save every Nth frame, side by side, as a PNG.
        #[arg(long)]
        png: Option<PathBuf>,
        /// For `--png`: the step between frames saved.
        #[arg(long, default_value_t = 1)]
        every: usize,
    },
    /// Play a scenario to its win (with a command log), then run the score
    /// screen without a window, saving frames of it as PNG files.
    Score {
        /// A campaign scenario (SCG01EA) or a path to a scenario .INI file.
        scenario: String,
        /// The command log that wins it.
        #[arg(long, required_unless_present = "made_up")]
        commands: Option<PathBuf>,
        /// Skip the playing: show these figures for the scenario's side,
        /// `MINUTES,LEADERSHIP,EFFICIENCY,TOTAL,GDI,NOD,CIVILIAN,GDI-BUILDINGS,
        /// NOD-BUILDINGS,CIVILIAN-BUILDINGS,MONEY` (the six losses).
        #[arg(long, conflicts_with = "commands")]
        made_up: Option<String>,
        /// The most game ticks to play.
        #[arg(long, default_value_t = 100_000)]
        ticks: u32,
        /// Where to save frames: OUT-TICK.png for each `--at`.
        #[arg(long, default_value = "score.png")]
        png: PathBuf,
        /// The score screen's ticks (1/60 s) to save.
        #[arg(long, value_delimiter = ',')]
        at: Vec<u32>,
        /// Keys: `TICK` clicks; `TICK:NAME` types NAME from TICK, a letter
        /// every half second, then presses Return.
        #[arg(long = "key")]
        keys: Vec<String>,
        /// Press Return every tick from this tick on, to end the name entry.
        #[arg(long, default_value_t = 3000)]
        limit: u32,
    },
    /// Run the map where the next mission is picked, shown after a campaign
    /// scenario (`worldmap SCG03EA`), without a window, saving frames of it
    /// as PNG files.
    Worldmap {
        /// The scenario just won, e.g. SCG03EA.
        scenario: String,
        /// Where to save frames: OUT-TICK.png for each `--at`.
        #[arg(long, default_value = "map.png")]
        png: PathBuf,
        /// The map's ticks (1/60 s) to save.
        #[arg(long, value_delimiter = ',')]
        at: Vec<u32>,
        /// Clicks, `TICK:X,Y` on the 640×400 screen.
        #[arg(long = "click")]
        clicks: Vec<String>,
        /// Press a key every tick from this tick on, to end the statistics.
        #[arg(long, default_value_t = 3000)]
        limit: u32,
    },
    /// Run the front of the game without a window: the title and main menu,
    /// then the choice of side if Start New Game is picked, saving frames as
    /// PNG files.
    Front {
        /// Where to save frames: OUT-TICK.png for each `--at`.
        #[arg(long, default_value = "front.png")]
        png: PathBuf,
        /// The ticks (1/60 s) to save.
        #[arg(long, value_delimiter = ',')]
        at: Vec<u32>,
        /// Clicks, `TICK:X,Y` on the 640×400 screen, or `TICK:up`,
        /// `TICK:down` and `TICK:return`.
        #[arg(long = "click")]
        clicks: Vec<String>,
    },
    /// Play a scenario for a while, then open the Options menu over it
    /// without a window, saving frames as PNG files.
    Options {
        scenario: String,
        /// Ticks to play first.
        #[arg(long, default_value_t = 30)]
        ticks: u32,
        /// Where games are saved.
        #[arg(long)]
        saves: PathBuf,
        /// Where to save frames: OUT-TICK.png for each `--at`.
        #[arg(long, default_value = "options.png")]
        png: PathBuf,
        /// The ticks (1/60 s) to save.
        #[arg(long, value_delimiter = ',')]
        at: Vec<u32>,
        /// Clicks, `TICK:X,Y` on the 640×400 screen, `TICK:rclick`, keys
        /// (`TICK:up`, `down`, `left`, `right`, `return`, `escape`,
        /// `backspace`, `space`), typing, `TICK:type=TEXT`, or a drag: the
        /// left button held at `TICK:hold=X,Y` after a click, then
        /// `TICK:release`.
        #[arg(long = "click")]
        clicks: Vec<String>,
        /// Offer the Extras the original never had, as td-game does.
        #[arg(long)]
        extras: bool,
    },
    /// Run Nod's choice of target, after its last mission, without a window,
    /// saving frames as PNG files.
    Finale {
        /// Where to save frames: OUT-TICK.png for each `--at`.
        #[arg(long, default_value = "finale.png")]
        png: PathBuf,
        /// The ticks (1/60 s) to save.
        #[arg(long, value_delimiter = ',')]
        at: Vec<u32>,
        /// Clicks, `TICK:X,Y` on the 640×400 screen.
        #[arg(long = "click")]
        clicks: Vec<String>,
    },
    /// Fight benchmark battles, the computer against itself, and print who
    /// wins: every unit against every other at the same cost, standard mixed
    /// battles, and each unit against its like. All of them, if none is
    /// picked.
    Bench {
        /// Every unit against every other, at the same cost.
        #[arg(long)]
        duels: bool,
        /// Standard battles of mixed forces.
        #[arg(long)]
        mixed: bool,
        /// Each unit against its like: whether the house, the side of the
        /// map or the order on the map decides it.
        #[arg(long)]
        fair: bool,
        /// How many times to fight each battle (in eights).
        #[arg(long, default_value_t = 96)]
        battles: usize,
        /// The most a side costs in the duels.
        #[arg(long, default_value_t = 6000)]
        budget: u32,
        /// Only these units in the duels, e.g. `LTNK,MTNK,ABRAMS`.
        #[arg(long, value_delimiter = ',')]
        units: Vec<String>,
        /// Try out a price, e.g. `ABRAMS=1800` (as often as wanted).
        #[arg(long = "price")]
        prices: Vec<String>,
        /// Fight at night (with the fog). GDI's side is then the player's,
        /// the only way for each side to have a sight of its own.
        #[arg(long)]
        night: bool,
        /// Fight with long sight.
        #[arg(long)]
        long_sight: bool,
        /// Fight with long guns (and long sight).
        #[arg(long)]
        long_guns: bool,
        /// Fight with side armour.
        #[arg(long)]
        side_armour: bool,
        /// Fight with suppression.
        #[arg(long)]
        suppression: bool,
        /// Save every battle's figures here too, as a table (CSV).
        #[arg(long)]
        csv: Option<PathBuf>,
    },
    /// A tournament of the computer's commanders ("brains"): each against
    /// each, with the same forces, taking turns at either side. Prints who
    /// wins, against whom, and with what.
    Brains {
        /// Only these, e.g. `Hunt,Flank`.
        #[arg(value_delimiter = ',')]
        names: Vec<String>,
        /// How many times to fight each battle (in eights).
        #[arg(long, default_value_t = 32)]
        battles: usize,
        /// Cells between the two sides at the start.
        #[arg(long, default_value_t = 30)]
        apart: i32,
        /// Fight at night (with the fog).
        #[arg(long)]
        night: bool,
        /// Fight with long guns (and long sight).
        #[arg(long)]
        long_guns: bool,
        /// Fight with side armour.
        #[arg(long)]
        side_armour: bool,
        /// Fight with suppression.
        #[arg(long)]
        suppression: bool,
        /// Not against each other: each attacks the same force on guard.
        #[arg(long, conflicts_with = "csv")]
        dug_in: bool,
        /// Save every pairing's figures here too, as a table (CSV).
        #[arg(long)]
        csv: Option<PathBuf>,
    },
    /// Play a scenario headless, printing its state each tick in the oracle
    /// driver's format (tools/oracle), e.g. `run SCG01EA 100 --objects`.
    Run {
        /// A campaign scenario (SCG01EA) or a path to a scenario .INI file.
        scenario: String,
        /// How many game ticks to run.
        ticks: u32,
        /// List every object, not just each tick's digest line.
        #[arg(long)]
        objects: bool,
        /// Only print every Nth tick (and the last).
        #[arg(long, default_value_t = 1)]
        every: u32,
        /// Run a second time and fail unless it prints exactly the same.
        #[arg(long)]
        determinism: bool,
        /// A command log to play (see `td_sim::command`): each line is the
        /// number of ticks run, then a command such as `select unit 0`.
        #[arg(long)]
        commands: Option<PathBuf>,
        /// Save the player's view of the map after the last tick as a PNG.
        #[arg(long)]
        png: Option<PathBuf>,
        /// Pixel scale factor for `--png`.
        #[arg(long, default_value_t = 1)]
        scale: u32,
        /// Draw `--png` without the shroud.
        #[arg(long)]
        unshroud: bool,
        /// Save the 1995 game's screen after the last tick as a PNG: the
        /// map at 640×400, with the tab bar and sidebar.
        #[arg(long)]
        screen: Option<PathBuf>,
        /// For `--screen`: a taller screen than the original's, with longer
        /// strips on the sidebar.
        #[arg(long, requires = "screen", default_value_t = 400)]
        screen_height: i32,
        /// For `--screen`: the map cell at the screen's top-left (kept over
        /// the map); the map's top-left corner if not given.
        #[arg(long, requires = "screen")]
        view: Option<u16>,
        /// For `--screen`: the player's finished building waiting to be put
        /// down shows its placement cursor with its corner on this cell.
        #[arg(long, requires = "screen")]
        cursor: Option<u16>,
        /// For `--screen`: the sidebar's Repair or Sell mode is on, its
        /// button lit, with its cursor over the cell `--mouse` names.
        #[arg(long, requires = "mouse", value_parser = ["repair", "sell"])]
        mode: Option<String>,
        /// For `--mode`: the cell the mouse is over.
        #[arg(long, requires = "mode")]
        mouse: Option<u16>,
        /// Save what the player hears as a WAV file: the original's mixer,
        /// at the default game speed, with the whole map on screen.
        #[arg(long)]
        sound: Option<PathBuf>,
        /// Print each sound and announcement as the oracle's `--sounds` does:
        /// `# sound TICK NAME X Y` (world pixels, -1 for none) and
        /// `# speech TICK NAME`.
        #[arg(long)]
        sounds: bool,
        /// Play with fog of war (as a command log's `rules fog` line does).
        #[arg(long)]
        fog: bool,
        /// Play at night, with the fog (as `rules night` does).
        #[arg(long)]
        night: bool,
        /// Play at night with night-vision goggles (`rules night-vision`).
        #[arg(long)]
        night_vision: bool,
        /// Play with suppression: shots pin soldiers down (`rules
        /// suppression`).
        #[arg(long)]
        suppression: bool,
        /// Play with aircraft sight: your aircraft see 3 cells around them
        /// (`rules aircraft-sight`).
        #[arg(long)]
        aircraft_sight: bool,
        /// Play with new units to build (`rules new-units`).
        #[arg(long)]
        new_units: bool,
        /// Play with long sight: both sides see much further (`rules
        /// long-sight`).
        #[arg(long)]
        long_sight: bool,
        /// Play with long guns: they reach further, miss more at a distance
        /// and hit harder close up (`rules long-guns`).
        #[arg(long)]
        long_guns: bool,
        /// Play with side armour: tanks are weaker from the side and from
        /// behind (`rules side-armour`).
        #[arg(long)]
        side_armour: bool,
    },
}

#[derive(Subcommand)]
enum MapCommand {
    /// Render a scenario's map (terrain, smudges, overlay, trees, buildings, units, infantry) to PNG, e.g.
    /// `map png SCG01EA -o map.png`.
    Png {
        scenario: String,
        /// Show the whole 64×64 map, with the area outside the playable rectangle darkened.
        #[arg(long)]
        full: bool,
        /// Only the ground, in the Remastered Collection's art (128 pixels a
        /// cell), of the playable area.
        #[arg(long)]
        hd: bool,
        /// The C runtime rand()'s starting state, which picks Tiberium art. The
        /// real single-player game starts it at 1.
        #[arg(long, default_value_t = 1)]
        seed: u32,
        #[arg(long, default_value_t = 1)]
        scale: u32,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Load every template icon set and every scenario map in the game data,
    /// and check that the map editor writes each map back unchanged.
    Check {
        /// List what the map editor finds wrong with the missions.
        #[arg(long)]
        problems: bool,
    },
    /// Change a map as the map editor does, without its window, and save it
    /// as an `.INI` and a `.BIN`: `map edit POND.INI --script pond.txt`. A
    /// file that isn't there starts as a new map.
    Edit {
        /// The map's `.INI` file.
        file: PathBuf,
        /// Start from a copy of this scenario in the game data, e.g. SCG01EA.
        #[arg(long)]
        from: Option<String>,
        /// A new map's theater: TEMPERATE, WINTER or DESERT.
        #[arg(long, default_value = "TEMPERATE", value_parser = parse_theater)]
        theater: td_data::Theater,
        /// The changes to make (see `td_assets::editor::Edit`).
        #[arg(long)]
        script: Option<PathBuf>,
    },
    /// List the scenario names in the game data.
    List {
        /// Only the single-player campaign scenarios (SCG, SCB, SCJ).
        #[arg(long)]
        campaign: bool,
    },
}

#[derive(Subcommand)]
enum ShpCommand {
    /// Print a shape's header and a count of its frame kinds.
    Info { name: String },
    /// Render frames to a PNG contact sheet.
    Png {
        name: String,
        /// The palette to colour it with.
        #[arg(long, default_value = "TEMPERAT.PAL")]
        pal: String,
        /// Only frames FIRST-LAST.
        #[arg(long, value_parser = parse_range)]
        frames: Option<(u16, u16)>,
        /// Frames per row.
        #[arg(long, default_value_t = 16)]
        cols: u16,
        /// Pixel scale factor.
        #[arg(long, default_value_t = 1)]
        scale: u32,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Decode every frame of every known shape in the game data.
    Check,
}

fn parse_theater(s: &str) -> Result<td_data::Theater, String> {
    td_data::Theater::from_name(s).ok_or_else(|| format!("no theater {s}"))
}

fn parse_range(s: &str) -> Result<(u16, u16), String> {
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let a = a.parse().map_err(|_| format!("bad frame {a}"))?;
    let b = b.parse().map_err(|_| format!("bad frame {b}"))?;
    if a > b {
        return Err(format!("{a} is after {b}"));
    }
    Ok((a, b))
}

#[derive(Subcommand)]
enum MixCommand {
    /// List an archive's index: id, offset, size and, where known, the filename.
    List {
        archive: PathBuf,
        /// A text file of extra candidate filenames, one per line, added to the
        /// built-in list. Names whose id appears in the archive are shown next to
        /// their entry.
        #[arg(long)]
        names: Option<PathBuf>,
    },
    /// Extract files by name.
    Extract {
        archive: PathBuf,
        names: Vec<String>,
        /// Directory to write into.
        #[arg(short, long, default_value = ".")]
        out: PathBuf,
    },
    /// Report which of the given archives holds each file, searching them in order.
    Find {
        name: String,
        archives: Vec<PathBuf>,
    },
    /// Print the MIX id of a filename.
    Id { names: Vec<String> },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Mix(cmd) => mix(cmd),
        Command::Map(cmd) => {
            let mut data = open_data(cli.data.clone())?;
            match cmd {
                MapCommand::Png {
                    scenario,
                    hd: true,
                    seed,
                    out,
                    ..
                } => {
                    let classic = td_assets::locate_data(cli.data.as_deref())?;
                    let dir = td_assets::remaster::RemasterArt::find(&classic)
                        .context("no Remastered art (TEXTURES_TD_SRGB.MEG) above the game data")?;
                    let mut hd = td_assets::remaster::RemasterArt::open(&dir)?;
                    let (world, art) = td_assets::scenario_map::load_map(
                        &mut data,
                        &scenario.to_ascii_uppercase(),
                        seed,
                    )?;
                    let b = world.bounds;
                    let (w, h, rgba) = hd.ground(&world, &art, b.x, b.y, b.width, b.height);
                    for name in hd.missing() {
                        println!("classic: {name}");
                    }
                    shapes::write_png(&out, w, h, &rgba)
                }
                MapCommand::Png {
                    scenario,
                    full,
                    seed,
                    scale,
                    out,
                    ..
                } => terrain::png(
                    &mut data,
                    &scenario_name(&scenario),
                    full,
                    seed,
                    scale,
                    &out,
                ),
                MapCommand::Check { problems } => terrain::check(&mut data, problems),
                MapCommand::Edit {
                    file,
                    from,
                    theater,
                    script,
                } => terrain::edit(
                    &mut data,
                    &file,
                    from.as_deref(),
                    theater,
                    script.as_deref(),
                ),
                MapCommand::List { campaign } => {
                    terrain::list(&data, campaign);
                    Ok(())
                }
            }
        }
        Command::Bench {
            duels,
            mixed,
            fair,
            battles,
            budget,
            units,
            prices,
            night,
            long_sight,
            long_guns,
            side_armour,
            suppression,
            csv,
        } => {
            let mut data = open_data(cli.data)?;
            let all = !(duels || mixed || fair);
            bench::run(
                &mut data,
                &bench::Options {
                    duels: duels || all,
                    mixed: mixed || all,
                    fair: fair || all,
                    battles,
                    budget,
                    units: &units,
                    prices: &prices,
                    rules: td_sim::fog::Rules {
                        night,
                        long_sight,
                        long_guns,
                        side_armour,
                        suppression,
                        ..Default::default()
                    },
                    csv: csv.as_deref(),
                },
            )
        }
        Command::Brains {
            names,
            battles,
            apart,
            night,
            long_guns,
            side_armour,
            suppression,
            dug_in,
            csv,
        } => {
            let mut data = open_data(cli.data)?;
            brains::run(
                &mut data,
                &brains::Options {
                    names: &names,
                    battles,
                    apart,
                    rules: td_sim::fog::Rules {
                        night,
                        long_guns,
                        side_armour,
                        suppression,
                        ..Default::default()
                    },
                    dug_in,
                    csv: csv.as_deref(),
                },
            )
        }
        Command::Run {
            scenario,
            ticks,
            objects,
            every,
            determinism,
            commands,
            png,
            scale,
            unshroud,
            screen,
            screen_height,
            view,
            cursor,
            mode,
            mouse,
            sound,
            sounds,
            fog,
            night,
            night_vision,
            suppression,
            aircraft_sight,
            new_units,
            long_sight,
            long_guns,
            side_armour,
        } => {
            let mut data = open_data(cli.data)?;
            // A campaign name, or a path to a scenario's .INI file.
            let scenario = if scenario.to_ascii_uppercase().ends_with(".INI") {
                scenario
            } else {
                scenario.to_ascii_uppercase()
            };
            let log = match commands {
                Some(path) => {
                    let text = std::fs::read_to_string(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    td_sim::command::CommandLog::parse(&text)
                        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?
                }
                None => td_sim::command::CommandLog::default(),
            };
            let mut log = log;
            log.rules.fog |= fog;
            log.rules.night |= night;
            log.rules.night_vision |= night_vision;
            log.rules.suppression |= suppression;
            log.rules.aircraft_sight |= aircraft_sight;
            log.rules.new_units |= new_units;
            log.rules.long_sight |= long_sight;
            log.rules.long_guns |= long_guns;
            log.rules.side_armour |= side_armour;
            run::run(
                &mut data,
                &scenario,
                ticks,
                objects,
                every,
                determinism,
                &log,
                png.as_deref().map(|p| (p, scale, unshroud)),
                screen.as_deref().map(|p| run::Screen {
                    height: screen_height,
                    path: p,
                    view,
                    cursor,
                    mode: mode.as_deref().zip(mouse).map(|(m, cell)| {
                        let mode = if m == "repair" {
                            td_sim::click::Mode::Repair
                        } else {
                            td_sim::click::Mode::Sell
                        };
                        (mode, cell)
                    }),
                }),
                sound.as_deref(),
                sounds,
            )
        }
        Command::Aud { name, wav } => {
            let mut data = open_data(cli.data)?;
            let bytes = data.read(&name)?;
            let aud = td_formats::Aud::from_bytes(&bytes)?;
            let channels = if aud.stereo { 2 } else { 1 };
            let frames = aud.samples.len() / channels;
            let peak = aud
                .samples
                .iter()
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or(0);
            println!(
                "{name}: {} Hz, {}, {frames} samples ({:.2} s), peak {peak}",
                aud.rate,
                if aud.stereo { "stereo" } else { "mono" },
                frames as f64 / f64::from(aud.rate.max(1)),
            );
            if let Some(path) = wav {
                fs::write(&path, wav_bytes(aud.rate, aud.stereo, &aud.samples))
                    .with_context(|| format!("writing {}", path.display()))?;
            }
            Ok(())
        }
        Command::Score {
            scenario,
            commands,
            made_up,
            ticks,
            png,
            at,
            keys,
            limit,
        } => {
            let mut data = open_data(cli.data)?;
            let scenario = scenario.to_ascii_uppercase();
            let won = match (made_up, commands) {
                (Some(figures), _) => score::made_up(&scenario, &figures)?,
                (None, Some(commands)) => {
                    let text = std::fs::read_to_string(&commands)
                        .with_context(|| format!("reading {}", commands.display()))?;
                    let log = td_sim::command::CommandLog::parse(&text)
                        .map_err(|e| anyhow::anyhow!("{}: {e}", commands.display()))?;
                    score::won(&mut data, &scenario, ticks, &log)?
                }
                (None, None) => bail!("give --commands or --made-up"),
            };
            score::score(&mut data, &won, &png, &at, &keys, limit)
        }
        Command::Worldmap {
            scenario,
            png,
            at,
            clicks,
            limit,
        } => {
            let mut data = open_data(cli.data)?;
            score::map(
                &mut data,
                &scenario.to_ascii_uppercase(),
                &png,
                &at,
                &clicks,
                limit,
            )
        }
        Command::Front { png, at, clicks } => {
            let mut data = open_data(cli.data)?;
            score::front(&mut data, &png, &at, &clicks)
        }
        Command::Options {
            scenario,
            ticks,
            saves,
            png,
            at,
            clicks,
            extras,
        } => {
            let classic = td_assets::locate_data(cli.data.as_deref())?;
            let jukebox = td_assets::jukebox::Jukebox::find(&classic);
            let mut data = open_data(cli.data)?;
            score::options(
                &mut data,
                &scenario,
                ticks,
                &saves,
                &png,
                &at,
                &clicks,
                extras,
                jukebox.as_ref(),
            )
        }
        Command::Finale { png, at, clicks } => {
            let mut data = open_data(cli.data)?;
            score::finale(&mut data, &png, &at, &clicks)
        }
        Command::Vqa { name, png, at, wav } => {
            let mut data = open_data(cli.data)?;
            movie::vqa(
                &mut data,
                &name.to_ascii_uppercase(),
                &png,
                &at,
                wav.as_deref(),
            )
        }
        Command::Wsa {
            name,
            pal,
            png,
            every,
        } => {
            let mut data = open_data(cli.data)?;
            shapes::wsa(&mut data, &name, &pal, png.as_deref(), every)
        }
        Command::Hd {
            name,
            frame,
            theater,
            team,
            png,
        } => {
            let classic = td_assets::locate_data(cli.data.as_deref())?;
            let dir = td_assets::remaster::RemasterArt::find(&classic)
                .context("no Remastered art (TEXTURES_TD_SRGB.MEG) above the game data")?;
            let mut art = td_assets::remaster::RemasterArt::open(&dir)?;
            let theater = td_data::Theater::from_name(&theater).context("unknown theater")?;
            let hd = art
                .frame(theater, &name, frame)
                .with_context(|| format!("no art for {name} frame {frame}"))?;
            println!(
                "{name} {frame}: {}×{} at ({}, {}) of a {}×{} canvas",
                hd.width, hd.height, hd.offset.0, hd.offset.1, hd.canvas.0, hd.canvas.1
            );
            let mut rgba = hd.rgba.clone();
            if let Some(team) = team {
                let colour = art.team(&team).context("unknown team colour")?;
                td_assets::remaster::recolor(&mut rgba, &colour);
            }
            match png {
                Some(path) => shapes::write_png(&path, hd.width, hd.height, &rgba),
                None => Ok(()),
            }
        }
        Command::Shp(cmd) => {
            let mut data = open_data(cli.data)?;
            match cmd {
                ShpCommand::Info { name } => shapes::info(&mut data, &name),
                ShpCommand::Png {
                    name,
                    pal,
                    frames,
                    cols,
                    scale,
                    out,
                } => shapes::png(&mut data, &name, &pal, frames, cols, scale, &out),
                ShpCommand::Check => shapes::check(&mut data),
            }
        }
    }
}

fn mix(cmd: MixCommand) -> Result<()> {
    match cmd {
        MixCommand::List { archive, names } => {
            let mix = open(&archive)?;
            let mut known = td_assets::game_data::names_by_id(td_assets::game_data::KNOWN_NAMES);
            if let Some(path) = names {
                let text = fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))?;
                known.extend(td_assets::game_data::names_by_id(&text));
            }
            let index = mix.index();
            println!(
                "{}: {:?}, {} files, {} data bytes",
                archive.display(),
                index.format(),
                index.entries().len(),
                index.data_size()
            );
            for e in index.entries() {
                let name = known.get(&e.id).map(String::as_str).unwrap_or("");
                println!("{:08X} {:>10} {:>10}  {name}", e.id, e.offset, e.size);
            }
            if !known.is_empty() {
                let named = index
                    .entries()
                    .iter()
                    .filter(|e| known.contains_key(&e.id))
                    .count();
                println!("{named} of {} entries named", index.entries().len());
            }
        }
        MixCommand::Extract {
            archive,
            names,
            out,
        } => {
            let mut mix = open(&archive)?;
            fs::create_dir_all(&out)?;
            for name in names {
                let Some(bytes) = mix.read(&name)? else {
                    bail!("{name} is not in {}", archive.display());
                };
                let dest = out.join(name.to_ascii_uppercase());
                fs::write(&dest, &bytes)?;
                println!("{} ({} bytes)", dest.display(), bytes.len());
            }
        }
        MixCommand::Find { name, archives } => {
            let id = filename_id(&name);
            let mut found = false;
            for path in &archives {
                let mix = open(path)?;
                if let Some(e) = mix.index().find(id) {
                    println!("{}: {name} ({} bytes)", path.display(), e.size);
                    found = true;
                }
            }
            if !found {
                bail!("{name} ({id:08X}) is in none of the archives");
            }
        }
        MixCommand::Id { names } => {
            for name in names {
                println!("{:08X}  {name}", filename_id(&name));
            }
        }
    }
    Ok(())
}

/// A campaign name in capitals, or a path to a scenario's .INI file as it is.
fn scenario_name(scenario: &str) -> String {
    if scenario.to_ascii_uppercase().ends_with(".INI") {
        scenario.to_string()
    } else {
        scenario.to_ascii_uppercase()
    }
}

fn open_data(dir: Option<PathBuf>) -> Result<td_assets::GameData> {
    let dir = td_assets::locate_data(dir.as_deref())?;
    td_assets::GameData::open(&dir)
}

fn open(path: &Path) -> Result<MixArchive<std::io::BufReader<fs::File>>> {
    MixArchive::open(path).with_context(|| format!("reading {}", path.display()))
}

/// Sound as a 16-bit PCM WAV file (interleaved if stereo).
pub(crate) fn wav_bytes(rate: u32, stereo: bool, samples: &[i16]) -> Vec<u8> {
    let channels: u16 = if stereo { 2 } else { 1 };
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend(b"RIFF");
    out.extend((36 + data_len).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data_len.to_le_bytes());
    for s in samples {
        out.extend(s.to_le_bytes());
    }
    out
}
