//! The Abrams's machine gun, which the original never had: a .50 fixed beside
//! the main gun, so it points where the turret does, but with its own rate of
//! fire.
//!
//! It's for soldiers. While the main gun reloads, the turret swings onto the
//! nearest soldier in the machine gun's reach, and back in time for the next
//! shell. With nothing but soldiers about, the main gun holds its fire while
//! they're in that reach.

use crate::combat::{FireError, MASK_INFANTRY, THREAT_INFANTRY, THREAT_RANGE, THREAT_VEHICLES};
use crate::coord::distance;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// How often, in ticks, the main gun looks for something better than
/// soldiers.
const LOOK_AGAIN: u32 = 10;

/// The turret goes back to the main gun's target this many ticks before the
/// gun is loaded: enough for half a turn.
const SWING_BACK: i32 = 26;

impl World {
    /// The machine gun's turn, before the main gun's. Returns whether the
    /// turret is busy with it, so the main gun doesn't get a turn.
    pub(crate) fn coax_ai(&mut self, id: usize) -> bool {
        let object = ObjectRef::Unit(id);
        if self.units[id].is_in_limbo || self.units[id].strength <= 0 {
            return false;
        }
        let tar_com = self.units[id].tar_com;
        if !self.target_legal(tar_com) {
            return false;
        }
        let after_soldier = matches!(tar_com, Some(Target::Object(ObjectRef::Infantry(_))));
        if after_soldier {
            if !self.in_range_target(object, tar_com, 1, true) {
                return false;
            }
            // Anything better for the main gun?
            let ordered = self.units[id].missions.current == Some(Mission::Attack);
            // (With long guns, everyone looks: see `choice`.)
            if !ordered && !self.rules.long_guns && self.frame.is_multiple_of(LOOK_AGAIN) {
                let better = self.techno_greatest_threat(object, THREAT_RANGE | THREAT_VEHICLES);
                if better.is_some() {
                    self.assign_target(object, better);
                    return false;
                }
            }
            self.fire_coax(id, tar_com);
            return true;
        }
        if self.units[id].arms.arm > SWING_BACK
            && let Some(soldier) = self.soldier_to_shoot(id)
        {
            self.fire_coax(id, Some(Target::Object(soldier)));
            return true;
        }
        // Back to the main gun's target, loaded or not.
        if self.units[id].arms.arm != 0 {
            let dir = self.direction_to(object, tar_com.expect("it's a legal one"));
            self.units[id].turret_facing.desired = dir;
        }
        false
    }

    /// The nearest enemy soldier it can reach and see, or with long guns the
    /// worst.
    fn soldier_to_shoot(&self, id: usize) -> Option<ObjectRef> {
        let me = ObjectRef::Unit(id);
        let range = self.full_range(me, 1);
        if self.rules.long_guns {
            return self.worst_threat(me, THREAT_INFANTRY, MASK_INFANTRY, range);
        }
        let here = self.center_coord_of(me);
        self.infantry
            .iter()
            .filter(|(_, s)| s.strength > 0 && s.house != House::Neutral)
            .map(|(i, _)| ObjectRef::Infantry(i))
            .filter(|&s| {
                self.evaluate_object(me, THREAT_INFANTRY, MASK_INFANTRY, range, s)
                    .is_some()
            })
            .min_by_key(|&s| distance(here, self.center_coord_of(s)))
    }

    /// Turns the turret on the target, and fires if it's there and loaded,
    /// leaving the main gun's loading alone.
    fn fire_coax(&mut self, id: usize, target: Option<Target>) {
        let object = ObjectRef::Unit(id);
        let dir = self.direction_to(object, target.expect("it has one"));
        self.units[id].turret_facing.desired = dir;
        if self.frame < self.units[id].coax_ready {
            return;
        }
        let arms = self.units[id].arms;
        self.units[id].arms.arm = 0;
        let fired = self.can_fire(object, target, 1) == FireError::Ok
            && self.fire_at(object, target, 1).is_some();
        let kills = self.units[id].arms.kills;
        self.units[id].arms = arms;
        self.units[id].arms.kills = kills;
        if fired {
            let rof = self.weapon(object, 1).map_or(0, |w| u32::from(w.rof));
            self.units[id].coax_ready = self.frame + rof;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_data::Theater;
    use td_formats::Profile;

    /// An Abrams on guard, a rifleman three cells off and, with `tank`, a
    /// light tank as near; what's heard in 100 ticks, and the world then.
    fn fight(tank: bool) -> (World, Vec<String>) {
        let tank = match tank {
            true => "1=BadGuy,LTNK,256,1686,192,Sleep,None\r\n",
            false => "",
        };
        let ini = Profile::new(
            format!(
                "[Basic]\r\nPlayer=GoodGuy\r\n\
                 [INFANTRY]\r\n0=BadGuy,E1,256,1558,0,Sleep,192,None\r\n\
                 [UNITS]\r\n0=GoodGuy,ABRAMS,256,1555,64,Guard,None\r\n{tank}"
            )
            .as_bytes(),
        );
        let mut world = World::for_scenario("ABRAMS", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.infantry[0].discovered = u16::MAX;
        for id in world.units.ids().to_vec() {
            world.units[id].discovered = u16::MAX;
        }
        let mut heard = Vec::new();
        for _ in 0..100 {
            world.tick(&[]);
            heard.extend(world.take_sounds().iter().map(|s| s.file_name()));
        }
        (world, heard)
    }

    #[test]
    fn soldiers_get_the_machine_gun_alone() {
        let (world, heard) = fight(false);
        let shots = |gun: &str| heard.iter().filter(|s| s.starts_with(gun)).count();
        assert!(shots("FIFTY") >= 2, "{heard:?}");
        assert_eq!(shots("ABGUN"), 0, "{heard:?}");
        assert!(world.infantry.is_empty() || world.infantry[0].strength < 50);
    }

    #[test]
    fn both_guns_are_kept_busy() {
        let (world, heard) = fight(true);
        let shots = |gun: &str| heard.iter().filter(|s| s.starts_with(gun)).count();
        assert!(shots("FIFTY") >= 2, "{heard:?}");
        assert!(shots("ABGUN") >= 1, "{heard:?}");
        assert!(world.units[1].strength < 300);
    }
}
