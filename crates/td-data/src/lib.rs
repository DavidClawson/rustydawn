//! Static data tables ported from the original C++: terrain templates, overlays, smudges
//! and terrain objects now; units, infantry, buildings and weapons (`UDATA.CPP`,
//! `IDATA.CPP`, `BDATA.CPP`, ...) in Phase 2.
//!
//! Large tables are generated from the C++ by scripts in `tools/`, so each row can be
//! traced back to its source and regenerated.

#[rustfmt::skip] // generated; see tools/gen_overlays.py
mod overlays;
#[rustfmt::skip] // generated; see tools/gen_smudges.py
mod smudges;
#[rustfmt::skip] // generated; see tools/gen_templates.py
mod templates;
#[rustfmt::skip] // generated; see tools/gen_terrains.py
mod terrains;

pub use overlays::OVERLAYS;
pub use smudges::SMUDGES;
pub use templates::TEMPLATES;
pub use terrains::TERRAINS;

/// What a patch of ground is, for movement and building purposes.
///
/// port: DEFINES.H LandType
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LandType {
    Clear,
    Road,
    Water,
    /// Impassable rock.
    Rock,
    Wall,
    Tiberium,
    Beach,
}

impl LandType {
    /// Whether structures (and Tiberium, walls and other overlays placed at scenario
    /// start) may go on this ground.
    ///
    /// port: CONST.CPP Ground[] (the `Build` column)
    pub fn is_buildable(self) -> bool {
        matches!(self, LandType::Clear | LandType::Road)
    }
}

/// What an object's armor is made of, which decides how much each warhead hurts it.
///
/// port: DEFINES.H ArmorType
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ArmorType {
    /// Vulnerable to SA and HE.
    None,
    /// Vulnerable to HE and Fire.
    Wood,
    /// Vulnerable to AP and SA.
    Aluminum,
    /// Vulnerable to AP.
    Steel,
    /// Vulnerable to HE and AP.
    Concrete,
}

/// A theater of operations: which art set a map uses.
///
/// port: DEFINES.H TheaterType, CONST.CPP Theaters[]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Theater {
    Desert,
    Jungle,
    Temperate,
    Winter,
}

impl Theater {
    pub const ALL: [Theater; 4] = [
        Theater::Desert,
        Theater::Jungle,
        Theater::Temperate,
        Theater::Winter,
    ];

    /// The name scenarios use, e.g. `TEMPERATE`.
    pub fn name(self) -> &'static str {
        ["DESERT", "JUNGLE", "TEMPERATE", "WINTER"][self as usize]
    }

    /// The archive and palette root, e.g. `TEMPERAT` (TEMPERAT.MIX, TEMPERAT.PAL).
    pub fn root(self) -> &'static str {
        ["DESERT", "JUNGLE", "TEMPERAT", "WINTER"][self as usize]
    }

    /// The file extension for this theater's art, e.g. `TEM`.
    pub fn suffix(self) -> &'static str {
        ["DES", "JUN", "TEM", "WIN"][self as usize]
    }

    /// Case-insensitive lookup by name; `None` if nothing matches.
    ///
    /// port: CONQUER.CPP Theater_From_Name
    pub fn from_name(name: &str) -> Option<Theater> {
        Theater::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }

    pub fn flag(self) -> Theaters {
        Theaters(1 << self as u8)
    }
}

/// A set of theaters, as a bit mask (`THEATERF_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Theaters(pub u8);

impl Theaters {
    pub const DESERT: Theaters = Theaters(1 << Theater::Desert as u8);
    pub const JUNGLE: Theaters = Theaters(1 << Theater::Jungle as u8);
    pub const TEMPERATE: Theaters = Theaters(1 << Theater::Temperate as u8);
    pub const WINTER: Theaters = Theaters(1 << Theater::Winter as u8);

    pub fn contains(self, theater: Theater) -> bool {
        self.0 & theater.flag().0 != 0
    }
}

/// A terrain template: a rectangle of map cells drawn from one art file
/// (`<name>.<theater suffix>`), e.g. a stretch of shoreline or a cliff.
///
/// port: CDATA.CPP TemplateTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateType {
    /// The template number stored in .BIN maps.
    pub id: u8,
    /// The INI name, which is also the art file's name.
    pub name: &'static str,
    pub theaters: Theaters,
    /// Size in cells.
    pub width: u8,
    pub height: u8,
    /// The ground type of most of its cells...
    pub land: LandType,
    /// ...and of the cells listed in `alt_icons`.
    pub alt_land: LandType,
    pub alt_icons: &'static [u8],
}

/// Clear ground. Cells whose template is [`TEMPLATE_NONE`] are drawn with it.
pub const TEMPLATE_CLEAR1: u8 = 0;
/// No template: the cell is clear ground.
pub const TEMPLATE_NONE: u8 = 255;

impl TemplateType {
    /// Looks up a template by number. `None` for [`TEMPLATE_NONE`] or an unknown number.
    pub fn get(id: u8) -> Option<&'static TemplateType> {
        TEMPLATES.get(usize::from(id))
    }

    /// Case-insensitive lookup by INI name.
    ///
    /// port: CDATA.CPP TemplateTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static TemplateType> {
        TEMPLATES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// The art file for this template in `theater`, if it exists there.
    pub fn file_name(&self, theater: Theater) -> Option<String> {
        self.theaters
            .contains(theater)
            .then(|| format!("{}.{}", self.name, theater.suffix()))
    }

    /// The number of cells it covers.
    pub fn cells(&self) -> usize {
        usize::from(self.width) * usize::from(self.height)
    }
}

/// An overlay type: walls, Tiberium, concrete, crop fields, crates. A cell holds at
/// most one overlay, drawn over the terrain and under units and buildings.
///
/// Fields are the constructor's arguments, in order. (The constructor also passes fixed
/// values to ObjectTypeClass: not sentient, not flammable, stealthy, not selectable,
/// insignificant, not immune, ARMOR_NONE, strength 0.)
///
/// port: ODATA.CPP OverlayTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayType {
    /// The OverlayType number (C++ `iconset`, member `Type`).
    pub id: i8,
    /// The INI name, which is also the art file's name (C++ `ininame`).
    pub name: &'static str,
    /// The text ID of the displayed name, e.g. `TXT_CONCRETE` (C++ `fullname`).
    pub full_name: &'static str,
    /// What kind of ground the cell becomes (C++ `ground`, member `Land`).
    pub land: LandType,
    /// If this is a wall, how many damage levels it has (C++ `damagelevels`).
    pub damage_levels: u8,
    /// If this is a wall, how many damage points it takes per level (C++ `damagepoints`).
    pub damage_points: u16,
    /// Drawn on the radar map? (C++ `isradarvisible`. TYPE.H's declaration calls it
    /// `isradarinvisible` and its member comment says the opposite, but ODATA.CPP stores
    /// it as `IsRadarVisible` and RADAR.CPP draws the overlay when it is true.)
    pub is_radar_visible: bool,
    /// A wooden overlay, affected by fire (C++ `iswooden`).
    pub is_wooden: bool,
    /// Targetable as a destroyable overlay (C++ `istarget`, ObjectTypeClass `IsLegalTarget`).
    pub is_target: bool,
    /// Crushable by tracked vehicles (C++ `iscrushable`).
    pub is_crushable: bool,
    /// Harvestable Tiberium (C++ `istiberium`).
    pub is_tiberium: bool,
    /// Stops low-flying bullets (C++ `high`, member `IsHigh`).
    pub is_high: bool,
    /// Theater-specific art: `<name>.<theater suffix>` rather than `<name>.SHP` (C++
    /// `theater`, member `IsTheater`).
    pub is_theater: bool,
    /// A wall (C++ `walltype`, member `IsWall`).
    pub is_wall: bool,
    /// A goodie crate (C++ `iscrate`).
    pub is_crate: bool,
}

/// No overlay.
pub const OVERLAY_NONE: i8 = -1;

impl OverlayType {
    /// Looks up an overlay by number. `None` for [`OVERLAY_NONE`] or an unknown number.
    pub fn get(id: i8) -> Option<&'static OverlayType> {
        usize::try_from(id).ok().and_then(|i| OVERLAYS.get(i))
    }

    /// Case-insensitive lookup by INI name; the first match wins, and `None` stands for
    /// the C++'s [`OVERLAY_NONE`].
    ///
    /// port: ODATA.CPP OverlayTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static OverlayType> {
        OVERLAYS.iter().find(|o| o.name.eq_ignore_ascii_case(name))
    }
}

/// A smudge type: craters, scorch marks and building bibs, drawn over the terrain.
///
/// Fields are the constructor's arguments, in order. (The constructor also passes fixed
/// values to ObjectTypeClass: not sentient, not flammable, not crushable, stealthy, not
/// selectable, not a legal target, insignificant, immune, ARMOR_NONE, strength 0.)
///
/// port: SDATA.CPP SmudgeTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmudgeType {
    /// The SmudgeType number (C++ `smudge`, member `Type`).
    pub id: i8,
    /// The INI name, which is also the art file's name (C++ `ininame`).
    pub name: &'static str,
    /// The text ID of the displayed name, e.g. `TXT_CRATER` (C++ `fullname`).
    pub full_name: &'static str,
    /// Size in cells (C++ `width`, `height`).
    pub width: u8,
    pub height: u8,
    /// A building bib (C++ `isbib`).
    pub is_bib: bool,
    /// A crater, which can be cratered further (C++ `iscrater`).
    pub is_crater: bool,
}

/// No smudge.
pub const SMUDGE_NONE: i8 = -1;

impl SmudgeType {
    /// Looks up a smudge by number. `None` for [`SMUDGE_NONE`] or an unknown number.
    pub fn get(id: i8) -> Option<&'static SmudgeType> {
        usize::try_from(id).ok().and_then(|i| SMUDGES.get(i))
    }

    /// Case-insensitive lookup by INI name; the first match wins, and `None` stands for
    /// the C++'s [`SMUDGE_NONE`].
    ///
    /// port: SDATA.CPP SmudgeTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static SmudgeType> {
        SMUDGES.iter().find(|s| s.name.eq_ignore_ascii_case(name))
    }
}

/// A terrain object type: trees, tree clumps, blossom trees and rocks. These are map
/// objects that occupy cells, sort like buildings, and some can be destroyed.
///
/// Fields are the constructor's arguments, in order. (The constructor also passes fixed
/// values to ObjectTypeClass: sentient, stealthy.)
///
/// port: TDATA.CPP TerrainTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerrainType {
    /// The TerrainType number (C++ `terrain`, member `Type`).
    pub id: i8,
    /// The INI name, which is also the art file's name (C++ `ininame`).
    pub name: &'static str,
    /// The text ID of the displayed name, e.g. `TXT_TREE` (C++ `fullname`).
    pub full_name: &'static str,
    /// The theaters it exists in (C++ `theater`, a `THEATERF_*` mask).
    pub theaters: Theaters,
    /// The center base offset from the upper-left corner, in pixels: the `x, y` passed to
    /// `XYP_COORD(x,y)`. For trees this is the base of the trunk; it is used for sorting.
    pub center_base_x: u16,
    pub center_base_y: u16,
    /// The center base as the C++ stores it (C++ `centerbase`): a COORDINATE from
    /// `XYP_COORD(x,y)` = `(x*ICON_LEPTON_W)/CELL_PIXEL_W + (((y*ICON_LEPTON_H)/CELL_PIXEL_H) << 16)`,
    /// i.e. `x*256/24` leptons in the low word and `y*256/24` leptons in the high word,
    /// each truncated by integer division (FUNCTION.H).
    pub center_base: u32,
    /// Spawns Tiberium spontaneously (C++ `is_spawn`, member `IsTiberiumSpawn`).
    pub is_spawn: bool,
    /// Has a destruction animation (C++ `is_destroyable`).
    pub is_destroyable: bool,
    /// Has a transformation (blossom tree) animation (C++ `is_transformable`).
    pub is_transformable: bool,
    /// Catches fire (C++ `is_flammable`).
    pub is_flammable: bool,
    /// Crushable by heavy vehicles (C++ `is_crushable`).
    pub is_crushable: bool,
    /// Can be selected by the player (C++ `is_selectable`).
    pub is_selectable: bool,
    /// Can be the target of a move or attack order (C++ `is_legal_target`).
    pub is_legal_target: bool,
    /// Not a big deal if destroyed (C++ `is_insignificant`).
    pub is_insignificant: bool,
    /// Immune to normal combat damage (C++ `is_immune`).
    pub is_immune: bool,
    /// Maximum strength (C++ `strength`, ObjectTypeClass `MaxStrength`).
    pub strength: u16,
    /// C++ `armor`.
    pub armor: ArmorType,
    /// The cells it occupies, as offsets from its upper-left cell (`x + y*MAP_CELL_W`, with
    /// `MAP_CELL_W` = 64). C++ `occupy`, a `_List*` array; the trailing `REFRESH_EOL` is
    /// dropped, and a `NULL` list (which `Occupy_List` reports as just `REFRESH_EOL`) is
    /// empty.
    pub occupy: &'static [i16],
    /// The cells it overlaps (drawn over but not occupied), in the same form as `occupy`.
    /// C++ `overlap`, read through `Overlap_List`.
    pub overlap: &'static [i16],
}

/// No terrain object.
pub const TERRAIN_NONE: i8 = -1;

impl TerrainType {
    /// Looks up a terrain object by number. `None` for [`TERRAIN_NONE`] or an unknown number.
    pub fn get(id: i8) -> Option<&'static TerrainType> {
        usize::try_from(id).ok().and_then(|i| TERRAINS.get(i))
    }

    /// Case-insensitive lookup by INI name; the first match wins, and `None` stands for
    /// the C++'s [`TERRAIN_NONE`].
    ///
    /// port: TDATA.CPP TerrainTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static TerrainType> {
        TERRAINS.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_indexed_by_template_number() {
        for (i, t) in TEMPLATES.iter().enumerate() {
            assert_eq!(usize::from(t.id), i, "{}", t.name);
            assert!(
                t.alt_icons
                    .iter()
                    .all(|&icon| usize::from(icon) < t.cells()),
                "{}",
                t.name
            );
        }
        assert_eq!(TEMPLATES.len(), 216);
        assert_eq!(TemplateType::get(TEMPLATE_CLEAR1).unwrap().name, "CLEAR1");
        assert!(TemplateType::get(TEMPLATE_NONE).is_none());
    }

    #[test]
    fn theaters_and_file_names() {
        assert_eq!(Theater::from_name("temperate"), Some(Theater::Temperate));
        assert_eq!(Theater::from_name("TEMPERAT"), None);
        let w1 = TemplateType::from_name("w1").unwrap();
        assert_eq!(w1.file_name(Theater::Temperate).as_deref(), Some("W1.TEM"));
        assert_eq!(w1.file_name(Theater::Jungle), None);
    }

    #[test]
    fn overlay_table_is_indexed_by_overlay_number() {
        assert_eq!(OVERLAYS.len(), 30); // OVERLAY_COUNT
        for (i, o) in OVERLAYS.iter().enumerate() {
            assert_eq!(usize::try_from(o.id).unwrap(), i, "{}", o.name);
        }
        assert!(OverlayType::get(OVERLAY_NONE).is_none());
        // ODATA.CPP defines Road first, but it sits at OVERLAY_ROAD.
        assert_eq!(OverlayType::get(0).unwrap().name, "CONC");
        assert_eq!(OverlayType::from_name("road").unwrap().id, 18);
        let ti1 = OverlayType::from_name("ti1").unwrap();
        assert_eq!((ti1.id, ti1.land), (6, LandType::Tiberium));
        assert!(ti1.is_tiberium && ti1.is_theater && !ti1.is_wall);
        let brik = OverlayType::from_name("BRIK").unwrap();
        assert!(brik.is_wall && brik.is_high && brik.is_target && !brik.is_crushable);
        assert_eq!((brik.damage_levels, brik.damage_points), (3, 70));
        let wood = OverlayType::from_name("WOOD").unwrap();
        assert!(wood.is_wooden && wood.is_crushable);
        assert!(OverlayType::from_name("WCRATE").unwrap().is_crate);
        assert!(OverlayType::from_name("nope").is_none());
    }

    #[test]
    fn smudge_table_is_indexed_by_smudge_number() {
        assert_eq!(SMUDGES.len(), 15); // SMUDGE_COUNT
        for (i, s) in SMUDGES.iter().enumerate() {
            assert_eq!(usize::try_from(s.id).unwrap(), i, "{}", s.name);
        }
        assert!(SmudgeType::get(SMUDGE_NONE).is_none());
        let cr1 = SmudgeType::from_name("cr1").unwrap();
        assert!(cr1.is_crater && !cr1.is_bib);
        assert!(!SmudgeType::from_name("SC1").unwrap().is_crater);
        let bib1 = SmudgeType::from_name("BIB1").unwrap();
        assert_eq!((bib1.width, bib1.height, bib1.is_bib), (4, 2, true));
        // The volatile Bibx3 is still in Pointers[].
        let bib3 = SmudgeType::get(14).unwrap();
        assert_eq!((bib3.name, bib3.width, bib3.height), ("BIB3", 2, 2));
    }

    #[test]
    fn terrain_table_is_indexed_by_terrain_number() {
        assert_eq!(TERRAINS.len(), 32); // TERRAIN_COUNT
        for (i, t) in TERRAINS.iter().enumerate() {
            assert_eq!(usize::try_from(t.id).unwrap(), i, "{}", t.name);
            // XYP_COORD(x,y), as FUNCTION.H computes it.
            let (x, y) = (u32::from(t.center_base_x), u32::from(t.center_base_y));
            assert_eq!(
                t.center_base,
                x * 256 / 24 + ((y * 256 / 24) << 16),
                "{}",
                t.name
            );
        }
        assert!(TerrainType::get(TERRAIN_NONE).is_none());
        let t01 = TerrainType::from_name("t01").unwrap();
        assert_eq!(t01.id, 0);
        assert_eq!((t01.center_base_x, t01.center_base_y), (11, 41));
        assert_eq!(t01.center_base, 0x01B5_0075); // 117 leptons across, 437 down
        assert_eq!(t01.occupy, &[64]); // _List0010: {MAP_CELL_W}
        assert_eq!(t01.overlap, &[0, 65]); // _List1001: {0, MAP_CELL_W+1}
        assert_eq!((t01.strength, t01.armor), (600, ArmorType::Wood)); // TREE_NORMAL
        assert!(TerrainType::from_name("T04").unwrap().overlap.is_empty()); // NULL
        // TERRAIN_BLOSSOMTREE1 is named SPLIT2.
        let split = TerrainType::from_name("SPLIT2").unwrap();
        assert!(split.id == 18 && split.is_spawn && split.is_transformable);
        let tc05 = TerrainType::from_name("TC05").unwrap();
        assert_eq!(tc05.occupy, &[2, 64, 65, 66, 129, 130]);
        assert_eq!(tc05.overlap, &[0, 1, 67, 128, 131]);
        let rock7 = TerrainType::from_name("ROCK7").unwrap();
        assert_eq!((rock7.strength, rock7.armor), (1000, ArmorType::Steel));
        assert!(rock7.theaters.contains(Theater::Desert));
        assert!(!rock7.theaters.contains(Theater::Temperate));
    }
}
