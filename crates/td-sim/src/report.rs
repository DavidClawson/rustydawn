//! What a commander gets to work with: a report of what their side knows,
//! and orders for what is theirs. Whoever commands through these (a brain,
//! see the `td-brains` crate) can't see more than a player in their place
//! would, nor do anything a player couldn't.

use crate::command::Event;
use crate::coord::coord_cell;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// A soldier or vehicle in a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub object: ObjectRef,
    /// Its name in the data, such as `MTNK`.
    pub name: &'static str,
    pub x: i32,
    pub y: i32,
    /// Strength now, in percent.
    pub health: i32,
    /// How far its weapons reach, in leptons (256 a cell); 0 if it has none.
    pub reach: i32,
    /// Its weapon pierces armour: a shell or a rocket.
    pub pierces: bool,
    /// What it costs.
    pub cost: i32,
    /// How fast it is (255 the fastest).
    pub speed: i32,
}

impl Entry {
    pub fn is_soldier(&self) -> bool {
        matches!(self.object, ObjectRef::Infantry(_))
    }
}

/// One of the side's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Own {
    pub entry: Entry,
    /// On its way somewhere.
    pub is_moving: bool,
    /// It has something to shoot at.
    pub is_fighting: bool,
    /// Pinned down, or a vehicle that can't move any more.
    pub is_held: bool,
}

/// What a side knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Ticks since the start, 15 a second.
    pub time: u32,
    /// The map's playable cells: the first column and row, and how many.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// The side's own soldiers and vehicles.
    pub own: Vec<Own>,
    /// The enemies it can see now.
    pub seen: Vec<Entry>,
}

/// An order to one soldier or vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Go there, whatever happens.
    Move(CellNumber),
    /// Go there, and fight what's met on the way (see [`crate::march`]).
    March(CellNumber),
    /// The same, all those told so together (see [`crate::formation`]).
    Form(CellNumber),
    Attack(ObjectRef),
    /// Stand here, and shoot at what comes in reach.
    Hold,
    /// The same, and help those near by (see [`crate::standing`]).
    Post,
    /// The original computer's order: go after the enemy, wherever it is.
    Hunt,
}

impl World {
    /// What `house` knows now. Without fog of war that's everything but
    /// what's cloaked, and the same goes for the original's computer.
    pub fn report(&self, house: House) -> Report {
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        let vehicles = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let (mut own, mut seen) = (Vec::new(), Vec::new());
        for object in soldiers.chain(vehicles) {
            if self.in_limbo(object) || self.strength_of(object) <= 0 {
                continue;
            }
            let owner = self.owner_of(object);
            if owner == Some(house) {
                let foot = self.foot(object);
                own.push(Own {
                    entry: self.entry(object),
                    is_moving: foot.is_driving || self.nav_com_of(object).is_some(),
                    is_fighting: self.target_legal(self.tar_com_of(object)),
                    is_held: self.is_pinned(object) || self.is_stuck(object),
                });
            } else if owner != Some(House::Neutral)
                && !self.is_ally(house, owner)
                && !self.is_cloaked(object, house)
                && self.house_knows(house, object)
            {
                seen.push(self.entry(object));
            }
        }
        Report {
            time: self.frame,
            x: self.bounds.x,
            y: self.bounds.y,
            width: self.bounds.width,
            height: self.bounds.height,
            own,
            seen,
        }
    }

    pub(crate) fn house_knows(&self, house: House, object: ObjectRef) -> bool {
        if !self.rules.fog_of_war() {
            true
        } else if house == self.scenario.player {
            self.player_knows(object)
        } else {
            !self.rules.sees_far() || self.foe_knows(object)
        }
    }

    fn entry(&self, object: ObjectRef) -> Entry {
        let cell = i32::from(coord_cell(self.center_coord_of(object)));
        let (name, full, cost, speed) = match object {
            ObjectRef::Infantry(i) => {
                let c = self.infantry[i].class();
                (
                    c.name,
                    i32::from(c.strength),
                    i32::from(c.cost),
                    i32::from(c.max_speed),
                )
            }
            ObjectRef::Unit(i) => {
                let c = self.units[i].class();
                (
                    c.name,
                    i32::from(c.strength),
                    i32::from(c.cost),
                    i32::from(c.max_speed),
                )
            }
            _ => unreachable!("reports have soldiers and vehicles only"),
        };
        let (primary, secondary) = self.weapons_of(object);
        let weapons = [primary, secondary].map(td_data::WeaponType::get);
        let weapons = || weapons.into_iter().flatten();
        let reach = weapons().map(|w| self.reach_of(object, w)).max();
        Entry {
            object,
            name,
            x: cell % 64,
            y: cell / 64,
            health: i32::from(self.strength_of(object)) * 100 / full.max(1),
            reach: reach.unwrap_or(0),
            pierces: weapons().any(|w| w.bullet().warhead == crate::combat::WARHEAD_AP),
            cost,
            speed,
        }
    }

    /// Gives an order to one of `house`'s, to be carried out next tick as
    /// the player's are. False if it isn't theirs, or can't be ordered.
    pub fn give(&mut self, house: House, object: ObjectRef, order: Order) -> bool {
        if !matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_))
            || !self.exists(object)
            || self.owner_of(object) != Some(house)
            || self.in_limbo(object)
        {
            return false;
        }
        let mission = |mission, target, destination| Event::MegaMission {
            whom: object,
            mission,
            target,
            destination,
        };
        let event = match order {
            Order::Move(cell) => mission(Mission::Move, None, Some(Target::Cell(cell))),
            Order::March(cell) => Event::March {
                whom: object,
                cell,
                formation: None,
            },
            // (On its own, that's all there is to it: see `send_fighting`.)
            Order::Form(cell) => Event::March {
                whom: object,
                cell,
                formation: None,
            },
            Order::Attack(enemy) => {
                // (Nor can they aim at what they don't know of.)
                if !self.exists(enemy) || !self.house_knows(house, enemy) {
                    return false;
                }
                mission(Mission::Attack, Some(Target::Object(enemy)), None)
            }
            Order::Hold => mission(Mission::Guard, None, None),
            Order::Post => Event::Stand {
                whom: object,
                standing: crate::standing::Standing::Post {
                    cell: coord_cell(self.center_coord_of(object)),
                    shot_by: None,
                },
            },
            Order::Hunt => mission(Mission::Hunt, None, None),
        };
        self.queue_event(event);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fog::Rules;
    use td_data::Theater;
    use td_formats::Profile;

    /// A tank a side, the width of the map apart.
    fn scene(rules: Rules) -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1290,64,Guard,None\r\n\
              1=BadGuy,LTNK,256,1330,192,Guard,None\r\n",
        );
        let mut world = World::for_scenario("REPORT", &ini, Theater::Temperate);
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.set_rules(rules);
        world.refresh_sight();
        world
    }

    #[test]
    fn neither_side_is_told_what_it_cannot_see() {
        let open = scene(Rules::default());
        let dark = scene(Rules {
            night: true,
            long_guns: true,
            ..Rules::default()
        });
        for house in [House::Good, House::Bad] {
            let report = open.report(house);
            assert_eq!((report.own.len(), report.seen.len()), (1, 1));
            let report = dark.report(house);
            assert_eq!((report.own.len(), report.seen.len()), (1, 0), "{house:?}");
        }
    }

    #[test]
    fn nobody_commands_the_other_side() {
        let mut world = scene(Rules::default());
        assert!(!world.give(House::Good, ObjectRef::Unit(1), Order::Hold));
        assert!(world.give(House::Bad, ObjectRef::Unit(1), Order::Hold));
    }

    #[test]
    fn nor_aims_at_what_it_does_not_know_of() {
        let mut world = scene(Rules {
            night: true,
            long_guns: true,
            ..Rules::default()
        });
        let attack = Order::Attack(ObjectRef::Unit(1));
        assert!(!world.give(House::Good, ObjectRef::Unit(0), attack));
    }
}
