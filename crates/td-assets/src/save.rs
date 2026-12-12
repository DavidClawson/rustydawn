//! Saved games: `SAVEGAME.000`, `SAVEGAME.001` and on, as the original
//! named them, in the user's data folder.
//!
//! A file starts with a line naming it, then a line of JSON with what the
//! load dialog lists (the description, the scenario, the side), so the list
//! is read without the rest; then the game itself, compressed JSON: the
//! [`World`] whole, and what reloading the mission's art needs (the
//! scenario, the starting seed, the money carried over into it).
//!
//! The original wrote its objects' memory, pointers coded as numbers. The
//! world here is plain data, its references already numbers (heap slots
//! and table places), so it's saved as it is: loading gives back the same
//! world, and the game goes on tick for tick as it would have.
//!
//! A save is only good for the build that wrote it: the world's shape
//! changes as more of the game is ported. [`FORMAT`] goes up when it
//! does, and an older file is listed but can't be loaded, as the
//! original's "(old)" games were.
//!
//! port: SAVELOAD.CPP Save_Game, Load_Game, Get_Savefile_Info

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use td_sim::house::House;
use td_sim::world::World;

/// The save files' format. Saves of any other format are listed as old.
///
/// 2: buildings keep whether they were captured, and whose side's things
/// they make.
pub const FORMAT: u32 = 2;

/// A save file's first line.
const MAGIC: &str = "rustydawn saved game";

/// The longest description, in characters (C++ `DESCRIP_MAX` less the
/// line end and the end of the string).
///
/// port: DEFINES.H DESCRIP_MAX
pub const DESCRIPTION_MAX: usize = 40 - 4;

/// What the load dialog lists of a save.
///
/// port: LOADDLG.H FileEntryClass
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveInfo {
    pub format: u32,
    pub description: String,
    /// The scenario: a campaign name or a path to an `.INI` file.
    pub scenario: String,
    /// The scenario's number (C++ `Scenario`).
    pub number: u16,
    /// The player's side.
    pub house: House,
}

/// A game, saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGame {
    /// The C runtime `rand()`'s state the mission started with.
    pub seed: u32,
    /// The money carried over into the mission.
    pub carry: i32,
    /// Ticks played.
    pub ticks: u32,
    pub world: World,
    /// Where the view was: the middle of the window, in pixels from the
    /// middle of the playable area (the front end's to place).
    #[serde(default)]
    pub view: Option<[f32; 2]>,
}

/// A save file found: its number, its info (`None` if it can't be read),
/// and when it was written.
#[derive(Debug, Clone)]
pub struct SaveFile {
    pub id: u32,
    pub info: Option<SaveInfo>,
    pub written: std::time::SystemTime,
}

impl SaveFile {
    /// Whether this build can load it.
    pub fn valid(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.format == FORMAT)
    }
}

/// The file a save numbered `id` is kept in.
///
/// port: SAVELOAD.CPP Save_Game (`sprintf(name, "SAVEGAME.%03d", id)`)
pub fn save_path(dir: &Path, id: u32) -> PathBuf {
    dir.join(format!("SAVEGAME.{id:03}"))
}

/// Writes a game to `path`.
///
/// port: SAVELOAD.CPP Save_Game
pub fn write_save(path: &Path, info: &SaveInfo, game: &SavedGame) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Written beside it and moved over it, so a failed save leaves the
    // old one.
    let partial = path.with_extension("partial");
    let write = || -> Result<()> {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&partial)?);
        writeln!(file, "{MAGIC}")?;
        serde_json::to_writer(&mut file, info)?;
        writeln!(file)?;
        let mut body = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        serde_json::to_writer(&mut body, game)?;
        body.finish()?.flush()?;
        Ok(())
    };
    write()
        .and_then(|()| Ok(std::fs::rename(&partial, path)?))
        .with_context(|| format!("saving to {}", path.display()))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })
}

/// Reads a save's info, without the game, whatever build saved it.
///
/// port: SAVELOAD.CPP Get_Savefile_Info
pub fn read_info(path: &Path) -> Result<SaveInfo> {
    let mut file = BufReader::new(std::fs::File::open(path)?);
    read_header(&mut file).with_context(|| format!("reading {}", path.display()))
}

fn read_header(file: &mut impl BufRead) -> Result<SaveInfo> {
    let mut line = String::new();
    file.read_line(&mut line)?;
    if line.trim_end() != MAGIC {
        bail!("not a saved game");
    }
    line.clear();
    file.read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// Reads a saved game.
///
/// port: SAVELOAD.CPP Load_Game
pub fn read_save(path: &Path) -> Result<(SaveInfo, SavedGame)> {
    let read = || -> Result<_> {
        let mut file = BufReader::new(std::fs::File::open(path)?);
        let info = read_header(&mut file)?;
        if info.format != FORMAT {
            bail!(
                "saved by a different build (format {}, not {FORMAT})",
                info.format
            );
        }
        let mut json = Vec::new();
        flate2::read::GzDecoder::new(file).read_to_end(&mut json)?;
        let game = serde_json::from_slice(&json)
            .context("saved by a different build (the game doesn't fit this one's)")?;
        Ok((info, game))
    };
    read().with_context(|| format!("loading {}", path.display()))
}

/// The save files in `dir`, newest first.
///
/// port: LOADDLG.CPP LoadOptionsClass::Fill_List (`_dos_findfirst("SAVEGAME.*")`,
/// sorted by `Compare`)
pub fn list_saves(dir: &Path) -> Vec<SaveFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut saves: Vec<SaveFile> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let id = name.to_str()?.strip_prefix("SAVEGAME.")?.parse().ok()?;
            let written = entry.metadata().ok()?.modified().ok()?;
            Some(SaveFile {
                id,
                info: read_info(&entry.path()).ok(),
                written,
            })
        })
        .collect();
    saves.sort_by(|a, b| b.written.cmp(&a.written).then(a.id.cmp(&b.id)));
    saves
}

/// The lowest number no save in the list has: the empty slot's.
///
/// port: LOADDLG.CPP LoadOptionsClass::Fill_List (the empty slot's ID)
pub fn free_id(saves: &[SaveFile]) -> u32 {
    (0..)
        .find(|id| saves.iter().all(|s| s.id != *id))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustydawn-save-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn world() -> World {
        let ini = td_formats::Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let bounds = td_sim::map::MapBounds {
            x: 1,
            y: 1,
            width: 10,
            height: 10,
        };
        let mut world = World::new(
            td_sim::scenario::ScenarioInfo::new("SCG01EA", &ini),
            bounds,
            td_data::Theater::Temperate,
            1,
        );
        world.credits[House::Good as usize] = 1234;
        world
    }

    fn info(description: &str) -> SaveInfo {
        SaveInfo {
            format: FORMAT,
            description: description.to_string(),
            scenario: "SCG01EA".to_string(),
            number: 1,
            house: House::Good,
        }
    }

    #[test]
    fn a_save_reads_back_as_written() {
        let dir = scratch("back");
        let game = SavedGame {
            seed: 7,
            carry: 300,
            ticks: 12,
            world: world(),
            view: Some([12.0, -3.5]),
        };
        let path = save_path(&dir, 3);
        write_save(&path, &info("first"), &game).unwrap();
        assert_eq!(path.file_name().unwrap(), "SAVEGAME.003");
        assert_eq!(read_info(&path).unwrap(), info("first"));
        let (read, back) = read_save(&path).unwrap();
        assert_eq!(read, info("first"));
        assert_eq!(back, game);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// With everything the original never had: a game saved in the middle of
    /// a fight goes on exactly as the one that wasn't.
    #[test]
    fn a_saved_fight_goes_on_the_same() {
        let dir = scratch("fight");
        let ini = td_formats::Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MRAPGL,256,1300,64,Guard,None\r\n\
              1=GoodGuy,MRAPMG,256,1940,64,Guard,None\r\n\
              2=GoodGuy,ABRAMS,256,1428,64,Guard,None\r\n\
              3=BadGuy,LTNK,256,1437,192,Hunt,None\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1942,0,Guard,0,None\r\n\
              1=GoodGuy,E3,256,1942,1,Guard,0,None\r\n\
              2=BadGuy,E1,256,1306,0,Hunt,192,None\r\n\
              3=BadGuy,E3,256,1308,0,Hunt,192,None\r\n\
              4=BadGuy,E1,256,1306,1,Hunt,192,None\r\n",
        );
        let bounds = td_sim::map::MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        let scenario = td_sim::scenario::ScenarioInfo::new("SCG05EA", &ini);
        let mut world = World::new(scenario, bounds, td_data::Theater::Temperate, 1);
        td_sim::unit::read_ini(&ini, &mut world);
        td_sim::infantry::read_ini(&ini, &mut world);
        let log = td_sim::command::CommandLog::parse(
            "rules long-guns\nrules suppression\nrules new-units\n\
             5 select infantry 0\n5 select infantry 1\n5 click unit 1\n\
             150 clear\n150 select unit 1\n150 click unit 1\n",
        )
        .unwrap();
        world.set_rules(log.rules);
        let mut midway = None;
        let (mut aboard, mut flying) = (false, false);
        for tick in 0..400 {
            world.tick(&log.at(tick));
            aboard |= !world.units[1].cargo.is_empty();
            // In the middle of a burst, with a soldier aboard.
            if midway.is_none() && aboard && world.bullets.len() > 1 {
                flying = true;
                let game = SavedGame {
                    seed: 7,
                    carry: 0,
                    ticks: tick + 1,
                    world: world.clone(),
                    view: None,
                };
                let path = save_path(&dir, 1);
                write_save(&path, &info("fight"), &game).unwrap();
                midway = Some((tick + 1, read_save(&path).unwrap().1.world));
            }
        }
        assert!(aboard && flying);
        let (from, mut back) = midway.unwrap();
        for tick in from..400 {
            back.tick(&log.at(tick));
        }
        assert!(back == world);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same with a drone up, which its team and it each know of.
    #[test]
    fn a_saved_drone_flies_on() {
        let dir = scratch("drone");
        let ini = td_formats::Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,UAVTEAM,256,1942,0,Guard,0,None\r\n",
        );
        let bounds = td_sim::map::MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        let scenario = td_sim::scenario::ScenarioInfo::new("SCG05EA", &ini);
        let mut world = World::new(scenario, bounds, td_data::Theater::Temperate, 1);
        td_sim::infantry::read_ini(&ini, &mut world);
        let log = td_sim::command::CommandLog::parse(
            "rules new-units\n2 select infantry 0\n3 drone 1950\n",
        )
        .unwrap();
        world.set_rules(log.rules);
        for tick in 0..60 {
            world.tick(&log.at(tick));
        }
        assert_eq!(world.aircraft.len(), 1);
        let game = SavedGame {
            seed: 7,
            carry: 0,
            ticks: 60,
            world: world.clone(),
            view: None,
        };
        let path = save_path(&dir, 1);
        write_save(&path, &info("drone"), &game).unwrap();
        let mut back = read_save(&path).unwrap().1.world;
        // Past a change of battery.
        for tick in 60..1500 {
            world.tick(&log.at(tick));
            back.tick(&log.at(tick));
        }
        assert!(back == world);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same with a tank half repaired, and another waiting for the bay.
    #[test]
    fn a_saved_repair_goes_on() {
        let dir = scratch("repair");
        let ini = td_formats::Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[STRUCTURES]\r\n\
              0=GoodGuy,FIX,256,1300,0,None\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,128,1493,0,Guard,None\r\n\
              1=GoodGuy,JEEP,128,1495,0,Guard,None\r\n",
        );
        let bounds = td_sim::map::MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        let scenario = td_sim::scenario::ScenarioInfo::new("SCG05EA", &ini);
        let mut world = World::new(scenario, bounds, td_data::Theater::Temperate, 1);
        td_sim::building::read_ini(&ini, &mut world);
        td_sim::unit::read_ini(&ini, &mut world);
        world.credits[House::Good as usize] = 2000;
        let log = td_sim::command::CommandLog::parse(
            "2 select unit 0\n2 select unit 1\n2 click building 0\n",
        )
        .unwrap();
        for tick in 0..400 {
            world.tick(&log.at(tick));
        }
        assert!((201..400).contains(&world.units[0].strength));
        let game = SavedGame {
            seed: 7,
            carry: 0,
            ticks: 400,
            world: world.clone(),
            view: None,
        };
        let path = save_path(&dir, 1);
        write_save(&path, &info("repair"), &game).unwrap();
        let mut back = read_save(&path).unwrap().1.world;
        for _ in 400..2500 {
            world.tick(&[]);
            back.tick(&[]);
        }
        assert!(world.units[0].strength >= 400 && world.units[1].strength >= 150);
        assert!(back == world);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_list_has_every_save_and_the_empty_slot_the_first_gap() {
        let dir = scratch("list");
        let game = SavedGame {
            seed: 1,
            carry: 0,
            ticks: 0,
            world: world(),
            view: Some([12.0, -3.5]),
        };
        for id in [0, 1, 3] {
            write_save(&save_path(&dir, id), &info(&format!("game {id}")), &game).unwrap();
        }
        std::fs::write(save_path(&dir, 5), "something else").unwrap();
        std::fs::write(dir.join("NOTASAVE.TXT"), "").unwrap();
        let saves = list_saves(&dir);
        let mut ids: Vec<u32> = saves.iter().map(|s| s.id).collect();
        ids.sort();
        assert_eq!(ids, [0, 1, 3, 5]);
        let not_one = saves.iter().find(|s| s.id == 5).unwrap();
        assert!(not_one.info.is_none() && !not_one.valid());
        assert!(saves.iter().filter(|s| s.id != 5).all(SaveFile::valid));
        assert_eq!(free_id(&saves), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
