//! Fog of war: an option the original never had (it's off unless chosen).
//!
//! The original has only the shroud. Once ground is mapped it stays mapped,
//! and everything on it is in plain view from then on. With [`Rules::fog`]
//! on, there's also what the player's side can see right now: the cells
//! within sight of their units, soldiers, buildings and aircraft (and
//! under their flares). Mapped ground outside it is fogged: the ground
//! still shows, and enemy buildings as they were last seen, but not enemy
//! units, soldiers, aircraft or shots. What the player's side can't see,
//! the player can't click on and their side can't shoot at (an order to
//! attack it brings the attacker closer until it can see).
//!
//! The original's sight ranges only decided what got mapped, and many are
//! shorter than the weapons they go with (a rifleman sees 1 cell and shoots
//! 2). In the fog each sees as far as its main weapon reaches, if that's
//! further, up to [`FOG_REACH`]: what shoots further than that (artillery,
//! the gunboat, the Obelisk) needs something else to see for it. Mapping
//! still uses the original's ranges.
//!
//! The computer's side is as the original's, which sees everything.
//!
//! With fog off (the default), none of this runs, and the game is exactly
//! the original's.

use crate::coord::coord_cell;
use crate::flare::{FLARE_HANG, FLARE_RISE};
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL};
use crate::shroud::{RADIUS_COUNT, RADIUS_OFFSET, cell_distance};
use crate::world::World;

/// The furthest, in cells, that a weapon's reach lets its carrier see in
/// the fog (beyond its own sight).
pub const FOG_REACH: u8 = 5;

/// The options that change how the game plays, beyond the original's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Rules {
    /// Fog of war: see the module's notes.
    #[serde(default)]
    pub fog: bool,
}

/// The cells the player's side can see right now, one bit each.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Sight(Vec<u64>);

impl Sight {
    fn clear(&mut self) {
        self.0.clear();
        self.0.resize(MAP_CELL_TOTAL / 64, 0);
    }

    fn set(&mut self, cell: CellNumber) {
        let c = usize::from(cell);
        self.0[c / 64] |= 1 << (c % 64);
    }

    pub fn has(&self, cell: CellNumber) -> bool {
        let c = usize::from(cell);
        self.0.get(c / 64).is_some_and(|w| w & (1 << (c % 64)) != 0)
    }
}

impl World {
    /// The player's side can see the cell now. Always, without fog.
    pub fn sees(&self, cell: CellNumber) -> bool {
        !self.rules.fog || self.sight.has(cell)
    }

    /// The player's side can see the object now (with fog off, everything
    /// the original shows): their own always; others' when their cell is
    /// in sight; trees always. A building is seen when any of its cells is.
    pub fn sees_object(&self, object: ObjectRef) -> bool {
        if !self.rules.fog || self.owner_of(object) == Some(self.scenario.player) {
            return true;
        }
        match object {
            ObjectRef::Terrain(_) => true,
            ObjectRef::Building(i) => self.building_in_sight(i),
            ObjectRef::Anim(i) => self.sees(coord_cell(self.anim_center_coord(i))),
            _ => self.sees(coord_cell(self.center_coord_of(object))),
        }
    }

    /// The cells the building stands on.
    pub fn building_cells(&self, building: usize) -> Vec<CellNumber> {
        let object = ObjectRef::Building(building);
        let cell = i32::from(coord_cell(self.coord_of(object)));
        self.occupy_list(object)
            .iter()
            .map(|&offset| cell + i32::from(offset))
            .filter(|n| (0..MAP_CELL_TOTAL as i32).contains(n))
            .map(|n| n as CellNumber)
            .collect()
    }

    /// Any of the building's cells is in sight.
    pub fn building_in_sight(&self, building: usize) -> bool {
        self.building_cells(building)
            .into_iter()
            .any(|c| self.sees(c))
    }

    /// The player can pick the object out: they see it, or it's a building
    /// they have seen before, which stays where they saw it.
    pub fn player_knows(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Building(i) if self.rules.fog => {
                self.buildings[i].fog_seen || self.sees_object(object)
            }
            _ => self.sees_object(object),
        }
    }

    /// The fog spares the shot: the shooter isn't the player's, or what it
    /// aims at is in sight.
    pub(crate) fn fog_allows(&self, shooter: ObjectRef, target: ObjectRef) -> bool {
        !self.rules.fog
            || self.owner_of(shooter) != Some(self.scenario.player)
            || self.sees_object(target)
    }

    /// How far an object sees in the fog, in cells: its sight, or as far as
    /// its main weapon reaches (up to [`FOG_REACH`]) if that's further, and
    /// at least its own and the next cells.
    fn fog_sight(&self, object: ObjectRef) -> u8 {
        let sight = match object {
            ObjectRef::Unit(i) => self.units[i].class().sight_range,
            ObjectRef::Infantry(i) => self.infantry[i].class().sight_range,
            ObjectRef::Building(i) => self.buildings[i].class().sight_range,
            ObjectRef::Aircraft(_) => 0,
            _ => return 0,
        };
        let reach = self.weapon(object, 0).map_or(0, |w| {
            ((w.range + 255) / 256).clamp(0, i32::from(FOG_REACH)) as u8
        });
        sight.max(reach).clamp(1, 10)
    }

    /// Marks every cell within `range` of `cell` as in sight.
    fn sight_around(&mut self, cell: CellNumber, range: u8) {
        let range = usize::from(range.min(10));
        let x = i32::from(cell & 0x3F);
        for &offset in &RADIUS_OFFSET[..RADIUS_COUNT[range]] {
            let n = i32::from(cell) + i32::from(offset);
            if !(0..MAP_CELL_TOTAL as i32).contains(&n) {
                continue;
            }
            let n = n as CellNumber;
            if (i32::from(n & 0x3F) - x).abs() > range as i32
                || cell_distance(n, cell) > range as i32
            {
                continue;
            }
            self.sight.set(n);
        }
    }

    /// Works out what the player's side sees now, at the end of each tick,
    /// and notes the enemy buildings they've seen. The ground under a
    /// burning flare is mapped too, if it wasn't.
    pub(crate) fn refresh_sight(&mut self) {
        if !self.rules.fog {
            return;
        }
        self.sight.clear();
        let player = self.scenario.player;
        let lookers: Vec<ObjectRef> = self
            .layer
            .iter()
            .map(|entry| entry.object)
            .chain(self.air_layer.iter().copied())
            .chain(self.top_layer.iter().copied())
            .filter(|&o| {
                matches!(
                    o,
                    ObjectRef::Unit(_)
                        | ObjectRef::Infantry(_)
                        | ObjectRef::Building(_)
                        | ObjectRef::Aircraft(_)
                ) && self.owner_of(o) == Some(player)
            })
            .collect();
        for object in lookers {
            let range = self.fog_sight(object);
            let cell = match object {
                ObjectRef::Building(i) => coord_cell(self.buildings[i].center_coord()),
                _ => coord_cell(self.center_coord_of(object)),
            };
            self.sight_around(cell, range);
        }
        // A burning flare lights the ground under it, widest at the top of
        // its fall: 9 cells round, down to 4 as it lands.
        let flares: Vec<(CellNumber, u8)> = self
            .flares
            .iter()
            .filter(|f| f.owner == player && f.age >= FLARE_RISE)
            .map(|f| {
                let hung = f.age - FLARE_RISE;
                let radius = 4 + 5 * (FLARE_HANG - hung.min(FLARE_HANG)) / FLARE_HANG;
                (coord_cell(f.ground()), radius as u8)
            })
            .collect();
        for &(cell, radius) in &flares {
            self.sight_around(cell, radius);
        }
        if !flares.is_empty() {
            for cell in 0..MAP_CELL_TOTAL as CellNumber {
                if self.sight.has(cell)
                    && self.bounds.contains(i32::from(cell))
                    && !self.cells[usize::from(cell)].is_mapped(player)
                {
                    self.map_cell(cell, player, true);
                }
            }
        }
        // Enemy buildings in sight are remembered.
        let seen: Vec<usize> = self
            .buildings
            .iter()
            .filter(|(_, b)| !b.fog_seen && b.house != player)
            .map(|(i, _)| i)
            .filter(|&i| self.building_in_sight(i))
            .collect();
        for i in seen {
            self.buildings[i].fog_seen = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use super::*;
    use crate::command::Command;

    /// A GDI rifleman (soldier 0) and a Nod one (1) six cells east, and a
    /// Nod power plant (building 0) twelve cells east; GDI is the player.
    fn standoff(fog: bool) -> World {
        explored(
            fog,
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n\
              1=BadGuy,E1,256,1306,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,NUKE,256,1312,0,None\r\n",
        )
    }

    /// The scenario, with the whole map mapped, as if explored: only the
    /// fog hides anything.
    fn explored(fog: bool, ini: &[u8]) -> World {
        let ini = Profile::new(ini);
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        world.rules.fog = fog;
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        for cell in &mut world.cells.iter_mut() {
            cell.mapped |= world.scenario.player.bit();
            cell.visible |= world.scenario.player.bit();
        }
        world
    }

    #[test]
    fn without_fog_nothing_changes() {
        let mut world = standoff(false);
        world.tick(&[]);
        assert!(world.sees(1306) && world.sees_object(ObjectRef::Infantry(1)));
        assert!(world.sight.0.is_empty(), "no sight is worked out");
    }

    #[test]
    fn the_fog_hides_what_the_player_cant_see() {
        let mut world = standoff(true);
        world.tick(&[]);
        // A rifleman sees as far as his rifle reaches: 2 cells.
        assert!(world.sees(1302) && !world.sees(1303));
        assert!(world.sees_object(ObjectRef::Infantry(0)));
        assert!(!world.sees_object(ObjectRef::Infantry(1)));
        assert!(!world.player_knows(ObjectRef::Building(0)));
        // Nor can he click on it.
        assert_eq!(world.close_object(crate::coord::cell_coord(1306)), None);
    }

    #[test]
    fn a_building_once_seen_is_remembered() {
        let mut world = explored(
            true,
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,NUKE,256,1312,0,None\r\n",
        );
        world.tick(&[]);
        // Walk up to the power plant and back.
        world.tick(&[Command::Select(ObjectRef::Infantry(0)), Command::Move(1310)]);
        let mut seen = false;
        for _ in 0..600 {
            world.tick(&[]);
            seen |= world.building_in_sight(0);
            if seen {
                break;
            }
        }
        assert!(seen, "the soldier got the plant in sight");
        assert!(world.buildings[0].fog_seen);
        world.tick(&[Command::Move(1300)]);
        for _ in 0..600 {
            world.tick(&[]);
        }
        assert!(!world.building_in_sight(0));
        assert!(world.player_knows(ObjectRef::Building(0)));
    }

    #[test]
    fn a_flare_shows_what_is_under_it() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,JEEP,256,1300,0,Guard,None\r\n\
              [INFANTRY]\r\n0=BadGuy,E1,256,1306,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        world.rules.fog = true;
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.tick(&[Command::Select(ObjectRef::Unit(0))]);
        assert!(!world.sees_object(ObjectRef::Infantry(0)));
        world.tick(&[Command::Flare(1306)]);
        for _ in 0..FLARE_RISE + 2 {
            world.tick(&[]);
        }
        assert!(world.sees_object(ObjectRef::Infantry(0)), "lit up");
        assert!(world.cells[1306].is_mapped(world.scenario.player));
        for _ in 0..FLARE_HANG {
            world.tick(&[]);
        }
        assert!(world.flares.is_empty());
        assert!(!world.sees_object(ObjectRef::Infantry(0)), "dark again");
    }
}
