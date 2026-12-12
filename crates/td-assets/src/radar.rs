//! The radar map at the top of the sidebar: it opens when the player has a
//! Communications Center (or Advanced Communications Center) with enough
//! power, and shows the map shrunk to fit its 128×128 window: the ground as
//! its own tiles scaled down (or as one colour a cell, when that small),
//! buildings as blocks of their house's colour, trees, Tiberium and walls as
//! tiny icons, soldiers and vehicles as dots, and the view as four green
//! corners. A click on it moves the view there, or (with something
//! selected) sends the selection there; the Map button or a right click
//! zooms it in and out.
//!
//! The radar is the interface's: whether it is on comes from the house's
//! buildings and power each tick, as the original's house logic decided,
//! and the rest moves once a game tick.
//!
//! It starts zoomed in, as the original does from the second mission it
//! loads on (`Init_Clear` turns zoom off and then toggles it). The first
//! mission it loads would leave the zoom unset, but no radar can be built
//! that early: the Communications Center comes with mission 3. (Vanilla
//! Conquer starts on the whole map instead.)
//!
//! Not ported: the multiplayer player-names page.
//!
//! port: RADAR.CPP RadarClass; HOUSE.CPP HouseClass::AI (turning it on and
//! off); CONQUER.CPP Get_Radar_Icon; CELL.CPP CellClass::Cell_Color

use td_data::{LandType, OverlayType};
use td_formats::{Palette, Shp, build_fading_table};
use td_sim::cloak::Cloak;
use td_sim::coord::{Coordinate, coord_cell, coord_x, coord_y};
use td_sim::house::House;
use td_sim::layer::ObjectRef;
use td_sim::map::CellNumber;
use td_sim::world::World;

use crate::scenario_map::TheaterArt;
use crate::ui::Canvas;

/// The radar's shape frames: opening counts up to the activated frame from
/// nothing the first time, closing counts on up to the last (shut) frame.
pub const RADAR_ACTIVATED_FRAME: u16 = 22;
pub const MAX_RADAR_FRAMES: u16 = 41;
/// The map's window inside the radar's frame (`RadOffX`, `RadOffY`,
/// `RadIWidth`, `RadIHeight` for the high-resolution screen).
const RAD_OFF_X: i32 = 16;
const RAD_OFF_Y: i32 = 7;
const RAD_I_WIDTH: i32 = 128;
const RAD_I_HEIGHT: i32 = 128;
/// The zoomed-in radar's pixels a cell.
const ZOOMED: i32 = 6;
/// Colours (`ColorType`).
const LTGREEN: u8 = 4;
const BLUE: u8 = 11;
const BLACK: u8 = 12;
const DKGREY: u8 = 13;
const LTGREY: u8 = 14;
const WHITE: u8 = 15;
/// A tree's dot when a cell is one pixel.
const TERRAIN_DOT: u8 = 60;
/// The cycling colours, kept out of the fading tables.
const CYCLE_COLOR_START: u8 = 32;
const CYCLE_COLOR_COUNT: u8 = 7;

/// A house's radar colours: its buildings, and its soldiers and vehicles.
///
/// port: HDATA.CPP (`COLOR_GOOD` and the rest)
pub(crate) fn house_colors(house: House) -> (u8, u8) {
    match house {
        House::Good => (180, 176),
        House::Bad => (123, 127),
        _ => (205, 202),
    }
}

/// A cell's colour when it is one pixel, by its ground.
///
/// port: CONST.CPP Ground (`Color`)
fn ground_color(land: LandType) -> u8 {
    match land {
        LandType::Clear | LandType::Beach => 66,
        LandType::Road => 68,
        LandType::Water => BLUE,
        LandType::Rock | LandType::Wall => DKGREY,
        LandType::Tiberium => 143,
    }
}

/// A shape's radar icons: 3×3 pixels for each cell it covers, for each
/// frame.
struct RadarIcons {
    /// The cells across and down.
    width: usize,
    height: usize,
    /// `frames × height × width × 9` pixels.
    pixels: Vec<u8>,
}

impl RadarIcons {
    /// Shrinks a shape's frames to 3×3 pixels a cell, taking each pixel from
    /// a spot in its third of the cell, or the nearest of its neighbours
    /// with anything there (light green counts as nothing).
    ///
    /// port: CONQUER.CPP Get_Radar_Icon (zoom factor 3)
    fn build(shape: &Shp, frames: u16) -> Self {
        const OFF: [i32; 9] = [0, 0, -1, 1, 0, -1, 1, -1, 1];
        const ZOOM: i32 = 3;
        let (pw, ph) = (i32::from(shape.width()), i32::from(shape.height()));
        let width = ((pw + 12) / 24) as usize;
        let height = ((ph + 12) / 24) as usize;
        let mut pixels = Vec::with_capacity(width * height * 9 * usize::from(frames));
        let val = 24 / ZOOM;
        for frame in 0..frames {
            let Ok(data) = shape.frame(frame) else {
                pixels.resize(pixels.len() + width * height * 9, 0);
                continue;
            };
            let at = |i: i32| usize::try_from(i).ok().and_then(|i| data.get(i)).copied();
            for icony in 0..height as i32 {
                for iconx in 0..width as i32 {
                    for y in 0..ZOOM {
                        for x in 0..ZOOM {
                            let getx = iconx * 24 + x * val + ZOOM / 2;
                            let gety = icony * 24 + y * val + ZOOM / 2;
                            let mut pixel = 0;
                            if getx < pw && gety < ph {
                                // (The original's x and y offsets are the same
                                // list, so it looks along a diagonal.)
                                for off in OFF {
                                    let p = at((gety - off) * pw + getx - off).unwrap_or(0);
                                    pixel = if p == LTGREEN { 0 } else { p };
                                    if pixel != 0 {
                                        break;
                                    }
                                }
                            }
                            pixels.push(pixel);
                        }
                    }
                }
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// The 3×3 icon at `index` (frame × cells + cell).
    fn icon(&self, index: usize) -> Option<&[u8]> {
        self.pixels.get(index * 9..index * 9 + 9)
    }
}

/// The radar's art: the frame's animation (the player's side's), the radar
/// icons of trees and overlays, and the shades they're drawn through.
pub struct RadarArt {
    terrains: Vec<Option<RadarIcons>>,
    overlays: Vec<Option<RadarIcons>>,
    /// Shades a colour toward white (trees, walls).
    brighten: [u8; 256],
    /// Shades a colour toward green (Tiberium).
    green: [u8; 256],
}

impl RadarArt {
    /// Builds the radar icons from the theater's shapes, and the fading
    /// tables from its palette.
    ///
    /// port: TDATA.CPP and ODATA.CPP Init (`Get_Radar_Icon`); DISPLAY.CPP
    /// DisplayClass::Init_Theater (`FadingGreen`, `FadingBrighten`)
    pub fn new(art: &TheaterArt, theater: td_data::Theater) -> Self {
        let terrains = td_data::TERRAINS
            .iter()
            .map(|t| art.terrain(t.id).map(|s| RadarIcons::build(s, 1)))
            .collect();
        let overlays = td_data::OVERLAYS
            .iter()
            .map(|o| {
                art.overlay(o.id)
                    .map(|s| RadarIcons::build(s, s.frame_count()))
            })
            .collect();
        // The tables are built with the cycling colours taken as white, so
        // nothing shades toward them.
        let mut bytes = Vec::with_capacity(768);
        for index in 0..=255u8 {
            let cycling =
                (CYCLE_COLOR_START..CYCLE_COLOR_START + CYCLE_COLOR_COUNT).contains(&index);
            bytes.extend_from_slice(&if cycling {
                [0x3F; 3]
            } else {
                art.palette.raw(index)
            });
        }
        let palette = Palette::from_bytes(&bytes).expect("768 bytes make a palette");
        let mut green = build_fading_table(&palette, 3, 110);
        if theater == td_data::Theater::Desert {
            green[196] = 160;
        }
        Self {
            terrains,
            overlays,
            brighten: build_fading_table(&palette, WHITE, 25),
            green,
        }
    }
}

/// The view on the map, in leptons: its top-left corner and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tactical {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Tactical {
    /// The view's top-left cell and its size in cells.
    ///
    /// port: FUNCTION.H Lepton_To_Cell (the size)
    pub(crate) fn cells(&self) -> (i32, i32, i32, i32) {
        let to_cell = |l: i32| (l + 0x80) >> 8;
        (
            self.x >> 8,
            self.y >> 8,
            to_cell(self.width),
            to_cell(self.height),
        )
    }
}

/// How the radar fits the map in: pixels a cell, the cells it shows, and
/// where in the window they start (centred when they don't fill it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    zoom: i32,
    base_x: i32,
    base_y: i32,
    cell_width: i32,
    cell_height: i32,
    width: i32,
    height: i32,
}

/// What a click on the radar is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarSpot {
    /// A cell of the map.
    Cell(CellNumber),
    /// The window, but past the map's edge.
    Edge,
}

/// The interface's side of the radar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadarView {
    /// It has opened once (C++ `DoesRadarExist`): it reopens from the shut
    /// frame rather than from nothing.
    pub(crate) exists: bool,
    /// It is showing the map (C++ `IsRadarActive`).
    pub active: bool,
    pub(crate) activating: bool,
    pub(crate) deactivating: bool,
    pub(crate) frame: u16,
    /// Zoomed in (C++ `IsZoomed`).
    pub zoomed: bool,
    /// The view's corners close in for a few ticks after a click moves
    /// it.
    pub(crate) special_frame: i32,
}

impl RadarView {
    /// One game tick: the house's radar goes on or off with its
    /// Communications Center and power, and the frame animates. Returns a
    /// sound to play (the effects' names), which the DLL leaves to the
    /// interface.
    ///
    /// port: HOUSE.CPP HouseClass::AI (the radar); RADAR.CPP
    /// RadarClass::AI
    pub fn ai(&mut self, world: &World, sidebar_active: bool) -> Option<&'static str> {
        let player = world.scenario.player;
        let radars = (1u64 << building_id("HQ")) | (1u64 << building_id("EYE"));
        let has = world.bscan[player as usize] & radars != 0;
        let powered = world.power_fraction(player) >= 0x100;
        let sound = if self.active {
            if !has || !powered {
                self.activate(Activate::Off, sidebar_active)
            } else {
                None
            }
        } else if has {
            if powered {
                self.activate(Activate::On, sidebar_active)
            } else {
                None
            }
        } else {
            if self.exists {
                self.activate(Activate::Gone, sidebar_active);
            }
            None
        };
        if self.active && sidebar_active && self.special_frame > 0 {
            self.special_frame -= 1;
        }
        if self.activating {
            if !self.exists {
                self.frame += 1;
                if self.frame >= RADAR_ACTIVATED_FRAME {
                    self.exists = true;
                    self.activate(Activate::Shown, sidebar_active);
                }
            } else {
                self.frame -= 1;
                if self.frame <= RADAR_ACTIVATED_FRAME {
                    self.activate(Activate::Shown, sidebar_active);
                }
            }
        }
        if self.deactivating {
            self.frame += 1;
            if self.frame == MAX_RADAR_FRAMES {
                self.deactivating = false;
            }
        }
        sound
    }

    /// port: RADAR.CPP RadarClass::Radar_Activate
    fn activate(&mut self, control: Activate, sidebar_active: bool) -> Option<&'static str> {
        match control {
            Activate::Off if !sidebar_active => self.activate(Activate::Hidden, true),
            Activate::Off => {
                if self.active && !self.deactivating {
                    self.deactivating = true;
                    self.active = false;
                    if self.activating {
                        self.activating = false;
                    } else {
                        self.frame = RADAR_ACTIVATED_FRAME;
                    }
                    return Some("RADAR_OFF");
                }
                None
            }
            Activate::On if !sidebar_active => self.activate(Activate::Shown, true),
            Activate::On => {
                if !self.activating && !self.active {
                    self.activating = true;
                    if self.deactivating {
                        self.deactivating = false;
                    } else {
                        self.frame = if self.exists { MAX_RADAR_FRAMES } else { 0 };
                    }
                    return Some("RADAR_ON");
                }
                None
            }
            Activate::Hidden => {
                (self.active, self.activating, self.deactivating) = (false, false, false);
                None
            }
            Activate::Shown => {
                (self.active, self.activating, self.deactivating) = (true, false, false);
                None
            }
            Activate::Gone => {
                (self.active, self.activating, self.deactivating) = (false, false, false);
                self.exists = false;
                None
            }
        }
    }

    /// How far it has opened, out of 1, while opening or closing; none when
    /// it's showing the map or shut.
    pub fn opening(&self) -> Option<f32> {
        if !self.activating && !self.deactivating {
            return None;
        }
        let open = f32::from(RADAR_ACTIVATED_FRAME);
        let shut = f32::from(MAX_RADAR_FRAMES);
        let frame = f32::from(self.frame);
        // Opening for the first time counts up to open; after that, opening
        // counts down to it from shut, and closing counts up to shut.
        Some(if self.frame <= RADAR_ACTIVATED_FRAME {
            frame / open
        } else {
            (shut - frame) / (shut - open)
        })
    }

    /// The Map button: zooms in or out.
    ///
    /// port: SIDEBAR.CPP SidebarClass::AI (`BUTTON_ZOOM`), RADAR.CPP
    /// RadarClass::Zoom_Mode
    pub fn toggle_zoom(&mut self) {
        if self.active {
            self.zoomed = !self.zoomed;
        }
    }

    /// port: RADAR.CPP RadarClass::Zoom_Mode
    fn layout(&self, world: &World) -> Layout {
        let b = world.bounds;
        let (zoom, w, h) = if self.zoomed {
            (ZOOMED, RAD_I_WIDTH / ZOOMED, RAD_I_HEIGHT / ZOOMED)
        } else {
            let zoom = (RAD_I_WIDTH / b.width.max(1)).min(RAD_I_HEIGHT / b.height.max(1));
            (zoom, b.width, b.height)
        };
        let (w, h) = (w.min(62), h.min(62));
        let (rem_x, rem_y) = (RAD_I_WIDTH - w * zoom, RAD_I_HEIGHT - h * zoom);
        Layout {
            zoom,
            base_x: rem_x / 2,
            base_y: rem_y / 2,
            cell_width: w,
            cell_height: h,
            width: RAD_I_WIDTH - rem_x,
            // (The original takes the window's width here.)
            height: RAD_I_WIDTH - rem_y,
        }
    }

    /// The cell at the radar's top-left: the view's top-left kept so the
    /// radar stays over the map (zoomed in, it follows the view).
    ///
    /// port: RADAR.CPP RadarClass::Set_Radar_Position
    fn origin(&self, world: &World, layout: &Layout, tactical: &Tactical) -> (i32, i32) {
        let b = world.bounds;
        let (tx, ty, _, _) = tactical.cells();
        let (x, y) = if layout.zoom != 1 {
            (tx - b.x, ty - b.y)
        } else {
            (0, 0)
        };
        let x = x.min(b.width - layout.cell_width).max(0);
        let y = y.min(b.height - layout.cell_height).max(0);
        (x + b.x, y + b.y)
    }

    /// What a point of a `width`-wide screen is over, if it is on the
    /// radar's window while it shows the map.
    ///
    /// port: RADAR.CPP RadarClass::Click_In_Radar, Click_Cell_Calc
    pub fn spot(
        &self,
        world: &World,
        tactical: &Tactical,
        width: i32,
        x: i32,
        y: i32,
    ) -> Option<RadarSpot> {
        if !self.active {
            return None;
        }
        let (rx, ry) = window(width);
        let (x, y) = (x - rx, y - ry);
        if !(0..RAD_I_WIDTH).contains(&x) || !(0..RAD_I_HEIGHT).contains(&y) {
            return None;
        }
        let layout = self.layout(world);
        let (x, y) = (x - layout.base_x, y - layout.base_y);
        if !(0..layout.width).contains(&x) || !(0..layout.height).contains(&y) {
            return Some(RadarSpot::Edge);
        }
        let (ox, oy) = self.origin(world, &layout, tactical);
        let (cx, cy) = (ox + x / layout.zoom, oy + y / layout.zoom);
        Some(RadarSpot::Cell((cy * 64 + cx) as CellNumber))
    }

    /// Where the view goes for a click on a cell of the radar: its
    /// top-left, in leptons, so the cell is about in the middle (kept on
    /// the map). The view's corners close in on it.
    ///
    /// port: RADAR.CPP RadarClass::TacticalClass::Action (no selection);
    /// DISPLAY.CPP DisplayClass::Set_Tactical_Position
    pub fn centre_on(
        &mut self,
        world: &World,
        tactical: &Tactical,
        cell: CellNumber,
    ) -> (i32, i32) {
        let b = world.bounds;
        let (_, _, tw, th) = tactical.cells();
        let cx = (i32::from(cell % 64) - tw / 2).max(b.x);
        let cy = (i32::from(cell / 64) - th / 2).max(b.y);
        // The cell's centre.
        let (x, y) = (cx * 256 + 0x80 - b.x * 256, cy * 256 + 0x80 - b.y * 256);
        let x = x.min(b.width * 256 - tactical.width).max(0);
        let y = y.min(b.height * 256 - tactical.height).max(0);
        self.special_frame = 4;
        (x + b.x * 256, y + b.y * 256)
    }

    /// Draws the radar into the sidebar on a `canvas.width`-wide screen: the
    /// frame opening or closing, shut, or the map.
    ///
    /// port: RADAR.CPP RadarClass::Draw_It, Radar_Anim
    pub fn draw(
        &self,
        frames: Option<&Shp>,
        (art, theater): (&RadarArt, &TheaterArt),
        world: &World,
        tactical: &Tactical,
        canvas: &mut Canvas,
    ) {
        let w = canvas.width;
        let x0 = w - crate::sidebar::SIDEBAR_WIDTH;
        let rad_y = crate::sidebar::TAB_HEIGHT - 2;
        let all = (0, 0, w, canvas.height);
        let (ix, iy) = window(w);
        if self.activating || self.deactivating {
            // A raised box, cleared inside, under the frame.
            let (bx, by, bw, bh) = (ix - 1, iy - 1, RAD_I_WIDTH + 1, RAD_I_HEIGHT + 1);
            canvas.fill(bx, by, bx + bw, by + bh, LTGREY);
            canvas.line(bx, by + bh, bx + bw, by + bh, DKGREY);
            canvas.line(bx + bw, by, bx + bw, by + bh, DKGREY);
            canvas.line(bx, by, bx + bw, by, WHITE);
            canvas.line(bx, by, bx, by + bh, WHITE);
            canvas.put(bx, by + bh, LTGREY);
            canvas.put(bx + bw, by, LTGREY);
            // (Cleared to colour 0, which is black; 0 is see-through here.)
            canvas.fill(ix, iy, ix + RAD_I_WIDTH - 1, iy + RAD_I_HEIGHT - 1, BLACK);
            if let Some(frames) = frames {
                canvas.shape(frames, self.frame, (x0, rad_y + 1), all, None);
            }
            return;
        }
        if !self.active {
            if let Some(frames) = frames {
                let frame = if self.exists { MAX_RADAR_FRAMES } else { 0 };
                canvas.shape(frames, frame, (x0, rad_y + 1), all, None);
            }
            return;
        }
        if let Some(frames) = frames {
            canvas.shape(frames, RADAR_ACTIVATED_FRAME, (x0, rad_y + 1), all, None);
        }
        let layout = self.layout(world);
        let fill = if layout.base_x != 0 || layout.base_y != 0 {
            DKGREY
        } else {
            BLACK
        };
        canvas.fill(ix, iy, ix + RAD_I_WIDTH - 1, iy + RAD_I_HEIGHT - 1, fill);
        let origin = self.origin(world, &layout, tactical);
        let terrain = terrain_by_cell(world);
        let b = world.bounds;
        for ry in 0..layout.cell_height {
            for rx in 0..layout.cell_width {
                let (cx, cy) = (origin.0 + rx, origin.1 + ry);
                if !(b.x..b.x + b.width).contains(&cx) || !(b.y..b.y + b.height).contains(&cy) {
                    continue;
                }
                let x = ix + layout.base_x + rx * layout.zoom;
                let y = iy + layout.base_y + ry * layout.zoom;
                let cell = (cy * 64 + cx) as CellNumber;
                plot(
                    canvas,
                    (art, theater),
                    world,
                    &terrain,
                    cell,
                    (x, y),
                    layout.zoom,
                );
            }
        }
        self.draw_cursor(canvas, &layout, origin, tactical, (ix, iy));
    }

    /// The view's four green corners, closing in after a click.
    ///
    /// port: RADAR.CPP RadarClass::Radar_Cursor
    fn draw_cursor(
        &self,
        canvas: &mut Canvas,
        layout: &Layout,
        origin: (i32, i32),
        tactical: &Tactical,
        (ix, iy): (i32, i32),
    ) {
        const BARLEN: i32 = 6;
        let (tx, ty, tw, th) = tactical.cells();
        let zoom = layout.zoom;
        let s = self.special_frame;
        let x1 = (tx - origin.0) * zoom - s;
        let y1 = (ty - origin.1) * zoom - s;
        let x2 = (tx + tw - origin.0) * zoom - 1 + s;
        let y2 = (ty + th - origin.1) * zoom - 1 + s;
        // Drawn in the radar's map, clipped to it.
        let (wx, wy) = (ix + layout.base_x, iy + layout.base_y);
        let (ww, wh) = (layout.width, layout.height);
        let mut line = |ax: i32, ay: i32, bx: i32, by: i32| {
            for y in ay.min(by)..=ay.max(by) {
                for x in ax.min(bx)..=ax.max(bx) {
                    if (0..ww).contains(&x) && (0..wh).contains(&y) {
                        canvas.put(wx + x, wy + y, LTGREEN);
                    }
                }
            }
        };
        line(x1, y1, x1 + BARLEN, y1);
        line(x1, y1, x1, y1 + BARLEN);
        line(x2 - BARLEN, y1, x2, y1);
        line(x2, y1, x2, y1 + BARLEN);
        line(x1, y2 - BARLEN, x1, y2);
        line(x1, y2, x1 + BARLEN, y2);
        line(x2, y2 - BARLEN, x2, y2);
        line(x2 - BARLEN, y2, x2, y2);
    }
}

impl Default for RadarView {
    /// Shut, never opened, zoomed in.
    ///
    /// port: RADAR.CPP RadarClass::Init_Clear (`Zoom_Mode` after clearing
    /// `IsZoomed`)
    fn default() -> Self {
        Self {
            exists: false,
            active: false,
            activating: false,
            deactivating: false,
            frame: 0,
            zoomed: true,
            special_frame: 0,
        }
    }
}

/// port: RADAR.CPP RadarClass::Radar_Activate (its `control` values)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activate {
    /// 0: close (animated, with the sidebar out).
    Off,
    /// 1: open (animated, with the sidebar out).
    On,
    /// 2: off at once.
    Hidden,
    /// 3: on at once.
    Shown,
    /// 4: gone: the frame shows nothing.
    Gone,
}

fn building_id(name: &str) -> i8 {
    td_data::BuildingType::from_name(name).map_or(0, |b| b.id)
}

/// The radar map's window on a `width`-wide screen: its top-left.
fn window(width: i32) -> (i32, i32) {
    (
        width - crate::sidebar::SIDEBAR_WIDTH + RAD_OFF_X,
        crate::sidebar::TAB_HEIGHT - 2 + RAD_OFF_Y,
    )
}

/// Each cell's trees: those whose occupy or overlap list covers it (the
/// original's occupier and overlappers).
pub(crate) fn terrain_by_cell(world: &World) -> Vec<Vec<usize>> {
    let mut cells = vec![Vec::new(); 64 * 64];
    for (id, t) in world.terrains.iter() {
        let class = t.class();
        let origin = i32::from(coord_cell(t.coord));
        for &offset in class.occupy.iter().chain(class.overlap) {
            if let Some(list) = usize::try_from(origin + i32::from(offset))
                .ok()
                .and_then(|c| cells.get_mut(c))
                && !list.contains(&id)
            {
                list.push(id);
            }
        }
    }
    cells
}

/// One cell of the radar at (x, y), `size` pixels a side.
///
/// port: RADAR.CPP RadarClass::Plot_Radar_Pixel
#[allow(clippy::too_many_arguments)]
fn plot(
    canvas: &mut Canvas,
    (art, theater): (&RadarArt, &TheaterArt),
    world: &World,
    terrain: &[Vec<usize>],
    cell: CellNumber,
    (x, y): (i32, i32),
    size: i32,
) {
    let player = world.scenario.player;
    let c = &world.cells[usize::from(cell)];
    if !c.is_visible(player) {
        fat_pixel(canvas, x, y, BLACK, size);
        return;
    }
    // A building's cell is its house's colour.
    let building = world.cell_building(cell).and_then(|o| world.owner_of(o));
    match building {
        Some(house) => fat_pixel(canvas, x, y, house_colors(house).0, size),
        None if size > 1 => {
            // The ground's own tile, scaled down.
            let (ttype, icon) = c.drawn_template(cell);
            if let Some(stamp) = theater.set(ttype).and_then(|s| s.stamp(icon)) {
                scale(canvas, stamp.pixels, 24, (x, y), size, None);
            }
        }
        None => fat_pixel(canvas, x, y, ground_color(c.land), size),
    }
    render_overlay(canvas, art, world, cell, x, y, size);
    render_terrain(
        canvas,
        art,
        world,
        &terrain[usize::from(cell)],
        cell,
        x,
        y,
        size,
    );
    render_objects(canvas, world, cell, x, y, size);
}

/// port: RADAR.CPP RadarClass::Render_Overlay
fn render_overlay(
    canvas: &mut Canvas,
    art: &RadarArt,
    world: &World,
    cell: CellNumber,
    x: i32,
    y: i32,
    size: i32,
) {
    let c = &world.cells[usize::from(cell)];
    let Some(otype) = OverlayType::get(c.overlay) else {
        return;
    };
    if !otype.is_radar_visible {
        return;
    }
    let Some(icons) = art
        .overlays
        .get(usize::try_from(c.overlay).unwrap_or(usize::MAX))
        .and_then(Option::as_ref)
    else {
        return;
    };
    let Some(icon) = icons.icon(usize::from(c.overlay_data)) else {
        return;
    };
    let remap = if otype.is_tiberium {
        &art.green
    } else {
        &art.brighten
    };
    scale(canvas, icon, 3, (x, y), size, Some(remap));
}

/// port: RADAR.CPP RadarClass::Render_Terrain; TERRAIN.CPP
/// TerrainClass::Radar_Icon
#[allow(clippy::too_many_arguments)]
fn render_terrain(
    canvas: &mut Canvas,
    art: &RadarArt,
    world: &World,
    trees: &[usize],
    cell: CellNumber,
    x: i32,
    y: i32,
    size: i32,
) {
    if trees.is_empty() {
        return;
    }
    if size == 1 {
        canvas.put(x, y, TERRAIN_DOT);
        return;
    }
    let mut trees: Vec<usize> = trees.to_vec();
    trees.sort_by_key(|&t| coord_y(world.terrains[t].sort_y()));
    for t in trees {
        let tree = &world.terrains[t];
        let Some(icons) = usize::try_from(tree.ttype)
            .ok()
            .and_then(|i| art.terrains.get(i))
            .and_then(Option::as_ref)
        else {
            continue;
        };
        let base = coord_cell(tree.coord);
        let xdiff = i32::from(cell % 64) - i32::from(base % 64);
        let ydiff = i32::from(cell / 64) - i32::from(base / 64);
        if xdiff < 0 || ydiff < 0 || xdiff >= icons.width as i32 || ydiff >= icons.height as i32 {
            continue;
        }
        if let Some(icon) = icons.icon((ydiff * icons.width as i32 + xdiff) as usize) {
            scale(canvas, icon, 3, (x, y), size, Some(&art.brighten));
        }
    }
}

/// Whose colour an object's dot on the radar is, if it has one: soldiers,
/// vehicles and aircraft do, but not cloaked enemies.
///
/// port: RADAR.CPP RadarClass::Render_Infantry
pub(crate) fn dot_of(world: &World, object: ObjectRef) -> Option<House> {
    let house = world.owner_of(object)?;
    // Not in the original: with fog of war, nothing the player can't see.
    if !world.shows_or_remembers(object) {
        return None;
    }
    match object {
        ObjectRef::Infantry(_) | ObjectRef::Aircraft(_) => Some(house),
        ObjectRef::Unit(u) => {
            let ally = world.is_ally(world.scenario.player, Some(house));
            (world.units[u].cloak != Cloak::Cloaked || ally).then_some(house)
        }
        _ => None,
    }
}

/// Soldiers as a dot where they stand in the cell; vehicles and aircraft
/// fill it. Cloaked enemies don't show.
///
/// port: RADAR.CPP RadarClass::Render_Infantry
fn render_objects(canvas: &mut Canvas, world: &World, cell: CellNumber, x: i32, y: i32, size: i32) {
    for object in world.occupiers(cell) {
        let Some(house) = dot_of(world, object) else {
            continue;
        };
        let color = house_colors(house).1;
        match object {
            ObjectRef::Infantry(i) => {
                let coord: Coordinate = world.infantry[i].coord;
                let (xoff, yoff) = if size >= 3 {
                    let (mut xo, mut yo) = (
                        i32::from(coord_x(coord) as u8) / 86,
                        i32::from(coord_y(coord) as u8) / 86,
                    );
                    if size >= 6 {
                        xo <<= 1;
                        yo <<= 1;
                    }
                    (xo, yo)
                } else {
                    (0, 0)
                };
                canvas.put(x + xoff, y + yoff, color);
            }
            _ => fat_pixel(canvas, x, y, color, size),
        }
    }
}

/// A `size`×`size` block.
///
/// port: Fat_Put_Pixel
fn fat_pixel(canvas: &mut Canvas, x: i32, y: i32, color: u8, size: i32) {
    canvas.fill(x, y, x + size - 1, y + size - 1, color);
}

/// Scales a square of `side`×`side` pixels down (or up) to `size`×`size`,
/// colour 0 see-through, through a remap table if given.
///
/// port: WWLIB Linear_Scale_To_Linear
fn scale(
    canvas: &mut Canvas,
    src: &[u8],
    side: i32,
    (x, y): (i32, i32),
    size: i32,
    remap: Option<&[u8; 256]>,
) {
    let ratio = ((side << 16) / size) + 1;
    for i in 0..size {
        let row = (i * ratio) >> 16;
        for j in 0..size {
            let col = (j * ratio) >> 16;
            let Some(&p) = src.get((row * side + col) as usize) else {
                continue;
            };
            if p != 0 {
                canvas.put(x + j, y + i, remap.map_or(p, |r| r[usize::from(p)]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_formats::Profile;
    use td_sim::map::MapBounds;
    use td_sim::scenario::ScenarioInfo;

    fn world(width: i32, height: i32) -> World {
        let ini = Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let bounds = MapBounds {
            x: 1,
            y: 1,
            width,
            height,
        };
        World::new(
            ScenarioInfo::new("TEST", &ini),
            bounds,
            td_data::Theater::Temperate,
            1,
        )
    }

    /// The player's Communications Center, with this much power for its 40.
    fn with_radar(world: &mut World, power: i32) {
        world.bscan[House::Good as usize] |= 1 << building_id("HQ");
        world.power[House::Good as usize] = power;
        world.drain[House::Good as usize] = 40;
    }

    #[test]
    fn it_opens_with_power_and_closes_without() {
        let mut world = world(32, 32);
        let mut radar = RadarView::default();
        assert_eq!(radar.ai(&world, true), None, "no radar, nothing");
        with_radar(&mut world, 100);
        assert_eq!(radar.ai(&world, true), Some("RADAR_ON"));
        assert_eq!(radar.frame, 1);
        let mut ticks = 1;
        while !radar.active {
            assert_eq!(radar.ai(&world, true), None);
            ticks += 1;
        }
        assert_eq!((ticks, radar.frame), (22, RADAR_ACTIVATED_FRAME));
        // Short of power: it closes, and stays shut but there.
        world.power[House::Good as usize] = 20;
        assert_eq!(radar.ai(&world, true), Some("RADAR_OFF"));
        for _ in 0..30 {
            radar.ai(&world, true);
        }
        assert_eq!(
            (radar.active, radar.frame, radar.exists),
            (false, MAX_RADAR_FRAMES, true)
        );
        // Power back: it reopens from the shut frame.
        world.power[House::Good as usize] = 100;
        assert_eq!(radar.ai(&world, true), Some("RADAR_ON"));
        assert_eq!(radar.frame, MAX_RADAR_FRAMES - 1);
        // The Communications Center gone: nothing at all.
        for _ in 0..30 {
            radar.ai(&world, true);
        }
        assert!(radar.active);
        world.bscan[House::Good as usize] = 0;
        assert_eq!(radar.ai(&world, true), Some("RADAR_OFF"));
        for _ in 0..30 {
            radar.ai(&world, true);
        }
        assert!(!radar.exists);
    }

    #[test]
    fn with_the_sidebar_away_it_switches_at_once_and_quietly() {
        let mut world = world(32, 32);
        with_radar(&mut world, 100);
        let mut radar = RadarView::default();
        assert_eq!(radar.ai(&world, false), None);
        assert!(radar.active);
    }

    #[test]
    fn the_map_fills_the_window_as_it_can() {
        let mut radar = RadarView {
            active: true,
            ..RadarView::default()
        };
        assert!(radar.zoomed, "it starts zoomed in");
        radar.toggle_zoom();
        // 32 cells: 4 pixels each, filling it.
        let l = radar.layout(&world(32, 32));
        assert_eq!((l.zoom, l.base_x, l.cell_width, l.width), (4, 0, 32, 128));
        // 62 by 40: 2 pixels each, centred.
        let l = radar.layout(&world(62, 40));
        assert_eq!((l.zoom, l.base_x, l.base_y, l.cell_height), (2, 2, 24, 40));
        // Zoomed in again: 6 pixels a cell, 21 cells across.
        radar.toggle_zoom();
        let l = radar.layout(&world(62, 40));
        assert_eq!((l.zoom, l.cell_width, l.base_x), (6, 21, 1));
    }

    #[test]
    fn a_click_finds_its_cell_and_centres_the_view_on_it() {
        let world = world(32, 32);
        let mut radar = RadarView {
            active: true,
            zoomed: false,
            ..RadarView::default()
        };
        // A view of 20 by 16 cells at the map's corner.
        let view = Tactical {
            x: 256,
            y: 256,
            width: 20 * 256,
            height: 16 * 256,
        };
        let (wx, wy) = window(640);
        assert_eq!(wx, 496);
        let spot = radar.spot(&world, &view, 640, wx + 4 * 10 + 1, wy + 4 * 12 + 3);
        assert_eq!(spot, Some(RadarSpot::Cell((13 * 64 + 11) as CellNumber)));
        assert_eq!(radar.spot(&world, &view, 640, wx - 1, wy), None);
        // Centred, then kept on the map (31 - 20 + 1 = cells 12 to 31).
        let (x, y) = radar.centre_on(&world, &view, 20 * 64 + 25);
        assert_eq!((x, y), ((1 + 12) * 256, (12 * 256 + 0x80)));
        assert_eq!(radar.special_frame, 4);
    }
}
