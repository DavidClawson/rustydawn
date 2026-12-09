//! Vehicles (and the dinosaurs, which the original also treats as vehicles):
//! placement from a scenario's `[UNITS]` section. Driving is in
//! [`crate::drive`].
//!
//! port: UNIT.CPP UnitClass (placement)

use td_data::UnitType;
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell};
use crate::dir::{DIR_W, Dir, Facing, dir_facing, facing_dir};
use crate::drive::Drive;
use crate::fixed::fixed_to_cardinal;
use crate::foot::Foot;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::{Mission, Missions};
use crate::target::Target;
use crate::world::World;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub utype: i8,
    pub house: House,
    /// The centre of the unit.
    pub coord: Coordinate,
    /// The body's direction (C++ `PrimaryFacing`).
    pub facing: Facing,
    /// The turret's direction, also the gunboat's body art (C++
    /// `SecondaryFacing`; see the renderer).
    pub turret_facing: Facing,
    pub strength: i16,
    pub ammo: i16,
    /// A cloaking unit placed outside the playable area starts cloaked.
    pub cloaked: bool,
    pub missions: Missions,
    /// What it means to attack (C++ `TarCom`).
    pub tar_com: Option<Target>,
    /// Where it means to go (C++ `NavCom`).
    pub nav_com: Option<Target>,
    /// Where it returns to: its post in guard-area mode (C++ `ArchiveTarget`).
    pub archive_target: Option<Target>,
    /// Rolled when the unit is made (see [`World::roll_lemon`]); never true.
    pub is_a_lemon: bool,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house (C++
    /// `IsDiscoveredByPlayerMask`).
    pub discovered: u16,
    /// Its path, where it is heading, and the rest of its movement.
    pub foot: Foot,
    /// The track it is driving.
    pub drive: Drive,
}

impl Unit {
    pub fn class(&self) -> &'static UnitType {
        UnitType::get(self.utype).expect("units are built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// Vehicles sort half a cell below their centre, so they draw over infantry and
    /// trees just below them.
    ///
    /// port: UNIT.CPP UnitClass::Sort_Y (not tethered hovercraft)
    pub fn sort_y(&self) -> Coordinate {
        coord_add(self.coord, 0x0080_0000)
    }
}

/// Places the `[UNITS]` section: `key=HOUSE,TYPE,strength,cell,direction,mission,trigger`.
/// Strength is a fraction of full, out of 256. Entries with an unknown house or
/// type are skipped. Scenario loading skips the "can it go here" check, so units
/// can share cells.
///
/// Not ported yet: the trigger, and the gunboat's drive off the map edge (only
/// its west-facing start is).
///
/// port: UNIT.CPP UnitClass::Read_INI, UnitClass::UnitClass, UnitClass::Unlimbo,
/// TURRET.CPP TurretClass::Unlimbo, TECHNO.CPP TechnoClass::Unlimbo
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("UNITS") {
        let value = ini.string("UNITS", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let Some(house) = tokens.next().and_then(House::from_name) else {
            continue;
        };
        let Some(class) = tokens.next().and_then(UnitType::from_name) else {
            continue;
        };
        let strength = atoi(tokens.next().unwrap_or_default());
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let dir = atoi(tokens.next().unwrap_or_default()) as Dir;
        let mission = Mission::from_name(tokens.next().unwrap_or_default());

        // Units start facing one of the eight compass points, turret included.
        let dir = facing_dir(dir_facing(dir));
        let mut unit = Unit {
            next: None,
            discovered: 0,
            utype: class.id,
            house,
            coord: cell_coord(cell),
            facing: Facing::new(dir),
            turret_facing: Facing::new(dir),
            strength: fixed_to_cardinal(u32::from(class.strength), strength as u32) as i16,
            ammo: class.ammo,
            cloaked: class.is_cloakable && !world.bounds.contains(i32::from(cell)),
            missions: Missions::new(world.frame),
            tar_com: None,
            nav_com: None,
            archive_target: None,
            is_a_lemon: false,
            // TechnoClass::Unlimbo: locked inside the map once placed there.
            foot: Foot::new(world.frame, world.bounds.contains(i32::from(cell))),
            drive: Drive::default(),
        };
        // The gunboat always starts heading west, to sail off the map.
        if class.name == "BOAT" {
            unit.facing = Facing::new(DIR_W);
        }
        // `new UnitClass`: a heap slot, then the constructor's lemon roll.
        let house = unit.house;
        let Ok(id) = world.units.alloc(unit) else {
            continue;
        };
        world.units[id].is_a_lemon = world.roll_lemon(house);
        // Unlimbo: into its cells, onto the ground layer, and then (FootClass)
        // revealed to its own house, which has the player's units look around.
        let object = ObjectRef::Unit(id);
        world.place_down(object);
        world.units[id].foot.is_down = true;
        let sort_y = world.units[id].sort_y();
        world.layer.sorted_add(sort_y, object);
        world.logic.push(object);
        world.unit_enter_idle_mode(id, true);
        world.units[id].missions.commence(world.frame);
        world.revealed(object, house);
        // Read_INI: the scenario's mission (an unknown name changes nothing).
        let frame = world.frame;
        let missions = &mut world.units[id].missions;
        if let Some(mission) = mission {
            missions.assign(mission);
        }
        missions.commence(frame);
        // The gunboat hunts, which takes it off the map edge it faces.
        // Not ported: its destination.
        if class.name == "BOAT" {
            missions.assign(Mission::Hunt);
            missions.commence(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::Theater;

    use crate::layer::Layer;

    fn load(ini: &[u8]) -> (Vec<Unit>, Layer) {
        let mut world = World::for_tests(Theater::Temperate);
        read_ini(&Profile::new(ini), &mut world);
        (world.units.values().cloned().collect(), world.layer)
    }

    #[test]
    fn reads_house_type_strength_cell_and_facing() {
        let (units, layer) = load(b"[UNITS]\r\n0=GoodGuy,MTNK,128,2000,64,Guard,None\r\n");
        assert_eq!(units.len(), 1);
        let u = &units[0];
        assert_eq!(u.house, House::Good);
        assert_eq!(u.class().name, "MTNK");
        assert_eq!(u.cell(), 2000);
        assert_eq!(u.coord, cell_coord(2000));
        assert_eq!((u.facing.current, u.turret_facing.current), (64, 64));
        assert_eq!(i32::from(u.strength), i32::from(u.class().strength) / 2);
        assert_eq!(u.missions.current, Some(Mission::Guard));
        assert!(!u.cloaked);
        assert_eq!(layer.len(), 1);
    }

    #[test]
    fn facing_snaps_to_compass_points() {
        let (units, _) = load(b"[UNITS]\r\n0=BadGuy,LTNK,256,2000,100,Guard,None\r\n");
        assert_eq!(units[0].facing.current, 96);
    }

    #[test]
    fn skips_unknown_houses_and_types() {
        let (units, _) = load(b"[UNITS]\r\n0=Nobody,MTNK,256,1,0\r\n1=GoodGuy,NOPE,256,1,0\r\n");
        assert!(units.is_empty());
    }

    #[test]
    fn gunboats_face_west_and_stealth_tanks_off_map_start_cloaked() {
        let (units, _) =
            load(b"[UNITS]\r\n0=GoodGuy,BOAT,256,2000,0,Guard\r\n1=BadGuy,STNK,256,0,0,Guard\r\n");
        assert_eq!(units[0].facing.current, DIR_W);
        assert_eq!(units[0].turret_facing.current, 0);
        assert!(units[1].cloaked);
    }
}
