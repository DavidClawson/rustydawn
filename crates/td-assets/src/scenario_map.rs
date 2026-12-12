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
use td_sim::drone::DroneKind;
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
    pub theater: Theater,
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
    /// `PIPS.SHP`: a selected transport's passengers, a harvester's load,
    /// an aircraft's ammunition.
    pips: Option<Shp>,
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
        // (Those the original never had are made below, with the palette.)
        let ea_units = UNITS.iter().filter(|u| !u.is_new());
        let mut units = objects(ea_units.map(|u| format!("{}.SHP", u.name)).collect())?;
        let ea_infantry = INFANTRY.iter().filter(|i| !i.is_new());
        let mut infantry = objects(ea_infantry.map(|i| format!("{}.SHP", i.name)).collect())?;
        let mut extras = objects(vec![
            "WAKE.SHP".into(),
            "WEAP2.SHP".into(),
            "SELECT.SHP".into(),
            "PIPS.SHP".into(),
        ])?
        .into_iter();
        let (wake, war_factory_door, select, pips) = (
            extras.next().flatten(),
            extras.next().flatten(),
            extras.next().flatten(),
            extras.next().flatten(),
        );
        let anims = objects(ANIMS.iter().map(|a| format!("{}.SHP", a.name)).collect())?;
        let ea_aircraft = AIRCRAFT.iter().filter(|a| !a.is_new());
        let mut aircraft = objects(ea_aircraft.map(|a| format!("{}.SHP", a.name)).collect())?;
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
        for unit in UNITS.iter().filter(|u| u.is_new()) {
            units.push(crate::expansion::shape(unit.name, &palette));
        }
        for soldier in INFANTRY.iter().filter(|i| i.is_new()) {
            infantry.push(crate::expansion::shape(soldier.name, &palette));
        }
        for craft in AIRCRAFT.iter().filter(|a| a.is_new()) {
            aircraft.push(crate::expansion::shape(craft.name, &palette));
        }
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
            theater,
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
            pips,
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

    /// The shape a [`ShapeRef`] is drawn from.
    pub fn shape_of(&self, shape: ShapeRef) -> Option<&Shp> {
        match shape {
            ShapeRef::Object(art) => self.object(art),
            ShapeRef::Terrain(id) => self.terrain(id),
        }
    }

    /// The table a sprite's shadow is drawn through, if it has one.
    pub fn ghost_table(&self, ghost: Ghost) -> Option<&TranslucentTable> {
        match ghost {
            Ghost::None => None,
            Ghost::Shadow => Some(&self.shadow),
            Ghost::Shade => Some(&self.shade),
        }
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
            Art::Pips => self.pips.as_ref(),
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

/// A page of palette indices: the whole 64×64-cell map, or a part of it.
pub struct Page {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// The map pixel at the page's top-left corner.
    pub origin: (i32, i32),
}

impl Page {
    /// The whole map.
    fn new() -> Self {
        Self::region(
            0,
            0,
            usize::from(MAP_CELL_W) * CELL_PIXELS,
            usize::from(MAP_CELL_H) * CELL_PIXELS,
        )
    }

    /// `width × height` map pixels from (`x`, `y`).
    fn region(x: i32, y: i32, width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
            origin: (x, y),
        }
    }

    /// Where map pixel (`x`, `y`) is in `pixels`, if it's on the page.
    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x - self.origin.0, y - self.origin.1);
        ((0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y))
            .then(|| y as usize * self.width + x as usize)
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
            for (col, &p) in line.iter().enumerate() {
                if p == 0 {
                    continue;
                }
                let Some(i) = self.index(x + col as i32, y + row as i32) else {
                    continue;
                };
                let dst = &mut self.pixels[i];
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
        for y in y1..=y2 {
            for x in x1..=x2 {
                if let Some(i) = self.index(x, y) {
                    self.pixels[i] = color;
                }
            }
        }
    }

    /// Draws one thing of [`scene`].
    fn draw(&mut self, art: &TheaterArt, draw: &Draw) {
        match *draw {
            Draw::Shape {
                shape,
                frame,
                x,
                y,
                ghost,
                remap,
            } => {
                if let Some(s) = art.shape_of(shape) {
                    self.draw_shape(s, frame, x, y, art.ghost_table(ghost), remap);
                }
            }
            Draw::Rect {
                x1,
                y1,
                x2,
                y2,
                color,
            } => self.fill_rect(x1, y1, x2, y2, color),
        }
    }

    /// Draws one cell of the ground: its template, then its smudge, then
    /// its overlay centred on it.
    fn draw_cell(&mut self, map: &World, art: &TheaterArt, i: usize) {
        let cell = &map.cells[i];
        let (x0, y0) = ((i % 64 * CELL_PIXELS) as i32, (i / 64 * CELL_PIXELS) as i32);
        let (ttype, icon) = cell.drawn_template(i as u16);
        if let Some(stamp) = art.set(ttype).and_then(|s| s.stamp(icon)) {
            for (row, line) in stamp.pixels.chunks(CELL_PIXELS).enumerate() {
                for (x, &p) in line.iter().enumerate() {
                    if !(stamp.transparent && p == 0)
                        && let Some(i) = self.index(x0 + x as i32, y0 + row as i32)
                    {
                        self.pixels[i] = p;
                    }
                }
            }
        }
        if let Some(shape) = art.smudge(cell.smudge) {
            self.draw_shape(shape, u16::from(cell.smudge_data), x0, y0, None, None);
        }
        if let Some(shape) = art.overlay(cell.overlay) {
            // SHAPE_CENTER: centred on the cell's middle, by half the shape's size.
            let half = CELL_PIXELS as i32 / 2;
            let x = x0 + half - i32::from(shape.width()) / 2;
            let y = y0 + half - i32::from(shape.height()) / 2;
            self.draw_shape(
                shape,
                u16::from(cell.overlay_data),
                x,
                y,
                Some(&art.shadow),
                None,
            );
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
    for i in 0..map.cells.len() {
        if viewer.is_none_or(|h| map.cells[i].is_visible(h)) {
            page.draw_cell(map, art, i);
        }
    }
    for item in scene(map, art, None) {
        page.draw(art, &item.draw);
    }
    if let Some(house) = viewer {
        draw_shroud(&mut page, map, art, house);
    }
    page
}

/// The ground (each cell's template, smudge and overlay, whether or not
/// it has been seen) of `width × height` cells from cell (`x`, `y`): the
/// cells around it are drawn too, in the map's order, so whatever of
/// theirs reaches into it is as a full redraw has it.
pub fn render_ground(
    map: &World,
    art: &TheaterArt,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Page {
    let cell = CELL_PIXELS as i32;
    let mut page = Page::region(
        x * cell,
        y * cell,
        (width * cell) as usize,
        (height * cell) as usize,
    );
    let (w, h) = (i32::from(MAP_CELL_W), i32::from(MAP_CELL_H));
    for cy in (y - 1).max(0)..(y + height + 1).min(h) {
        for cx in (x - 1).max(0)..(x + width + 1).min(w) {
            page.draw_cell(map, art, (cy * w + cx) as usize);
        }
    }
    page
}

/// What a shape is drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShapeRef {
    /// An object sprite's art.
    Object(Art),
    /// A terrain object's (a tree's, say) shape, by terrain type.
    Terrain(i8),
}

/// One thing drawn over the ground, in map pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Draw {
    /// A shape's frame with its top-left corner at (`x`, `y`).
    Shape {
        shape: ShapeRef,
        frame: u16,
        x: i32,
        y: i32,
        ghost: Ghost,
        remap: Option<&'static Remap>,
    },
    /// A rectangle filled with a palette colour, corners included (the
    /// health bars and the selection's corners).
    Rect {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        color: u8,
    },
}

/// A [`Draw`] and the object it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub object: ObjectRef,
    pub draw: Draw,
}

/// Everything drawn over the ground, in the order the original draws it:
/// the ground layer in sort order, then the air (animations above the
/// ground), then the top (projectiles and aircraft in flight), each
/// selected object's box right after it. A full redraw draws these over
/// the ground; a renderer of its own can place them in this order.
///
/// `looked_at` is someone else's object that the player clicked (see
/// `World::left_click`): it gets a box too.
pub fn scene(map: &World, art: &TheaterArt, looked_at: Option<ObjectRef>) -> Vec<Item> {
    let mut items = Vec::new();
    let ground = map.layer.iter().map(|entry| entry.object);
    for object in ground
        .chain(map.air_layer.iter().copied())
        .chain(map.top_layer.iter().copied())
    {
        // Not in the original: with fog of war, only what the player can
        // see, and the buildings they've seen (which td-game draws as they
        // were last seen).
        if !map.player_knows(object) {
            continue;
        }
        let mut push = |draw| items.push(Item { object, draw });
        object_draws(map, art, object, &mut push);
        if map.selection.contains(&object) || looked_at == Some(object) {
            selected_draws(map, art, object, &mut push);
        }
        drone_draws(map, object, &mut push);
    }
    items
}

/// How a cell is shrouded for a house.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shroud {
    /// Mapped: nothing over it.
    Clear,
    /// Seen at its edge: a soft edge (`SHADOW.SHP`'s frame) darkens it.
    Edge(u16),
    /// Never seen: black.
    Black,
}

/// How `cell` is shrouded for `house`.
///
/// port: DISPLAY.CPP DisplayClass::Redraw_Shadow, Redraw_Shadow_Rects
pub fn shroud_at(map: &World, house: House, cell: usize) -> Shroud {
    let c = &map.cells[cell];
    if c.is_mapped(house) {
        Shroud::Clear
    } else if c.is_visible(house) {
        cell_shadow(map, cell, house).map_or(Shroud::Clear, Shroud::Edge)
    } else {
        Shroud::Black
    }
}

/// Over the objects: each cell the house can see but hasn't fully mapped
/// gets a soft edge, and each cell it can't see is filled black.
///
/// port: DISPLAY.CPP DisplayClass::Redraw_Shadow, Redraw_Shadow_Rects
fn draw_shroud(page: &mut Page, map: &World, art: &TheaterArt, house: House) {
    let corner = |i: usize| ((i % 64 * CELL_PIXELS) as i32, (i / 64 * CELL_PIXELS) as i32);
    for i in 0..map.cells.len() {
        if let (Some(shape), Shroud::Edge(frame)) = (&art.shroud, shroud_at(map, house, i)) {
            let (x, y) = corner(i);
            page.draw_shape(shape, frame, x, y, Some(&art.shroud_table), None);
        }
    }
    for i in 0..map.cells.len() {
        if shroud_at(map, house, i) == Shroud::Black {
            let (x, y) = corner(i);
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

/// What one object of the ground layer draws.
fn object_draws(map: &World, art: &TheaterArt, object: ObjectRef, push: &mut impl FnMut(Draw)) {
    // An object sprite: its shape centred on its point (SHAPE_CENTER), by
    // half the shape's full width and height.
    let mut sprite = |sprite: &Sprite| {
        if let Some(shape) = art.object(sprite.art) {
            push(Draw::Shape {
                shape: ShapeRef::Object(sprite.art),
                frame: sprite.frame,
                x: sprite.x - i32::from(shape.width()) / 2,
                y: sprite.y - i32::from(shape.height()) / 2,
                ghost: sprite.ghost,
                remap: sprite.remap,
            });
        }
    };
    match object {
        ObjectRef::Terrain(i) => {
            let object = &map.terrains[i];
            if art.terrain(object.ttype).is_some() {
                // Terrain draws from its top-left corner, not centred.
                let (x, y) = coord_pixel(object.coord);
                push(Draw::Shape {
                    shape: ShapeRef::Terrain(object.ttype),
                    frame: 0,
                    x,
                    y,
                    ghost: Ghost::Shadow,
                    remap: None,
                });
            }
        }
        ObjectRef::Building(i) => {
            let b = &map.buildings[i];
            let frames = art
                .object(Art::Building(b.btype))
                .map_or(0, |s| s.frame_count());
            let buildup = map.buildup_anims[b.btype as usize];
            for s in building_sprites(b, frames, map.silo_level(b.house), buildup) {
                sprite(&s);
            }
        }
        // A hidden vehicle isn't drawn, except for its owner, who sees
        // it shadowy (drawn plain here).
        // port: UNIT.CPP UnitClass::Draw_It (not WINDOW_VIRTUAL)
        ObjectRef::Unit(i)
            if map.units[i].visual_character() == td_sim::cloak::Visual::Hidden
                && map.units[i].house != map.scenario.player => {}
        ObjectRef::Unit(i) => {
            let unit = &map.units[i];
            for s in unit_sprites(unit) {
                sprite(&s);
            }
            // A hovercraft's passengers ride on its deck, each on a spot of
            // its cell, until they're put ashore.
            // port: UNIT.CPP UnitClass::Draw_It ("piggy back" units)
            if unit.class().name == "LST" {
                let corner = td_sim::coord::coord_add(unit.coord, 0xFF80_FF80);
                let spots = td_sim::infantry::STOPPING_COORD_ABS.iter();
                for (&passenger, &spot) in unit.cargo.iter().zip(spots) {
                    let at = td_sim::coord::coord_add(corner, spot);
                    match passenger {
                        ObjectRef::Unit(p) => {
                            let mut aboard = map.units[p].clone();
                            aboard.coord = at;
                            for s in unit_sprites(&aboard) {
                                sprite(&s);
                            }
                        }
                        ObjectRef::Infantry(p) => {
                            let mut aboard = map.infantry[p].clone();
                            aboard.coord = at;
                            sprite(&infantry_sprite(&aboard, map.frame));
                        }
                        _ => {}
                    }
                }
            }
        }
        ObjectRef::Infantry(i) => sprite(&infantry_sprite(&map.infantry[i], map.frame)),
        ObjectRef::Aircraft(i) => {
            for s in aircraft_sprites(&map.aircraft[i], map.frame) {
                sprite(&s);
            }
        }
        ObjectRef::Anim(i) => {
            if let Some(s) = anim_sprite(map, i) {
                sprite(&s);
            }
        }
        ObjectRef::Bullet(i) => {
            for s in bullet_sprites(&map.bullets[i], map.frame) {
                sprite(&s);
            }
        }
    }
}

/// Palette colours (WWSTD.H's colour names are palette indices).
const BLACK: u8 = 12;
const LTGREEN: u8 = 4;
const YELLOW: u8 = 5;
const RED: u8 = 8;
const LTBLUE: u8 = 10;
const WHITE: u8 = 15;

/// A selected object's health bar, the white brackets at the corners of
/// its box, and the pips along its bottom: a transport's passengers, a
/// harvester's load, an armed aircraft's ammunition.
///
/// Not drawn yet: the bar's darkened backing (`Map.FadingShade`), and the
/// options to show health bars on every damaged object, or every object.
///
/// port: TECHNO.CPP TechnoClass::Draw_It (the selection box, health bar
/// and pips), each type's Dimensions
fn selected_draws(map: &World, art: &TheaterArt, object: ObjectRef, push: &mut impl FnMut(Draw)) {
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
            // (The drone team is two, side by side.)
            let (w, h) = if f.class().is_drone_team() {
                (18, 18)
            } else {
                (10, 10)
            };
            (w, h, f.class().strength, f.strength)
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
        push(line(xx, yy, xx + width - 1, yy, BLACK));
        push(line(xx, yy + 3, xx + width - 1, yy + 3, BLACK));
        push(line(xx, yy, xx, yy + 3, BLACK));
        push(line(xx + width - 1, yy, xx + width - 1, yy + 3, BLACK));
        let ratio = cardinal_to_fixed(u32::from(max), i32::from(strength) as u32);
        let pwidth = (fixed_to_cardinal((width - 2) as u32, ratio) as i32).clamp(1, width - 2);
        let color = if ratio < 0x3F {
            RED
        } else if ratio < 0x7F {
            YELLOW
        } else {
            LTGREEN
        };
        push(fill_rect(xx + 1, yy + 1, xx + pwidth, yy + 2, color));
    }
    let (lx, ly, dx, dy) = (width / 2, height / 2, width / 5, height / 5);
    let fudge = if show_health_bar { 4 } else { 0 };
    let top = fudge + y - ly;
    if map.is_stuck(object) {
        striped_box(x - lx, top, x + lx, y + ly, push);
    } else {
        push(line(x - lx, top, x - lx + dx, top, WHITE));
        push(line(x - lx, top, x - lx, top + dy, WHITE));
        push(line(x + lx, top, x + lx - dx, top, WHITE));
        push(line(x + lx, top, x + lx, top + dy, WHITE));
        push(line(x + lx, y + ly, x + lx - dx, y + ly, WHITE));
        push(line(x + lx, y + ly, x + lx, y + ly - dy, WHITE));
        push(line(x - lx, y + ly, x - lx + dx, y + ly, WHITE));
        push(line(x - lx, y + ly, x - lx, y + ly - dy, WHITE));
    }
    // What an enemy carries stays hidden.
    let player = map.scenario.player;
    if map.is_ally(player, map.owner_of(object))
        && let Some(shape) = art.object(Art::Pips)
    {
        let (w, h) = (i32::from(shape.width()), i32::from(shape.height()));
        for (index, frame) in pips(map, object).into_iter().enumerate() {
            push(Draw::Shape {
                shape: ShapeRef::Object(Art::Pips),
                frame,
                x: x - lx + 5 + index as i32 * 3 - w / 2,
                y: y + ly - 3 - h / 2,
                ghost: Ghost::None,
                remap: None,
            });
        }
    }
}

/// Not in the original: over each of the player's drones, its battery, red
/// and blinking when it's low; and over a drone team of theirs, a small
/// drone while it has one up, or how far it has got with the next. One with
/// nothing over it has a drone ready.
fn drone_draws(map: &World, object: ObjectRef, push: &mut impl FnMut(Draw)) {
    if map.owner_of(object) != Some(map.scenario.player) {
        return;
    }
    let (x, y) = coord_pixel(map.center_coord_of(object));
    match object {
        ObjectRef::Aircraft(i) => {
            let a = &map.aircraft[i];
            let Some(drone) = &a.drone else { return };
            // Clear of the health bar, if it's selected.
            const WIDE: i32 = 16;
            let (left, top) = (x - WIDE / 2 - 2, y - a.altitude - 18);
            let right = left + WIDE + 1;
            push(fill_rect(left - 1, top - 1, right + 3, top + 6, BLACK));
            push(fill_rect(left, top, right, top + 5, WHITE));
            push(fill_rect(right + 1, top + 1, right + 2, top + 4, WHITE));
            push(fill_rect(left + 1, top + 1, right - 1, top + 4, BLACK));
            let charge = drone.empty.saturating_sub(map.frame);
            let full = drone.kind.battery();
            let fill = (charge * WIDE as u32).div_ceil(full) as i32;
            let shows = !drone.is_low || map.frame % 8 < 5;
            if fill > 0 && shows {
                let color = if drone.is_low { RED } else { LTBLUE };
                let end = left + fill.min(WIDE);
                push(fill_rect(left + 1, top + 1, end, top + 4, color));
            }
        }
        ObjectRef::Infantry(i) if map.infantry[i].class().is_drone_team() => {
            let pilot = &map.infantry[i].pilot;
            let left = pilot.ready.saturating_sub(map.frame);
            let top = y - 25;
            if pilot.drone.is_some() {
                // Four rotors on crossed arms.
                const ROWS: [&[u8; 7]; 7] = [
                    b"##...##", b"##...##", b"..#.#..", b"...#...", b"..#.#..", b"##...##",
                    b"##...##",
                ];
                for (color, off) in [(BLACK, 1), (LTBLUE, 0)] {
                    for (ry, row) in (0..).zip(ROWS) {
                        for (rx, _) in (0..).zip(row).filter(|(_, c)| **c == b'#') {
                            let (px, py) = (x - 3 + rx + off, top + ry + off);
                            push(fill_rect(px, py, px, py, color));
                        }
                    }
                }
            } else if left > 0 {
                const WIDE: i32 = 12;
                let from = x - WIDE / 2;
                let wait = pilot.wait.max(left);
                let done = ((wait - left) * WIDE as u32 / wait) as i32;
                push(fill_rect(from - 1, top + 3, from + WIDE, top + 6, BLACK));
                if done > 0 {
                    push(fill_rect(from, top + 4, from + done - 1, top + 5, YELLOW));
                }
            }
        }
        _ => {}
    }
}

/// The frames of `PIPS.SHP` (C++ `PipEnum`).
const PIP_EMPTY: u16 = 0;
const PIP_FULL: u16 = 1;
const PIP_ENGINEER: u16 = 5;
const PIP_CIVILIAN: u16 = 6;
const PIP_COMMANDO: u16 = 7;

/// The pips under a selected object, left to right: one a passenger for a
/// transport (coloured for a commando, an engineer or a civilian, first
/// out first), a harvester's load in sevenths, an armed aircraft's
/// ammunition in fifths (at least one while it has any). Empty spots are
/// drawn too; other objects have none.
///
/// port: TECHNO.CPP TechnoClass::Draw_Pips, UNIT.CPP UnitClass::Pip_Count,
/// AIRCRAFT.CPP AircraftClass::Pip_Count, UDATA.CPP
/// UnitTypeClass::Max_Pips, AADATA.CPP AircraftTypeClass::Max_Pips
fn pips(map: &World, object: ObjectRef) -> Vec<u16> {
    const MAX_PASSENGERS: usize = 5;
    let cargo = match object {
        ObjectRef::Unit(i) if map.units[i].class().is_transporter => Some(&map.units[i].cargo),
        ObjectRef::Aircraft(i) if map.aircraft[i].class().is_transporter => {
            Some(&map.aircraft[i].cargo)
        }
        _ => None,
    };
    if let Some(cargo) = cargo {
        return (0..MAX_PASSENGERS)
            .map(|index| match cargo.get(index) {
                None => PIP_EMPTY,
                Some(&ObjectRef::Infantry(p)) => {
                    let class = map.infantry[p].class();
                    if class.is_civilian {
                        PIP_CIVILIAN
                    } else if class.name == "E6" {
                        PIP_ENGINEER
                    } else if class.name == "RMBO" {
                        PIP_COMMANDO
                    } else {
                        PIP_FULL
                    }
                }
                Some(_) => PIP_FULL,
            })
            .collect();
    }
    let (count, max) = match object {
        // Not in the original: a bomber's grenades (a drone's battery is over
        // it); and how far a team has got with the next one.
        ObjectRef::Aircraft(i) if let Some(drone) = &map.aircraft[i].drone => match drone.kind {
            DroneKind::Bomber => (
                u32::from(drone.grenades),
                u32::from(td_sim::drone::GRENADES),
            ),
            DroneKind::Recon | DroneKind::Attack => return Vec::new(),
        },
        ObjectRef::Infantry(i) if map.infantry[i].class().is_drone_team() => {
            let pilot = &map.infantry[i].pilot;
            let left = pilot.ready.saturating_sub(map.frame);
            let done = 5 - (left * 5).div_ceil(pilot.wait.max(1)).min(5);
            (if pilot.drone.is_some() { 0 } else { done }, 5)
        }
        ObjectRef::Unit(i) if map.units[i].class().name == "HARV" => {
            // FULL_LOAD_CREDITS / 100.
            const MAX: u32 = 7;
            (fixed_to_cardinal(MAX, map.tiberium_load(i)), MAX)
        }
        ObjectRef::Aircraft(i) if map.aircraft[i].class().primary != td_data::WEAPON_NONE => {
            const MAX: u32 = 5;
            let a = &map.aircraft[i];
            let mut count = 0;
            if a.arms.ammo != 0 {
                let ratio = cardinal_to_fixed(i32::from(a.class().ammo) as u32, a.arms.ammo as u32);
                count = fixed_to_cardinal(MAX, ratio).max(1);
            }
            (count, MAX)
        }
        _ => return Vec::new(),
    };
    (0..max)
        .map(|index| if index < count { PIP_FULL } else { PIP_EMPTY })
        .collect()
}

/// A rectangle filled with `color`, corners included.
fn fill_rect(x1: i32, y1: i32, x2: i32, y2: i32, color: u8) -> Draw {
    Draw::Rect {
        x1,
        y1,
        x2,
        y2,
        color,
    }
}

/// A box in red and white stripes, running on round its corners: not in the
/// original, for a vehicle that's been stopped for good (`td_sim::stuck`).
fn striped_box(x1: i32, y1: i32, x2: i32, y2: i32, push: &mut impl FnMut(Draw)) {
    const STRIPE: i32 = 3;
    let (w, h) = (x2 - x1, y2 - y1);
    for at in 0..2 * (w + h) {
        let (x, y) = if at < w {
            (x1 + at, y1)
        } else if at < w + h {
            (x2, y1 + at - w)
        } else if at < 2 * w + h {
            (x2 - (at - w - h), y2)
        } else {
            (x1, y2 - (at - 2 * w - h))
        };
        let color = if at / STRIPE % 2 == 0 { RED } else { WHITE };
        push(fill_rect(x, y, x, y, color));
    }
}

/// A horizontal or vertical line, both ends included.
fn line(x1: i32, y1: i32, x2: i32, y2: i32, color: u8) -> Draw {
    fill_rect(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2), color)
}

/// One shape pixel as RGBA for a renderer that blends: colour 0 is
/// see-through; a translucent colour of `ghost` is the colour it darkens
/// toward, with its strength as alpha (out of 255, in the palette's own
/// light, as the fading tables mix); any other colour is drawn, through
/// `remap`.
fn blend_pixel(
    palette: &Palette,
    ghost: Option<&TranslucentTable>,
    remap: Option<&Remap>,
    p: u8,
) -> [u8; 4] {
    if p == 0 {
        return [0; 4];
    }
    if let Some((dest, strength)) = ghost.and_then(|t| t.fade_of(p)) {
        let [r, g, b] = palette.rgb8(dest);
        return [r, g, b, strength];
    }
    let [r, g, b] = palette.rgb8(remap.map_or(p, |r| r.get(p)));
    [r, g, b, 255]
}

/// A [`Draw::Shape`]'s frame as RGBA (see [`blend_pixel`]), with its
/// width and height; none if there is no such frame. Its shadows are
/// translucent, where the original darkens each pixel beneath through a
/// table. (The original also puts what a shadow leaves through the house
/// colours, which only changes house-coloured ground under a shadow.)
pub fn shape_rgba(
    art: &TheaterArt,
    shape: ShapeRef,
    frame: u16,
    ghost: Ghost,
    remap: Option<&Remap>,
) -> Option<(u32, u32, Vec<u8>)> {
    let shp = art.shape_of(shape)?;
    if frame >= shp.frame_count() {
        return None;
    }
    let pixels = shp.frame(frame).ok()?;
    let table = art.ghost_table(ghost);
    let rgba = pixels
        .iter()
        .flat_map(|&p| blend_pixel(&art.palette, table, remap, p))
        .collect();
    Some((u32::from(shp.width()), u32::from(shp.height()), rgba))
}

/// A page as RGBA, every pixel opaque.
pub fn page_rgba(page: &Page, palette: &Palette) -> Vec<u8> {
    page.pixels
        .iter()
        .flat_map(|&p| {
            let [r, g, b] = palette.rgb8(p);
            [r, g, b, 255]
        })
        .collect()
}

/// The shroud over `width × height` cells (`cells`, row by row) as RGBA:
/// clear where mapped, black where never seen, and the soft edges
/// translucent (see [`blend_pixel`]).
pub fn shroud_rgba(art: &TheaterArt, cells: &[Shroud], width: usize) -> Vec<u8> {
    let height = cells.len() / width.max(1);
    let row = width * CELL_PIXELS;
    let mut rgba = vec![0u8; row * height * CELL_PIXELS * 4];
    let [r, g, b] = art.palette.rgb8(BLACK);
    for (i, &state) in cells.iter().enumerate() {
        let (x0, y0) = (i % width * CELL_PIXELS, i / width * CELL_PIXELS);
        let pixel = |x: usize, y: usize| ((y0 + y) * row + x0 + x) * 4;
        match state {
            Shroud::Clear => {}
            Shroud::Black => {
                for y in 0..CELL_PIXELS {
                    for x in 0..CELL_PIXELS {
                        let at = pixel(x, y);
                        rgba[at..at + 4].copy_from_slice(&[r, g, b, 255]);
                    }
                }
            }
            Shroud::Edge(frame) => {
                let Some(shape) = &art.shroud else { continue };
                let Ok(pixels) = shape.frame(frame) else {
                    continue;
                };
                let w = usize::from(shape.width()).max(1);
                for (y, line) in pixels.chunks(w).enumerate().take(CELL_PIXELS) {
                    for (x, &p) in line.iter().enumerate().take(CELL_PIXELS) {
                        let at = pixel(x, y);
                        let px = blend_pixel(&art.palette, Some(&art.shroud_table), None, p);
                        rgba[at..at + 4].copy_from_slice(&px);
                    }
                }
            }
        }
    }
    rgba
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
