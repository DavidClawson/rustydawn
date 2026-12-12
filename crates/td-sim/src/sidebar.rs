//! The player's production: what the sidebar offers, and building from it.
//!
//! The sidebar has two strips: buildings on the left, everything else on the
//! right. Each building that makes things adds to them whatever the player
//! can build there (`Update_Buildables`); when one goes, whatever nothing
//! can build any more is taken off (`Recalc`). New options are announced.
//!
//! The player builds one thing of each kind at a time, in a factory of the
//! house's own (not the building's, as the computer does): started, held
//! and given up from the sidebar. A finished soldier or vehicle drives out
//! by itself, tried again while it can't; a finished building waits to be
//! placed, next to one of the player's own.
//!
//! The orders come as the Remastered DLL's sidebar requests do, and are
//! carried out at the same moments, so the oracle can check them: starting
//! happens at once, holding and giving up a tick later, placing at once.
//!
//! What the sidebar looks like, and scrolling it, is the interface's
//! business (`td-game`).
//!
//! Not ported yet: the special weapons' entries, the primary factory, and capturing.
//!
//! port: SIDEBAR.CPP SidebarClass, StripClass (the lists, `AI`'s production
//! part), HOUSE.CPP HouseClass::Begin_Production, Suspend_Production,
//! Abandon_Production, Place_Object, Manual_Place, DLLInterface.cpp
//! DLLExportClass::Construction_Action, Start_Placement, Place

use td_data::BuildKind;

use crate::factory::{Factory, Product};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, Facing, adjacent_cell};
use crate::mission::Mission;
use crate::world::World;

/// The most entries a strip holds.
///
/// port: SIDEBAR.H StripClass::MAX_BUILDABLES
pub const MAX_BUILDABLES: usize = 30;

/// One entry on a strip: something the player can build, and the factory
/// building it, if any.
///
/// port: SIDEBAR.H StripClass::BuildType
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Buildable {
    pub kind: BuildKind,
    pub id: i8,
    pub factory: Option<usize>,
}

impl Buildable {
    /// The type, if it's one the port can build.
    pub fn product(&self) -> Option<Product> {
        Product::of(self.kind, self.id)
    }
}

/// One of the sidebar's two strips.
///
/// port: SIDEBAR.H StripClass
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Strip {
    pub buildables: Vec<Buildable>,
    /// Something on the strip is being built (C++ `IsBuilding`).
    pub is_building: bool,
}

/// The player's sidebar: buildings, then soldiers and vehicles.
///
/// port: SIDEBAR.H SidebarClass::Column
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sidebar {
    pub columns: [Strip; 2],
}

/// Which strip a kind goes on.
///
/// port: SIDEBAR.CPP SidebarClass::Which_Column
pub fn which_column(kind: BuildKind) -> usize {
    match kind {
        BuildKind::Building => 0,
        _ => 1,
    }
}

/// What the player asks of a sidebar entry (the DLL's requests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Construction {
    /// Start building it, or go on after a hold
    /// (`SIDEBAR_REQUEST_START_CONSTRUCTION`).
    Start,
    /// Hold it (`SIDEBAR_REQUEST_HOLD_CONSTRUCTION`).
    Hold,
    /// Give it up, and get the money back
    /// (`SIDEBAR_REQUEST_CANCEL_CONSTRUCTION`).
    Cancel,
    /// Pick the finished building up to place it
    /// (`SIDEBAR_REQUEST_START_PLACEMENT`).
    StartPlacement,
}

impl World {
    /// Before a scenario starts: each building offers what it can make,
    /// quietly.
    ///
    /// port: SCENARIO.CPP Fill_In_Data
    pub(crate) fn fill_in_data(&mut self) {
        self.scenario_init += 1;
        for at in 0..self.buildings.len() {
            let id = self.buildings.ids()[at];
            self.update_buildables(id);
        }
        self.scenario_init -= 1;
    }

    /// The option for new units has changed: what the player can build has
    /// them now, or not.
    pub(crate) fn offer_new_units(&mut self) {
        if self.rules.new_units {
            self.fill_in_data();
            return;
        }
        let is_new = |b: &Buildable| b.product().is_some_and(Product::is_new);
        for strip in &mut self.sidebar.columns {
            strip
                .buildables
                .retain(|b| b.factory.is_some() || !is_new(b));
        }
    }

    /// One of the player's buildings, on the map and found, adds to the
    /// sidebar everything it can make that the player can build.
    ///
    ///
    /// port: BUILDING.CPP BuildingClass::Update_Buildables
    pub(crate) fn update_buildables(&mut self, id: usize) {
        let b = &self.buildings[id];
        let player = self.scenario.player;
        let object = ObjectRef::Building(id);
        if b.house != player || b.is_in_limbo || self.discovered_by(object) & player.bit() == 0 {
            return;
        }
        let act_like = b.act_like;
        let Some(kind) = b.class().to_build else {
            return;
        };
        let products: Vec<Product> = match kind {
            BuildKind::Building => td_data::BUILDINGS.iter().map(Product::Building).collect(),
            BuildKind::Unit => td_data::UNITS.iter().map(Product::Unit).collect(),
            BuildKind::Infantry => td_data::INFANTRY.iter().map(Product::Infantry).collect(),
            BuildKind::Aircraft => td_data::AIRCRAFT.iter().map(Product::Aircraft).collect(),
        };
        for product in products {
            if self.can_build(product, player, act_like) {
                self.sidebar_add(kind, product.id());
            }
        }
    }

    /// Adds an entry to its strip, unless it's there already, announcing it
    /// outside a scenario's loading.
    ///
    /// port: SIDEBAR.CPP SidebarClass::Add, StripClass::Add
    fn sidebar_add(&mut self, kind: BuildKind, id: i8) -> bool {
        let strip = &mut self.sidebar.columns[which_column(kind)];
        // (The original lets the count reach one over its array.)
        if strip.buildables.len() > MAX_BUILDABLES
            || strip
                .buildables
                .iter()
                .any(|b| b.kind == kind && b.id == id)
        {
            return false;
        }
        let entry = Buildable {
            kind,
            id,
            factory: None,
        };
        // Not in the original: new units go to the top, where they're seen
        // without scrolling.
        let is_new = |b: &Buildable| b.product().is_some_and(Product::is_new);
        let at = if is_new(&entry) {
            strip.buildables.iter().take_while(|b| is_new(b)).count()
        } else {
            strip.buildables.len()
        };
        strip.buildables.insert(at, entry);
        if self.scenario_init == 0 {
            self.speak("NEW_CONSTRUCT");
        }
        true
    }

    /// Takes off each strip whatever nothing of the player's could build
    /// any more, even in theory. What was being built is left to its
    /// factory.
    ///
    /// port: SIDEBAR.CPP SidebarClass::Recalc, StripClass::Recalc
    pub(crate) fn sidebar_recalc(&mut self) {
        let player = self.scenario.player;
        for column in 0..2 {
            let mut index = 0;
            while index < self.sidebar.columns[column].buildables.len() {
                let entry = self.sidebar.columns[column].buildables[index];
                let ok = entry
                    .product()
                    .is_some_and(|p| self.who_can_build_me(p, true, false, player).is_some());
                if ok {
                    index += 1;
                } else {
                    self.sidebar.columns[column].buildables.remove(index);
                }
            }
        }
    }

    /// The building that would make `product` for `house`: its primary
    /// factory of the kind, or else the last found (for buildings, the last
    /// made). In theory, one busy talking to something counts; `legal`, it
    /// must also be allowed to build it.
    ///
    /// Not ported yet: the primary factory (each is the last found).
    ///
    /// port: BDATA.CPP BuildingTypeClass::Who_Can_Build_Me, UDATA.CPP,
    /// IDATA.CPP (the same)
    pub(crate) fn who_can_build_me(
        &self,
        product: Product,
        intheory: bool,
        legal: bool,
        house: House,
    ) -> Option<usize> {
        let ownable = match product {
            Product::Infantry(c) => c.ownable,
            Product::Unit(c) => c.ownable,
            Product::Building(c) => c.ownable,
            Product::Aircraft(c) => c.ownable,
        };
        let kind = product.kind();
        let suits = |id: usize| {
            let b = &self.buildings[id];
            let act_like = b.act_like;
            !b.is_in_limbo
                && b.house == house
                && b.class().to_build == Some(kind)
                && b.missions.current != Some(Mission::Deconstruction)
                && ownable & (1 << act_like as u16) != 0
                && (!legal || self.can_build(product, b.house, act_like))
                // (An aircraft's helipad may be busy: a second one flies
                // in.)
                && (intheory || b.radio.is_none() || kind == BuildKind::Aircraft)
        };
        // A construction yard is sought from the end of the list; other
        // factories from the start, taking the primary one or else the last
        // found. With no primary factory yet, both come to the last.
        self.buildings
            .ids()
            .iter()
            .rev()
            .copied()
            .find(|&id| suits(id))
    }

    /// Ties a factory to its sidebar entry.
    ///
    /// port: SIDEBAR.CPP SidebarClass::Factory_Link, StripClass::Factory_Link
    fn factory_link(&mut self, f: usize, kind: BuildKind, id: i8) -> bool {
        let strip = &mut self.sidebar.columns[which_column(kind)];
        match strip
            .buildables
            .iter_mut()
            .find(|b| b.kind == kind && b.id == id)
        {
            Some(entry) => {
                entry.factory = Some(f);
                strip.is_building = true;
                true
            }
            None => false,
        }
    }

    /// Unties a factory from its sidebar entry, giving up what it made.
    ///
    /// port: SIDEBAR.CPP SidebarClass::Abandon_Production,
    /// StripClass::Abandon_Production
    fn sidebar_abandon_production(&mut self, kind: BuildKind, f: usize) -> bool {
        let column = which_column(kind);
        let mut noprod = true;
        let mut abandon = false;
        for index in 0..self.sidebar.columns[column].buildables.len() {
            let entry = self.sidebar.columns[column].buildables[index];
            if entry.factory == Some(f) {
                self.factory_abandon(f);
                self.sidebar.columns[column].buildables[index].factory = None;
                abandon = true;
            } else if entry.factory.is_some() {
                noprod = false;
            }
        }
        if noprod {
            self.sidebar.columns[column].is_building = false;
        }
        abandon
    }

    /// The sidebar's turn, before the logic's: a soldier or vehicle just
    /// finished (or still stuck in its factory) is sent out, and the player
    /// told it's ready, or that construction is complete. (In the original
    /// a vehicle falls through to "construction complete".)
    ///
    /// port: SIDEBAR.CPP StripClass::AI (production)
    pub(crate) fn sidebar_ai(&mut self) {
        for column in 0..2 {
            if !self.sidebar.columns[column].is_building {
                continue;
            }
            for index in 0..self.sidebar.columns[column].buildables.len() {
                let Some(f) = self.sidebar.columns[column].buildables[index].factory else {
                    continue;
                };
                let Some(fac) = self.factories.get_mut(f) else {
                    continue;
                };
                if !(fac.has_changed() || fac.is_blocked) || !fac.has_completed() {
                    continue;
                }
                let blocked = fac.is_blocked;
                let Some(pending) = fac.object else {
                    continue;
                };
                let kind = self.product_of(pending).kind();
                match kind {
                    BuildKind::Unit | BuildKind::Aircraft => {
                        self.queue_event(crate::command::Event::Place { kind, cell: None });
                        if !blocked {
                            self.speak("CONSTRUCTION");
                        }
                    }
                    BuildKind::Building => {
                        if !blocked {
                            self.speak("CONSTRUCTION");
                        }
                    }
                    BuildKind::Infantry => {
                        self.queue_event(crate::command::Event::Place { kind, cell: None });
                        if !blocked {
                            self.speak("UNIT_READY");
                        }
                    }
                }
            }
        }
    }

    /// A sidebar request from the player, checked as the original's button
    /// checks a click: only on an entry the sidebar has, and only one thing
    /// of a kind at a time.
    ///
    /// Not ported yet: the special weapons.
    ///
    /// port: DLLInterface.cpp DLLExportClass::Construction_Action,
    /// Cancel_Construction, Start_Placement; SIDEBAR.CPP
    /// StripClass::SelectClass::Action
    pub(crate) fn construction(&mut self, action: Construction, kind: BuildKind, id: i8) {
        let Some(entry) = self.sidebar.columns[which_column(kind)]
            .buildables
            .iter()
            .find(|b| b.kind == kind && b.id == id)
            .copied()
        else {
            return;
        };
        if entry.product().is_none() {
            return;
        }
        let player = self.scenario.player;
        let genfactory = self.houses[player as usize].production[kind as usize];
        if entry.factory.is_none() && genfactory.is_some() {
            if action == Construction::Start {
                // The DLL says nothing here; the classic button scolds.
            }
            return;
        }
        let Some(f) = entry.factory else {
            if action == Construction::Start {
                self.speak("BUILDING");
                self.queue_event(crate::command::Event::Produce { kind, id });
                // Carried out at once, so the sidebar shows it.
                self.queue_ai();
            }
            return;
        };
        let Some(fac) = self.factories.get(f) else {
            return;
        };
        match action {
            Construction::Cancel => {
                self.speak("CANCELED");
                self.queue_event(crate::command::Event::Abandon(kind));
            }
            Construction::Hold => {
                if fac.is_building() {
                    self.speak("SUSPENDED");
                    self.queue_event(crate::command::Event::Suspend(kind));
                }
            }
            Construction::Start | Construction::StartPlacement => {
                if fac.is_building() {
                    self.speak("NO_FACTORY");
                } else if fac.has_completed() {
                    let pending = fac.object.expect("a finished factory has its item");
                    let product = self.product_of(pending);
                    if self
                        .who_can_build_me(product, false, false, player)
                        .is_none()
                    {
                        self.queue_event(crate::command::Event::Abandon(kind));
                        self.speak("NO_FACTORY");
                    } else if kind == BuildKind::Building && action == Construction::StartPlacement
                    {
                        self.manual_place();
                    }
                } else if action == Construction::Start {
                    self.speak("BUILDING");
                    self.queue_event(crate::command::Event::Produce { kind, id });
                }
            }
        }
    }

    /// Picking up a finished building to place it: the selection goes.
    /// (Where it is to go is the interface's until it is put down.)
    ///
    /// port: HOUSE.CPP HouseClass::Manual_Place
    fn manual_place(&mut self) {
        for object in std::mem::take(&mut self.selection) {
            self.mark_overlap_down(object);
        }
    }

    /// Puts the player's finished building down with its corner at `cell`,
    /// if the sidebar has it and the place is good: carried out at once.
    ///
    /// port: DLLInterface.cpp DLLExportClass::Place
    pub(crate) fn place(&mut self, id: i8, cell: CellNumber) {
        let listed = self.sidebar.columns[0]
            .buildables
            .iter()
            .any(|b| b.kind == BuildKind::Building && b.id == id);
        let player = self.scenario.player;
        let pending = self.houses[player as usize].production[BuildKind::Building as usize]
            .and_then(|f| self.factories.get(f))
            .filter(|f| f.has_completed())
            .and_then(|f| f.object);
        if listed && pending.is_some() {
            self.place_object(player, BuildKind::Building, Some(cell));
        }
    }

    /// Starts the house building something: a new factory for its kind, or
    /// the one it has, if that one isn't already at work.
    ///
    /// port: HOUSE.CPP HouseClass::Begin_Production
    pub(crate) fn begin_production(&mut self, house: House, kind: BuildKind, id: i8) -> bool {
        let Some(product) = Product::of(kind, id) else {
            return false;
        };
        let slot = kind as usize;
        let f = match self.houses[house as usize].production[slot] {
            Some(f) => {
                if self.factories[f].is_building() {
                    return false;
                }
                f
            }
            None => {
                let Ok(f) = self.factories.alloc(Factory::new(house)) else {
                    return false;
                };
                self.houses[house as usize].production[slot] = Some(f);
                if !self.factory_set(f, product, house) {
                    self.factories.free(f);
                    self.houses[house as usize].production[slot] = None;
                    return false;
                }
                f
            }
        };
        self.factory_start(f);
        if house == self.scenario.player {
            self.factory_link(f, kind, id);
        }
        true
    }

    /// Holds the house's production of a kind.
    ///
    /// port: HOUSE.CPP HouseClass::Suspend_Production
    pub(crate) fn suspend_production(&mut self, house: House, kind: BuildKind) -> bool {
        match self.houses[house as usize].production[kind as usize] {
            Some(f) => {
                self.factory_suspend(f);
                true
            }
            None => false,
        }
    }

    /// Gives up the house's production of a kind: the money comes back and
    /// the factory goes.
    ///
    /// port: HOUSE.CPP HouseClass::Abandon_Production
    pub(crate) fn abandon_production(&mut self, house: House, kind: BuildKind) -> bool {
        let slot = kind as usize;
        let Some(f) = self.houses[house as usize].production[slot] else {
            return false;
        };
        if house == self.scenario.player {
            self.sidebar_abandon_production(kind, f);
        }
        self.factory_abandon(f);
        self.factories.free(f);
        self.houses[house as usize].production[slot] = None;
        true
    }

    /// Lets the house's finished item of a kind out: a soldier or vehicle
    /// out of its factory under its own power (`cell` none), a building
    /// onto `cell`, which must be next to one of the house's. False if it
    /// couldn't go.
    ///
    /// port: HOUSE.CPP HouseClass::Place_Object
    pub(crate) fn place_object(
        &mut self,
        house: House,
        kind: BuildKind,
        cell: Option<CellNumber>,
    ) -> bool {
        let Some(f) = self.houses[house as usize].production[kind as usize] else {
            return true;
        };
        if !self.factories[f].has_completed() {
            return true;
        }
        let pending = self.factories[f]
            .object
            .expect("a finished factory has its item");
        let product = self.product_of(pending);
        let Some(builder) = self.who_can_build_me(product, false, false, house) else {
            return cell.is_none();
        };
        let player = self.scenario.player;
        match cell {
            None => {
                if self.factory_exit_object(builder, pending) != 0 {
                    self.factories[f].is_blocked = false;
                    self.factory_completed(f);
                    self.abandon_production(house, kind);
                    true
                } else {
                    // Tried again next tick.
                    self.factories[f].is_blocked = true;
                    false
                }
            }
            Some(cell) => {
                let ObjectRef::Building(id) = pending else {
                    return false;
                };
                if !self.passes_proximity_check(id, cell) {
                    return false;
                }
                let builder = ObjectRef::Building(builder);
                self.transmit(builder, crate::harvest::Radio::Hello, Some(pending));
                let coord = crate::coord::cell_coord(cell);
                if self.building_unlimbo(id, coord, crate::dir::DIR_N) {
                    self.factory_completed(f);
                    self.abandon_production(house, kind);
                    if house == player {
                        self.sound_effect_unplaced("SLAM");
                    }
                    return true;
                }
                if house == player {
                    self.speak("DEPLOY");
                }
                self.transmit(builder, crate::harvest::Radio::OverOut, None);
                false
            }
        }
    }

    /// The player's finished building waiting to be put down: its type and
    /// the building itself.
    pub fn pending_building(&self) -> Option<(i8, usize)> {
        let player = self.scenario.player;
        let f = self.houses[player as usize].production[BuildKind::Building as usize]?;
        let fac = self.factories.get(f)?;
        match fac.object {
            Some(ObjectRef::Building(id)) if fac.has_completed() => {
                Some((self.buildings[id].btype, id))
            }
            _ => None,
        }
    }

    /// The placement cursor for building `id` with its corner at `corner`:
    /// each cell it needs on the map (its bib's, then its own), and whether
    /// it shows as a good spot (white) rather than a bad one (red). Every
    /// cell is bad if the building wouldn't touch the base.
    ///
    /// port: DISPLAY.CPP DisplayClass::Set_Cursor_Pos (`ProximityCheck`),
    /// Cursor_Mark; BDATA.CPP BuildingTypeClass::Occupy_List (placement);
    /// CELL.CPP CellClass::Draw_It (the hash-mark cursor)
    pub fn placement_marks(&self, id: usize, corner: CellNumber) -> Vec<(CellNumber, bool)> {
        let near = self.passes_proximity_check(id, corner);
        let init = self.scenario_init > 0;
        let mut cells = crate::building::placement_cells(self.buildings[id].class(), corner.into());
        // The bib overlaps the building's bottom row.
        let mut seen = Vec::new();
        cells.retain(|&c| {
            let new = !seen.contains(&c);
            seen.push(c);
            new
        });
        cells
            .into_iter()
            .filter(|&cell| self.bounds.contains(cell))
            .map(|cell| {
                let clear = self.cells[cell as usize].is_generally_clear(init);
                (cell as CellNumber, near && clear)
            })
            .collect()
    }

    /// Whether a building put down with its corner at `cell` would touch
    /// the house's own ground: one of its buildings, or a cell it owns (its
    /// concrete, walls and bibs). Its bib counts as part of it. The computer
    /// may build anywhere.
    ///
    /// port: BUILDING.CPP BuildingClass::Passes_Proximity_Check
    pub fn passes_proximity_check(&self, id: usize, cell: CellNumber) -> bool {
        let b = &self.buildings[id];
        let house = b.house;
        if !self.is_human(house) {
            return true;
        }
        for cell in crate::building::placement_cells(b.class(), cell.into()) {
            if !self.bounds.contains(cell) {
                return false;
            }
            for facing in Facing::ALL {
                let Some(next) = adjacent_cell(cell as CellNumber, facing) else {
                    continue;
                };
                let c = &self.cells[usize::from(next)];
                if c.owner == Some(house) {
                    return true;
                }
                if let Some(ObjectRef::Building(other)) = self.cell_building(next)
                    && self.buildings[other].house == house
                {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use td_data::Theater;
    use td_formats::Profile;

    /// GDI's base in mission 5: a construction yard, a power plant and a
    /// barracks, with soldiers to see them (and a Nod power plant, so the
    /// game isn't won at once).
    fn base() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1236,0,Guard,0,None\r\n1=GoodGuy,E1,256,1555,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=GoodGuy,FACT,256,1300,0,None\r\n\
              1=GoodGuy,NUKE,256,1305,0,None\r\n2=GoodGuy,PYLE,256,1556,0,None\r\n\
              3=BadGuy,NUKE,256,3000,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        world.credits[House::Good as usize] = 1000;
        world
    }

    fn on_the_map(world: &World) -> usize {
        world
            .infantry
            .ids()
            .iter()
            .filter(|&&i| world.infantry[i].foot.is_down)
            .count()
    }

    fn listed(world: &World, kind: BuildKind) -> Vec<&'static str> {
        world.sidebar.columns[which_column(kind)]
            .buildables
            .iter()
            .filter(|b| b.kind == kind)
            .filter_map(|b| crate::factory::Product::of(b.kind, b.id))
            .map(|p| p.name())
            .collect()
    }

    #[test]
    fn the_sidebar_lists_what_the_base_can_build() {
        let world = base();
        let buildings = listed(&world, BuildKind::Building);
        assert!(buildings.contains(&"NUKE") && buildings.contains(&"PYLE"));
        // A refinery's silo, and the barracks' guard tower, need more.
        assert!(!buildings.contains(&"SILO"));
        assert!(listed(&world, BuildKind::Infantry).contains(&"E1"));
        assert!(listed(&world, BuildKind::Unit).is_empty(), "no factory");
        // Filled in while loading: no announcement.
        assert!(world.sounds.is_empty());
    }

    #[test]
    fn new_units_are_offered_only_with_the_option() {
        let ini = |player: &str| {
            format!(
                "[Basic]\r\nPlayer={player}\r\nBuildLevel=12\r\n[INFANTRY]\r\n\
                 0=GoodGuy,E1,256,1236,0,Guard,0,None\r\n\
                 1=BadGuy,E1,256,2217,0,Guard,0,None\r\n[STRUCTURES]\r\n\
                 0=GoodGuy,WEAP,256,1300,0,None\r\n1=GoodGuy,NUKE,256,1305,0,None\r\n\
                 2=BadGuy,AFLD,256,2280,0,None\r\n3=BadGuy,NUKE,256,2286,0,None\r\n\
                 4=GoodGuy,PYLE,256,1108,0,None\r\n5=BadGuy,HAND,256,2085,0,None\r\n"
            )
        };
        for (player, scenario, has) in [("GoodGuy", "SCG12EA", true), ("BadGuy", "SCB12EA", false)]
        {
            let ini = Profile::new(ini(player).as_bytes());
            let mut world = World::for_scenario(scenario, &ini, Theater::Temperate);
            crate::infantry::read_ini(&ini, &mut world);
            crate::building::read_ini(&ini, &mut world);
            world.fill_in_data();
            let before = listed(&world, BuildKind::Unit);
            assert!(
                !before.is_empty() && !before.contains(&"ABRAMS"),
                "{player}"
            );
            let mut rules = world.rules;
            rules.new_units = true;
            world.set_rules(rules);
            let after = listed(&world, BuildKind::Unit);
            let new = ["ABRAMS", "MRAPMG", "MRAPGL"];
            for name in new {
                assert_eq!(after.contains(&name), has, "{player} {name}");
            }
            assert_eq!(after.len(), before.len() + if has { new.len() } else { 0 });
            // At the top, and the drone team for either side.
            let top = |n: usize| {
                let strip = &world.sidebar.columns[1].buildables;
                strip[n].product().is_some_and(Product::is_new)
            };
            let count = if has { 4 } else { 1 };
            assert!((0..count).all(top) && !top(count), "{player}");
            assert!(listed(&world, BuildKind::Infantry).contains(&"UAVTEAM"));
            rules.new_units = false;
            world.set_rules(rules);
            assert_eq!(listed(&world, BuildKind::Unit), before);
            assert!(world.sounds.is_empty());
        }
    }

    #[test]
    fn a_rifleman_is_built_and_walks_out() {
        let mut world = base();
        let e1 = td_data::InfantryType::from_name("E1").unwrap().id;
        let soldiers = on_the_map(&world);
        world.tick(&[Command::Sidebar(
            Construction::Start,
            BuildKind::Infantry,
            e1,
        )]);
        assert!(
            world.houses[House::Good as usize].production[BuildKind::Infantry as usize].is_some()
        );
        // (Made at once, kept off the map until done.)
        assert_eq!(on_the_map(&world), soldiers);
        for _ in 0..1000 {
            world.tick(&[]);
        }
        assert_eq!(on_the_map(&world), soldiers + 1, "out of the barracks");
        assert_eq!(world.credits[House::Good as usize], 900);
        assert!(
            world.houses[House::Good as usize].production[BuildKind::Infantry as usize].is_none()
        );
    }

    #[test]
    fn a_power_plant_must_go_beside_the_base() {
        let mut world = base();
        let nuke = td_data::BuildingType::from_name("NUKE").unwrap().id;
        world.tick(&[Command::Sidebar(
            Construction::Start,
            BuildKind::Building,
            nuke,
        )]);
        for _ in 0..1500 {
            world.tick(&[]);
        }
        let buildings = |world: &World| {
            world
                .buildings
                .ids()
                .iter()
                .filter(|&&b| !world.buildings[b].is_in_limbo)
                .count()
        };
        let before = buildings(&world);
        world.tick(&[
            Command::Sidebar(Construction::StartPlacement, BuildKind::Building, nuke),
            Command::Place(nuke, 2000),
        ]);
        assert_eq!(buildings(&world), before, "too far from the base");
        world.tick(&[Command::Place(nuke, 1307)]);
        assert_eq!(buildings(&world), before + 1);
    }

    #[test]
    fn a_wall_built_goes_down_as_the_player_s_own_wall() {
        let mut world = base();
        // Sandbags come with mission 8.
        assert!(!listed(&world, BuildKind::Building).contains(&"SBAG"));
        world.scenario.build_level = 8;
        world.fill_in_data();
        let sbag = td_data::BuildingType::from_name("SBAG").unwrap();
        world.tick(&[Command::Sidebar(
            Construction::Start,
            BuildKind::Building,
            sbag.id,
        )]);
        for _ in 0..200 {
            world.tick(&[]);
        }
        let count = |world: &World| world.buildings.ids().len();
        let before = count(&world);
        // Too far from the base, then beside the construction yard (1300
        // to 1302).
        world.tick(&[
            Command::Sidebar(Construction::StartPlacement, BuildKind::Building, sbag.id),
            Command::Place(sbag.id, 1500),
        ]);
        assert!(world.pending_building().is_some(), "too far from the base");
        world.tick(&[Command::Place(sbag.id, 1303)]);
        let cell = &world.cells[1303];
        let wall = td_data::OverlayType::get(cell.overlay).expect("a wall");
        assert_eq!(wall.name, "SBAG");
        assert_eq!(cell.owner, Some(House::Good));
        assert_eq!(count(&world), before - 1, "the building is gone");
        assert!(world.pending_building().is_none());
        assert!(world.player_wall(1303));
        assert_eq!(world.credits[House::Good as usize], 950);
    }

    #[test]
    fn a_building_s_bib_is_part_of_it_when_placed() {
        let mut world = base();
        let nuke = td_data::BuildingType::from_name("NUKE").unwrap().id;
        world.tick(&[Command::Sidebar(
            Construction::Start,
            BuildKind::Building,
            nuke,
        )]);
        for _ in 0..1500 {
            world.tick(&[]);
        }
        let (_, id) = world.pending_building().expect("the power plant is done");
        // Two rows above the power plant at 1305: only its bib, along row
        // 19, touches the plant.
        assert!(world.passes_proximity_check(id, 1113));
        assert!(!world.passes_proximity_check(id, 1049));
        // The 2×2 bib under its bottom row, column by column, then the rest
        // of its L.
        let marks: Vec<_> = world
            .placement_marks(id, 1113)
            .iter()
            .map(|m| m.0)
            .collect();
        assert_eq!(marks, [1177, 1241, 1178, 1242, 1113]);
    }
}
