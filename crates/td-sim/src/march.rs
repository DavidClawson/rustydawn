//! Attack-move: go there, and fight whatever is met on the way. The original
//! has no such order: the player's units drive on past whoever is shooting
//! at them, and only the computer's shoot back as they go.
//!
//! Whoever marches stops for an enemy its weapon reaches, fights it from
//! there, and goes on when nothing is left in reach. Any other order ends
//! the march. Nothing here runs unless the order is given.

use crate::combat::THREAT_RANGE;
use crate::coord::{cell_coord, distance};
use crate::formation::Formation;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// How often each looks round, in ticks: twice a second.
const LOOK: usize = 8;

/// It's there once it's this near, in leptons; or that near and standing
/// still, as someone else may have the place.
const THERE: i32 = 0x0180;
const NEAR: i32 = 0x0380;

impl World {
    /// Sends a soldier or vehicle off.
    pub(crate) fn start_march(
        &mut self,
        object: ObjectRef,
        cell: CellNumber,
        formation: Option<u32>,
    ) {
        if !self.can_march(object) {
            return;
        }
        self.assign_target(object, None);
        let now = self.frame;
        let foot = self.foot_mut(object);
        foot.march = Some(cell);
        foot.formation = formation.map(|group| Formation::new(group, now));
        self.march_on(object, cell);
    }

    /// Whether it's a soldier or vehicle on the map. (One without a weapon
    /// just goes there.)
    pub(crate) fn can_march(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_))
            && self.exists(object)
            && !self.in_limbo(object)
            && self.strength_of(object) > 0
    }

    pub(crate) fn is_armed(&self, object: ObjectRef) -> bool {
        self.weapons_of(object).0 != td_data::WEAPON_NONE
    }

    /// No longer marching.
    pub(crate) fn end_march(&mut self, object: ObjectRef) {
        if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_)) && self.exists(object) {
            let foot = self.foot_mut(object);
            foot.march = None;
            foot.formation = None;
        }
    }

    fn march_on(&mut self, object: ObjectRef, cell: CellNumber) {
        self.assign_destination(object, Some(Target::Cell(cell)));
        self.assign_mission(object, Mission::Move);
    }

    /// Whoever is marching stops to fight, goes on, or has arrived.
    pub(crate) fn march_ai(&mut self) {
        let now = self.frame as usize;
        let turn = |id: &usize| (now + id).is_multiple_of(LOOK);
        let soldiers = self.infantry.ids().iter().copied().filter(turn);
        let vehicles = self.units.ids().iter().copied().filter(turn);
        let all: Vec<(ObjectRef, CellNumber)> = soldiers
            .map(ObjectRef::Infantry)
            .chain(vehicles.map(ObjectRef::Unit))
            .filter_map(|o| Some((o, self.foot(o).march?)))
            .collect();
        for (me, goal) in all {
            if !self.can_march(me) || self.is_tethered(me) {
                continue;
            }
            let target = self.tar_com_of(me);
            let fighting = self.target_legal(target) && self.in_range_target(me, target, 0, true);
            let target = if fighting {
                target
            } else if !self.is_armed(me) {
                None
            } else {
                self.greatest_threat(me, THREAT_RANGE)
            };
            if self.target_legal(target) {
                self.keep_together(me, true);
                if !fighting {
                    self.assign_target(me, target);
                }
                if self.nav_com_of(me) == Some(Target::Cell(goal)) {
                    self.assign_destination(me, None);
                }
                // Told to attack it, it goes as near as it likes to be.
                let mission = if self.is_close_enough(me, target) {
                    Mission::Guard
                } else {
                    Mission::Attack
                };
                if mission == Mission::Guard && self.nav_com_of(me).is_some() {
                    self.assign_destination(me, None);
                }
                if self.missions(me).and_then(|m| m.queued.or(m.current)) != Some(mission) {
                    self.assign_mission(me, mission);
                }
                continue;
            }
            let away = distance(self.center_coord_of(me), cell_coord(goal));
            let foot = self.foot(me);
            let still = !foot.is_driving && !foot.formation.is_some_and(|f| f.is_waiting);
            if away <= THERE || (away <= NEAR && still && self.nav_com_of(me).is_none()) {
                self.end_march(me);
            } else if self.keep_together(me, false) {
                if self.nav_com_of(me).is_some() {
                    self.assign_destination(me, None);
                }
                if self.missions(me).and_then(|m| m.queued.or(m.current)) != Some(Mission::Guard) {
                    self.assign_mission(me, Mission::Guard);
                }
            } else if self.nav_com_of(me) != Some(Target::Cell(goal)) {
                self.march_on(me, goal);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Event;
    use crate::house::House;
    use crate::report::Order;
    use td_data::Theater;
    use td_formats::Profile;

    /// GDI's Humvee at (10, 20), and a rifleman of Nod's beside its way east,
    /// who doesn't fight back.
    fn scene() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[Map]\r\nX=1\r\nY=1\r\nWidth=62\r\nHeight=62\r\n\
              [UNITS]\r\n0=GoodGuy,JEEP,256,1290,64,Guard,None\r\n\
              [INFANTRY]\r\n0=BadGuy,E1,256,1237,0,Sleep,192,None\r\n",
        );
        let mut world = World::for_scenario("MARCH", &ini, Theater::Temperate);
        world.bounds = crate::map::MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.infantry[0].discovered = u16::MAX;
        world
    }

    const HUMVEE: ObjectRef = ObjectRef::Unit(0);
    const GOAL: CellNumber = 20 * 64 + 35;

    #[test]
    fn it_fights_on_the_way_and_then_goes_on() {
        let mut world = scene();
        assert!(world.give(House::Good, HUMVEE, Order::March(GOAL)));
        let mut fell_at = None;
        for tick in 0..1500 {
            world.tick(&[]);
            if fell_at.is_none() && world.infantry.get(0).is_none() {
                fell_at = Some((tick, world.units[0].cell() % 64));
            }
        }
        let (_, x) = fell_at.expect("the rifleman is dealt with");
        assert!(x < 30, "it stopped for him, and not at the end: {x}");
        let away = distance(world.center_coord_of(HUMVEE), cell_coord(GOAL));
        assert!(away <= NEAR, "and it got there: {away}");
        assert_eq!(world.units[0].foot.march, None);
    }

    #[test]
    fn another_order_ends_it() {
        let mut world = scene();
        world.give(House::Good, HUMVEE, Order::March(GOAL));
        world.tick(&[]);
        world.tick(&[]);
        assert_eq!(world.units[0].foot.march, Some(GOAL));
        world.queue_event(Event::Idle(HUMVEE));
        world.tick(&[]);
        world.tick(&[]);
        assert_eq!(world.units[0].foot.march, None);
    }
}
