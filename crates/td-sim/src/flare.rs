//! Flares: an extra the original never had, for night battles. A Humvee or
//! a buggy fires one at a spot in range; it shoots up, pops, and hangs
//! under a parachute for about twenty seconds, sinking and drifting on the
//! wind, lighting the ground below it.
//!
//! For now a flare only lights the map (see td-game's `lighting`): it
//! changes nothing in the game itself and reveals nothing. It lives in the
//! simulation anyway, so that a flare is part of the game's record: command
//! logs replay it, saves keep it, and its drift is the same every time.
//! None of the original's state is touched (not even its random numbers),
//! so a game without flares runs exactly as the original's does.

use crate::coord::{Coordinate, cell_coord, coord_x, coord_y, distance, move_delta, xy_coord};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::world::World;

/// The units that carry flares, by INI name: the GDI Humvee, the Nod buggy,
/// and the new armoured trucks.
pub const FLARE_UNITS: [&str; 4] = ["JEEP", "BGGY", "MRAPMG", "MRAPGL"];
/// How far away a flare can be sent, in leptons (10 cells).
pub const FLARE_RANGE: i32 = 10 * 256;
/// Ticks before a unit can fire another (45 seconds at the normal 15
/// ticks a second).
pub const FLARE_RELOAD: u32 = 45 * 15;
/// Ticks from the launch to the pop, at the top of the climb.
pub const FLARE_RISE: u32 = 22;
/// Ticks it hangs under its parachute, sinking, before it lands and goes out.
pub const FLARE_HANG: u32 = 20 * 15;
/// How high it pops, in leptons (four cells' worth).
pub const FLARE_APEX: i32 = 4 * 256;
/// How fast the wind carries it, in sixteenths of a lepton a tick (about
/// three cells over its whole hang).
const WIND_SPEED: u16 = 40;

/// One flare in the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Flare {
    pub owner: House,
    /// Where it was fired from, and where it pops. (Where it is between
    /// is worked out for drawing, in td-game's `flares`.)
    pub from: Coordinate,
    pub to: Coordinate,
    /// How far the wind has carried it since the pop, in sixteenths of a
    /// lepton.
    pub drift: (i32, i32),
    /// Ticks since it was fired.
    pub age: u32,
}

impl Flare {
    /// How far round, in cells, the burning flare lights the ground: 7 at
    /// the top of its fall, down to 3 as it lands. None while it rises.
    pub fn light(&self) -> Option<u8> {
        let hung = self.age.checked_sub(FLARE_RISE)?.min(FLARE_HANG);
        Some((3 + 4 * (FLARE_HANG - hung) / FLARE_HANG) as u8)
    }

    /// The ground under it once it has popped, as far as the wind has
    /// carried it.
    pub fn ground(&self) -> Coordinate {
        let x = i32::from(coord_x(self.to)) + self.drift.0 / 16;
        let y = i32::from(coord_y(self.to)) + self.drift.1 / 16;
        xy_coord(x.clamp(0, 0xFFFF) as u16, y.clamp(0, 0xFFFF) as u16)
    }

    /// Still climbing, before the pop.
    pub fn is_rising(&self) -> bool {
        self.age < FLARE_RISE
    }
}

impl World {
    /// The object carries flares: one of the [`FLARE_UNITS`].
    pub fn can_flare(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => self
                .units
                .get(i)
                .is_some_and(|u| FLARE_UNITS.contains(&u.class().name)),
            _ => false,
        }
    }

    /// Ticks until the unit can fire a flare (0 when it can).
    pub fn flare_reload_left(&self, object: ObjectRef) -> u32 {
        match object {
            ObjectRef::Unit(i) => self
                .units
                .get(i)
                .map_or(0, |u| u.flare_ready.saturating_sub(self.frame)),
            _ => 0,
        }
    }

    /// The selected unit that would fire a flare at the cell: the nearest
    /// of the player's that carries one, is ready, and has it in range.
    pub fn flare_launcher(&self, cell: CellNumber) -> Option<ObjectRef> {
        let target = cell_coord(cell);
        let player = self.scenario.player;
        self.selection
            .iter()
            .copied()
            .filter(|&o| {
                self.can_flare(o)
                    && self.owner_of(o) == Some(player)
                    && self.flare_reload_left(o) == 0
            })
            .map(|o| (distance(self.center_coord_of(o), target), o))
            .filter(|&(d, _)| d <= FLARE_RANGE)
            .min_by_key(|&(d, _)| d)
            .map(|(_, o)| o)
    }

    /// The player sends a flare up over the cell, if a selected unit can.
    pub(crate) fn fire_flare(&mut self, cell: CellNumber) {
        let Some(launcher) = self.flare_launcher(cell) else {
            return;
        };
        let ObjectRef::Unit(i) = launcher else {
            return;
        };
        let from = self.units[i].coord;
        let owner = self.units[i].house;
        self.units[i].flare_ready = self.frame + FLARE_RELOAD;
        self.flares.push(Flare {
            owner,
            from,
            to: cell_coord(cell),
            drift: (0, 0),
            age: 0,
        });
        self.sound_effect("BAZOOKA", from);
    }

    /// Which way the wind blows (0-255, north 0, clockwise): a direction
    /// of the scenario's own, wandering slowly back and forth across a
    /// quarter turn every few minutes.
    pub fn wind(&self) -> u8 {
        let base = (self.crc >> 8) as u8;
        // A triangle wave, period 3,600 ticks (four minutes), ±32.
        let phase = (self.frame % 3600) as i32;
        let swing = if phase < 1800 {
            phase * 64 / 1800 - 32
        } else {
            32 - (phase - 1800) * 64 / 1800
        };
        base.wrapping_add(swing as i8 as u8)
    }

    /// Flares climb, drift and burn out.
    pub(crate) fn flare_ai(&mut self) {
        if self.flares.is_empty() {
            return;
        }
        let (dx, dy) = move_delta(self.wind(), WIND_SPEED);
        for flare in &mut self.flares {
            flare.age += 1;
            if flare.age > FLARE_RISE {
                flare.drift.0 += i32::from(dx);
                flare.drift.1 += i32::from(dy);
            }
        }
        self.flares.retain(|f| f.age < FLARE_RISE + FLARE_HANG);
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use super::*;
    use crate::command::Command;

    /// A GDI Humvee (unit 0) and a tank (1), with a Nod soldier far off.
    fn patrol() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,JEEP,256,1300,0,Guard,None\r\n\
              1=GoodGuy,MTNK,256,1302,0,Guard,None\r\n\
              [INFANTRY]\r\n0=BadGuy,E1,256,2800,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world
    }

    fn select_all(world: &mut World) {
        world.tick(&[
            Command::Select(ObjectRef::Unit(0)),
            Command::Select(ObjectRef::Unit(1)),
        ]);
    }

    #[test]
    fn only_a_ready_humvee_in_range_fires() {
        let mut world = patrol();
        select_all(&mut world);
        assert!(world.can_flare(ObjectRef::Unit(0)));
        assert!(!world.can_flare(ObjectRef::Unit(1)));
        // Ten cells is in range; twelve isn't.
        assert_eq!(world.flare_launcher(1300 + 10), Some(ObjectRef::Unit(0)));
        assert_eq!(world.flare_launcher(1300 + 12), None);
        world.tick(&[Command::Flare(1300 + 6 * 64)]);
        assert_eq!(world.flares.len(), 1);
        assert_eq!(
            world.flare_reload_left(ObjectRef::Unit(0)),
            FLARE_RELOAD - 1
        );
        // Not again until it has reloaded.
        world.tick(&[Command::Flare(1300 + 6 * 64)]);
        assert_eq!(world.flares.len(), 1);
        for _ in 0..FLARE_RISE + FLARE_HANG {
            world.tick(&[]);
        }
        assert!(world.flares.is_empty(), "it burns out");
        for _ in 0..FLARE_RELOAD {
            world.tick(&[]);
        }
        world.tick(&[Command::Flare(1300 + 6 * 64)]);
        assert_eq!(world.flares.len(), 1, "and fires again once reloaded");
    }

    #[test]
    fn a_flare_changes_nothing_else() {
        let mut lit = patrol();
        select_all(&mut lit);
        let mut dark = lit.clone();
        lit.tick(&[Command::Flare(1300 + 6 * 64)]);
        dark.tick(&[]);
        for _ in 0..200 {
            lit.tick(&[]);
            dark.tick(&[]);
        }
        assert_eq!(lit.flares.len(), 1);
        lit.flares.clear();
        lit.units[0].flare_ready = 0;
        lit.sounds.clear();
        dark.sounds.clear();
        assert!(lit == dark);
    }

    #[test]
    fn the_wind_wanders_within_a_quarter_turn() {
        let mut world = patrol();
        world.crc = 0x1234_5678;
        let base = (world.crc >> 8) as u8;
        for frame in (0..7200).step_by(50) {
            world.frame = frame;
            let off = world.wind().wrapping_sub(base) as i8;
            assert!((-32..=32).contains(&off), "{frame}: {off}");
        }
    }
}
