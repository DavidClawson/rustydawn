//! Not in the original: the Remastered Collection's music, read from the
//! player's install (`MUSIC.MEG`) as it plays; none of it is here. Its
//! remastered recordings of this game's music and of Red Alert's, and the
//! bonus ones: newer versions, most of them by Frank Klepacki and the
//! Tiberian Sons. Its classic recordings are left out, as the game data's
//! own are the same.
//!
//! The titles are the Remaster's (`MASTERTEXTFILE_EN-US.LOC`), or made from
//! the files' names where they can't be read.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use td_formats::MsAdpcm;

use crate::remaster::Archive;

/// Which music plays: the sound controls' list, and what's picked from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Playlist {
    /// The 1995 game's, in its order.
    #[default]
    Classic,
    /// The Remaster's for this game, at random.
    Remastered,
    /// That and the Remaster's for Red Alert, at random.
    All,
}

impl Playlist {
    /// Every one, in the order the Extras dialog steps through them.
    pub const EACH: [Playlist; 3] = [Playlist::Classic, Playlist::Remastered, Playlist::All];

    /// Its name in the extras file.
    pub fn word(self) -> &'static str {
        ["classic", "remastered", "all"][self as usize]
    }

    /// The one of that name, else the classic.
    pub fn from_word(word: &str) -> Self {
        Self::EACH
            .into_iter()
            .find(|p| p.word() == word)
            .unwrap_or_default()
    }

    /// Whether it has a piece of the Remaster's.
    pub fn has(self, tune: &Tune) -> bool {
        match self {
            Playlist::Classic => false,
            Playlist::Remastered => !tune.red_alert,
            Playlist::All => true,
        }
    }
}

/// A piece of the Remaster's music.
#[derive(Debug, Clone, PartialEq)]
pub struct Tune {
    /// The file's name (`TDR_MUS_NO_MERCY`).
    pub name: String,
    pub title: String,
    /// Its length in seconds.
    pub seconds: u16,
    /// Red Alert's, not this game's.
    pub red_alert: bool,
    /// How loud to play it, so that it's about as loud as the 1995 music:
    /// these are some half as loud again, and the bonus ones nearly twice.
    pub loudness: f32,
    start: u64,
    size: u64,
}

/// The Remaster's music.
#[derive(Debug, Clone, Default)]
pub struct Jukebox {
    path: PathBuf,
    pub tunes: Vec<Tune>,
}

/// The bytes a second of the recordings' packed stereo sound.
const PACKED_RATE: u64 = 48_234;

/// A file's piece, unless it's one of the classic recordings or one of the
/// short ones for a score screen or a map of the world.
fn tune(file: &str, start: u64, size: u64, titles: &HashMap<String, String>) -> Option<Tune> {
    let name = file.rsplit(['\\', '/']).next()?.to_ascii_uppercase();
    let name = name.strip_suffix(".WAV")?;
    let (set, rest) = name.split_once("_MUS_")?;
    let red_alert = match set {
        "TDR" | "TDB" => false,
        "RAR" | "RAB" => true,
        _ => return None,
    };
    if rest.ends_with("MAP_THEME") || rest.ends_with("_SCORE") || rest.starts_with("GREAT_SHOT") {
        return None;
    }
    let title = titles
        .get(name)
        .map_or_else(|| title_of(rest), |t| plain(t));
    Some(Tune {
        name: name.to_string(),
        title,
        seconds: u16::try_from(size / PACKED_RATE).unwrap_or(u16::MAX),
        red_alert,
        loudness: if set.ends_with('B') { 0.55 } else { 0.7 },
        start,
        size,
    })
}

/// A title from a file's name: `NO_MERCY` as `No Mercy`.
fn title_of(name: &str) -> String {
    let words: Vec<String> = name
        .split('_')
        .map(|w| {
            let (first, rest) = w.split_at(w.len().min(1));
            first.to_string() + &rest.to_ascii_lowercase()
        })
        .collect();
    words.join(" ")
}

/// A title as the game's own lettering has it, without what the list says
/// anyway: `No Mercy – Tiberian Sons (Bonus)` as `No Mercy - Tiberian Sons`.
fn plain(title: &str) -> String {
    let title = title.split(" (").next().unwrap_or(title);
    title
        .replace("&&", "&")
        .replace('–', "-")
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .collect()
}

/// The music's titles by file name, from the Remaster's table of text: a
/// count, each text's three numbers (the second its length in characters,
/// the third its key's), the texts, then the keys.
fn titles(table: &[u8]) -> Option<HashMap<String, String>> {
    const KEY: &str = "TEXT_MUSIC_";
    let word = |at: usize| {
        let bytes = table.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    };
    let count = word(0)?;
    if count > table.len() / 12 {
        return None;
    }
    let lengths = (0..count)
        .map(|i| Some((word(8 + i * 12)?, word(12 + i * 12)?)))
        .collect::<Option<Vec<_>>>()?;
    let mut text_at = 4 + count * 12;
    let mut key_at = text_at + lengths.iter().map(|l| l.0 * 2).sum::<usize>();
    let mut out = HashMap::new();
    for (text, key) in lengths {
        let name = table.get(key_at..key_at + key)?;
        let units = table.get(text_at..text_at + text * 2)?;
        if let Some(name) = std::str::from_utf8(name)
            .ok()
            .and_then(|n| n.strip_prefix(KEY))
        {
            let units: Vec<u16> = units
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| u16::from_le_bytes(b))
                .collect();
            out.insert(name.to_string(), String::from_utf16_lossy(&units));
        }
        text_at += text * 2;
        key_at += key;
    }
    Some(out)
}

impl Jukebox {
    /// The music in the Remaster's `Data` folder, which is one of those
    /// above the classic data's; none if it isn't there.
    pub fn find(classic_data: &Path) -> Option<Self> {
        classic_data
            .ancestors()
            .find(|dir| dir.join("MUSIC.MEG").is_file())
            .and_then(|dir| Self::open(dir).ok())
            .filter(|j| !j.tunes.is_empty())
    }

    /// Reads what there is, but none of the sound yet.
    pub fn open(data: &Path) -> Result<Self> {
        let path = data.join("MUSIC.MEG");
        let titles = Archive::open(&data.join("CONFIG.MEG"))
            .ok()
            .and_then(|mut config| config.read("DATA\\TEXT\\MASTERTEXTFILE_EN-US.LOC"))
            .and_then(|table| titles(&table))
            .unwrap_or_default();
        let mut tunes: Vec<Tune> = Archive::open(&path)?
            .files()
            .filter_map(|(name, start, size)| tune(name, start, size, &titles))
            .collect();
        // This game's first.
        tunes.sort_by(|a, b| (a.red_alert, &a.title).cmp(&(b.red_alert, &b.title)));
        Ok(Self { path, tunes })
    }

    /// A piece's sound, still packed.
    pub fn read(&self, tune: usize) -> Result<MsAdpcm> {
        let tune = self.tunes.get(tune).context("no such piece of music")?;
        let reading = || format!("{} in {}", tune.name, self.path.display());
        let mut file = BufReader::new(File::open(&self.path).with_context(reading)?);
        file.seek(SeekFrom::Start(tune.start))
            .with_context(reading)?;
        let mut bytes = Vec::new();
        file.take(tune.size)
            .read_to_end(&mut bytes)
            .with_context(reading)?;
        MsAdpcm::from_wav(bytes).with_context(reading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_that_are_played() {
        let titles = HashMap::from([(
            "TDB_MUS_CC_THANG_FKTS".to_string(),
            "C&&C Thang – Tiberian Sons (Bonus)".to_string(),
        )]);
        let get = |name: &str| {
            tune(
                &format!("DATA\\AUDIO\\MUSIC\\{name}.WAV"),
                0,
                4_823_400,
                &titles,
            )
        };
        let remastered = get("TDR_MUS_NO_MERCY").unwrap();
        assert_eq!(remastered.title, "No Mercy");
        assert_eq!((remastered.seconds, remastered.red_alert), (100, false));
        let bonus = get("TDB_MUS_CC_THANG_FKTS").unwrap();
        assert_eq!(bonus.title, "C&C Thang - Tiberian Sons");
        assert!(get("RAR_MUS_HELL_MARCH").unwrap().red_alert);
        for not in [
            "TDC_MUS_NO_MERCY",
            "TDR_MUS_NOD_MAP_THEME",
            "RAR_MUS_MAP_THEME",
            "TDR_MUS_NOD_SCORE",
            "TDR_MUS_GREAT_SHOT_EXTENDED",
            "OTHER",
        ] {
            assert_eq!(get(not), None, "{not}");
        }
    }

    #[test]
    fn titles_from_the_table_of_text() {
        let entries = [("TEXT_MUSIC_A", "Één"), ("TEXT_OTHER", "Two")];
        let mut table = 2u32.to_le_bytes().to_vec();
        for (key, text) in entries {
            for n in [0, text.encode_utf16().count(), key.len()] {
                table.extend((n as u32).to_le_bytes());
            }
        }
        for (_, text) in entries {
            table.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        }
        for (key, _) in entries {
            table.extend(key.bytes());
        }
        let found = titles(&table).unwrap();
        assert_eq!(found, HashMap::from([("A".into(), "Één".into())]));
        assert_eq!(titles(&table[..table.len() - 1]), None);
        assert_eq!(titles(&[]), None);
    }

    #[test]
    fn playlists_read_back() {
        for list in Playlist::EACH {
            assert_eq!(Playlist::from_word(list.word()), list);
        }
        assert_eq!(Playlist::from_word("other"), Playlist::Classic);
    }
}
