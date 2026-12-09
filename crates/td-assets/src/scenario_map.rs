//! A scenario's map: the INI's [MAP] section, the .BIN cell data, the ground objects
//! ([TERRAIN], [OVERLAY], [SMUDGE]) and the theater's art, plus a reference renderer
//! that draws them the way the original does.

use anyhow::{Context, Result, bail};
use td_data::{OVERLAYS, SMUDGES, TEMPLATES, TERRAINS, Theater};
use td_formats::{IconSet, Palette, Profile, Shp, TranslucentTable, unit_shadow};
use td_sim::coord::{coord_x, coord_y, lepton_to_pixel};
use td_sim::map::{
    Cell, MAP_CELL_H, MAP_CELL_TOTAL, MAP_CELL_W, MapBounds, TemplateArt, overpass, read_binary,
    theater_from_ini,
};
use td_sim::random::CrtRand;
use td_sim::terrain::TerrainObject;
use td_sim::{overlay, smudge, terrain};

use crate::game_data::GameData;

/// Pixels per cell side.
pub const CELL_PIXELS: usize = 24;

/// One theater's art: every template's icon set (indexed by template number), the
/// overlay, smudge and terrain shapes (indexed by type), the palette and the shadow
/// table built from it.
pub struct TheaterArt {
    sets: Vec<Option<IconSet>>,
    /// Templates listed for this theater whose file isn't in the archives.
    pub missing: Vec<String>,
    overlays: Vec<Option<Shp>>,
    smudges: Vec<Option<Shp>>,
    terrains: Vec<Option<Shp>>,
    /// Overlay, smudge and terrain shapes whose file isn't in the archives.
    pub missing_shapes: Vec<String>,
    pub palette: Palette,
    pub shadow: TranslucentTable,
}

impl TheaterArt {
    /// Loads the art for `theater`. A file that's listed but absent means no art for
    /// that type, as in the original.
    ///
    /// port: CDATA.CPP TemplateTypeClass::Init, ODATA.CPP OverlayTypeClass::Init,
    /// SDATA.CPP SmudgeTypeClass::Init, TDATA.CPP TerrainTypeClass::Init,
    /// DISPLAY.CPP DisplayClass::Init_Theater (palette and UnitShadow)
    pub fn load(data: &mut GameData, theater: Theater) -> Result<Self> {
        let mut sets = Vec::with_capacity(TEMPLATES.len());
        let mut missing = Vec::new();
        for t in &TEMPLATES {
            let mut set = None;
            if let Some(name) = t.file_name(theater) {
                // A listed template with no file simply has no art, as in the original.
                match data.try_read(&name)? {
                    Some(bytes) => {
                        set = Some(IconSet::from_bytes(bytes).with_context(|| name.clone())?)
                    }
                    None => missing.push(name),
                }
            }
            sets.push(set);
        }
        let suffix = theater.suffix();
        let mut missing_shapes = Vec::new();
        let mut shapes = |names: Vec<Option<String>>| -> Result<Vec<Option<Shp>>> {
            let mut out = Vec::with_capacity(names.len());
            for name in names {
                let mut shape = None;
                if let Some(name) = name {
                    match data.try_read(&name)? {
                        Some(bytes) => {
                            shape = Some(Shp::from_bytes(bytes).with_context(|| name.clone())?)
                        }
                        None => missing_shapes.push(name),
                    }
                }
                out.push(shape);
            }
            Ok(out)
        };
        let overlays = shapes(
            OVERLAYS
                .iter()
                .map(|o| {
                    let ext = if o.is_theater { suffix } else { "SHP" };
                    Some(format!("{}.{ext}", o.name))
                })
                .collect(),
        )?;
        let smudges = shapes(
            SMUDGES
                .iter()
                .map(|s| Some(format!("{}.{suffix}", s.name)))
                .collect(),
        )?;
        let terrains = shapes(
            TERRAINS
                .iter()
                .map(|t| {
                    t.theaters
                        .contains(theater)
                        .then(|| format!("{}.{suffix}", t.name))
                })
                .collect(),
        )?;
        let pal_name = format!("{}.PAL", theater.root());
        let palette = Palette::from_bytes(&data.read(&pal_name)?).context(pal_name)?;
        let shadow = unit_shadow(&palette);
        Ok(Self {
            sets,
            missing,
            overlays,
            smudges,
            terrains,
            missing_shapes,
            palette,
            shadow,
        })
    }

    /// How many templates have art loaded.
    pub fn loaded(&self) -> usize {
        self.sets.iter().flatten().count()
    }

    pub fn set(&self, ttype: u8) -> Option<&IconSet> {
        self.sets.get(usize::from(ttype))?.as_ref()
    }

    fn shape(shapes: &[Option<Shp>], id: i8) -> Option<&Shp> {
        shapes.get(usize::try_from(id).ok()?)?.as_ref()
    }

    pub fn overlay(&self, id: i8) -> Option<&Shp> {
        Self::shape(&self.overlays, id)
    }

    pub fn smudge(&self, id: i8) -> Option<&Shp> {
        Self::shape(&self.smudges, id)
    }

    pub fn terrain(&self, id: i8) -> Option<&Shp> {
        Self::shape(&self.terrains, id)
    }
}

impl TemplateArt for TheaterArt {
    fn icon_map_entry(&self, ttype: u8, icon: u8) -> Option<u8> {
        self.set(ttype)?.map_entry(icon)
    }
}

pub struct LoadedMap {
    pub cells: Box<[Cell; MAP_CELL_TOTAL]>,
    pub bounds: MapBounds,
    pub theater: Theater,
    pub crc: u32,
    /// Trees and rocks, in the ground layer's draw order.
    pub terrains: Vec<TerrainObject>,
}

/// Loads a scenario's map and ground objects, in the original's order: cells,
/// terrain objects, overlay, smudges, then the final Tiberium pass.
///
/// `seed` stands in for the clock the original seeds its C runtime `rand()` with,
/// which picks each Tiberium cell's art (see [`td_sim::random`]).
///
/// port: INI.CPP Read_Scenario_Ini (the map and ground-object steps)
pub fn load_map(data: &mut GameData, scenario: &str, seed: u32) -> Result<(LoadedMap, TheaterArt)> {
    let ini = Profile::new(&data.read(&format!("{scenario}.INI"))?);
    let bounds = MapBounds::from_ini(&ini);
    let theater = theater_from_ini(&ini);
    let art = TheaterArt::load(data, theater)?;
    let bin = data.read(&format!("{scenario}.BIN"))?;
    let mut cells = Box::new([Cell::default(); MAP_CELL_TOTAL]);
    let mut crc = 0;
    if !read_binary(&bin, &mut cells, &mut crc, &art)? {
        bail!("{scenario}.BIN is short ({} bytes)", bin.len());
    }
    let mut terrains = Vec::new();
    terrain::read_ini(&ini, theater, &mut cells, &mut terrains);
    overlay::read_ini(&ini, &mut cells, false).with_context(|| scenario.to_string())?;
    smudge::read_ini(&ini, &bounds, &mut cells);
    overpass(&mut cells, &bounds, &mut CrtRand::new(seed));
    Ok((
        LoadedMap {
            cells,
            bounds,
            theater,
            crc,
            terrains,
        },
        art,
    ))
}

/// A 64×64-cell page of palette indices.
pub struct Page {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Page {
    fn new() -> Self {
        let width = usize::from(MAP_CELL_W) * CELL_PIXELS;
        let height = usize::from(MAP_CELL_H) * CELL_PIXELS;
        Self {
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    /// Draws one frame of a shape with its top-left corner at (x, y), clipped to the
    /// page. Colour 0 is transparent. With `ghost`, shadow colours darken what's
    /// underneath instead of being drawn.
    ///
    /// port: KEYFBUFF.ASM Buffer_Frame_To_Page (Single_Line_Trans and
    /// Single_Line_Ghost_Trans)
    fn draw_shape(
        &mut self,
        shape: &Shp,
        frame: u16,
        x: i32,
        y: i32,
        ghost: Option<&TranslucentTable>,
    ) {
        if frame >= shape.frame_count() {
            return;
        }
        let Ok(pixels) = shape.frame(frame) else {
            return;
        };
        let w = usize::from(shape.width());
        for (row, line) in pixels.chunks(w.max(1)).enumerate() {
            let py = y + row as i32;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            for (col, &p) in line.iter().enumerate() {
                let px = x + col as i32;
                if p == 0 || px < 0 || px >= self.width as i32 {
                    continue;
                }
                let dst = &mut self.pixels[py as usize * self.width + px as usize];
                *dst = match ghost {
                    Some(table) => table.blend(p, *dst),
                    None => p,
                };
            }
        }
    }
}

/// Draws the map as the original does for a full redraw: each cell in turn (its
/// template, then its smudge, then its overlay centred on it), then the ground
/// layer's trees and rocks in sort order.
///
/// port: CELL.CPP CellClass::Draw_It, SDATA.CPP SmudgeTypeClass::Draw_It,
/// TERRAIN.CPP TerrainClass::Draw_It, DrawMisc.cpp Buffer_Draw_Stamp
pub fn render_map(map: &LoadedMap, art: &TheaterArt) -> Page {
    let mut page = Page::new();
    for (i, cell) in map.cells.iter().enumerate() {
        let (x0, y0) = ((i % 64) * CELL_PIXELS, (i / 64) * CELL_PIXELS);
        let (ttype, icon) = cell.drawn_template(i as u16);
        if let Some(stamp) = art.set(ttype).and_then(|s| s.stamp(icon)) {
            for (row, line) in stamp.pixels.chunks(CELL_PIXELS).enumerate() {
                let dst = (y0 + row) * page.width + x0;
                for (x, &p) in line.iter().enumerate() {
                    if !(stamp.transparent && p == 0) {
                        page.pixels[dst + x] = p;
                    }
                }
            }
        }
        let (x0, y0) = (x0 as i32, y0 as i32);
        if let Some(shape) = art.smudge(cell.smudge) {
            page.draw_shape(shape, u16::from(cell.smudge_data), x0, y0, None);
        }
        if let Some(shape) = art.overlay(cell.overlay) {
            // SHAPE_CENTER: centred on the cell's middle, by half the shape's size.
            let half = CELL_PIXELS as i32 / 2;
            let x = x0 + half - i32::from(shape.width()) / 2;
            let y = y0 + half - i32::from(shape.height()) / 2;
            page.draw_shape(shape, u16::from(cell.overlay_data), x, y, Some(&art.shadow));
        }
    }
    for object in &map.terrains {
        if let Some(shape) = art.terrain(object.ttype) {
            let x = lepton_to_pixel(i32::from(coord_x(object.coord)));
            let y = lepton_to_pixel(i32::from(coord_y(object.coord)));
            page.draw_shape(shape, 0, x, y, Some(&art.shadow));
        }
    }
    page
}

/// The playable rectangle of a rendered page as 8-bit RGBA (fully opaque), with its
/// width and height in pixels. This is what the game's tactical view can show.
pub fn playable_rgba(page: &Page, bounds: &MapBounds, palette: &Palette) -> (u32, u32, Vec<u8>) {
    let x0 = bounds.x.max(0) as usize * CELL_PIXELS;
    let y0 = bounds.y.max(0) as usize * CELL_PIXELS;
    let w = (bounds.width.max(0) as usize * CELL_PIXELS).min(page.width.saturating_sub(x0));
    let h = (bounds.height.max(0) as usize * CELL_PIXELS).min(page.height.saturating_sub(y0));
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in y0..y0 + h {
        for &p in &page.pixels[y * page.width + x0..y * page.width + x0 + w] {
            let [r, g, b] = palette.rgb8(p);
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    (w as u32, h as u32, rgba)
}
