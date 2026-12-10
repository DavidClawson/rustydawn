//! The computer's production: a factory building asks its house what to
//! build next, pays for it a step at a time, and lets it out when done.
//!
//! A house builds only once a "Production" trigger has started it. What it
//! suggests comes from its teams: soldiers and vehicles its teams (and the
//! team types it may make) still want, less the ones standing about with no
//! team. A computer house with a refinery and no harvester builds one first.
//! The construction yard rebuilds the base, and the helipad builds nothing.
//!
//! A factory outlives its building: destroyed mid-build, it goes on paying
//! until the item is finished, and then waits for ever with it in limbo (the
//! original abandons it only in code that is never compiled).
//!
//! The construction yard puts back the first building of the base plan
//! that isn't standing (see [`crate::base`]): once built it first has
//! anything friendly in the way move off, trying again every three seconds,
//! then sets the building down to go up where the plan has it.
//!
//! The airstrip's vehicles are flown in by a cargo plane, sent from the
//! east edge level with the runway (see [`World::cargo_plane_unload`]).
//!
//! Not ported yet: the player's production (the sidebar).
//!
//! port: FACTORY.CPP FactoryClass, HOUSE.CPP HouseClass::Suggest_New_Object,
//! BUILDING.CPP BuildingClass::AI (production), BuildingClass::Exit_Object

use td_data::{BuildKind, BuildingType, InfantryType, UnitType};

use crate::building::Building;
use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, desired_facing8};
use crate::harvest::Radio;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::{CellNumber, Facing, adjacent_cell};
use crate::mission::{Countdown, Mission};
use crate::path::MoveType;
use crate::stage::Stage;
use crate::target::Target;
use crate::world::World;

/// How many steps production is split into; each is paid for as it is made.
///
/// port: FACTORY.H FactoryClass::STEP_COUNT
pub const STEP_COUNT: u16 = 108;

/// The most factories at once.
///
/// port: DEFINES.H FACTORY_MAX
pub const FACTORY_MAX: usize = 32;

/// The track a vehicle drives out of the weapons factory on.
///
/// port: DRIVE.H DriveClass::OUT_OF_WEAPON_FACTORY
const OUT_OF_WEAPON_FACTORY: i32 = 66;

/// South-west (C++ `DIR_SW`).
const DIR_SW: crate::dir::Dir = 160;

/// Something a factory can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Product {
    Infantry(&'static InfantryType),
    Unit(&'static UnitType),
    Building(&'static BuildingType),
}

impl Product {
    /// What it costs (`Cost_Of`, and, with every house's cost bias 1, a
    /// factory's starting balance).
    fn cost(self) -> i32 {
        i32::from(match self {
            Product::Infantry(c) => c.cost,
            Product::Unit(c) => c.cost,
            Product::Building(c) => c.cost,
        })
    }

    /// What it costs without what comes with it: a helipad's aircraft, a
    /// refinery's harvester.
    ///
    /// port: TECHNO.CPP TechnoTypeClass::Raw_Cost, BDATA.CPP
    /// BuildingTypeClass::Raw_Cost
    pub(crate) fn raw_cost(self) -> i32 {
        let mut cost = self.cost();
        if let Product::Building(c) = self {
            let with = |name| match name {
                "ORCA" => td_data::AircraftType::from_name(name).map(|a| a.cost),
                _ => UnitType::from_name(name).map(|u| u.cost),
            };
            let extra = match c.name {
                "HPAD" => with("ORCA"),
                "PROC" => with("HARV"),
                _ => None,
            };
            cost -= i32::from(extra.unwrap_or(0));
        }
        cost
    }
}

/// One item being built, for one house.
///
/// port: FACTORY.H FactoryClass
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Factory {
    pub house: House,
    /// The item, made at once and kept in limbo until it is let out (C++
    /// `Object`).
    pub object: Option<ObjectRef>,
    /// The step reached, and the ticks per step (C++ StageClass).
    pub stage: Stage,
    /// What is still to be paid (C++ `Balance`).
    pub balance: i32,
    /// Not building: stopped, or finished (C++ `IsSuspended`).
    pub is_suspended: bool,
}

impl Factory {
    fn new(house: House) -> Self {
        Self {
            house,
            object: None,
            stage: Stage::default(),
            balance: 0,
            is_suspended: false,
        }
    }

    /// port: FACTORY.CPP FactoryClass::Has_Completed
    pub fn has_completed(&self) -> bool {
        self.object.is_some() && self.stage.stage == STEP_COUNT
    }

    /// port: FACTORY.H FactoryClass::Is_Building
    pub fn is_building(&self) -> bool {
        self.stage.rate() != 0
    }

    /// What the next step costs: an even share of what is still to pay.
    ///
    /// port: FACTORY.CPP FactoryClass::Cost_Per_Tick
    fn cost_per_tick(&self) -> i32 {
        if self.object.is_none() {
            return 0;
        }
        let steps = i32::from(STEP_COUNT) - i32::from(self.stage.stage);
        if steps != 0 {
            self.balance / steps
        } else {
            self.balance
        }
    }
}

impl World {
    /// Credits and stored Tiberium together.
    ///
    /// port: HOUSE.CPP HouseClass::Available_Money
    pub(crate) fn available_money(&self, house: House) -> i32 {
        self.credits[house as usize] + self.tiberium[house as usize]
    }

    /// Takes the stored Tiberium first, then credits.
    ///
    /// port: HOUSE.CPP HouseClass::Spend_Money
    pub(crate) fn spend_money(&mut self, house: House, money: i32) {
        let h = house as usize;
        if money > self.tiberium[h] {
            self.credits[h] -= money - self.tiberium[h];
            self.tiberium[h] = 0;
        } else {
            self.tiberium[h] -= money;
        }
    }

    /// port: HOUSE.CPP HouseClass::Refund_Money
    fn refund_money(&mut self, house: House, money: i32) {
        self.credits[house as usize] += money;
    }

    /// The house's unit count, as the original keeps it: each soldier,
    /// vehicle and aircraft adds one as it is made (FootClass), and each
    /// vehicle one more (`Tracking_Add`), until deleted. In limbo or not.
    ///
    /// port: HOUSE.H HouseClass::CurUnits
    fn cur_units(&self, house: House) -> usize {
        let infantry = self.infantry.values().filter(|i| i.house == house).count();
        let aircraft = self.aircraft.values().filter(|a| a.house == house).count();
        let units = self.units.values().filter(|u| u.house == house).count();
        infantry + aircraft + 2 * units
    }

    /// The house's building count, as the original keeps it: each building
    /// adds one as it is made (`Tracking_Add`), until deleted. In limbo or
    /// not.
    ///
    /// port: HOUSE.H HouseClass::CurBuildings
    fn cur_buildings(&self, house: House) -> usize {
        self.buildings.values().filter(|b| b.house == house).count()
    }

    /// How long the house takes to build something, in ticks: its cost
    /// (without what comes with it), more for the computer's buildings (on
    /// normal difficulty), a quarter less for Nod's vehicles, and longer
    /// short of power.
    ///
    /// port: TECHNO.CPP TechnoTypeClass::Time_To_Build
    fn time_to_build(&self, product: Product, house: House) -> i32 {
        let mut time = product.raw_cost();
        if matches!(product, Product::Building(_)) && house != self.scenario.player {
            time = (time + 2000) / 2;
        }
        if let Product::Unit(c) = product
            && c.ownable & (1 << House::Good as u16) == 0
        {
            time -= time / 4;
        }
        let power = self.power_fraction(house);
        let inv_scale = match power {
            0 => 64,
            p if p < 0x80 => 103,
            p if p < 0x100 => 171,
            _ => 256,
        };
        time * 256 / inv_scale
    }

    /// Whether the house may build the type. The computer may build anything
    /// buildable it may own.
    ///
    /// port: HOUSE.CPP HouseClass::Can_Build
    fn can_build(&self, product: Product, house: House) -> bool {
        debug_assert!(
            !self.is_human(house),
            "the player's production isn't ported"
        );
        let (buildable, ownable) = match product {
            Product::Infantry(c) => (true, c.ownable),
            Product::Unit(c) => (c.is_buildable, c.ownable),
            Product::Building(c) => (c.is_buildable, c.ownable),
        };
        buildable && ownable & (1 << house as u16) != 0
    }

    /// What the house should build next of a kind, if anything: what its
    /// teams want, or (for the computer with a refinery and no harvester) a
    /// harvester.
    ///
    /// port: HOUSE.CPP HouseClass::Suggest_New_Object
    pub(crate) fn suggest_new_object(&mut self, house: House, kind: BuildKind) -> Option<Product> {
        let h = house as usize;
        match kind {
            BuildKind::Unit => {
                if self.cur_units(house) >= self.houses[h].max_unit {
                    return None;
                }
                // (Not on easy difficulty, which the oracle doesn't play.)
                let refinery = 1 << td_data::BuildingType::from_name("PROC")?.id;
                let harv = UnitType::from_name("HARV").expect("the harvester exists");
                if !self.is_human(house)
                    && self.houses[h].active_bscan & refinery != 0
                    && self.houses[h].uscan & (1 << harv.id) == 0
                    && u32::from(harv.scenario) <= self.scenario.build_level
                {
                    return Some(Product::Unit(harv));
                }
                let mut counter = [0i32; td_data::UNITS.len()];
                for team in self.teams.values() {
                    let ttype = &self.team_types[team.class];
                    if !team.is_full_strength && ttype.house == Some(house) {
                        for &(member, _) in &ttype.members {
                            if let crate::team::MemberType::Unit(c) = member {
                                counter[c.id as usize] = 1;
                            }
                        }
                    }
                }
                let alerted = self.houses[h].is_alerted;
                for ttype in self.team_types.values() {
                    if ttype.house == Some(house)
                        && ttype.is_prebuilt
                        && (!ttype.is_autocreate || alerted)
                    {
                        for &(member, n) in &ttype.members {
                            if let crate::team::MemberType::Unit(c) = member {
                                let c = &mut counter[c.id as usize];
                                *c = (*c).max(i32::from(n));
                            }
                        }
                    }
                }
                for unit in self.units.values() {
                    if unit.foot.team.is_none()
                        && unit.house == house
                        && !busy(unit.missions.current)
                    {
                        counter[unit.utype as usize] -= 1;
                    }
                }
                let types = td_data::UNITS.iter().map(Product::Unit);
                self.pick(house, &counter, types)
            }
            BuildKind::Infantry => {
                if self.cur_units(house) >= self.houses[h].max_unit {
                    return None;
                }
                let mut counter = [0i32; td_data::INFANTRY.len()];
                for team in self.teams.values() {
                    let ttype = &self.team_types[team.class];
                    if (ttype.is_reinforcable || !team.is_full_strength)
                        && ttype.house == Some(house)
                    {
                        for &(member, n) in &ttype.members {
                            if let crate::team::MemberType::Infantry(c) = member {
                                counter[c.id as usize] += i32::from(n) + 1;
                            }
                        }
                    }
                }
                let alerted = self.houses[h].is_alerted;
                for ttype in self.team_types.values() {
                    if ttype.house == Some(house)
                        && ttype.is_prebuilt
                        && (!ttype.is_autocreate || alerted)
                    {
                        for &(member, n) in &ttype.members {
                            if let crate::team::MemberType::Infantry(c) = member {
                                let c = &mut counter[c.id as usize];
                                *c = (*c).max(i32::from(n)).min(5);
                            }
                        }
                    }
                }
                for soldier in self.infantry.values() {
                    if soldier.foot.team.is_none()
                        && soldier.house == house
                        && !busy(soldier.missions.current)
                    {
                        counter[soldier.itype as usize] -= 1;
                    }
                }
                let types = td_data::INFANTRY.iter().map(Product::Infantry);
                self.pick(house, &counter, types)
            }
            BuildKind::Building => {
                if self.cur_buildings(house) >= self.houses[h].max_building {
                    return None;
                }
                self.next_buildable(None)
                    .map(|node| Product::Building(node.class))
            }
            // Aircraft are never suggested.
            BuildKind::Aircraft => None,
        }
    }

    /// Of the types wanted most that the house can build and afford, one at
    /// random.
    fn pick(
        &mut self,
        house: House,
        counter: &[i32],
        types: impl Iterator<Item = Product>,
    ) -> Option<Product> {
        let money = self.available_money(house);
        let mut bestval = -1;
        let mut best = Vec::new();
        for (product, &count) in types.zip(counter) {
            if count > 0 && self.can_build(product, house) && product.cost() <= money {
                if bestval == -1 || bestval < count {
                    bestval = count;
                    best.clear();
                }
                best.push(product);
            }
        }
        if best.is_empty() {
            return None;
        }
        let at = self.rand.irandom(0, best.len() as i32 - 1);
        Some(best[at as usize])
    }

    /// Sets the factory to build the product: makes it at once, in limbo,
    /// with the whole cost still to pay. False if it couldn't be made.
    ///
    /// port: FACTORY.CPP FactoryClass::Set
    fn factory_set(&mut self, f: usize, product: Product, house: House) -> bool {
        self.factory_abandon(f);
        let fac = &mut self.factories[f];
        fac.is_suspended = true;
        fac.stage.set_rate(0);
        fac.stage.stage = 0;
        let object = match product {
            Product::Infantry(c) => self.create_infantry(c, house).map(ObjectRef::Infantry),
            Product::Unit(c) => self.create_unit(c, house).map(ObjectRef::Unit),
            Product::Building(c) => self.create_building(c, house).map(ObjectRef::Building),
        };
        let fac = &mut self.factories[f];
        fac.object = object;
        if object.is_some() {
            fac.house = house;
            fac.balance = product.cost();
        }
        object.is_some()
    }

    /// Starts building, at the rate the item's build time allows, if there
    /// is money for the first step.
    ///
    /// port: FACTORY.CPP FactoryClass::Start
    fn factory_start(&mut self, f: usize) -> bool {
        let fac = &self.factories[f];
        let Some(object) = fac.object else {
            return false;
        };
        if !fac.is_suspended || fac.has_completed() {
            return false;
        }
        let house = fac.house;
        if !self.is_human(house) && self.available_money(house) < fac.cost_per_tick() {
            return false;
        }
        let product = self.product_of(object);
        let time = (self.time_to_build(product, house) / i32::from(STEP_COUNT)).clamp(1, 255);
        let fac = &mut self.factories[f];
        fac.stage.set_rate(time as u8);
        fac.is_suspended = false;
        true
    }

    /// What a factory's item is.
    fn product_of(&self, object: ObjectRef) -> Product {
        match object {
            ObjectRef::Infantry(i) => Product::Infantry(self.infantry[i].class()),
            ObjectRef::Unit(u) => Product::Unit(self.units[u].class()),
            ObjectRef::Building(b) => Product::Building(self.buildings[b].class()),
            _ => unreachable!("factories make soldiers, vehicles and buildings"),
        }
    }

    /// Gives up the item: refunds what was paid, and deletes it.
    ///
    /// port: FACTORY.CPP FactoryClass::Abandon
    fn factory_abandon(&mut self, f: usize) -> bool {
        let Some(object) = self.factories[f].object else {
            return false;
        };
        let fac = &self.factories[f];
        let (house, balance) = (fac.house, fac.balance);
        let money = self.product_of(object).cost();
        self.refund_money(house, money - balance);
        self.factories[f].balance = 0;
        self.scenario_init += 1;
        self.delete_limbo_object(object);
        self.scenario_init -= 1;
        let fac = &mut self.factories[f];
        fac.object = None;
        fac.stage.set_rate(0);
        fac.stage.stage = 0;
        fac.is_suspended = true;
        true
    }

    /// The item has gone out into the world: the factory lets go of it.
    ///
    /// port: FACTORY.CPP FactoryClass::Completed
    fn factory_completed(&mut self, f: usize) -> bool {
        let fac = &mut self.factories[f];
        if !fac.has_completed() {
            return false;
        }
        fac.object = None;
        fac.is_suspended = true;
        fac.stage.stage = 0;
        fac.stage.set_rate(0);
        true
    }

    /// Every factory's turn, in the order they were made: one more step
    /// built and paid for when its time comes (held back if the money
    /// isn't there), and the rest of the balance paid on the last.
    ///
    /// port: LOGIC.CPP LogicClass::AI (factories), FACTORY.CPP FactoryClass::AI
    pub(crate) fn factories_ai(&mut self) {
        for at in 0..self.factories.len() {
            let f = self.factories.ids()[at];
            let fac = &self.factories[f];
            if fac.is_suspended || fac.object.is_none() {
                continue;
            }
            debug_assert!(
                !self.is_human(fac.house),
                "the player's production isn't ported"
            );
            let house = fac.house;
            if fac.has_completed() || !self.factories[f].stage.graphic_logic() {
                continue;
            }
            let fac = &self.factories[f];
            let cost = fac.cost_per_tick().min(fac.balance);
            if cost > self.available_money(house) {
                self.factories[f].stage.stage -= 1;
            } else {
                self.spend_money(house, cost);
                self.factories[f].balance -= cost;
            }
            if self.factories[f].stage.stage == STEP_COUNT {
                let fac = &mut self.factories[f];
                fac.is_suspended = true;
                fac.stage.set_rate(0);
                let balance = std::mem::take(&mut fac.balance);
                self.spend_money(house, balance);
            }
        }
    }

    /// A factory building's finished item is let out (or, with nowhere to
    /// go, given up; or, blocked, tried again in three seconds).
    ///
    /// port: BUILDING.CPP BuildingClass::AI (the finished factory)
    pub(crate) fn building_factory_exit(&mut self, id: usize) {
        let frame = self.frame;
        let b = &self.buildings[id];
        if let Some(f) = b.factory
            && self.factories[f].has_completed()
            && b.placement_delay.expired(frame)
        {
            let object = self.factories[f]
                .object
                .expect("a finished factory has its item");
            match self.factory_exit_object(id, object) {
                0 => {
                    self.factory_abandon(f);
                    self.factories.free(f);
                    self.buildings[id].factory = None;
                }
                1 => {
                    self.buildings[id].placement_delay =
                        Countdown::new(frame, TICKS_PER_SECOND * 3);
                }
                _ => {
                    self.factory_completed(f);
                    self.factories.free(f);
                    self.buildings[id].factory = None;
                }
            }
        }
    }

    /// The computer's factory building, idle, starts on whatever its house
    /// suggests once the house is started and has money; one that couldn't
    /// start is given up.
    ///
    /// port: BUILDING.CPP BuildingClass::AI (the computer's production)
    pub(crate) fn building_factory_start(&mut self, id: usize) {
        let frame = self.frame;
        let b = &self.buildings[id];
        let Some(kind) = b.class().to_build else {
            return;
        };
        let house = b.house;
        if let Some(f) = b.factory {
            if b.placement_delay.expired(frame) && !self.factories[f].is_building() {
                self.factory_abandon(f);
                self.factories.free(f);
                self.buildings[id].factory = None;
            }
        } else if self.houses[house as usize].is_started
            && self.available_money(house) > 10
            && let Some(product) = self.suggest_new_object(house, kind)
            && let Ok(f) = self.factories.alloc(Factory::new(house))
        {
            self.buildings[id].factory = Some(f);
            if !self.factory_set(f, product, house) {
                self.factories.free(f);
                self.buildings[id].factory = None;
            } else {
                self.factory_start(f);
            }
        }
    }

    /// Lets a finished item out of the building. 2 if it went, 1 to try
    /// again later, 0 if it can't (and should be given up).
    ///
    /// Soldiers walk out of the barracks (or hand of Nod) to the first free
    /// cell of its exit list, held by radio until clear of it.
    ///
    /// port: BUILDING.CPP BuildingClass::Exit_Object
    fn factory_exit_object(&mut self, id: usize, object: ObjectRef) -> i32 {
        let class = self.buildings[id].class();
        match object {
            ObjectRef::Infantry(i) => {
                self.infantry[i].foot.is_locked = true;
                debug_assert!(
                    matches!(class.name, "PYLE" | "HAND"),
                    "soldiers from a {} aren't ported",
                    class.name
                );
                let Some(cell) = self.find_exit_cell(id, object) else {
                    return 0;
                };
                let b = &self.buildings[id];
                let center = i32::from(coord_cell(b.center_coord()));
                let dir = desired_facing8(center & 63, center >> 6, cell & 63, cell >> 6);
                let start: Coordinate = coord_add(b.coord, class.exit_point);
                self.scenario_init += 1;
                let placed = self.infantry_unlimbo(i, start, dir, true);
                if placed {
                    self.assign_mission(object, Mission::Move);
                    let cell = cell as CellNumber;
                    self.assign_destination(object, Some(Target::Cell(cell)));
                    let building = ObjectRef::Building(id);
                    if self.transmit(building, Radio::Hello, Some(object)) == Radio::Roger {
                        self.transmit(building, Radio::Unload, None);
                    }
                }
                self.scenario_init -= 1;
                if placed { 2 } else { 0 }
            }
            // A vehicle starts inside the weapons factory, facing south-west,
            // held by radio until the factory has let it out.
            // The airstrip's vehicle is flown in instead: the cargo plane
            // brings a new one, and this one is deleted.
            ObjectRef::Unit(u) if class.name == "AFLD" => {
                self.units[u].foot.is_locked = true;
                let plane =
                    td_data::AircraftType::from_name("C17").expect("the cargo plane exists");
                let target = Some(Target::Object(ObjectRef::Building(id)));
                let house = self.buildings[id].house;
                if self.create_special_reinforcement(
                    house,
                    crate::team::MemberType::Aircraft(plane),
                    crate::team::MemberType::Unit(self.units[u].class()),
                    crate::team::TeamMission::Unload,
                    crate::team::target_value(target),
                ) {
                    self.delete_unit(u);
                    2
                } else {
                    0
                }
            }
            ObjectRef::Unit(u) => {
                self.units[u].foot.is_locked = true;
                debug_assert!(
                    class.name == "WEAP",
                    "vehicles from a {} aren't ported",
                    class.name
                );
                let at = coord_add(self.buildings[id].coord, class.exit_point);
                self.scenario_init += 1;
                let placed = self.unit_unlimbo(u, at, DIR_SW, true);
                if placed {
                    self.foot_mark(object, false);
                    self.units[u].coord = at;
                    self.foot_mark(object, true);
                    let building = ObjectRef::Building(id);
                    self.transmit(building, Radio::Hello, Some(object));
                    self.transmit(building, Radio::Tether, None);
                    self.assign_mission(building, Mission::Unload);
                }
                self.scenario_init -= 1;
                if placed { 2 } else { 0 }
            }
            // The computer's construction yard sets a building down where
            // the plan has it, once nothing is in the way.
            ObjectRef::Building(b) => {
                debug_assert!(
                    !self.is_human(self.buildings[id].house),
                    "the player's building isn't ported"
                );
                let Some(node) = self.next_buildable(Some(self.buildings[b].class())) else {
                    return 0;
                };
                if self.flush_for_placement(id, b, coord_cell(node.coord)) {
                    return 1;
                }
                if self.building_unlimbo(b, node.coord, 0) {
                    2
                } else {
                    0
                }
            }
            _ => unreachable!("factories make soldiers, vehicles and buildings"),
        }
    }

    /// Asks whatever friendly stands where the building is to go to move
    /// off, and calls defenders against an enemy there. True if anything
    /// was in the way.
    ///
    /// port: BUILDING.CPP BuildingClass::Flush_For_Placement
    fn flush_for_placement(&mut self, id: usize, building: usize, cell: CellNumber) -> bool {
        let mut again = false;
        if cell == 0 {
            return again;
        }
        let house = self.buildings[id].house;
        let class = self.buildings[building].class();
        for c in crate::building::placement_cells(class, i32::from(cell)) {
            if !self.bounds.contains(c) {
                continue;
            }
            let c = c as CellNumber;
            if let Some(occupier) = self.cell_techno(c) {
                again = true;
                let owner = self.owner_of(occupier).expect("technos have owners");
                if self.is_ally(owner, Some(house)) {
                    self.incoming(c, 0, true, false);
                } else {
                    self.base_is_attacked(ObjectRef::Building(id), occupier);
                }
            }
        }
        again
    }

    /// A building going up: it plays its going-up animation, and once that
    /// is done settles into idling and guarding, open for business (the
    /// construction yard opened long ago), facing the way its last frame
    /// shows.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Construction
    pub(crate) fn building_mission_construction(&mut self, id: usize) -> i32 {
        const INITIAL: i32 = 0;
        const DURING: i32 = 1;
        let object = ObjectRef::Building(id);
        // (It would tell whoever it is in radio contact with that it is
        // going up, and then done; nothing is, for the computer's buildings.)
        debug_assert!(
            self.buildings[id].radio.is_none(),
            "a building going up in radio contact isn't ported"
        );
        match self.buildings[id].missions.status {
            INITIAL => {
                self.begin_mode(id, td_data::BSTATE_CONSTRUCTION, self.scenario_init > 0);
                // The player's buildings are heard going up.
                if self.buildings[id].house == self.scenario.player {
                    let coord = self.buildings[id].coord;
                    self.sound_effect("CONSTRUCTION", coord);
                }
                self.buildings[id].missions.status = DURING;
            }
            DURING if self.buildings[id].ready_to_commence => {
                self.begin_mode(id, td_data::BSTATE_IDLE, self.scenario_init > 0);
                if self.buildings[id].class().name != "FACT" {
                    self.grand_opening(id);
                }
                self.assign_mission(object, Mission::Guard);
                let face = self.buildings[id].class().start_face;
                self.buildings[id].facing = crate::dir::Facing::new(face);
            }
            _ => {}
        }
        1
    }

    /// The weapons factory lets a new vehicle out: it opens its door, has
    /// anything in front of the door move off, drives the vehicle out on
    /// its track, and closes the door once it is clear. Other buildings
    /// just go back to guarding.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Unload
    pub(crate) fn building_mission_unload(&mut self, id: usize) -> i32 {
        const INITIAL: i32 = 0;
        const CLEAR_BIB: i32 = 1;
        const OPEN: i32 = 2;
        const LEAVE: i32 = 3;
        const CLOSE: i32 = 4;
        let object = ObjectRef::Building(id);
        let b = &self.buildings[id];
        if b.class().name != "WEAP" {
            self.assign_mission(object, Mission::Guard);
            return TICKS_PER_SECOND;
        }
        let center = coord_cell(b.center_coord());
        let cell = adjacent_cell(center, Facing::SW).expect("buildings are on the map");
        let coord = cell_coord(cell);
        let contact = b.radio;
        match b.missions.status {
            INITIAL => {
                if let Some(unit) = contact {
                    self.assign_mission(unit, Mission::Guard);
                    self.commence(unit);
                }
                self.buildings[id].door.open(2, 11);
                self.buildings[id].missions.status = CLEAR_BIB;
            }
            CLEAR_BIB => {
                let occupied = |w: &World, c: CellNumber, other_than: Option<ObjectRef>| {
                    w.occupiers(c).any(|o| match o {
                        ObjectRef::Infantry(_) => true,
                        ObjectRef::Unit(_) => Some(o) != other_than,
                        _ => false,
                    })
                };
                if occupied(self, cell, None) {
                    self.incoming(cell, 0, true, true);
                    for f in 0..8 {
                        let Some(c) = adjacent_cell(cell, Facing::ALL[f]) else {
                            continue;
                        };
                        if occupied(self, c, contact) {
                            self.incoming(c, coord, true, true);
                        }
                    }
                } else {
                    self.buildings[id].missions.status = OPEN;
                }
            }
            OPEN => {
                if self.buildings[id].door.is_open() {
                    if let Some(unit) = contact {
                        let ObjectRef::Unit(u) = unit else {
                            unreachable!("the weapons factory lets out vehicles")
                        };
                        self.assign_mission(unit, Mission::Move);
                        self.force_track(u, OUT_OF_WEAPON_FACTORY, coord);
                        self.units[u].foot.speed = 128;
                        self.buildings[id].missions.status = LEAVE;
                    } else {
                        self.buildings[id].door.close(2, 11);
                        self.buildings[id].missions.status = CLOSE;
                    }
                }
            }
            LEAVE => {
                if !self.buildings[id].is_tethered {
                    self.buildings[id].door.close(2, 11);
                    self.buildings[id].missions.status = CLOSE;
                }
            }
            CLOSE if self.buildings[id].door.is_closed() => {
                self.enter_idle_mode(object);
            }
            _ => {}
        }
        TICKS_PER_SECOND / 2
    }

    /// The first cell of the building's exit list, on the map, that the
    /// object may enter.
    ///
    /// port: BUILDING.CPP BuildingClass::Find_Exit_Cell
    pub(crate) fn find_exit_cell(&self, id: usize, object: ObjectRef) -> Option<i32> {
        let b: &Building = &self.buildings[id];
        let origin = i32::from(coord_cell(b.coord));
        b.class()
            .exit_list
            .iter()
            .map(|&offset| origin + i32::from(offset))
            .find(|&cell| {
                self.bounds.contains(cell) && self.can_enter_cell(object, cell) == MoveType::Ok
            })
    }
}

/// Missions that keep a teamless object from counting against what its
/// house wants built.
fn busy(mission: Option<Mission>) -> bool {
    matches!(
        mission,
        Some(Mission::GuardArea | Mission::Hunt | Mission::Sticky | Mission::Sleep)
    )
}
