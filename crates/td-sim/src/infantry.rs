//! Infantry: placement from a scenario's `[INFANTRY]` section. Up to five soldiers
//! share a cell, one in each of its spots (centre and four corners).
//!
//! port: INFANTRY.CPP InfantryClass (placement only)

use td_data::{
    DO_COUNT, DO_GESTURE1, DO_GESTURE2, DO_IDLE1, DO_IDLE2, DO_SALUTE1, DO_SALUTE2, DO_STAND_GUARD,
    DO_STAND_READY, DO_WALK, InfantryType,
};
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, spot_index};
use crate::dir::Dir;
use crate::fixed::fixed_to_cardinal;
use crate::foot::CONQUER_PATH_MAX;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::{Countdown, Mission, Missions};
use crate::path::{END, FacingType};
use crate::stage::Stage;
use crate::target::Target;
use crate::world::{INFANTRY_MAX, World};

impl World {
    /// A soldier's turn: its mission and animation frame (the parts of
    /// `TechnoClass::AI` ported so far), then its own logic.
    ///
    /// Not ported yet: leaving the map from guard, fear (lying down, getting
    /// up, a computer civilian's panic), scattering off buildings, the victory
    /// dance, firing and boxing, and dying.
    ///
    /// port: INFANTRY.CPP InfantryClass::AI, TECHNO.CPP TechnoClass::AI
    pub(crate) fn infantry_ai(&mut self, id: usize) {
        self.mission_ai(ObjectRef::Infantry(id));
        self.infantry[id].stage.graphic_logic();

        // A soldier standing between moves takes up any new orders.
        let frame = self.frame;
        let soldier = &mut self.infantry[id];
        if !soldier.is_driving
            && soldier
                .doing
                .is_none_or(|d| MASTER_DO_CONTROLS[d].interrupt)
        {
            soldier.missions.commence(frame);
        }

        // At the end of an animation (or before the first), walk on or stand
        // ready.
        let class = soldier.class();
        let finished = match soldier.doing {
            None => true,
            Some(d) => usize::from(soldier.stage.stage) >= usize::from(class.do_controls[d].count),
        };
        if finished {
            let next = if soldier.is_driving {
                DO_WALK
            } else {
                DO_STAND_READY
            };
            self.infantry_do_action(id, next, true);
        }

        self.infantry_movement(id);
    }

    /// Starts an animation, unless the current one can't be cut short (and
    /// `force` isn't set). Returns whether it started.
    ///
    /// Not ported yet: the side effects of lying down, getting up, readying a
    /// weapon and boxing, and stopping a dying soldier.
    ///
    /// port: INFANTRY.CPP InfantryClass::Do_Action
    pub(crate) fn infantry_do_action(&mut self, id: usize, todo: usize, force: bool) -> bool {
        let doing = self.infantry[id].doing;
        let may = match doing {
            None => true,
            Some(d) => force || MASTER_DO_CONTROLS[d].interrupt,
        };
        if doing == Some(todo) || !may {
            return false;
        }
        let rate = i32::from(MASTER_DO_CONTROLS[todo].rate);
        let rate = if todo == DO_IDLE1 || todo == DO_IDLE2 {
            self.normalize_delay(rate)
        } else {
            rate
        };
        let soldier = &mut self.infantry[id];
        soldier.doing = Some(todo);
        soldier.stage.set_rate(rate as u8);
        soldier.stage.stage = 0;
        true
    }

    /// A soldier standing about does something now and then: salutes,
    /// gestures, stretches, or turns to look another way.
    ///
    /// Not ported yet: a scared computer civilian scattering, and a computer
    /// civilian wandering off (cases 5 to 9). The speech (Moebius, Rambo) is
    /// sound only, but its `Sim_Random_Pick` calls are made.
    ///
    /// port: INFANTRY.CPP InfantryClass::Random_Animate
    pub(crate) fn infantry_random_animate(&mut self, id: usize) {
        let soldier = &self.infantry[id];
        // Not driving, prone or firing: none of those is ported yet.
        if !matches!(soldier.doing, Some(DO_STAND_GUARD | DO_STAND_READY)) {
            return;
        }
        let class = soldier.class();
        let house = soldier.house;
        if class.name == "C10" && self.rand.irandom(0, 3) == 0 {
            // Nikoomba.
            self.infantry_do_action(id, DO_IDLE2, false);
        }
        match self.rand.irandom(0, 55) {
            10 => _ = self.infantry_do_action(id, DO_SALUTE1, false),
            11 => _ = self.infantry_do_action(id, DO_SALUTE2, false),
            12 => _ = self.infantry_do_action(id, DO_GESTURE1, false),
            13 => _ = self.infantry_do_action(id, DO_GESTURE2, false),
            0 | 3 | 4 => self.infantry_face_randomly(id),
            1 => {
                self.infantry_do_action(id, DO_IDLE1, false);
                self.infantry_face_randomly(id);
                // Moebius sometimes speaks; the first pick is made for anyone.
                let player = self.scenario.player;
                if self.sim_random.irandom(1, 20) == 1
                    && !self.selection.contains(&ObjectRef::Infantry(id))
                    && class.name == "MOEBIUS"
                    && self.infantry[id].discovered & player.bit() != 0
                {
                    self.sim_random.irandom(0, 1);
                }
            }
            2 => {
                self.infantry_do_action(id, DO_IDLE2, false);
                self.infantry_face_randomly(id);
                // The player's Rambo sometimes speaks, unless selected.
                if !self.selection.contains(&ObjectRef::Infantry(id))
                    && house == self.scenario.player
                    && class.name == "RMBO"
                {
                    self.sim_random.irandom(0, 2);
                }
            }
            5..=9 if !self.is_human(house) && class.is_fraidy_cat => {
                // A computer civilian wanders off. Not ported yet: Scatter.
            }
            _ => {}
        }
    }

    /// port: INFANTRY.CPP InfantryClass::Random_Animate (PrimaryFacing.Set(Facing_Dir(Random_Pick(FACING_N, FACING_NW))))
    fn infantry_face_randomly(&mut self, id: usize) {
        let facing = self.rand.irandom(0, 7);
        self.infantry[id].facing = (facing << 5) as Dir;
    }
}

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

/// How each animation behaves, whatever the soldier: whether another action may
/// cut it short, whether the soldier can move during it, whether it starts on
/// a random frame, and its ticks per frame.
///
/// port: DEFINES.H DoStruct
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoControl {
    pub interrupt: bool,
    pub is_mobile: bool,
    pub random_start: bool,
    pub rate: u8,
}

const fn dc(interrupt: bool, is_mobile: bool, random_start: bool, rate: u8) -> DoControl {
    DoControl {
        interrupt,
        is_mobile,
        random_start,
        rate,
    }
}

/// Indexed by `DO_*`.
///
/// port: INFANTRY.CPP InfantryClass::MasterDoControls
#[rustfmt::skip]
pub const MASTER_DO_CONTROLS: [DoControl; DO_COUNT] = [
    dc(true,  false, false, 0), // DO_STAND_READY
    dc(true,  false, false, 0), // DO_STAND_GUARD
    dc(true,  false, false, 0), // DO_PRONE
    dc(true,  true,  true,  2), // DO_WALK
    dc(true,  false, false, 1), // DO_FIRE_WEAPON
    dc(false, true,  false, 2), // DO_LIE_DOWN
    dc(true,  true,  true,  2), // DO_CRAWL
    dc(false, false, false, 3), // DO_GET_UP
    dc(true,  false, false, 1), // DO_FIRE_PRONE
    dc(true,  false, false, 2), // DO_IDLE1
    dc(true,  false, false, 2), // DO_IDLE2
    dc(false, false, false, 2), // DO_ON_GUARD
    dc(true,  false, false, 2), // DO_FIGHT_READY
    dc(false, false, false, 2), // DO_PUNCH
    dc(false, false, false, 2), // DO_KICK
    dc(false, false, false, 2), // DO_PUNCH_HIT1
    dc(false, false, false, 2), // DO_PUNCH_HIT2
    dc(false, false, false, 1), // DO_PUNCH_DEATH
    dc(false, false, false, 2), // DO_KICK_HIT1
    dc(false, false, false, 2), // DO_KICK_HIT2
    dc(false, false, false, 1), // DO_KICK_DEATH
    dc(false, false, false, 2), // DO_READY_WEAPON
    dc(false, false, false, 2), // DO_GUN_DEATH
    dc(false, false, false, 2), // DO_EXPLOSION_DEATH
    dc(false, false, false, 2), // DO_EXPLOSION2_DEATH
    dc(false, false, false, 2), // DO_GRENADE_DEATH
    dc(false, false, false, 2), // DO_FIRE_DEATH
    dc(false, false, false, 2), // DO_GESTURE1
    dc(false, false, false, 2), // DO_SALUTE1
    dc(false, false, false, 2), // DO_GESTURE2
    dc(false, false, false, 2), // DO_SALUTE2
    dc(true,  false, false, 2), // DO_PULL_GUN
    dc(true,  false, false, 2), // DO_PLEAD
    dc(true,  false, false, 2), // DO_PLEAD_DEATH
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
    /// What it means to attack (C++ `TarCom`).
    pub tar_com: Option<Target>,
    /// Where it means to go (C++ `NavCom`).
    pub nav_com: Option<Target>,
    /// Where it returns to: its post in guard-area mode (C++ `ArchiveTarget`).
    pub archive_target: Option<Target>,
    /// The animation it is playing (a `DO_*` number), `None` before its first
    /// turn (C++ `Doing`, `DO_NOTHING`).
    pub doing: Option<usize>,
    /// The animation's frame count and pace.
    pub stage: Stage,
    /// Rolled when the soldier is made (see [`World::roll_lemon`]); never true.
    pub is_a_lemon: bool,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house (C++
    /// `IsDiscoveredByPlayerMask`).
    pub discovered: u16,
    /// The next moves towards `nav_com`, [`crate::path::END`] after the last
    /// (C++ `Path`).
    pub path: [FacingType; CONQUER_PATH_MAX],
    /// The spot it is walking to, 0 when standing (C++ `HeadToCoord`).
    pub head_to: Coordinate,
    /// Walking to `head_to` (C++ `IsDriving`).
    pub is_driving: bool,
    /// Throttle, 0-255 (C++ `Speed`).
    pub speed: u8,
    /// When it may look for a path again (C++ `PathDelay`).
    pub path_delay: Countdown,
    /// Path searches left before giving up on a blocked route (C++
    /// `TryTryAgain`).
    pub try_try_again: i32,
    /// The destination is new: a blocked route draws a complaint (C++
    /// `IsNewNavCom`).
    pub is_new_nav_com: bool,
    /// The frame it last stopped walking, -1 for never. The Remaster keeps
    /// drawing a soldier who stopped within two frames, and has a path, as
    /// walking (C++ `StopDriverFrame`).
    pub stop_driver_frame: i32,
    /// On the map: in its cell's occupier list (C++ `IsDown`).
    pub is_down: bool,
    /// Has been inside the map, and may not leave it (C++ `IsLocked`).
    pub is_locked: bool,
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
            tar_com: None,
            nav_com: None,
            archive_target: None,
            doing: None,
            stage: Stage::default(),
            is_a_lemon,
            path: [END; CONQUER_PATH_MAX],
            head_to: 0,
            is_driving: false,
            speed: 0,
            path_delay: Countdown::new(world.frame, 0),
            try_try_again: crate::foot::PATH_RETRY,
            is_new_nav_com: false,
            stop_driver_frame: -1,
            is_down: false,
            // TechnoClass::Unlimbo: locked inside the map once placed there.
            is_locked: world.bounds.contains(i32::from(coord_cell(coord))),
        };
        let sort_y = soldier.sort_y();
        if let Ok(id) = world.infantry.alloc(soldier) {
            // Unlimbo, as for vehicles.
            let object = ObjectRef::Infantry(id);
            world.place_down(object);
            world.infantry[id].is_down = true;
            world.set_occupy_bit(id, coord);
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

    use td_data::{DO_SALUTE1, Theater};

    fn load(ini: &[u8], name: &str) -> Vec<Infantry> {
        let ini = Profile::new(ini);
        let mut world = World::for_scenario(name, &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        world.infantry.values().cloned().collect()
    }

    fn one_soldier() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("T", &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn a_soldier_stands_ready_after_its_first_turn() {
        let mut world = one_soldier();
        assert_eq!(world.infantry[0].doing, None);
        world.tick(&[]); // the first update skips the logic
        world.tick(&[]);
        assert_eq!(world.infantry[0].doing, Some(DO_STAND_READY));
    }

    #[test]
    fn salutes_cannot_be_cut_short_but_idles_can() {
        let mut world = one_soldier();
        assert!(world.infantry_do_action(0, DO_SALUTE1, false));
        assert!(!world.infantry_do_action(0, DO_IDLE1, false));
        assert!(world.infantry_do_action(0, DO_IDLE1, true));
        // Idling follows the game speed: rate 2 stays 2 at speed 3.
        assert_eq!(world.infantry[0].stage.rate(), 2);
        assert!(world.infantry_do_action(0, DO_STAND_READY, false));
        assert!(!world.infantry_do_action(0, DO_STAND_READY, false));
    }

    #[test]
    fn fidgets_end_back_at_stand_ready() {
        let mut world = one_soldier();
        world.tick(&[]);
        world.tick(&[]);
        world.infantry_do_action(0, DO_SALUTE1, false);
        let count = world.infantry[0].class().do_controls[DO_SALUTE1].count;
        for _ in 0..u32::from(count) * 2 + 1 {
            world.infantry_ai(0);
        }
        assert_eq!(world.infantry[0].doing, Some(DO_STAND_READY));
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
