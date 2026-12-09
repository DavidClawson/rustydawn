//! Infantry: placement from a scenario's `[INFANTRY]` section. Up to five soldiers
//! share a cell, one in each of its spots (centre and four corners).
//!
//! port: INFANTRY.CPP InfantryClass (placement only)

use td_data::InfantryType;
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, spot_index};
use crate::dir::Dir;
use crate::fixed::fixed_to_cardinal;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::{Mission, Missions};
use crate::world::{INFANTRY_MAX, World};

/// Offsets from a cell's top-left corner to its five spots: centre, top-left,
/// top-right, bottom-left, bottom-right.
///
/// port: CONST.CPP StoppingCoordAbs
pub const STOPPING_COORD_ABS: [Coordinate; 5] = [
    0x0080_0080,
    0x0040_0040,
    0x0040_00C0,
    0x00C0_0040,
    0x00C0_00C0,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Infantry {
    pub itype: i8,
    pub house: House,
    /// The soldier's spot in its cell.
    pub coord: Coordinate,
    pub facing: Dir,
    pub strength: i16,
    pub missions: Missions,
    /// Rolled when the soldier is made (see [`World::roll_lemon`]); never true.
    pub is_a_lemon: bool,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house (C++
    /// `IsDiscoveredByPlayerMask`).
    pub discovered: u16,
}

impl Infantry {
    pub fn class(&self) -> &'static InfantryType {
        InfantryType::get(self.itype).expect("infantry is built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// port: FOOT.CPP FootClass::Sort_Y (not unloading or tethered)
    pub fn sort_y(&self) -> Coordinate {
        coord_add(self.coord, 0x0030_0000)
    }
}

/// Places the `[INFANTRY]` section:
/// `key=HOUSE,TYPE,strength,cell,spot,mission,direction,trigger`. Note mission
/// comes before direction here, unlike `[UNITS]`. Unknown houses and types, and
/// spots outside 0 to 4 (out of bounds in the original), are skipped.
///
/// Two missions get special treatment: GDI 8B swaps its C7 civilians for C5, and
/// Nod 10A drops the placed Chan, who appears from the tech centre instead.
///
/// While a scenario loads, a soldier takes the spot it asks for even if it's
/// taken (Closest_Free_Spot with `any`).
///
/// Not ported yet: missions (kept as text), the trigger and cell occupancy.
///
/// port: INFANTRY.CPP InfantryClass::Read_INI, InfantryClass::Unlimbo,
/// CELL.CPP CellClass::Closest_Free_Spot
pub fn read_ini(ini: &Profile, world: &mut World) {
    let scenario = world.scenario;
    for key in ini.entries("INFANTRY") {
        let value = ini.string("INFANTRY", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let Some(house) = tokens.next().and_then(House::from_name) else {
            continue;
        };
        let Some(mut class) = tokens.next().and_then(InfantryType::from_name) else {
            continue;
        };
        if scenario.is_gdi(8, 1) && class.name == "C7" {
            class = InfantryType::from_name("C5").expect("C5 exists");
        }
        // `new InfantryClass` happens here, before the rest of the line is read: a
        // soldier the checks below reject has already rolled, and is deleted again.
        if world.infantry.len() >= INFANTRY_MAX {
            continue;
        }
        let is_a_lemon = world.roll_lemon(house);
        let strength = atoi(tokens.next().unwrap_or_default());
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let Some(&spot) = usize::try_from(atoi(tokens.next().unwrap_or_default()))
            .ok()
            .and_then(|s| STOPPING_COORD_ABS.get(s))
        else {
            continue;
        };
        let mission = Mission::from_name(tokens.next().unwrap_or_default());
        let dir = atoi(tokens.next().unwrap_or_default()) as Dir;

        if scenario.is_nod(10, 0) && class.name == "CHAN" {
            continue;
        }
        let corner = cell_coord(cell) & 0xFF00_FF00;
        let coord = coord_add(corner, spot);
        // Closest_Free_Spot(coord, any): the requested spot, re-derived.
        let coord = coord_add(corner, STOPPING_COORD_ABS[usize::from(spot_index(coord))]);
        let soldier = Infantry {
            next: None,
            discovered: 0,
            itype: class.id,
            house,
            coord,
            facing: dir,
            strength: fixed_to_cardinal(u32::from(class.strength), strength as u32) as i16,
            missions: Missions::new(world.frame),
            is_a_lemon,
        };
        let sort_y = soldier.sort_y();
        if let Ok(id) = world.infantry.alloc(soldier) {
            // Unlimbo, as for vehicles.
            let object = ObjectRef::Infantry(id);
            world.place_down(object);
            world.layer.sorted_add(sort_y, object);
            world.logic.push(object);
            // Enter_Idle_Mode: nothing to attack and nowhere to go.
            let frame = world.frame;
            world.infantry[id].missions.assign(Mission::Guard);
            world.infantry[id].missions.commence(frame);
            world.revealed(object, house);
            let missions = &mut world.infantry[id].missions;
            if let Some(mission) = mission {
                missions.assign(mission);
            }
            missions.commence(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::Theater;

    fn load(ini: &[u8], name: &str) -> Vec<Infantry> {
        let ini = Profile::new(ini);
        let mut world = World::for_scenario(name, &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        world.infantry.values().cloned().collect()
    }

    #[test]
    fn soldiers_take_their_spots() {
        let men = load(
            b"[INFANTRY]\r\n0=GoodGuy,E1,256,2000,0,Guard,96,None\r\n\
              1=GoodGuy,E1,256,2000,4,Guard,32,None\r\n",
            "SCG01EA",
        );
        assert_eq!(men[0].coord, cell_coord(2000));
        assert_eq!(men[0].facing, 96);
        assert_eq!(men[0].missions.current, Some(Mission::Guard));
        assert_eq!(
            men[1].coord,
            coord_add(cell_coord(2000) & 0xFF00_FF00, 0x00C0_00C0)
        );
        assert_eq!(men[1].class().name, "E1");
    }

    #[test]
    fn bad_spots_are_skipped_after_rolling() {
        let ini = Profile::new(b"[INFANTRY]\r\n0=GoodGuy,E1,256,2000,5,Guard,0\r\n");
        let mut world = World::for_scenario("SCG01EA", &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        assert!(world.infantry.is_empty());
        assert_eq!(world.rand.calls(), 1);
    }

    #[test]
    fn mission_special_cases() {
        let ini = b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n0=Neutral,C7,256,2000,0,Guard,0\r\n";
        assert_eq!(load(ini, "SCG08EB")[0].class().name, "C5");
        assert_eq!(load(ini, "SCG08EA")[0].class().name, "C7");

        let ini =
            b"[Basic]\r\nPlayer=BadGuy\r\n[INFANTRY]\r\n0=Neutral,CHAN,256,2000,0,Guard,0\r\n";
        assert!(load(ini, "SCB10EA").is_empty());
        assert_eq!(load(ini, "SCB10EB").len(), 1);
    }
}
