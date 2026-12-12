//! The rocket soldier as an anti-tank crew: part of long guns (see
//! [`crate::guns`]), and nothing the original had, where his rocket did
//! half a tank shell's damage at the same reach. With it, on both sides:
//!
//! - fresh from a walk he fires from the shoulder: close up only
//!   ([`SNAP_ROCKET`]), half the punch, and as likely to miss as not;
//! - standing still for [`SETTLE`] ticks he lies down and sets up: he
//!   reaches twelve cells, hits armour three times as hard as in 1995, and
//!   guides the rocket in, however the target moves ([`AIMED_ROCKET`]). With
//!   the fog or at night he has a thermal sight, as the Abrams has, which
//!   sweeps until there's an enemy to keep it on. Any walk, and he has to
//!   set up again;
//! - enemy shots landing near him shake him for [`SHAKEN`] ticks: he can't
//!   begin to set up, and set up, he misses as if he weren't;
//! - on soldiers close by he uses a sidearm ([`SIDEARM`]), also while the
//!   next rocket is loaded. A rifleman still beats him.

use crate::coord::{Coordinate, direction, distance};
use crate::dir::Dir;
use crate::infantry::FEAR_ANXIOUS;
use crate::layer::ObjectRef;
use crate::target::Target;
use crate::world::World;
use td_data::{AIMED_ROCKET, DO_GET_UP, DO_LIE_DOWN, SIDEARM, SNAP_ROCKET, WeaponType};

/// How long he must have stood still to set up: three seconds.
const SETTLE: u32 = 3 * crate::logic::TICKS_PER_SECOND as u32;

/// How long a near shot shakes him: two seconds.
const SHAKEN: u32 = 2 * crate::logic::TICKS_PER_SECOND as u32;

/// How near a shot must land to shake him, in leptons (a cell and a half).
const SHAKE_RANGE: i32 = 0x0180;

/// Of a hundred rockets fired from the shoulder, or shaken, how many hit.
const SNAP_HITS: i32 = 50;

/// The same at soldiers, however he fires: they're small, and scatter.
const HITS_ON_SOLDIERS: i32 = 25;

/// Ticks after a rocket until he has his sidearm in hand.
const DRAW: i32 = 15;

/// How far his sight turns in a tick.
const TURN: i32 = 4;

/// A rocket soldier's state.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Rocketeer {
    /// The frame he last walked.
    pub walked: u32,
    /// Lying down with the launcher set up.
    pub is_set_up: bool,
    /// The frame the next rocket is loaded.
    pub loaded: u32,
    /// The frame he's steady again.
    pub steady: u32,
    /// Which way his sight points, and the middle of its sweep.
    pub aim: Dir,
    pub front: Dir,
}

impl World {
    /// The object is a rocket soldier, under these rules.
    pub(crate) fn is_rocketeer(&self, object: ObjectRef) -> bool {
        self.rules.long_guns
            && matches!(object, ObjectRef::Infantry(i) if self.infantry[i].class().name == "E3")
    }

    /// He has the launcher set up.
    pub(crate) fn is_set_up(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Infantry(i) if self.infantry[i].rocketeer.is_set_up)
    }

    /// What a rocket soldier would fire at his target now.
    pub(crate) fn rocketeer_weapon(&self, id: usize) -> i8 {
        let target = self.infantry[id].tar_com;
        if let Some(target @ Target::Object(ObjectRef::Infantry(_))) = target
            && self.target_legal(Some(target))
            && self.rocketeer_away(id, target) <= self.reach_of_number(id, SIDEARM)
        {
            SIDEARM
        } else if self.infantry[id].rocketeer.is_set_up {
            AIMED_ROCKET
        } else {
            SNAP_ROCKET
        }
    }

    fn reach_of_number(&self, id: usize, weapon: i8) -> i32 {
        let weapon = WeaponType::get(weapon).expect("it's one of the new weapons");
        self.reach_of(ObjectRef::Infantry(id), weapon)
    }

    fn rocketeer_away(&self, id: usize, target: Target) -> i32 {
        let building = match target {
            Target::Object(o) => self.building_reach(o),
            Target::Cell(_) => 0,
        };
        distance(
            self.fire_coord(ObjectRef::Infantry(id), 0),
            self.target_coord(target),
        ) - building
    }

    /// How far he can reach, once set up: where he stops to fight.
    pub(crate) fn rocketeer_reach(&self, id: usize) -> i32 {
        self.reach_of_number(id, AIMED_ROCKET)
    }

    /// Whether he has to wait: for the next rocket, or until he's set up to
    /// fire this far.
    pub(crate) fn rocketeer_waits(&self, id: usize, target: Target) -> bool {
        let weapon = self.rocketeer_weapon(id);
        weapon != SIDEARM
            && (self.frame < self.infantry[id].rocketeer.loaded
                || self.rocketeer_away(id, target) > self.reach_of_number(id, weapon))
    }

    /// What he fires is guided to its target: set up, he keeps his sight on
    /// it.
    pub(crate) fn guides(&self, object: ObjectRef, weapon: &WeaponType) -> bool {
        self.is_set_up(object) && weapon.name == "AIMED_ROCKET"
    }

    /// Of a hundred `weapon`s of a rocket soldier's at the target, how many
    /// hit.
    pub(crate) fn rocket_hits(&self, id: usize, weapon: &WeaponType, target: Target) -> i32 {
        if matches!(target, Target::Object(ObjectRef::Infantry(_))) {
            HITS_ON_SOLDIERS
        } else if weapon.name == "AIMED_ROCKET" && self.frame >= self.infantry[id].rocketeer.steady
        {
            100
        } else {
            SNAP_HITS
        }
    }

    /// A rocket he fires now misses.
    pub(crate) fn rocket_misses(&mut self, id: usize, weapon: &WeaponType, target: Target) -> bool {
        let hits = self.rocket_hits(id, weapon, target);
        hits < 100 && self.rand.irandom(1, 100) > hits
    }

    /// He has fired `weapon`: a rocket takes its time to load, but he has
    /// his sidearm meanwhile.
    pub(crate) fn rocketeer_fired(&mut self, id: usize, weapon: i8) {
        if weapon != SIDEARM {
            let soldier = &mut self.infantry[id];
            soldier.rocketeer.loaded = self.frame + soldier.arms.arm.max(0) as u32;
            soldier.arms.arm = soldier.arms.arm.min(DRAW);
        }
    }

    /// A shot of `source`'s lands at `at`, and shakes its enemies' rocket
    /// soldiers near it.
    pub(crate) fn shake_rocketeers(&mut self, at: Coordinate, source: Option<ObjectRef>) {
        if !self.rules.long_guns {
            return;
        }
        let Some(house) = source.and_then(|s| self.owner_of(s)) else {
            return;
        };
        for id in self.infantry.ids().to_vec() {
            let soldier = &self.infantry[id];
            if soldier.foot.is_down
                && self.is_rocketeer(ObjectRef::Infantry(id))
                && !self.is_ally(house, Some(soldier.house))
                && distance(at, soldier.coord) <= SHAKE_RANGE
            {
                self.infantry[id].rocketeer.steady = self.frame + SHAKEN;
            }
        }
    }

    /// A rocket soldier's turn: he sets up once he has stood still a while,
    /// packs up to walk, and looks around.
    pub(crate) fn rocketeer_ai(&mut self, id: usize) {
        let object = ObjectRef::Infantry(id);
        if !self.is_rocketeer(object) {
            // The rule was turned off.
            if self.is_set_up(object) {
                self.pack_up(id);
            }
            return;
        }
        let frame = self.frame;
        let soldier = &mut self.infantry[id];
        if soldier.strength <= 0 {
            return;
        }
        if soldier.foot.is_driving || soldier.nav_com.is_some() {
            soldier.rocketeer.walked = frame;
            if soldier.rocketeer.is_set_up {
                self.pack_up(id);
            }
            return;
        }
        let rocketeer = &soldier.rocketeer;
        if !rocketeer.is_set_up {
            if soldier.is_firing || frame < rocketeer.steady || frame < rocketeer.walked + SETTLE {
                return;
            }
            if !soldier.is_prone && !self.infantry_do_action(id, DO_LIE_DOWN, false) {
                return;
            }
            let soldier = &mut self.infantry[id];
            soldier.rocketeer.is_set_up = true;
            soldier.rocketeer.aim = soldier.facing;
            soldier.rocketeer.front = soldier.facing;
            self.look(object, false);
        }
        // His sight follows his target, or whoever is about, or sweeps.
        let target = self.infantry[id]
            .tar_com
            .filter(|&t| self.target_legal(Some(t)));
        let desired = match target {
            Some(t) => {
                let dir = direction(self.center_coord_of(object), self.target_coord(t));
                self.infantry[id].rocketeer.front = dir;
                dir
            }
            None => match self.scan(object) {
                Some(dir) => dir,
                None => return,
            },
        };
        let soldier = &mut self.infantry[id];
        let off = i32::from(desired.wrapping_sub(soldier.rocketeer.aim) as i8);
        let aim = i32::from(soldier.rocketeer.aim) + off.clamp(-TURN, TURN);
        soldier.rocketeer.aim = aim as Dir;
        if !soldier.is_firing {
            // One of eight ways, as soldiers are drawn.
            soldier.facing = soldier.rocketeer.aim.wrapping_add(16) & 0xE0;
        }
    }

    /// He gets up, the launcher on his shoulder.
    fn pack_up(&mut self, id: usize) {
        let soldier = &mut self.infantry[id];
        soldier.rocketeer.is_set_up = false;
        if soldier.is_prone && soldier.fear < FEAR_ANXIOUS {
            self.infantry_do_action(id, DO_GET_UP, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fog::Rules;
    use td_data::Theater;
    use td_formats::Profile;

    /// A GDI rocket soldier, and Nod's `foe` so many cells east of him.
    fn standoff(foe: &str, away: usize, long_guns: bool) -> World {
        let at = 1300 + away;
        let foe = match foe {
            "E1" => format!("1=BadGuy,E1,256,{at},0,Sleep,192,None\r\n"),
            _ => format!("[UNITS]\r\n0=BadGuy,{foe},256,{at},192,Sleep,None\r\n"),
        };
        let ini = Profile::new(
            format!(
                "[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
                 0=GoodGuy,E3,256,1300,0,Guard,64,None\r\n{foe}"
            )
            .as_bytes(),
        );
        let mut world = World::for_scenario("ROCKETS", &ini, Theater::Temperate);
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        for id in world.units.ids().to_vec() {
            world.units[id].discovered = u16::MAX;
        }
        for id in world.infantry.ids().to_vec() {
            world.infantry[id].discovered = u16::MAX;
        }
        world.set_rules(Rules {
            long_guns,
            ..Rules::default()
        });
        world
    }

    #[test]
    fn he_sets_up_where_he_stops_and_then_reaches_further() {
        let mut world = standoff("LTNK", 11, true);
        for _ in 0..SETTLE {
            world.tick(&[]);
        }
        assert!(!world.infantry[0].rocketeer.is_set_up);
        assert_eq!(world.units[0].strength, 300, "too far from the shoulder");
        for _ in 0..200 {
            world.tick(&[]);
        }
        assert!(world.infantry[0].rocketeer.is_set_up && world.infantry[0].is_prone);
        assert!(world.units[0].strength < 300, "in reach now");
        // Sent off, he gets up and starts over.
        world.assign_destination(ObjectRef::Infantry(0), Some(Target::Cell(1360)));
        world.tick(&[]);
        assert!(!world.infantry[0].rocketeer.is_set_up && !world.infantry[0].is_prone);
    }

    #[test]
    fn an_aimed_rocket_follows_its_target() {
        // Ten cells east, then driving south across his front.
        let mut world = standoff("LTNK", 10, true);
        world.infantry[0].rocketeer.is_set_up = true;
        world.infantry[0].is_prone = true;
        let tank = ObjectRef::Unit(0);
        world.assign_mission(tank, crate::mission::Mission::Move);
        world.assign_destination(tank, Some(Target::Cell(1310 + 64 * 10)));
        for _ in 0..80 {
            world.tick(&[]);
        }
        assert!(!world.infantry[0].foot.is_driving);
        assert_eq!(world.units[0].strength, 300 - 90);
    }

    #[test]
    fn without_the_rule_he_is_the_originals() {
        let mut world = standoff("LTNK", 11, false);
        for _ in 0..300 {
            world.tick(&[]);
        }
        assert!(!world.infantry[0].rocketeer.is_set_up);
        assert!(!world.infantry[0].is_prone);
        assert_eq!(world.units[0].strength, 300);
        let me = ObjectRef::Infantry(0);
        assert_eq!(world.weapon(me, 0).unwrap().name, "DRAGON");
        assert_eq!(world.full_range(me, 0), 4 * 256);
    }

    #[test]
    fn near_shots_keep_him_from_setting_up_and_spoil_his_aim() {
        let mut world = standoff("LTNK", 11, true);
        let tank = Some(ObjectRef::Unit(0));
        let at = world.infantry[0].coord;
        for _ in 0..200 {
            world.shake_rocketeers(at, tank);
            world.tick(&[]);
        }
        assert!(!world.infantry[0].rocketeer.is_set_up);
        for _ in 0..SHAKEN + 2 {
            world.tick(&[]);
        }
        assert!(world.infantry[0].rocketeer.is_set_up);
        let rocket = WeaponType::get(AIMED_ROCKET).unwrap();
        let on = Target::Object(ObjectRef::Unit(0));
        let misses = |world: &mut World| {
            (0..400)
                .filter(|_| world.rocket_misses(0, rocket, on))
                .count()
        };
        assert_eq!(misses(&mut world), 0);
        world.shake_rocketeers(at, Some(ObjectRef::Infantry(0)));
        assert_eq!(misses(&mut world), 0, "his own side's don't");
        world.shake_rocketeers(at, tank);
        assert!((140..260).contains(&misses(&mut world)));
    }

    #[test]
    fn soldiers_close_by_get_the_sidearm() {
        let mut near = standoff("E1", 2, true);
        near.infantry[0].tar_com = Some(Target::Object(ObjectRef::Infantry(1)));
        assert_eq!(near.rocketeer_weapon(0), SIDEARM);
        let mut far = standoff("E1", 7, true);
        far.infantry[0].tar_com = Some(Target::Object(ObjectRef::Infantry(1)));
        assert_eq!(far.rocketeer_weapon(0), SNAP_ROCKET);
        // A rocket on its way, he needn't wait to use it.
        near.infantry[0].arms.arm = 90;
        near.rocketeer_fired(0, SNAP_ROCKET);
        assert_eq!(near.infantry[0].arms.arm, DRAW);
        let target = Target::Object(ObjectRef::Infantry(1));
        assert!(!near.rocketeer_waits(0, target));
    }

    #[test]
    fn far_off_soldiers_are_hit_in_the_end() {
        for away in [6, 9] {
            let mut world = standoff("E1", away, true);
            for _ in 0..4000 {
                world.tick(&[]);
            }
            assert!(world.infantry.get(1).is_none(), "{away} cells off");
        }
    }
}
