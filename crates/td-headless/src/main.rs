//! `td-headless`: command-line tools for rustydawn.
//!
//! For now: inspecting MIX archives from your own copy of the game. Headless simulation
//! runs, replays and determinism checks join it in Phase 2.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use td_formats::{MixArchive, filename_id};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Inspect MIX archives.
    #[command(subcommand)]
    Mix(MixCommand),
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
    match Cli::parse().command {
        Command::Mix(cmd) => mix(cmd),
    }
}

fn mix(cmd: MixCommand) -> Result<()> {
    match cmd {
        MixCommand::List { archive, names } => {
            let mix = open(&archive)?;
            let mut known = names_by_id(KNOWN_NAMES);
            if let Some(path) = names {
                let text = fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))?;
                known.extend(names_by_id(&text));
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

fn open(path: &Path) -> Result<MixArchive<std::io::BufReader<fs::File>>> {
    MixArchive::open(path).with_context(|| format!("reading {}", path.display()))
}

/// Filenames known to exist in the Tiberian Dawn archives. MIX archives store only
/// hashes; this list was made by hashing names found in EA's C++ source
/// (tools/gen_names.py) and keeping those that match a real entry.
const KNOWN_NAMES: &str = include_str!("../known_names.txt");

fn names_by_id(text: &str) -> HashMap<u32, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|name| (filename_id(name), name.to_ascii_uppercase()))
        .collect()
}
