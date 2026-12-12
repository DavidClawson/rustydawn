//! The map editor's document: a scenario's INI file and its `.BIN` ground,
//! and the changes the editor makes to them. Nothing here opens a window
//! (td-game's `editor` does), so every change can be made and checked
//! without one (`td-headless edit`).
//!
//! The document is the files themselves, not a running game: what the editor
//! doesn't know about stays in the INI as it was. To draw it, it's loaded as
//! the game loads any scenario ([`MapDoc::world`]).
//!
//! Maps are saved in the original's format, so they play in the original
//! game and the Remastered Collection too. Its ground is always 64×64 cells,
//! of which the playable area is a part; the size is kept with the document,
//! for when bigger ones are supported.
//!
//! port: EA's map editor, CnCTDRAMapEditor (GamePlugin.cs SaveBinary;
//! TemplateTool.cs SetTemplate, RemoveTemplate)

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use td_data::{TEMPLATE_CLEAR1, TEMPLATE_NONE, TemplateType, Theater};
use td_formats::{IniDoc, Profile};
use td_sim::house::House;
use td_sim::map::{MAP_CELL_H, MAP_CELL_W, MapBounds, TemplateArt, theater_from_ini};
use td_sim::mission::Mission;
use td_sim::world::World;

use crate::editor_objects::{Kind, Settings, Thing};
use crate::game_data::GameData;

/// A cell of the ground, as the `.BIN` has it: a template and which of its
/// icons.
pub type Ground = [u8; 2];

/// Clear ground, as the original's maps have it.
pub const CLEAR: Ground = [TEMPLATE_NONE, 0];

/// A new map's playable area: all but the ground's edge.
const NEW_BOUNDS: MapBounds = MapBounds {
    x: 1,
    y: 1,
    width: 62,
    height: 62,
};

/// What can be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    ini: IniDoc,
    cells: Vec<Ground>,
}

/// The most steps that can be undone.
const UNDO_STEPS: usize = 200;

/// A stroke of the brush: the cell it began at, and where it's got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stroke {
    start: (i32, i32),
    at: (i32, i32),
}

impl Stroke {
    /// Takes a stroke on to a cell, or starts one there, and returns where
    /// to paint on the way: pieces of `w × h` cells, side by side with the
    /// first.
    pub fn go_on(
        stroke: &mut Option<Stroke>,
        (w, h): (i32, i32),
        (x, y): (i32, i32),
    ) -> Vec<(i32, i32)> {
        let Some(Stroke { start, at }) = *stroke else {
            *stroke = Some(Stroke {
                start: (x, y),
                at: (x, y),
            });
            return vec![(x, y)];
        };
        let snap = |(x, y): (i32, i32)| {
            (
                start.0 + (x - start.0).div_euclid(w) * w,
                start.1 + (y - start.1).div_euclid(h) * h,
            )
        };
        let (dx, dy) = (x - at.0, y - at.1);
        let steps = dx.abs().max(dy.abs());
        let mut last = snap(at);
        let mut cells = Vec::new();
        for i in 1..=steps {
            let cell = snap((at.0 + dx * i / steps, at.1 + dy * i / steps));
            if cell != last {
                cells.push(cell);
                last = cell;
            }
        }
        *stroke = Some(Stroke { start, at: (x, y) });
        cells
    }
}

/// A scenario being edited.
#[derive(Debug, Clone)]
pub struct MapDoc {
    now: State,
    /// The whole ground's size, in cells.
    size: (i32, i32),
    undo: Vec<State>,
    redo: Vec<State>,
    /// The next change starts a new step to undo.
    fresh: bool,
    /// As last saved or opened.
    saved: Option<State>,
}

impl MapDoc {
    /// A new map, all clear ground, with the least a scenario needs.
    pub fn new(theater: Theater, bounds: MapBounds) -> Self {
        let mut ini = IniDoc::new();
        for (section, key, value) in [
            ("Basic", "Name", "New map"),
            ("Basic", "Player", "GoodGuy"),
            ("Basic", "BuildLevel", "98"),
            ("Map", "Theater", theater.name()),
            ("GoodGuy", "Credits", "50"),
            ("GoodGuy", "Edge", "North"),
            ("GoodGuy", "Allies", "GoodGuy"),
            ("BadGuy", "Credits", "50"),
            ("BadGuy", "Edge", "South"),
            ("BadGuy", "Allies", "BadGuy"),
        ] {
            ini.set(section, key, value);
        }
        let mut doc = Self::from_parts(ini, vec![CLEAR; total()]);
        doc.set_bounds(bounds);
        doc.undo.clear();
        doc.fresh = true;
        doc
    }

    fn from_parts(ini: IniDoc, cells: Vec<Ground>) -> Self {
        Self {
            now: State { ini, cells },
            size: (i32::from(MAP_CELL_W), i32::from(MAP_CELL_H)),
            undo: Vec::new(),
            redo: Vec::new(),
            fresh: true,
            saved: None,
        }
    }

    /// A scenario from its files. Without a `.BIN` the ground is all clear;
    /// a short one leaves the rest clear, as the game reads it.
    pub fn from_bytes(ini: &[u8], bin: Option<&[u8]>) -> Self {
        let mut cells = vec![CLEAR; total()];
        if let Some(bin) = bin {
            for (cell, record) in cells.iter_mut().zip(bin.as_chunks::<2>().0) {
                *cell = *record;
            }
        }
        let mut doc = Self::from_parts(IniDoc::parse(ini), cells);
        doc.saved = Some(doc.now.clone());
        doc
    }

    /// The map to edit as `file`: a copy of scenario `from` in the game data
    /// if one is named, or the file if it's there, or else a new map.
    pub fn start(
        data: &mut GameData,
        file: &Path,
        from: Option<&str>,
        theater: Theater,
    ) -> Result<Self> {
        let Some(name) = from else {
            return if file.is_file() {
                Self::open(file)
            } else {
                Ok(Self::new(theater, NEW_BOUNDS))
            };
        };
        // Another map isn't replaced by the copy without a word.
        ensure!(
            !file.exists(),
            "{} is there already; a copy of {name} would replace it",
            file.display()
        );
        let name = name.to_ascii_uppercase();
        let ini = data.read(&format!("{name}.INI"))?;
        let bin = data.try_read(&format!("{name}.BIN"))?;
        let mut doc = Self::from_bytes(&ini, bin.as_deref());
        doc.saved = None;
        Ok(doc)
    }

    /// Reads a script file of changes to this map. Naming a terrain piece
    /// the map's theater doesn't have is an error: it would do nothing.
    pub fn read_script(&self, script: &Path) -> Result<Vec<Edit>> {
        let name = script.display();
        let text = fs::read_to_string(script).with_context(|| format!("reading {name}"))?;
        let edits = Edit::parse_script(&text).with_context(|| name.to_string())?;
        let theater = self.theater();
        for edit in &edits {
            if let Edit::Stamp { template, .. } = edit
                && let Some(t) = TemplateType::get(*template)
            {
                ensure!(
                    t.theaters.contains(theater),
                    "{name}: {} isn't in the {theater:?} theater",
                    t.name
                );
            }
        }
        Ok(edits)
    }

    /// Makes the changes in a script file. Returns how many did something.
    pub fn run_script(&mut self, art: &impl TemplateArt, script: &Path) -> Result<usize> {
        let mut count = 0;
        for edit in self.read_script(script)? {
            let changed = self
                .apply(art, &edit)
                .with_context(|| script.display().to_string())?;
            count += usize::from(changed);
        }
        Ok(count)
    }

    /// Opens an `.INI` file, with the `.BIN` beside it if there is one.
    pub fn open(path: &Path) -> Result<Self> {
        let ini = fs::read(path).with_context(|| path.display().to_string())?;
        let bin = match bin_path(path) {
            Some(bin) => Some(fs::read(&bin).with_context(|| bin.display().to_string())?),
            None => None,
        };
        Ok(Self::from_bytes(&ini, bin.as_deref()))
    }

    /// Writes the `.INI` and the `.BIN` beside it. Each goes to a new file
    /// first, so a failure halfway leaves the old map as it was.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        let bin = bin_path(path).unwrap_or_else(|| {
            let upper = path.extension().is_some_and(|e| e == "INI");
            path.with_extension(if upper { "BIN" } else { "bin" })
        });
        ensure!(
            bin != path,
            "a map is saved as an .INI file, not {}",
            path.display()
        );
        write_over(&bin, &self.bin_bytes())?;
        write_over(path, &self.ini_bytes())?;
        self.saved = Some(self.now.clone());
        Ok(())
    }

    pub fn ini_bytes(&self) -> Vec<u8> {
        self.now.ini.to_bytes()
    }

    pub fn bin_bytes(&self) -> Vec<u8> {
        self.now.cells.concat()
    }

    /// There are changes since it was opened or saved.
    pub fn is_changed(&self) -> bool {
        self.saved.as_ref() != Some(&self.now)
    }

    pub fn ini(&self) -> &IniDoc {
        &self.now.ini
    }

    /// The whole ground's size, in cells.
    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    pub fn theater(&self) -> Theater {
        theater_from_ini(&Profile::new(&self.ini_bytes()))
    }

    /// The playable area.
    pub fn bounds(&self) -> MapBounds {
        MapBounds::from_ini(&Profile::new(&self.ini_bytes()))
    }

    /// Where a cell is in the ground, if it's on the map.
    fn index(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.size.0).contains(&x) && (0..self.size.1).contains(&y))
            .then_some((y * self.size.0 + x) as usize)
    }

    pub fn ground(&self, x: i32, y: i32) -> Option<Ground> {
        self.index(x, y).map(|i| self.now.cells[i])
    }

    /// The changes from here on are one step to undo (a stroke of the
    /// brush, say), until the next call.
    pub fn begin_step(&mut self) {
        self.fresh = true;
    }

    /// Makes a change, keeping what was there to undo. Returns whether it
    /// changed anything.
    fn change(&mut self, change: impl FnOnce(&mut State)) -> bool {
        let before = self.now.clone();
        change(&mut self.now);
        if self.now == before {
            return false;
        }
        if self.fresh {
            self.undo.push(before);
            if self.undo.len() > UNDO_STEPS {
                self.undo.remove(0);
            }
            self.fresh = false;
        }
        self.redo.clear();
        true
    }

    /// Changes the INI, as [`MapDoc::change`] does.
    pub(crate) fn change_ini(&mut self, change: impl FnOnce(&mut IniDoc)) -> bool {
        self.change(|now| change(&mut now.ini))
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.fresh = true;
        let Some(state) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.now, state));
        true
    }

    /// Makes the last step taken back again.
    pub fn redo(&mut self) -> bool {
        self.fresh = true;
        let Some(state) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.now, state));
        true
    }

    /// Sets the playable area, kept on the map and at least one cell.
    pub fn set_bounds(&mut self, bounds: MapBounds) -> bool {
        let (w, h) = self.size;
        let x = bounds.x.clamp(0, w - 1);
        let y = bounds.y.clamp(0, h - 1);
        let width = bounds.width.clamp(1, w - x);
        let height = bounds.height.clamp(1, h - y);
        self.change(|now| {
            for (key, value) in [("X", x), ("Y", y), ("Width", width), ("Height", height)] {
                now.ini.set("Map", key, &value.to_string());
            }
        })
    }

    /// The cells a template covers with its top-left at (`x`, `y`), and what
    /// each gets: those on the map, and where the template has a picture
    /// (many have gaps). With `icon`, only that cell of it, at (`x`, `y`).
    /// Clear ground covers its one cell.
    ///
    /// port: CnCTDRAMapEditor TemplateTool.cs SetTemplate
    pub fn footprint(
        &self,
        art: &impl TemplateArt,
        template: &TemplateType,
        icon: Option<u8>,
        x: i32,
        y: i32,
    ) -> Vec<(i32, i32, Ground)> {
        if template.id == TEMPLATE_CLEAR1 {
            return self
                .index(x, y)
                .map(|_| (x, y, CLEAR))
                .into_iter()
                .collect();
        }
        let has = |icon: u8| {
            art.icon_map_entry(template.id, icon)
                .is_some_and(|entry| entry != 0xFF)
        };
        let cells = match icon {
            Some(icon) => vec![(x, y, icon)],
            None => (0..template.height)
                .flat_map(|row| (0..template.width).map(move |col| (col, row)))
                .map(|(col, row)| {
                    (
                        x + i32::from(col),
                        y + i32::from(row),
                        row * template.width + col,
                    )
                })
                .collect(),
        };
        cells
            .into_iter()
            .filter(|&(x, y, icon)| self.index(x, y).is_some() && has(icon))
            .map(|(x, y, icon)| (x, y, [template.id, icon]))
            .collect()
    }

    /// Puts a template on the ground (see [`MapDoc::footprint`]). Returns
    /// whether anything changed.
    pub fn stamp(
        &mut self,
        art: &impl TemplateArt,
        template: &TemplateType,
        icon: Option<u8>,
        x: i32,
        y: i32,
    ) -> bool {
        let cells = self.footprint(art, template, icon, x, y);
        self.put(&cells)
    }

    /// Paints on from where a stroke has got to, to a cell, so that moving
    /// fast leaves no gaps. Pieces bigger than a cell are laid side by side,
    /// in step with the first. Returns whether anything changed.
    pub fn paint(
        &mut self,
        art: &impl TemplateArt,
        template: &TemplateType,
        icon: Option<u8>,
        stroke: &mut Option<Stroke>,
        (x, y): (i32, i32),
    ) -> bool {
        let (w, h) = match icon {
            Some(_) => (1, 1),
            None => (i32::from(template.width), i32::from(template.height)),
        };
        if stroke.is_none() {
            self.begin_step();
        }
        let mut changed = false;
        for (x, y) in Stroke::go_on(stroke, (w, h), (x, y)) {
            changed |= self.stamp(art, template, icon, x, y);
        }
        changed
    }

    /// Clears the ground of `width × height` cells from (`x`, `y`).
    pub fn erase(&mut self, x: i32, y: i32, width: i32, height: i32) -> bool {
        let cells: Vec<_> = (y..y + height)
            .flat_map(|y| (x..x + width).map(move |x| (x, y, CLEAR)))
            .collect();
        self.put(&cells)
    }

    fn put(&mut self, cells: &[(i32, i32, Ground)]) -> bool {
        let cells: Vec<(usize, Ground)> = cells
            .iter()
            .filter_map(|&(x, y, g)| Some((self.index(x, y)?, g)))
            .collect();
        self.change(|now| {
            for (i, g) in cells {
                now.cells[i] = g;
            }
        })
    }

    /// The scenario as the game loads it from its files.
    pub fn world(&self, name: &str, art: &impl TemplateArt, seed: u32) -> Result<World> {
        World::load(
            name,
            &Profile::new(&self.ini_bytes()),
            Some(&self.bin_bytes()),
            art,
            seed,
            true,
        )
        .with_context(|| name.to_string())
    }

    /// The scenario to draw in the editor: the whole ground rather than the
    /// playable area, none of it under the shroud.
    pub fn view(&self, name: &str, art: &impl TemplateArt, seed: u32) -> Result<World> {
        let mut world = self.world(name, art, seed)?;
        world.bounds = MapBounds {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1,
        };
        for cell in world.cells.iter_mut() {
            cell.mapped = u16::MAX;
            cell.visible = u16::MAX;
        }
        Ok(world)
    }
}

/// A change to the map, as an edit script has it (`td-headless map edit
/// --script`), one a line:
///
/// - `step`: what follows is a new step to undo;
/// - `stamp SH01 12 30`: a template, its top-left at cell 12,30; with an
///   icon after it (`stamp SH01 12 30 4`), only that cell of it, there;
/// - `erase 12 30`, or `erase 12 30 4 5` for 4×5 cells: clear ground;
/// - `bounds 1 1 62 62`: the playable area, X, Y, width and height;
/// - `building BadGuy NUKE 20 10`: a house's building, with its top-left at
///   a cell; after that, if not as usual, the way it faces (0 to 255, a gun
///   turret's 64 is east) and its strength out of 256;
/// - `vehicle GoodGuy MTNK 20 10 64 256 Area Guard`: the same, and its
///   orders;
/// - `soldier GoodGuy E1 20 10.3 64 256 Hunt`: the same; after the dot,
///   which of the cell's five places it stands in;
/// - `tree T01 20 10`, `smudge SC1 20 10`;
/// - `overlay BRIK 20 10`, or `overlay TI 20 10 5 4` for 5×4 cells (`TI` is
///   Tiberium of mixed looks);
/// - `waypoint 26 20 10`;
/// - `remove building 20 10`, or any of the kinds above: the one at a cell;
/// - `move vehicle 20 10 25 12`;
/// - `set Basic Player BadGuy`: a value in the INI; `set Triggers win All
///   Destr.,Win,0,BadGuy,None,0` makes a trigger;
/// - `attach win building 20 10`: has the building there hold a trigger
///   (`None` for none);
/// - `celltrigger win 20 10`, or `celltrigger win 20 10 5 4` for 5×4 cells:
///   the same, for cells;
/// - `undo`, `redo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Step,
    Stamp {
        template: u8,
        icon: Option<u8>,
        x: i32,
        y: i32,
    },
    Erase {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Bounds(MapBounds),
    Place {
        kind: Kind,
        name: String,
        at: (i32, i32),
        spot: u8,
        settings: Settings,
        /// How many cells across and down, of what's painted.
        size: (i32, i32),
    },
    Remove {
        kind: Kind,
        at: (i32, i32),
        spot: u8,
    },
    Move {
        kind: Kind,
        from: (i32, i32),
        from_spot: u8,
        to: (i32, i32),
        to_spot: u8,
    },
    Set {
        section: String,
        key: String,
        value: String,
    },
    Attach {
        trigger: Option<String>,
        kind: Kind,
        at: (i32, i32),
        spot: u8,
    },
    CellTrigger {
        trigger: Option<String>,
        at: (i32, i32),
        size: (i32, i32),
    },
    Undo,
    Redo,
}

impl Edit {
    /// Reads a line of a script. `None` for a blank one or a note (`#`).
    pub fn parse(line: &str) -> Result<Option<Self>> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(None);
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let numbers = |words: &[&str]| -> Result<Vec<i32>> {
            words
                .iter()
                .map(|w| w.parse().with_context(|| format!("{w} in \"{line}\"")))
                .collect()
        };
        // A cell, with a soldier's place in it after a dot.
        let place = |x: &str, y: &str| -> Result<((i32, i32), u8)> {
            let (y, spot) = y.split_once('.').unwrap_or((y, "0"));
            let n = numbers(&[x, y, spot])?;
            ensure!(
                (0..5).contains(&n[2]),
                "a cell has places 0 to 4: \"{line}\""
            );
            Ok(((n[0], n[1]), n[2] as u8))
        };
        let kind = |word: &str| Kind::from_word(word).with_context(|| format!("no kind {word}"));
        let some_trigger = |word: &str| (word != "None").then(|| word.to_string());
        Ok(Some(match words[0] {
            "step" if words.len() == 1 => Edit::Step,
            "undo" if words.len() == 1 => Edit::Undo,
            "redo" if words.len() == 1 => Edit::Redo,
            "stamp" if words.len() == 4 || words.len() == 5 => {
                let template = TemplateType::from_name(words[1])
                    .with_context(|| format!("no template {}", words[1]))?;
                let n = numbers(&words[2..])?;
                let icon = match n.get(2) {
                    Some(&icon) => {
                        let icon = u8::try_from(icon).with_context(|| line.to_string())?;
                        ensure!(
                            usize::from(icon) < template.cells(),
                            "{} has {} icons: \"{line}\"",
                            template.name,
                            template.cells()
                        );
                        Some(icon)
                    }
                    None => None,
                };
                Edit::Stamp {
                    template: template.id,
                    icon,
                    x: n[0],
                    y: n[1],
                }
            }
            "erase" if words.len() == 3 || words.len() == 5 => {
                let n = numbers(&words[1..])?;
                Edit::Erase {
                    x: n[0],
                    y: n[1],
                    width: n.get(2).copied().unwrap_or(1),
                    height: n.get(3).copied().unwrap_or(1),
                }
            }
            "bounds" if words.len() == 5 => {
                let n = numbers(&words[1..])?;
                Edit::Bounds(MapBounds {
                    x: n[0],
                    y: n[1],
                    width: n[2],
                    height: n[3],
                })
            }
            "set" if words.len() >= 4 => Edit::Set {
                section: words[1].to_string(),
                key: words[2].to_string(),
                value: words[3..].join(" "),
            },
            "remove" if words.len() == 4 => {
                let (at, spot) = place(words[2], words[3])?;
                Edit::Remove {
                    kind: kind(words[1])?,
                    at,
                    spot,
                }
            }
            "attach" if words.len() == 5 => {
                let (at, spot) = place(words[3], words[4])?;
                Edit::Attach {
                    trigger: some_trigger(words[1]),
                    kind: kind(words[2])?,
                    at,
                    spot,
                }
            }
            "celltrigger" if words.len() == 4 || words.len() == 6 => {
                let n = numbers(&words[2..])?;
                Edit::CellTrigger {
                    trigger: some_trigger(words[1]),
                    at: (n[0], n[1]),
                    size: (
                        n.get(2).copied().unwrap_or(1),
                        n.get(3).copied().unwrap_or(1),
                    ),
                }
            }
            "move" if words.len() == 6 => {
                let (from, from_spot) = place(words[2], words[3])?;
                let (to, to_spot) = place(words[4], words[5])?;
                Edit::Move {
                    kind: kind(words[1])?,
                    from,
                    from_spot,
                    to,
                    to_spot,
                }
            }
            word if words.len() >= 4 && Kind::from_word(word).is_some() => {
                let kind = kind(word)?;
                let mut settings = Settings::default();
                let mut size = (1, 1);
                let rest = if kind.is_owned() {
                    ensure!(words.len() >= 5, "not an edit: \"{line}\"");
                    settings.house = House::from_name(words[1])
                        .with_context(|| format!("no house {}", words[1]))?;
                    &words[2..]
                } else {
                    &words[1..]
                };
                let name = match kind {
                    Kind::Waypoint => rest[0].to_string(),
                    _ => kind
                        .type_name(rest[0])
                        .with_context(|| format!("no {word} {}", rest[0]))?
                        .to_string(),
                };
                let (at, spot) = place(rest[1], rest[2])?;
                let more = &rest[3..];
                if kind.is_owned() {
                    let n = numbers(&more[..more.len().min(2)])?;
                    if let Some(&dir) = n.first() {
                        settings.dir = u8::try_from(dir).with_context(|| line.to_string())?;
                    }
                    if let Some(&strength) = n.get(1) {
                        ensure!((1..=256).contains(&strength), "strength in \"{line}\"");
                        settings.strength = strength as u16;
                    }
                    if more.len() > 2 {
                        ensure!(kind != Kind::Building, "not an edit: \"{line}\"");
                        let orders = more[2..].join(" ");
                        settings.mission = Mission::from_name(&orders)
                            .with_context(|| format!("no orders {orders}"))?;
                    }
                } else if kind.is_painted() && more.len() == 2 {
                    let n = numbers(more)?;
                    size = (n[0], n[1]);
                } else {
                    ensure!(more.is_empty(), "not an edit: \"{line}\"");
                }
                Edit::Place {
                    kind,
                    name,
                    at,
                    spot,
                    settings,
                    size,
                }
            }
            _ => bail!("not an edit: \"{line}\""),
        }))
    }

    /// Reads a whole script.
    pub fn parse_script(text: &str) -> Result<Vec<Self>> {
        text.lines()
            .enumerate()
            .filter_map(|(i, line)| {
                Self::parse(line)
                    .with_context(|| format!("line {}", i + 1))
                    .transpose()
            })
            .collect()
    }
}

impl MapDoc {
    /// The thing a script means by a cell: the one standing there, or the
    /// one that was put there (a building may leave its first cell empty).
    fn thing_put_at(&self, kind: Kind, (x, y): (i32, i32), spot: u8) -> Option<Thing> {
        self.thing_at(kind, x, y, spot).or_else(|| {
            let mut things = self.things(kind).into_iter();
            things.find(|t| (t.x, t.y) == (x, y))
        })
    }

    /// Makes a script's change. Returns whether anything changed, or why it
    /// can't be done.
    pub fn apply(&mut self, art: &impl TemplateArt, edit: &Edit) -> Result<bool> {
        let before = self.now.clone();
        match edit {
            Edit::Step => self.begin_step(),
            Edit::Stamp {
                template,
                icon,
                x,
                y,
            } => {
                let template = TemplateType::get(*template).context("no such template")?;
                self.stamp(art, template, *icon, *x, *y);
            }
            Edit::Erase {
                x,
                y,
                width,
                height,
            } => {
                self.erase(*x, *y, *width, *height);
            }
            Edit::Bounds(bounds) => {
                self.set_bounds(*bounds);
            }
            Edit::Place {
                kind,
                name,
                at: (x, y),
                spot,
                settings,
                size: (w, h),
            } => {
                for y in *y..y + h {
                    for x in *x..x + w {
                        self.place(*kind, name, (x, y), *spot, settings)
                            .with_context(|| format!("{} {name} at {x},{y}", kind.word()))?;
                    }
                }
            }
            Edit::Remove { kind, at, spot } => {
                let thing = self
                    .thing_put_at(*kind, *at, *spot)
                    .with_context(|| format!("no {} at {},{}", kind.word(), at.0, at.1))?;
                self.remove(*kind, &thing.key);
            }
            Edit::Move {
                kind,
                from,
                from_spot,
                to,
                to_spot,
            } => {
                let what = || format!("{} at {},{}", kind.word(), from.0, from.1);
                let thing = self
                    .thing_put_at(*kind, *from, *from_spot)
                    .with_context(|| format!("no {}", what()))?;
                self.move_to(*kind, &thing.key, *to, *to_spot)
                    .with_context(what)?;
            }
            Edit::Set {
                section,
                key,
                value,
            } => {
                self.change_ini(|ini| ini.set(section, key, value));
            }
            Edit::Attach {
                trigger,
                kind,
                at,
                spot,
            } => {
                if let Some(name) = trigger {
                    self.existing_trigger(name)?;
                }
                let thing = self
                    .thing_put_at(*kind, *at, *spot)
                    .with_context(|| format!("no {} at {},{}", kind.word(), at.0, at.1))?;
                self.attach(*kind, &thing.key, trigger.as_deref());
            }
            Edit::CellTrigger {
                trigger,
                at: (x, y),
                size: (w, h),
            } => {
                if let Some(name) = trigger {
                    self.existing_trigger(name)?;
                }
                for y in *y..y + h {
                    for x in *x..x + w {
                        self.set_cell_trigger((x, y), trigger.as_deref())?;
                    }
                }
            }
            Edit::Undo => {
                self.undo();
            }
            Edit::Redo => {
                self.redo();
            }
        }
        Ok(self.now != before)
    }
}

fn total() -> usize {
    usize::from(MAP_CELL_W) * usize::from(MAP_CELL_H)
}

/// The `.BIN` beside an `.INI`, if there is one.
fn bin_path(path: &Path) -> Option<PathBuf> {
    ["BIN", "bin"]
        .iter()
        .map(|ext| path.with_extension(ext))
        .find(|p| p.is_file())
}

/// Writes a file beside the old one, then puts it in its place.
fn write_over(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = path.with_file_name(name);
    fs::write(&new, bytes).with_context(|| format!("writing {}", new.display()))?;
    fs::rename(&new, path).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every template has art, but for the last icon of those bigger than a
    /// cell.
    struct Art;
    impl TemplateArt for Art {
        fn icon_map_entry(&self, ttype: u8, icon: u8) -> Option<u8> {
            let t = TemplateType::get(ttype)?;
            let count = t.width * t.height;
            Some(if count > 1 && icon + 1 == count {
                0xFF
            } else {
                icon
            })
        }
    }

    fn new() -> MapDoc {
        MapDoc::new(
            Theater::Temperate,
            MapBounds {
                x: 2,
                y: 3,
                width: 40,
                height: 30,
            },
        )
    }

    #[test]
    fn a_new_map_loads_in_the_game() {
        let doc = new();
        assert_eq!(doc.theater(), Theater::Temperate);
        assert!(doc.is_changed());
        let world = doc.world("NEW", &Art, 1).unwrap();
        assert_eq!(world.bounds, doc.bounds());
        assert_eq!((world.bounds.x, world.bounds.height), (2, 30));
        assert!(world.cells.iter().all(|c| c.ttype == TEMPLATE_NONE));
        let view = doc.view("NEW", &Art, 1).unwrap();
        assert_eq!((view.bounds.x, view.bounds.width), (0, 64));
    }

    #[test]
    fn templates_are_stamped_without_their_gaps_and_kept_on_the_map() {
        let mut doc = new();
        // W2, 2×2 water; its last cell has no picture.
        let w2 = TemplateType::from_name("W2").unwrap();
        assert!(doc.stamp(&Art, w2, None, 10, 20));
        assert_eq!(doc.ground(10, 20), Some([w2.id, 0]));
        assert_eq!(doc.ground(11, 20), Some([w2.id, 1]));
        assert_eq!(doc.ground(10, 21), Some([w2.id, 2]));
        assert_eq!(doc.ground(11, 21), Some(CLEAR));
        // The same again changes nothing.
        assert!(!doc.stamp(&Art, w2, None, 10, 20));
        // Off the edge, only what's on the map.
        assert!(doc.stamp(&Art, w2, None, 63, 0));
        assert_eq!(doc.ground(63, 0), Some([w2.id, 0]));
        assert_eq!(doc.ground(0, 1), Some(CLEAR));
        // One cell of it.
        assert!(doc.stamp(&Art, w2, Some(1), 30, 30));
        assert_eq!(doc.ground(30, 30), Some([w2.id, 1]));
        assert_eq!(doc.ground(31, 30), Some(CLEAR));
    }

    #[test]
    fn a_stroke_is_undone_in_one_step() {
        let mut doc = new();
        let w1 = TemplateType::from_name("W1").unwrap();
        doc.begin_step();
        for x in 5..10 {
            doc.stamp(&Art, w1, None, x, 5);
        }
        doc.begin_step();
        doc.erase(5, 5, 2, 1);
        assert!(doc.undo());
        assert_eq!(doc.ground(5, 5), Some([w1.id, 0]));
        assert!(doc.undo());
        assert_eq!(doc.ground(9, 5), Some(CLEAR));
        assert!(!doc.undo());
        assert!(doc.redo() && doc.redo() && !doc.redo());
        assert_eq!(doc.ground(5, 5), Some(CLEAR));
        assert_eq!(doc.ground(9, 5), Some([w1.id, 0]));
    }

    #[test]
    fn strokes_leave_no_gaps_and_lay_pieces_side_by_side() {
        let mut doc = new();
        let w1 = TemplateType::from_name("W1").unwrap();
        let mut stroke = None;
        doc.paint(&Art, w1, None, &mut stroke, (5, 5));
        doc.paint(&Art, w1, None, &mut stroke, (15, 10));
        for x in 5..=15 {
            assert!(
                (5..=10).any(|y| doc.ground(x, y) == Some([w1.id, 0])),
                "{x}"
            );
        }
        assert!(doc.undo());
        assert!(doc.now.cells.iter().all(|&c| c == CLEAR));
        // 2×2 pieces, from (5, 5): each starts an even number of cells from
        // there, to the left and above too.
        let w2 = TemplateType::from_name("W2").unwrap();
        let mut stroke = None;
        for cell in [(5, 5), (6, 6), (9, 6), (2, 5)] {
            doc.paint(&Art, w2, None, &mut stroke, cell);
        }
        let corners: Vec<i32> = (0..64)
            .filter(|&x| doc.ground(x, 5) == Some([w2.id, 0]))
            .collect();
        assert_eq!(corners, [1, 3, 5, 7, 9]);
        assert_eq!(doc.ground(5, 7), Some(CLEAR));
    }

    #[test]
    fn a_saved_map_opens_the_same() {
        let dir = std::env::temp_dir().join(format!("rustydawn-editor-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("TEST.INI");
        let mut doc = new();
        let w1 = TemplateType::from_name("W1").unwrap();
        doc.stamp(&Art, w1, None, 5, 5);
        doc.save(&path).unwrap();
        assert!(!doc.is_changed());
        let again = MapDoc::open(&path).unwrap();
        assert_eq!(again.now, doc.now);
        assert!(!again.is_changed());
        assert_eq!(fs::read(dir.join("TEST.BIN")).unwrap().len(), 8192);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn scripts_place_things() {
        let script = "building BadGuy GUN 20 10 64\nvehicle GoodGuy MTNK 24 10 64 128 Area Guard\n\
                      soldier GoodGuy E1 26 10.3\noverlay TI 5 5 4 3\ntree T01 30 20\n\
                      waypoint 26 22 22\nmove soldier 26 10.3 27 11.2\nremove tree 30 21\n\
                      set Basic Player BadGuy\n";
        let mut doc = new();
        for edit in Edit::parse_script(script).unwrap() {
            assert!(doc.apply(&Art, &edit).unwrap(), "{edit:?}");
        }
        assert_eq!(
            doc.ini().get("UNITS", "000"),
            Some("GoodGuy,MTNK,128,664,64,Area Guard,None")
        );
        assert_eq!(
            doc.ini().get("INFANTRY", "000"),
            Some("GoodGuy,E1,256,731,2,Guard,0,None")
        );
        assert_eq!(doc.ini().entries("OVERLAY").len(), 12);
        assert!(doc.ini().entries("TERRAIN").is_empty());
        assert_eq!(doc.ini().get("Basic", "Player"), Some("BadGuy"));
        for bad in [
            "vehicle GoodGuy NOPE 1 1",
            "vehicle Nobody MTNK 1 1",
            "vehicle GoodGuy MTNK 1",
            "vehicle GoodGuy MTNK 1 1 0 256 Dance",
            "soldier GoodGuy E1 1 1.5",
            "tree T01 1 1 2 2",
            "remove house 1 1",
        ] {
            assert!(Edit::parse(bad).is_err(), "{bad}");
        }
        // What can't be done is an error, too.
        let edit = Edit::parse("vehicle GoodGuy MTNK 24 10").unwrap().unwrap();
        assert!(doc.apply(&Art, &edit).is_err());
    }

    #[test]
    fn scripts_make_the_same_changes() {
        let script = "# a pond\nstep\nstamp W2 10 20\n\nstep\nerase 10 20 2 1\nundo\n\
                      stamp w2 30 30 1\nbounds 5 5 70 10\n";
        let mut doc = new();
        for edit in Edit::parse_script(script).unwrap() {
            doc.apply(&Art, &edit).unwrap();
        }
        let w2 = TemplateType::from_name("W2").unwrap().id;
        assert_eq!(doc.ground(10, 20), Some([w2, 0]));
        assert_eq!(doc.ground(30, 30), Some([w2, 1]));
        // Kept on the map.
        assert_eq!((doc.bounds().x, doc.bounds().width), (5, 59));
        for bad in [
            "stamp NOPE 1 1",
            "stamp W2 1 1 4",
            "erase 1",
            "paint 1 1",
            "undo 2",
        ] {
            assert!(Edit::parse(bad).is_err(), "{bad}");
        }
    }
}
