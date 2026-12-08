//! A scenario's map: the INI's [MAP] section, the .BIN cell data, and the theater's
//! template art.

use anyhow::{Context, Result, bail};
use td_data::{TEMPLATES, Theater};
use td_formats::{IconSet, Profile};
use td_sim::map::{
    Cell, MAP_CELL_H, MAP_CELL_TOTAL, MAP_CELL_W, MapBounds, TemplateArt, read_binary,
    theater_from_ini,
};

use crate::game_data::GameData;

/// Pixels per cell side.
pub const CELL_PIXELS: usize = 24;

/// Every template's icon set for one theater, indexed by template number.
pub struct TheaterArt {
    sets: Vec<Option<IconSet>>,
    /// Templates listed for this theater whose file isn't in the archives.
    pub missing: Vec<String>,
}

impl TheaterArt {
    /// Loads each template that exists in `theater`.
    ///
    /// port: CDATA.CPP TemplateTypeClass::Init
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
        Ok(Self { sets, missing })
    }

    /// How many templates have art loaded.
    pub fn loaded(&self) -> usize {
        self.sets.iter().flatten().count()
    }

    pub fn set(&self, ttype: u8) -> Option<&IconSet> {
        self.sets.get(usize::from(ttype))?.as_ref()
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
}

pub fn load_map(data: &mut GameData, scenario: &str) -> Result<(LoadedMap, TheaterArt)> {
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
    Ok((
        LoadedMap {
            cells,
            bounds,
            theater,
            crc,
        },
        art,
    ))
}

/// Draws every cell's template icon onto a 64×64-cell page of palette indices.
///
/// port: CELL.CPP CellClass::Draw_It (the template stamp), DrawMisc.cpp
/// Buffer_Draw_Stamp (transparent icons skip colour 0)
pub fn render_cells(cells: &[Cell; MAP_CELL_TOTAL], art: &TheaterArt) -> Vec<u8> {
    let page_w = usize::from(MAP_CELL_W) * CELL_PIXELS;
    let mut page = vec![0u8; page_w * usize::from(MAP_CELL_H) * CELL_PIXELS];
    for (i, cell) in cells.iter().enumerate() {
        let (ttype, icon) = cell.drawn_template(i as u16);
        let Some(stamp) = art.set(ttype).and_then(|s| s.stamp(icon)) else {
            continue;
        };
        let (x0, y0) = ((i % 64) * CELL_PIXELS, (i / 64) * CELL_PIXELS);
        for (row, line) in stamp.pixels.chunks(CELL_PIXELS).enumerate() {
            let dst = (y0 + row) * page_w + x0;
            for (x, &p) in line.iter().enumerate() {
                if !(stamp.transparent && p == 0) {
                    page[dst + x] = p;
                }
            }
        }
    }
    page
}
