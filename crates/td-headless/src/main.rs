//! `td-headless`: command-line tools for rustydawn.
//!
//! For now: inspecting the file formats in your own copy of the game. Headless
//! simulation runs, replays and determinism checks join it in Phase 2.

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
    /// (its CD1 folder is used), or any folder of MIX archives.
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
    /// Load and render scenario maps (terrain templates so far).
    #[command(subcommand)]
    Map(MapCommand),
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
        /// Seed for the C runtime rand() that picks Tiberium art (the original uses
        /// the clock, so this varies from game to game).
        #[arg(long, default_value_t = 0)]
        seed: u32,
        #[arg(long, default_value_t = 1)]
        scale: u32,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Load every template icon set and every scenario map in the game data.
    Check,
    /// List a scenario's objects in layer order, in the oracle driver's `--objects`
    /// format (tools/oracle), e.g. `map objects SCG01EA`.
    Objects { scenario: String },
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
            let mut data = open_data(cli.data)?;
            match cmd {
                MapCommand::Png {
                    scenario,
                    full,
                    seed,
                    scale,
                    out,
                } => terrain::png(
                    &mut data,
                    &scenario.to_ascii_uppercase(),
                    full,
                    seed,
                    scale,
                    &out,
                ),
                MapCommand::Check => terrain::check(&mut data),
                MapCommand::Objects { scenario } => terrain::objects(&mut data, &scenario),
                MapCommand::List { campaign } => {
                    terrain::list(&data, campaign);
                    Ok(())
                }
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

fn open_data(dir: Option<PathBuf>) -> Result<td_assets::GameData> {
    let Some(dir) = dir else {
        bail!("say where the game data is with --data or RUSTYDAWN_TD_DATA");
    };
    td_assets::GameData::open(&dir)
}

fn open(path: &Path) -> Result<MixArchive<std::io::BufReader<fs::File>>> {
    MixArchive::open(path).with_context(|| format!("reading {}", path.display()))
}
