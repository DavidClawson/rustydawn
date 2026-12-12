//! Mission kills: part of long guns (see [`crate::guns`]), and nothing the
//! original had, where a vehicle drives until it blows up. With it, on both
//! sides:
//!
//! - a solid hit by a rocket, a tank's shell or artillery that leaves a
//!   vehicle alive may stop it for good: the more of its strength the hit
//!   took, the likelier ([`World::may_get_stuck`]). Bullets never do;
//! - it rolls to the middle of its cell and stays there, smoking. Its gun,
//!   turret, sights and flares still work;
//! - whoever it carries gets out at once, hurt ([`World::wound`]);
//! - an engineer standing next to it has it going again in [`MENDING`]
//!   ticks, with the damage it had. He isn't used up;
//! - harvesters, construction vehicles and what's on loan are spared: the
//!   computer would never send an engineer, and its game would be over.
//!
//! A stuck vehicle leaves its team, or the team would wait for it.

use crate::anim::ANIM_SMOKE_M;
use crate::combat::{WARHEAD_AP, WARHEAD_HE};
use crate::coord::{coord_add, coord_cell, coord_move, xyp_coord};
use crate::dir::{DIR_S, dir_facing, facing_dir};
use crate::harvest::Radio;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::path::{END, MoveType, adjacent};
use crate::target::Target;
use crate::world::World;

/// The least damage, after armour, that counts as a solid hit.
const SOLID: i32 = 20;

/// The chance to be stopped, in percent, for each percent of its full
/// strength a vehicle loses to one hit.
const CHANCE: i32 = 2;

/// How long an engineer takes: six seconds.
const MENDING: i32 = 6 * crate::logic::TICKS_PER_SECOND;

/// Of a hundred parts of their strength, how many passengers have left, at
/// least, after a hit that stops or destroys what they're in.
const HURT_TO: i32 = 25;

impl World {
    /// The object is a vehicle that can't move any more.
    pub fn is_stuck(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Unit(i) if self.units[i].is_stuck)
    }

    /// The vehicle can be stopped by a hit. (Not one held by a factory's
    /// door or a refinery, which it would block.)
    fn may_get_stuck(&self, id: usize) -> bool {
        let unit = &self.units[id];
        let class = unit.class();
        self.rules.long_guns
            && !unit.is_stuck
            && !unit.is_a_loaner
            && !unit.is_tethered
            && !unit.is_in_limbo
            && !class.is_harvester
            && !class.is_piece_of_eight
            && !matches!(class.name, "MCV" | "BOAT" | "LST" | "VICE")
    }

    /// A vehicle has survived a hit that did `damage`: it may be stuck.
    pub(crate) fn maybe_stuck(&mut self, id: usize, damage: i32, warhead: u8) {
        if !self.may_get_stuck(id) || damage < SOLID || !matches!(warhead, WARHEAD_HE | WARHEAD_AP)
        {
            return;
        }
        let full = i32::from(self.units[id].class().strength).max(1);
        if self.rand.irandom(1, 100) <= CHANCE * 100 * damage / full {
            self.get_stuck(id);
        }
    }

    fn get_stuck(&mut self, id: usize) {
        let object = ObjectRef::Unit(id);
        self.leave_team(object);
        // Whoever was coming aboard, or it was going to see.
        self.transmit(object, Radio::OverOut, None);
        let unit = &mut self.units[id];
        unit.is_stuck = true;
        unit.mended = 0;
        unit.nav_com = None;
        unit.foot.path[0] = END;
    }

    /// Soldiers in a vehicle that's been hit hard are hurt, never killed.
    pub(crate) fn wound(&mut self, soldier: usize) {
        if self.rules.long_guns {
            let left = self.rand.irandom(HURT_TO, 100);
            let strength = &mut self.infantry[soldier].strength;
            *strength = (i32::from(*strength) * left / 100).max(1) as i16;
        }
    }

    /// A stuck vehicle's turn, before its own: once it has rolled to a halt
    /// it smokes, lets everyone out, gives up on going anywhere and on
    /// targets out of reach, and is mended by an engineer beside it.
    pub(crate) fn stuck_ai(&mut self, id: usize) {
        if !self.units[id].is_stuck {
            return;
        }
        let object = ObjectRef::Unit(id);
        if !self.rules.long_guns {
            // The rule was turned off.
            self.units[id].is_stuck = false;
            return;
        }
        if self.units[id].foot.is_driving || self.units[id].strength <= 0 {
            return;
        }
        if !self.has_anim_attached(object) {
            let at = coord_add(self.units[id].coord, xyp_coord(0, -8));
            if let Some(smoke) = self.create_anim(ANIM_SMOKE_M, at, 0, 1) {
                self.anim_attach_to(smoke, object);
            }
        }
        self.abandon(id);
        let target = self.units[id].tar_com;
        if target.is_some()
            && !self.in_range_target(object, target, 0, true)
            && !self.in_range_target(object, target, 1, true)
        {
            self.assign_target(object, None);
        }
        let unit = &self.units[id];
        let stays = match unit.missions.queued.or(unit.missions.current) {
            Some(Mission::Guard | Mission::Sleep | Mission::Sticky) => true,
            Some(Mission::Attack) => unit.tar_com.is_some(),
            _ => false,
        };
        if !stays {
            self.assign_mission(object, Mission::Guard);
        }
        self.mend(id);
    }

    /// Everyone aboard a stuck vehicle gets out, each into a cell beside it;
    /// those without room wait.
    fn abandon(&mut self, id: usize) {
        if self.units[id].cargo.is_empty() {
            return;
        }
        if self.units[id].class().has_back_door() {
            self.apc_open_door(id);
        }
        let unit = &self.units[id];
        let (coord, here) = (unit.coord, i32::from(coord_cell(unit.coord)));
        let back = dir_facing(unit.facing.current.wrapping_add(DIR_S));
        for turn in 0..8u8 {
            let Some(&passenger @ ObjectRef::Infantry(p)) = self.units[id].cargo.first() else {
                return;
            };
            let face = (back + turn) & 7;
            let cell = adjacent(here, face as i8);
            if self.infantry_can_enter_cell(p, cell) != MoveType::Ok {
                continue;
            }
            self.unit_detach_object(id);
            let dir = facing_dir(face);
            self.scenario_init += 1;
            let out = self.infantry_unlimbo(p, coord_move(coord, dir, 0x0080), dir, true);
            self.scenario_init -= 1;
            if !out {
                self.unit_attach(id, &[passenger]);
                return;
            }
            self.wound(p);
            self.assign_mission(passenger, Mission::Move);
            self.assign_destination(passenger, Some(Target::Cell(cell as CellNumber)));
            self.look(passenger, false);
        }
    }

    fn is_mechanic(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Infantry(i) if self.infantry[i].class().is_capture)
    }

    /// Whether `me` is an engineer who could get `object`, of his own side,
    /// going again.
    pub(crate) fn would_mend(&self, me: ObjectRef, object: ObjectRef) -> bool {
        self.is_stuck(object)
            && self.is_mechanic(me)
            && self
                .owner_of(me)
                .is_some_and(|h| self.is_ally(h, self.owner_of(object)))
    }

    /// Where an engineer goes to work on a vehicle: the open cell beside it
    /// nearest him (his own, if he's there).
    pub(crate) fn mending_cell(&self, me: ObjectRef, object: ObjectRef) -> Option<CellNumber> {
        let ObjectRef::Infantry(id) = me else {
            return None;
        };
        let from = coord_cell(self.coord_of(me));
        let here = i32::from(coord_cell(self.coord_of(object)));
        (0..8)
            .map(|face| adjacent(here, face))
            .filter(|&cell| {
                cell == i32::from(from) || self.infantry_can_enter_cell(id, cell) == MoveType::Ok
            })
            .map(|cell| cell as CellNumber)
            .min_by_key(|&cell| {
                crate::coord::distance(
                    crate::coord::cell_coord(from),
                    crate::coord::cell_coord(cell),
                )
            })
    }

    /// An engineer of its side standing beside it works on it; two are twice
    /// as fast.
    fn mend(&mut self, id: usize) {
        let here = i32::from(self.units[id].cell());
        let house = self.units[id].house;
        let at_work = self
            .infantry
            .iter()
            .filter(|(_, s)| {
                s.class().is_capture
                    && s.strength > 0
                    && s.foot.is_down
                    && !s.foot.is_driving
                    && s.nav_com.is_none()
                    && self.is_ally(house, Some(s.house))
            })
            .filter(|(_, s)| {
                let cell = i32::from(coord_cell(s.coord));
                (cell % 64 - here % 64).abs() <= 1 && (cell / 64 - here / 64).abs() <= 1
            })
            .count() as i32;
        let unit = &mut self.units[id];
        unit.mended += at_work;
        if unit.mended < MENDING {
            return;
        }
        unit.is_stuck = false;
        unit.mended = 0;
        // Badly hurt, it smokes on, as any other does.
        if i32::from(unit.strength) * 2 >= i32::from(unit.class().strength) {
            let object = ObjectRef::Unit(id);
            for anim in self.anims.ids().to_vec() {
                if self.anims[anim].attached == Some(object) {
                    self.delete_anim(anim);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::click::Cursor;
    use crate::command::Command;
    use crate::coord::cell_coord;
    use crate::unit::Unit;
    use td_data::Theater;
    use td_formats::Profile;

    const ME: ObjectRef = ObjectRef::Unit(0);

    /// GDI's `vehicle` at cell 1300 with two riflemen and an engineer a few
    /// cells off, and a tank of Nod's out of everyone's reach.
    fn scene(vehicle: &str, long_guns: bool) -> World {
        scene_with(vehicle, 1330, long_guns)
    }

    /// The same, with Nod's tank at `foe`.
    fn scene_with(vehicle: &str, foe: i32, long_guns: bool) -> World {
        let ini = format!(
            "[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
             0=GoodGuy,{vehicle},256,1300,64,Guard,None\r\n\
             1=BadGuy,LTNK,256,{foe},64,Sleep,None\r\n[INFANTRY]\r\n\
             0=GoodGuy,E1,256,1303,0,Guard,0,None\r\n\
             1=GoodGuy,E1,256,1303,1,Guard,0,None\r\n\
             2=GoodGuy,E6,256,1433,0,Guard,0,None\r\n"
        );
        let ini = Profile::new(ini.as_bytes());
        let mut world = World::for_scenario("STUCK", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.rules.long_guns = long_guns;
        world
    }

    fn run(world: &mut World, ticks: usize) {
        for _ in 0..ticks {
            world.tick(&[]);
        }
    }

    fn me(world: &World) -> &Unit {
        &world.units[0]
    }

    #[test]
    fn the_cursor_says_it_cant_move() {
        let mut world = scene("MTNK", true);
        let ground = cell_coord(1302);
        for cell in &mut world.cells {
            cell.visible = u16::MAX;
        }
        world.tick(&[Command::Select(ME)]);
        assert_eq!(world.hover(ground, false), Cursor::CanMove);
        world.units[0].is_stuck = true;
        assert_eq!(world.hover(ground, false), Cursor::NoMove);
        // Others that are selected with it can still go.
        world.select_object(ObjectRef::Infantry(0));
        assert_eq!(world.hover(ground, false), Cursor::CanMove);
    }

    /// Of a hundred hits on whole vehicles, how many stop them.
    fn stopped(vehicle: &str, damage: i32, warhead: u8) -> usize {
        let mut world = scene(vehicle, true);
        (0..1000)
            .filter(|_| {
                let full = world.units[0].class().strength as i16;
                world.units[0].strength = full;
                world.units[0].is_stuck = false;
                world.take_damage(ME, &mut { damage }, 0, warhead, None);
                assert!(world.units[0].strength > 0);
                world.units[0].is_stuck
            })
            .count()
            / 10
    }

    #[test]
    fn the_lighter_the_likelier() {
        let rocket = |vehicle| stopped(vehicle, 90, WARHEAD_AP);
        assert!(rocket("JEEP") > 80);
        assert!((65..85).contains(&rocket("MRAPMG")));
        assert!((28..44).contains(&rocket("ABRAMS")));
        assert_eq!(stopped("JEEP", 90, crate::combat::WARHEAD_SA), 0);
        assert_eq!(stopped("ABRAMS", 10, WARHEAD_AP), 0);
        assert_eq!(rocket("HARV") + rocket("MCV"), 0);
    }

    /// Off, nothing happens, and no random number is drawn.
    #[test]
    fn without_the_rule_nothing_stops() {
        let mut world = scene("JEEP", false);
        let before = world.rand.clone();
        world.maybe_stuck(0, 100, WARHEAD_AP);
        assert!(!me(&world).is_stuck);
        assert_eq!(world.rand, before);
    }

    #[test]
    fn it_rolls_to_a_halt_and_takes_no_more_orders() {
        let mut world = scene("MRAPMG", true);
        world.tick(&[Command::Select(ME), Command::Move(1290)]);
        while !me(&world).foot.is_driving {
            world.tick(&[]);
        }
        run(&mut world, 5);
        world.get_stuck(0);
        run(&mut world, 60);
        let at = me(&world).coord;
        assert_eq!(at, cell_coord(coord_cell(at)), "in the middle of a cell");
        assert_ne!(coord_cell(at), 1290);
        assert!(world.has_anim_attached(ME), "it smokes");
        assert_eq!(me(&world).missions.current, Some(Mission::Guard));
        world.tick(&[Command::Move(1290)]);
        world.tick(&[Command::Scatter]);
        world.assign_mission(ME, Mission::Hunt);
        run(&mut world, 200);
        assert_eq!(me(&world).coord, at);
        assert_eq!(me(&world).missions.current, Some(Mission::Guard));
    }

    #[test]
    fn its_gun_still_fires() {
        let mut world = scene_with("MRAPMG", 1297, true);
        world.get_stuck(0);
        let before = world.units[1].strength;
        world.tick(&[Command::Select(ME), Command::Click(ObjectRef::Unit(1))]);
        run(&mut world, 200);
        assert!(world.units[1].strength < before);
    }

    #[test]
    fn passengers_get_out_hurt() {
        let mut world = scene("MRAPMG", true);
        world.tick(&[
            Command::Select(ObjectRef::Infantry(0)),
            Command::Select(ObjectRef::Infantry(1)),
            Command::Click(ME),
        ]);
        run(&mut world, 500);
        assert_eq!(me(&world).cargo.len(), 2);
        world.get_stuck(0);
        run(&mut world, 60);
        assert!(me(&world).cargo.is_empty());
        for soldier in [0, 1] {
            let soldier = &world.infantry[soldier];
            assert!(soldier.foot.is_down);
            assert_ne!(coord_cell(soldier.coord), 1300);
            assert!((1..=50).contains(&soldier.strength));
        }
        assert!(!world.unit_can_load(0, ObjectRef::Infantry(0)));
    }

    #[test]
    fn an_engineer_gets_it_going() {
        let mut world = scene("MRAPMG", true);
        world.units[0].strength = 100;
        world.get_stuck(0);
        world.tick(&[]);
        world.tick(&[Command::Select(ObjectRef::Infantry(2))]);
        let click = world.left_click(cell_coord(1300), false);
        assert_eq!(click.orders, [Command::Click(ME)]);
        world.tick(&click.orders);
        run(&mut world, 60);
        assert!(me(&world).is_stuck, "it takes a while");
        run(&mut world, 400);
        assert!(!me(&world).is_stuck);
        assert_eq!(me(&world).strength, 100, "as damaged as before");
        assert!(world.infantry[2].strength > 0, "he lives");
        world.tick(&[Command::ClearSelection, Command::Select(ME)]);
        world.tick(&[Command::Move(1290)]);
        run(&mut world, 300);
        assert_eq!(me(&world).cell(), 1290);
    }
}
