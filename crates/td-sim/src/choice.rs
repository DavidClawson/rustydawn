//! Whom to shoot first: part of long guns (see [`crate::guns`]), and not how
//! the original chose. There a target's worth is the same to everyone: its
//! gun's damage, reach and rate of fire, and a reward for its type; and of
//! those in range, whoever looks takes the last one found, and keeps to it.
//!
//! With long guns, on both sides, what's in range is ranked by
//!
//! - the harm it does: how much, in money, of what it's aiming at (or else
//!   of whoever is looking) it would destroy in a minute, going by its
//!   weapon, the other's armour, and the distance. A rocket soldier
//!   standing still counts as set up: that's what he's about to be;
//! - over the time it takes the one looking to kill it, with the weapons it
//!   has.
//!
//! So a tank takes on the rocket soldier lining up on it before the buggy
//! that only scratches it, and a rifleman leaves the tank for the soldiers
//! next to it. Once a second everyone looks again, and changes over to
//! something much worse than what they're on: on guard, or the computer's
//! also on the way to something else. The player's orders stand.

use crate::combat::{THREAT_RANGE, WEAPON_NIKE, modify_damage};
use crate::coord::distance;
use crate::layer::ObjectRef;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;
use td_data::{AIMED_ROCKET, SIDEARM, SNAP_ROCKET, WEAPON_NONE, WeaponType};

/// How often everyone looks again, in ticks.
const LOOK_AGAIN: usize = 15;

/// How much worse something else must be to change over to it, in percent.
const WORSE: i64 = 150;

/// What can't reach yet counts for one part in this many.
const NOT_YET: i64 = 4;

/// What soldiers count for to the Abrams's main gun: one part in this many,
/// so after any vehicle that does harm.
const LAST: i64 = 10_000;

/// Ticks in a minute.
const MINUTE: i64 = 60 * crate::logic::TICKS_PER_SECOND as i64;

/// How badly something wants shooting. Anything that does harm comes before
/// anything that doesn't.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Threat {
    does_harm: bool,
    score: i64,
}

impl World {
    /// What `object` has to fire at `target`: one or two weapons.
    fn weapons_for(
        &self,
        object: ObjectRef,
        target: ObjectRef,
    ) -> [Option<&'static WeaponType>; 2] {
        if let ObjectRef::Infantry(i) = object
            && self.is_rocketeer(object)
        {
            let sidearm = WeaponType::get(SIDEARM).expect("it's one of the new weapons");
            let away = self.away(object, target);
            let rocketeer = &self.infantry[i];
            let weapon = if matches!(target, ObjectRef::Infantry(_))
                && away <= self.reach_of(object, sidearm)
            {
                SIDEARM
            } else if rocketeer.foot.is_driving {
                SNAP_ROCKET
            } else {
                AIMED_ROCKET
            };
            return [WeaponType::get(weapon), None];
        }
        let (primary, secondary) = self.weapons_of(object);
        [primary, secondary].map(|w| {
            let weapon = WeaponType::get(w)?;
            let fits = match target {
                ObjectRef::Aircraft(a) if self.aircraft[a].altitude > 0 => {
                    weapon.bullet().is_antiaircraft
                }
                _ => w != WEAPON_NIKE,
            };
            fits.then_some(weapon)
        })
    }

    fn away(&self, object: ObjectRef, target: ObjectRef) -> i32 {
        let to = self.target_coord(Target::Object(target));
        (distance(self.center_coord_of(object), to) - self.building_reach(target)).max(0)
    }

    /// What `weapon` does to `target` in a hundred shots, how many of which
    /// hit, and the ticks from one to the next.
    fn effect(&self, object: ObjectRef, weapon: &WeaponType, target: ObjectRef) -> (i64, i64, i64) {
        self.effect_from(object, weapon, target, self.away(object, target))
    }

    /// The same from `away`, wherever it is now.
    pub(crate) fn effect_from(
        &self,
        object: ObjectRef,
        weapon: &WeaponType,
        target: ObjectRef,
        away: i32,
    ) -> (i64, i64, i64) {
        let (attack, hits) = self.expected(object, weapon, target, away);
        let armor = self.max_strength_and_armor(target).1;
        let warhead = weapon.bullet().warhead;
        let attack = attack * self.armour_percent(target, object, warhead) / 100;
        let mut damage = modify_damage(attack, warhead, armor, 0);
        if matches!(target, ObjectRef::Infantry(i) if self.infantry[i].is_prone) {
            damage /= 2;
        }
        let twice = match object {
            ObjectRef::Unit(i) => self.units[i].class().is_two_shooter,
            ObjectRef::Building(i) => self.buildings[i].class().is_two_shooter,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().is_two_shooter,
            _ => false,
        };
        let rof = i64::from(weapon.rof).max(1);
        let every = if twice { (rof / 2).max(1) } else { rof };
        let damage = i64::from(damage) * i64::from(weapon.burst());
        (damage, i64::from(hits), every)
    }

    /// How much of `target`, in money, `object` would destroy in a minute.
    fn harm(&self, object: ObjectRef, target: ObjectRef) -> i64 {
        let full = i64::from(self.max_strength_and_armor(target).0).max(1);
        let cost = match target {
            ObjectRef::Infantry(i) => self.infantry[i].class().cost,
            ObjectRef::Unit(i) => self.units[i].class().cost,
            ObjectRef::Building(i) => self.buildings[i].class().cost,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().cost,
            _ => return 0,
        };
        let away = self.away(object, target);
        self.weapons_for(object, target)
            .into_iter()
            .flatten()
            .map(|weapon| {
                let (damage, hits, every) = self.effect(object, weapon, target);
                let harm = damage * hits * MINUTE * i64::from(cost) / (100 * every * full);
                if away > self.reach_of(object, weapon) {
                    harm / NOT_YET
                } else {
                    harm
                }
            })
            .max()
            .unwrap_or(0)
    }

    /// How long, in ticks, `object` takes to kill `target`, if it can.
    fn time_to_kill(&self, object: ObjectRef, target: ObjectRef) -> Option<i64> {
        let left = i64::from(self.strength_of(target)).max(1);
        let away = i64::from(self.away(object, target));
        self.weapons_for(object, target)
            .into_iter()
            .flatten()
            .filter_map(|weapon| {
                let (damage, hits, every) = self.effect(object, weapon, target);
                if damage <= 0 || hits <= 0 {
                    return None;
                }
                let shots = (left + damage - 1) / damage;
                let time = shots * every * 100 / hits;
                // Out of reach, it has to get there first.
                let reach = i64::from(self.reach_of(object, weapon)).max(1);
                Some(time * away.max(reach) / reach)
            })
            .min()
    }

    /// How badly `target` wants shooting by `me`.
    pub(crate) fn threat_of(&self, me: ObjectRef, target: ObjectRef) -> Threat {
        let Some(time) = self.time_to_kill(me, target) else {
            return Threat {
                does_harm: false,
                score: 0,
            };
        };
        let house = self.owner_of(me).expect("technos have owners");
        let mut harm = self.harm(target, me);
        if let Some(Target::Object(victim)) = self.tar_com_of(target)
            && victim != me
            && Self::is_techno(victim)
            && self.is_ally(house, self.owner_of(victim))
        {
            harm = harm.max(self.harm(target, victim));
        }
        let reward = i64::from(self.reward_of(target));
        let mut score = ((harm * 8 + reward + 1) << 20) / time.max(1);
        // The Abrams's machine gun sees to soldiers while the main gun
        // reloads: the main gun is for the rest, if there is any.
        if let ObjectRef::Unit(u) = me
            && self.units[u].class().has_coax()
            && matches!(target, ObjectRef::Infantry(_))
        {
            score /= LAST;
        }
        Threat {
            does_harm: harm > 0,
            score: score.max(1),
        }
    }

    /// Whether `me` chooses whom to shoot this way: not aircraft, nor the
    /// SAM site, which only has aircraft to choose from.
    pub(crate) fn weighs_threats(&self, me: ObjectRef) -> bool {
        self.rules.long_guns
            && match me {
                ObjectRef::Infantry(_) | ObjectRef::Unit(_) => self.weapons_of(me).0 != WEAPON_NONE,
                ObjectRef::Building(b) => {
                    let class = self.buildings[b].class();
                    class.primary != WEAPON_NONE && class.name != "SAM"
                }
                _ => false,
            }
    }

    /// The worst threat to `me` there is within `range` (0: in its
    /// weapons'), of those the scan wants; the nearest of equals.
    pub(crate) fn worst_threat(
        &self,
        me: ObjectRef,
        method: u16,
        mask: u32,
        range: i32,
    ) -> Option<ObjectRef> {
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        let vehicles = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let buildings = self.buildings.ids().iter().map(|&i| ObjectRef::Building(i));
        let aircraft = self.aircraft.ids().iter().map(|&i| ObjectRef::Aircraft(i));
        let mut worst: Option<((Threat, i32), ObjectRef)> = None;
        for object in soldiers.chain(vehicles).chain(buildings).chain(aircraft) {
            if self.strength_of(object) <= 0
                || self
                    .evaluate_object(me, method, mask, range, object)
                    .is_none()
            {
                continue;
            }
            let rank = (self.threat_of(me, object), -self.away(me, object));
            if worst.is_none_or(|w| rank > w.0) {
                worst = Some((rank, object));
            }
        }
        worst.map(|w| w.1)
    }

    /// The worst that `me` can reach now, if it does any harm.
    fn danger_in_reach(&mut self, me: ObjectRef) -> Option<(ObjectRef, Threat)> {
        let Some(Target::Object(worst)) = self.greatest_threat(me, THREAT_RANGE) else {
            return None;
        };
        let threat = self.threat_of(me, worst);
        threat.does_harm.then_some((worst, threat))
    }

    /// A hunter deals with what can hurt it here before it goes after
    /// anything further off.
    pub(crate) fn danger_first(&mut self, me: ObjectRef) -> Option<Target> {
        if !self.weighs_threats(me) {
            return None;
        }
        self.danger_in_reach(me).map(|d| Target::Object(d.0))
    }

    /// It's shooting at something that does harm: its team lets it finish.
    pub(crate) fn is_fighting_danger(&self, me: ObjectRef) -> bool {
        let target = self.tar_com_of(me);
        self.weighs_threats(me)
            && self.target_legal(target)
            && matches!(target, Some(Target::Object(o)) if Self::is_techno(o)
                && !self.is_ally(self.owner_of(me).expect("technos have owners"), self.owner_of(o))
                && self.threat_of(me, o).does_harm)
            && self.in_range_target(me, target, 0, true)
    }

    /// Whether it may change its target: it has one, and nobody told it to
    /// take that.
    fn may_look_again(&self, me: ObjectRef) -> bool {
        if !self.weighs_threats(me) || self.in_limbo(me) || self.strength_of(me) <= 0 {
            return false;
        }
        let target = self.tar_com_of(me);
        if !self.target_legal(target) {
            return false;
        }
        // Not a wall in its way, nor the spot it lost sight of something.
        if !matches!(target, Some(Target::Object(_))) {
            return false;
        }
        // A tank about to run a soldier down does so.
        if matches!(me, ObjectRef::Unit(_)) && self.nav_com_of(me) == target {
            return false;
        }
        if matches!(me, ObjectRef::Building(_)) {
            return true;
        }
        let human = self.is_human(self.owner_of(me).expect("technos have owners"));
        self.missions(me).is_some_and(|m| {
            m.suspended.is_none()
                && match m.current {
                    Some(Mission::Guard | Mission::GuardArea | Mission::Hunt) => true,
                    Some(Mission::Attack | Mission::Move) => !human,
                    _ => false,
                }
        })
    }

    /// Once a second, everyone changes over to a much worse threat than what
    /// they're shooting at (or on their way to), if there is one in reach.
    pub(crate) fn look_for_worse(&mut self) {
        if !self.rules.long_guns {
            return;
        }
        let now = self.frame as usize;
        let turn = |id: &usize| (now + id).is_multiple_of(LOOK_AGAIN);
        let soldiers = self.infantry.ids().iter().copied().filter(turn);
        let vehicles = self.units.ids().iter().copied().filter(turn);
        let buildings = self.buildings.ids().iter().copied().filter(turn);
        let all: Vec<ObjectRef> = soldiers
            .map(ObjectRef::Infantry)
            .chain(vehicles.map(ObjectRef::Unit))
            .chain(buildings.map(ObjectRef::Building))
            .collect();
        for me in all {
            if !self.may_look_again(me) {
                continue;
            }
            let Some(Target::Object(current)) = self.tar_com_of(me) else {
                continue;
            };
            let Some((worst, threat)) = self.danger_in_reach(me) else {
                continue;
            };
            if worst == current {
                continue;
            }
            let on = self.threat_of(me, current);
            let in_reach = self.in_range_target(me, Some(Target::Object(current)), 0, true);
            if in_reach && on.does_harm && threat.score * 100 < on.score * WORSE {
                continue;
            }
            self.assign_target(me, Some(Target::Object(worst)));
            // Whoever was on the way to the other one fights from here, or
            // from as near as it likes to be.
            if matches!(me, ObjectRef::Infantry(_) | ObjectRef::Unit(_))
                && self
                    .missions(me)
                    .is_some_and(|m| m.current != Some(Mission::Move))
            {
                self.assign_destination(me, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fog::Rules;
    use crate::house::House;
    use td_data::Theater;
    use td_formats::Profile;

    /// GDI's `me` at cell 1300, and Nod's vehicles and soldiers, as names
    /// and cells, all asleep.
    fn scene(
        me: &str,
        mission: &str,
        units: &[(&str, i32)],
        soldiers: &[(&str, i32)],
        long_guns: bool,
    ) -> World {
        let mut ini = format!(
            "[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n0=GoodGuy,{me},256,1300,64,{mission},None\r\n"
        );
        for (i, (name, cell)) in units.iter().enumerate() {
            ini += &format!("{}=BadGuy,{name},256,{cell},192,Sleep,None\r\n", i + 1);
        }
        ini += "[INFANTRY]\r\n";
        for (i, (name, cell)) in soldiers.iter().enumerate() {
            ini += &format!("{i}=BadGuy,{name},256,{cell},0,Sleep,192,None\r\n");
        }
        let ini = Profile::new(ini.as_bytes());
        let mut world = World::for_scenario("CHOICE", &ini, Theater::Temperate);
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

    const ME: ObjectRef = ObjectRef::Unit(0);

    fn pick(world: &mut World) -> Option<ObjectRef> {
        match world.greatest_threat(ME, THREAT_RANGE) {
            Some(Target::Object(o)) => Some(o),
            _ => None,
        }
    }

    #[test]
    fn a_tank_takes_the_rocket_soldier_before_the_buggy() {
        // Either way round: the original goes by who is found last.
        for (buggy, rocket) in [(1304, 1306), (1306, 1304)] {
            let (units, soldiers) = ([("BGGY", buggy)], [("E3", rocket)]);
            let mut world = scene("MTNK", "Guard", &units, &soldiers, true);
            assert_eq!(pick(&mut world), Some(ObjectRef::Infantry(0)));
        }
        // A light tank comes before a rifleman next to it.
        let mut world = scene("MTNK", "Guard", &[("LTNK", 1304)], &[("E1", 1303)], true);
        assert_eq!(pick(&mut world), Some(ObjectRef::Unit(1)));
    }

    #[test]
    fn what_shoots_comes_before_what_does_not() {
        let mut world = scene("MTNK", "Guard", &[("HARV", 1302)], &[("E1", 1306)], true);
        assert_eq!(pick(&mut world), Some(ObjectRef::Infantry(0)));
    }

    #[test]
    fn the_abrams_shells_the_tank_and_guns_the_rocket_soldier() {
        let soldiers = [("E1", 1303), ("E3", 1306)];
        let world = &mut scene("ABRAMS", "Guard", &[("LTNK", 1306)], &soldiers, true);
        assert_eq!(pick(world), Some(ObjectRef::Unit(1)));
        let range = world.full_range(ME, 1);
        let soldier = world.worst_threat(
            ME,
            crate::combat::THREAT_INFANTRY,
            crate::combat::MASK_INFANTRY,
            range,
        );
        assert_eq!(soldier, Some(ObjectRef::Infantry(1)));
    }

    /// A tank busy with a buggy, and a rocket soldier who turns up: its
    /// target a little over a second later.
    fn distracted(mission: Mission, long_guns: bool) -> Option<Target> {
        let mut world = scene(
            "MTNK",
            "Guard",
            &[("BGGY", 1304)],
            &[("E3", 1306)],
            long_guns,
        );
        world.units[0].missions.current = Some(mission);
        world.assign_target(ME, Some(Target::Object(ObjectRef::Unit(1))));
        for _ in 0..LOOK_AGAIN + 2 {
            world.tick(&[]);
        }
        assert_eq!(world.owner_of(ME), Some(House::Good));
        world.tar_com_of(ME)
    }

    #[test]
    fn it_changes_over_to_worse_but_not_against_orders() {
        let (buggy, rocket) = (ObjectRef::Unit(1), ObjectRef::Infantry(0));
        assert_eq!(
            distracted(Mission::Guard, true),
            Some(Target::Object(rocket))
        );
        assert_eq!(
            distracted(Mission::Attack, true),
            Some(Target::Object(buggy))
        );
        assert_eq!(
            distracted(Mission::Guard, false),
            Some(Target::Object(buggy))
        );
    }
}
