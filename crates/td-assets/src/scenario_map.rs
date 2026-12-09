//! A scenario's map: the INI's [MAP] section, the .BIN cell data, the objects on
//! the ground ([TERRAIN], [UNITS], [INFANTRY], [STRUCTURES], [OVERLAY], [SMUDGE])
//! and the art, plus a reference renderer that draws them the way the original
//! does.

use anyhow::{Context, Result, bail};
use td_data::{BUILDINGS, INFANTRY, OVERLAYS, SMUDGES, TEMPLATES, TERRAINS, Theater, UNITS};
use td_formats::{IconSet, Palette, Profile, Shp, TranslucentTable, unit_shadow};
use td_sim::building::Building;
use td_sim::house::Remap;
use td_sim::infantry::Infantry;
use td_sim::layer::{Layer, ObjectRef};
use td_sim::map::{
    Cell, MAP_CELL_H, MAP_CELL_TOTAL, MAP_CELL_W, MapBounds, TemplateArt, overpass, read_binary,
    theater_from_ini,
};
use td_sim::random::CrtRand;
use td_sim::scenario::ScenarioInfo;
use td_sim::sprites::{Art, Sprite, building_sprites, coord_pixel, infantry_sprite, unit_sprites};
use td_sim::terrain::TerrainObject;
use td_sim::unit::Unit;
use td_sim::{building, infantry, overlay, smudge, terrain, unit};

use crate::game_data::GameData;

/// Pixels per cell side.
pub const CELL_PIXELS: usize = 24;

/// One theater's art: every template's icon set (indexed by template number), the
/// overlay, smudge, terrain, building, unit and infantry shapes (indexed by type),
/// the palette and the shadow table built from it.
pub struct TheaterArt {
    sets: Vec<Option<IconSet>>,
    /// Templates listed for this theater whose file isn't in the archives.
    pub missing: Vec<String>,
    overlays: Vec<Option<Shp>>,
    smudges: Vec<Option<Shp>>,
    terrains: Vec<Option<Shp>>,
    /// Overlay, smudge and terrain shapes whose file isn't in the archives.
    pub missing_shapes: Vec<String>,
    buildings: Vec<Option<Shp>>,
    units: Vec<Option<Shp>>,
    infantry: Vec<Option<Shp>>,
    wake: Option<Shp>,
    war_factory_door: Option<Shp>,
    /// Building, unit and infantry shapes whose file isn't in the archives.
    pub missing_objects: Vec<String>,
    pub palette: Palette,
    pub shadow: TranslucentTable,
}

impl TheaterArt {
    /// Loads the art for `theater`. A file that's listed but absent means no art for
    /// that type, as in the original.
    ///
    /// port: CDATA.CPP TemplateTypeClass::Init, ODATA.CPP OverlayTypeClass::Init,
    /// SDATA.CPP SmudgeTypeClass::Init, TDATA.CPP TerrainTypeClass::Init,
    /// BDATA.CPP BuildingTypeClass::One_Time and Init, UDATA.CPP
    /// UnitTypeClass::One_Time, IDATA.CPP InfantryTypeClass::One_Time,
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
        let mut missing_objects = Vec::new();
        let mut objects = |names: Vec<String>| -> Result<Vec<Option<Shp>>> {
            let mut out = Vec::with_capacity(names.len());
            for name in names {
                out.push(match data.try_read(&name)? {
                    Some(bytes) => Some(Shp::from_bytes(bytes).with_context(|| name.clone())?),
                    None => {
                        missing_objects.push(name);
                        None
                    }
                });
            }
            Ok(out)
        };
        let buildings = objects(
            BUILDINGS
                .iter()
                .map(|b| {
                    let ext = if b.is_theater { suffix } else { "SHP" };
                    format!("{}.{ext}", b.name)
                })
                .collect(),
        )?;
        let units = objects(UNITS.iter().map(|u| format!("{}.SHP", u.name)).collect())?;
        let infantry = objects(INFANTRY.iter().map(|i| format!("{}.SHP", i.name)).collect())?;
        let mut extras = objects(vec!["WAKE.SHP".into(), "WEAP2.SHP".into()])?.into_iter();
        let (wake, war_factory_door) = (extras.next().flatten(), extras.next().flatten());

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
            buildings,
            units,
            infantry,
            wake,
            war_factory_door,
            missing_objects,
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

    /// The shape file an object sprite draws from.
    pub fn object(&self, art: Art) -> Option<&Shp> {
        match art {
            Art::Building(id) => Self::shape(&self.buildings, id),
            Art::Unit(id) => Self::shape(&self.units, id),
            Art::Infantry(id) => Self::shape(&self.infantry, id),
            Art::Wake => self.wake.as_ref(),
            Art::WarFactoryDoor => self.war_factory_door.as_ref(),
        }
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
    pub scenario: ScenarioInfo,
    /// Trees and rocks, in the order placed. [`LoadedMap::layer`] has the draw order.
    pub terrains: Vec<TerrainObject>,
    pub units: Vec<Unit>,
    pub infantry: Vec<Infantry>,
    pub buildings: Vec<Building>,
    /// Every object on the ground, in draw order.
    pub layer: Layer,
}

impl LoadedMap {
    /// The trees and rocks in draw order.
    pub fn terrains_in_layer_order(&self) -> impl Iterator<Item = &TerrainObject> {
        self.layer.iter().filter_map(|e| match e.object {
            ObjectRef::Terrain(i) => Some(&self.terrains[i]),
            _ => None,
        })
    }
}

/// Loads a scenario's map and objects, in the original's order: cells, terrain
/// objects, units, infantry, buildings (with their bibs), overlay, smudges, then
/// the final Tiberium pass. No scenario places aircraft, so they aren't ported
/// yet.
///
/// `seed` stands in for the clock the original seeds its C runtime `rand()` with,
/// which picks each Tiberium cell's art (see [`td_sim::random`]).
///
/// port: INI.CPP Read_Scenario_Ini (the map and object steps)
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
    let info = ScenarioInfo::new(scenario, &ini);
    let mut layer = Layer::new();
    let mut terrains = Vec::new();
    terrain::read_ini(&ini, theater, &mut cells, &mut terrains, &mut layer);
    let mut units = Vec::new();
    unit::read_ini(&ini, &bounds, &mut units, &mut layer);
    let mut soldiers = Vec::new();
    infantry::read_ini(&ini, &info, &mut soldiers, &mut layer);
    let mut buildings = Vec::new();
    building::read_ini(&ini, &bounds, &mut cells, &mut buildings, &mut layer);
    overlay::read_ini(&ini, &mut cells, false).with_context(|| scenario.to_string())?;
    smudge::read_ini(&ini, &bounds, &mut cells);
    overpass(&mut cells, &bounds, &mut CrtRand::new(seed));
    Ok((
        LoadedMap {
            cells,
            bounds,
            theater,
            crc,
            scenario: info,
            terrains,
            units,
            infantry: soldiers,
            buildings,
            layer,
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
    /// underneath instead of being drawn. With `remap`, the result (shadow or not)
    /// then goes through the house colour table, as the original applies its
    /// fading table after the ghost lookup.
    ///
    /// port: KEYFBUFF.ASM Buffer_Frame_To_Page (Single_Line_Trans,
    /// Single_Line_Ghost_Trans, Single_Line_Single_Fade_Trans and
    /// Single_Line_Ghost_Fading_Trans, with a fade count of 1)
    fn draw_shape(
        &mut self,
        shape: &Shp,
        frame: u16,
        x: i32,
        y: i32,
        ghost: Option<&TranslucentTable>,
        remap: Option<&Remap>,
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
                let v = match ghost {
                    Some(table) => table.blend(p, *dst),
                    None => p,
                };
                *dst = remap.map_or(v, |r| r.get(v));
            }
        }
    }

    /// Draws an object sprite: its shape centred on its point (SHAPE_CENTER), by
    /// half the shape's full width and height.
    fn draw_sprite(&mut self, art: &TheaterArt, sprite: &Sprite) {
        if let Some(shape) = art.object(sprite.art) {
            let x = sprite.x - i32::from(shape.width()) / 2;
            let y = sprite.y - i32::from(shape.height()) / 2;
            let ghost = sprite.shadow.then_some(&art.shadow);
            self.draw_shape(shape, sprite.frame, x, y, ghost, sprite.remap);
        }
    }
}

/// Draws the map as the original does for a full redraw: each cell in turn (its
/// template, then its smudge, then its overlay centred on it), then the ground
/// layer's objects in sort order.
///
/// port: CELL.CPP CellClass::Draw_It, SDATA.CPP SmudgeTypeClass::Draw_It,
/// TERRAIN.CPP TerrainClass::Draw_It, DrawMisc.cpp Buffer_Draw_Stamp,
/// DISPLAY.CPP DisplayClass::Redraw (the layer loop), OBJECT.CPP
/// ObjectClass::Render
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
            page.draw_shape(shape, u16::from(cell.smudge_data), x0, y0, None, None);
        }
        if let Some(shape) = art.overlay(cell.overlay) {
            // SHAPE_CENTER: centred on the cell's middle, by half the shape's size.
            let half = CELL_PIXELS as i32 / 2;
            let x = x0 + half - i32::from(shape.width()) / 2;
            let y = y0 + half - i32::from(shape.height()) / 2;
            page.draw_shape(
                shape,
                u16::from(cell.overlay_data),
                x,
                y,
                Some(&art.shadow),
                None,
            );
        }
    }
    for entry in map.layer.iter() {
        match entry.object {
            ObjectRef::Terrain(i) => {
                let object = &map.terrains[i];
                if let Some(shape) = art.terrain(object.ttype) {
                    // Terrain draws from its top-left corner, not centred.
                    let (x, y) = coord_pixel(object.coord);
                    page.draw_shape(shape, 0, x, y, Some(&art.shadow), None);
                }
            }
            ObjectRef::Building(i) => {
                let b = &map.buildings[i];
                let frames = art
                    .object(Art::Building(b.btype))
                    .map_or(0, |s| s.frame_count());
                for sprite in building_sprites(b, frames) {
                    page.draw_sprite(art, &sprite);
                }
            }
            ObjectRef::Unit(i) => {
                for sprite in unit_sprites(&map.units[i]) {
                    page.draw_sprite(art, &sprite);
                }
            }
            ObjectRef::Infantry(i) => {
                page.draw_sprite(art, &infantry_sprite(&map.infantry[i]));
            }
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
