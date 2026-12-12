//! The things on a map, for the editor: buildings, vehicles, soldiers,
//! trees and rocks, overlays (Tiberium, walls, crates), craters and
//! waypoints. Each is one line of the scenario's INI, changed in place, so
//! what a line says that the editor doesn't change (its trigger, say) is
//! kept.
//!
//! The game puts down nearly anything a scenario lists, one thing on top of
//! another, and leaves the rest out without a word. The editor refuses both,
//! and says why; but only for what it puts down itself. What a map already
//! has is left as it is.
//!
//! port: the sections' formats are the game's (the Read_INI functions) and
//! EA's map editor's (CnCTDRAMapEditor GamePlugin.cs SaveINI)

use anyhow::{Context, Result, bail, ensure};
use td_data::{
    BuildingType, InfantryType, LandType, OverlayType, SmudgeType, TEMPLATE_NONE, TemplateType,
    TerrainType, UnitType,
};
use td_formats::atoi;
use td_sim::building::placement_cells;
use td_sim::coord::spot_index;
use td_sim::house::House;
use td_sim::mission::Mission;
use td_sim::trigger::WAYPT_COUNT;
use td_sim::world::{BUILDING_MAX, INFANTRY_MAX, TERRAIN_MAX, UNIT_MAX};

use crate::editor::MapDoc;

/// The name Tiberium is painted by: each cell gets one of its twelve looks.
pub const TIBERIUM: &str = "TI";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Building,
    Vehicle,
    Soldier,
    /// Trees and rocks.
    Terrain,
    /// Tiberium, walls, crates, roads, fields.
    Overlay,
    /// Craters and scorch marks.
    Smudge,
    Waypoint,
}

impl Kind {
    /// All of them, what's drawn on top first.
    pub const ALL: [Kind; 7] = [
        Kind::Waypoint,
        Kind::Soldier,
        Kind::Vehicle,
        Kind::Building,
        Kind::Terrain,
        Kind::Overlay,
        Kind::Smudge,
    ];

    pub fn section(self) -> &'static str {
        match self {
            Kind::Building => "STRUCTURES",
            Kind::Vehicle => "UNITS",
            Kind::Soldier => "INFANTRY",
            Kind::Terrain => "TERRAIN",
            Kind::Overlay => "OVERLAY",
            Kind::Smudge => "SMUDGE",
            Kind::Waypoint => "Waypoints",
        }
    }

    /// The word for it in edit scripts.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Building => "building",
            Kind::Vehicle => "vehicle",
            Kind::Soldier => "soldier",
            Kind::Terrain => "tree",
            Kind::Overlay => "overlay",
            Kind::Smudge => "smudge",
            Kind::Waypoint => "waypoint",
        }
    }

    pub fn from_word(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.word() == word)
    }

    /// It's a house's.
    pub fn is_owned(self) -> bool {
        matches!(self, Kind::Building | Kind::Vehicle | Kind::Soldier)
    }

    /// Painted cell by cell, rather than put down one by one.
    pub fn is_painted(self) -> bool {
        matches!(self, Kind::Overlay | Kind::Smudge)
    }

    /// The type's name as the game has it, if there is such a type.
    pub fn type_name(self, name: &str) -> Option<&'static str> {
        match self {
            Kind::Building => BuildingType::from_name(name).map(|t| t.name),
            Kind::Vehicle => UnitType::from_name(name).map(|t| t.name),
            Kind::Soldier => InfantryType::from_name(name).map(|t| t.name),
            Kind::Terrain => TerrainType::from_name(name).map(|t| t.name),
            Kind::Overlay if name.eq_ignore_ascii_case(TIBERIUM) => Some(TIBERIUM),
            Kind::Overlay => OverlayType::from_name(name).map(|t| t.name),
            Kind::Smudge => SmudgeType::from_name(name).map(|t| t.name),
            Kind::Waypoint => None,
        }
    }
}

/// Whose a thing is, and how it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub house: House,
    /// Out of 256.
    pub strength: u16,
    /// 0 is north, 64 east, 128 south, 192 west.
    pub dir: u8,
    pub mission: Mission,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            house: House::Good,
            strength: 256,
            dir: 0,
            mission: Mission::Guard,
        }
    }
}

/// A thing on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thing {
    pub kind: Kind,
    /// Its line's key in the kind's section.
    pub key: String,
    /// Its type; a waypoint's number.
    pub name: String,
    pub x: i32,
    pub y: i32,
    /// Which of a cell's five places a soldier stands in: the middle, then
    /// the top left, top right, bottom left and bottom right.
    pub spot: u8,
    pub settings: Settings,
}

/// Where in a line each of its fields is.
struct Fields {
    strength: usize,
    cell: usize,
    spot: Option<usize>,
    dir: usize,
    mission: Option<usize>,
}

fn fields(kind: Kind) -> Option<Fields> {
    Some(match kind {
        Kind::Building => Fields {
            strength: 2,
            cell: 3,
            spot: None,
            dir: 4,
            mission: None,
        },
        Kind::Vehicle => Fields {
            strength: 2,
            cell: 3,
            spot: None,
            dir: 4,
            mission: Some(5),
        },
        Kind::Soldier => Fields {
            strength: 2,
            cell: 3,
            spot: Some(4),
            dir: 6,
            mission: Some(5),
        },
        _ => return None,
    })
}

/// A cell's offset from a type's first cell, as steps across and down.
fn step(offset: i32) -> (i32, i32) {
    let down = (offset + 32).div_euclid(64);
    (offset - down * 64, down)
}

/// The cells a type stands on, as steps from where it's put. For a building
/// `with_bib` adds the apron in front, which things can stand on but no
/// other building.
pub fn footprint(kind: Kind, name: &str, with_bib: bool) -> Vec<(i32, i32)> {
    let offsets = |list: &[i16]| list.iter().map(|&o| step(i32::from(o))).collect();
    match kind {
        Kind::Building => match BuildingType::from_name(name) {
            Some(t) if with_bib => {
                let mut cells: Vec<_> = placement_cells(t, 0).into_iter().map(step).collect();
                cells.sort_unstable();
                cells.dedup();
                cells
            }
            Some(t) => offsets(t.occupy),
            None => Vec::new(),
        },
        Kind::Terrain => TerrainType::from_name(name).map_or(Vec::new(), |t| offsets(t.occupy)),
        _ => vec![(0, 0)],
    }
}

/// Which of a cell's five places a point in it is nearest, in pixels from
/// its corner.
pub fn spot_at(x: i32, y: i32) -> u8 {
    let lepton = |p: i32| (p.clamp(0, 23) * 256 / 24) as u32;
    spot_index(lepton(y) << 16 | lepton(x))
}

impl MapDoc {
    pub(crate) fn cell_of(&self, x: i32, y: i32) -> i32 {
        y * self.size().0 + x
    }

    pub(crate) fn on_map(&self, x: i32, y: i32) -> bool {
        let (w, h) = self.size();
        (0..w).contains(&x) && (0..h).contains(&y)
    }

    /// A kind's things, in the file's order. Lines the game would leave out
    /// (an unknown type, say) aren't among them.
    pub fn things(&self, kind: Kind) -> Vec<Thing> {
        self.ini()
            .entries(kind.section())
            .into_iter()
            .filter_map(|(key, value)| self.thing(kind, key, value))
            .collect()
    }

    fn thing(&self, kind: Kind, key: &str, value: &str) -> Option<Thing> {
        let parts: Vec<&str> = value.split(',').map(str::trim).collect();
        let part = |i: usize| parts.get(i).copied().unwrap_or_default();
        let mut settings = Settings::default();
        let mut spot = 0;
        let (name, cell) = match kind {
            Kind::Building | Kind::Vehicle | Kind::Soldier => {
                let f = fields(kind)?;
                settings = Settings {
                    house: House::from_name(part(0))?,
                    strength: atoi(part(f.strength)).clamp(0, 256) as u16,
                    dir: atoi(part(f.dir)) as u8,
                    mission: f
                        .mission
                        .and_then(|m| Mission::from_name(part(m)))
                        .unwrap_or(Mission::Guard),
                };
                if let Some(s) = f.spot {
                    spot = u8::try_from(atoi(part(s))).ok().filter(|&s| s < 5)?;
                }
                (kind.type_name(part(1))?.to_string(), atoi(part(f.cell)))
            }
            Kind::Terrain | Kind::Overlay => (kind.type_name(part(0))?.to_string(), atoi(key)),
            Kind::Smudge => (kind.type_name(part(0))?.to_string(), atoi(part(1))),
            Kind::Waypoint => {
                let n: usize = key.parse().ok().filter(|&n| n < WAYPT_COUNT)?;
                (n.to_string(), atoi(value))
            }
        };
        let (x, y) = (
            cell.rem_euclid(self.size().0),
            cell.div_euclid(self.size().0),
        );
        self.on_map(x, y).then(|| Thing {
            kind,
            key: key.to_string(),
            name,
            x,
            y,
            spot,
            settings,
        })
    }

    pub fn thing_with(&self, kind: Kind, key: &str) -> Option<Thing> {
        let value = self.ini().get(kind.section(), key)?;
        self.thing(kind, key, value)
    }

    /// The thing of a kind at a cell; the soldier standing nearest `spot`,
    /// if there are several.
    pub fn thing_at(&self, kind: Kind, x: i32, y: i32, spot: u8) -> Option<Thing> {
        let mut found: Vec<Thing> = self
            .things(kind)
            .into_iter()
            .filter(|t| {
                footprint(kind, &t.name, false)
                    .into_iter()
                    .any(|(dx, dy)| (t.x + dx, t.y + dy) == (x, y))
            })
            .collect();
        // (The last one's on top.)
        let at = found
            .iter()
            .rposition(|t| t.spot == spot)
            .or(found.len().checked_sub(1))?;
        Some(found.swap_remove(at))
    }

    /// What the ground at a cell is.
    pub fn land(&self, x: i32, y: i32) -> LandType {
        let Some([ttype, icon]) = self.ground(x, y) else {
            return LandType::Clear;
        };
        match TemplateType::get(ttype) {
            Some(t) if ttype != TEMPLATE_NONE && t.alt_icons.contains(&icon) => t.alt_land,
            Some(t) if ttype != TEMPLATE_NONE => t.land,
            _ => LandType::Clear,
        }
    }

    /// Why a thing can't be put somewhere, if it can't. `moving` is its key,
    /// if it's on the map already.
    fn check(
        &self,
        kind: Kind,
        name: &str,
        (x, y): (i32, i32),
        spot: u8,
        moving: Option<&str>,
    ) -> Result<()> {
        let at = |(dx, dy): (i32, i32)| (x + dx, y + dy);
        let cells: Vec<_> = footprint(kind, name, true).into_iter().map(at).collect();
        ensure!(
            self.on_map(x, y) && cells.iter().all(|&(x, y)| self.on_map(x, y)),
            "That's off the map."
        );
        // What stands in the way, of the given kinds.
        let in_the_way = |kinds: &[Kind]| -> Result<()> {
            for &other in kinds {
                // A building keeps off the aprons of others; the rest only
                // off the buildings.
                let with_bib = kind == Kind::Building && other == Kind::Building;
                for t in self.things(other) {
                    if other == kind && Some(t.key.as_str()) == moving {
                        continue;
                    }
                    if kind == Kind::Soldier && other == Kind::Soldier && t.spot != spot {
                        continue;
                    }
                    if kind.is_painted() && other == kind {
                        continue;
                    }
                    let taken = footprint(other, &t.name, with_bib)
                        .into_iter()
                        .any(|(dx, dy)| cells.contains(&(t.x + dx, t.y + dy)));
                    if taken {
                        bail!("{} is in the way.", t.name);
                    }
                }
            }
            Ok(())
        };
        let walls = || -> Result<()> {
            for t in self.things(Kind::Overlay) {
                if cells.contains(&(t.x, t.y))
                    && OverlayType::from_name(&t.name).is_some_and(|o| o.is_wall)
                {
                    bail!("A wall is in the way.");
                }
            }
            Ok(())
        };
        let room = |most: usize| -> Result<()> {
            ensure!(
                moving.is_some() || self.ini().entries(kind.section()).len() < most,
                "The game has no room for more than {most}."
            );
            Ok(())
        };
        let bounds = self.bounds();
        let playable = cells.iter().all(|&(x, y)| {
            (bounds.x..bounds.x + bounds.width).contains(&x)
                && (bounds.y..bounds.y + bounds.height).contains(&y)
        });
        let objects = [Kind::Building, Kind::Vehicle, Kind::Soldier, Kind::Terrain];
        match kind {
            Kind::Building => {
                // port: BUILDING.CPP Read_INI: only a construction yard is
                // put down outside it.
                ensure!(
                    playable || name == "FACT",
                    "The game leaves out buildings outside the playable area."
                );
                room(BUILDING_MAX)?;
                in_the_way(&objects)?;
                walls()
            }
            Kind::Vehicle => {
                room(UNIT_MAX)?;
                in_the_way(&objects)?;
                walls()
            }
            Kind::Soldier => {
                room(INFANTRY_MAX)?;
                in_the_way(&objects)?;
                walls()
            }
            Kind::Terrain => {
                let t = TerrainType::from_name(name).context("no such tree")?;
                ensure!(
                    t.theaters.contains(self.theater()),
                    "{name} isn't in this theater."
                );
                room(TERRAIN_MAX)?;
                // Two can't be at the same cell, which is their key.
                let key = self.cell_of(x, y).to_string();
                ensure!(
                    moving == Some(&key) || self.ini().get("TERRAIN", &key).is_none(),
                    "There's one there already."
                );
                in_the_way(&objects)?;
                walls()
            }
            Kind::Overlay => {
                // port: OVERLAY.CPP Read_INI
                ensure!(
                    y > 0 && (y < self.size().1 - 1 || (x, y) == (0, self.size().1 - 1)),
                    "The game leaves the map's top and bottom rows empty."
                );
                let o = OverlayType::from_name(name).context("no such overlay")?;
                ensure!(o.name != "CONC", "The game can't load concrete.");
                if o.is_wall {
                    return in_the_way(&objects);
                }
                // port: OVERLAY.CPP Mark: the rest only goes on open ground.
                ensure!(
                    self.land(x, y).is_buildable(),
                    "{} needs open ground.",
                    if o.is_tiberium { "Tiberium" } else { o.name }
                );
                in_the_way(&[Kind::Building, Kind::Terrain])
            }
            Kind::Smudge => {
                let s = SmudgeType::from_name(name).context("no such smudge")?;
                ensure!(!s.is_bib, "A building brings its own apron.");
                // port: SMUDGE.CPP Mark
                ensure!(
                    playable,
                    "The game leaves out craters outside the playable area."
                );
                Ok(())
            }
            Kind::Waypoint => Ok(()),
        }
    }

    /// A key for a new line: the next number.
    fn next_key(&self, kind: Kind) -> String {
        let next = self
            .ini()
            .entries(kind.section())
            .iter()
            .filter_map(|(k, _)| k.parse::<u32>().ok())
            .max()
            .map_or(0, |n| n + 1);
        format!("{next:03}")
    }

    /// Puts a new thing on the map; a waypoint is moved there. Returns its
    /// key, or why it can't go there.
    pub fn place(
        &mut self,
        kind: Kind,
        name: &str,
        (x, y): (i32, i32),
        spot: u8,
        settings: &Settings,
    ) -> Result<String> {
        if kind == Kind::Waypoint {
            ensure!(
                name.parse::<usize>().is_ok_and(|n| n < WAYPT_COUNT),
                "Waypoints are numbered 0 to {}.",
                WAYPT_COUNT - 1
            );
            self.check(kind, name, (x, y), 0, None)?;
            let cell = self.cell_of(x, y).to_string();
            self.change_ini(|ini| ini.set(kind.section(), name, &cell));
            return Ok(name.to_string());
        }
        let name = kind
            .type_name(name)
            .with_context(|| format!("no {} {name}", kind.word()))?;
        // Tiberium's look is picked by the cell, so that a field doesn't
        // repeat itself, and is the same when it's painted again.
        let look;
        let name = if kind == Kind::Overlay && name == TIBERIUM {
            look = format!("TI{}", (x * 7 + y * 13 + x * y / 3).rem_euclid(12) + 1);
            &look
        } else {
            name
        };
        self.check(kind, name, (x, y), spot, None)?;
        let cell = self.cell_of(x, y);
        let house = settings.house.ini_name();
        let strength = settings.strength;
        // Only a building with a turret faces any way.
        let dir = match BuildingType::from_name(name) {
            Some(t) if kind == Kind::Building && !t.is_turret_equipped => 0,
            _ => settings.dir,
        };
        let mission = settings.mission.name();
        let (key, value) = match kind {
            Kind::Building => (
                self.next_key(kind),
                format!("{house},{name},{strength},{cell},{dir},None"),
            ),
            Kind::Vehicle => (
                self.next_key(kind),
                format!("{house},{name},{strength},{cell},{dir},{mission},None"),
            ),
            Kind::Soldier => (
                self.next_key(kind),
                format!("{house},{name},{strength},{cell},{spot},{mission},{dir},None"),
            ),
            Kind::Terrain => (cell.to_string(), format!("{name},None")),
            Kind::Overlay => (cell.to_string(), name.to_string()),
            Kind::Smudge => (
                self.thing_at(kind, x, y, 0)
                    .map_or_else(|| self.next_key(kind), |t| t.key),
                format!("{name},{cell},0"),
            ),
            Kind::Waypoint => unreachable!("placed above"),
        };
        self.change_ini(|ini| {
            ini.set(kind.section(), &key, &value);
            if kind.is_owned() {
                add_house(ini, settings.house);
            }
        });
        Ok(key)
    }

    /// Changes fields of a thing's line, leaving the others.
    pub(crate) fn set_fields(&mut self, kind: Kind, key: &str, changes: &[(usize, String)]) {
        let Some(value) = self.ini().get(kind.section(), key) else {
            return;
        };
        let mut parts: Vec<String> = value.split(',').map(str::to_string).collect();
        for (i, new) in changes {
            while parts.len() <= *i {
                parts.push(String::new());
            }
            parts[*i].clone_from(new);
        }
        let value = parts.join(",");
        self.change_ini(|ini| ini.set(kind.section(), key, &value));
    }

    /// Moves a thing. Returns its key, which changes for what's listed by
    /// its cell, or why it can't go there.
    pub fn move_to(
        &mut self,
        kind: Kind,
        key: &str,
        (x, y): (i32, i32),
        spot: u8,
    ) -> Result<String> {
        let thing = self
            .thing_with(kind, key)
            .context("There's nothing there.")?;
        self.check(kind, &thing.name, (x, y), spot, Some(key))?;
        let cell = self.cell_of(x, y).to_string();
        match kind {
            Kind::Waypoint => {
                self.change_ini(|ini| ini.set(kind.section(), key, &cell));
            }
            Kind::Terrain | Kind::Overlay if cell != key => {
                let value = self.ini().get(kind.section(), key).unwrap_or_default();
                let value = value.to_string();
                self.change_ini(|ini| {
                    ini.remove(kind.section(), key);
                    ini.set(kind.section(), &cell, &value);
                });
                return Ok(cell);
            }
            Kind::Terrain | Kind::Overlay => {}
            Kind::Smudge => self.set_fields(kind, key, &[(1, cell)]),
            _ => {
                let f = fields(kind).expect("it's a house's");
                let mut changes = vec![(f.cell, cell)];
                if let Some(s) = f.spot {
                    changes.push((s, spot.to_string()));
                }
                self.set_fields(kind, key, &changes);
            }
        }
        Ok(key.to_string())
    }

    /// Changes whose a thing is and how it starts. Returns whether anything
    /// changed.
    pub fn set_settings(&mut self, kind: Kind, key: &str, new: &Settings) -> bool {
        let (Some(f), Some(old)) = (fields(kind), self.thing_with(kind, key)) else {
            return false;
        };
        let was = old.settings;
        let mut changes = Vec::new();
        if was.house != new.house {
            changes.push((0, new.house.ini_name().to_string()));
        }
        if was.strength != new.strength {
            changes.push((f.strength, new.strength.to_string()));
        }
        let turns = BuildingType::from_name(&old.name).is_none_or(|t| t.is_turret_equipped);
        if was.dir != new.dir && (kind != Kind::Building || turns) {
            changes.push((f.dir, new.dir.to_string()));
        }
        if let Some(m) = f.mission
            && was.mission != new.mission
        {
            changes.push((m, new.mission.name().to_string()));
        }
        if changes.is_empty() {
            return false;
        }
        self.set_fields(kind, key, &changes);
        self.change_ini(|ini| add_house(ini, new.house));
        true
    }

    /// Takes a thing off the map. Returns whether it was there.
    pub fn remove(&mut self, kind: Kind, key: &str) -> bool {
        if kind == Kind::Waypoint {
            return self.thing_with(kind, key).is_some()
                && self.change_ini(|ini| ini.set(kind.section(), key, "-1"));
        }
        self.change_ini(|ini| {
            ini.remove(kind.section(), key);
        })
    }
}

/// A house with things on the map has a section, allied to itself.
fn add_house(ini: &mut td_formats::IniDoc, house: House) {
    let name = house.ini_name();
    if !ini.sections().iter().any(|s| s.eq_ignore_ascii_case(name)) {
        ini.set(name, "Allies", name);
        ini.set(name, "Edge", "North");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_data::Theater;
    use td_sim::map::{MapBounds, TemplateArt};

    struct Art;
    impl TemplateArt for Art {
        fn icon_map_entry(&self, _: u8, icon: u8) -> Option<u8> {
            Some(icon)
        }
    }

    fn new() -> MapDoc {
        let bounds = MapBounds {
            x: 2,
            y: 3,
            width: 40,
            height: 30,
        };
        MapDoc::new(Theater::Temperate, bounds)
    }

    fn nod() -> Settings {
        Settings {
            house: House::Bad,
            strength: 128,
            dir: 64,
            mission: Mission::Hunt,
        }
    }

    #[test]
    fn what_is_placed_is_what_the_game_loads() {
        let mut doc = new();
        let good = Settings::default();
        doc.place(Kind::Vehicle, "ltnk", (10, 10), 0, &nod())
            .unwrap();
        doc.place(Kind::Soldier, "E1", (12, 10), 3, &good).unwrap();
        doc.place(Kind::Building, "GUN", (14, 10), 0, &nod())
            .unwrap();
        doc.place(Kind::Building, "NUKE", (20, 10), 0, &nod())
            .unwrap();
        doc.place(Kind::Terrain, "T01", (30, 10), 0, &good).unwrap();
        doc.place(Kind::Overlay, "BRIK", (5, 20), 0, &good).unwrap();
        doc.place(Kind::Overlay, TIBERIUM, (8, 20), 0, &good)
            .unwrap();
        doc.place(Kind::Smudge, "SC1", (9, 25), 0, &good).unwrap();
        doc.place(Kind::Waypoint, "26", (7, 7), 0, &good).unwrap();
        assert_eq!(
            doc.ini().get("UNITS", "000"),
            Some("BadGuy,LTNK,128,650,64,Hunt,None")
        );
        // A power plant has nothing to turn.
        assert_eq!(
            doc.ini().get("STRUCTURES", "001"),
            Some("BadGuy,NUKE,128,660,0,None")
        );
        let world = doc.world("T", &Art, 1).unwrap();
        assert_eq!(world.units[0].class().name, "LTNK");
        assert_eq!(world.units[0].house, House::Bad);
        assert_eq!(world.units[0].strength, 150);
        assert_eq!(world.infantry[0].class().name, "E1");
        assert_eq!(world.buildings.len(), 2);
        assert_eq!(world.terrains.len(), 1);
        let overlay = |c: usize| world.cells[c].overlay_type().map(|o| o.name);
        assert_eq!(overlay(20 * 64 + 5), Some("BRIK"));
        assert!(overlay(20 * 64 + 8).unwrap().starts_with("TI"));
        assert!(world.cells[25 * 64 + 9].smudge >= 0);
        assert_eq!(world.waypoints[26], 7 * 64 + 7);
    }

    #[test]
    fn things_keep_out_of_each_others_way() {
        let mut doc = new();
        let s = Settings::default();
        doc.place(Kind::Building, "NUKE", (10, 10), 0, &s).unwrap();
        // NUKE stands on (10,10), (10,11) and (11,11), its apron below.
        assert!(doc.place(Kind::Vehicle, "JEEP", (11, 11), 0, &s).is_err());
        assert!(doc.place(Kind::Vehicle, "JEEP", (11, 10), 0, &s).is_ok());
        assert!(doc.place(Kind::Vehicle, "JEEP", (10, 12), 0, &s).is_ok());
        assert!(doc.place(Kind::Building, "NUKE", (10, 12), 0, &s).is_err());
        // Five soldiers to a cell.
        for spot in 0..5 {
            doc.place(Kind::Soldier, "E1", (20, 20), spot, &s).unwrap();
            assert!(doc.place(Kind::Soldier, "E1", (20, 20), spot, &s).is_err());
        }
        assert!(doc.place(Kind::Vehicle, "JEEP", (20, 20), 0, &s).is_err());
        // Outside the playable area only the construction yard, and not
        // off the map.
        assert!(doc.place(Kind::Building, "NUKE", (50, 10), 0, &s).is_err());
        assert!(doc.place(Kind::Building, "FACT", (50, 10), 0, &s).is_ok());
        assert!(doc.place(Kind::Building, "FACT", (62, 10), 0, &s).is_err());
        assert!(doc.place(Kind::Overlay, TIBERIUM, (5, 0), 0, &s).is_err());
        assert!(doc.place(Kind::Terrain, "T04", (5, 5), 0, &s).is_err());
    }

    #[test]
    fn a_changed_line_keeps_the_rest() {
        let ini = b"[MAP]\r\nTheater=TEMPERATE\r\nX=1\r\nY=1\r\nWidth=62\r\nHeight=62\r\n\
            [UNITS]\r\n001=BadGuy,LTNK,256,650,0,Area Guard,atk1\r\n\
            [TERRAIN]\r\n700=T01,fire\r\n[Waypoints]\r\n3=-1\r\n4=70\r\n";
        let mut doc = MapDoc::from_bytes(ini, None);
        assert_eq!(doc.things(Kind::Waypoint).len(), 1);
        doc.move_to(Kind::Vehicle, "001", (20, 10), 0).unwrap();
        let mut settings = doc.thing_with(Kind::Vehicle, "001").unwrap().settings;
        settings.house = House::Good;
        assert!(doc.set_settings(Kind::Vehicle, "001", &settings));
        assert!(!doc.set_settings(Kind::Vehicle, "001", &settings));
        assert_eq!(
            doc.ini().get("UNITS", "001"),
            Some("GoodGuy,LTNK,256,660,0,Area Guard,atk1")
        );
        let key = doc.move_to(Kind::Terrain, "700", (30, 30), 0).unwrap();
        assert_eq!(key, "1950");
        assert_eq!(doc.ini().get("TERRAIN", "1950"), Some("T01,fire"));
        assert_eq!(doc.ini().get("TERRAIN", "700"), None);
        assert!(doc.remove(Kind::Waypoint, "4"));
        assert!(!doc.remove(Kind::Waypoint, "4"));
        assert_eq!(doc.ini().get("Waypoints", "4"), Some("-1"));
        assert!(doc.remove(Kind::Vehicle, "001"));
        assert!(doc.things(Kind::Vehicle).is_empty());
        assert!(doc.undo());
    }

    #[test]
    fn soldiers_are_found_by_where_they_stand() {
        let mut doc = new();
        let s = Settings::default();
        doc.place(Kind::Soldier, "E1", (5, 5), 1, &s).unwrap();
        doc.place(Kind::Soldier, "E3", (5, 5), 4, &s).unwrap();
        let name = |spot| doc.thing_at(Kind::Soldier, 5, 5, spot).unwrap().name;
        assert_eq!(name(1), "E1");
        assert_eq!(name(4), "E3");
        assert!(doc.thing_at(Kind::Soldier, 5, 6, 1).is_none());
        assert_eq!(spot_at(12, 12), 0);
        assert_eq!(spot_at(1, 1), 1);
        assert_eq!(spot_at(23, 1), 2);
        assert_eq!(spot_at(1, 23), 3);
        assert_eq!(spot_at(23, 23), 4);
    }
}
