//! Reinforcements: a trigger's team type brought onto the map at once,
//! made from nothing (the house's production plays no part). Each member is
//! made, joins a new team of the type (forced to set out at once) if the
//! type has missions, and comes in from somewhere off the map depending on
//! what the type holds: by the house's edge for ground forces, by air,
//! landing on a beach by hovercraft, or along the shipping lane.
//!
//! The first transport carries the others in. Aircraft carrying others, and
//! the A10, are lent, and leave when done.
//!
//! Not ported yet: the hovercraft and the gunboat (by sea), and the cargo
//! plane.
//!
//! port: REINF.CPP, DISPLAY.CPP DisplayClass::Calculated_Cell

use td_data::UnitType;
use td_formats::Profile;

use crate::coord::{cell_coord, coord_cell};
use crate::dir::facing_dir;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::path::{FacingType, MoveType, adjacent};
use crate::target::Target;
use crate::team::MemberType;
use crate::unit::Unit;
use crate::world::World;

/// Where reinforcements come from (C++ `SourceType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    North,
    East,
    South,
    West,
    Shipping,
    Beach,
    Air,
    Visible,
    EnemyBase,
    HomeBase,
    Ocean,
}

impl Source {
    const ALL: [Source; 11] = [
        Source::North,
        Source::East,
        Source::South,
        Source::West,
        Source::Shipping,
        Source::Beach,
        Source::Air,
        Source::Visible,
        Source::EnemyBase,
        Source::HomeBase,
        Source::Ocean,
    ];
    const NAMES: [&str; 11] = [
        "North",
        "East",
        "South",
        "West",
        "Shipping",
        "Beach",
        "Air",
        "Visible",
        "EnemyBase",
        "HomeBase",
        "Ocean",
    ];

    /// port: CONQUER.CPP Source_From_Name
    fn from_name(name: &str) -> Option<Source> {
        Self::NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .map(|i| Self::ALL[i])
    }
}

/// Each house's edge for reinforcements: `Edge` in its section, north if
/// missing or unknown.
///
/// port: HOUSE.CPP HouseClass::Read_INI (Edge)
pub fn read_edges(ini: &Profile) -> [Source; House::ALL.len()] {
    House::ALL.map(|house| {
        let name = ini
            .string(house.ini_name(), "Edge", 127)
            .unwrap_or_default();
        Source::from_name(&name).unwrap_or(Source::North)
    })
}

/// A reinforcement made but not yet placed.
#[derive(Clone, Copy)]
enum Made {
    Unit(usize),
    Infantry(usize),
    Aircraft(usize),
}

impl Made {
    fn object(self) -> ObjectRef {
        match self {
            Made::Unit(u) => ObjectRef::Unit(u),
            Made::Infantry(i) => ObjectRef::Infantry(i),
            Made::Aircraft(a) => ObjectRef::Aircraft(a),
        }
    }
}

impl World {
    /// A new vehicle for the house, in limbo: `new UnitClass`, which rolls
    /// for a lemon. None if every slot is taken.
    ///
    /// port: UDATA.CPP UnitTypeClass::Create_One_Of, UNIT.CPP
    /// UnitClass::UnitClass
    pub(crate) fn create_unit(&mut self, class: &UnitType, house: House) -> Option<usize> {
        let mut unit = Unit::new(class, house, 0, 0, self.frame);
        unit.is_in_limbo = true;
        unit.foot.is_locked = false;
        let id = self.units.alloc(unit).ok()?;
        self.units[id].is_a_lemon = self.roll_lemon(house);
        Some(id)
    }

    /// A new aircraft for the house, in limbo and in flight: `new
    /// AircraftClass`, which rolls for a lemon. None if every slot is taken.
    ///
    /// port: AADATA.CPP AircraftTypeClass::Create_One_Of, AIRCRAFT.CPP
    /// AircraftClass::AircraftClass
    pub(crate) fn create_aircraft(
        &mut self,
        class: &td_data::AircraftType,
        house: House,
    ) -> Option<usize> {
        let id = self
            .aircraft
            .alloc(crate::aircraft::Aircraft::new(class, house, self.frame))
            .ok()?;
        self.aircraft[id].is_a_lemon = self.roll_lemon(house);
        Some(id)
    }

    /// A cell to bring reinforcements in at, for the house: for an edge, a
    /// clear one (with clear ground inside it) just off the map, starting
    /// from a random place along it; none if the whole edge is blocked. A
    /// cell with something in it is passed over for another.
    ///
    /// Not ported yet: the shipping lane, the beach, by air, and the rest.
    ///
    /// port: DISPLAY.CPP DisplayClass::Calculated_Cell
    pub(crate) fn calculated_cell(&mut self, source: Source) -> CellNumber {
        let b = self.bounds;
        let init = self.scenario_init != 0;
        let clear = |world: &World, cell: i32| {
            world.cells[(cell & 0xFFF) as usize].is_generally_clear(init)
        };
        let xy = |x: i32, y: i32| y * 64 + x;
        let mut cell = 0;
        while cell == 0 {
            match source {
                Source::North | Source::South => {
                    let (y, inward) = if source == Source::North {
                        (b.y - 1, 64)
                    } else {
                        (b.y + b.height, -64)
                    };
                    let index = self.rand.irandom(1, b.width);
                    let mut found = false;
                    for x in 0..b.width {
                        cell = xy(b.x + (x + index) % b.width, y);
                        if clear(self, cell) && clear(self, cell + inward) {
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        return 0;
                    }
                }
                Source::East | Source::West => {
                    let (x, inward) = if source == Source::East {
                        (b.x + b.width, -1)
                    } else {
                        (b.x - 1, 1)
                    };
                    let index = self.rand.irandom(1, b.height);
                    let mut found = false;
                    for y in 0..b.height {
                        cell = xy(x, b.y + (y + index) % b.height);
                        if clear(self, cell) && clear(self, cell + inward) {
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        return 0;
                    }
                }
                // By air: the reinforcement waypoint, or the nearest free
                // cell within six of it.
                Source::Air => {
                    cell = self.waypoints[crate::trigger::WAYPT_REINF];
                    if cell < 1 {
                        debug_assert!(false, "air reinforcements with no waypoint aren't ported");
                        return 0;
                    }
                    if self.cell_techno(cell as CellNumber).is_some() {
                        for radius in 1..7u16 {
                            let at =
                                self.coord_scatter(cell_coord(cell as CellNumber), radius << 8);
                            let newcell = coord_cell((at & 0xFF00_FF00) | 0x0080_0080);
                            if self.bounds.contains(i32::from(newcell))
                                && self.cell_techno(newcell).is_none()
                            {
                                cell = i32::from(newcell);
                                break;
                            }
                        }
                    }
                }
                Source::EnemyBase | Source::HomeBase => return 0,
                _ => {
                    debug_assert!(false, "reinforcements from {source:?} aren't ported");
                    return 0;
                }
            }
            cell &= 0x0FFF;
            if cell != 0 && self.cell_techno(cell as CellNumber).is_some() {
                cell = 0;
            }
        }
        cell as CellNumber
    }

    /// Brings in the team type as reinforcements. Returns whether any came.
    ///
    /// port: REINF.CPP Do_Reinforcements
    pub(crate) fn do_reinforcements(&mut self, team_type: usize) -> bool {
        let ttype = &self.team_types[team_type];
        if ttype.members.is_empty() {
            return false;
        }
        let Some(house) = ttype.house else {
            debug_assert!(false, "reinforcements for no house aren't ported");
            return false;
        };
        let members = ttype.members.clone();
        let has_missions = !ttype.missions.is_empty();

        // A team for them, if they have missions: forced to set out at once.
        let mut team = None;
        if has_missions {
            let Some(t) = self.new_team(team_type, house) else {
                return false;
            };
            let t_ = &mut self.teams[t];
            t_.is_forced_active = true;
            t_.is_under_strength = false;
            team = Some(t);
        }

        // Where they come from depends on what they are: aircraft fly in,
        // the hovercraft lands on a beach, the gunboat sails in, and the
        // rest drive in from the house's edge.
        let mut airtransport = false;
        let mut watertransport = false;
        let mut onlytransport = true;
        for &(kind, _) in &members {
            match kind {
                MemberType::Aircraft(_) => airtransport = true,
                MemberType::Unit(c) if c.is_transporter => watertransport = c.name == "LST",
                _ => onlytransport = false,
            }
        }
        let first_is_gunboat = matches!(members[0].0, MemberType::Unit(c) if c.name == "BOAT");
        let source = if airtransport {
            Source::Air
        } else if watertransport {
            Source::Beach
        } else if first_is_gunboat {
            Source::Shipping
        } else {
            self.houses[house as usize].edge
        };
        debug_assert!(
            !matches!(source, Source::Beach | Source::Shipping),
            "reinforcements by sea aren't ported"
        );

        // Make them all (as at the start, so the team takes them in limbo):
        // transports in one list, the rest in another.
        let mut made = Vec::new();
        let mut transports = Vec::new();
        for &(kind, count) in &members {
            for _ in 0..count {
                self.scenario_init += 1;
                let new = match kind {
                    MemberType::Unit(c) => self.create_unit(c, house).map(Made::Unit),
                    MemberType::Infantry(c) => self.create_infantry(c, house).map(Made::Infantry),
                    MemberType::Aircraft(c) => self.create_aircraft(c, house).map(Made::Aircraft),
                };
                self.scenario_init -= 1;
                if let Some(new) = new {
                    let hover = matches!(kind, MemberType::Unit(c) if c.name == "LST");
                    if let Some(t) = team
                        && !hover
                    {
                        self.scenario_init += 1;
                        self.team_add(t, new.object(), None);
                        self.scenario_init -= 1;
                    }
                    let is_transport = match kind {
                        MemberType::Unit(c) => c.is_transporter && !airtransport,
                        MemberType::Aircraft(c) => c.is_transporter,
                        MemberType::Infantry(_) => false,
                    };
                    // Aircraft carrying others are lent, and so is the A10.
                    if let Made::Aircraft(a) = new {
                        let a10 = self.aircraft[a].class().name == "A10";
                        if (is_transport && !onlytransport) || (!is_transport && a10) {
                            self.aircraft[a].is_a_loaner = true;
                        }
                    }
                    if is_transport {
                        transports.push(new);
                    } else {
                        made.push(new);
                    }
                }
            }
        }
        if made.is_empty() && transports.is_empty() {
            if let Some(t) = team {
                self.delete_team(t);
            }
            return false;
        }
        // The original lists each new one ahead of those before it.
        made.reverse();
        transports.reverse();
        // The first transport carries all the rest in.
        if let Some(&carrier) = transports.first() {
            if !made.is_empty() {
                let passengers: Vec<ObjectRef> = made.iter().map(|m| m.object()).collect();
                match carrier {
                    Made::Unit(c) => self.unit_attach(c, &passengers),
                    Made::Aircraft(c) => self.aircraft_attach(c, &passengers),
                    Made::Infantry(_) => unreachable!("soldiers carry no one"),
                }
            }
            made = transports;
        }

        match source {
            Source::North | Source::South | Source::East | Source::West => {
                let eface = (source as u8 * 2) as FacingType;
                let mut newcell = i32::from(self.calculated_cell(source));
                let mut pending = made.into_iter();
                let mut object = pending.next();
                while newcell > 0
                    && let Some(o) = object
                {
                    let ok = self.reinforcement_unlimbo(o, newcell, facing_dir(eface as u8));
                    if ok {
                        debug_assert!(team.is_some(), "reinforcements with no team aren't ported");
                        self.assign_mission(o.object(), Mission::Guard);
                        self.commence(o.object());
                    } else {
                        // Try a neighbouring cell off the map instead.
                        let entry = (0..8).find_map(|adj| {
                            let trycell = adjacent(newcell, adj);
                            (!self.bounds.contains(trycell)
                                && self.can_enter_cell(o.object(), trycell) == MoveType::Ok)
                                .then_some(trycell)
                        });
                        if let Some(trycell) = entry {
                            newcell = trycell;
                            continue;
                        }
                        // None: this one stays in limbo, and the rest go.
                        debug_assert!(
                            matches!(o, Made::Unit(_)),
                            "a soldier left in limbo isn't ported"
                        );
                        newcell = -1;
                    }
                    object = pending.next();
                }
                for rest in pending {
                    self.delete_reinforcement(rest);
                }
            }
            Source::Air => {
                let mut placed = false;
                let mut target = None;
                for o in made {
                    let Made::Aircraft(a) = o else {
                        unreachable!("only aircraft come by air")
                    };
                    let edge = self.houses[house as usize].edge;
                    self.scenario_init += 1;
                    let newcoord = cell_coord(self.calculated_cell(edge));
                    self.scenario_init -= 1;
                    debug_assert!(
                        self.aircraft[a].class().name != "C17",
                        "the cargo plane isn't ported"
                    );
                    self.scenario_init += 1;
                    self.aircraft_unlimbo(a, newcoord, crate::dir::DIR_W);
                    placed = true;
                    self.scenario_init -= 1;
                    let object = ObjectRef::Aircraft(a);
                    if team.is_none() {
                        let class = self.aircraft[a].class();
                        if class.is_fixed_wing {
                            self.assign_mission(object, Mission::Hunt);
                            if class.name == "A10" {
                                // All the A10s go for the first one's target.
                                if target.is_none() {
                                    target =
                                        self.greatest_threat(object, crate::combat::THREAT_NORMAL);
                                }
                                self.assign_target(object, target);
                            }
                        } else {
                            let mission =
                                if class.is_transporter && !self.aircraft[a].cargo.is_empty() {
                                    Mission::Unload
                                } else {
                                    Mission::Move
                                };
                            self.assign_mission(object, mission);
                            let cell = self.calculated_cell(Source::Air);
                            self.assign_destination(object, Some(Target::Cell(cell)));
                        }
                        self.commence(object);
                    }
                }
                if !placed && let Some(t) = team {
                    self.delete_team(t);
                }
                if !placed {
                    return false;
                }
            }
            _ => {
                debug_assert!(false, "reinforcements from {source:?} aren't ported");
                return false;
            }
        }
        // (The player's reinforcements are announced, which is speech only.)
        true
    }

    fn reinforcement_unlimbo(&mut self, made: Made, cell: i32, dir: crate::dir::Dir) -> bool {
        let coord = cell_coord(cell as CellNumber);
        match made {
            Made::Unit(u) => self.unit_unlimbo(u, coord, dir, false),
            Made::Infantry(i) => self.infantry_unlimbo(i, coord, dir, false),
            Made::Aircraft(_) => unreachable!("aircraft come by air"),
        }
    }

    /// Deletes a reinforcement that never came onto the map.
    fn delete_reinforcement(&mut self, made: Made) {
        match made {
            Made::Unit(u) => self.delete_unit(u),
            Made::Infantry(i) => self.delete_limbo_infantry(i),
            Made::Aircraft(a) => self.delete_aircraft(a),
        }
    }
}
