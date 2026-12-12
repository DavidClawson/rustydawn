//! Static data tables ported from the original C++: terrain templates, overlays, smudges,
//! terrain objects, buildings, vehicles, infantry, aircraft, animations, driving tracks,
//! weapons, warheads and projectiles.
//!
//! Large tables are generated from the C++ by scripts in `tools/`, so each row can be
//! traced back to its source and regenerated.

#[rustfmt::skip] // generated; see tools/gen_aircraft.py
mod aircraft;
#[rustfmt::skip] // generated; see tools/gen_anims.py
mod anims;
#[rustfmt::skip] // generated; see tools/gen_buildings.py
mod buildings;
#[rustfmt::skip] // generated; see tools/gen_infantry.py
mod infantry;
#[rustfmt::skip] // generated; see tools/gen_overlays.py
mod overlays;
#[rustfmt::skip] // generated; see tools/gen_smudges.py
mod smudges;
#[rustfmt::skip] // generated; see tools/gen_templates.py
mod templates;
#[rustfmt::skip] // generated; see tools/gen_sounds.py
mod sounds;
#[rustfmt::skip] // generated; see tools/gen_terrains.py
mod terrains;
#[rustfmt::skip] // generated; see tools/gen_tracks.py
mod tracks;
#[rustfmt::skip] // generated; see tools/gen_units.py
mod units;
#[rustfmt::skip] // generated; see tools/gen_weapons.py
mod weapons;
/// What the original never had.
mod expansion;
/// The numbers of the game's strings.
pub mod text;

pub use aircraft::AIRCRAFT;
pub use buildings::BUILDINGS;
pub use expansion::{
    AIMED_ROCKET, ANIMS, BULLETS, BURST_EVERY, EA_UNITS, SIDEARM, SNAP_ROCKET, SOUND_EFFECTS,
    UNITS, WEAPONS,
};
pub use infantry::INFANTRY;
pub use overlays::OVERLAYS;
pub use smudges::SMUDGES;
pub use sounds::{SPEECH, VOC_BUILD_SELECT};
pub use templates::TEMPLATES;
pub use terrains::TERRAINS;
pub use tracks::{RAW_TRACKS, TRACK_CONTROL};
pub use weapons::WARHEADS;

/// What a patch of ground is, for movement and building purposes.
///
/// port: DEFINES.H LandType
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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
    /// How fast `speed` moves over this ground, as a fraction of 256 (0 is
    /// impassable).
    ///
    /// port: CONST.CPP Ground[] (the `Cost` columns)
    pub fn speed(self, speed: SpeedType) -> u8 {
        const S1: u8 = 0x00;
        const S3: u8 = 0x70;
        const S4: u8 = 0xA0;
        const S5: u8 = 0xC0;
        const S6: u8 = 0xFF;
        // Foot, tracked, harvester, wheeled, winged, hover, float.
        const COST: [[u8; 7]; 7] = [
            [S3, S3, S3, S4, S6, S5, S1], // clear
            [S5, S4, S4, S4, S6, S5, S1], // road
            [S1, S1, S1, S1, S6, S5, S6], // water
            [S1, S1, S1, S1, S6, S1, S1], // rock
            [S1, S1, S1, S1, S6, S1, S1], // wall
            [S3, S3, S3, S4, S6, S5, S1], // Tiberium
            [S3, S3, S3, S4, S6, S5, S1], // beach
        ];
        COST[self as usize][speed as usize]
    }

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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

/// One building animation sequence: frames `start..start + count` of the building's shape,
/// advancing every `rate` ticks.
///
/// port: TYPE.H BuildingTypeClass::AnimControlType
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct BuildingAnim {
    /// Starting frame (C++ `Start`).
    pub start: i16,
    /// Number of frames (C++ `Count`).
    pub count: i16,
    /// Ticks between frames (C++ `Rate`).
    pub rate: i16,
}

// port: DEFINES.H BStateType: indexes into BuildingType::anims.
/// The construction (build-up) animation.
pub const BSTATE_CONSTRUCTION: usize = 0;
/// The idle animation.
pub const BSTATE_IDLE: usize = 1;
/// The animation when the building is "doing its thing".
pub const BSTATE_ACTIVE: usize = 2;
/// A special alternate active state.
pub const BSTATE_FULL: usize = 3;
/// Auxiliary animation.
pub const BSTATE_AUX1: usize = 4;
/// Auxiliary animation.
pub const BSTATE_AUX2: usize = 5;
pub const BSTATE_COUNT: usize = 6;

/// A building type: base structures, defenses, civilian buildings and walls.
///
/// Fields are a subset of the constructor's arguments (built with `ADVANCED` undefined).
///
/// port: BDATA.CPP BuildingTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildingType {
    /// The StructType number (C++ `type`, member `Type`).
    pub id: i8,
    /// The INI name, which is also the art file's name (C++ `ininame`).
    pub name: &'static str,
    /// The text ID of the displayed name, e.g. `TXT_WEAPON_FACTORY` (C++ `name`). The C++
    /// `Full_Name()` shows most civilian buildings as `TXT_CIVILIAN_BUILDING` at runtime.
    pub full_name: &'static str,
    /// The BSizeType number (C++ `size`): `BSIZE_11` = 0, `BSIZE_21`, `BSIZE_12`,
    /// `BSIZE_22`, `BSIZE_23`, `BSIZE_32`, `BSIZE_33`, `BSIZE_42`, `BSIZE_55` = 8.
    pub size: u8,
    /// Size in cells, from `size` (port: BDATA.CPP BuildingTypeClass::Width/Height).
    pub width: u8,
    pub height: u8,
    /// Requires a bib dirt patch (C++ `is_bibbed`).
    pub is_bibbed: bool,
    /// A wall type structure (C++ `is_wall`).
    pub is_wall: bool,
    /// Simple (one frame) damage imagery (C++ `is_simpledamage`).
    pub is_simple_damage: bool,
    /// Theater-specific art (C++ `is_theater`).
    pub is_theater: bool,
    /// Has a rotating turret (C++ `is_turret_equipped`).
    pub is_turret_equipped: bool,
    /// Makes an enemy's cloaked vehicle next to it shimmer (C++
    /// `is_scanner`).
    pub is_scanner: bool,
    /// Animation rate is regulated for constant speed (C++ `is_regulated`).
    pub is_regulated: bool,
    /// A factory type building (C++ `is_factory`).
    pub is_factory: bool,
    /// Engineers can capture it (C++ `is_captureable`).
    pub is_captureable: bool,
    /// Can be manufactured by the player (C++ `is_buildable`).
    pub is_buildable: bool,
    /// The constructor's `STRNTH` argument (C++ `strength`).
    pub strength: u16,
    /// The real full strength: the constructor passes `strength*2` to TechnoTypeClass, so
    /// `MaxStrength` (and a new building's hit points) is twice [`strength`](Self::strength).
    pub max_strength: u16,
    /// C++ `armor`.
    pub armor: ArmorType,
    /// How many cells it reveals around itself (C++ `sightrange`).
    pub sight_range: u8,
    /// The player can select it (C++ `is_selectable`).
    pub is_selectable: bool,
    /// A target the player can order attacked, and that the computer picks
    /// (C++ `is_legal_target`, ObjectTypeClass `IsLegalTarget`).
    pub is_legal_target: bool,
    /// Fires two shots in quick succession, then reloads (C++ `is_twoshooter`,
    /// TechnoTypeClass `IsTwoShooter`).
    pub is_two_shooter: bool,
    /// The risk figure from the type's table (C++ `risk`). `TechnoTypeClass`'s
    /// constructor ignores it and works `Risk` out from the main weapon
    /// instead, so the game never uses it.
    pub risk: u16,
    /// How worthwhile a target it is (C++ `reward`, TechnoTypeClass `Reward`).
    pub reward: u16,
    /// The main weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `primary`).
    pub primary: i8,
    /// The second weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `secondary`).
    pub secondary: i8,
    /// Power it makes at full strength (C++ `Power`).
    pub power: i16,
    /// Power it uses (C++ `Drain`).
    pub drain: i16,
    /// Tiberium it can store, in credits (C++ `Capacity`).
    pub capacity: i16,
    /// Survivors run out when it is destroyed (C++ `IsCrew`).
    pub is_crew: bool,
    /// Can be repaired (C++ `IsRepairable`).
    pub is_repairable: bool,
    /// Can't be damaged (C++ `IsImmune`).
    pub is_immune: bool,
    /// Can't be sold back (C++ `is_unsellable`).
    pub is_unsellable: bool,
    /// What it costs to build, in credits (C++ `cost`, `Cost`).
    pub cost: u16,
    /// The first campaign mission it can be built in (C++ `scenario`, `Scenario`).
    pub scenario: u8,
    /// The houses that may own it, one bit per house number (C++ `ownable`, `Ownable`).
    pub ownable: u16,
    /// The buildings the house must have to build it, one bit per building type number
    /// (C++ `pre`, `Pre`).
    pub pre: u32,
    /// What kind of object it builds, if it is a factory (C++ `tobuild`, `ToBuild`).
    pub to_build: Option<BuildKind>,
    /// Where a finished object comes out, from its top left corner (C++ `exitpoint`,
    /// `ExitPoint`, an `XYP_COORD` pixel offset).
    pub exit_point: u32,
    /// The cells a finished object may walk out to, as offsets from its top left cell, in the
    /// order tried (C++ `exitlist`, `ExitList`, without the trailing `REFRESH_EOL`).
    pub exit_list: &'static [i16],
    /// The way it faces once built (C++ `StartFace`), to match the last
    /// frame of its going-up animation.
    pub start_face: u8,
    /// The cells it occupies, as offsets from its upper-left cell (`x + y*MAP_CELL_W`, with
    /// `MAP_CELL_W` = 64). C++ `sizelist` (member `OccupyList`); the trailing `REFRESH_EOL`
    /// is dropped, and a `NULL` list (which `Occupy_List` reports as just `REFRESH_EOL`) is
    /// empty.
    pub occupy: &'static [i16],
    /// The cells it overlaps (drawn over but not occupied), in the same form as `occupy`;
    /// may be negative (the SAM site reaches into the row above). C++ `overlap`.
    pub overlap: &'static [i16],
    /// The animation sequences, indexed by `BSTATE_*`, as the C++ holds them after
    /// `BuildingTypeClass::One_Time`: the constructor sets every state except
    /// [`BSTATE_FULL`] to `{start 0, count 1, rate 0}` (FULL stays zeroed), then One_Time's
    /// `_anims[]` table overrides some. [`BSTATE_CONSTRUCTION`] is the constructor's
    /// default here: at runtime One_Time replaces it, when `<name>MAKE.SHP` exists, with
    /// `{0, frames, (5*TICKS_PER_SECOND)/frames}` (rate 1 if the shape has no frames).
    pub anims: [BuildingAnim; BSTATE_COUNT],
}

/// What kind of object a factory builds (C++ `RTTIType`, as `BuildingTypeClass::ToBuild`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BuildKind {
    Building,
    Unit,
    Infantry,
    Aircraft,
}

/// No building.
pub const STRUCT_NONE: i8 = -1;

impl BuildingType {
    /// Looks up a building by number. `None` for [`STRUCT_NONE`] or an unknown number.
    pub fn get(id: i8) -> Option<&'static BuildingType> {
        usize::try_from(id).ok().and_then(|i| BUILDINGS.get(i))
    }

    /// Case-insensitive lookup by INI name; the first match wins, and `None` stands for
    /// the C++'s [`STRUCT_NONE`].
    ///
    /// port: BDATA.CPP BuildingTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static BuildingType> {
        BUILDINGS.iter().find(|b| b.name.eq_ignore_ascii_case(name))
    }
}

/// A vehicle type (the C++ calls them units): tanks, harvesters, boats and dinosaurs.
///
/// Fields are a subset of the constructor's arguments (built with `ADVANCED` undefined).
///
/// port: UDATA.CPP UnitTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitType {
    /// The UnitType number (C++ `type`, member `Type`).
    pub id: i8,
    /// The INI name, which is also the art file's name (C++ `ininame`).
    pub name: &'static str,
    /// The text ID of the displayed name, e.g. `TXT_HARVESTER` (C++ `name`).
    pub full_name: &'static str,
    /// Full strength (C++ `strength`, ObjectTypeClass `MaxStrength`).
    pub strength: u16,
    /// C++ `armor`.
    pub armor: ArmorType,
    /// Number of shots it has; -1 means unlimited (C++ `ammo`, member `MaxAmmo`).
    pub ammo: i16,
    /// How many cells it reveals around itself (C++ `sightrange`).
    pub sight_range: u8,
    /// The player can select it (C++ `is_selectable`).
    pub is_selectable: bool,
    /// A target the player can order attacked, and that the computer picks
    /// (C++ `is_legal_target`, ObjectTypeClass `IsLegalTarget`).
    pub is_legal_target: bool,
    /// Fires two shots in quick succession, then reloads (C++ `is_twoshooter`,
    /// TechnoTypeClass `IsTwoShooter`).
    pub is_two_shooter: bool,
    /// The risk figure from the type's table (C++ `risk`). `TechnoTypeClass`'s
    /// constructor ignores it and works `Risk` out from the main weapon
    /// instead, so the game never uses it.
    pub risk: u16,
    /// How worthwhile a target it is (C++ `reward`, TechnoTypeClass `Reward`).
    pub reward: u16,
    /// The main weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `primary`).
    pub primary: i8,
    /// The second weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `secondary`).
    pub secondary: i8,
    /// Only has eight facings (C++ `is_eight`, member `IsPieceOfEight`).
    pub is_piece_of_eight: bool,
    /// Has a combat turret (C++ `is_turret_equipped`).
    pub is_turret_equipped: bool,
    /// Has a rotating radar dish (C++ `is_radar_equipped`).
    pub is_radar_equipped: bool,
    /// Art is "chunky" cardinal facings only (C++ `is_chunky`, member `IsChunkyShape`).
    pub is_chunky: bool,
    /// Big enough to spill into the cells all round it when drawn (C++
    /// `is_gigundo`, member `IsGigundo`).
    pub is_gigundo: bool,
    /// Can cloak (C++ `is_cloakable`).
    pub is_cloakable: bool,
    /// Has a constant animation (C++ `is_animating`).
    pub is_animating: bool,
    /// Harvests Tiberium (C++ `is_harvest`, member `IsToHarvest`).
    pub is_harvester: bool,
    /// Can squash infantry (C++ `is_crusher`).
    pub is_crusher: bool,
    /// Lays tracks while moving (C++ `is_tracked`).
    pub is_tracked: bool,
    /// Turret center offset along the body centerline (C++ `toffset`, member `TurretOffset`).
    pub turret_offset: i16,
    /// The turret faces forward while moving (C++ `IsLockTurret`).
    pub is_lock_turret: bool,
    /// How it gets about, which decides what each kind of ground costs it (C++ `Speed`).
    pub speed: SpeedType,
    /// Top speed in leptons per tick at full throttle (C++ `MaxSpeed`, an `MPHType`).
    pub max_speed: u8,
    /// How fast it turns: the most its facing changes in a tick (C++ `ROT`).
    pub rot: u8,
    /// Heavy vehicles can drive over it (C++ `IsCrushable`).
    pub is_crushable: bool,
    /// The animation it leaves when destroyed, or [`ANIM_NONE`] (C++ `exp`,
    /// member `Explosion`).
    pub explosion: i8,
    /// A crewman may climb out when it is destroyed (C++ `is_crew`).
    pub is_crew: bool,
    /// Carries passengers (C++ `is_transporter`).
    pub is_transporter: bool,
    /// Plays a firing animation before each shot (C++ `is_fire_anim`).
    pub is_fire_anim: bool,
    /// Immune to normal combat damage (C++ `is_immune`).
    pub is_immune: bool,
    /// Can be built at all (C++ `is_buildable`, `IsBuildable`).
    pub is_buildable: bool,
    /// What it costs to build, in credits (C++ `cost`, `Cost`).
    pub cost: u16,
    /// The first campaign mission it can be built in (C++ `scenario`, `Scenario`).
    pub scenario: u8,
    /// The houses that may own it, one bit per house number (C++ `ownable`, `Ownable`).
    pub ownable: u16,
    /// The buildings the house must have to build it, one bit per building type number
    /// (C++ `pre`, `Pre`).
    pub pre: u32,
}

/// How an object gets about.
///
/// port: DEFINES.H SpeedType
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum SpeedType {
    Foot,
    Track,
    Harvester,
    Wheel,
    Winged,
    Hover,
    Float,
}

/// No vehicle.
pub const UNIT_NONE: i8 = -1;

impl UnitType {
    /// Looks up a vehicle by number. `None` for [`UNIT_NONE`] or an unknown number.
    pub fn get(id: i8) -> Option<&'static UnitType> {
        usize::try_from(id).ok().and_then(|i| UNITS.get(i))
    }

    /// Case-insensitive lookup by INI name; the first match wins, and `None` stands for
    /// the C++'s [`UNIT_NONE`].
    ///
    /// port: UDATA.CPP UnitTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static UnitType> {
        UNITS.iter().find(|u| u.name.eq_ignore_ascii_case(name))
    }
}

/// An aircraft type.
///
/// port: TYPE.H AircraftTypeClass
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AircraftType {
    /// The AircraftType number.
    pub id: i8,
    /// The INI name, which is also the art file's name.
    pub name: &'static str,
    /// The text ID of the displayed name.
    pub full_name: &'static str,
    /// Full strength (C++ `strength`, ObjectTypeClass `MaxStrength`).
    pub strength: u16,
    /// C++ `armor`.
    pub armor: ArmorType,
    /// Number of shots it has; -1 means unlimited (C++ `ammo`, member `MaxAmmo`).
    pub ammo: i16,
    /// How many cells it reveals around itself (C++ `sightrange`).
    pub sight_range: u8,
    /// The player can select it (C++ `is_selectable`).
    pub is_selectable: bool,
    /// A target the player can order attacked, and that the computer picks
    /// (C++ `is_legal_target`, ObjectTypeClass `IsLegalTarget`).
    pub is_legal_target: bool,
    /// Fires two shots in quick succession, then reloads (C++ `is_twoshooter`,
    /// TechnoTypeClass `IsTwoShooter`).
    pub is_two_shooter: bool,
    /// The risk figure from the type's table (C++ `risk`). `TechnoTypeClass`'s
    /// constructor ignores it and works `Risk` out from the main weapon
    /// instead, so the game never uses it.
    pub risk: u16,
    /// How worthwhile a target it is (C++ `reward`, TechnoTypeClass `Reward`).
    pub reward: u16,
    /// The main weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `primary`).
    pub primary: i8,
    /// The second weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `secondary`).
    pub secondary: i8,
    /// Carries passengers (C++ `is_transporter`).
    pub is_transporter: bool,
    /// A plane rather than a helicopter (C++ `IsFixedWing`).
    pub is_fixed_wing: bool,
    /// Has rotor art (C++ `IsRotorEquipped`).
    pub is_rotor_equipped: bool,
    /// Can land on clear ground, not only on a helipad (C++ `IsLandable`).
    pub is_landable: bool,
    /// Top speed, in leptons a tick (C++ `MaxSpeed`, an MPHType).
    pub max_speed: u8,
    /// How fast it turns, in 256ths of a circle a tick (C++ `ROT`).
    pub rot: u8,
    /// Can be built at all (C++ `is_buildable`, `IsBuildable`).
    pub is_buildable: bool,
    /// What it costs to build (C++ `Cost`).
    pub cost: u16,
    /// The first campaign mission it can be built in (C++ `scenario`, `Scenario`).
    pub scenario: u8,
    /// The houses that may own it, one bit per house number (C++ `ownable`, `Ownable`).
    pub ownable: u16,
    /// The buildings the house must have to build it, one bit per building type number
    /// (C++ `pre`, `Pre`).
    pub pre: u32,
}

/// C++ `WEAPON_NONE`: no weapon.
pub const WEAPON_NONE: i8 = -1;

/// A weapon: what it fires, how hard, how often and how far.
///
/// port: TYPE.H WeaponTypeClass, CONST.CPP Weapons[]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponType {
    /// The WeaponType enum name without `WEAPON_`.
    pub name: &'static str,
    /// The projectile fired: an index into [`BULLETS`] (C++ `Fires`).
    pub fires: u8,
    /// Damage carried by each shot (C++ `Attack`).
    pub attack: u8,
    /// Ticks between shots (C++ `ROF`).
    pub rof: u8,
    /// How far it reaches, in leptons (C++ `Range`).
    pub range: i32,
    /// The VocType sound name without `VOC_` (C++ `Sound`); `NONE` for silence.
    pub sound: &'static str,
    /// The animation at the muzzle, an index into [`ANIMS`], or -1 (C++ `Anim`).
    pub anim: i8,
}

impl WeaponType {
    /// The weapon numbered `id`, or `None` for [`WEAPON_NONE`].
    pub fn get(id: i8) -> Option<&'static WeaponType> {
        usize::try_from(id).ok().and_then(|i| WEAPONS.get(i))
    }

    /// The projectile it fires.
    pub fn bullet(&self) -> &'static BulletType {
        &BULLETS[usize::from(self.fires)]
    }
}

/// What a projectile does on impact, and how much each kind of armor shrugs off.
///
/// port: TYPE.H WarheadTypeClass, CONST.CPP Warheads[]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WarheadType {
    /// The WarheadType enum name without `WARHEAD_`.
    pub name: &'static str,
    /// How far damage spreads from the impact: larger reaches further (C++
    /// `SpreadFactor`).
    pub spread_factor: i32,
    /// Breaks concrete walls (C++ `IsWallDestroyer`).
    pub is_wall_destroyer: bool,
    /// Breaks wooden walls (C++ `IsWoodDestroyer`).
    pub is_wood_destroyer: bool,
    /// Destroys Tiberium (C++ `IsTiberiumDestroyer`).
    pub is_tiberium_destroyer: bool,
    /// Damage against each [`ArmorType`], out of 256 (C++ `Modifier`).
    pub modifier: [u16; 5],
}

/// A projectile type: how it flies and what it carries.
///
/// Every projectile is also, as an object type, sentient, stealthy,
/// insignificant and immune, never selectable, flammable, crushable or a legal
/// target, with no name, no armor and no strength.
///
/// port: TYPE.H BulletTypeClass, BBDATA.CPP
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulletType {
    /// The BulletType enum name without `BULLET_`.
    pub name: &'static str,
    /// The type it says it is (C++ `Type`). The sniper's bullet says it is an
    /// ordinary bullet.
    pub type_: u8,
    /// The shape file name, without `.SHP` (C++ `IniName`).
    pub ini_name: &'static str,
    /// Flies above walls and low obstacles (C++ `IsHigh`).
    pub is_high: bool,
    /// Steers towards a moving target (C++ `IsHoming`).
    pub is_homing: bool,
    /// Lobbed: flies in an arc (C++ `IsArcing`).
    pub is_arcing: bool,
    /// Falls from where it is released (C++ `IsDropping`).
    pub is_dropping: bool,
    /// Never drawn (C++ `IsInvisible`).
    pub is_invisible: bool,
    /// Explodes on getting close to its target (C++ `IsProximityArmed`).
    pub is_proximity_armed: bool,
    /// Trails flame (C++ `IsFlameEquipped`).
    pub is_flame_equipped: bool,
    /// Runs out of fuel after its range (C++ `IsFueled`).
    pub is_fueled: bool,
    /// One shape for every direction (C++ `IsFaceless`).
    pub is_faceless: bool,
    /// May land off target (C++ `IsInaccurate`).
    pub is_inaccurate: bool,
    /// Drawn see-through (C++ `IsTranslucent`).
    pub is_translucent: bool,
    /// Can hit aircraft (C++ `IsAntiAircraft`).
    pub is_antiaircraft: bool,
    /// Ticks before it can explode (C++ `Arming`).
    pub arming: i32,
    /// Ticks of fuel (C++ `Range`).
    pub range: i32,
    /// Top speed, in MPH units (C++ `MaxSpeed`).
    pub max_speed: u8,
    /// Turn rate (C++ `ROT`).
    pub rot: u8,
    /// Its warhead, an index into [`WARHEADS`] (C++ `Warhead`).
    pub warhead: u8,
    /// The animation where it explodes, an index into [`ANIMS`], or -1 (C++
    /// `Explosion`).
    pub explosion: i8,
}

impl BulletType {
    /// The warhead it carries.
    pub fn warhead(&self) -> &'static WarheadType {
        &WARHEADS[usize::from(self.warhead)]
    }
}

/// C++ `AIRCRAFT_NONE`.
pub const AIRCRAFT_NONE: i8 = -1;

impl AircraftType {
    /// Looks up an aircraft by number. `None` for [`AIRCRAFT_NONE`] or an unknown number.
    pub fn get(id: i8) -> Option<&'static AircraftType> {
        usize::try_from(id).ok().and_then(|i| AIRCRAFT.get(i))
    }

    /// Case-insensitive lookup by INI name.
    ///
    /// port: AADATA.CPP AircraftTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static AircraftType> {
        AIRCRAFT.iter().find(|a| a.name.eq_ignore_ascii_case(name))
    }
}

/// One infantry animation sequence: `count` frames from `frame`, with `jump` frames
/// between facings.
///
/// port: DEFINES.H DoInfoStruct
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DoInfo {
    /// Starting frame (C++ `Frame`).
    pub frame: i16,
    /// Number of frames (C++ `Count`).
    pub count: u8,
    /// Frames to jump between facings (C++ `Jump`).
    pub jump: u8,
}

// port: DEFINES.H DoType: indexes into InfantryType::do_controls. (DO_NOTHING = -1, not
// performing any sequence, has no entry.)
pub const DO_STAND_READY: usize = 0;
pub const DO_STAND_GUARD: usize = 1;
pub const DO_PRONE: usize = 2;
pub const DO_WALK: usize = 3;
pub const DO_FIRE_WEAPON: usize = 4;
pub const DO_LIE_DOWN: usize = 5;
pub const DO_CRAWL: usize = 6;
pub const DO_GET_UP: usize = 7;
pub const DO_FIRE_PRONE: usize = 8;
pub const DO_IDLE1: usize = 9;
pub const DO_IDLE2: usize = 10;
pub const DO_ON_GUARD: usize = 11;
pub const DO_FIGHT_READY: usize = 12;
pub const DO_PUNCH: usize = 13;
pub const DO_KICK: usize = 14;
pub const DO_PUNCH_HIT1: usize = 15;
pub const DO_PUNCH_HIT2: usize = 16;
pub const DO_PUNCH_DEATH: usize = 17;
pub const DO_KICK_HIT1: usize = 18;
pub const DO_KICK_HIT2: usize = 19;
pub const DO_KICK_DEATH: usize = 20;
pub const DO_READY_WEAPON: usize = 21;
pub const DO_GUN_DEATH: usize = 22;
pub const DO_EXPLOSION_DEATH: usize = 23;
pub const DO_EXPLOSION2_DEATH: usize = 24;
pub const DO_GRENADE_DEATH: usize = 25;
pub const DO_FIRE_DEATH: usize = 26;
pub const DO_GESTURE1: usize = 27;
pub const DO_SALUTE1: usize = 28;
pub const DO_GESTURE2: usize = 29;
pub const DO_SALUTE2: usize = 30;
// Civilian actions.
pub const DO_PULL_GUN: usize = 31;
pub const DO_PLEAD: usize = 32;
pub const DO_PLEAD_DEATH: usize = 33;
pub const DO_COUNT: usize = 34;

/// An infantry type: soldiers, civilians and the special characters.
///
/// Fields are a subset of the constructor's arguments. (The constructor also passes fixed
/// values to TechnoTypeClass, among them ARMOR_NONE and buildable: every soldier is a
/// legal target, crushable, and fires one shot at a time; and none avoids Tiberium.)
///
/// port: IDATA.CPP InfantryTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfantryType {
    /// The InfantryType number (C++ `type`, member `Type`).
    pub id: i8,
    /// The INI name, which is also the art file's name (C++ `ininame`).
    pub name: &'static str,
    /// The text ID of the displayed name, e.g. `TXT_E1` (C++ `name`).
    pub full_name: &'static str,
    /// Full strength (C++ `strength`, ObjectTypeClass `MaxStrength`).
    pub strength: u16,
    /// Number of shots it has; -1 means unlimited (C++ `ammo`, member `MaxAmmo`).
    pub ammo: i16,
    /// C++ `sightrange`.
    pub sight_range: u8,
    /// A female type (C++ `is_female`).
    pub is_female: bool,
    /// Has crawling animation frames (C++ `is_crawling`).
    pub is_crawling: bool,
    /// A civilian (C++ `is_civilian`).
    pub is_civilian: bool,
    /// Theater-specific art (C++ `is_theater`).
    pub is_theater: bool,
    /// Panics under fire, and a computer-owned one wanders about (C++
    /// `is_fraidycat`).
    pub is_fraidy_cat: bool,
    /// Captures buildings (C++ `is_capture`, member `IsCapture`).
    pub is_capture: bool,
    /// The firing animation's frame that launches the shot (C++ `firelaunch`,
    /// member `FireLaunch`).
    pub fire_launch: u8,
    /// The same, lying down (C++ `pronelaunch`, member `ProneLaunch`).
    pub prone_launch: u8,
    /// The risk figure from the type's table (C++ `risk`). `TechnoTypeClass`'s
    /// constructor ignores it and works `Risk` out from the main weapon
    /// instead, so the game never uses it.
    pub risk: u16,
    /// How worthwhile a target it is (C++ `reward`, TechnoTypeClass `Reward`).
    pub reward: u16,
    /// The main weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `primary`).
    pub primary: i8,
    /// The second weapon's WeaponType number, or [`WEAPON_NONE`] (C++ `secondary`).
    pub secondary: i8,
    /// Top speed in leptons per tick at full throttle (C++ `MaxSpeed`, an
    /// `MPHType`).
    pub max_speed: u8,
    /// The animation sequences, [`DO_COUNT`] of them indexed by `DO_*` (C++ `DoControls`).
    /// The constructor copies them all from its `do_table` argument (the `*Dos` arrays);
    /// the per-sequence overrides after that loop are compiled out (`#ifdef cuts`).
    pub do_controls: &'static [DoInfo],
    /// What it costs to build, in credits (C++ `cost`, `Cost`).
    pub cost: u16,
    /// The first campaign mission it can be built in (C++ `scenario`, `Scenario`).
    pub scenario: u8,
    /// The houses that may own it, one bit per house number (C++ `ownable`, `Ownable`).
    pub ownable: u16,
    /// The buildings the house must have to build it, one bit per building type number
    /// (C++ `pre`, `Pre`).
    pub pre: u32,
}

/// No infantry.
pub const INFANTRY_NONE: i8 = -1;

impl InfantryType {
    /// Looks up an infantry type by number. `None` for [`INFANTRY_NONE`] or an unknown
    /// number.
    pub fn get(id: i8) -> Option<&'static InfantryType> {
        usize::try_from(id).ok().and_then(|i| INFANTRY.get(i))
    }

    /// Case-insensitive lookup by INI name; the first match wins, and `None` stands for
    /// the C++'s [`INFANTRY_NONE`].
    ///
    /// port: IDATA.CPP InfantryTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static InfantryType> {
        INFANTRY.iter().find(|i| i.name.eq_ignore_ascii_case(name))
    }
}

/// Where a sound effect has other versions.
///
/// port: AUDIO.CPP ContextType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundContext {
    /// Only the one file (C++ `IN_NOVAR`).
    NoVariation,
    /// A `.JUV` version for the juvenile option (C++ `IN_JUV`).
    Juvenile,
    /// Soldiers' replies come in four voices, `.V00` to `.V03` (C++ `IN_VAR`).
    Variation,
    /// A new unit's, in a `.WAV` of its own: one of this many, numbered from
    /// 1, picked anew each time.
    OneOf(u8),
}

/// A sound effect: its file and how it plays.
///
/// port: AUDIO.CPP SoundEffectName[]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundEffect {
    /// The VocType enum name without `VOC_`.
    pub name: &'static str,
    /// The file name without its extension (`.AUD`, or a variation's).
    pub file: &'static str,
    /// How much it matters when too many sounds play at once.
    pub priority: u8,
    pub context: SoundContext,
}

impl SoundEffect {
    /// The sound effect with this VocType name (without `VOC_`).
    pub fn number(name: &str) -> Option<usize> {
        SOUND_EFFECTS.iter().position(|s| s.name == name)
    }

    /// The file to play: soldiers' replies pick one of four voices by
    /// `variation` (the soldier's type number, negated for the other set).
    ///
    /// port: AUDIO.CPP Sound_Effect(VocType, VolType, int, signed short)
    pub fn file_name(&self, variation: i32) -> String {
        if let SoundContext::OneOf(n) = self.context {
            return format!("{}{}.WAV", self.file, variation.rem_euclid(n.into()) + 1);
        }
        let ext = match self.context {
            SoundContext::Variation if variation < 0 => {
                if variation.unsigned_abs() % 2 == 1 {
                    "V00"
                } else {
                    "V02"
                }
            }
            SoundContext::Variation => {
                if variation % 2 == 1 {
                    "V01"
                } else {
                    "V03"
                }
            }
            _ => "AUD",
        };
        format!("{}.{ext}", self.file)
    }
}

/// An announcement by the EVA voice.
///
/// port: AUDIO.CPP Speech[]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speech {
    /// The VoxType enum name without `VOX_`.
    pub name: &'static str,
    /// The file name without its `.AUD`.
    pub file: &'static str,
}

impl Speech {
    /// The announcement with this VoxType name (without `VOX_`).
    pub fn number(name: &str) -> Option<usize> {
        SPEECH.iter().position(|s| s.name == name)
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

    #[test]
    fn building_table_is_indexed_by_struct_number() {
        assert_eq!(BUILDINGS.len(), 65); // STRUCT_COUNT, without the OBSOLETE STRUCT_ROAD
        // port: BDATA.CPP BuildingTypeClass::Width/Height, indexed by BSizeType
        let dims = [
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
        for (i, b) in BUILDINGS.iter().enumerate() {
            assert_eq!(usize::try_from(b.id).unwrap(), i, "{}", b.name);
            assert_eq!((b.width, b.height), dims[usize::from(b.size)], "{}", b.name);
            assert_eq!(b.max_strength, b.strength * 2, "{}", b.name);
            assert!(!b.occupy.is_empty(), "{}", b.name);
            for &o in b.occupy {
                let (x, y) = (o.rem_euclid(64), o.div_euclid(64));
                assert!(
                    (0..i16::from(b.width)).contains(&x) && (0..i16::from(b.height)).contains(&y),
                    "{} occupies {o}",
                    b.name
                );
            }
            // The constructor leaves BSTATE_FULL zeroed; only the refinery sets it.
            assert_eq!(
                b.anims[BSTATE_FULL].count != 0,
                b.name == "PROC",
                "{}",
                b.name
            );
            let default = BuildingAnim {
                start: 0,
                count: 1,
                rate: 0,
            };
            assert_eq!(b.anims[BSTATE_CONSTRUCTION], default, "{}", b.name);
        }
        assert!(BuildingType::get(STRUCT_NONE).is_none());

        let weap = BuildingType::from_name("weap").unwrap();
        assert_eq!(weap.id, 0);
        assert_eq!((weap.size, weap.width, weap.height), (6, 3, 3)); // BSIZE_33
        assert!(weap.is_bibbed && weap.is_factory && weap.is_buildable && !weap.is_wall);
        // 500 if ADVANCED were defined.
        assert_eq!((weap.strength, weap.max_strength), (200, 400));
        assert_eq!(weap.armor, ArmorType::Aluminum);
        assert_eq!(weap.occupy, &[64, 65, 66, 128, 129, 130]); // ListWeap
        assert_eq!(weap.overlap, &[0, 1, 2]); // OListWeap

        let gun = BuildingType::from_name("GUN").unwrap();
        assert_eq!((gun.id, gun.width, gun.height), (5, 1, 1));
        assert!(gun.is_turret_equipped && !gun.is_bibbed);
        assert_eq!((gun.strength, gun.armor), (200, ArmorType::Steel));
        assert!(gun.overlap.is_empty()); // NULL
        let sam = BuildingType::from_name("SAM").unwrap();
        assert!(sam.is_turret_equipped);
        assert_eq!(sam.overlap, &[-64, -63]); // OListSAM reaches into the row above

        let proc = BuildingType::get(7).unwrap();
        assert_eq!(proc.name, "PROC");
        let a = |start, count, rate| BuildingAnim { start, count, rate };
        assert_eq!(
            proc.anims,
            [
                a(0, 1, 0),
                a(0, 6, 4),
                a(12, 7, 4),
                a(6, 6, 4),
                a(19, 5, 4),
                a(24, 6, 4)
            ]
        );
        let obli = BuildingType::from_name("OBLI").unwrap();
        assert_eq!(obli.anims[BSTATE_ACTIVE], a(0, 4, 15)); // OBELISK_ANIMATION_RATE
        assert_eq!(
            BuildingType::from_name("HPAD").unwrap().anims[BSTATE_IDLE],
            a(0, 0, 0)
        );
        // STRUCT_PUMP is ClassV19.
        let pump = BuildingType::get(41).unwrap();
        assert_eq!((pump.name, pump.full_name), ("V19", "TXT_PUMP"));
        assert_eq!(pump.anims[BSTATE_IDLE], a(0, 14, 4));
        let brik = BuildingType::from_name("brik").unwrap();
        assert!(brik.is_wall && brik.id == 62);
        assert!(BuildingType::from_name("ROAD").is_none());
    }

    #[test]
    fn unit_table_is_indexed_by_unit_number() {
        assert_eq!(EA_UNITS, 22); // UNIT_COUNT, without the example mod's nuke tank
        for (i, u) in UNITS.iter().enumerate() {
            assert_eq!(usize::try_from(u.id).unwrap(), i, "{}", u.name);
        }
        assert!(UnitType::get(UNIT_NONE).is_none());
        let htnk = UnitType::get(0).unwrap();
        assert_eq!(
            (htnk.name, htnk.strength, htnk.armor),
            ("HTNK", 600, ArmorType::Steel)
        );
        assert!(htnk.is_turret_equipped && htnk.is_crusher && htnk.is_tracked);
        assert_eq!(htnk.ammo, -1);
        // UNIT_MLRS and UNIT_MSAM swap INI names.
        assert_eq!(UnitType::from_name("msam").unwrap().id, 7);
        let mlrs = UnitType::from_name("MLRS").unwrap();
        assert_eq!((mlrs.id, mlrs.ammo), (12, 2));
        let tric = UnitType::from_name("TRIC").unwrap();
        assert!(tric.is_piece_of_eight && !tric.is_turret_equipped);
        assert_eq!((tric.id, tric.strength), (18, 700));
        assert!(UnitType::from_name("HARV").unwrap().is_harvester);
        assert!(UnitType::from_name("STNK").unwrap().is_cloakable);
        assert!(UnitType::from_name("MHQ").unwrap().is_radar_equipped);
        assert!(UnitType::from_name("VICE").unwrap().is_animating);
        let boat = UnitType::from_name("BOAT").unwrap();
        assert!(boat.is_chunky && boat.turret_offset == 14);
        assert_eq!(UnitType::from_name("BIKE").unwrap().strength, 160); // 90 if ADVANCED
        assert!(UnitType::from_name("NTNK").is_none());
    }

    #[test]
    fn infantry_table_is_indexed_by_infantry_number() {
        assert_eq!(INFANTRY.len(), 20); // INFANTRY_COUNT
        for (i, inf) in INFANTRY.iter().enumerate() {
            assert_eq!(usize::try_from(inf.id).unwrap(), i, "{}", inf.name);
            assert_eq!(inf.do_controls.len(), DO_COUNT, "{}", inf.name);
        }
        assert!(InfantryType::get(INFANTRY_NONE).is_none());
        let e1 = InfantryType::from_name("e1").unwrap();
        assert_eq!(
            (e1.id, e1.strength, e1.ammo, e1.sight_range),
            (0, 50, -1, 1)
        );
        assert!(e1.is_crawling && !e1.is_civilian && !e1.is_female);
        let d = |frame, count, jump| DoInfo { frame, count, jump };
        assert_eq!(e1.do_controls[DO_STAND_READY], d(0, 1, 1));
        assert_eq!(e1.do_controls[DO_FIRE_WEAPON], d(64, 8, 8));
        assert_eq!(e1.do_controls[DO_PLEAD_DEATH], d(0, 1, 1));
        // INFANTRY_E7 (the engineer) is named E6.
        let e6 = InfantryType::get(5).unwrap();
        assert_eq!((e6.name, e6.full_name), ("E6", "TXT_E7"));
        assert_eq!(InfantryType::get(6).unwrap().name, "RMBO");
        let c3 = InfantryType::from_name("C3").unwrap();
        assert!(c3.is_female && c3.is_civilian);
        let chan = InfantryType::get(19).unwrap();
        assert_eq!((chan.name, chan.ammo), ("CHAN", 10));
        assert!(InfantryType::from_name("E7").is_none());
    }
}

/// One step along a track: where the vehicle's centre is, relative to the cell
/// it is heading for, and which way it faces.
///
/// port: DRIVE.H DriveClass::TrackType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackStep {
    /// A COORDINATE (y in the high word, x in the low, each signed). 0 ends
    /// the track, except as the first step.
    pub offset: u32,
    pub facing: u8,
}

/// A track's steps, and the step indexes it acts on.
///
/// port: DRIVE.H DriveClass::RawTrackType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawTrack {
    pub steps: &'static [TrackStep],
    /// Where a vehicle may switch to a turning track for its next move, or -1.
    pub jump: i32,
    /// Where a vehicle joins this track when switching onto it (plus one), or 0.
    pub entry: i32,
    /// The step at which the vehicle counts as entering the next cell, or -1.
    pub cell: i32,
}

/// How to drive from one path facing to the next: which raw track, mirrored
/// how.
///
/// port: DRIVE.H DriveClass::TurnTrackType
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnTrack {
    /// The raw track (1-based), or 0 when the turn is too sharp to drive.
    pub track: i8,
    /// The raw track to use from a standstill (1-based).
    pub start_track: i8,
    /// The facing at the end of the track.
    pub facing: u8,
    /// [`TRACK_TRANSPOSE`], [`TRACK_FLIP_X`], [`TRACK_FLIP_Y`] and
    /// [`TRACK_DOUBLE`].
    pub flag: u8,
}

/// Swap the track's x and y (C++ `F_T`).
pub const TRACK_TRANSPOSE: u8 = 0x01;
/// Negate x (C++ `F_X`).
pub const TRACK_FLIP_X: u8 = 0x02;
/// Negate y (C++ `F_Y`).
pub const TRACK_FLIP_Y: u8 = 0x04;
/// The track covers two path steps (C++ `F_D`).
pub const TRACK_DOUBLE: u8 = 0x08;

/// An animation type: an explosion, fire, smoke, the move flash, ...
///
/// port: TYPE.H AnimTypeClass
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimTypeInfo {
    /// The AnimType number.
    pub id: i8,
    /// The shape file's name (C++ `name`, member `IniName`).
    pub name: &'static str,
    /// The frame that covers the most ground, when craters and scorch marks are
    /// left (C++ `Biggest`).
    pub biggest: i16,
    /// The frame rate follows the game speed (C++ `IsNormalized`).
    pub is_normalized: bool,
    /// Leaves a scorch mark (C++ `IsScorcher`).
    pub is_scorcher: bool,
    /// Leaves a crater (C++ `IsCraterForming`).
    pub is_crater_forming: bool,
    /// Sticks to a gunboat in its cell (C++ `IsSticky`).
    pub is_sticky: bool,
    /// Drawn in the ground layer rather than the air (C++ `IsGroundLayer`).
    pub is_ground_layer: bool,
    /// A flame thrower's flame (C++ `IsFlameThrower`).
    pub is_flame_thrower: bool,
    /// Damage per tick to the object it is attached to, in 1/256ths (C++
    /// `Damage`).
    pub damage: u16,
    /// Ticks between frames (C++ `Delay`).
    pub delay: u8,
    /// First frame (C++ `Start`).
    pub start: i16,
    /// Frame a loop restarts at (C++ `LoopStart`).
    pub loop_start: i16,
    /// Frame a loop ends at; -1 means the last (C++ `LoopEnd`).
    pub loop_end: i16,
    /// Number of frames; -1 means as many as the shape file has (C++
    /// `Stages`).
    pub stages: i16,
    /// Times it plays; -1 forever (C++ `Loops`).
    pub loops: i8,
    /// The VocType sound name without `VOC_`, played as it starts (C++
    /// `Sound`); `NONE` for silence.
    pub sound: &'static str,
    /// The animation that follows it, or [`ANIM_NONE`] (C++ `ChainTo`).
    pub chain_to: i8,
    /// C++ `VirtualStages` (the Remaster's high-resolution stand-ins).
    pub virtual_stages: i16,
    /// C++ `VirtualAnim`.
    pub virtual_anim: i8,
}

/// No animation.
pub const ANIM_NONE: i8 = -1;

impl AnimTypeInfo {
    /// Looks up an animation type by number. `None` for [`ANIM_NONE`] or an
    /// unknown number.
    pub fn get(id: i8) -> Option<&'static AnimTypeInfo> {
        usize::try_from(id).ok().and_then(|i| ANIMS.get(i))
    }

    /// The first animation type with this shape name.
    pub fn from_name(name: &str) -> Option<&'static AnimTypeInfo> {
        ANIMS.iter().find(|a| a.name.eq_ignore_ascii_case(name))
    }
}
