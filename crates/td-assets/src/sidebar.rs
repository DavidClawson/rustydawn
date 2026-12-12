//! The 1995 game's screen furniture around the map: the tab bar along the
//! top (Options, the credits, Sidebar), and, when it is out, the sidebar
//! down the right: the radar's frame, the power bar, the Repair, Sell and
//! Map buttons, and the two strips of things to build, each picture with
//! its clock wipe, "Ready" or "On hold".
//!
//! It is laid out as the original's high-resolution screen (640×400, the
//! code's `factor` of 2), with everything on the right kept to the right
//! edge of a screen of any size, and drawn onto a palette canvas the size of
//! the screen (colour 0 left see-through for the map). On a taller screen,
//! which the original never had, the strips show more pictures and the power
//! bar is longer ([`SidebarView::set_height`]). What it shows comes
//! from the simulation (`td_sim::sidebar`); the strips' scrolling, the power
//! bar's movement and the credits counter are the interface's own, and move
//! once a game tick, as the original's did.
//!
//! The radar in the sidebar's top is [`crate::radar`]'s.
//!
//! The Repair and Sell buttons each switch a mode of the mouse on or off
//! (`mode`), and show pressed while it is on; what a click does in each is
//! the simulation's (`td_sim::click::World::mode_click`).
//!
//! Not yet: the help text over a picture, and the special weapons.
//!
//! port: SIDEBAR.CPP (the 1995 SidebarClass and StripClass drawing and
//! input), POWER.CPP PowerClass, TAB.CPP TabClass, CREDITS.CPP CreditClass,
//! RADAR.CPP RadarClass::One_Time (the layout)

use anyhow::Result;
use td_data::BuildKind;
use td_data::text::{TXT_TAB_BUTTON_CONTROLS, TXT_TAB_SIDEBAR};
use td_formats::{Font, Palette, Shp, TranslucentColor, TranslucentTable};
use td_sim::house::House;
use td_sim::sidebar::Buildable;
use td_sim::world::World;

use crate::game_data::GameData;
use crate::ui::{Canvas, Text};

/// The original's screen.
const SCREEN_W: i32 = 640;
pub const SCREEN_H: i32 = 400;
/// The tab bar's height (`Tab_Height`, 8 × factor).
pub const TAB_HEIGHT: i32 = 16;
/// The sidebar's width (`SideBarWidth`, 80 × factor).
pub const SIDEBAR_WIDTH: i32 = 160;
/// The radar's place (`RadarClass::One_Time`): its top is a little above the
/// tab bar's bottom, and it is 140 high.
const RAD_Y: i32 = TAB_HEIGHT - 2;
const RAD_HEIGHT: i32 = 140;
/// The sidebar proper starts under the radar (`SideY`), with the buttons'
/// row (`TopHeight`) on top.
const SIDE_Y: i32 = RAD_Y + RAD_HEIGHT + 1;
const TOP_HEIGHT: i32 = 9 * 2 + 4 * 2;
/// The power bar down the sidebar's left (`PowerClass::One_Time`).
const POW_Y: i32 = RAD_Y + RAD_HEIGHT + 26;
const POW_WIDTH: i32 = 16;
/// Where the metal beside the power bar starts.
const METAL_X: i32 = 20;
/// Where its art ends, on a screen that tall.
const POW_BOTTOM: i32 = POW_Y + 100 + 486;
/// A strip (`StripClass`): pictures 64×48, 70 wide, four showing on the
/// original's screen.
const OBJECT_WIDTH: i32 = 64;
const OBJECT_HEIGHT: i32 = 48;
const STRIP_WIDTH: i32 = 70;
const MAX_VISIBLE: usize = 4;
/// The strips' top, and the height of the scroll buttons under them.
const STRIP_Y: i32 = SIDE_Y + TOP_HEIGHT + 1;
const SCROLL_HEIGHT: i32 = 26;
/// Where the metal's lower part goes (`HSIDE2.SHP`): two rows of pictures'
/// frames, the scroll buttons', and plain metal.
const SIDE2_Y: i32 = 158 + 118;
/// The plain metal's first row in there, and how many.
const PLAIN_METAL: (i32, i32) = (130, 340);
/// Pixels a picture moves each tick while a strip scrolls (not scaled for
/// the high-resolution screen).
const SCROLL_RATE: i32 = 8;
/// The pictures are centred in the strip.
const LEFT_EDGE_OFFSET: i32 = (STRIP_WIDTH - OBJECT_WIDTH) / 2;
/// The scroll buttons are 32 wide, spaced evenly under the strip.
const BUTTON_SPACING_OFFSET: i32 = (STRIP_WIDTH - 32 * 2) / 3;
/// Power (or drain) per step of the bar; each step covers a sixth of the
/// height left.
const POWER_STEP_LEVEL: i32 = 100;
const POWER_STEP_FACTOR: i32 = 6;
/// `PipEnum`: the "Ready" and "Hold" tags in `HPIPS.SHP`.
const PIP_READY: u16 = 3;
const PIP_HOLDING: u16 = 4;
/// `ShapeButtonClass` frames.
const PRESSED_SHAPE: u16 = 1;
const DISABLED_SHAPE: u16 = 2;
/// The Repair, Sell (`Upgrade`) and Map (`Zoom`) buttons' places
/// (`SidebarClass::One_Time`), as the 640-wide screen has them; each is
/// its shape's size.
const REPAIR_BUTTON: (i32, i32) = (484, 160);
const SELL_BUTTON: (i32, i32) = (480 + 57, 160);
const MAP_BUTTON: (i32, i32) = (480 + 110, 160);
const BUTTON_SIZE: (i32, i32) = (49, 16);
/// Colours (WWSTD.H `ColorType`).
const BLACK: u8 = 12;
const GREEN: u8 = 3;
const LTGREY: u8 = 14;
/// The 12-point gradient font's colours for the tabs' green text
/// (`_textfontpal[11]`, background TBLACK).
const TAB_TEXT: [u8; 16] = [0, 1, 4, 166, 41, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// The art the sidebar and tabs draw with, for one theater and side.
pub struct SidebarArt {
    side1: Shp,
    side2: Shp,
    strip: Shp,
    clock: Shp,
    up: Shp,
    down: Shp,
    power: Shp,
    power_bar: Shp,
    repair: Shp,
    sell: Shp,
    map: Shp,
    pips: Shp,
    tabs: Shp,
    radar: Option<Shp>,
    font: Font,
    options: Vec<u8>,
    sidebar: Vec<u8>,
    /// The clock wipe's shade: its green darkens what's under it toward
    /// light grey.
    clock_table: TranslucentTable,
    /// The pictures (`NAMEICNH.TEM` and so on), by kind and type number.
    cameos: Vec<(BuildKind, i8, Shp)>,
}

impl SidebarArt {
    /// Loads the art for the world's theater and the player's side.
    ///
    /// port: SIDEBAR.CPP SidebarClass::One_Time, StripClass::One_Time,
    /// Init_Theater (the clock's table); POWER.CPP PowerClass::One_Time;
    /// TAB.CPP TabClass::One_Time; BDATA.CPP, UDATA.CPP, IDATA.CPP and
    /// AADATA.CPP One_Time (the pictures)
    pub fn load(
        data: &mut GameData,
        world: &World,
        palette: &Palette,
        strings: &td_formats::StringTable,
    ) -> Result<Self> {
        let mut shp = |name: &str| -> Result<Shp> { Ok(Shp::from_bytes(data.read(name)?)?) };
        let side = if world.act_like(world.scenario.player) == House::Good {
            "HRADAR.GDI"
        } else {
            "HRADAR.NOD"
        };
        let art = Self {
            side1: shp("HSIDE1.SHP")?,
            side2: shp("HSIDE2.SHP")?,
            strip: shp("HSTRIP.SHP")?,
            clock: shp("HCLOCK.SHP")?,
            up: shp("HSTRIPUP.SHP")?,
            down: shp("HSTRIPDN.SHP")?,
            power: shp("HPOWER.SHP")?,
            power_bar: shp("HPWRBAR.SHP")?,
            repair: shp("HREPAIR.SHP")?,
            sell: shp("HSELL.SHP")?,
            map: shp("HMAP.SHP")?,
            pips: shp("HPIPS.SHP")?,
            tabs: shp("HTABS.SHP")?,
            radar: shp(side).ok(),
            font: Font::from_bytes(data.read("12GRNGRD.FNT")?)?,
            options: strings.get(TXT_TAB_BUTTON_CONTROLS).to_vec(),
            sidebar: strings.get(TXT_TAB_SIDEBAR).to_vec(),
            clock_table: clock_table(palette),
            cameos: Vec::new(),
        };
        let suffix = world.theater.suffix();
        let mut cameos = Vec::new();
        let mut add = |kind, id: i8, name: &str| {
            let short: String = name.chars().take(4).collect();
            if let Ok(bytes) = data.read(&format!("{short}ICNH.{suffix}"))
                && let Ok(shape) = Shp::from_bytes(bytes)
            {
                cameos.push((kind, id, shape));
            }
        };
        for b in td_data::BUILDINGS.iter().filter(|b| b.is_buildable) {
            add(BuildKind::Building, b.id, b.name);
        }
        let units = || td_data::UNITS.iter().filter(|u| u.is_buildable);
        for u in units().filter(|u| !u.is_new()) {
            add(BuildKind::Unit, u.id, u.name);
        }
        for i in td_data::INFANTRY.iter().filter(|i| !i.is_new()) {
            add(BuildKind::Infantry, i.id, i.name);
        }
        for a in td_data::AIRCRAFT.iter().filter(|a| a.is_buildable) {
            add(BuildKind::Aircraft, a.id, a.name);
        }
        // The score screen's font is what the pictures' names are drawn in.
        let font = data.try_read("SCOREFNT.FNT")?;
        let font = font.and_then(|bytes| Font::from_bytes(bytes).ok());
        for u in units().filter(|u| u.is_new()) {
            let icon = crate::expansion::icon(u.name, u.full_name, font.as_ref(), palette);
            if let Some(shape) = icon {
                cameos.push((BuildKind::Unit, u.id, shape));
            }
        }
        for i in td_data::INFANTRY.iter().filter(|i| i.is_new()) {
            let icon = crate::expansion::icon(i.name, i.full_name, font.as_ref(), palette);
            if let Some(shape) = icon {
                cameos.push((BuildKind::Infantry, i.id, shape));
            }
        }
        Ok(Self { cameos, ..art })
    }

    pub(crate) fn cameo(&self, kind: BuildKind, id: i8) -> Option<&Shp> {
        self.cameos
            .iter()
            .find(|(k, i, _)| *k == kind && *i == id)
            .map(|(_, _, s)| s)
    }

    fn tab_text(&self) -> Text<'_> {
        Text {
            font: &self.font,
            xspace: 1,
            yspace: 0,
            colors: TAB_TEXT,
        }
    }
}

/// The clock's translucent table, built with the colour-cycling entries
/// taken as white so nothing shades toward them.
///
/// port: SIDEBAR.CPP SidebarClass::StripClass::Init_Theater (ClockCols)
fn clock_table(palette: &Palette) -> TranslucentTable {
    let mut bytes = Vec::with_capacity(768);
    for index in 0..=255u8 {
        let rgb = if (32..32 + 7).contains(&index) {
            [0x3F; 3]
        } else {
            palette.raw(index)
        };
        bytes.extend_from_slice(&rgb);
    }
    let palette = Palette::from_bytes(&bytes).expect("768 bytes make a palette");
    TranslucentTable::build_general(
        &palette,
        &[TranslucentColor {
            source: GREEN,
            dest: LTGREY,
            fading: 180,
        }],
    )
}

/// What's under a point of the screen, for the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The map.
    Map,
    OptionsTab,
    SidebarTab,
    /// Elsewhere on the tab bar.
    Tabs,
    /// A picture on a strip: the strip, and the entry's place in its list.
    Cameo(usize, usize),
    /// A strip's up or down button.
    Up(usize),
    Down(usize),
    /// The radar's window.
    Radar,
    /// The Repair button.
    RepairButton,
    /// The Sell button.
    SellButton,
    /// The Map button (zooms the radar).
    MapButton,
    /// Elsewhere on the sidebar.
    Sidebar,
}

/// One strip's scrolling (`StripClass`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct StripView {
    /// The first entry showing.
    top_index: usize,
    /// Scroll steps asked for and not yet made: down if positive.
    scroller: i32,
    /// How far through a step the pictures have moved.
    slid: i32,
    is_scrolling: bool,
    is_scrolling_down: bool,
}

impl StripView {
    /// One tick of scrolling.
    ///
    /// port: SIDEBAR.CPP StripClass::AI (the scrolling)
    fn ai(&mut self, count: usize, rows: usize) {
        if !self.is_scrolling && self.scroller != 0 {
            if count <= rows {
                self.scroller = 0;
            } else if self.scroller < 0 {
                if self.top_index == 0 {
                    self.scroller = 0;
                } else {
                    self.scroller += 1;
                    self.is_scrolling_down = false;
                    self.is_scrolling = true;
                    self.top_index -= 1;
                    self.slid = 0;
                }
            } else if self.top_index + rows >= count {
                self.scroller = 0;
            } else {
                self.scroller -= 1;
                self.slid = OBJECT_HEIGHT;
                self.is_scrolling_down = true;
                self.is_scrolling = true;
            }
        }
        if self.is_scrolling {
            if self.is_scrolling_down {
                self.slid -= SCROLL_RATE;
                if self.slid <= 0 {
                    self.is_scrolling = false;
                    self.slid = 0;
                    self.top_index += 1;
                }
            } else {
                self.slid += SCROLL_RATE;
                if self.slid >= OBJECT_HEIGHT {
                    self.is_scrolling = false;
                    self.slid = 0;
                }
            }
        }
        // An entry gone from the end leaves no gap at the bottom.
        self.top_index = self.top_index.min(count.saturating_sub(rows));
    }
}

/// The power bar's two heights, each moving a pixel a tick toward where it
/// should be and then bouncing.
///
/// port: POWER.CPP PowerClass (`PowerHeight`, `DrainHeight` and their
/// bounces)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Gauge {
    height: i32,
    desired: i32,
    recorded: Option<i32>,
    bounce: i32,
    dir: i32,
}

impl Gauge {
    /// One tick, in a bar with so much room.
    fn ai(&mut self, value: i32, room: i32) {
        if self.recorded != Some(value) {
            self.desired = power_height(value, room);
            self.recorded = Some(value);
            self.bounce = 12;
            self.dir = (self.desired - self.height).signum();
            if self.dir == 0 {
                self.bounce = 0;
            }
        }
        if self.bounce != 0 && self.height == self.desired {
            self.bounce -= 1;
        } else if self.height != self.desired {
            self.height += self.dir;
        }
    }

    /// The height drawn: while bouncing, a little either side.
    fn shown(&self, room: i32) -> i32 {
        const MODTABLE: [i32; 13] = [0, -1, 0, 1, 0, -1, -2, -1, 0, 1, 2, 1, 0];
        let h = if self.height == self.desired {
            self.height + MODTABLE[self.bounce as usize] * self.dir
        } else {
            self.height
        };
        h.clamp(0, room)
    }

    /// The bar has another height: it stands where it should in that.
    fn refit(&mut self, room: i32) {
        if let Some(value) = self.recorded {
            self.desired = power_height(value, room);
            self.height = self.desired;
            self.bounce = 0;
        }
    }
}

/// How high the bar stands for so much power: each hundred covers a sixth of
/// what's left.
///
/// port: POWER.CPP PowerClass::Power_Height
fn power_height(mut value: i32, room: i32) -> i32 {
    let mut height = 0;
    for _ in 0..value / POWER_STEP_LEVEL {
        height += (room - height) / POWER_STEP_FACTOR;
        value -= POWER_STEP_LEVEL;
    }
    if value != 0 {
        height += ((room - height) / POWER_STEP_FACTOR) * value / POWER_STEP_LEVEL;
    }
    height.clamp(0, room)
}

/// The credits shown, counting toward what the player has.
///
/// port: CREDITS.CPP CreditClass
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Credits {
    current: i32,
    countdown: i32,
}

impl Credits {
    /// Counts toward `credits`; whether it moved up or down, for the
    /// ticking sound.
    ///
    /// port: CREDITS.CPP CreditClass::AI, Graphic_Logic (the sound)
    fn ai(&mut self, credits: i32, forced: bool) -> Option<bool> {
        let credits = credits.max(0);
        if self.current == credits {
            return None;
        }
        if forced {
            self.current = credits;
            return None;
        }
        if self.countdown != 0 {
            self.countdown -= 1;
        }
        if self.countdown != 0 {
            return None;
        }
        let up = self.current < credits;
        let adder = ((credits - self.current).abs() >> 5).clamp(1, 71 + 72);
        self.current += if up { adder } else { -adder };
        self.countdown = 1;
        Some(up)
    }
}

/// The interface's side of the sidebar.
#[derive(Debug, Clone, Default)]
pub struct SidebarView {
    /// The sidebar is out. It comes out when something is added to it, and
    /// the Sidebar tab (or the Tab key) puts it away and back.
    pub active: bool,
    /// The screen's height, if it's more than the original's.
    height: i32,
    strips: [StripView; 2],
    /// The entries seen, to notice new ones.
    seen: Vec<(BuildKind, i8)>,
    power: Gauge,
    drain: Gauge,
    credits: Credits,
    /// A scroll button held down, drawn pressed.
    pub pressed: Option<Hit>,
    pub radar: crate::radar::RadarView,
    /// The Repair or Sell mode, if one is on.
    pub mode: Option<td_sim::click::Mode>,
}

impl SidebarView {
    /// Starts showing a world: out if anything is on the sidebar, with the
    /// credits counted up already.
    pub fn new(world: &World) -> Self {
        let mut view = Self::default();
        view.ai(world);
        // The radar opens on the first tick, heard.
        view.radar = crate::radar::RadarView::default();
        let player = world.scenario.player;
        view.credits.ai(world.available_money(player), true);
        view
    }

    /// Fits the sidebar to a screen this high: as many pictures to a strip
    /// as there's room for, at least the original's four, and the power bar
    /// down to the bottom.
    pub fn set_height(&mut self, height: i32) {
        if height == self.height {
            return;
        }
        self.height = height;
        let room = self.power_room();
        self.power.refit(room);
        self.drain.refit(room);
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    /// How far up its bar the power stands, and the power drained, out of
    /// 1.
    pub(crate) fn power_shown(&self) -> (f32, f32) {
        let room = self.power_room();
        let part = |gauge: &Gauge| gauge.shown(room) as f32 / room.max(1) as f32;
        (part(&self.power), part(&self.drain))
    }

    /// The credits as they're shown, counting up or down to what there is.
    pub(crate) fn credits_shown(&self) -> i32 {
        self.credits.current
    }

    /// The pictures showing on each strip.
    fn rows(&self) -> usize {
        let room = self.height - STRIP_Y - SCROLL_HEIGHT;
        ((room / OBJECT_HEIGHT).max(0) as usize).max(MAX_VISIBLE)
    }

    /// Where the power bar ends.
    fn power_bottom(&self) -> i32 {
        self.height.clamp(SCREEN_H, POW_BOTTOM)
    }

    /// How high the power bar can stand.
    fn power_room(&self) -> i32 {
        self.power_bottom() - POW_Y - 2
    }

    /// One game tick of the interface: the sidebar comes out for something
    /// new, the strips scroll, the power bar and credits move, and the
    /// radar goes on or off. Returns the sounds to play (the effects'
    /// names): the credits counting (`"UP"` or `"DOWN"`) and the radar.
    ///
    /// port: SIDEBAR.CPP SidebarClass::Add (`Activate(1)`), StripClass::AI;
    /// POWER.CPP PowerClass::AI; CREDITS.CPP CreditClass::AI; RADAR.CPP
    /// RadarClass::AI
    pub fn ai(&mut self, world: &World) -> Vec<&'static str> {
        let entries: Vec<(BuildKind, i8)> = world
            .sidebar
            .columns
            .iter()
            .flat_map(|c| c.buildables.iter().map(|b| (b.kind, b.id)))
            .collect();
        if entries.iter().any(|e| !self.seen.contains(e)) {
            self.active = true;
        }
        self.seen = entries;
        let rows = self.rows();
        for (strip, column) in self.strips.iter_mut().zip(&world.sidebar.columns) {
            strip.ai(column.buildables.len(), rows);
        }
        let player = world.scenario.player;
        if self.active {
            let room = self.power_room();
            self.power.ai(world.power[player as usize], room);
            self.drain.ai(world.drain[player as usize], room);
        }
        let mut sounds = Vec::new();
        if let Some(up) = self.credits.ai(world.available_money(player), false) {
            sounds.push(if up { "UP" } else { "DOWN" });
        }
        sounds.extend(self.radar.ai(world, self.active));
        sounds
    }

    /// Asks a strip to scroll a step.
    ///
    /// port: SIDEBAR.CPP StripClass::Scroll
    pub fn scroll(&mut self, column: usize, up: bool) {
        self.strips[column].scroller += if up { -1 } else { 1 };
    }

    /// The entry a picture on a strip shows, if any.
    pub fn entry(&self, world: &World, column: usize, slot: usize) -> Option<Buildable> {
        let index = self.strips[column].top_index + slot;
        world.sidebar.columns[column].buildables.get(index).copied()
    }

    /// The part of a `width`×`height` screen the map shows in: left, top,
    /// right and bottom (exclusive).
    pub fn map_rect(&self, width: i32, height: i32) -> (i32, i32, i32, i32) {
        let right = if self.active {
            width - SIDEBAR_WIDTH
        } else {
            width
        };
        (0, TAB_HEIGHT, right, height)
    }

    /// What's under a point of a `width`-wide screen.
    pub fn hit(&self, width: i32, x: i32, y: i32) -> Hit {
        if y < TAB_HEIGHT {
            return if x < SIDEBAR_WIDTH {
                Hit::OptionsTab
            } else if x >= width - SIDEBAR_WIDTH {
                Hit::SidebarTab
            } else {
                Hit::Tabs
            };
        }
        if !self.active || x < width - SIDEBAR_WIDTH {
            return Hit::Map;
        }
        let dx = width - SCREEN_W;
        for (place, hit) in [
            (REPAIR_BUTTON, Hit::RepairButton),
            (SELL_BUTTON, Hit::SellButton),
            (MAP_BUTTON, Hit::MapButton),
        ] {
            let (bx, by) = (place.0 + dx, place.1);
            if (bx..bx + BUTTON_SIZE.0).contains(&x) && (by..by + BUTTON_SIZE.1).contains(&y) {
                return hit;
            }
        }
        let (rx, ry) = (width - SIDEBAR_WIDTH + 16, RAD_Y + 7);
        if (rx..rx + 128).contains(&x) && (ry..ry + 128).contains(&y) {
            return Hit::Radar;
        }
        let strip_height = self.rows() as i32 * OBJECT_HEIGHT;
        for (column, (cx, cy)) in columns().into_iter().enumerate() {
            let (cx, cy) = (cx + dx, cy);
            let (ux, uy) = (cx + BUTTON_SPACING_OFFSET + 1, cy + strip_height - 1);
            let dnx = ux + 32 + BUTTON_SPACING_OFFSET - 2;
            if (uy..uy + 27).contains(&y) {
                if (ux..ux + 32).contains(&x) {
                    return Hit::Up(column);
                }
                if (dnx..dnx + 32).contains(&x) {
                    return Hit::Down(column);
                }
            }
            if (cx..cx + OBJECT_WIDTH).contains(&x) && (cy..cy + strip_height).contains(&y) {
                return Hit::Cameo(column, ((y - cy) / OBJECT_HEIGHT) as usize);
            }
        }
        Hit::Sidebar
    }

    /// Draws the tabs and (if out) the sidebar onto a screen-sized canvas
    /// of colour 0, the radar with it if given its art and the view.
    ///
    /// port: TAB.CPP TabClass::Draw_It, SIDEBAR.CPP SidebarClass::Draw_It,
    /// StripClass::Draw_It, POWER.CPP PowerClass::Draw_It
    pub fn draw(
        &self,
        art: &SidebarArt,
        world: &World,
        radar: Option<(
            &crate::radar::RadarArt,
            &crate::scenario_map::TheaterArt,
            &crate::radar::Tactical,
        )>,
        canvas: &mut Canvas,
    ) {
        let (w, h) = (canvas.width, canvas.height);
        let dx = w - SCREEN_W;
        let all = (0, 0, w, h);
        if self.active {
            let x0 = w - SIDEBAR_WIDTH;
            canvas.fill(x0, TAB_HEIGHT, w - 1, h - 1, BLACK);
            self.draw_power(art, world, canvas, x0);
            match radar {
                Some((radar_art, theater, tactical)) => {
                    let frames = art.radar.as_ref();
                    self.radar
                        .draw(frames, (radar_art, theater), world, tactical, canvas);
                }
                // Without the map: the frame, shut or empty.
                None => {
                    if let Some(frames) = &art.radar {
                        let frame = if self.radar.active {
                            crate::radar::RADAR_ACTIVATED_FRAME
                        } else {
                            0
                        };
                        canvas.shape(frames, frame, (x0, RAD_Y + 1), all, None);
                    }
                }
            }
            canvas.fill(x0, 157, w - 1, 157, 0);
            canvas.shape(&art.side1, 0, (x0, 158), all, None);
            // Not in the original, whose screen was never taller: a longer
            // strip repeats the first picture's frame.
            let more = (self.rows() - MAX_VISIBLE) as i32;
            for i in 0..=more {
                let y = SIDE2_Y + i * OBJECT_HEIGHT;
                let end = if i < more { y + OBJECT_HEIGHT } else { h };
                canvas.shape(&art.side2, 0, (x0, y), (0, y, w, end), None);
            }
            // Below the power bar's art, its plain metal again, from beside
            // where the bar was.
            if let Ok(metal) = art.side2.frame(0) {
                let width = i32::from(art.side2.width());
                for y in self.power_bottom()..h {
                    let from = PLAIN_METAL.0 + (y - POW_BOTTOM).rem_euclid(PLAIN_METAL.1);
                    for x in 0..METAL_X {
                        let pixel = metal[(from * width + 2 * METAL_X - x) as usize];
                        canvas.pixels[(y * w + x0 + x) as usize] = pixel;
                    }
                }
            }
            for (column, strip) in self.strips.iter().enumerate() {
                self.draw_strip(art, world, canvas, column, strip, dx);
            }
            // Repair and Sell show pressed while held or while their mode
            // is on.
            for (shape, place, hit, mode) in [
                (
                    &art.repair,
                    REPAIR_BUTTON,
                    Hit::RepairButton,
                    td_sim::click::Mode::Repair,
                ),
                (
                    &art.sell,
                    SELL_BUTTON,
                    Hit::SellButton,
                    td_sim::click::Mode::Sell,
                ),
            ] {
                let on = self.mode == Some(mode) || self.pressed == Some(hit);
                let frame = if on { PRESSED_SHAPE } else { 0 };
                canvas.shape(shape, frame, (place.0 + dx, place.1), all, None);
            }
            // Map: there's only something to zoom with the radar on.
            let map_frame = if !self.radar.active {
                DISABLED_SHAPE
            } else if self.pressed == Some(Hit::MapButton) {
                PRESSED_SHAPE
            } else {
                0
            };
            canvas.shape(
                &art.map,
                map_frame,
                (MAP_BUTTON.0 + dx, MAP_BUTTON.1),
                all,
                None,
            );
        }
        // The tab bar.
        canvas.fill(0, 0, w - 1, TAB_HEIGHT - 2, BLACK);
        canvas.shape(&art.tabs, 0, (0, 0), all, None);
        canvas.shape(&art.tabs, 0, (w - SIDEBAR_WIDTH, 0), all, None);
        canvas.shape(&art.tabs, 0, (w - 2 * SIDEBAR_WIDTH, 0), all, None);
        canvas.fill(0, TAB_HEIGHT - 1, w - 1, TAB_HEIGHT - 1, BLACK);
        let text = art.tab_text();
        let centred = |canvas: &mut Canvas, s: &[u8], x: i32| {
            canvas.print(&text, s, x - text.width(s) / 2, 0);
        };
        centred(canvas, &art.options, SIDEBAR_WIDTH / 2);
        centred(canvas, &art.sidebar, w - SIDEBAR_WIDTH / 2);
        let credits = self.credits.current.to_string();
        centred(canvas, credits.as_bytes(), w - 240);
    }

    /// port: POWER.CPP PowerClass::Draw_It
    fn draw_power(&self, art: &SidebarArt, world: &World, canvas: &mut Canvas, x0: i32) {
        let bottom = self.power_bottom() - 1;
        let power = self.power.shown(self.power_room());
        let drain = self.drain.shown(self.power_room());
        let w = canvas.width;
        let above = (0, 0, w, bottom - power);
        canvas.shape(&art.power_bar, 0, (x0, POW_Y), above, None);
        canvas.shape(&art.power_bar, 1, (x0, POW_Y + 100), above, None);
        if power != 0 {
            let player = world.scenario.player as usize;
            let (p, d) = (world.power[player], world.drain[player]);
            let color = if d > p * 2 {
                4
            } else if d > p {
                2
            } else {
                0
            };
            let below = (0, bottom - power, w, canvas.height);
            canvas.shape(&art.power_bar, 2 + color, (x0, POW_Y), below, None);
            canvas.shape(&art.power_bar, 3 + color, (x0, POW_Y + 100), below, None);
        }
        let all = (0, 0, w, canvas.height);
        canvas.shape(&art.power, 0, (x0, bottom - drain + 1), all, None);
        let _ = POW_WIDTH;
    }

    /// port: SIDEBAR.CPP StripClass::Draw_It
    fn draw_strip(
        &self,
        art: &SidebarArt,
        world: &World,
        canvas: &mut Canvas,
        column: usize,
        strip: &StripView,
        dx: i32,
    ) {
        let (x, y0) = columns()[column];
        let x = x + dx;
        let all = (0, 0, canvas.width, canvas.height);
        let entries = &world.sidebar.columns[column].buildables;
        let visible = self.rows();
        if entries.len() < visible {
            // (On the last four rows, if there are more.)
            let y = y0 - 1 + (visible - MAX_VISIBLE) as i32 * OBJECT_HEIGHT;
            canvas.shape(&art.strip, column as u16, (x + 3, y), all, None);
        }
        let pressed = |hit| self.pressed == Some(hit);
        let ux = x + BUTTON_SPACING_OFFSET + 1;
        let uy = y0 + visible as i32 * OBJECT_HEIGHT - 1;
        let up_frame = u16::from(pressed(Hit::Up(column)));
        canvas.shape(&art.up, up_frame, (ux, uy), all, None);
        let down_frame = u16::from(pressed(Hit::Down(column)));
        let dnx = ux + 32 + BUTTON_SPACING_OFFSET - 2;
        canvas.shape(&art.down, down_frame, (dnx, uy), all, None);
        // The pictures' window: from the column's left, under the buttons'
        // row, as many pictures high as show.
        let window = (
            (canvas.width - SIDEBAR_WIDTH + POW_WIDTH) & !7,
            STRIP_Y,
            canvas.width,
            STRIP_Y + visible as i32 * OBJECT_HEIGHT - 1,
        );
        let player = world.scenario.player as usize;
        let rows = visible + usize::from(strip.is_scrolling);
        for i in 0..rows {
            let index = i + strip.top_index;
            let Some(entry) = entries.get(index) else {
                continue;
            };
            let mut y = y0 + i as i32 * OBJECT_HEIGHT - 1;
            if strip.is_scrolling {
                y -= OBJECT_HEIGHT - strip.slid;
            }
            let at = (x + LEFT_EDGE_OFFSET, y);
            if let Some(cameo) = art.cameo(entry.kind, entry.id) {
                canvas.shape(cameo, 0, at, window, None);
            }
            let factory = entry.factory.and_then(|f| world.factories.get(f));
            let busy = world.houses[player].production[entry.kind as usize].is_some();
            let pip = |canvas: &mut Canvas, frame| {
                let (pw, ph) = (i32::from(art.pips.width()), i32::from(art.pips.height()));
                let (cx, cy) = (
                    at.0 + OBJECT_WIDTH / 2,
                    y + OBJECT_HEIGHT - i32::from(art.pips.height()) - 8,
                );
                canvas.shape(&art.pips, frame, (cx - pw / 2, cy - ph / 2), window, None);
            };
            match factory {
                Some(f) if f.has_completed() => pip(canvas, PIP_READY),
                Some(f) => {
                    let stage = f.completion() + 1;
                    let table = Some(&art.clock_table);
                    canvas.shape(&art.clock, stage, at, window, table);
                    if !f.is_building() {
                        pip(canvas, PIP_HOLDING);
                    }
                }
                // Another of its kind is being built: darkened.
                None if busy => canvas.shape(&art.clock, 0, at, window, Some(&art.clock_table)),
                None => {}
            }
        }
    }
}

/// Draws the placement cursor onto the map's page: a white hatch on each
/// cell of the footprint where the building may go, red where it may not
/// (`TRANS.ICN` icons 0 and 2).
///
/// port: CELL.CPP CellClass::Draw_It (the hash-mark cursor)
pub fn draw_placement(
    page: &mut crate::scenario_map::Page,
    trans: &td_formats::IconSet,
    marks: &[(td_sim::map::CellNumber, bool)],
) {
    for &(cell, good) in marks {
        let Some(stamp) = trans.stamp(if good { 0 } else { 2 }) else {
            continue;
        };
        let (w, h) = (usize::from(trans.width()), usize::from(trans.height()));
        let (x0, y0) = (usize::from(cell % 64) * w, usize::from(cell / 64) * h);
        for row in 0..h {
            for col in 0..w {
                let p = stamp.pixels[row * w + col];
                let (x, y) = (x0 + col, y0 + row);
                if (p != 0 || !stamp.transparent) && x < page.width && y < page.height {
                    page.pixels[y * page.width + x] = p;
                }
            }
        }
    }
}

/// A placement mark (`TRANS.ICN`'s icon: 0 where the building may go, 2
/// where not) as RGBA, with its width and height.
pub fn stamp_rgba(
    trans: &td_formats::IconSet,
    icon: u8,
    palette: &td_formats::Palette,
) -> Option<(u32, u32, Vec<u8>)> {
    let stamp = trans.stamp(icon)?;
    let rgba = stamp
        .pixels
        .iter()
        .flat_map(|&p| {
            if p == 0 && stamp.transparent {
                [0; 4]
            } else {
                let [r, g, b] = palette.rgb8(p);
                [r, g, b, 255]
            }
        })
        .collect();
    Some((u32::from(trans.width()), u32::from(trans.height()), rgba))
}

/// The strips' top-left corners on the 640-wide screen.
///
/// port: SIDEBAR.CPP SidebarClass::One_Time
fn columns() -> [(i32, i32); 2] {
    let width = (SIDEBAR_WIDTH - POW_WIDTH) - (STRIP_WIDTH << 1);
    let spacing = width / 3;
    let x0 = SCREEN_W - SIDEBAR_WIDTH + POW_WIDTH + spacing;
    [(x0, STRIP_Y), (x0 + STRIP_WIDTH + spacing - 1, STRIP_Y)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strips_sit_where_the_original_put_them() {
        assert_eq!(SIDE_Y, 155);
        assert_eq!(POW_Y, 180);
        assert_eq!(columns(), [(497, 182), (567, 182)]);
    }

    #[test]
    fn the_mouse_finds_the_buttons() {
        let mut view = SidebarView::default();
        // A screen wider than the original's: the sidebar keeps to the right.
        let w = 800;
        assert_eq!(view.hit(w, 10, 5), Hit::OptionsTab);
        assert_eq!(view.hit(w, 700, 5), Hit::SidebarTab);
        assert_eq!(view.hit(w, 400, 5), Hit::Tabs);
        assert_eq!(view.hit(w, 700, 200), Hit::Map, "put away");
        view.active = true;
        assert_eq!(view.map_rect(w, 400), (0, 16, 640, 400));
        let (dx, (x0, y0)) = (w - SCREEN_W, columns()[0]);
        assert_eq!(view.hit(w, x0 + dx, y0), Hit::Cameo(0, 0));
        // (The scroll buttons overlap its last row.)
        assert_eq!(
            view.hit(w, x0 + dx + 63, y0 + 3 * 48 + 46),
            Hit::Cameo(0, 3)
        );
        let (x1, _) = columns()[1];
        assert_eq!(view.hit(w, x1 + dx + 10, y0 + 50), Hit::Cameo(1, 1));
        assert_eq!(view.hit(w, x0 + dx + 5, 380), Hit::Up(0));
        assert_eq!(view.hit(w, x0 + dx + 40, 380), Hit::Down(0));
        assert_eq!(view.hit(w, w - 150, 100), Hit::Sidebar, "the radar");
        // Repair, Sell and Map along the top, with gaps between.
        assert_eq!(view.hit(w, 484 + dx, 160), Hit::RepairButton);
        assert_eq!(view.hit(w, 484 + dx + 48, 175), Hit::RepairButton);
        assert_eq!(view.hit(w, 535 + dx, 165), Hit::Sidebar);
        assert_eq!(view.hit(w, 537 + dx, 165), Hit::SellButton);
        assert_eq!(view.hit(w, 590 + dx, 165), Hit::MapButton);
        assert_eq!(view.hit(w, 500 + dx, 176), Hit::Sidebar);
    }

    #[test]
    fn each_hundred_covers_a_sixth_of_what_is_left() {
        let height = |value| power_height(value, SidebarView::default().power_room());
        assert_eq!(height(0), 0);
        assert_eq!(height(100), 36);
        assert_eq!(height(150), 36 + 30 / 2);
        // The steps get too small to move it before the top.
        assert_eq!(height(100_000), 213);
    }

    #[test]
    fn a_taller_screen_shows_more() {
        let mut view = SidebarView {
            active: true,
            ..SidebarView::default()
        };
        let x = columns()[0].0;
        for (height, rows) in [(0, 4), (400, 4), (447, 4), (448, 5), (540, 6), (720, 10)] {
            view.set_height(height);
            assert_eq!(view.rows(), rows, "{height}");
            let under = STRIP_Y + rows as i32 * 48;
            assert!(under + SCROLL_HEIGHT <= height.max(400));
            assert_eq!(view.hit(640, x + 63, under - 2), Hit::Cameo(0, rows - 1));
            assert_eq!(view.hit(640, x + 5, under + 5), Hit::Up(0));
        }
        // The power bar moves there at once, not a pixel a tick.
        view.power.ai(400, view.power_room());
        view.set_height(540);
        let before = view.power.height;
        assert_eq!(before, power_height(400, 540 - POW_Y - 2));
        view.set_height(400);
        assert!(view.power.height < before);
    }

    #[test]
    fn a_strip_scrolls_a_picture_in_six_ticks() {
        let mut strip = StripView {
            scroller: 1,
            ..Default::default()
        };
        strip.ai(6, MAX_VISIBLE);
        assert!(strip.is_scrolling && strip.slid == OBJECT_HEIGHT - SCROLL_RATE);
        for _ in 0..5 {
            strip.ai(6, MAX_VISIBLE);
        }
        assert_eq!((strip.top_index, strip.is_scrolling), (1, false));
        // Not past the end: four show, of six.
        strip.scroller = 5;
        for _ in 0..30 {
            strip.ai(6, MAX_VISIBLE);
        }
        assert_eq!(strip.top_index, 2);
        assert_eq!(strip.scroller, 0);
    }

    #[test]
    fn credits_count_a_thirty_second_of_the_gap_a_tick() {
        let mut credits = Credits::default();
        credits.ai(3200, false);
        assert_eq!(credits.current, 100);
        // (The countdown it sets runs out before it is looked at.)
        credits.ai(3200, false);
        assert_eq!(credits.current, 196);
        credits.ai(197, false);
        assert_eq!(credits.current, 197, "at least one");
        credits.ai(0, true);
        assert_eq!(credits.current, 0);
    }
}
