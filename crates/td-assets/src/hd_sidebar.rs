//! The Remastered Collection's sidebar, for playing with its art: a panel
//! down the window's right side with the credits along the top, the radar,
//! the Repair, Sell and Map buttons, and under them everything that can be
//! built, three pictures wide, in tabs: structures, soldiers, vehicles (and
//! aircraft), and support, which has nothing yet (special weapons aren't
//! ported). What it does is the classic sidebar's ([`crate::sidebar`], whose
//! state it shows); only how it looks, and where things are, is its own.
//!
//! The art is read from the player's own install: the interface's sheet in
//! `TEXTURES_SRGB.MEG` (one picture of 6871×6716, of which only the pieces
//! wanted are read, and its index), which of the sheet's pictures is each
//! building's or unit's from `CONFIG.MEG`, and the lettering, from there
//! too. The layouts in there aren't readable, so where the pieces go was
//! measured from the pieces themselves; it may not be the Remaster's to the
//! pixel. The pictures of units that aren't EA's are our own.
//!
//! Its size is the window's height's: the pieces stack to 2164 pixels, a
//! 4K screen's height. In a tall, narrow window there are more rows of
//! pictures instead.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use td_data::BuildKind;
use td_formats::StringTable;
use td_sim::factory::{Product, STEP_COUNT};
use td_sim::house::House;
use td_sim::sidebar::Buildable;
use td_sim::world::World;

use crate::hd_radar::HdRadar;
use crate::picture::{Area, Lettering, Picture};
use crate::radar::{RadarSpot, Tactical};
use crate::remaster::Archive;
use crate::scenario_map::TheaterArt;
use crate::sidebar::{SidebarArt, SidebarView};

/// Measured on the art, at its full size.
const WIDTH: f32 = 868.0;
const TOP_HEIGHT: f32 = 82.0;
const CREDITS: [f32; 4] = [92.0, 18.0, 464.0, 72.0];
const MENU: [f32; 4] = [6.0, 7.0, 82.0, 76.0];
const PUT_AWAY: [f32; 4] = [786.0, 7.0, 862.0, 76.0];
const RADAR_Y: f32 = 82.0;
const RADAR: [f32; 4] = [19.0, 98.0, 849.0, 826.0];
const BUTTONS_Y: f32 = 845.0;
/// Repair, Sell and Map: the first's place, and how far apart they are.
const BUTTON: [f32; 4] = [24.0, 860.0, 284.0, 938.0];
const BUTTON_STEP: f32 = 280.0;
const BUILD_Y: f32 = 952.0;
const BUILD_X: f32 = 81.0;
const TAB: [f32; 4] = [105.0, 978.0, 273.0, 1048.0];
const TAB_STEP: f32 = 191.0;
/// The first picture's place, and how far apart they are.
const SLOT: [f32; 4] = [120.0, 1070.0, 340.0, 1231.0];
const SLOT_STEP: (f32, f32) = (235.0, 177.8);
const COLUMNS: usize = 3;
const ROWS: usize = 6;
/// The build panel's height before its rows, and after.
const BUILD_HEAD: f32 = 113.0;
const BUILD_FOOT: f32 = 32.0;
const BUILD_HEIGHT: f32 = 1212.0;
const HEIGHT: f32 = BUILD_Y + BUILD_HEIGHT;
/// The groove beside the pictures, for a scroll bar.
const GROOVE: [f32; 4] = [823.0, 1066.0, 839.0, 2124.0];
/// The power meter's steps, in the power panel.
const METER: (f32, f32) = (18.0, BUILD_Y + 45.0);
const METER_HEIGHT: f32 = 1122.0;
/// No more of the window's width than this.
const WIDEST: f32 = 0.3;

const GREEN: [u8; 3] = [140, 255, 70];
const YELLOW: [u8; 3] = [255, 220, 60];
const WHITE: [u8; 3] = [235, 240, 240];

/// The pieces of the sheet the panel is made of.
const PIECES: [&str; 33] = [
    "UI_SIDEBAR_TOPBUTTON",
    "UI_SIDEBAR_RADARBG",
    "UI_SIDEBAR_SELLREPAIRBG",
    "UI_SIDEBAR_BUILDBARBG",
    "UI_SIDEBAR_POWERBG",
    "UI_SIDEBAR_POWERFRAMING",
    "UI_SIDEBAR_POWERMETEROFF",
    "UI_SIDEBAR_MENUBUTTON_OFF",
    "UI_SIDEBAR_MENUBUTTON_HOVER",
    "UI_SIDEBAR_MINIMIZEBUTTON_OFF",
    "UI_SIDEBAR_MINIMIZEBUTTON_HOVER",
    "UI_SIDEBAR_MAXIMIZEBUTTON_OFF",
    "UI_SIDEBAR_MAXIMIZEBUTTON_HOVER",
    "UI_SIDEBAR_BUTTON_REPAIR_OFF",
    "UI_SIDEBAR_BUTTON_REPAIR_ON",
    "UI_SIDEBAR_BUTTON_REPAIR_HOVER",
    "UI_SIDEBAR_BUTTON_SELL_OFF",
    "UI_SIDEBAR_BUTTON_SELL_ON",
    "UI_SIDEBAR_BUTTON_SELL_HOVER",
    "UI_SIDEBAR_BUTTON_MAP_OFF",
    "UI_SIDEBAR_BUTTON_MAP_ON",
    "UI_SIDEBAR_BUTTON_MAP_HOVER",
    "UI_SIDEBAR_BUTTON_STRUCTURES_OFF",
    "UI_SIDEBAR_BUTTON_STRUCTURES_ON",
    "UI_SIDEBAR_BUTTON_INFANTRY_OFF",
    "UI_SIDEBAR_BUTTON_INFANTRY_ON",
    "UI_SIDEBAR_BUTTON_VEHICLES_OFF",
    "UI_SIDEBAR_BUTTON_VEHICLES_ON",
    // (The sheet's own spelling.)
    "UI_SIDEBAR_BUTTON_SUPERS_OF",
    "UI_SIDEBAR_BUTTON_SUPERS_ON",
    "UI_SIDEBAR_TABBUTTON_PULSE",
    "UI_SIDEBAR_FACTIONLOGO_GDI",
    "UI_SIDEBAR_FACTIONLOGO_NOD",
];

const SRGB: &str = "DATA\\ART\\TEXTURES\\SRGB\\";
/// The radar coming on: sixteen pictures, four across, of which the last
/// is empty.
const OPENING: &str = "ANIM_RADARON.DDS";
const OPENING_SIDE: i32 = 4;
const OPENING_FRAMES: i32 = 15;

/// The tabs, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Structures,
    Infantry,
    Vehicles,
    Support,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Structures, Tab::Infantry, Tab::Vehicles, Tab::Support];

    /// The tab a kind of thing is in.
    fn of(kind: BuildKind) -> Self {
        match kind {
            BuildKind::Building => Tab::Structures,
            BuildKind::Infantry => Tab::Infantry,
            BuildKind::Unit | BuildKind::Aircraft => Tab::Vehicles,
        }
    }

    /// Its button, not chosen and chosen.
    fn pieces(self) -> (&'static str, &'static str) {
        match self {
            Tab::Structures => (
                "UI_SIDEBAR_BUTTON_STRUCTURES_OFF",
                "UI_SIDEBAR_BUTTON_STRUCTURES_ON",
            ),
            Tab::Infantry => (
                "UI_SIDEBAR_BUTTON_INFANTRY_OFF",
                "UI_SIDEBAR_BUTTON_INFANTRY_ON",
            ),
            Tab::Vehicles => (
                "UI_SIDEBAR_BUTTON_VEHICLES_OFF",
                "UI_SIDEBAR_BUTTON_VEHICLES_ON",
            ),
            Tab::Support => ("UI_SIDEBAR_BUTTON_SUPERS_OF", "UI_SIDEBAR_BUTTON_SUPERS_ON"),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Tab::Structures => "Structures",
            Tab::Infantry => "Infantry",
            Tab::Vehicles => "Vehicles",
            Tab::Support => "Support",
        }
    }
}

/// What can be built in a tab, in the sidebar's order.
pub fn in_tab(world: &World, tab: Tab) -> Vec<Buildable> {
    let columns = world.sidebar.columns.iter();
    columns
        .flat_map(|c| c.buildables.iter().copied())
        .filter(|b| Tab::of(b.kind) == tab)
        .collect()
}

/// What's under a point of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdHit {
    Menu,
    /// The button that puts the panel away, and back.
    PutAway,
    Radar,
    Repair,
    Sell,
    Map,
    Power,
    Tab(Tab),
    /// A picture: its place in the tab's list.
    Slot(usize),
    /// The groove beside the pictures, above or below the scroll bar.
    PageUp,
    PageDown,
    /// Elsewhere on it.
    Panel,
}

/// The interface's sheet: a huge picture, and where each piece is on it.
struct Sheet {
    archive: Archive,
    /// Its width and height, and where its pixels start in the file.
    size: (u32, u32),
    start: u64,
    pieces: HashMap<String, [u32; 4]>,
}

impl Sheet {
    const PICTURE: &str = "MT_COMMANDBAR_COMMON.TGA";
    const INDEX: &str = "MT_COMMANDBAR_COMMON.MTD";

    fn open(path: &Path) -> Result<Self> {
        let mut archive = Archive::open(path)?;
        let index = archive
            .read(&format!("{SRGB}{}", Self::INDEX))
            .context("no interface index")?;
        let pieces = read_index(&index).context("the interface index isn't as expected")?;
        let header = archive
            .read_part(&format!("{SRGB}{}", Self::PICTURE), 0, 18)
            .context("no interface sheet")?;
        let word = |at: usize| u32::from(u16::from_le_bytes([header[at], header[at + 1]]));
        // Plain 32-bit colour, rows from the bottom, is all that's read.
        if header[1] != 0 || header[2] != 2 || header[16] != 32 || header[17] & 0x30 != 0 {
            bail!("the interface sheet isn't a plain picture");
        }
        Ok(Self {
            archive,
            size: (word(12), word(14)),
            start: 18 + u64::from(header[0]),
            pieces,
        })
    }

    fn piece(&mut self, name: &str) -> Option<Picture> {
        let &[x, y, w, h] = self.pieces.get(&name.to_ascii_uppercase())?;
        if x + w > self.size.0 || y + h > self.size.1 {
            return None;
        }
        let path = format!("{SRGB}{}", Self::PICTURE);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let from = u64::from(self.size.1 - 1 - row) * u64::from(self.size.0) + u64::from(x);
            let bytes = self
                .archive
                .read_part(&path, self.start + from * 4, w as usize * 4)?;
            rgba.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[2], p[1], p[0], p[3]]),
            );
        }
        Picture::from_rgba(w, h, rgba)
    }
}

/// The sheet's index: each piece's name (without `.TGA`) and its left, top,
/// width and height.
fn read_index(bytes: &[u8]) -> Option<HashMap<String, [u32; 4]>> {
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != 0xFFFF_FFFE {
        return None;
    }
    let count = word(4)?;
    let mut at = 8;
    let mut out = HashMap::new();
    for _ in 0..count {
        let length = word(at)? as usize;
        let name = bytes.get(at + 4..(at + 4).checked_add(length)?)?;
        at += 4 + length;
        let name = name.split(|&c| c == 0).next().unwrap_or(name);
        let name = String::from_utf8_lossy(name).to_ascii_uppercase();
        let place = [word(at)?, word(at + 4)?, word(at + 8)?, word(at + 12)?];
        // (Then the offset and size before its edges were trimmed, which
        // none of the pieces used here had, and a flag.)
        at += 33;
        out.insert(name.trim_end_matches(".TGA").to_string(), place);
    }
    Some(out)
}

/// Which of the sheet's pictures is each type's: `NUKE` → `BUILDICON_TD_...`.
fn read_icons(xml: &str) -> HashMap<String, String> {
    let between = |s: &str, a: &str, b: &str| -> Option<String> {
        let from = s.find(a)? + a.len();
        let length = s[from..].find(b)?;
        Some(s[from..from + length].trim().to_string())
    };
    xml.split("<ObjectTypeClass ")
        .skip(1)
        .filter_map(|block| {
            let block = block.split("</ObjectTypeClass>").next()?;
            let name = between(block, "Name=\"", "\"")?;
            let icon = between(block, "<BuildIcon>", "</BuildIcon>")?;
            Some((name.strip_prefix("TD_")?.to_string(), icon))
        })
        .collect()
}

type Key = (u8, i8);

fn key(b: &Buildable) -> Key {
    (b.kind as u8, b.id)
}

/// The panel: its art, as read and at the size it's drawn, and what's the
/// interface's own: the tab chosen and how far each is scrolled.
pub struct HdSidebar {
    sheet: Sheet,
    icons: HashMap<String, String>,
    names: HashMap<Key, String>,
    font: Lettering,
    pieces: HashMap<&'static str, Picture>,
    /// The pieces at the panel's size.
    scaled: HashMap<&'static str, Picture>,
    /// The panel with nothing on it.
    bare: Picture,
    pictures: HashMap<Key, Picture>,
    /// The radar coming on, once read.
    opening: Option<Vec<Picture>>,
    radar: HdRadar,
    /// The window it was last fitted to, in its own pixels.
    window: (i32, i32),
    scale: f32,
    rows: usize,
    tab: Tab,
    /// The rows scrolled past, for each tab.
    top: [usize; 4],
}

impl HdSidebar {
    /// Reads the art in the Remaster's `Data` folder.
    pub fn open(data: &Path, strings: &StringTable) -> Result<Self> {
        let mut sheet = Sheet::open(&data.join("TEXTURES_SRGB.MEG"))?;
        let mut config = Archive::open(&data.join("CONFIG.MEG"))?;
        let icons = config
            .read("DATA\\XML\\OBJECTS\\UNITS\\CNCBUILDABLES.XML")
            .map(|xml| read_icons(&String::from_utf8_lossy(&xml)))
            .context("no list of build pictures")?;
        let font = config
            .read("DATA\\ART\\FONTS\\FRANCKERW1G-CONDENSEDREG.TTF")
            .and_then(Lettering::from_bytes)
            .context("no lettering")?;
        let mut pieces = HashMap::new();
        for name in PIECES {
            let piece = sheet
                .piece(name)
                .with_context(|| format!("no {name} in the interface sheet"))?;
            pieces.insert(name, piece);
        }
        Ok(Self {
            sheet,
            icons,
            names: names(strings),
            font,
            pieces,
            scaled: HashMap::new(),
            bare: Picture::default(),
            pictures: HashMap::new(),
            opening: None,
            radar: HdRadar::default(),
            window: (0, 0),
            scale: 0.0,
            rows: ROWS,
            tab: Tab::default(),
            top: [0; 4],
        })
    }

    /// Starts over for another mission.
    pub fn reload(&mut self) {
        self.tab = Tab::default();
        self.top = [0; 4];
        self.radar = HdRadar::default();
        // (A picture may have been the classic one, in the last theater's
        // colours.)
        self.pictures.clear();
    }

    /// Fits it to a window, in the screen's own pixels: true if it changed.
    pub fn fit(&mut self, window: (i32, i32)) -> bool {
        if window == self.window {
            return false;
        }
        self.window = window;
        let (scale, rows) = fitted(window);
        self.scale = scale;
        self.rows = rows;
        self.scaled.clear();
        self.pictures.clear();
        self.opening = None;
        self.bare = Picture::default();
        true
    }

    /// How big it is, out or put away.
    pub fn size(&self, out: bool) -> (i32, i32) {
        let height = if out {
            self.window.1
        } else {
            self.px(TOP_HEIGHT)
        };
        (self.px(WIDTH), height)
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn area(&self, a: [f32; 4]) -> Area {
        let [x0, y0, x1, y1] = a.map(|v| self.px(v));
        (x0, y0, x1, y1)
    }

    fn radar_size(&self) -> (i32, i32) {
        let (x0, y0, x1, y1) = self.area(RADAR);
        (x1 - x0, y1 - y0)
    }

    fn slot(&self, place: usize) -> Area {
        let (dx, dy) = (
            (place % COLUMNS) as f32 * SLOT_STEP.0,
            (place / COLUMNS) as f32 * SLOT_STEP.1,
        );
        self.area([SLOT[0] + dx, SLOT[1] + dy, SLOT[2] + dx, SLOT[3] + dy])
    }

    fn groove(&self) -> Area {
        let more = (self.rows - ROWS) as f32 * SLOT_STEP.1;
        self.area([GROOVE[0], GROOVE[1], GROOVE[2], GROOVE[3] + more])
    }

    /// The scroll bar's top and bottom in its groove, if there's more than
    /// shows.
    fn bar(&self, world: &World) -> Option<(i32, i32)> {
        let all = in_tab(world, self.tab).len().div_ceil(COLUMNS);
        if all <= self.rows {
            return None;
        }
        let (_, y0, _, y1) = self.groove();
        let at = |row: usize| y0 + (y1 - y0) * row as i32 / all as i32;
        let top = self.top[self.tab as usize].min(all - self.rows);
        Some((at(top), at(top + self.rows)))
    }

    /// What's under a point of the panel.
    pub fn hit(&self, world: &World, out: bool, at: (i32, i32)) -> HdHit {
        let on = |(x0, y0, x1, y1): Area| (x0..x1).contains(&at.0) && (y0..y1).contains(&at.1);
        if on(self.area(MENU)) {
            return HdHit::Menu;
        }
        if on(self.area(PUT_AWAY)) {
            return HdHit::PutAway;
        }
        if !out {
            return HdHit::Panel;
        }
        if on(self.area(RADAR)) {
            return HdHit::Radar;
        }
        let beside = |a: [f32; 4], step: f32, i: usize| {
            let dx = step * i as f32;
            self.area([a[0] + dx, a[1], a[2] + dx, a[3]])
        };
        for (i, hit) in [HdHit::Repair, HdHit::Sell, HdHit::Map]
            .into_iter()
            .enumerate()
        {
            if on(beside(BUTTON, BUTTON_STEP, i)) {
                return hit;
            }
        }
        for (i, tab) in Tab::ALL.into_iter().enumerate() {
            if on(beside(TAB, TAB_STEP, i)) {
                return HdHit::Tab(tab);
            }
        }
        for place in 0..self.rows * COLUMNS {
            if on(self.slot(place)) {
                let index = place + self.top[self.tab as usize] * COLUMNS;
                return HdHit::Slot(index);
            }
        }
        if on(self.groove())
            && let Some((top, bottom)) = self.bar(world)
        {
            if at.1 < top {
                return HdHit::PageUp;
            }
            if at.1 >= bottom {
                return HdHit::PageDown;
            }
        }
        if at.0 < self.px(BUILD_X) && at.1 >= self.px(BUILD_Y) {
            return HdHit::Power;
        }
        HdHit::Panel
    }

    /// What a point of the panel is over on the radar's map, if it's
    /// showing.
    pub fn spot(
        &self,
        view: &SidebarView,
        world: &World,
        tactical: &Tactical,
        (x, y): (i32, i32),
    ) -> Option<RadarSpot> {
        let (x0, y0, _, _) = self.area(RADAR);
        let at = (x - x0, y - y0);
        crate::hd_radar::spot(&view.radar, world, tactical, self.radar_size(), at)
    }

    /// The picture at a place in the tab's list.
    pub fn entry(&self, world: &World, index: usize) -> Option<Buildable> {
        in_tab(world, self.tab).get(index).copied()
    }

    /// Opens a tab, if there's anything in it.
    pub fn choose(&mut self, world: &World, tab: Tab) {
        if !in_tab(world, tab).is_empty() {
            self.tab = tab;
        }
    }

    /// Keeps a tab open that has something in it, if any has, and no
    /// further down than it goes: once a tick, or when something changes.
    pub fn settle(&mut self, world: &World) {
        let filled = |t: &Tab| !in_tab(world, *t).is_empty();
        if !filled(&self.tab)
            && let Some(tab) = Tab::ALL.into_iter().find(filled)
        {
            self.tab = tab;
        }
        for tab in Tab::ALL {
            let all = in_tab(world, tab).len().div_ceil(COLUMNS);
            let top = &mut self.top[tab as usize];
            *top = (*top).min(all.saturating_sub(self.rows));
        }
    }

    /// Scrolls the pictures by so many rows, down if positive.
    pub fn scroll(&mut self, world: &World, rows: i32) {
        let top = &mut self.top[self.tab as usize];
        *top = top.saturating_add_signed(rows as isize);
        self.settle(world);
    }

    /// The rows a click in the scroll bar's groove moves by.
    pub fn page(&self) -> i32 {
        self.rows as i32 - 1
    }

    /// A piece at the panel's size.
    fn piece(&mut self, name: &'static str) -> &Picture {
        let scale = self.scale;
        let pieces = &self.pieces;
        self.scaled.entry(name).or_insert_with(|| {
            let full = &pieces[name];
            let side = |v: i32| (v as f32 * scale).round() as i32;
            full.scaled(side(full.width), side(full.height))
        })
    }

    /// The panel with nothing on it, as high as its window.
    fn bare(&mut self) -> &Picture {
        if self.bare.width == 0 {
            let more = ((self.rows - ROWS) as f32 * SLOT_STEP.1).round() as i32;
            let mut full = Picture::new(WIDTH as i32, HEIGHT as i32 + more);
            for (name, x, y) in [
                ("UI_SIDEBAR_TOPBUTTON", 0.0, 0.0),
                ("UI_SIDEBAR_RADARBG", 0.0, RADAR_Y),
                ("UI_SIDEBAR_SELLREPAIRBG", 0.0, BUTTONS_Y),
            ] {
                full.put(&self.pieces[name], (x as i32, y as i32));
            }
            let (head, foot) = (BUILD_HEAD as i32, BUILD_FOOT as i32);
            for (name, x, y, (head, foot)) in [
                ("UI_SIDEBAR_BUILDBARBG", BUILD_X, BUILD_Y, (head, foot)),
                ("UI_SIDEBAR_POWERBG", 0.0, BUILD_Y, (24, 24)),
                ("UI_SIDEBAR_POWERMETEROFF", METER.0, METER.1, (0, 0)),
                (
                    "UI_SIDEBAR_POWERFRAMING",
                    -3.0,
                    BUILD_Y + 10.0,
                    (head, head),
                ),
            ] {
                let piece = &self.pieces[name];
                let piece = piece.stretched(head, foot, piece.height + more);
                full.put(&piece, (x as i32, y as i32));
            }
            self.bare = full.scaled(self.px(WIDTH), self.window.1);
        }
        &self.bare
    }

    /// The meter's steps alight: as far up as `part`, in a colour.
    fn light_meter(&self, onto: &mut Picture, part: f32, colour: [u16; 3]) {
        let more = (self.rows - ROWS) as f32 * SLOT_STEP.1;
        let full = METER_HEIGHT + more;
        let top = METER.1 + full * (1.0 - part);
        let (x0, y0, x1, y1) = self.area([METER.0 + 2.0, top, METER.0 + 43.0, METER.1 + full]);
        let at = |x: i32, y: i32| ((y * onto.width + x) * 4) as usize;
        for y in y0.max(0)..y1.min(onto.height) {
            for x in x0..x1 {
                let at = at(x, y);
                // Brightened, so that the steps' own shading shows.
                for (c, &m) in onto.rgba[at..at + 3].iter_mut().zip(&colour) {
                    *c = ((u32::from(*c) * 2 + 24) * u32::from(m) / 255).min(255) as u8;
                }
            }
        }
    }

    /// A building's or unit's picture, the size of its slot, with its name:
    /// the Remaster's, our own for a new unit, or the classic one.
    fn picture(
        &mut self,
        b: &Buildable,
        classic: &SidebarArt,
        theater: &TheaterArt,
    ) -> Option<&Picture> {
        let at = key(b);
        if !self.pictures.contains_key(&at) {
            let name = b.product()?.name();
            let icon = self.icons.get(name).cloned();
            let found = crate::expansion::large_icon(name)
                .or_else(|| self.sheet.piece(&icon?))
                .or_else(|| {
                    let shape = classic.cameo(b.kind, b.id)?;
                    let rgba = theater.palette.to_rgba(&shape.frame(0).ok()?, false);
                    Picture::from_rgba(shape.width().into(), shape.height().into(), rgba)
                })?;
            // The slots are a little wider than the pictures: they fill it
            // across, and lose a little above and below.
            let (x0, y0, x1, y1) = self.slot(0);
            let (w, h) = (x1 - x0, y1 - y0);
            let tall = (found.height * w / found.width.max(1)).max(h);
            let off = (tall - h) / 2;
            let mut fitted = found.scaled(w, tall).cut((0, off, w, off + h));
            // What it's called, along the bottom.
            if let Some(name) = self.names.get(&at) {
                let size = (34.0 * self.scale).max(11.0);
                let strip = (0, h - size as i32 - 1, w, h);
                fitted.fill(strip, [0; 3], 130);
                let inside = (2, strip.1, w - 2, h);
                self.font.print_in(&mut fitted, name, size, inside, WHITE);
            }
            self.pictures.insert(at, fitted);
        }
        self.pictures.get(&at)
    }

    /// Draws the panel: whole, or with only its top if it's put away.
    pub fn draw(
        &mut self,
        view: &SidebarView,
        (classic, theater): (&SidebarArt, &TheaterArt),
        world: &World,
        tactical: &Tactical,
        hover: Option<HdHit>,
    ) -> Picture {
        self.settle(world);
        // Read before it's needed: it takes long enough to notice.
        if self.opening.is_none() {
            let size = self.radar_size();
            self.opening = Some(opening(&mut self.sheet.archive, size));
        }
        let (w, h) = self.size(view.active);
        let mut out = self.bare().cut((0, 0, w, h));
        let button = |panel: &mut Self, out: &mut Picture, name, place: [f32; 4]| {
            let (x, y, _, _) = panel.area(place);
            out.put(panel.piece(name), (x, y));
        };
        let on = |hit: HdHit| hover == Some(hit);
        let menu = if on(HdHit::Menu) {
            "UI_SIDEBAR_MENUBUTTON_HOVER"
        } else {
            "UI_SIDEBAR_MENUBUTTON_OFF"
        };
        button(self, &mut out, menu, MENU);
        let away = match (view.active, on(HdHit::PutAway)) {
            (true, false) => "UI_SIDEBAR_MINIMIZEBUTTON_OFF",
            (true, true) => "UI_SIDEBAR_MINIMIZEBUTTON_HOVER",
            (false, false) => "UI_SIDEBAR_MAXIMIZEBUTTON_OFF",
            (false, true) => "UI_SIDEBAR_MAXIMIZEBUTTON_HOVER",
        };
        button(self, &mut out, away, PUT_AWAY);
        let credits = format!("$ {}", view.credits_shown());
        let place = self.area(CREDITS);
        let size = 50.0 * self.scale;
        self.font.print_in(&mut out, &credits, size, place, GREEN);
        if !view.active {
            return out;
        }
        self.draw_radar(&mut out, view, theater, world, tactical);
        self.draw_power(&mut out, view, world);
        // Repair and Sell are lit while their mode is on; Map while there's
        // a map to zoom.
        use td_sim::click::Mode;
        for (i, (hit, lit, [off, lit_piece, over])) in [
            (
                HdHit::Repair,
                view.mode == Some(Mode::Repair),
                [
                    "UI_SIDEBAR_BUTTON_REPAIR_OFF",
                    "UI_SIDEBAR_BUTTON_REPAIR_ON",
                    "UI_SIDEBAR_BUTTON_REPAIR_HOVER",
                ],
            ),
            (
                HdHit::Sell,
                view.mode == Some(Mode::Sell),
                [
                    "UI_SIDEBAR_BUTTON_SELL_OFF",
                    "UI_SIDEBAR_BUTTON_SELL_ON",
                    "UI_SIDEBAR_BUTTON_SELL_HOVER",
                ],
            ),
            (
                HdHit::Map,
                view.radar.active && view.radar.zoomed,
                [
                    "UI_SIDEBAR_BUTTON_MAP_OFF",
                    "UI_SIDEBAR_BUTTON_MAP_ON",
                    "UI_SIDEBAR_BUTTON_MAP_HOVER",
                ],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let dx = BUTTON_STEP * i as f32;
            let place = [BUTTON[0] + dx, BUTTON[1], BUTTON[2] + dx, BUTTON[3]];
            let usable = hit != HdHit::Map || view.radar.active;
            let name = match (on(hit) && usable, lit) {
                (true, _) => over,
                (false, true) => lit_piece,
                (false, false) => off,
            };
            button(self, &mut out, name, place);
        }
        self.draw_tabs(&mut out, world, hover);
        self.draw_slots(&mut out, (classic, theater), world, hover);
        if let Some((top, bottom)) = self.bar(world) {
            let (x0, _, x1, _) = self.groove();
            out.fill((x0, top, x1, bottom), [110, 130, 135], 255);
            out.edge((x0, top, x1, bottom), 1, [170, 190, 195], 255);
        }
        out
    }

    fn draw_radar(
        &mut self,
        out: &mut Picture,
        view: &SidebarView,
        theater: &TheaterArt,
        world: &World,
        tactical: &Tactical,
    ) {
        let (x, y, x1, y1) = self.area(RADAR);
        let size = self.radar_size();
        let opening_now = view.radar.opening();
        // The last of the pictures fade, with the map behind them.
        if view.radar.active || opening_now.is_some_and(|open| open > 0.6) {
            let map = self.radar.draw(&view.radar, theater, world, tactical, size);
            out.put(&map, (x, y));
        }
        if let Some(open) = opening_now {
            let frame = (open * OPENING_FRAMES as f32) as usize;
            if let Some(picture) = self
                .opening
                .iter()
                .flatten()
                .nth(frame.min(OPENING_FRAMES as usize - 1))
            {
                out.put(picture, (x, y));
            }
            return;
        }
        if view.radar.active {
            return;
        }
        // Nothing to show: whose side it is.
        let logo = if world.act_like(world.scenario.player) == House::Good {
            "UI_SIDEBAR_FACTIONLOGO_GDI"
        } else {
            "UI_SIDEBAR_FACTIONLOGO_NOD"
        };
        let logo = self.piece(logo);
        let at = (x + x1 - logo.width, y + y1 - logo.height);
        out.put(logo, (at.0 / 2, at.1 / 2));
    }

    fn draw_power(&self, out: &mut Picture, view: &SidebarView, world: &World) {
        let (power, drain) = view.power_shown();
        let player = world.scenario.player as usize;
        let (p, d) = (world.power[player], world.drain[player]);
        let colour = if d > p * 2 {
            [255, 60, 40]
        } else if d > p {
            [255, 200, 40]
        } else {
            [110, 255, 60]
        };
        self.light_meter(out, power, colour);
        if d > 0 {
            let full = METER_HEIGHT + (self.rows - ROWS) as f32 * SLOT_STEP.1;
            let at = METER.1 + full * (1.0 - drain);
            let x = METER.0 - 6.0;
            let line = self.area([x, at - 4.0, x + 57.0, at + 4.0]);
            out.fill(line, WHITE, 255);
            out.edge(line, 1, [0; 3], 255);
        }
    }

    /// The tabs: one with nothing in it is dim; one with something under
    /// way has a bar of how far it is; and one with a building ready to put
    /// down, not open, glows on and off.
    fn draw_tabs(&mut self, out: &mut Picture, world: &World, hover: Option<HdHit>) {
        for (i, tab) in Tab::ALL.into_iter().enumerate() {
            let dx = TAB_STEP * i as f32;
            let place = [TAB[0] + dx, TAB[1], TAB[2] + dx, TAB[3]];
            let area = self.area(place);
            let open = tab == self.tab;
            let entries = in_tab(world, tab);
            let (off, on) = tab.pieces();
            let piece = self.piece(if open { on } else { off });
            if entries.is_empty() {
                let dim = piece.tinted([110; 3]);
                out.put(&dim, (area.0, area.1));
                continue;
            }
            out.put(piece, (area.0, area.1));
            if !open && hover == Some(HdHit::Tab(tab)) {
                out.fill(area, WHITE, 40);
            }
            let making = |b: &Buildable| b.factory.and_then(|f| world.factories.get(f));
            let furthest = entries
                .iter()
                .filter_map(making)
                .map(|f| f.completion())
                .max();
            let Some(done) = furthest else {
                continue;
            };
            let inside = self.area([
                place[0] + 10.0,
                place[3] - 14.0,
                place[2] - 10.0,
                place[3] - 6.0,
            ]);
            let wide = (inside.2 - inside.0) * i32::from(done) / i32::from(STEP_COUNT);
            out.fill(inside, [0; 3], 200);
            out.fill((inside.0, inside.1, inside.0 + wide, inside.3), GREEN, 255);
            if !open && done == STEP_COUNT && world.frame % 16 < 8 {
                let pulse = self.piece("UI_SIDEBAR_TABBUTTON_PULSE");
                // (It reaches a little past the button all round.)
                let at = (
                    (area.0 + area.2 - pulse.width) / 2,
                    (area.1 + area.3 - pulse.height) / 2,
                );
                out.put(pulse, at);
            }
        }
    }

    fn draw_slots(
        &mut self,
        out: &mut Picture,
        (classic, theater): (&SidebarArt, &TheaterArt),
        world: &World,
        hover: Option<HdHit>,
    ) {
        let player = world.scenario.player as usize;
        let first = self.top[self.tab as usize] * COLUMNS;
        let entries = in_tab(world, self.tab);
        let shown = entries.iter().enumerate().skip(first);
        for (index, b) in shown.take(self.rows * COLUMNS) {
            let area = self.slot(index - first);
            if let Some(picture) = self.picture(b, classic, theater) {
                out.put(picture, (area.0, area.1));
            }
            let factory = b.factory.and_then(|f| world.factories.get(f));
            let busy = world.houses[player].production[b.kind as usize].is_some();
            let big = 44.0 * self.scale;
            match factory {
                Some(f) if f.has_completed() => {
                    self.font.print_in(out, "READY", big, area, GREEN);
                }
                Some(f) => {
                    let done = f32::from(f.completion()) / f32::from(STEP_COUNT);
                    sweep(out, area, done);
                    if !f.is_building() {
                        self.font.print_in(out, "ON HOLD", big, area, YELLOW);
                    }
                }
                // Another of its kind is being built.
                None if busy => out.fill(area, [0; 3], 140),
                None => {}
            }
            if hover == Some(HdHit::Slot(index)) {
                let thick = self.px(5.0).max(1);
                out.edge(area, thick, GREEN, 200);
            }
        }
    }

    /// A note on what the mouse is over, to show beside the panel, and how
    /// far down its middle goes.
    pub fn tip(&self, view: &SidebarView, world: &World, hit: HdHit) -> Option<(Picture, i32)> {
        let player = world.scenario.player as usize;
        let middle = |(_, y0, _, y1): Area| (y0 + y1) / 2;
        let buttons = middle(self.area(BUTTON));
        let (lines, y) = match hit {
            HdHit::Menu => (vec!["Options".to_string()], middle(self.area(MENU))),
            HdHit::PutAway => {
                let what = if view.active {
                    "Put the sidebar away (Tab)"
                } else {
                    "Bring the sidebar back (Tab)"
                };
                (vec![what.to_string()], middle(self.area(PUT_AWAY)))
            }
            HdHit::Repair => (vec!["Repair buildings".to_string()], buttons),
            HdHit::Sell => (vec!["Sell buildings".to_string()], buttons),
            HdHit::Map if view.radar.active => (vec!["Zoom the radar".to_string()], buttons),
            HdHit::Tab(tab) => {
                let empty = in_tab(world, tab).is_empty();
                let mut lines = vec![tab.title().to_string()];
                if empty {
                    lines.push("Nothing to build here".to_string());
                }
                (lines, middle(self.area(TAB)))
            }
            HdHit::Power => {
                let made = format!("Power made: {}", world.power[player]);
                let used = format!("Power used: {}", world.drain[player]);
                let (_, y0, _, y1) = self.groove();
                (vec![made, used], (y0 + y1) / 2)
            }
            HdHit::Slot(index) => {
                let b = self.entry(world, index)?;
                let name = self.names.get(&key(&b))?.clone();
                let place = index.checked_sub(self.top[self.tab as usize] * COLUMNS)?;
                let cost = b.product()?.cost();
                (vec![name, format!("$ {cost}")], middle(self.slot(place)))
            }
            _ => return None,
        };
        let size = (40.0 * self.scale).max(13.0);
        let wide = lines
            .iter()
            .map(|l| self.font.width(l, size))
            .fold(0.0, f32::max);
        let gap = (size * 0.5).round();
        let step = size * 1.15;
        let width = (wide + gap * 2.0).ceil() as i32;
        let height = (step * lines.len() as f32 + gap).ceil() as i32;
        let mut out = Picture::new(width, height);
        out.fill((0, 0, width, height), [10, 14, 16], 225);
        out.edge((0, 0, width, height), 1, [110, 130, 135], 255);
        for (i, line) in lines.iter().enumerate() {
            let at = (gap, (gap / 2.0 + step * i as f32).round());
            let colour = if i == 0 { WHITE } else { GREEN };
            self.font.print(&mut out, line, size, at, colour);
        }
        Some((out, y))
    }
}

/// The panel's scale in a window, and how many rows of pictures it has: it
/// is exactly as high as the window, with enough rows not to be too wide.
fn fitted((w, h): (i32, i32)) -> (f32, usize) {
    let widest = (w as f32 * WIDEST / WIDTH).max(0.05);
    let mut rows = ROWS;
    loop {
        let height = HEIGHT + (rows - ROWS) as f32 * SLOT_STEP.1;
        let scale = h as f32 / height;
        if scale <= widest || rows == 40 {
            return (scale, rows);
        }
        rows += 1;
    }
}

/// Darkens what isn't done of a picture: the light part grows clockwise from
/// the top.
fn sweep(out: &mut Picture, area: Area, done: f32) {
    let (cx, cy) = (
        (area.0 + area.2) as f32 / 2.0,
        (area.1 + area.3) as f32 / 2.0,
    );
    let turn = std::f32::consts::TAU;
    for y in area.1..area.3 {
        for x in area.0..area.2 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let angle = dx.atan2(-dy).rem_euclid(turn) / turn;
            if angle >= done {
                out.blend(x, y, [0; 3], 150);
            }
        }
    }
}

/// The radar coming on, a window of the radar's size at each step; none if
/// it isn't there.
fn opening(archive: &mut Archive, (w, h): (i32, i32)) -> Vec<Picture> {
    let sheet = archive
        .read(&format!("{SRGB}{OPENING}"))
        .and_then(|bytes| td_formats::dds::decode(&bytes).ok())
        .and_then(|p| Picture::from_rgba(p.width, p.height, p.pixels));
    let Some(sheet) = sheet else {
        return Vec::new();
    };
    let (fw, fh) = (sheet.width / OPENING_SIDE, sheet.height / OPENING_SIDE);
    (0..OPENING_FRAMES)
        .map(|i| {
            let (x, y) = (i % OPENING_SIDE * fw, i / OPENING_SIDE * fh);
            sheet.cut((x, y, x + fw, y + fh)).scaled(w, h)
        })
        .collect()
}

/// What each thing that can be built is called.
fn names(strings: &StringTable) -> HashMap<Key, String> {
    let name = |full: &str| match td_data::text::type_name(full) {
        Some(n) => String::from_utf8_lossy(strings.get(n)).into_owned(),
        None => full.to_string(),
    };
    let mut out = HashMap::new();
    let mut add = |kind: BuildKind, id: i8, full: &str| {
        if Product::of(kind, id).is_some() {
            out.insert((kind as u8, id), name(full));
        }
    };
    for b in td_data::BUILDINGS.iter() {
        add(BuildKind::Building, b.id, b.full_name);
    }
    for u in td_data::UNITS.iter() {
        add(BuildKind::Unit, u.id, u.full_name);
    }
    for i in td_data::INFANTRY.iter() {
        add(BuildKind::Infantry, i.id, i.full_name);
    }
    for a in td_data::AIRCRAFT.iter() {
        add(BuildKind::Aircraft, a.id, a.full_name);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fills_the_windows_height() {
        for (w, h) in [(3840, 2160), (2560, 1080), (1280, 720), (1366, 768)] {
            let (scale, rows) = fitted((w, h));
            assert_eq!(rows, ROWS, "{w}×{h}");
            assert!((HEIGHT * scale - h as f32).abs() < 0.5);
        }
        // A window on its side gets more rows, not a panel across it.
        let (scale, rows) = fitted((1080, 1920));
        assert!(rows > ROWS);
        assert!(WIDTH * scale <= 1080.0 * WIDEST);
        let height = HEIGHT + (rows - ROWS) as f32 * SLOT_STEP.1;
        assert!((height * scale - 1920.0).abs() < 0.5);
    }

    #[test]
    fn reads_the_sheets_index() {
        let mut bytes = vec![0xFE, 0xFF, 0xFF, 0xFF, 2, 0, 0, 0];
        for (name, place) in [("ONE.TGA\0\0", [1, 2, 3, 4]), ("two.tga", [5, 6, 7, 8u32])] {
            bytes.extend((name.len() as u32).to_le_bytes());
            bytes.extend(name.as_bytes());
            for v in place.into_iter().chain([0, 0, place[2], place[3]]) {
                bytes.extend(v.to_le_bytes());
            }
            bytes.push(0);
        }
        let index = read_index(&bytes).unwrap();
        assert_eq!(index["ONE"], [1, 2, 3, 4]);
        assert_eq!(index["TWO"], [5, 6, 7, 8]);
        // Cut short, or something else.
        assert!(read_index(&bytes[..40]).is_none());
        assert!(read_index(b"something else").is_none());
    }

    #[test]
    fn a_type_without_a_picture_doesnt_take_the_nexts() {
        let xml = r#"
            <ObjectTypeClass Name="TD_FACT" Classification="X"></ObjectTypeClass>
            <ObjectTypeClass Name="TD_HAND"><BuildIcon>BuildIcon_TD_HandOfNod</BuildIcon>
            </ObjectTypeClass>
            <ObjectTypeClass Name="RA_HAND"><BuildIcon>Other</BuildIcon></ObjectTypeClass>"#;
        let icons = read_icons(xml);
        assert_eq!(icons.len(), 1);
        assert_eq!(icons["HAND"], "BuildIcon_TD_HandOfNod");
    }

    #[test]
    fn everything_that_can_be_built_has_a_tab() {
        assert_eq!(Tab::of(BuildKind::Aircraft), Tab::Vehicles);
        assert_eq!(Tab::of(BuildKind::Building), Tab::Structures);
        // Their places don't overlap, nor reach past the panel.
        const { assert!(TAB[0] + 3.0 * TAB_STEP + 168.0 < WIDTH) };
        const { assert!(BUTTON[0] + 2.0 * BUTTON_STEP + 260.0 < WIDTH) };
        const { assert!(SLOT[0] + 2.0 * SLOT_STEP.0 + 220.0 < GROOVE[0]) };
    }
}
