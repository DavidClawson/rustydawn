//! The map: a fixed 64×64 grid of cells, of which a scenario uses a rectangle.
//!
//! port: DEFINES.H (MAP_CELL_*), MAP.CPP MapClass::Read_Binary, Set_Map_Dimensions and
//! Overpass, DISPLAY.CPP DisplayClass::Read_INI (the [MAP] section), CELL.CPP (the
//! cell attribute, wall and Tiberium functions)

use td_data::{LandType, OVERLAY_NONE, OverlayType, SMUDGE_NONE, TEMPLATE_CLEAR1, TEMPLATE_NONE};
use td_data::{SmudgeType, TemplateType, Theater};
use td_formats::Profile;

use crate::house::House;
use crate::layer::ObjectRef;
use crate::random::CrtRand;

pub const MAP_CELL_W: u16 = 64;
pub const MAP_CELL_H: u16 = 64;
pub const MAP_CELL_TOTAL: usize = MAP_CELL_W as usize * MAP_CELL_H as usize;

/// A cell number: `y * 64 + x`.
pub type CellNumber = u16;

pub fn cell_number(x: u16, y: u16) -> CellNumber {
    y * MAP_CELL_W + x
}

/// port: COORD.CPP Cell_X
pub fn cell_x(cell: CellNumber) -> u16 {
    cell % MAP_CELL_W
}

/// port: COORD.CPP Cell_Y
pub fn cell_y(cell: CellNumber) -> u16 {
    cell / MAP_CELL_W
}

/// What a cell's ground is made of and what lies on it. More of CellClass arrives as
/// the sim grows.
///
/// port: CELL.H CellClass
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cell {
    /// Terrain template number, or [`TEMPLATE_NONE`] for plain clear ground.
    pub ttype: u8,
    /// Which cell of the template this is (row-major within the template).
    pub ticon: u8,
    /// The ground type, cached from the template and overlay by
    /// [`Cell::recalc_attributes`].
    pub land: LandType,
    /// Overlay type (wall, Tiberium, crate...) or [`OVERLAY_NONE`].
    pub overlay: i8,
    /// Overlay frame: the wall connection bits, or the Tiberium density.
    pub overlay_data: u8,
    /// Smudge type (crater, scorch, bib) or [`SMUDGE_NONE`].
    pub smudge: i8,
    /// Smudge frame.
    pub smudge_data: u8,
    /// Whether a terrain object (tree, rock) occupies the cell (C++
    /// `Flag.Occupy.Monolith`).
    pub has_terrain: bool,
    /// The first object occupying the cell; the rest follow through each object's
    /// `next` (C++ `OccupierPtr` and `ObjectClass::Next`).
    pub occupier: Option<ObjectRef>,
    /// Which of the five infantry spots are taken: bit 0 the centre, then
    /// top-left, top-right, bottom-left, bottom-right (C++ `Flag.Composite`
    /// bits 0-4).
    pub spots: u8,
    /// A vehicle or aircraft occupies the cell (C++ `Flag.Occupy.Vehicle`).
    pub vehicle: bool,
    /// A building occupies the cell (C++ `Flag.Occupy.Building`).
    pub building: bool,
    /// Whose soldiers stand in the cell (C++ `InfType`).
    pub inf_type: Option<House>,
    /// Who owns the building bib on the cell, if one does (C++ `Owner`).
    pub owner: Option<House>,
    /// Which houses have mapped the cell (seen it at least once), one bit per
    /// house number (C++ `IsMappedByPlayerMask`).
    pub mapped: u16,
    /// Which houses can see the cell, mapped or under a shroud edge (C++
    /// `IsVisibleByPlayerMask`).
    pub visible: u16,
    /// The cell's trigger is live: it has one, not yet sprung here if
    /// semi-persistent (C++ `IsTrigger`). The trigger itself is in
    /// `World::cell_triggers`.
    pub is_trigger: bool,
    /// A ground type the Remaster forces on the cell, whatever lies there
    /// (C++ `OverrideLand`). `land` already includes it.
    pub override_land: Option<LandType>,
}

impl Default for Cell {
    /// port: CELL.CPP CellClass::CellClass (memset to 0, then the NONE values)
    fn default() -> Self {
        Self {
            ttype: TEMPLATE_NONE,
            ticon: 0,
            land: LandType::Clear,
            overlay: OVERLAY_NONE,
            overlay_data: 0,
            smudge: SMUDGE_NONE,
            smudge_data: 0,
            has_terrain: false,
            occupier: None,
            spots: 0,
            vehicle: false,
            building: false,
            inf_type: None,
            owner: None,
            mapped: 0,
            visible: 0,
            is_trigger: false,
            override_land: None,
        }
    }
}

impl Cell {
    /// port: CELL.CPP CellClass::Is_Mapped
    pub fn is_mapped(&self, house: House) -> bool {
        self.mapped & house.bit() != 0
    }

    /// All five spots are taken.
    pub fn spots_full(&self) -> bool {
        self.spots & 0x1F == 0x1F
    }

    /// port: CELL.H CellClass::Is_Spot_Free
    pub fn is_spot_free(&self, spot: u8) -> bool {
        self.spots & (1 << spot) == 0
    }

    /// port: CELL.CPP CellClass::Is_Visible
    pub fn is_visible(&self, house: House) -> bool {
        self.visible & house.bit() != 0
    }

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

    /// The overlay's type data, if there is an overlay.
    pub fn overlay_type(&self) -> Option<&'static OverlayType> {
        OverlayType::get(self.overlay)
    }

    /// Whether anything occupies the cell or a spot in it (C++
    /// `Flag.Composite`).
    pub fn is_occupied(&self) -> bool {
        self.spots != 0 || self.vehicle || self.has_terrain || self.building
    }

    /// Whether the cell is free ground a building (or a scorch mark) could go
    /// on: nothing in it, no owned bib, wall or flag spot, and buildable
    /// ground. Everything is while the scenario loads (`scenario_init`).
    ///
    /// port: CELL.CPP CellClass::Is_Generally_Clear (not ignoring cloaked
    /// units; the flag only matters in multiplayer)
    pub fn is_generally_clear(&self, scenario_init: bool) -> bool {
        if scenario_init {
            return true;
        }
        if self.is_occupied() || self.occupier.is_some() {
            return false;
        }
        if SmudgeType::get(self.smudge).is_some_and(|s| s.is_bib) && self.owner.is_some() {
            return false;
        }
        if self
            .overlay_type()
            .is_some_and(|o| o.name == "FPLS" || o.is_wall)
        {
            return false;
        }
        self.land.is_buildable()
    }

    /// Thins the Tiberium on the cell by `levels`, clearing it when that's
    /// all there is. Returns how much went.
    ///
    /// port: CELL.CPP CellClass::Reduce_Tiberium
    pub fn reduce_tiberium(&mut self, levels: u8) -> u8 {
        if levels == 0 || self.land != LandType::Tiberium {
            return 0;
        }
        if self.overlay_data > levels {
            self.overlay_data -= levels;
            levels
        } else {
            let reducer = self.overlay_data;
            self.overlay = OVERLAY_NONE;
            self.overlay_data = 0;
            self.recalc_attributes();
            reducer
        }
    }

    /// Recomputes the cached ground type: an overlay with its own land type wins,
    /// then the template's exception icons, then the template's land type. A
    /// forced ground type overrides them all.
    ///
    /// The original keeps the forced type apart and applies it when asked
    /// (`Land_Type`), but for draining Tiberium, which reads the cell's own;
    /// neither cell the Remaster forces holds any.
    ///
    /// port: CELL.CPP CellClass::Recalc_Attributes, CELL.H CellClass::Land_Type
    pub fn recalc_attributes(&mut self) {
        self.recalc_own_land();
        if let Some(land) = self.override_land {
            self.land = land;
        }
    }

    fn recalc_own_land(&mut self) {
        if let Some(overlay) = self.overlay_type() {
            self.land = overlay.land;
            if self.land != LandType::Clear {
                return;
            }
        }
        let ttype = if self.ttype == TEMPLATE_NONE {
            TEMPLATE_CLEAR1
        } else {
            self.ttype
        };
        let Some(template) = TemplateType::get(ttype) else {
            return;
        };
        self.land = if self.ttype != TEMPLATE_NONE && template.alt_icons.contains(&self.ticon) {
            template.alt_land
        } else {
            template.land
        };
    }
}

/// The eight compass directions, in the original's order.
///
/// port: DEFINES.H FacingType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Facing {
    pub const ALL: [Facing; 8] = [
        Facing::N,
        Facing::NE,
        Facing::E,
        Facing::SE,
        Facing::S,
        Facing::SW,
        Facing::W,
        Facing::NW,
    ];

    /// The cell-number offset to the neighbour in this direction. Nothing stops a
    /// step east from the last column wrapping to the next row, as in the original.
    ///
    /// port: CONST.CPP AdjacentCell
    pub fn cell_offset(self) -> i32 {
        let w = i32::from(MAP_CELL_W);
        match self {
            Facing::N => -w,
            Facing::NE => -(w - 1),
            Facing::E => 1,
            Facing::SE => w + 1,
            Facing::S => w,
            Facing::SW => w - 1,
            Facing::W => -1,
            Facing::NW => -(w + 1),
        }
    }
}

/// The neighbour of `cell` in direction `facing`, if it is on the map.
///
/// port: CELL.CPP CellClass::Adjacent_Cell
pub fn adjacent_cell(cell: CellNumber, facing: Facing) -> Option<CellNumber> {
    let n = i32::from(cell) + facing.cell_offset();
    (0..MAP_CELL_TOTAL as i32)
        .contains(&n)
        .then_some(n as CellNumber)
}

fn is_tiberium(cell: &Cell) -> bool {
    cell.overlay_type()
        .is_some_and(|o| o.land == LandType::Tiberium)
}

/// Sets a Tiberium cell's density from how many of its eight neighbours also hold
/// Tiberium. With `rng` (the pre-game pass), the cell first gets a random one of the
/// twelve Tiberium overlays, which only changes its art.
///
/// port: CELL.CPP CellClass::Tiberium_Adjust (the credit value it returns is unused
/// at scenario start and not ported)
pub fn tiberium_adjust(
    cells: &mut [Cell; MAP_CELL_TOTAL],
    cell: CellNumber,
    rng: Option<&mut CrtRand>,
) {
    const ADJ: [u8; 9] = [0, 1, 3, 4, 6, 7, 8, 10, 11];
    if !is_tiberium(&cells[usize::from(cell)]) {
        return;
    }
    if let Some(rng) = rng {
        cells[usize::from(cell)].overlay =
            rng.irandom(i32::from(OVERLAY_TIBERIUM1), i32::from(OVERLAY_TIBERIUM12)) as i8;
    }
    let count = Facing::ALL
        .iter()
        .filter_map(|&f| adjacent_cell(cell, f))
        .filter(|&adj| is_tiberium(&cells[usize::from(adj)]))
        .count();
    cells[usize::from(cell)].overlay_data = ADJ[count];
}

/// First and last of the twelve interchangeable Tiberium overlays.
pub const OVERLAY_TIBERIUM1: i8 = 6;
pub const OVERLAY_TIBERIUM12: i8 = 17;

/// After a wall is placed or knocked down, recomputes the connection bits (N=1,
/// E=2, S=4, W=8) of it and its four neighbours. A wall connects only to walls
/// of the same type. A badly damaged sandbag, chain-link, concrete or barbed
/// wire piece left with no neighbours falls; the cells whose walls fell are
/// returned, so whatever aims at them can let go.
///
/// port: CELL.CPP CellClass::Wall_Update
pub fn wall_update(cells: &mut [Cell; MAP_CELL_TOTAL], cell: CellNumber) -> Vec<CellNumber> {
    const SIDES: [Facing; 4] = [Facing::N, Facing::E, Facing::S, Facing::W];
    let mut fallen = Vec::new();
    if !cells[usize::from(cell)]
        .overlay_type()
        .is_some_and(|o| o.is_wall)
    {
        return fallen;
    }
    let targets = SIDES
        .iter()
        .map(|&f| adjacent_cell(cell, f))
        .chain([Some(cell)]);
    for target in targets.flatten() {
        let wall = cells[usize::from(target)].overlay;
        if !OverlayType::get(wall).is_some_and(|o| o.is_wall) {
            continue;
        }
        let mut icon = 0u8;
        for (bit, &side) in SIDES.iter().enumerate() {
            if adjacent_cell(target, side)
                .is_some_and(|adj| cells[usize::from(adj)].overlay == wall)
            {
                icon |= 1 << bit;
            }
        }
        let c = &mut cells[usize::from(target)];
        c.overlay_data = (c.overlay_data & 0xF0) | icon;
        // Damage stages without artwork count as destroyed.
        let destroyed = match OverlayType::get(c.overlay).map(|o| o.name) {
            Some("BRIK") => c.overlay_data == 48,
            Some("SBAG") | Some("BARB") => c.overlay_data == 16,
            Some("CYCL") => c.overlay_data == 32,
            _ => false,
        };
        if destroyed {
            c.overlay = OVERLAY_NONE;
            c.overlay_data = 0;
            fallen.push(target);
        }
        c.recalc_attributes();
    }
    fallen
}

/// The final pass over a freshly loaded map: every Tiberium cell inside the
/// playable area, except the bottom row, gets random art and a density from its
/// neighbours.
///
/// port: MAP.CPP MapClass::Overpass
pub fn overpass(cells: &mut [Cell; MAP_CELL_TOTAL], bounds: &MapBounds, rng: &mut CrtRand) {
    for y in 0..bounds.height - 1 {
        for x in 0..bounds.width {
            let cell = (bounds.y + y) * i32::from(MAP_CELL_W) + bounds.x + x;
            if let Ok(cell) = CellNumber::try_from(cell)
                && usize::from(cell) < MAP_CELL_TOTAL
            {
                tiberium_adjust(cells, cell, Some(&mut *rng));
            }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MapBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl MapBounds {
    /// Whether a cell is inside the playable area.
    ///
    /// port: MAP.CPP MapClass::In_Radar
    pub fn contains(&self, cell: i32) -> bool {
        if cell & 0xF000 != 0 {
            return false;
        }
        let (x, y) = (cell & 0x3F, cell >> 6);
        ((x - self.x) as u32) < self.width as u32 && ((y - self.y) as u32) < self.height as u32
    }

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

    /// How many frames an animation type's shape file has, for the types whose
    /// frame count comes from their art. `None` if it isn't loaded.
    fn anim_frames(&self, _anim: i8) -> Option<u16> {
        None
    }

    /// How many frames a terrain type's shape file has. `None` if it isn't
    /// loaded.
    fn terrain_frames(&self, _ttype: i8) -> Option<u16> {
        None
    }

    /// How many frames a building type's going-up shape (`NAMEMAKE.SHP`)
    /// has. `None` if it has none, or it isn't loaded.
    fn buildup_frames(&self, _btype: i8) -> Option<u16> {
        None
    }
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
/// port: MAP.CPP MapClass::Read_Binary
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
        cells[i].ttype = ttype;
        cells[i].ticon = ticon;
        cells[i].recalc_attributes();
        add_crc(crc, u32::from(ttype));
        add_crc(crc, u32::from(ticon));
    }
    Ok(records.len() >= MAP_CELL_TOTAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blasts_thin_tiberium_then_clear_it() {
        let mut cell = Cell {
            overlay: OVERLAY_TIBERIUM1,
            overlay_data: 8,
            ..Cell::default()
        };
        cell.recalc_attributes();
        assert_eq!(cell.land, LandType::Tiberium);
        assert_eq!(cell.reduce_tiberium(6), 6);
        assert_eq!(cell.overlay_data, 2);
        // Asking for more than is left takes what there is and clears the cell.
        assert_eq!(cell.reduce_tiberium(6), 2);
        assert_eq!((cell.overlay, cell.overlay_data), (OVERLAY_NONE, 0));
        assert_eq!(cell.land, LandType::Clear);
        assert_eq!(cell.reduce_tiberium(6), 0);
    }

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
        let tt = |c: &Cell| (c.ttype, c.ticon);
        assert_eq!(tt(&cells[0]), (1, 0));
        // Reading a cell recomputes its land type: W1 is water.
        assert_eq!(cells[0].land, LandType::Water);
        // Icon 3 is past W1's single cell: replaced with clear ground.
        assert_eq!(tt(&cells[1]), (TEMPLATE_NONE, 0));
        assert_eq!(cells[1].land, LandType::Clear);
        // No art loaded for template 2, so nothing is checked.
        assert_eq!(tt(&cells[2]), (2, 9));
        // CLEAR1 is never checked.
        assert_eq!(tt(&cells[3]), (0, 5));
    }

    #[test]
    fn short_files_and_unknown_templates() {
        let mut cells = [Cell::default(); MAP_CELL_TOTAL];
        assert_eq!(read_binary(&[1, 0], &mut cells, &mut 0, &Art), Ok(false));
        assert_eq!((cells[0].ttype, cells[0].ticon), (1, 0));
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
