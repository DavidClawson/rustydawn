//! A scenario's map: the INI's [MAP] section, the .BIN cell data, the objects on
//! the ground ([TERRAIN], [UNITS], [INFANTRY], [STRUCTURES], [OVERLAY], [SMUDGE])
//! and the art, plus a reference renderer that draws them the way the original
//! does.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use td_data::{
    AIRCRAFT, ANIMS, BUILDINGS, BULLETS, INFANTRY, OVERLAYS, SMUDGES, TEMPLATES, TERRAINS, Theater,
    UNITS,
};
use td_formats::{IconSet, Palette, Profile, Shp, TranslucentTable, shroud_shadow, unit_shadow};
use td_sim::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use td_sim::house::House;
use td_sim::house::Remap;
use td_sim::layer::ObjectRef;
use td_sim::map::{MAP_CELL_H, MAP_CELL_W, MapBounds, TemplateArt, theater_from_ini};
use td_sim::sprites::{
    Art, Ghost, Sprite, aircraft_sprites, anim_sprite, building_sprites, bullet_sprites,
    coord_pixel, infantry_sprite, unit_sprites,
};
use td_sim::world::World;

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
    /// `SELECT.SHP`: the repair wrench.
    select: Option<Shp>,
    /// `NAMEMAKE.SHP`: a building going up. Not every building has one.
    buildups: Vec<Option<Shp>>,
    anims: Vec<Option<Shp>>,
    aircraft: Vec<Option<Shp>>,
    rotors: [Option<Shp>; 2],
    bullets: Vec<Option<Shp>>,
    /// Building, unit and infantry shapes whose file isn't in the archives.
    pub missing_objects: Vec<String>,
    pub palette: Palette,
    pub shadow: TranslucentTable,
    /// What an aircraft's or a high projectile's shadow darkens the ground
    /// with (the original's SpecialGhost).
    pub shade: TranslucentTable,
    /// The shroud's soft edges (`SHADOW.SHP`), drawn through `shroud_table`.
    pub shroud: Option<Shp>,
    pub shroud_table: TranslucentTable,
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
        let mut extras = objects(vec![
            "WAKE.SHP".into(),
            "WEAP2.SHP".into(),
            "SELECT.SHP".into(),
        ])?
        .into_iter();
        let (wake, war_factory_door, select) = (
            extras.next().flatten(),
            extras.next().flatten(),
            extras.next().flatten(),
        );
        let anims = objects(ANIMS.iter().map(|a| format!("{}.SHP", a.name)).collect())?;
        let aircraft = objects(AIRCRAFT.iter().map(|a| format!("{}.SHP", a.name)).collect())?;
        let mut rotors = objects(vec!["RROTOR.SHP".into(), "LROTOR.SHP".into()])?.into_iter();
        let rotors = [rotors.next().flatten(), rotors.next().flatten()];
        // Invisible projectiles have no art to load.
        let mut bullets = Vec::with_capacity(BULLETS.len());
        for b in &BULLETS {
            bullets.push(if b.is_invisible {
                None
            } else {
                objects(vec![format!("{}.SHP", b.ini_name.to_ascii_uppercase())])?
                    .pop()
                    .flatten()
            });
        }
        let mut buildups = Vec::with_capacity(BUILDINGS.len());
        for b in &BUILDINGS {
            let name = format!("{}MAKE.SHP", b.name);
            buildups.push(match data.try_read(&name)? {
                Some(bytes) => Some(Shp::from_bytes(bytes).with_context(|| name.clone())?),
                None => None,
            });
        }

        let pal_name = format!("{}.PAL", theater.root());
        let palette = Palette::from_bytes(&data.read(&pal_name)?).context(pal_name)?;
        let shadow = unit_shadow(&palette);
        let shroud = match data.try_read("SHADOW.SHP")? {
            Some(bytes) => Some(Shp::from_bytes(bytes).context("SHADOW.SHP")?),
            None => {
                missing_objects.push("SHADOW.SHP".into());
                None
            }
        };
        let shroud_table = shroud_shadow(&palette);
        let shade = TranslucentTable::uniform(&palette, td_formats::fading::color::BLACK, 100);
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
            select,
            buildups,
            anims,
            missing_objects,
            palette,
            shadow,
            shade,
            shroud,
            shroud_table,
            aircraft,
            rotors,
            bullets,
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
            Art::Aircraft(id) => Self::shape(&self.aircraft, id),
            Art::RightRotor => self.rotors[0].as_ref(),
            Art::LeftRotor => self.rotors[1].as_ref(),
            Art::Bullet(id) => self.bullets.get(usize::from(id)).and_then(Option::as_ref),
            Art::Building(id) => Self::shape(&self.buildings, id),
            Art::Unit(id) => Self::shape(&self.units, id),
            Art::Infantry(id) => Self::shape(&self.infantry, id),
            Art::Wake => self.wake.as_ref(),
            Art::WarFactoryDoor => self.war_factory_door.as_ref(),
            Art::Select => self.select.as_ref(),
            Art::BuildUp(id) => Self::shape(&self.buildups, id),
            Art::Anim(id) => Self::shape(&self.anims, id),
        }
    }
}

impl TemplateArt for TheaterArt {
    fn icon_map_entry(&self, ttype: u8, icon: u8) -> Option<u8> {
        self.set(ttype)?.map_entry(icon)
    }

    fn anim_frames(&self, anim: i8) -> Option<u16> {
        Self::shape(&self.anims, anim).map(Shp::frame_count)
    }

    fn terrain_frames(&self, ttype: i8) -> Option<u16> {
        self.terrain(ttype).map(Shp::frame_count)
    }

    fn buildup_frames(&self, btype: i8) -> Option<u16> {
        Self::shape(&self.buildups, btype).map(Shp::frame_count)
    }
}

/// Loads a scenario into a [`World`], with the theater's art (see [`World::load`]).
///
/// `seed` is the C runtime `rand()`'s starting state. The real single-player
/// game starts it at 1 (see [`td_sim::random`]); other seeds give other Tiberium
/// art and, later, other games.
pub fn load_map(data: &mut GameData, scenario: &str, seed: u32) -> Result<(World, TheaterArt)> {
    if scenario.to_ascii_uppercase().ends_with(".INI") {
        return load_map_file(data, Path::new(scenario), seed);
    }
    let ini = Profile::new(&data.read(&format!("{scenario}.INI"))?);
    let art = TheaterArt::load(data, theater_from_ini(&ini))?;
    let bin = data.read(&format!("{scenario}.BIN"))?;
    let world = World::load(scenario, &ini, Some(&bin), &art, seed, false)
        .with_context(|| scenario.to_string())?;
    Ok((world, art))
}

/// A scenario's briefing: its objective, as the original's briefing box
/// shows it (see [`td_sim::campaign::briefing_text`]): from its own
/// `[Briefing]`, or else `MISSION.INI`. `scenario` is a campaign name or a
/// path to an `.INI` file, as [`load_map`] takes.
pub fn briefing(data: &mut GameData, scenario: &str) -> Result<String> {
    let (ini, name) = scenario_ini(data, scenario)?;
    let missions = data.try_read("MISSION.INI")?.map(|m| Profile::new(&m));
    Ok(td_sim::campaign::briefing_text(
        &Profile::new(&ini),
        missions.as_ref(),
        &name,
    ))
}

/// A scenario's movies (see [`td_sim::campaign::Movies`]). `scenario` is
/// as [`load_map`] takes.
pub fn movies(data: &mut GameData, scenario: &str) -> Result<td_sim::campaign::Movies> {
    let (ini, _) = scenario_ini(data, scenario)?;
    Ok(td_sim::campaign::Movies::from_ini(&Profile::new(&ini)))
}

/// A scenario's INI and its name: from the game data, or a file.
fn scenario_ini(data: &mut GameData, scenario: &str) -> Result<(Vec<u8>, String)> {
    Ok(if scenario.to_ascii_uppercase().ends_with(".INI") {
        let path = Path::new(scenario);
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_uppercase())
            .unwrap_or_default();
        (
            fs::read(path).with_context(|| path.display().to_string())?,
            name,
        )
    } else {
        (data.read(&format!("{scenario}.INI"))?, scenario.to_string())
    })
}

/// Loads a scenario from an `.INI` file on disk, with the `.BIN` map file beside
/// it if there is one (without it the ground is all clear). The art still comes
/// from the game data. Its name is the file name, e.g. `TANKMOVE`.
pub fn load_map_file(data: &mut GameData, path: &Path, seed: u32) -> Result<(World, TheaterArt)> {
    let ini = Profile::new(&fs::read(path).with_context(|| path.display().to_string())?);
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default();
    let art = TheaterArt::load(data, theater_from_ini(&ini))?;
    let bin = ["BIN", "bin"]
        .iter()
        .map(|ext| path.with_extension(ext))
        .find(|p| p.is_file())
        .map(fs::read)
        .transpose()?;
    let world = World::load(&name, &ini, bin.as_deref(), &art, seed, true)
        .with_context(|| path.display().to_string())?;
    Ok((world, art))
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

    /// Fills a rectangle, corners included, clipped to the page.
    fn fill_rect(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u8) {
        for y in y1.max(0)..=y2.min(self.height as i32 - 1) {
            for x in x1.max(0)..=x2.min(self.width as i32 - 1) {
                self.pixels[y as usize * self.width + x as usize] = color;
            }
        }
    }

    /// Draws a horizontal or vertical line, both ends included.
    fn line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u8) {
        self.fill_rect(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2), color);
    }

    /// Draws an object sprite: its shape centred on its point (SHAPE_CENTER), by
    /// half the shape's full width and height.
    fn draw_sprite(&mut self, art: &TheaterArt, sprite: &Sprite) {
        if let Some(shape) = art.object(sprite.art) {
            let x = sprite.x - i32::from(shape.width()) / 2;
            let y = sprite.y - i32::from(shape.height()) / 2;
            let ghost = match sprite.ghost {
                Ghost::None => None,
                Ghost::Shadow => Some(&art.shadow),
                Ghost::Shade => Some(&art.shade),
            };
            self.draw_shape(shape, sprite.frame, x, y, ghost, sprite.remap);
        }
    }
}

/// Draws the whole map, as if all of it had been seen.
pub fn render_map(map: &World, art: &TheaterArt) -> Page {
    render_view(map, art, None)
}

/// Draws the map as the original does for a full redraw: each cell in turn (its
/// template, then its smudge, then its overlay centred on it), then the ground
/// layer's objects in sort order. Seen through a house's eyes, the cells it
/// can't see are left out and then blacked out, over any objects, and the
/// edges of what it has seen are softened.
///
/// port: DISPLAY.CPP DisplayClass::Draw_It (the full redraw), Redraw_Icons,
/// Redraw_Shadow and Redraw_Shadow_Rects; CELL.CPP CellClass::Draw_It,
/// SDATA.CPP SmudgeTypeClass::Draw_It, TERRAIN.CPP TerrainClass::Draw_It,
/// DrawMisc.cpp Buffer_Draw_Stamp, OBJECT.CPP ObjectClass::Render
pub fn render_view(map: &World, art: &TheaterArt, viewer: Option<House>) -> Page {
    let mut page = Page::new();
    let seen = |cell: usize| viewer.is_none_or(|h| map.cells[cell].is_visible(h));
    for (i, cell) in map.cells.iter().enumerate() {
        if !seen(i) {
            continue;
        }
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
    // The ground layer, then the air (animations above the ground), then the
    // top (projectiles and aircraft in flight).
    let ground = map.layer.iter().map(|entry| entry.object);
    for object in ground
        .chain(map.air_layer.iter().copied())
        .chain(map.top_layer.iter().copied())
    {
        draw_object(&mut page, map, art, object);
        if map.selection.contains(&object) {
            draw_selected(&mut page, map, art, object);
        }
    }
    if let Some(house) = viewer {
        draw_shroud(&mut page, map, art, house);
    }
    page
}

/// Over the objects: each cell the house can see but hasn't fully mapped
/// gets a soft edge, and each cell it can't see is filled black.
///
/// port: DISPLAY.CPP DisplayClass::Redraw_Shadow, Redraw_Shadow_Rects
fn draw_shroud(page: &mut Page, map: &World, art: &TheaterArt, house: House) {
    for (i, cell) in map.cells.iter().enumerate() {
        if cell.is_mapped(house) || !cell.is_visible(house) {
            continue;
        }
        if let (Some(shape), Some(frame)) = (&art.shroud, cell_shadow(map, i, house)) {
            let (x, y) = ((i % 64 * CELL_PIXELS) as i32, (i / 64 * CELL_PIXELS) as i32);
            page.draw_shape(shape, frame, x, y, Some(&art.shroud_table), None);
        }
    }
    for (i, cell) in map.cells.iter().enumerate() {
        if !cell.is_mapped(house) && !cell.is_visible(house) {
            let (x, y) = ((i % 64 * CELL_PIXELS) as i32, (i / 64 * CELL_PIXELS) as i32);
            let last = CELL_PIXELS as i32 - 1;
            page.fill_rect(x, y, x + last, y + last, BLACK);
        }
    }
}

/// The soft edge for a cell the house hasn't mapped: one for each pattern
/// of mapped cells beside it (west, south, east, north), or failing those,
/// for the mapped cells at its corners. None for no edge (and for the
/// map's border cells).
///
/// port: DISPLAY.CPP DisplayClass::Cell_Shadow
fn cell_shadow(map: &World, cell: usize, house: House) -> Option<u16> {
    const CARD: [i8; 16] = [-2, 0, 1, 2, 3, -1, 4, -1, 5, 6, -1, -1, 7, -1, -1, -1];
    const DIAG: [i8; 16] = [-2, 8, 9, -1, 10, -1, -1, -1, 11, -1, -1, -1, -1, -1, -1, -1];
    let w = usize::from(MAP_CELL_W);
    let (x, y) = (cell % w, cell / w);
    if x == 0 || x >= w - 1 || y == 0 || y >= usize::from(MAP_CELL_H) - 1 {
        return None;
    }
    if map.cells[cell].is_mapped(house) {
        return None;
    }
    let mapped = |c: usize| map.cells[c].is_mapped(house);
    let bits = |cells: [usize; 4]| {
        cells
            .iter()
            .zip([0x08, 0x04, 0x02, 0x01])
            .filter(|&(&c, _)| mapped(c))
            .fold(0, |index, (_, bit)| index | bit)
    };
    let mut value = CARD[bits([cell - 1, cell + w, cell + 1, cell - w])];
    if value == -2 {
        value = DIAG[bits([cell - w - 1, cell + w - 1, cell + w + 1, cell - w + 1])];
    }
    u16::try_from(value).ok()
}

/// Draws one object of the ground layer.
fn draw_object(page: &mut Page, map: &World, art: &TheaterArt, object: ObjectRef) {
    {
        match object {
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
                let buildup = map.buildup_anims[b.btype as usize];
                for sprite in building_sprites(b, frames, map.silo_level(b.house), buildup) {
                    page.draw_sprite(art, &sprite);
                }
            }
            // A hidden vehicle isn't drawn, except for its owner, who sees
            // it shadowy (drawn plain here).
            // port: UNIT.CPP UnitClass::Draw_It (not WINDOW_VIRTUAL)
            ObjectRef::Unit(i)
                if map.units[i].visual_character() == td_sim::cloak::Visual::Hidden
                    && map.units[i].house != map.scenario.player => {}
            ObjectRef::Unit(i) => {
                for sprite in unit_sprites(&map.units[i]) {
                    page.draw_sprite(art, &sprite);
                }
            }
            ObjectRef::Infantry(i) => {
                page.draw_sprite(art, &infantry_sprite(&map.infantry[i], map.frame));
            }
            ObjectRef::Aircraft(i) => {
                for sprite in aircraft_sprites(&map.aircraft[i], map.frame) {
                    page.draw_sprite(art, &sprite);
                }
            }
            ObjectRef::Anim(i) => page.draw_sprite(art, &anim_sprite(&map.anims[i])),
            ObjectRef::Bullet(i) => {
                for sprite in bullet_sprites(&map.bullets[i], map.frame) {
                    page.draw_sprite(art, &sprite);
                }
            }
        }
    }
}

/// Palette colours (WWSTD.H's colour names are palette indices).
const BLACK: u8 = 12;
const LTGREEN: u8 = 4;
const YELLOW: u8 = 5;
const RED: u8 = 8;
const WHITE: u8 = 15;

/// A selected object's health bar and the white brackets at the corners of
/// its box.
///
/// Not drawn yet: the bar's darkened backing (`Map.FadingShade`), a
/// harvester's or transport's pips, and the options to show health bars on
/// every damaged object, or every object.
///
/// port: TECHNO.CPP TechnoClass::Draw_It (the selection box and health
/// bar), each type's Dimensions
fn draw_selected(page: &mut Page, map: &World, art: &TheaterArt, object: ObjectRef) {
    let (x, mut y) = coord_pixel(map.center_coord_of(object));
    let (width, height, max, strength) = match object {
        ObjectRef::Unit(i) => {
            let u = &map.units[i];
            let class = u.class();
            let (w, h) = if class.name == "BOAT" {
                (46, 18)
            } else {
                // The largest of the shape's width and height (the rocket
                // launchers are set to 26), at least 8, less a quarter.
                let largest = if matches!(class.name, "MLRS" | "MSAM") {
                    26
                } else {
                    art.object(Art::Unit(u.utype))
                        .map_or(0, |s| i32::from(s.width().max(s.height())))
                };
                let size = largest.max(8);
                (size - size / 4, size - size / 4)
            };
            (w, h, class.strength, u.strength)
        }
        ObjectRef::Infantry(i) => {
            let f = &map.infantry[i];
            y -= 6;
            (10, 10, f.class().strength, f.strength)
        }
        ObjectRef::Building(i) => {
            let b = &map.buildings[i];
            let class = b.class();
            const CELLS: [(i32, i32); 9] = [
                (1, 1),
                (2, 1),
                (1, 2),
                (2, 2),
                (2, 3),
                (3, 2),
                (3, 3),
                (4, 2),
                (5, 5),
            ];
            let (cw, ch) = CELLS[usize::from(class.size)];
            let (w, h) = (cw * CELL_PIXELS as i32, ch * CELL_PIXELS as i32);
            if class.name == "PYLE" {
                y -= 5;
            }
            (w - w / 5, h - h / 5, class.max_strength, b.strength)
        }
        ObjectRef::Aircraft(i) => {
            let a = &map.aircraft[i];
            y -= a.altitude;
            (21, 20, a.class().strength, a.strength)
        }
        _ => return,
    };
    let show_health_bar = strength > 0;
    if show_health_bar {
        let (xx, yy) = (x - width / 2, y - height / 2);
        page.line(xx, yy, xx + width - 1, yy, BLACK);
        page.line(xx, yy + 3, xx + width - 1, yy + 3, BLACK);
        page.line(xx, yy, xx, yy + 3, BLACK);
        page.line(xx + width - 1, yy, xx + width - 1, yy + 3, BLACK);
        let ratio = cardinal_to_fixed(u32::from(max), i32::from(strength) as u32);
        let pwidth = (fixed_to_cardinal((width - 2) as u32, ratio) as i32).clamp(1, width - 2);
        let color = if ratio < 0x3F {
            RED
        } else if ratio < 0x7F {
            YELLOW
        } else {
            LTGREEN
        };
        page.fill_rect(xx + 1, yy + 1, xx + pwidth, yy + 2, color);
    }
    let (lx, ly, dx, dy) = (width / 2, height / 2, width / 5, height / 5);
    let fudge = if show_health_bar { 4 } else { 0 };
    let top = fudge + y - ly;
    page.line(x - lx, top, x - lx + dx, top, WHITE);
    page.line(x - lx, top, x - lx, top + dy, WHITE);
    page.line(x + lx, top, x + lx - dx, top, WHITE);
    page.line(x + lx, top, x + lx, top + dy, WHITE);
    page.line(x + lx, y + ly, x + lx - dx, y + ly, WHITE);
    page.line(x + lx, y + ly, x + lx, y + ly - dy, WHITE);
    page.line(x - lx, y + ly, x - lx + dx, y + ly, WHITE);
    page.line(x - lx, y + ly, x - lx, y + ly - dy, WHITE);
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
