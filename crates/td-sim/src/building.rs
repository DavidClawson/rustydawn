//! Buildings: placement from a scenario's `[STRUCTURES]` section, with their bibs
//! (the concrete aprons drawn as smudges).
//!
//! How buildings fight, and are destroyed, is in [`crate::defense`].
//!
//! port: BUILDING.CPP BuildingClass, BDATA.CPP BuildingTypeClass (placement)

use td_data::{BSTATE_CONSTRUCTION, BSTATE_IDLE, BuildingType, OverlayType, SmudgeType};
use td_formats::{Profile, atoi, strtok};

use crate::combat::Arms;
use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, xy_coord};
use crate::dir::{Dir, Facing};
use crate::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_W, MapBounds};
use crate::mission::{Countdown, Mission, Missions};
use crate::stage::Stage;
use crate::target::Target;
use crate::world::{BUILDING_MAX, World};
use crate::{overlay, smudge};

/// Offset from a building's top-left corner to its centre, by size.
///
/// port: BUILDING.CPP BuildingClass::CenterOffset
pub const CENTER_OFFSET: [Coordinate; 9] = [
    0x0080_0080,
    0x0080_00FF,
    0x00FF_0080,
    0x00FF_00FF,
    0x0180_00FF,
    0x00FF_0180,
    0x0180_0180,
    0x00FF_0200,
    0x0280_0280,
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Building {
    pub btype: i8,
    pub house: House,
    /// The top-left corner of its top-left cell.
    pub coord: Coordinate,
    /// Which way it faces; only turrets and SAM sites turn, and draw it (C++
    /// `PrimaryFacing`).
    pub facing: Facing,
    pub strength: i16,
    /// Where what it makes is sent (not in the original: see
    /// [`crate::standing`]).
    #[serde(default)]
    pub rally: Option<CellNumber>,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house (C++
    /// `IsDiscoveredByPlayerMask`).
    pub discovered: u16,
    pub missions: Missions,
    /// Which animation it is playing (a `BSTATE_*` number), `None` before the
    /// first (C++ `BState`).
    pub bstate: Option<usize>,
    /// The animation to switch to at the end of this tick's logic (C++
    /// `QueueBState`).
    pub queued_bstate: Option<usize>,
    /// The animation's frame, which is also the frame drawn.
    pub stage: Stage,
    /// Free to start a queued mission (C++ `IsReadyToCommence`).
    pub ready_to_commence: bool,
    /// The object it is in radio contact with (C++ `RadioClass::Radio`): a helipad's
    /// aircraft.
    pub radio: Option<ObjectRef>,
    /// What it means to fire at (C++ `TarCom`).
    pub tar_com: Option<Target>,
    pub arms: Arms,
    /// The strength its power output was last worked out for (C++
    /// `LastStrength`); 0 until its first turn.
    pub last_strength: i16,
    /// The obelisk's charge (C++ `IsCharging`, `IsCharged`).
    pub is_charging: bool,
    pub is_charged: bool,
    /// Once destroyed, the frames until the rubble is left (C++ `CountDown`).
    pub count_down: Countdown,
    /// Held to its radio contact while it docks (C++ `IsTethered`).
    pub is_tethered: bool,
    /// What is inside: a refinery's harvester, unloading (C++ `CargoClass`;
    /// the first is `Attached_Object`).
    pub cargo: Vec<ObjectRef>,
    /// The scenario trigger attached to it (C++ `ObjectClass::Trigger`).
    pub trigger: Option<usize>,
    /// Off the map: made by a factory and not yet placed (C++ `IsInLimbo`).
    pub is_in_limbo: bool,
    /// Not in the original: with fog of war, the player has seen this
    /// (another side's) building, so it stays drawn where they saw it.
    #[serde(default)]
    pub fog_seen: bool,
    /// The weapons factory's door (C++ DoorClass).
    pub door: crate::aircraft::Door,
    /// What it is building, as a factory (C++ `Factory`).
    pub factory: Option<usize>,
    /// Holds back letting out a finished item that had nowhere to go (C++
    /// `PlacementDelay`).
    pub placement_delay: Countdown,
    /// Being repaired, a step every 15 frames while the money lasts (C++
    /// `IsRepairing`).
    pub is_repairing: bool,
    /// The repair wrench, blinking on and off with each step (C++
    /// `IsWrenchVisible`).
    pub is_wrench_visible: bool,
    /// Sold, its crew already out: nobody runs out of it if it is destroyed
    /// now (C++ `IsSurvivorless`).
    pub is_survivorless: bool,
    /// Captured, or another side's kind of building from the start: fewer
    /// of its crew run out, and no engineer (C++ `IsCaptured`).
    pub is_captured: bool,
    /// The side whose things it makes, which a capture doesn't change: a
    /// captured Hand of Nod trains Nod's soldiers (C++ `ActLike`).
    pub act_like: House,
}

impl Building {
    /// A new building of `class`, facing `facing`, not yet placed.
    ///
    /// port: BUILDING.CPP BuildingClass::BuildingClass, TECHNO.CPP
    /// TechnoClass::TechnoClass (buildings have unlimited ammunition)
    pub fn new(
        class: &BuildingType,
        house: House,
        coord: Coordinate,
        facing: Dir,
        frame: u32,
    ) -> Self {
        Self {
            next: None,
            discovered: 0,
            radio: None,
            missions: Missions::new(frame),
            bstate: None,
            queued_bstate: None,
            stage: Stage::default(),
            ready_to_commence: false,
            btype: class.id,
            house,
            coord,
            facing: Facing::new(facing),
            strength: class.max_strength as i16,
            rally: None,
            tar_com: None,
            arms: Arms::new(-1, class.is_two_shooter),
            last_strength: 0,
            is_charging: false,
            is_charged: false,
            count_down: Countdown::new(frame, 0),
            is_tethered: false,
            cargo: Vec::new(),
            trigger: None,
            is_in_limbo: false,
            fog_seen: false,
            door: crate::aircraft::Door::default(),
            factory: None,
            placement_delay: Countdown::new(frame, 0),
            is_repairing: false,
            is_wrench_visible: false,
            is_survivorless: false,
            is_captured: false,
            act_like: house,
        }
    }
}

impl Building {
    /// The power it makes at its last-noted strength.
    ///
    /// port: BUILDING.CPP BuildingClass::Power_Output
    pub fn power_output(&self) -> i32 {
        let class = self.class();
        if class.power == 0 {
            return 0;
        }
        let ratio = cardinal_to_fixed(u32::from(class.max_strength), self.last_strength as u32);
        fixed_to_cardinal(class.power as u32, ratio) as i32
    }

    pub fn class(&self) -> &'static BuildingType {
        BuildingType::get(self.btype).expect("buildings are built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// port: BUILDING.CPP BuildingClass::Center_Coord
    pub fn center_coord(&self) -> Coordinate {
        coord_add(self.coord, CENTER_OFFSET[usize::from(self.class().size)])
    }

    /// Most buildings sort a third of their height below their centre. The repair
    /// bay sorts at its top-left so units on it draw over it; the helipad, barracks
    /// and refinery at their centre.
    ///
    /// port: BUILDING.CPP BuildingClass::Sort_Y
    pub fn sort_y(&self) -> Coordinate {
        let class = self.class();
        match class.name {
            "FIX" => self.coord,
            "HPAD" | "PYLE" | "PROC" => self.center_coord(),
            _ => coord_add(
                self.center_coord(),
                xy_coord(0, (u16::from(class.height) * 256) / 3),
            ),
        }
    }

    /// Strength as a fraction of full, out of 256. The original stores strength in
    /// a signed short and passes it as unsigned, so this does too.
    ///
    /// port: OBJECT.CPP ObjectClass::Health_Ratio
    pub fn health_ratio(&self) -> u32 {
        cardinal_to_fixed(
            u32::from(self.class().max_strength),
            i32::from(self.strength) as u32,
        )
    }
}

/// The bib a building gets and the cell it starts at: under the building's bottom
/// row, sized by the building's width (2 cells: BIB3, 3: BIB2, 4: BIB1).
///
/// Not ported: the "no bibs" multiplayer option.
///
/// port: BDATA.CPP BuildingTypeClass::Bib_And_Offset
pub fn bib_and_offset(class: &BuildingType, cell: i32) -> Option<(&'static SmudgeType, i32)> {
    if !class.is_bibbed {
        return None;
    }
    let name = match class.width {
        2 => "BIB3",
        3 => "BIB2",
        4 => "BIB1",
        _ => return None,
    };
    let bib = SmudgeType::from_name(name).expect("bib smudges exist");
    Some((
        bib,
        cell + (i32::from(class.height) - 1) * i32::from(MAP_CELL_W),
    ))
}

/// The cells a building needs free to be placed at `cell`: its bib's (if any),
/// then its own.
///
/// port: BDATA.CPP BuildingTypeClass::Occupy_List (placement = true)
pub fn placement_cells(class: &BuildingType, cell: i32) -> Vec<i32> {
    let mut out = Vec::new();
    if let Some((bib, at)) = bib_and_offset(class, 0) {
        for x in 0..i32::from(bib.width) {
            for y in 0..i32::from(bib.height) {
                out.push(cell + at + x + y * i32::from(MAP_CELL_W));
            }
        }
    }
    out.extend(class.occupy.iter().map(|&o| cell + i32::from(o)));
    out
}

/// Whether a building can go at `cell` while a scenario loads, when every cell
/// counts as clear: its footprint and bib must all be in the playable area.
///
/// port: BDATA.CPP BuildingTypeClass::Legal_Placement (Is_Generally_Clear is true)
pub fn legal_placement(class: &BuildingType, cell: i32, bounds: &MapBounds) -> bool {
    placement_cells(class, cell)
        .into_iter()
        .all(|c| bounds.contains(c))
}

/// Places the `[STRUCTURES]` section:
/// `key=HOUSE,TYPE,strength,cell,direction,trigger`. Strength is out of 256 and
/// capped there. Entries with an unknown house or type are skipped.
///
/// A building whose footprint or bib leaves the playable area isn't placed,
/// except the construction yard, which is always placed. Walls become wall
/// overlays. A bibbed building lays its bib down as a smudge first.
///
/// Not ported yet: cell occupancy, the owning house's bookkeeping
/// (factories, power, the sidebar) and the bib's owner.
///
/// port: BUILDING.CPP BuildingClass::Read_INI, BuildingClass::Unlimbo (and its reveal),
/// BuildingClass::Mark (MARK_DOWN), BuildingClass::Can_Enter_Cell,
/// BuildingClass::Enter_Idle_Mode (placed buildings start idle, not building up)
pub fn read_ini(ini: &Profile, world: &mut World) {
    let bounds = world.bounds;
    for key in ini.entries("STRUCTURES") {
        let value = ini.string("STRUCTURES", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let house = tokens.next().and_then(House::from_name);
        let class = tokens.next().and_then(BuildingType::from_name);
        let (Some(house), Some(class)) = (house, class) else {
            continue;
        };
        let strength = atoi(tokens.next().unwrap_or_default()).min(0x100);
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let facing = atoi(tokens.next().unwrap_or_default()) as Dir;
        let trigger = tokens.next().unwrap_or_default();

        // ObjectClass::Unlimbo with BuildingTypeClass::Coord_Fixup: snap to the
        // cell's corner.
        let coord = cell_coord(cell) & 0xFF00_FF00;
        let cell = coord_cell(coord);
        let origin = i32::from(cell);

        // `new BuildingClass`, then Unlimbo: walls and buildings that can't be
        // placed have rolled already when they are deleted again.
        if world.buildings.len() >= BUILDING_MAX {
            continue;
        }
        // A placed building is never a lemon, whatever the roll says.
        let _ = world.roll_lemon(house);
        if class.is_wall {
            if legal_placement(class, origin, &bounds)
                && let Some(wall) = OverlayType::from_name(class.name)
            {
                // Walls never fail to mark down; only concrete can. The
                // house owns the cell, so it can sell the wall.
                // port: OVERLAY.CPP OverlayClass::Mark (`ToOwn`)
                let _ = overlay::mark_down(&mut world.cells, wall, cell);
                if world.cells[usize::from(cell)].overlay == wall.id {
                    world.cells[usize::from(cell)].owner = Some(house);
                }
            }
            continue;
        }
        // (Checked before taking a slot, which comes to the same.)
        if class.name != "FACT" && !legal_placement(class, origin, &bounds) {
            continue;
        }
        let mut building = Building::new(class, house, coord, facing, world.frame);
        building.is_in_limbo = true;
        world.set_act_like(&mut building);
        building.strength =
            fixed_to_cardinal(u32::from(class.max_strength), strength as u32) as i16;
        if let Ok(id) = world.buildings.alloc(building) {
            // (The whole load runs under ScenarioInit.)
            world.scenario_init += 1;
            let placed = world.building_unlimbo(id, coord, facing);
            world.scenario_init -= 1;
            debug_assert!(
                placed,
                "while a scenario loads, a building that fits is placed"
            );
            // The trigger is attached once it is placed and revealed.
            world.buildings[id].trigger = world.attach_trigger(trigger);
        }
    }
}

impl World {
    /// A new building for the house, in limbo: `new BuildingClass`, which
    /// rolls for a lemon (that a building never is) and tells the house it
    /// has one. None if every slot is taken.
    ///
    /// port: BDATA.CPP BuildingTypeClass::Create_One_Of, BUILDING.CPP
    /// BuildingClass::BuildingClass, HOUSE.CPP HouseClass::Tracking_Add
    pub(crate) fn create_building(&mut self, class: &BuildingType, house: House) -> Option<usize> {
        let mut building = Building::new(class, house, 0xFFFF_FFFF, 0, self.frame);
        building.is_in_limbo = true;
        self.set_act_like(&mut building);
        let id = self.buildings.alloc(building).ok()?;
        let _ = self.roll_lemon(house);
        self.bscan[house as usize] |= 1 << class.id;
        Some(id)
    }

    /// A new building acts like its house; but the airstrip and Hand of
    /// Nod are Nod's, and the weapons factory and barracks GDI's, whoever
    /// owns them (and count as captured).
    ///
    /// port: BUILDING.CPP BuildingClass::BuildingClass (`ActLike`,
    /// `IsCaptured`)
    fn set_act_like(&self, building: &mut Building) {
        building.act_like = self.act_like(building.house);
        let name = building.class().name;
        if matches!(name, "AFLD" | "HAND") && building.house != House::Bad {
            building.act_like = House::Bad;
            building.is_captured = true;
        }
        if matches!(name, "WEAP" | "PYLE") && building.house != House::Good {
            building.act_like = House::Good;
            building.is_captured = true;
        }
    }

    /// Whether the building fits at `cell` now: its footprint and bib all on
    /// the map and generally clear (as everything is while a scenario
    /// loads).
    ///
    /// port: BDATA.CPP BuildingTypeClass::Legal_Placement
    pub(crate) fn legal_placement(&self, class: &BuildingType, cell: CellNumber) -> bool {
        let init = self.scenario_init > 0;
        placement_cells(class, i32::from(cell))
            .into_iter()
            .all(|c| self.bounds.contains(c) && self.cells[c as usize].is_generally_clear(init))
    }

    /// A wall from the sidebar never goes onto the map as a building: it
    /// becomes a wall overlay in the cell, which its house owns (so it can
    /// sell it), lets its builder go, and is deleted. False if the wall
    /// couldn't go there (a flag spot).
    ///
    /// port: BUILDING.CPP BuildingClass::Unlimbo (walls), OVERLAY.CPP
    /// OverlayClass::Mark (MARK_DOWN)
    fn wall_unlimbo(&mut self, id: usize, cell: CellNumber) -> bool {
        let b = &self.buildings[id];
        let (class, house) = (b.class(), b.house);
        let Some(wall) = OverlayType::from_name(class.name) else {
            return false;
        };
        // OverlayClass::Mark: the legal placement already found the cell
        // generally clear.
        let _ = overlay::mark_down(&mut self.cells, wall, cell);
        if self.cells[usize::from(cell)].overlay != wall.id {
            return false;
        }
        self.cells[usize::from(cell)].owner = Some(house);
        let object = ObjectRef::Building(id);
        self.transmit(object, crate::harvest::Radio::OverOut, None);
        self.delete_limbo_object(object);
        true
    }

    /// Puts a building from limbo onto the map with its corner at `coord`,
    /// facing `dir`, if it fits: its bib goes down first. While a scenario
    /// loads it starts idle and guarding, and nothing stops it; otherwise
    /// it starts going up. A computer house's building is revealed to it at
    /// once; the player's only if it went up where they can see.
    ///
    /// Not ported: the house's base centre.
    ///
    /// port: BUILDING.CPP BuildingClass::Unlimbo, TECHNO.CPP TechnoClass::Unlimbo,
    /// OBJECT.CPP ObjectClass::Unlimbo, BUILDING.CPP BuildingClass::Mark (MARK_DOWN),
    /// BuildingClass::Can_Enter_Cell, BuildingClass::Enter_Idle_Mode (initial)
    pub(crate) fn building_unlimbo(&mut self, id: usize, coord: Coordinate, dir: Dir) -> bool {
        let init = self.scenario_init > 0;
        let b = &self.buildings[id];
        let (class, house) = (b.class(), b.house);
        if !b.is_in_limbo || (!init && !self.legal_placement(class, coord_cell(coord))) {
            return false;
        }
        if class.is_wall {
            return self.wall_unlimbo(id, coord_cell(coord));
        }
        // BuildingTypeClass::Coord_Fixup: snap to the cell's corner.
        let coord = coord & 0xFF00_FF00;
        let cell = coord_cell(coord);
        let b = &mut self.buildings[id];
        b.is_in_limbo = false;
        b.coord = coord;
        // Checked again once down, which for the construction yard means
        // only its corner cell.
        let fits = if class.name == "FACT" {
            self.cells[usize::from(cell)].is_generally_clear(init)
        } else {
            self.legal_placement(class, cell)
        };
        if !fits {
            return false;
        }
        if let Some((bib, at)) = bib_and_offset(class, i32::from(cell)) {
            let at = cell_coord(at as CellNumber);
            let bounds = self.bounds;
            smudge::mark_down(&mut self.cells, &bounds, bib, at, Some(house), init);
        }
        let object = ObjectRef::Building(id);
        self.place_down(object);
        self.mark_threat(object, true);
        self.layer_add(object);
        self.logic.push(object);
        self.buildings[id].facing = Facing::new(dir);
        let frame = self.frame;
        if init {
            self.begin_mode(id, BSTATE_IDLE, true);
            self.buildings[id].missions.assign(Mission::Guard);
        } else {
            self.begin_mode(id, BSTATE_CONSTRUCTION, false);
            self.buildings[id].missions.assign(Mission::Construction);
        }
        self.buildings[id].missions.commence(frame);
        // The house knows it has one at once.
        self.bscan[house as usize] |= 1 << class.id;
        self.houses[house as usize].active_bscan |= 1 << class.id;
        if let Some(kind) = class.to_build {
            self.houses[house as usize].factory_count[kind as usize] += 1;
        }
        // What the player can build may change.
        self.houses[house as usize].is_recalc_needed = true;
        self.buildings[id].last_strength = 0;
        let human = self.is_human(house);
        let seen = self.cells[usize::from(cell)].is_visible(house);
        if human && seen && self.discovered_by(object) & house.bit() == 0 {
            self.revealed(object, house);
        }
        if !human {
            self.revealed(object, house);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::Theater;

    use crate::map::{Cell, MAP_CELL_TOTAL};

    const BOUNDS: MapBounds = MapBounds {
        x: 1,
        y: 1,
        width: 62,
        height: 62,
    };

    fn load(ini: &[u8]) -> (Box<[Cell; MAP_CELL_TOTAL]>, Vec<Building>) {
        let mut world = World::for_tests(Theater::Temperate);
        assert_eq!(world.bounds, BOUNDS);
        read_ini(&Profile::new(ini), &mut world);
        (world.cells, world.buildings.values().cloned().collect())
    }

    #[test]
    fn places_a_weapons_factory_with_its_bib() {
        let (cells, b) = load(b"[STRUCTURES]\r\n0=GoodGuy,WEAP,256,1000,0,None\r\n");
        assert_eq!(b.len(), 1);
        let weap = &b[0];
        assert_eq!(weap.class().name, "WEAP");
        assert_eq!(weap.cell(), 1000);
        assert_eq!(weap.coord, 0x0F00_2800);
        assert_eq!(
            i32::from(weap.strength),
            i32::from(weap.class().max_strength)
        );
        assert_eq!(weap.health_ratio(), 0x100);
        // 3 wide, so BIB2 (3x2) starting on its bottom row.
        let bib = SmudgeType::from_name("BIB2").unwrap();
        let top_left = 1000 + 2 * 64;
        for (x, y) in [(0, 0), (2, 0), (0, 1), (2, 1)] {
            let c = &cells[top_left + x + y * 64];
            assert_eq!(c.smudge, bib.id);
            assert_eq!(usize::from(c.smudge_data), x + y * 3);
        }
        assert_eq!(cells[top_left + 3].smudge, td_data::SMUDGE_NONE);
    }

    #[test]
    fn strength_is_capped_at_full() {
        let (_, b) = load(b"[STRUCTURES]\r\n0=GoodGuy,NUKE,999,1000,0,None\r\n");
        assert_eq!(
            i32::from(b[0].strength),
            i32::from(b[0].class().max_strength)
        );
        let (_, b) = load(b"[STRUCTURES]\r\n0=GoodGuy,NUKE,64,1000,0,None\r\n");
        assert_eq!(b[0].health_ratio(), 0x40);
    }

    #[test]
    fn buildings_leaving_the_playable_area_are_dropped_but_not_the_yard() {
        // Row 62 is the last playable one: a 2x2 power plant there sticks out.
        let at = 62 * 64 + 10;
        let ini =
            format!("[STRUCTURES]\r\n0=GoodGuy,NUKE,256,{at},0\r\n1=GoodGuy,FACT,256,{at},0\r\n");
        let (_, b) = load(ini.as_bytes());
        let names: Vec<_> = b.iter().map(|b| b.class().name).collect();
        assert_eq!(names, ["FACT"]);
    }

    #[test]
    fn sort_keys() {
        let (_, b) = load(
            b"[STRUCTURES]\r\n0=GoodGuy,NUKE,256,1000,0\r\n1=GoodGuy,PYLE,256,1100,0\r\n\
              2=GoodGuy,FIX,256,1200,0\r\n",
        );
        // NUKE is 2x2: centre (+255, +255), then a third of two cells down.
        assert_eq!(
            b[0].sort_y(),
            coord_add(coord_add(b[0].coord, 0x00FF_00FF), 0x00AA_0000)
        );
        assert_eq!(b[1].sort_y(), b[1].center_coord());
        assert_eq!(b[2].sort_y(), b[2].coord);
    }
}
