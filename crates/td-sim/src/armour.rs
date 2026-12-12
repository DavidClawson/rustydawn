//! Side armour: an option the original never had (it's off unless chosen,
//! with [`crate::fog::Rules::side_armour`]). In 1995 a tank was as strong
//! from behind as from the front, so there was nothing to be had by going
//! round it.
//!
//! With it, on both sides, what's armoured like a tank is thickest in front.
//! Shells and rockets that come from the side do [`SIDE`] percent of their
//! damage, and from behind [`REAR`]; from the front, the original's. Bullets,
//! fire, and what falls from above (artillery, grenades, bombs) don't care,
//! nor do light vehicles, as thin in front as anywhere else.
//!
//! So a tank standing still turns its hull to whoever it's fighting, as its
//! crew would: whoever keeps it busy in front opens its side to the rest.

use crate::combat::WARHEAD_AP;
use crate::coord::direction;
use crate::dir::Dir;
use crate::layer::ObjectRef;
use crate::target::Target;
use crate::world::World;
use td_data::ArmorType;

/// The damage from the side and from behind, in percent of the front's.
pub const SIDE: i32 = 150;
pub const REAR: i32 = 200;

/// How far from straight ahead still counts as the front, and from where on
/// as the rear, in 256ths of a circle: a third of it each.
const FRONT: u8 = 43;
const BEHIND: u8 = 85;

/// Off by this much, the hull turns.
const TURNS: u8 = 16;

/// How far apart two directions are, either way round.
fn between(a: Dir, b: Dir) -> u8 {
    let d = a.wrapping_sub(b);
    d.min(d.wrapping_neg())
}

impl World {
    /// A vehicle with a front thicker than the rest of it.
    fn has_front_armour(&self, object: ObjectRef) -> bool {
        self.rules.side_armour
            && matches!(object, ObjectRef::Unit(i) if {
                let class = self.units[i].class();
                class.armor == ArmorType::Steel
                    && !class.is_piece_of_eight
                    && class.name != "BOAT"
            })
    }

    /// The damage a warhead does to `target` coming from where `shooter` is,
    /// in percent of what it does from the front.
    pub fn armour_percent(&self, target: ObjectRef, shooter: ObjectRef, warhead: u8) -> i32 {
        if warhead != WARHEAD_AP || !self.has_front_armour(target) || !self.exists(shooter) {
            return 100;
        }
        let ObjectRef::Unit(i) = target else {
            return 100;
        };
        let from = direction(self.center_coord_of(target), self.center_coord_of(shooter));
        match between(self.units[i].facing.current, from) {
            0..=FRONT => 100,
            BEHIND..=u8::MAX => REAR,
            _ => SIDE,
        }
    }

    /// A standing tank with a turret turns its hull towards its target.
    pub(crate) fn face_the_enemy(&mut self, id: usize) {
        let object = ObjectRef::Unit(id);
        if !self.has_front_armour(object) || self.is_stuck(object) || self.is_tethered(object) {
            return;
        }
        let unit = &self.units[id];
        if !unit.class().is_turret_equipped
            || unit.foot.is_driving
            || unit.nav_com.is_some()
            || unit.drive.track_number != -1
            || unit.facing.is_rotating()
        {
            return;
        }
        let target = unit.tar_com;
        let Some(Target::Object(enemy)) = target.filter(|_| self.target_legal(target)) else {
            return;
        };
        let way = direction(self.center_coord_of(object), self.center_coord_of(enemy));
        if between(unit.facing.current, way) > TURNS {
            self.do_turn(id, way);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{WARHEAD_HE, WARHEAD_SA};
    use crate::fog::Rules;
    use crate::house::House;
    use crate::report::Order;
    use td_data::Theater;
    use td_formats::Profile;

    /// A light tank of Nod's at (20, 20) facing east, and GDI's tanks in
    /// front of it, beside it and behind it.
    fn scene(side_armour: bool) -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=BadGuy,LTNK,256,1300,64,Sleep,None\r\n\
              1=GoodGuy,MTNK,256,1303,192,Sleep,None\r\n\
              2=GoodGuy,MTNK,256,1492,0,Sleep,None\r\n\
              3=GoodGuy,MTNK,256,1297,64,Sleep,None\r\n\
              4=BadGuy,BGGY,256,1310,64,Sleep,None\r\n",
        );
        let mut world = World::for_scenario("ARMOUR", &ini, Theater::Temperate);
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        world.fill_in_data();
        for id in world.units.ids().to_vec() {
            world.units[id].discovered = u16::MAX;
        }
        world.set_rules(Rules {
            side_armour,
            ..Rules::default()
        });
        world
    }

    const TANK: ObjectRef = ObjectRef::Unit(0);

    /// What the same hit does to the tank, from each of the others.
    fn hits(side_armour: bool, warhead: u8) -> [i32; 3] {
        [1, 2, 3].map(|from| {
            let mut world = scene(side_armour);
            let before = world.units[0].strength;
            let mut damage = 40;
            world.unit_take_damage(0, &mut damage, 0, warhead, Some(ObjectRef::Unit(from)));
            i32::from(before - world.units[0].strength)
        })
    }

    #[test]
    fn a_tank_is_thinnest_behind() {
        let [front, side, rear] = hits(true, WARHEAD_AP);
        assert_eq!((side, rear), (front * 3 / 2, front * 2));
        assert_eq!(hits(false, WARHEAD_AP), [front; 3]);
    }

    #[test]
    fn bullets_and_blast_do_not_care() {
        for warhead in [WARHEAD_SA, WARHEAD_HE] {
            assert_eq!(hits(true, warhead), hits(false, warhead));
        }
    }

    #[test]
    fn a_buggy_is_the_same_all_round() {
        let world = scene(true);
        for from in [1, 2, 3] {
            let percent =
                world.armour_percent(ObjectRef::Unit(4), ObjectRef::Unit(from), WARHEAD_AP);
            assert_eq!(percent, 100);
        }
    }

    #[test]
    fn a_standing_tank_turns_to_whom_it_fights() {
        for side_armour in [false, true] {
            let mut world = scene(side_armour);
            assert!(world.give(House::Bad, TANK, Order::Attack(ObjectRef::Unit(2))));
            for _ in 0..60 {
                world.tick(&[]);
            }
            // (South of it.)
            let off = between(world.units[0].facing.current, 128);
            assert_eq!(off <= TURNS, side_armour, "{off}");
        }
    }
}
