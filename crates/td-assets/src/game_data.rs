//! The player's game data: every MIX archive in one folder, searched in the order the
//! game itself registers them.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use td_formats::{MixArchive, filename_id};

/// The Win95 release's override archives, searched before the rest, in the order
/// Init_Game opens them (INIT.CPP). The rest follow alphabetically.
const OVERRIDE_ORDER: [&str; 4] = ["CCLOCAL.MIX", "UPDATE.MIX", "UPDATA.MIX", "UPDATEC.MIX"];

/// Filenames known to exist in the Tiberian Dawn archives. MIX archives store only
/// hashes; this list was made by hashing names found in EA's C++ source
/// (tools/gen_names.py) and keeping those that match a real entry.
pub const KNOWN_NAMES: &str = include_str!("../known_names.txt");

pub fn names_by_id(text: &str) -> HashMap<u32, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|name| (filename_id(name), name.to_ascii_uppercase()))
        .collect()
}

pub struct GameData {
    archives: Vec<(String, MixArchive<BufReader<File>>)>,
}

impl GameData {
    /// Opens every MIX in `dir`. If `dir` has a `CD1` folder (the Remastered layout of
    /// `.../CNCDATA/TIBERIAN_DAWN`), that is used, and then the movies of the
    /// other discs (`CD2/MOVIES.MIX`, Nod's, and `CD3/MOVIES.MIX`, the Covert
    /// Operations'), and the Covert Operations' music (`CD3/SCORES.MIX`),
    /// searched after it.
    pub fn open(dir: &Path) -> Result<Self> {
        let root = dir;
        let dir = if dir.join("CD1").is_dir() {
            dir.join("CD1")
        } else {
            dir.to_path_buf()
        };
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .with_context(|| format!("reading {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mix")))
            .collect();
        let name_of = |p: &PathBuf| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .to_ascii_uppercase()
        };
        let rank = |n: &str| {
            OVERRIDE_ORDER
                .iter()
                .position(|o| *o == n)
                .unwrap_or(OVERRIDE_ORDER.len())
        };
        paths.sort_by_key(|p| {
            let n = name_of(p);
            (rank(&n), n)
        });
        if paths.is_empty() {
            bail!("no MIX archives in {}", dir.display());
        }
        let archives = paths
            .iter()
            .map(|p| {
                let mix =
                    MixArchive::open(p).with_context(|| format!("reading {}", p.display()))?;
                Ok((name_of(p), mix))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut archives = archives;
        if root.join("CD1").is_dir() {
            for (cd, file) in [
                ("CD2", "MOVIES.MIX"),
                ("CD3", "MOVIES.MIX"),
                ("CD3", "SCORES.MIX"),
            ] {
                let path = root.join(cd).join(file);
                if path.is_file() {
                    let mix = MixArchive::open(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    archives.push((format!("{cd}/{file}"), mix));
                }
            }
        }
        Ok(Self { archives })
    }

    /// Reads a file from the first archive that holds it.
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        self.try_read(name)?
            .with_context(|| format!("{name} is in none of the archives"))
    }

    /// Like [`GameData::read`], but `Ok(None)` if no archive holds the file
    /// (MixFileClass::Retrieve returning NULL).
    pub fn try_read(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        for (archive, mix) in &mut self.archives {
            if let Some(bytes) = mix
                .read(name)
                .with_context(|| format!("reading {name} from {archive}"))?
            {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    /// Whether some archive holds the file (CCFileClass::Is_Available).
    pub fn has(&self, name: &str) -> bool {
        self.archives
            .iter()
            .any(|(_, mix)| mix.index().find_name(name).is_some())
    }

    /// Every entry with a known name: (archive, filename).
    pub fn named_entries(&self) -> Vec<(String, String)> {
        let known = names_by_id(KNOWN_NAMES);
        let mut out = Vec::new();
        for (archive, mix) in &self.archives {
            for e in mix.index().entries() {
                if let Some(name) = known.get(&e.id) {
                    out.push((archive.clone(), name.clone()));
                }
            }
        }
        out
    }

    /// Reads an entry from one named archive.
    pub fn read_from(&mut self, archive: &str, name: &str) -> Result<Vec<u8>> {
        let (_, mix) = self
            .archives
            .iter_mut()
            .find(|(a, _)| a == archive)
            .with_context(|| format!("no archive {archive}"))?;
        mix.read(name)?
            .with_context(|| format!("{name} is not in {archive}"))
    }
}
