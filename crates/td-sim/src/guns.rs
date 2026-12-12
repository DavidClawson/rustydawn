//! Long guns: an option the original never had (it's off unless chosen,
//! with [`crate::fog::Rules::long_guns`]), for today's screens.
//!
//! In 1995 two tanks fought four cells apart, every shot hit, and one
//! light tank took the best part of a minute to finish another. With long
//! guns, for both sides:
//!
//! - bullets and shells fired straight at something reach twice as far, up
//!   to [`DIRECT_MAX`]. They always hit in the near third of their reach;
//!   past that fewer and fewer do, down to [`HITS_AT_MOST`] in a hundred
//!   at the end of it. A miss lands beside the target;
//! - up close they do twice the damage, less further out, and from two
//!   thirds of their reach only the original's. Bullets do no more than
//!   that to a tank's armour from anywhere;
//! - shells fly at [`SHELL_SPEED`], two and a half times as fast, or they'd
//!   take all day to get there;
//! - missiles, artillery and the new trucks' grenade launcher reach twice
//!   as far too, up to [`FAR_MAX`], and thrown grenades and the obelisk half
//!   as far again. They're as accurate as they were, and do the same damage
//!   near and far: so rockets stay the soldiers' answer to tanks, and
//!   artillery still outreaches everything that shoots back;
//! - flamethrowers, teeth, and whatever aircraft carry stay as they were, and
//!   so does what only shoots at aircraft;
//! - the rocket soldier becomes an anti-tank crew, who sets up where he
//!   stops (see [`crate::rocket`]);
//! - whoever attacks goes on, firing if it can, only until
//!   [`HITS_ENOUGH`] in a hundred of its shots hit, and fights from there;
//! - everyone shoots at the worst threat first (see [`crate::choice`]).
//!
//! It brings long sight with it: nobody is to be shot by what they couldn't
//! have seen coming.

use crate::combat::WEAPON_NIKE;
use crate::coord::distance;
use crate::layer::ObjectRef;
use crate::target::Target;
use crate::world::World;
use td_data::{ArmorType, BulletType, WeaponType};

/// The furthest that straight fire reaches, in leptons: as far as anything
/// on the ground sees by day.
const DIRECT_MAX: i32 = 10 * 256;

/// The same for missiles and artillery.
const FAR_MAX: i32 = 12 * 256;

/// Of a hundred shots at the end of a weapon's reach, how many hit.
const HITS_AT_MOST: i32 = 35;

/// Of a hundred shots, how many must hit for an attacker to go no nearer.
const HITS_ENOUGH: i32 = 75;

/// How fast a tank's shell flies, in leptons a tick: about a cell. (The
/// original's does 100. 255 would mean it doesn't fly at all, as bullets.)
const SHELL_SPEED: i32 = 250;

/// The warhead of bullets (C++ `WARHEAD_SA`).
const WARHEAD_SA: u8 = 0;

/// How far beside its target a miss lands, in leptons, at least and at
/// most.
pub(crate) const WIDE: (i32, i32) = (0x00C0, 0x01C0);

/// How a weapon's shots get there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Flight {
    /// Straight: aim and distance count.
    Direct,
    /// Missiles, artillery and the grenade launcher.
    Far,
    /// Grenades and the obelisk's laser.
    Sure,
    /// As in the original.
    Unchanged,
}

fn flight(weapon: &WeaponType) -> Flight {
    if WeaponType::get(WEAPON_NIKE).is_some_and(|nike| nike.name == weapon.name) {
        return Flight::Unchanged;
    }
    match weapon.bullet().name {
        "SNIPER" | "BULLET" | "APDS" | "SPREADFIRE" => Flight::Direct,
        "HE" | "MK19" | "SSM" | "SSM2" | "TOW" => Flight::Far,
        "GRENADE" | "LASER" => Flight::Sure,
        _ => Flight::Unchanged,
    }
}

/// How far a weapon reaches with long guns, in leptons.
fn reach(weapon: &WeaponType) -> i32 {
    match flight(weapon) {
        Flight::Direct => (weapon.range * 2).min(DIRECT_MAX).max(weapon.range),
        Flight::Sure => weapon.range * 3 / 2,
        Flight::Far => (weapon.range * 2).min(FAR_MAX).max(weapon.range),
        Flight::Unchanged => weapon.range,
    }
}

/// Of a hundred shots from `away`, how many hit.
fn hits(away: i32, reach: i32) -> i32 {
    let near = reach / 3;
    if away <= near {
        return 100;
    }
    let past = (away - near).min(reach - near);
    100 - (100 - HITS_AT_MOST) * past / (reach - near).max(1)
}

/// How far off [`HITS_ENOUGH`] shots still hit.
pub(crate) fn near_enough(reach: i32) -> i32 {
    let near = reach / 3;
    near + (reach - near) * (100 - HITS_ENOUGH) / (100 - HITS_AT_MOST)
}

/// The damage a hit does from `away`, in 256ths of the original's.
fn force(away: i32, reach: i32) -> i32 {
    let (near, far) = (reach / 3, reach * 2 / 3);
    256 + 256 * (far - away).clamp(0, far - near) / (far - near).max(1)
}

impl World {
    /// A weapon's reach in this one's hands, in leptons.
    pub(crate) fn reach_of(&self, object: ObjectRef, weapon: &WeaponType) -> i32 {
        if self.rules.long_guns && !matches!(object, ObjectRef::Aircraft(_)) {
            reach(weapon)
        } else {
            weapon.range
        }
    }

    /// How fast a shot of `shooter`'s flies, in leptons a tick.
    pub(crate) fn flying_speed(&self, shooter: Option<ObjectRef>, class: &BulletType) -> i32 {
        if self.rules.long_guns
            && class.name == "APDS"
            && !matches!(shooter, Some(ObjectRef::Aircraft(_)))
        {
            SHELL_SPEED
        } else {
            i32::from(class.max_speed)
        }
    }

    /// How near an attacker goes, of the range it can fire from: with long
    /// guns, to where it does well against that enemy (see
    /// [`crate::ranging`]); or if it's only ground, to where most of its
    /// shots hit.
    pub(crate) fn closing_range(
        &self,
        object: ObjectRef,
        target: Option<Target>,
        range: i32,
    ) -> i32 {
        if self.is_rocketeer(object) {
            return range;
        }
        match self.weapon(object, 0) {
            Some(w) if self.rules.long_guns && flight(w) == Flight::Direct => {
                let reach = self.reach_of(object, w);
                let near = self.good_range_to(object, target, reach);
                range.min(near.unwrap_or_else(|| near_enough(reach)))
            }
            _ => range,
        }
    }

    /// An attacker in range of its target needn't go nearer.
    pub(crate) fn is_close_enough(&self, object: ObjectRef, target: Option<Target>) -> bool {
        let Some(target) = target.filter(|_| self.rules.long_guns) else {
            return true;
        };
        let range = self.closing_range(object, Some(target), i32::MAX);
        let reach = match target {
            Target::Object(o) => self.building_reach(o),
            Target::Cell(_) => 0,
        };
        // It looks once a cell, so half a cell early is nearer than late.
        range == i32::MAX || self.distance_to(object, target) - reach <= range + 0x80
    }

    /// The target is armoured like a tank.
    fn is_steel(&self, target: Target) -> bool {
        matches!(target, Target::Object(o) if Self::is_techno(o)
            && self.max_strength_and_armor(o).1 == ArmorType::Steel as usize)
    }

    /// What a shot of `object`'s at `target` from `away` does if it hits,
    /// and how many in a hundred do: for weighing it up beforehand.
    pub(crate) fn expected(
        &self,
        object: ObjectRef,
        weapon: &WeaponType,
        target: ObjectRef,
        away: i32,
    ) -> (i32, i32) {
        let attack = i32::from(weapon.attack);
        if let ObjectRef::Infantry(id) = object
            && self.is_rocketeer(object)
            && flight(weapon) == Flight::Far
        {
            return (attack, self.rocket_hits(id, weapon, Target::Object(target)));
        }
        if !self.rules.long_guns || flight(weapon) != Flight::Direct {
            return (attack, 100);
        }
        let reach = self.reach_of(object, weapon);
        let hits = hits(away, reach);
        if weapon.bullet().warhead == WARHEAD_SA && self.is_steel(Target::Object(target)) {
            return (attack, hits);
        }
        (attack * force(away, reach) / 256, hits)
    }

    /// A shot about to be fired: the damage it does if it hits, and whether
    /// it misses.
    pub(crate) fn aim(
        &mut self,
        object: ObjectRef,
        weapon: &WeaponType,
        which: i32,
        target: Target,
    ) -> (i32, bool) {
        let attack = i32::from(weapon.attack);
        if let ObjectRef::Infantry(id) = object
            && self.is_rocketeer(object)
            && flight(weapon) == Flight::Far
        {
            return (attack, self.rocket_misses(id, weapon, target));
        }
        if !self.rules.long_guns
            || matches!(object, ObjectRef::Aircraft(_))
            || flight(weapon) != Flight::Direct
        {
            return (attack, false);
        }
        let mut away = distance(self.fire_coord(object, which), self.target_coord(target));
        if let Target::Object(o) = target {
            away = (away - self.building_reach(o)).max(0);
        }
        let reach = reach(weapon);
        let missed = self.rand.irandom(1, 100) > hits(away, reach);
        if weapon.bullet().warhead == WARHEAD_SA && self.is_steel(target) {
            return (attack, missed);
        }
        (attack * force(away, reach) / 256, missed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_data::WEAPONS;

    fn weapon(name: &str) -> &'static WeaponType {
        WEAPONS.iter().find(|w| w.name == name).expect("it exists")
    }

    #[test]
    fn guns_reach_further_in_the_same_order() {
        let cells = |name| reach(weapon(name)) as f64 / 256.0;
        assert_eq!(cells("M16"), 4.0);
        assert_eq!(cells("75MM"), 8.0);
        assert_eq!(cells("105MM"), 9.5);
        assert_eq!(cells("ABRAMS_GUN"), 10.0);
        assert_eq!(cells("DRAGON"), 8.0);
        // Artillery outreaches the bases' guns.
        assert!(cells("155MM") > cells("TURRET_GUN"));
        assert!(cells("155MM") > cells("OBELISK_LASER"));
        assert!(cells("OBELISK_LASER") > cells("ABRAMS_GUN"));
        for same in ["FLAMETHROWER", "NIKE", "NAPALM", "TREX"] {
            assert_eq!(reach(weapon(same)), weapon(same).range, "{same}");
        }
        for w in &WEAPONS {
            assert!(reach(w) >= w.range, "{}", w.name);
        }
    }

    /// Off, it changes nothing, and draws no random number: the original's
    /// games depend on both.
    #[test]
    fn off_it_leaves_the_original_alone() {
        let ini = b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1300,64,Sleep,None\r\n\
              1=BadGuy,LTNK,256,1308,192,Sleep,None\r\n";
        let ini = td_formats::Profile::new(ini);
        let mut world = World::for_scenario("TANKS", &ini, td_data::Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        let (me, gun) = (ObjectRef::Unit(0), weapon("105MM"));
        let target = Target::Object(ObjectRef::Unit(1));
        let before = world.rand.clone();
        assert_eq!(world.reach_of(me, gun), gun.range);
        assert_eq!(world.closing_range(me, Some(target), 1000), 1000);
        assert!(world.is_close_enough(me, Some(target)));
        assert_eq!(
            world.aim(me, gun, 0, target),
            (i32::from(gun.attack), false)
        );
        assert_eq!(world.rand, before);

        world.rules.long_guns = true;
        assert_eq!(world.reach_of(me, gun), 2 * gun.range);
        // (Near enough to a light tank, which shoots back, but not to ground.)
        assert!(world.is_close_enough(me, Some(target)));
        assert!(!world.is_close_enough(me, Some(Target::Cell(1308))));
        let missed = (0..1000)
            .filter(|_| world.aim(me, gun, 0, target).1)
            .count();
        assert!(
            (350..650).contains(&missed),
            "{missed} of 1000 from 8 cells"
        );
    }

    #[test]
    fn attackers_stop_where_three_in_four_hit() {
        for reach in [1024, 2048, 2560] {
            let at = hits(near_enough(reach), reach);
            assert!((HITS_ENOUGH..=HITS_ENOUGH + 1).contains(&at), "{at}");
        }
    }

    #[test]
    fn bullets_do_no_more_to_tanks_up_close() {
        let ini = b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,JEEP,256,1300,64,Guard,None\r\n\
              1=BadGuy,LTNK,256,1301,192,Sleep,None\r\n\
              2=BadGuy,BGGY,256,1299,192,Sleep,None\r\n";
        let ini = td_formats::Profile::new(ini);
        let mut world = World::for_scenario("BULLETS", &ini, td_data::Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        world.rules.long_guns = true;
        let (me, gun) = (ObjectRef::Unit(0), weapon("M60MG"));
        let attack = i32::from(gun.attack);
        let mut at = |id| world.aim(me, gun, 0, Target::Object(ObjectRef::Unit(id))).0;
        assert_eq!((at(1), at(2)), (attack, 2 * attack));
    }

    #[test]
    fn the_nearer_the_surer_and_the_harder() {
        let reach = 2400;
        assert_eq!(
            [0, 800, 1600, 2400].map(|d| hits(d, reach)),
            [100, 100, 68, 35]
        );
        assert_eq!(
            [0, 800, 1200, 1600, 2400].map(|d| force(d, reach)),
            [512, 512, 384, 256, 256]
        );
    }
}
