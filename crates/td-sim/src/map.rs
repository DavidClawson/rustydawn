//! The map: a fixed 64×64 grid of cells, of which a scenario uses a rectangle.
//!
//! port: DEFINES.H (MAP_CELL_*), MAP.CPP MapClass::Read_Binary and Set_Map_Dimensions,
//! DISPLAY.CPP DisplayClass::Read_INI (the [MAP] section), CELL.CPP Clear_Icon

use td_data::{TEMPLATE_CLEAR1, TEMPLATE_NONE, TemplateType, Theater};
use td_formats::Profile;

pub const MAP_CELL_W: u16 = 64;
pub const MAP_CELL_H: u16 = 64;
pub const MAP_CELL_TOTAL: usize = MAP_CELL_W as usize * MAP_CELL_H as usize;

/// A cell number: `y * 64 + x`.
pub type CellNumber = u16;

pub fn cell_number(x: u16, y: u16) -> CellNumber {
    y * MAP_CELL_W + x
}

/// What a cell's ground is made of. More of CellClass arrives as the sim grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// Terrain template number, or [`TEMPLATE_NONE`] for plain clear ground.
    pub ttype: u8,
    /// Which cell of the template this is (row-major within the template).
    pub ticon: u8,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ttype: TEMPLATE_NONE,
            ticon: 0,
        }
    }
}

impl Cell {
    /// The template and icon to draw for this cell. Clear ground uses CLEAR1 with an
    /// icon picked from the cell number, so it doesn't repeat every cell.
    ///
    /// port: CELL.CPP CellClass::Draw_It (template choice)
    pub fn drawn_template(&self, cell: CellNumber) -> (u8, u8) {
        if self.ttype == TEMPLATE_NONE {
            (TEMPLATE_CLEAR1, clear_icon(cell))
        } else {
            (self.ttype, self.ticon)
        }
    }
}

/// The CLEAR1 icon for a cell: a 4×4 tiling pattern.
///
/// port: CELL.CPP CellClass::Clear_Icon
pub fn clear_icon(cell: CellNumber) -> u8 {
    ((cell & 0x03) | ((cell >> 4) & 0x0C)) as u8
}

/// The playable rectangle, in cells.
///
/// port: MAP.CPP MapCellX/MapCellY/MapCellWidth/MapCellHeight
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl MapBounds {
    /// Reads `[MAP]` X, Y, Width and Height, with the original's defaults.
    ///
    /// port: DISPLAY.CPP DisplayClass::Read_INI (Set_Map_Dimensions call)
    pub fn from_ini(ini: &Profile) -> Self {
        Self {
            x: ini.int("MAP", "X", 1),
            y: ini.int("MAP", "Y", 1),
            width: ini.int("MAP", "Width", i32::from(MAP_CELL_W) - 2),
            height: ini.int("MAP", "Height", i32::from(MAP_CELL_H) - 2),
        }
    }
}

/// Reads `[MAP]` Theater, falling back to desert as the original does.
///
/// port: DISPLAY.CPP DisplayClass::Read_INI (Theater_From_Name call)
pub fn theater_from_ini(ini: &Profile) -> Theater {
    ini.string("MAP", "Theater", 13)
        .and_then(|name| Theater::from_name(&name))
        .unwrap_or(Theater::Desert)
}

/// Access to the loaded template art, which the map check needs.
pub trait TemplateArt {
    /// The icon map entry for cell `icon` of template `ttype` (0xFF means "no icon"),
    /// or `None` if that template has no art loaded in this theater.
    fn icon_map_entry(&self, ttype: u8, icon: u8) -> Option<u8>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapError {
    #[error("cell {cell} uses template {ttype}, which doesn't exist")]
    UnknownTemplate { cell: usize, ttype: u8 },
}

/// The scenario checksum's mixing step, used by multiplayer to confirm every player
/// loaded the same scenario.
///
/// port: QUEUE.CPP Add_CRC
pub fn add_crc(crc: &mut u32, value: u32) {
    let hibit = *crc >> 31;
    *crc = (*crc << 1).wrapping_add(value).wrapping_add(hibit);
}

/// Fills `cells` from a scenario's `.BIN` file: two bytes per cell (template number,
/// template icon) for all 4,096 cells. Returns `true` if the file held every cell; a
/// short file leaves the remaining cells untouched, as in the original.
///
/// A cell whose icon doesn't exist in its template is replaced with clear ground.
/// That check needs the template art, so its result depends on the theater.
///
/// port: MAP.CPP MapClass::Read_Binary (Recalc_Attributes is not ported yet)
pub fn read_binary(
    bin: &[u8],
    cells: &mut [Cell; MAP_CELL_TOTAL],
    crc: &mut u32,
    art: &impl TemplateArt,
) -> Result<bool, MapError> {
    let (records, _) = bin.as_chunks::<2>();
    for (i, &[mut ttype, mut ticon]) in records.iter().take(MAP_CELL_TOTAL).enumerate() {
        if ttype != TEMPLATE_CLEAR1 && ttype != TEMPLATE_NONE {
            let template =
                TemplateType::get(ttype).ok_or(MapError::UnknownTemplate { cell: i, ttype })?;
            if let Some(entry) = art.icon_map_entry(ttype, ticon)
                && (usize::from(ticon) >= template.cells() || entry == 0xFF)
            {
                ticon = 0;
                ttype = TEMPLATE_NONE;
            }
        }
        cells[i] = Cell { ttype, ticon };
        add_crc(crc, u32::from(ttype));
        add_crc(crc, u32::from(ticon));
    }
    Ok(records.len() >= MAP_CELL_TOTAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Art;
    impl TemplateArt for Art {
        fn icon_map_entry(&self, ttype: u8, icon: u8) -> Option<u8> {
            // Template 1 (W1, 1×1) has art; its only icon exists. Template 2 has none.
            (ttype == 1).then_some(if icon == 0 { 0 } else { 0xFF })
        }
    }

    fn bin(cells: &[(usize, u8, u8)]) -> Vec<u8> {
        let mut bin = [255u8, 0].repeat(MAP_CELL_TOTAL);
        for &(i, t, icon) in cells {
            bin[i * 2] = t;
            bin[i * 2 + 1] = icon;
        }
        bin
    }

    #[test]
    fn reads_cells_and_clears_bad_icons() {
        let mut cells = [Cell::default(); MAP_CELL_TOTAL];
        let mut crc = 0;
        let data = bin(&[(0, 1, 0), (1, 1, 3), (2, 2, 9), (3, 0, 5)]);
        assert_eq!(read_binary(&data, &mut cells, &mut crc, &Art), Ok(true));
        assert_eq!(cells[0], Cell { ttype: 1, ticon: 0 });
        // Icon 3 is past W1's single cell: replaced with clear ground.
        assert_eq!(
            cells[1],
            Cell {
                ttype: TEMPLATE_NONE,
                ticon: 0
            }
        );
        // No art loaded for template 2, so nothing is checked.
        assert_eq!(cells[2], Cell { ttype: 2, ticon: 9 });
        // CLEAR1 is never checked.
        assert_eq!(cells[3], Cell { ttype: 0, ticon: 5 });
    }

    #[test]
    fn short_files_and_unknown_templates() {
        let mut cells = [Cell::default(); MAP_CELL_TOTAL];
        assert_eq!(read_binary(&[1, 0], &mut cells, &mut 0, &Art), Ok(false));
        assert_eq!(cells[0], Cell { ttype: 1, ticon: 0 });
        assert_eq!(
            read_binary(&[250, 0], &mut cells, &mut 0, &Art),
            Err(MapError::UnknownTemplate {
                cell: 0,
                ttype: 250
            })
        );
    }

    #[test]
    fn crc_mixing() {
        let mut crc = 0x8000_0001;
        add_crc(&mut crc, 5);
        assert_eq!(crc, 2 + 5 + 1);
    }

    #[test]
    fn clear_icons_tile_in_four_by_four_blocks() {
        assert_eq!(clear_icon(cell_number(0, 0)), 0);
        assert_eq!(clear_icon(cell_number(3, 0)), 3);
        assert_eq!(clear_icon(cell_number(4, 0)), 0);
        assert_eq!(clear_icon(cell_number(1, 1)), 5);
        assert_eq!(clear_icon(cell_number(2, 3)), 14);
        assert_eq!(clear_icon(cell_number(0, 4)), 0);
    }

    #[test]
    fn map_section() {
        let ini = Profile::new(
            b"[MAP]\r\nX=35\r\nY=39\r\nWidth=27\r\nHeight=23\r\nTheater=TEMPERATE\r\n",
        );
        assert_eq!(
            MapBounds::from_ini(&ini),
            MapBounds {
                x: 35,
                y: 39,
                width: 27,
                height: 23
            }
        );
        assert_eq!(theater_from_ini(&ini), Theater::Temperate);
        let empty = Profile::new(b"");
        assert_eq!(
            MapBounds::from_ini(&empty),
            MapBounds {
                x: 1,
                y: 1,
                width: 62,
                height: 62
            }
        );
        assert_eq!(theater_from_ini(&empty), Theater::Desert);
    }
}
