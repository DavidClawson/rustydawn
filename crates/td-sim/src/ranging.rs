//! How near to fight: part of long guns (see [`crate::guns`]). In the
//! original whoever attacks goes as near as its weapon reaches, whatever
//! it's up against.
//!
//! With long guns a shot from near hits more often and harder, the other's
//! too, and some reach further than others. So an attacker whose weapon
//! depends on the distance weighs up each distance against the enemy it's
//! after: how fast it would kill it from there, over how fast it would be
//! killed. It stops at the furthest that's nearly as good as the best
//! ([`WORTH_IT`]), since going nearer costs time under fire. Two things
//! keep it from fooling itself:
//!
//! - an enemy that reaches less far will come nearer, so standing out of its
//!   reach is no safer;
//! - from one that reaches further there's no standing off: it goes in to
//!   where most of its shots hit.
//!
//! So tanks fight each other from afar, but go in on a Humvee or on
//! soldiers, and a rifleman runs up to a rocket soldier or a harvester.

use crate::guns::near_enough;
use crate::layer::ObjectRef;
use crate::target::Target;
use crate::world::World;
use td_data::{AIMED_ROCKET, SIDEARM, WEAPON_NONE, WeaponType};

/// How much better it must be nearer to go there, in percent.
const WORTH_IT: i64 = 150;

/// What else on a battlefield might be shooting at it, whoever it's after:
/// it dies in so many ticks of this (over 5 minutes). This and
/// [`WORTH_IT`] did best of 16 pairs in `td-headless brains`, one side with
/// this rule and one without.
const OTHERS: i64 = 320 * crate::logic::TICKS_PER_SECOND as i64;

/// The distances weighed up are this far apart, in leptons: half a cell.
const STEP: i32 = 0x80;

/// The nearest worth going, in leptons: a cell.
const NEAREST: i32 = 0x100;

impl World {
    /// How much of `target`'s strength `object` takes from `away` in a
    /// hundred thousand ticks, over what it has left, in thousandths.
    fn toll(&self, object: ObjectRef, target: ObjectRef, away: i32) -> i64 {
        let (primary, secondary) = self.weapons_of(object);
        let weapons = if !self.is_rocketeer(object) {
            [primary, secondary]
        } else if matches!(target, ObjectRef::Infantry(_))
            && WeaponType::get(SIDEARM).is_some_and(|w| away <= self.reach_of(object, w))
        {
            [SIDEARM, WEAPON_NONE]
        } else {
            [AIMED_ROCKET, WEAPON_NONE]
        };
        let best = weapons
            .into_iter()
            .filter_map(WeaponType::get)
            .filter(|w| away <= self.reach_of(object, w))
            .map(|w| {
                let (damage, hits, every) = self.effect_from(object, w, target, away);
                damage * hits * 1000 / every.max(1)
            })
            .max();
        best.unwrap_or(0) * 1000 / i64::from(self.strength_of(target)).max(1)
    }

    /// How near `object` likes to be to `target` to fight it, up to `reach`.
    pub(crate) fn good_range(&self, object: ObjectRef, target: ObjectRef, reach: i32) -> i32 {
        let (primary, secondary) = self.weapons_of(target);
        let theirs = [primary, secondary]
            .into_iter()
            .filter_map(WeaponType::get)
            .map(|w| self.reach_of(target, w))
            .max()
            .unwrap_or(0);
        if theirs > reach {
            return near_enough(reach);
        }
        // A hundred percent of it in that many ticks, as `toll` counts.
        let others = 100 * 1000 * 1000 / OTHERS;
        let worth = |away: i32| {
            let mine = self.toll(object, target, away);
            mine * 1000 / (self.toll(target, object, away.min(theirs)) + others)
        };
        let places = || {
            (0..)
                .map(|n| reach - n * STEP)
                .take_while(|&d| d >= NEAREST)
        };
        let best = places().map(worth).max().unwrap_or(0);
        places()
            .find(|&d| worth(d) * WORTH_IT >= best * 100)
            .unwrap_or(reach)
    }

    /// The same for anything that can be a target, if it can fight back.
    pub(crate) fn good_range_to(
        &self,
        object: ObjectRef,
        target: Option<Target>,
        reach: i32,
    ) -> Option<i32> {
        match target {
            Some(Target::Object(o)) if Self::is_techno(o) && self.strength_of(o) > 0 => {
                Some(self.good_range(object, o, reach))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fog::Rules;
    use td_data::Theater;
    use td_formats::Profile;

    /// How near, in leptons, GDI's `me` goes to Nod's `foe`.
    fn near(me: &str, foe: &str) -> i32 {
        let line = |house: &str, name: &str, cell: i32| {
            if name.starts_with('E') {
                format!("[INFANTRY]\r\n0={house},{name},256,{cell},0,Sleep,64,None\r\n")
            } else {
                format!("[UNITS]\r\n0={house},{name},256,{cell},64,Sleep,None\r\n")
            }
        };
        // (Each in its own section's list: the second of a kind is number 1.)
        let (a, b) = (line("GoodGuy", me, 1290), line("BadGuy", foe, 1305));
        let same = me.starts_with('E') == foe.starts_with('E');
        let b = if same {
            b.split_once("\r\n0=")
                .map(|x| format!("1={}", x.1))
                .unwrap()
        } else {
            b
        };
        let ini = Profile::new(format!("[Basic]\r\nPlayer=GoodGuy\r\n{a}{b}").as_bytes());
        let mut world = World::for_scenario("RANGING", &ini, Theater::Temperate);
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.set_rules(Rules {
            long_guns: true,
            ..Rules::default()
        });
        let object = |name: &str, id: usize| {
            if name.starts_with('E') {
                ObjectRef::Infantry(id)
            } else {
                ObjectRef::Unit(id)
            }
        };
        let (me, foe) = (object(me, 0), object(foe, usize::from(same)));
        let reach = world.reach_of(me, world.weapon(me, 0).unwrap());
        world.good_range(me, foe, reach)
    }

    #[test]
    fn it_depends_on_the_enemy() {
        const CELL: i32 = 256;
        // Tanks shoot it out from afar, but go in on what's no match.
        assert!(near("MTNK", "MTNK") > 8 * CELL);
        assert!(near("MTNK", "JEEP") < 6 * CELL);
        // No standing off from a longer gun.
        assert!(near("LTNK", "ABRAMS") < near("LTNK", "LTNK"));
        // Riflemen run up to a rocket soldier, and right up to what can't
        // fight back.
        assert!(near("E1", "E3") < near("E1", "E1"));
        assert!(near("E1", "HARV") < 2 * CELL);
    }
}
