//! Standing orders, which the original's player doesn't have: what to do
//! until told otherwise. Any other order ends them, and nothing here runs
//! unless one is given.
//!
//! - **On guard** ([`Standing::Post`]): each keeps its place, and fights what
//!   comes in reach. When one of them is shot at, or fights, those posted
//!   near it ([`HEARS`]) come to help, unless the enemy is too far off
//!   ([`LEASH`]), and then go back. (The original's guards let artillery
//!   pound them, and each other, from out of their reach.) Rocket soldiers
//!   who would have to set up again stay where they are.
//! - **On patrol** ([`Standing::Patrol`]): there and back in formation (see
//!   [`crate::formation`]), fighting on the way, until told otherwise.
//! - **Rally points** ([`World::set_rally`]): what a factory makes goes
//!   there, fighting on the way.

use crate::combat::THREAT_RANGE;
use crate::command::Event;
use crate::coord::{cell_coord, distance};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::path::MoveType;
use crate::target::Target;
use crate::world::World;

/// How often each looks round, in ticks: twice a second.
const LOOK: usize = 8;

/// Those posted this near each other help each other, in leptons.
const HEARS: i32 = 10 * 256;

/// Nobody goes for an enemy further than this from their post, in leptons.
const LEASH: i32 = 13 * 256;

/// How long they go after someone who has shot at one of them: 10 seconds.
const ALARMED: u32 = 10 * crate::logic::TICKS_PER_SECOND as u32;

/// A patrol waits no longer than this for its last ones: 20 seconds.
const WAITS: u32 = 20 * crate::logic::TICKS_PER_SECOND as u32;

/// This near its post, it's there, in leptons.
const THERE: i32 = 0x0180;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Standing {
    /// Keeps this place, and helps those near it.
    Post {
        cell: CellNumber,
        /// Who last shot at it, and when.
        shot_by: Option<(ObjectRef, u32)>,
    },
    /// Goes to and fro, as one of a group.
    Patrol {
        /// Where it comes from, and where it's going.
        from: CellNumber,
        to: CellNumber,
        group: u32,
        /// When it got there, if it has.
        there: Option<u32>,
    },
    /// Just made, and to go there once it's out of the factory.
    Rally(CellNumber),
}

impl World {
    fn standing(&self, object: ObjectRef) -> Option<Standing> {
        self.foot(object).standing
    }

    /// What the object was told to do until told otherwise, if it was.
    pub fn standing_order(&self, object: ObjectRef) -> Option<Standing> {
        (matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_)) && self.exists(object))
            .then(|| self.standing(object))
            .flatten()
    }

    /// Another order: it's no longer marching, nor has it a standing order.
    pub(crate) fn stand_down(&mut self, object: ObjectRef) {
        self.end_march(object);
        if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_)) && self.exists(object) {
            self.foot_mut(object).standing = None;
        }
    }

    /// `house`'s take up guard where they are.
    pub fn post(&mut self, house: House, group: &[ObjectRef]) {
        for &whom in group {
            if self.can_march(whom) && self.owner_of(whom) == Some(house) {
                let cell = crate::coord::coord_cell(self.center_coord_of(whom));
                let standing = Standing::Post {
                    cell,
                    shot_by: None,
                };
                self.queue_event(Event::Stand { whom, standing });
            }
        }
    }

    /// `house`'s go to and fro between here and `goal`.
    pub fn patrol(&mut self, house: House, group: &[ObjectRef], goal: CellNumber) {
        let group: Vec<ObjectRef> = group
            .iter()
            .copied()
            .filter(|&o| self.can_march(o) && self.owner_of(o) == Some(house))
            .collect();
        let number = self.frame;
        for (whom, to) in self.places(&group, goal) {
            let standing = Standing::Patrol {
                from: crate::coord::coord_cell(self.center_coord_of(whom)),
                to,
                group: number,
                there: None,
            };
            self.queue_event(Event::Stand { whom, standing });
        }
    }

    /// The order is carried out.
    pub(crate) fn start_standing(&mut self, object: ObjectRef, standing: Standing) {
        self.stand_down(object);
        self.assign_target(object, None);
        match standing {
            Standing::Post { .. } => {
                self.assign_destination(object, None);
                self.assign_mission(object, Mission::Guard);
            }
            Standing::Patrol { to, group, .. } => self.start_march(object, to, Some(group)),
            Standing::Rally(_) => {}
        }
        self.foot_mut(object).standing = Some(standing);
    }

    /// One with a post has been shot at.
    pub(crate) fn note_shooter(&mut self, object: ObjectRef, shooter: ObjectRef) {
        let now = self.frame;
        let enemy = !self.is_ally(
            self.owner_of(object).expect("soldiers have owners"),
            self.owner_of(shooter),
        );
        if enemy && let Some(Standing::Post { shot_by, .. }) = &mut self.foot_mut(object).standing {
            *shot_by = Some((shooter, now));
        }
    }

    /// The buildings whose units can be given a rally point.
    pub fn has_rally(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Building(b)
            if self.buildings.get(b).is_some_and(|b|
                matches!(b.class().name, "PYLE" | "HAND" | "WEAP" | "AFLD")))
    }

    /// The player's selected factories.
    pub fn rallying(&self) -> Vec<usize> {
        let player = Some(self.scenario.player);
        let chosen = self.selection.iter();
        chosen
            .filter(|&&o| self.has_rally(o) && self.owner_of(o) == player)
            .filter_map(|o| match o {
                ObjectRef::Building(b) => Some(*b),
                _ => None,
            })
            .collect()
    }

    /// What the selected factories make goes to `cell` from now on; or if
    /// that's on one of them, stays there as it used to.
    pub(crate) fn set_rally(&mut self, cell: CellNumber) {
        let chosen = self.rallying();
        let on_one = chosen.iter().any(|&b| {
            let (at, class) = (self.buildings[b].cell(), self.buildings[b].class());
            let (x, y) = (cell % 64, cell / 64);
            (at % 64..at % 64 + class.width as u16).contains(&x)
                && (at / 64..at / 64 + class.height as u16).contains(&y)
        });
        for b in chosen {
            self.buildings[b].rally = (!on_one).then_some(cell);
        }
    }

    /// `object` has just been let out of the factory.
    pub(crate) fn rally(&mut self, factory: usize, object: ObjectRef) {
        let is_harvester =
            matches!(object, ObjectRef::Unit(u) if self.units[u].class().is_harvester);
        if let Some(cell) = self.buildings[factory].rally
            && !is_harvester
        {
            self.foot_mut(object).standing = Some(Standing::Rally(cell));
        }
    }

    /// Everyone with a standing order sees to it.
    pub(crate) fn standing_ai(&mut self) {
        let now = self.frame as usize;
        let turn = |id: &usize| (now + id).is_multiple_of(LOOK);
        let soldiers = self.infantry.ids().iter().copied().filter(turn);
        let vehicles = self.units.ids().iter().copied().filter(turn);
        let all: Vec<ObjectRef> = soldiers
            .map(ObjectRef::Infantry)
            .chain(vehicles.map(ObjectRef::Unit))
            .filter(|&o| self.standing(o).is_some())
            .collect();
        for me in all {
            if !self.can_march(me) || self.is_tethered(me) {
                continue;
            }
            match self.standing(me) {
                Some(Standing::Post { cell, .. }) => self.keep_post(me, cell),
                Some(Standing::Patrol { group, there, .. }) => self.keep_patrol(me, group, there),
                Some(Standing::Rally(cell)) => self.go_to_rally(me, cell),
                None => {}
            }
        }
    }

    fn keep_post(&mut self, me: ObjectRef, post: CellNumber) {
        let target = self.tar_com_of(me);
        let fighting = self.target_legal(target) && self.in_range_target(me, target, 0, true);
        if fighting || !self.is_armed(me) {
            return;
        }
        let near = self.greatest_threat(me, THREAT_RANGE);
        let target = if self.target_legal(near) {
            near
        } else {
            self.called_to(me, post).map(Target::Object)
        };
        let away = distance(self.center_coord_of(me), cell_coord(post));
        if self.target_legal(target) {
            if self.foot(me).march.is_some() {
                self.end_march(me);
            }
            if self.tar_com_of(me) != target {
                self.assign_target(me, target);
                self.assign_destination(me, None);
            }
            if self.missions(me).and_then(|m| m.queued.or(m.current)) != Some(Mission::Attack) {
                self.assign_mission(me, Mission::Attack);
            }
        } else if self.foot(me).march.is_none() {
            if self.target_legal(self.tar_com_of(me)) {
                self.assign_target(me, None);
                self.assign_destination(me, None);
            }
            if away > THERE {
                self.start_march(me, post, None);
            } else if self.missions(me).and_then(|m| m.queued.or(m.current))
                == Some(Mission::Attack)
            {
                self.assign_mission(me, Mission::Guard);
            }
        }
    }

    /// Whom those posted near `me`, or it itself, are fighting or were shot
    /// at by: the nearest, if it's one to go after.
    fn called_to(&self, me: ObjectRef, post: CellNumber) -> Option<ObjectRef> {
        if self.is_rocketeer(me) {
            return None;
        }
        let house = self.owner_of(me)?;
        let here = self.center_coord_of(me);
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        let vehicles = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        soldiers
            .chain(vehicles)
            .filter_map(|friend| {
                let Some(Standing::Post { cell, shot_by }) = self.standing(friend) else {
                    return None;
                };
                if self.owner_of(friend) != Some(house)
                    || self.strength_of(friend) <= 0
                    || distance(cell_coord(cell), cell_coord(post)) > HEARS
                {
                    return None;
                }
                let shooter = shot_by
                    .filter(|&(_, when)| self.frame.saturating_sub(when) < ALARMED)
                    .map(|(by, _)| by);
                let target = self.tar_com_of(friend);
                let fought = match target {
                    Some(Target::Object(o)) if self.in_range_target(friend, target, 0, true) => {
                        Some(o)
                    }
                    _ => None,
                };
                Some([shooter, fought])
            })
            .flatten()
            .flatten()
            .filter(|&foe| {
                !matches!(foe, ObjectRef::Aircraft(_))
                    && self.target_legal(Some(Target::Object(foe)))
                    && self.strength_of(foe) > 0
                    && !self.is_ally(house, self.owner_of(foe))
                    && self.house_knows(house, foe)
                    && distance(self.center_coord_of(foe), cell_coord(post)) <= LEASH
            })
            .min_by_key(|&foe| distance(self.center_coord_of(foe), here))
    }

    /// Once all of a patrol are there, or enough time has passed, they go
    /// back.
    fn keep_patrol(&mut self, me: ObjectRef, group: u32, there: Option<u32>) {
        if self.foot(me).march.is_some() {
            return;
        }
        let now = self.frame;
        let since = there.unwrap_or(now);
        if there.is_none()
            && let Some(Standing::Patrol { there, .. }) = &mut self.foot_mut(me).standing
        {
            *there = Some(now);
        }
        let house = self.owner_of(me);
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        let vehicles = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let all: Vec<ObjectRef> = soldiers
            .chain(vehicles)
            .filter(|&o| {
                matches!(self.standing(o), Some(Standing::Patrol { group: g, .. }) if g == group)
                    && self.owner_of(o) == house
                    && self.can_march(o)
            })
            .collect();
        if now - since < WAITS && all.iter().any(|&o| self.foot(o).march.is_some()) {
            return;
        }
        for o in all {
            if let Some(Standing::Patrol { from, to, .. }) = self.standing(o) {
                self.start_march(o, from, Some(group));
                self.foot_mut(o).standing = Some(Standing::Patrol {
                    from: to,
                    to: from,
                    group,
                    there: None,
                });
            }
        }
    }

    /// Out of the factory, it goes to the nearest free place to `goal`.
    fn go_to_rally(&mut self, me: ObjectRef, goal: CellNumber) {
        if self.foot(me).is_driving || self.nav_com_of(me).is_some() {
            return;
        }
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        let vehicles = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let is_soldier = matches!(me, ObjectRef::Infantry(_));
        // (Soldiers can share a cell with each other.)
        let taken: Vec<CellNumber> = soldiers
            .filter(|_| !is_soldier)
            .chain(vehicles)
            .filter_map(|o| self.foot(o).march)
            .collect();
        let cell = self
            .ground_round(&[me], goal)
            .into_iter()
            .find(|c| {
                !taken.contains(c) && self.can_enter_cell(me, i32::from(*c)) <= MoveType::Cloak
            })
            .unwrap_or(goal);
        self.stand_down(me);
        self.start_march(me, cell, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::sidebar::Construction;
    use td_data::BuildKind;
    use td_data::Theater;
    use td_formats::Profile;

    fn scene(player: &str, scenario: &str, rest: &str) -> World {
        let ini = Profile::new(
            format!(
                "[Basic]\r\nPlayer={player}\r\nBuildLevel=12\r\n\
                 [Map]\r\nX=1\r\nY=1\r\nWidth=62\r\nHeight=62\r\n{rest}"
            )
            .as_bytes(),
        );
        let mut world = World::for_scenario(scenario, &ini, Theater::Temperate);
        world.bounds = crate::map::MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        world
    }

    fn cell(world: &World, object: ObjectRef) -> CellNumber {
        crate::coord::coord_cell(world.center_coord_of(object))
    }

    const FIRST: ObjectRef = ObjectRef::Unit(0);
    const SECOND: ObjectRef = ObjectRef::Unit(1);

    /// Two medium tanks on guard six cells apart, and a gun shelling one of
    /// them from out of its reach. Whether the gun is gone in the end, and
    /// where the tanks are.
    fn shelled(order: Command) -> (bool, [CellNumber; 2]) {
        let mut world = scene(
            "GoodGuy",
            "POST",
            "[UNITS]\r\n0=GoodGuy,MTNK,256,1290,64,Guard,None\r\n\
             1=GoodGuy,MTNK,256,1674,64,Guard,None\r\n\
             2=BadGuy,ARTY,256,1296,192,Guard,None\r\n",
        );
        world.units[2].discovered = u16::MAX;
        world.tick(&[Command::Select(FIRST), Command::Select(SECOND), order]);
        for _ in 0..1500 {
            world.tick(&[]);
        }
        let gone = world.units.get(2).is_none();
        (gone, [cell(&world, FIRST), cell(&world, SECOND)])
    }

    #[test]
    fn those_on_guard_help_each_other_and_go_back() {
        let (gone, places) = shelled(Command::Post);
        assert!(gone, "they dealt with the gun");
        for (at, post) in places.into_iter().zip([1290, 1674]) {
            let away = distance(cell_coord(at), cell_coord(post));
            assert!(away <= THERE, "back at {post}, not {at}");
        }
    }

    #[test]
    fn a_patrol_goes_to_and_fro_until_told_otherwise() {
        let mut world = scene(
            "GoodGuy",
            "PATROL",
            "[UNITS]\r\n0=GoodGuy,MTNK,256,1290,64,Guard,None\r\n\
             1=GoodGuy,JEEP,256,1354,64,Guard,None\r\n\
             2=BadGuy,HARV,256,3900,192,Sleep,None\r\n",
        );
        world.tick(&[
            Command::Select(FIRST),
            Command::Select(SECOND),
            Command::Patrol(1310),
        ]);
        let mut turns = 0;
        let mut far = false;
        for _ in 0..6000 {
            world.tick(&[]);
            let x = cell(&world, FIRST) % 64;
            if (far && x <= 12) || (!far && x >= 27) {
                far = !far;
                turns += 1;
            }
        }
        assert!(turns >= 4, "there and back, twice: {turns}");
        world.tick(&[Command::Stop]);
        world.tick(&[]);
        world.tick(&[]);
        assert_eq!(world.standing_order(FIRST), None);
    }

    #[test]
    fn what_a_factory_makes_goes_to_its_rally_point() {
        for (player, scenario, factory, kind, name) in [
            ("GoodGuy", "SCG12EA", "WEAP", BuildKind::Unit, "JEEP"),
            ("GoodGuy", "SCG12EA", "PYLE", BuildKind::Infantry, "E1"),
            ("BadGuy", "SCB12EA", "AFLD", BuildKind::Unit, "BGGY"),
        ] {
            let enemy = if player == "GoodGuy" {
                "BadGuy"
            } else {
                "GoodGuy"
            };
            let mut world = scene(
                player,
                scenario,
                &format!(
                    "[STRUCTURES]\r\n0={player},{factory},256,1300,0,None\r\n\
                     1={player},NUKE,256,1306,0,None\r\n\
                     2={player},PROC,256,1612,0,None\r\n\
                     [INFANTRY]\r\n0={enemy},E1,256,3900,0,Sleep,0,None\r\n\
                     1={player},E3,256,1236,0,Guard,0,None\r\n"
                ),
            );
            world.credits = [5000; _];
            let (goal, b) = (2340, ObjectRef::Building(0));
            let id = match kind {
                BuildKind::Unit => td_data::UnitType::from_name(name).unwrap().id,
                _ => td_data::InfantryType::from_name(name).unwrap().id,
            };
            world.tick(&[
                Command::Select(b),
                Command::Rally(goal),
                Command::Sidebar(Construction::Start, kind, id),
            ]);
            let is_it = |w: &World| {
                let units = w.units.iter().filter(|(_, u)| u.class().name == name);
                let men = w.infantry.iter();
                let men =
                    men.filter(|(_, i)| i.class().name == name && i.house == w.scenario.player);
                let mut all = units
                    .map(|(i, _)| ObjectRef::Unit(i))
                    .chain(men.map(|(i, _)| ObjectRef::Infantry(i)));
                all.next()
            };
            for _ in 0..3500 {
                world.tick(&[]);
            }
            let made = is_it(&world).unwrap_or_else(|| panic!("{factory} made a {name}"));
            let away = distance(world.center_coord_of(made), cell_coord(goal));
            assert!(away <= 0x200, "{name} from {factory}: {away} away");
            // On the factory itself: no longer.
            world.tick(&[Command::Rally(1300)]);
            assert_eq!(world.buildings[0].rally, None);
        }
    }
}
