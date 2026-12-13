//! The whole simulation state, loading a scenario into it, and the game tick.
//!
//! The original keeps this state in globals: the `Map`, the object heaps
//! (`Units`, `Infantry`, ...), the random generators and the `Frame` counter.
//! [`World`] holds the same pieces, so one game is one value. Running a game the
//! same way twice gives the same state, tick for tick, and the oracle
//! (tools/oracle) checks that state against the real game.

use td_data::Theater;
use td_formats::Profile;

use crate::aircraft::Aircraft;
use crate::anim::Anim;
use crate::building::{self, Building};
use crate::bullet::Bullet;
use crate::command::{Command, Event};
use crate::coord::Coordinate;
use crate::heap::Heap;
use crate::house::House;
use crate::infantry::{self, Infantry};
use crate::layer::{Layer, ObjectRef};
use crate::map::{
    Cell, MAP_CELL_TOTAL, MapBounds, MapError, TemplateArt, overpass, read_binary, theater_from_ini,
};
use crate::mission::Countdown;
use crate::overlay::{self, OverlayError};
use crate::random::{CrtRand, SimRandom};
use crate::scenario::ScenarioInfo;
use crate::smudge;
use crate::terrain::{self, TerrainObject};
use crate::unit::{self, Unit};

/// Heap sizes.
///
/// port: DEFINES.H UNIT_MAX, INFANTRY_MAX, BUILDING_MAX, TERRAIN_MAX, AIRCRAFT_MAX
pub const UNIT_MAX: usize = 500;
pub const INFANTRY_MAX: usize = 500;
pub const BUILDING_MAX: usize = 500;
pub const TERRAIN_MAX: usize = 500;
pub const AIRCRAFT_MAX: usize = 100;
/// port: DEFINES.H ANIM_MAX
pub const ANIM_MAX: usize = 200;
/// port: DEFINES.H BULLET_MAX
pub const BULLET_MAX: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Map(#[from] MapError),
    #[error("the map file is short ({0} bytes)")]
    ShortMap(usize),
    #[error(transparent)]
    Overlay(#[from] OverlayError),
    #[error("maps without a .BIN file must be all clear: the [TEMPLATE] section isn't ported")]
    Templates,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct World {
    #[serde(with = "crate::save::boxed_array")]
    pub cells: Box<[Cell; MAP_CELL_TOTAL]>,
    pub bounds: MapBounds,
    pub theater: Theater,
    /// The scenario checksum (C++ `ScenarioCRC`).
    pub crc: u32,
    pub scenario: ScenarioInfo,
    pub terrains: Heap<TerrainObject>,
    pub units: Heap<Unit>,
    pub infantry: Heap<Infantry>,
    pub buildings: Heap<Building>,
    pub aircraft: Heap<Aircraft>,
    pub anims: Heap<Anim>,
    pub bullets: Heap<Bullet>,
    /// Objects an explosion has listed but not yet damaged; an explosion
    /// set off meanwhile (a soldier blowing up) passes them over (C++
    /// `ObjectClass::IsToDamage`).
    pub(crate) to_damage: Vec<ObjectRef>,
    /// Each house's allies, one bit per house (C++ `HouseClass::Allies`).
    pub allies: [u16; House::ALL.len()],
    /// Each house's power output and use (C++ `HouseClass::Power`, `Drain`).
    pub power: [i32; House::ALL.len()],
    pub drain: [i32; House::ALL.len()],
    /// Each house's money, besides its stored Tiberium (C++
    /// `HouseClass::Credits`).
    pub credits: [i32; House::ALL.len()],
    /// Each house's timer for damage when short of power (C++
    /// `HouseClass::DamageTime`).
    pub damage_time: [Countdown; House::ALL.len()],
    /// Each house's stored Tiberium, in credits (C++ `HouseClass::Tiberium`).
    pub tiberium: [i32; House::ALL.len()],
    /// How much Tiberium each house can store (C++ `Capacity`).
    pub capacity: [i32; House::ALL.len()],
    /// Credits each house has made from Tiberium (C++ `HarvestedCredits`).
    pub harvested_credits: [i32; House::ALL.len()],
    /// Each house's money at the start, with any carried over from the last
    /// mission (C++ `InitialCredits`).
    pub initial_credits: [i32; House::ALL.len()],
    /// The kinds of building each house had at its last turn, one bit per
    /// type (C++ `BScan`), and the kinds found this turn (`NewBScan`).
    pub bscan: [u64; House::ALL.len()],
    pub new_bscan: [u64; House::ALL.len()],
    /// Each house's script state: winning and losing, alerts, losses and
    /// object scans.
    pub houses: [crate::house::HouseState; House::ALL.len()],
    /// Each house's threat map (C++ `HouseClass::Regions`); see
    /// [`crate::threat`].
    #[serde(with = "crate::save::arrays")]
    pub regions: Vec<[i32; crate::threat::MAP_TOTAL_REGIONS]>,
    /// The scenario's team types (C++ `TeamTypes`).
    pub team_types: Heap<crate::team::TeamType>,
    /// The teams under way (C++ `Teams`).
    pub teams: Heap<crate::team::Team>,
    /// The scenario's triggers (C++ `Triggers`).
    pub triggers: Heap<crate::trigger::Trigger>,
    /// What the houses are building, in the order the factories were made
    /// (C++ `Factories`).
    pub factories: Heap<crate::factory::Factory>,
    /// The player's sidebar: what they can build.
    pub sidebar: crate::sidebar::Sidebar,
    /// The computer's base plan (C++ `Base`).
    pub base: Vec<crate::base::BaseNode>,
    /// The triggers each house's turn springs, in order (C++
    /// `HouseTriggers`).
    pub house_triggers: [Vec<usize>; House::ALL.len()],
    /// The trigger each cell holds (C++ `CellTriggers`); see
    /// [`Cell::is_trigger`].
    pub cell_triggers: Vec<Option<usize>>,
    /// The scenario's numbered cells, -1 for none (C++ `Waypoint`).
    pub waypoints: [i32; crate::trigger::WAYPT_COUNT],
    /// Ticks until the houses' "all destroyed" triggers may spring: a
    /// house with nothing at the start doesn't lose at once (C++
    /// `EndCountDown`).
    pub end_count_down: i32,
    /// Set once the game is over: whether the player won. Ticking stops.
    pub game_over: Option<bool>,
    /// Whether the last building destroyed was the temple, by the ion
    /// cannon: GDI's finale then plays the other movie (C++ `TempleIoned`,
    /// a global the original keeps from one mission to the next).
    pub temple_ioned: bool,
    /// The map's slow scan for Tiberium to grow and spread.
    pub tiberium_scan: crate::tiberium::TiberiumScan,
    /// Set while things happen as if the scenario were loading: placing
    /// regardless of what is there, a refinery taking a harvester it would
    /// otherwise turn away (C++ `ScenarioInit`, a counter).
    pub(crate) scenario_init: u32,
    /// Set while a harvester goes into a refinery: those letting go of it
    /// keep it as the place to return to (C++ `SpecialFlag`).
    pub(crate) special_flag: bool,
    /// Set while a refinery clears its doorway: everyone in the cell gets
    /// out of the way, the player's too (C++ `Special.IsScatter`).
    pub(crate) special_is_scatter: bool,
    /// Each animation type's frame count, its art's where the table leaves it
    /// to the art (C++ `AnimTypeClass::Stages`, filled in from
    /// `Get_Build_Frame_Count`).
    pub anim_stages: Vec<i16>,
    /// Each terrain type's frame count, from its art (-1 without it); a
    /// crumbling tree goes at its last.
    pub terrain_frames: Vec<i16>,
    /// Each building type's going-up animation, which follows its art
    /// (C++ `Anims[BSTATE_CONSTRUCTION]`, as BuildingTypeClass::One_Time
    /// sets it).
    pub buildup_anims: Vec<td_data::BuildingAnim>,
    /// Which building types have going-up art (C++ `Get_Buildup_Data`):
    /// only they can be sold.
    pub buildup_art: Vec<bool>,
    /// The ground layer (C++ `Map.Layer[LAYER_GROUND]`): draw order, and the order
    /// objects are listed in the digest.
    pub layer: Layer,
    /// The air layer (C++ `Map.Layer[LAYER_AIR]`): animations above the ground,
    /// in the order they were made. Only the ground layer is sorted.
    pub air_layer: Vec<ObjectRef>,
    /// The top layer (C++ `Map.Layer[LAYER_TOP]`): projectiles, in the order
    /// they were fired.
    pub top_layer: Vec<ObjectRef>,
    /// Every object that thinks, in the order it was placed (C++ `Logic`).
    pub logic: Vec<ObjectRef>,
    /// The player's selected objects, in the order selected (C++
    /// `CurrentObject`).
    pub selection: Vec<ObjectRef>,
    /// Flares in the air: an extra, see [`crate::flare`].
    #[serde(default)]
    pub flares: Vec<crate::flare::Flare>,
    /// Whoever is at the screen only watches, and is shown everything. It
    /// changes nothing for the sides (see [`crate::fog`]).
    #[serde(default)]
    pub is_watched: bool,
    /// The options beyond the original's (see [`crate::fog`]).
    #[serde(default)]
    pub rules: crate::fog::Rules,
    /// With fog of war, what the player's side sees now.
    #[serde(default)]
    pub sight: crate::fog::Sight,
    /// With fog of war: the computer's side's shots in the last moments,
    /// which give the shooters away (see `fog`).
    #[serde(default)]
    pub flashes: Vec<crate::fog::Flash>,
    /// With fog of war: the player's side firing at where their targets
    /// were last seen.
    #[serde(default)]
    pub blind: Vec<crate::fog::BlindFire>,
    /// With fog of war: what the player's side sees now only by its flash.
    #[serde(default)]
    pub glimpsed: Vec<ObjectRef>,
    /// What the player's side sees now only through thermal sights (a part
    /// of `sight`).
    #[serde(default)]
    pub thermal: crate::fog::Sight,
    /// With fog of war and long sight: what the computer's side sees now.
    #[serde(default)]
    pub foe_sight: crate::fog::Sight,
    /// The player's things that the computer's side sees by the flash of
    /// their shots.
    #[serde(default)]
    pub foe_glimpsed: Vec<ObjectRef>,
    /// Whether selecting an object plays a voice reply (C++ `AllowVoice`).
    pub allow_voice: bool,
    /// The player holds Ctrl (force fire) while a click, or the cursor, is
    /// worked out; the original reads the keyboard there.
    #[serde(skip)]
    pub(crate) force_fire: bool,
    /// The sounds heard since the player's ears last asked (see
    /// [`crate::sound`]); never read by the game.
    pub sounds: Vec<crate::sound::Sound>,
    /// Whether something answered the player's orders this tick.
    pub(crate) replied: bool,
    /// The first reply this tick that the DLL leaves silent.
    pub(crate) quiet_reply: Option<crate::sound::Sound>,
    /// The random number behind replies the DLL leaves silent; never read
    /// by the game.
    pub(crate) sound_random: u32,
    /// Orders given and not yet carried out, with the frame each was given on
    /// (C++ `OutList`).
    pub out_list: Vec<(u32, Event)>,
    /// The C runtime `rand()`, behind `Random_Pick`.
    pub rand: CrtRand,
    /// The `Sim_Random` table, behind `Sim_Random_Pick`.
    pub sim_random: SimRandom,
    /// The Westwood library's `Random()` (the blossom tree's spores).
    pub ww_random: crate::random::WwRandom,
    /// Game ticks completed (C++ `Frame`).
    pub frame: u32,
    /// The game speed option, 0 (fastest) to 7: it paces some animations (C++
    /// `Options.GameSpeed`). The Remaster's DLL reads it from CONQUER.INI, which
    /// ships with 3.
    pub game_speed: u8,
    /// The DLL skips the object and house logic on a single-player game's first
    /// update (DLLInterface.cpp CNC_Advance_Instance, `FirstUpdate`).
    first_update: bool,
}

impl World {
    /// An empty map: no terrain, no objects. `seed` is the C runtime `rand()`'s
    /// starting state, which is 1 in a single-player game (see [`crate::random`]).
    pub fn new(scenario: ScenarioInfo, bounds: MapBounds, theater: Theater, seed: u32) -> Self {
        Self {
            cells: Box::new([Cell::default(); MAP_CELL_TOTAL]),
            bounds,
            theater,
            crc: 0,
            scenario,
            terrains: Heap::new(TERRAIN_MAX),
            units: Heap::new(UNIT_MAX),
            infantry: Heap::new(INFANTRY_MAX),
            buildings: Heap::new(BUILDING_MAX),
            aircraft: Heap::new(AIRCRAFT_MAX),
            anims: Heap::new(ANIM_MAX),
            bullets: Heap::new(BULLET_MAX),
            to_damage: Vec::new(),
            allies: House::ALL.map(House::bit),
            power: [0; House::ALL.len()],
            drain: [0; House::ALL.len()],
            credits: [0; House::ALL.len()],
            damage_time: [Countdown::new(0, crate::logic::TICKS_PER_SECOND * 60); House::ALL.len()],
            tiberium: [0; House::ALL.len()],
            capacity: [0; House::ALL.len()],
            harvested_credits: [0; House::ALL.len()],
            initial_credits: [0; House::ALL.len()],
            bscan: [0; House::ALL.len()],
            new_bscan: [0; House::ALL.len()],
            houses: std::array::from_fn(|_| crate::house::HouseState::default()),
            regions: vec![[0; crate::threat::MAP_TOTAL_REGIONS]; House::ALL.len()],
            team_types: Heap::new(crate::team::TEAMTYPE_MAX),
            teams: Heap::new(crate::team::TEAM_MAX),
            triggers: Heap::new(crate::trigger::TRIGGER_MAX),
            factories: Heap::new(crate::factory::FACTORY_MAX),
            sidebar: crate::sidebar::Sidebar::default(),
            base: Vec::new(),
            house_triggers: std::array::from_fn(|_| Vec::new()),
            cell_triggers: vec![None; MAP_CELL_TOTAL],
            waypoints: [-1; crate::trigger::WAYPT_COUNT],
            end_count_down: crate::logic::TICKS_PER_SECOND * 30,
            game_over: None,
            temple_ioned: false,
            tiberium_scan: crate::tiberium::TiberiumScan::default(),
            scenario_init: 0,
            special_flag: false,
            special_is_scatter: false,
            anim_stages: td_data::ANIMS.iter().map(|a| a.stages).collect(),
            terrain_frames: vec![-1; td_data::TERRAINS.len()],
            buildup_anims: td_data::BUILDINGS
                .iter()
                .map(|b| b.anims[td_data::BSTATE_CONSTRUCTION])
                .collect(),
            buildup_art: vec![false; td_data::BUILDINGS.len()],
            layer: Layer::new(),
            air_layer: Vec::new(),
            top_layer: Vec::new(),
            logic: Vec::new(),
            selection: Vec::new(),
            flares: Vec::new(),
            is_watched: false,
            rules: scenario.rules,
            sight: crate::fog::Sight::default(),
            flashes: Vec::new(),
            blind: Vec::new(),
            glimpsed: Vec::new(),
            thermal: Default::default(),
            foe_sight: Default::default(),
            foe_glimpsed: Vec::new(),
            allow_voice: true,
            force_fire: false,
            sounds: Vec::new(),
            replied: false,
            quiet_reply: None,
            sound_random: 1,
            out_list: Vec::new(),
            rand: CrtRand::new(seed),
            sim_random: SimRandom::new(),
            ww_random: crate::random::WwRandom::default(),
            frame: 0,
            game_speed: 3,
            first_update: true,
        }
    }

    /// Loads scenario `name` from its INI and map (`.BIN`) files. `art` answers
    /// which template icons exist in the theater. Without a map file the ground is
    /// all clear, as for the purpose-made test scenarios. `custom` for a map
    /// loaded from a file rather than the campaign (it sets the build level,
    /// and leaves the sidebar to fill on the first tick).
    ///
    /// Not ported yet: the base list and the `[AIRCRAFT]` section (no
    /// campaign scenario has one).
    ///
    /// port: INI.CPP Read_Scenario_Ini (the map and object steps, in its
    /// order), SCENARIO.CPP Read_Scenario (Fill_In_Data)
    pub fn load(
        name: &str,
        ini: &Profile,
        bin: Option<&[u8]>,
        art: &impl TemplateArt,
        seed: u32,
        custom: bool,
    ) -> Result<Self, LoadError> {
        let scenario = if custom {
            ScenarioInfo::new_custom(name, ini)
        } else {
            ScenarioInfo::new(name, ini)
        };
        let mut world = Self::new(
            scenario,
            MapBounds::from_ini(ini),
            theater_from_ini(ini),
            seed,
        );
        match bin {
            Some(bin) => {
                if !read_binary(bin, &mut world.cells, &mut world.crc, art)? {
                    return Err(LoadError::ShortMap(bin.len()));
                }
            }
            // Read_Binary fails, and TemplateClass::Read_INI reads [TEMPLATE].
            None if !ini.entries("TEMPLATE").is_empty() => return Err(LoadError::Templates),
            None => {}
        }
        crate::team::read_ini(ini, &mut world);
        world.allies = crate::house::read_allies(ini);
        world.credits = crate::house::read_credits(ini);
        world.initial_credits = world.credits;
        for house in House::ALL {
            world.houses[house as usize].max_unit = crate::house::read_max_unit(ini, house);
            world.houses[house as usize].max_building = crate::house::read_max_building(ini, house);
        }
        for (house, edge) in crate::reinf::read_edges(ini).into_iter().enumerate() {
            world.houses[house].edge = edge;
        }
        crate::trigger::read_ini(ini, &mut world);
        crate::trigger::read_waypoints(ini, &mut world);
        crate::trigger::read_cell_triggers(ini, &mut world);
        terrain::read_ini(ini, &mut world);
        unit::read_ini(ini, &mut world);
        crate::fly::read_ini(ini, &mut world);
        infantry::read_ini(ini, &mut world);
        // (The whole load runs under ScenarioInit; only buildings, whose
        // reveal notes a house's newest building outside it, need telling.)
        world.scenario_init += 1;
        building::read_ini(ini, &mut world);
        world.scenario_init -= 1;
        world.base = crate::base::read_ini(ini);
        overlay::read_ini(ini, &mut world.cells, false)?;
        // AnimTypeClass::Stages of -1 means the art's frame count.
        for (id, stages) in world.anim_stages.iter_mut().enumerate() {
            if *stages == -1 {
                *stages = art.anim_frames(id as i8).map_or(-1, |n| n as i16);
            }
        }
        for (id, frames) in world.terrain_frames.iter_mut().enumerate() {
            *frames = art.terrain_frames(id as i8).map_or(-1, |n| n as i16);
        }
        // port: BDATA.CPP BuildingTypeClass::One_Time (BuildupData)
        for (id, anim) in world.buildup_anims.iter_mut().enumerate() {
            if let Some(count) = art.buildup_frames(id as i8) {
                world.buildup_art[id] = true;
                let count = count as i16;
                let rate = if count != 0 {
                    5 * crate::logic::TICKS_PER_SECOND as i16 / count
                } else {
                    1
                };
                *anim = td_data::BuildingAnim {
                    start: 0,
                    count,
                    rate,
                };
            }
        }
        smudge::read_ini(ini, &world.bounds, &mut world.cells);
        overpass(&mut world.cells, &world.bounds, &mut world.rand);
        crate::trigger::remaster_fixups(&mut world);
        // Read_Scenario fills in the sidebar quietly; the DLL's start from a
        // file (CNC_Start_Custom_Instance) reads the INI alone, so a custom
        // map's sidebar fills on the player's first turn, announced.
        if !custom {
            world.fill_in_data();
        }
        Ok(world)
    }

    /// The roll every new vehicle, soldier and building makes in its constructor:
    /// whether it is a "lemon". No house has a lemon chance, so it is never one, but
    /// the roll still advances `rand()`.
    ///
    /// port: TECHNO.CPP TechnoClass::TechnoClass (`Random_Pick(0, 255) < Lemon`)
    pub fn roll_lemon(&mut self, house: House) -> bool {
        self.rand.irandom(0, 255) < house.lemon()
    }

    /// Map.Layer[LAYER_GROUND].Sort(): one bubble pass, not a full sort.
    ///
    /// port: LAYER.CPP LayerClass::Sort
    pub(crate) fn sort_ground_layer(&mut self) {
        let mut layer = std::mem::take(&mut self.layer);
        layer.sort_pass(|object| self.sort_y(object));
        self.layer = layer;
    }

    /// The coordinate `object` sorts by in its layer, as it is now.
    ///
    /// port: OBJECT.H ObjectClass::operator< (each class's Sort_Y)
    pub fn sort_y(&self, object: ObjectRef) -> Coordinate {
        match object {
            ObjectRef::Terrain(i) => self.terrains[i].sort_y(),
            ObjectRef::Unit(i) => self.units[i].sort_y(),
            // A soldier getting out of a vehicle sorts a cell lower.
            // port: FOOT.CPP FootClass::Sort_Y
            ObjectRef::Infantry(i) => {
                let soldier = &self.infantry[i];
                if soldier.foot.is_unloading
                    || (soldier.is_tethered && matches!(soldier.radio, Some(ObjectRef::Unit(_))))
                {
                    crate::coord::coord_add(soldier.coord, 0x0100_0000)
                } else {
                    soldier.sort_y()
                }
            }
            ObjectRef::Building(i) => self.buildings[i].sort_y(),
            ObjectRef::Aircraft(i) => self.aircraft[i].sort_y(),
            ObjectRef::Anim(i) => self.anim_sort_y(i),
            ObjectRef::Bullet(i) => self.bullets[i].coord,
        }
    }

    /// Puts an object into the ground layer, before the first object that
    /// sorts after it where they all stand now.
    ///
    /// port: LAYER.CPP LayerClass::Sorted_Add
    pub(crate) fn layer_add(&mut self, object: ObjectRef) {
        let sort_y = self.sort_y(object);
        let mut layer = std::mem::take(&mut self.layer);
        layer.sorted_add_live(sort_y, object, |o| self.sort_y(o));
        self.layer = layer;
    }

    /// Advances the game one tick, in the single-player order of the Remastered
    /// DLL's main loop.
    ///
    /// Once the game is won or lost ([`World::game_over`]) the frame no
    /// longer advances, and ticking does nothing.
    ///
    /// Not ported yet: parts of the logic step (see [`crate::logic`]), some
    /// player commands, and the map's overlapper cleanup.
    ///
    /// port: DLLInterface.cpp CNC_Advance_Instance (GAME_NORMAL), LOGIC.CPP
    /// LogicClass::AI
    pub fn tick(&mut self, commands: &[Command]) {
        // Once won or lost, the game stands still.
        if self.game_over.is_some() {
            return;
        }
        for &command in commands {
            self.command(command);
        }
        // Map.Input: the sidebar's turn.
        self.sidebar_ai();
        self.end_of_orders();

        self.sort_ground_layer();

        if !self.first_update {
            self.logic_ai();
        }
        self.flare_ai();
        self.refresh_sight();
        self.blind_fire_ai();
        self.look_for_worse();
        self.march_ai();
        self.standing_ai();
        self.first_update = false;

        // Queue_AI: the orders given before this tick.
        self.queue_ai();

        if self.end_count_down > 0 {
            self.end_count_down -= 1;
        }
        // A win or loss ends the game before the frame counts.
        // The classic game's Do_Win and Do_Lose cut the announcer short to
        // say so (the DLL leaves that to its client).
        if let Some(won) = self.game_over {
            self.sounds.push(crate::sound::Sound::StopSpeaking);
            self.speak(if won { "ACCOMPLISHED" } else { "FAIL" });
            return;
        }
        self.frame += 1;
    }

    /// Every object on the map in draw order: the ground layer, then the air
    /// and top layers.
    pub fn objects(&self) -> impl Iterator<Item = ObjectRef> + '_ {
        self.layer
            .iter()
            .map(|entry| entry.object)
            .chain(self.air_layer.iter().copied())
            .chain(self.top_layer.iter().copied())
    }

    /// The trees in ground-layer order.
    pub fn terrains_in_layer_order(&self) -> impl Iterator<Item = &TerrainObject> {
        self.layer.iter().filter_map(|e| match e.object {
            ObjectRef::Terrain(i) => Some(&self.terrains[i]),
            _ => None,
        })
    }
}

#[cfg(test)]
impl World {
    /// An empty temperate map with a one-cell border, for loader tests.
    pub(crate) fn for_tests(theater: Theater) -> Self {
        Self::for_scenario("SCG01EA", &Profile::new(b""), theater)
    }

    /// An empty map for scenario `name`, whose INI may name the player's house.
    pub(crate) fn for_scenario(name: &str, ini: &Profile, theater: Theater) -> Self {
        let bounds = MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        Self::new(ScenarioInfo::new(name, ini), bounds, theater, 1)
    }
}

impl World {
    /// Whether `house` counts `other` as a friend.
    ///
    /// port: HOUSE.CPP HouseClass::Is_Ally
    pub fn is_ally(&self, house: House, other: Option<House>) -> bool {
        other.is_some_and(|o| self.allies[house as usize] & o.bit() != 0)
    }

    /// How much of what the house uses its power plants cover, as a fixed
    /// fraction (0x100 when there's enough, and with no power at all 0).
    ///
    /// port: HOUSE.CPP HouseClass::Power_Fraction
    pub fn power_fraction(&self, house: House) -> i32 {
        let (power, drain) = (self.power[house as usize], self.drain[house as usize]);
        if power == 0 {
            0
        } else if drain == 0 {
            0x100
        } else {
            crate::fixed::cardinal_to_fixed(drain as u32, power as u32) as i32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_new_techno_rolls_rand_once() {
        let ini = Profile::new(
            b"[UNITS]\r\n0=GoodGuy,MCV,256,1000,0,Guard,None\r\n\
              [INFANTRY]\r\n0=BadGuy,E1,256,1200,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,GUN,256,1400,0,None\r\n",
        );
        let mut world = World::for_tests(Theater::Temperate);
        unit::read_ini(&ini, &mut world);
        crate::fly::read_ini(&ini, &mut world);
        infantry::read_ini(&ini, &mut world);
        building::read_ini(&ini, &mut world);
        assert_eq!(world.rand.calls(), 3);
        assert_eq!(world.layer.len(), 3);
    }

    #[test]
    fn the_first_tick_skips_the_logic() {
        let mut world = World::for_tests(Theater::Temperate);
        world.tick(&[]);
        world.tick(&[]);
        assert_eq!(world.frame, 2);
        assert!(!world.first_update);
    }
}
