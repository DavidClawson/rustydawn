//! A left click on the map with objects selected: which object is under the
//! cursor, what each selected object would do about it, and the orders that
//! follow.
//!
//! port: DISPLAY.CPP TacticalClass::Command_Object, Best_Object_Action,
//! DisplayClass::Mouse_Left_Release; MAP.CPP MapClass::Close_Object; each
//! type's What_Action and Active_Click_With (OBJECT)

use crate::command::Command;
use crate::coord::{Coordinate, coord_add, coord_cell, distance, pixel_to_lepton, xy_coord};
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// What a click would have a selected object do.
///
/// port: DEFINES.H ActionType (the ones ported)
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Action {
    None,
    /// Go there.
    Move,
    /// Go as near as it can: the cell itself is blocked.
    NoMove,
    /// Harvest the Tiberium there.
    Harvest,
    /// Attack the object.
    Attack,
    /// The click would select the object instead (the interface does that).
    Select,
    /// Clicked on itself: an MCV unfolds, a transport unloads.
    SelfClick,
    /// An MCV clicked on itself without room to unfold.
    NoDeploy,
    /// An engineer takes the building (or empty transport helicopter).
    Capture,
    /// A soldier boards the transport; a vehicle or aircraft docks with the
    /// building.
    Enter,
}

impl Action {
    /// Lower is preferred when choosing which selected object's action the
    /// click means.
    ///
    /// port: DISPLAY.CPP _priority_actions, get_action_priority
    pub(crate) fn priority(self) -> usize {
        match self {
            Action::Attack => 0,
            Action::Enter => 1,
            Action::Capture => 4,
            Action::Move => 5,
            _ => usize::MAX,
        }
    }
}

/// The mouse cursors over the map.
///
/// port: DEFINES.H MouseType (the ones ported)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// The plain arrow.
    Normal,
    /// The move reticle, crossed out: somewhere the selection can't go.
    NoMove,
    /// The move reticle.
    CanMove,
    /// Unfold (an MCV clicked on itself).
    Deploy,
    /// The selection brackets.
    CanSelect,
    /// The targeting ring.
    CanAttack,
    /// The wrench: repair this building (Repair mode).
    Repair,
    /// The wrench, crossed out: nothing here to repair.
    NoRepair,
    /// The dollar sign: sell this building or wall (Sell mode).
    Sell,
    /// The dollar sign, crossed out: nothing here to sell.
    NoSell,
    /// The chevrons marching in: go inside (an engineer to capture).
    Enter,
}

/// The sidebar's Repair and Sell buttons each put the mouse in a mode, in
/// which a click on the map repairs or sells instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Repair,
    Sell,
}

/// What was clicked on: a cell, or an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subject {
    Cell(CellNumber),
    Object(ObjectRef),
}

/// What a left click on the map comes to, for the interface.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LeftClick {
    pub orders: Vec<Command>,
    /// Someone else's object, clicked to look at: it gets the box and the
    /// health bar. (The original selects it like the player's own. Here the
    /// selection is the player's alone, so it's up to the interface.)
    pub look_at: Option<ObjectRef>,
}

impl World {
    /// What the player's left click at `coord` does: selects what's theirs
    /// (adding it with `shift`), unless those selected would get into it;
    /// with nothing selected, or nothing that could act on it, looks at what
    /// isn't; and else is an order.
    ///
    /// port: DISPLAY.CPP DisplayClass::Mouse_Left_Release
    pub fn left_click(&mut self, coord: Coordinate, shift: bool) -> LeftClick {
        let (_, object, _) = self.under(coord);
        let nothing = self.selection.is_empty();
        let Some(object) = object else {
            let go = (!nothing).then(|| Command::Move(coord_cell(coord)));
            return LeftClick {
                orders: go.into_iter().collect(),
                look_at: None,
            };
        };
        let cursor = self.hover(coord, false);
        let player = self.scenario.player;
        let clear = (!nothing && !shift).then_some(Command::ClearSelection);
        if self.owner_of(object) == Some(player) {
            let orders = if shift || (self.selection != [object] && cursor != Cursor::Enter) {
                let clear = (!shift).then_some(Command::ClearSelection);
                clear.into_iter().chain([Command::Select(object)]).collect()
            } else {
                vec![Command::Click(object)]
            };
            return LeftClick {
                orders,
                look_at: None,
            };
        }
        let cannot_act = matches!(cursor, Cursor::CanSelect | Cursor::Normal);
        if (nothing || cannot_act) && self.can_look_at(object) {
            return LeftClick {
                orders: clear.into_iter().collect(),
                look_at: Some(object),
            };
        }
        LeftClick {
            orders: vec![Command::Click(object)],
            look_at: None,
        }
    }

    /// Whether the object is someone else's that the player can see, to look
    /// at: a soldier, a vehicle, a building or an aircraft.
    pub fn can_look_at(&self, object: ObjectRef) -> bool {
        let player = self.scenario.player;
        let is_kind = matches!(
            object,
            ObjectRef::Infantry(_)
                | ObjectRef::Unit(_)
                | ObjectRef::Building(_)
                | ObjectRef::Aircraft(_)
        );
        if !is_kind
            || !self.exists(object)
            || self.strength_of(object) <= 0
            || self.owner_of(object) == Some(player)
        {
            return false;
        }
        let cell = coord_cell(self.center_coord_of(object));
        self.is_selectable(object)
            && !self.is_cloaked(object, player)
            && self.player_knows(object)
            && self.cells[usize::from(cell)].is_visible(player)
    }

    /// A left click on the map at `coord`. The object nearest the click, if
    /// the player can see the cell, is what was clicked on; otherwise the
    /// cell. With nothing selected, a click on one of the player's objects
    /// selects it.
    ///
    /// Not here: selecting another house's object by clicking it (see
    /// [`World::left_click`]). Not ported yet: the keyboard modifiers but
    /// Ctrl ([`World::force_fire_at`]).
    ///
    /// port: DISPLAY.CPP TacticalClass::Command_Object, DisplayClass::Mouse_Left_Release
    pub(crate) fn click(&mut self, coord: Coordinate) {
        let (_, object, subject) = self.under(coord);
        self.click_on(object, subject, coord);
    }

    /// A left click with Ctrl held, force fire, on an object or a cell:
    /// the selected objects that can fire attack it, whoever's it is, or
    /// the ground, seen or not.
    ///
    /// port: TECHNO.CPP TechnoClass::What_Action (ctrldown)
    pub(crate) fn force_fire_at(&mut self, subject: Subject) {
        let (object, coord) = match subject {
            Subject::Object(o) => (Some(o), self.click_coord(o)),
            Subject::Cell(cell) => (None, crate::coord::cell_coord(cell)),
        };
        self.force_fire = true;
        self.click_on(object, subject, coord);
        self.force_fire = false;
    }

    /// port: DisplayClass::Mouse_Left_Release
    fn click_on(&mut self, object: Option<ObjectRef>, subject: Subject, coord: Coordinate) {
        let action = if self.selection.is_empty() {
            Action::None
        } else {
            self.best_object_action(subject)
        };
        // The interface selects objects itself.
        if action == Action::Select {
            return;
        }
        if action == Action::None {
            if let Some(object) = object
                && self.is_selectable(object)
                && !self.selection.contains(&object)
                && self.owner_of(object) == Some(self.scenario.player)
            {
                // Selected, and the rest unselected.
                if self.select_object(object) {
                    let others: Vec<ObjectRef> = self
                        .selection
                        .iter()
                        .copied()
                        .filter(|&o| o != object)
                        .collect();
                    self.selection.retain(|&o| o == object);
                    for other in others {
                        self.mark_overlap_down(other);
                    }
                }
            }
            return;
        }
        self.allow_voice = true;
        for me in self.selection.clone() {
            let action = self.what_action_on(me, subject);
            match subject {
                Subject::Cell(cell) => self.active_click_with(me, action, cell, coord),
                Subject::Object(object) => self.active_click_with_object(me, action, object),
            }
            if action != Action::None {
                self.allow_voice = false;
            }
        }
        self.allow_voice = true;
    }

    /// What a click at `coord` would be on: whether the cell is hidden
    /// from the player, the object picked (only in a cell the player can
    /// see), and the object or else the cell.
    ///
    /// port: DISPLAY.CPP TacticalClass::Command_Object, Action
    fn under(&self, coord: Coordinate) -> (bool, Option<ObjectRef>, Subject) {
        let cell = coord_cell(coord);
        let shadow = !self.cells[usize::from(cell)].is_visible(self.scenario.player);
        let object = if shadow {
            None
        } else {
            self.close_object(coord)
        };
        (
            shadow,
            object,
            object.map_or(Subject::Cell(cell), Subject::Object),
        )
    }

    /// In the Repair or Sell mode, with nothing selected, what a left click
    /// at `coord` would do: its cursor, and the command to give. A building
    /// of the player's, seen, that can be repaired or sold; or, to sell, a
    /// wall of theirs. A vehicle or aircraft on the repair bay is sold, with
    /// a click on it or on the bay. (As in the Remaster, it's the bay that's
    /// told to sell; the 1995 game has a cursor of its own for it.)
    ///
    /// port: DISPLAY.CPP DisplayClass::Mouse_Left_Up (IsRepairMode,
    /// IsSellMode), DisplayClass::Mouse_Left_Release (REPAIR and SELL)
    pub fn mode_click(
        &self,
        mode: Mode,
        coord: Coordinate,
    ) -> (Cursor, Option<crate::command::Command>) {
        use crate::command::Command;
        let (_, object, _) = self.under(coord);
        let player = self.scenario.player;
        let building = match object {
            Some(ObjectRef::Building(i)) if self.buildings[i].house == player => Some(i),
            Some(o) if mode == Mode::Sell && self.owner_of(o) == Some(player) => self.sold_at(o),
            _ => None,
        };
        match mode {
            Mode::Repair => match building {
                Some(i) if self.can_repair(i) => (Cursor::Repair, Some(Command::Repair(i))),
                _ => (Cursor::NoRepair, None),
            },
            Mode::Sell => match building {
                Some(i) if self.can_demolish(i) => (Cursor::Sell, Some(Command::Sell(i))),
                _ => {
                    let cell = coord_cell(coord);
                    if self.player_wall(cell) {
                        (Cursor::Sell, Some(Command::SellWall(cell)))
                    } else {
                        (Cursor::NoSell, None)
                    }
                }
            },
        }
    }

    /// The cursor over the map at `coord`: what a click there would do.
    ///
    /// Like the original, the question can briefly lift an MCV off the map
    /// to see whether it has room to unfold.
    ///
    /// Not here: the sell and repair modes (see [`World::mode_click`]);
    /// not ported: the special weapons; placing a building is the
    /// interface's.
    ///
    /// port: DISPLAY.CPP TacticalClass::Action (hovering), DisplayClass::Mouse_Left_Up
    pub fn hover(&mut self, coord: Coordinate, force_fire: bool) -> Cursor {
        let (shadow, object, subject) = self.under(coord);
        self.force_fire = force_fire;
        let cursor = self.hover_on(shadow, object, subject);
        self.force_fire = false;
        cursor
    }

    fn hover_on(&mut self, shadow: bool, object: Option<ObjectRef>, subject: Subject) -> Cursor {
        let action = if !self.selection.is_empty() {
            self.best_object_action(subject)
        } else if object.is_some_and(|o| self.is_selectable(o)) {
            Action::Select
        } else {
            Action::None
        };
        if shadow {
            return match action {
                Action::None => Cursor::Normal,
                // Somewhere unseen might be open ground: the reticle unless
                // only aircraft are selected.
                Action::NoMove => {
                    if !self.selection.is_empty()
                        && self
                            .selection
                            .iter()
                            .all(|o| matches!(o, ObjectRef::Aircraft(_)))
                    {
                        Cursor::NoMove
                    } else {
                        Cursor::CanMove
                    }
                }
                _ => Cursor::CanMove,
            };
        }
        // Not in the original: nothing that's selected can move any more.
        if action == Action::None
            && matches!(subject, Subject::Cell(_))
            && !self.selection.is_empty()
            && self.selection.iter().all(|&o| self.is_stuck(o))
        {
            return Cursor::NoMove;
        }
        match action {
            Action::Select => Cursor::CanSelect,
            Action::Move => Cursor::CanMove,
            Action::Harvest | Action::Attack => Cursor::CanAttack,
            Action::NoMove => Cursor::NoMove,
            Action::SelfClick => Cursor::Deploy,
            Action::Capture | Action::Enter => Cursor::Enter,
            Action::None | Action::NoDeploy => Cursor::Normal,
        }
    }

    /// The object a click at `coord` picks: of those in its cell and the
    /// eight around it (not cloaked from the player), the nearest, and of
    /// the aircraft in the air, any nearer, measured to where it is drawn.
    /// A building counts from the middle of each of its cells, and only
    /// within three quarters of a cell. Nothing if the nearest is further
    /// than that.
    ///
    /// Not in the original: aircraft on the ground are looked at with those
    /// in the air, not only through the cells. A helipad there from the
    /// start brings its helicopter while it is still being put into its
    /// cells, and its last cells then drop the helicopter from the list: it
    /// couldn't be clicked until it had flown once. (The simulation keeps
    /// the original's lists.)
    ///
    /// port: MAP.CPP MapClass::Close_Object
    pub fn close_object(&self, coord: Coordinate) -> Option<ObjectRef> {
        const OFFSETS: [i32; 9] = [0, -1, 1, -64, 64, 63, 65, -63, -65];
        let player = self.scenario.player;
        let cell = i32::from(coord_cell(coord));
        let mut best: Option<(ObjectRef, i32)> = None;
        for offset in OFFSETS {
            let newcell = cell + offset;
            if !self.bounds.contains(newcell) {
                continue;
            }
            let newcell = newcell as CellNumber;
            for o in self.occupiers(newcell) {
                // Not in the original: with fog of war, nor what the player
                // can't see.
                if self.is_cloaked(o, player) || !self.player_knows(o) {
                    continue;
                }
                let d = if let ObjectRef::Building(_) = o {
                    let d = distance(coord, crate::coord::cell_coord(newcell));
                    if d > 0x00C0 {
                        continue;
                    }
                    d
                } else {
                    distance(coord, self.center_coord_of(o))
                };
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((o, d));
                }
            }
        }
        for (id, aircraft) in self.aircraft.iter() {
            let object = ObjectRef::Aircraft(id);
            let flying = self.top_layer.contains(&object);
            let landed =
                !aircraft.is_in_limbo && aircraft.is_on_ground_layer() && self.player_knows(object);
            if !(flying || landed) || self.is_cloaked(object, player) {
                continue;
            }
            let lift = pixel_to_lepton(aircraft.altitude) as u16;
            let drawn = coord_add(aircraft.coord, xy_coord(0, 0u16.wrapping_sub(lift)));
            let d = distance(coord, drawn);
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((object, d));
            }
        }
        best.filter(|&(_, d)| d <= 0xC0).map(|(o, _)| o)
    }

    /// The action of the selected object best placed to act, each kind of
    /// object asked once, in selection order.
    ///
    /// port: DISPLAY.CPP Best_Object_With_Action, Best_Object_Action
    fn best_object_action(&mut self, subject: Subject) -> Action {
        let Some(&first) = self.selection.first() else {
            return Action::None;
        };
        let mut best = first;
        let mut best_priority = usize::MAX;
        let mut checked = Vec::new();
        for object in self.selection.clone() {
            let kind = self.type_key(object);
            if checked.contains(&kind) {
                continue;
            }
            checked.push(kind);
            let priority = self.what_action_on(object, subject).priority();
            if priority < best_priority {
                best_priority = priority;
                best = object;
                if priority == 0 {
                    break;
                }
            }
        }
        self.what_action_on(best, subject)
    }

    fn what_action_on(&mut self, me: ObjectRef, subject: Subject) -> Action {
        match subject {
            Subject::Cell(cell) => self.what_action(me, cell),
            Subject::Object(object) => self.what_action_object(me, object),
        }
    }

    /// Whether the player can select the object.
    fn is_selectable(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => self.units[i].class().is_selectable,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().is_selectable,
            ObjectRef::Building(i) => self.buildings[i].class().is_selectable,
            ObjectRef::Terrain(i) => self.terrains[i].class().is_selectable,
            ObjectRef::Infantry(_) => true,
            ObjectRef::Anim(_) | ObjectRef::Bullet(_) => false,
        }
    }

    fn is_a_loaner(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => self.units[i].is_a_loaner,
            ObjectRef::Aircraft(i) => self.aircraft[i].is_a_loaner,
            _ => false,
        }
    }

    /// The weapons the object carries.
    fn weapons(&self, object: ObjectRef) -> [i8; 2] {
        match object {
            ObjectRef::Unit(i) => [
                self.units[i].class().primary,
                self.units[i].class().secondary,
            ],
            ObjectRef::Infantry(i) => {
                let c = self.infantry[i].class();
                [c.primary, c.secondary]
            }
            ObjectRef::Aircraft(i) => {
                let c = self.aircraft[i].class();
                [c.primary, c.secondary]
            }
            ObjectRef::Building(i) => {
                let c = self.buildings[i].class();
                [c.primary, c.secondary]
            }
            _ => [td_data::WEAPON_NONE; 2],
        }
    }

    /// What clicking `object` would have the selected object `me` do.
    ///
    /// Not ported yet: Rambo's sabotage, toggling a primary factory, and the
    /// keyboard modifiers (force move, force fire, guard area, toggling the
    /// selection).
    ///
    /// port: TECHNO.CPP TechnoClass::What_Action (OBJECT), UNIT.CPP
    /// UnitClass::What_Action (OBJECT), INFANTRY.CPP InfantryClass::What_Action
    /// (OBJECT), AIRCRAFT.CPP AircraftClass::What_Action (OBJECT), BUILDING.CPP
    /// BuildingClass::What_Action (OBJECT)
    pub(crate) fn what_action_object(&mut self, me: ObjectRef, object: ObjectRef) -> Action {
        // Not in the original: a drone goes home to its team, and over
        // anything that isn't the player's.
        if let ObjectRef::Aircraft(i) = me
            && let Some(team) = self.team_of_drone(i)
        {
            let cell = coord_cell(self.center_coord_of(object));
            return if object == ObjectRef::Infantry(team) {
                Action::Enter
            } else if self.owner_of(object) == Some(self.scenario.player) {
                Action::Select
            } else if self.drone_would_hit(i, object) {
                Action::Attack
            } else if self.drone_may_go(i, cell) {
                Action::Move
            } else {
                Action::NoMove
            };
        }
        let action = self.techno_what_action(me, object);
        match me {
            ObjectRef::Unit(i) => {
                let class = self.units[i].class();
                if action == Action::Attack && !self.can_player_fire(me) {
                    return if class.is_crusher && self.is_crushable(object) {
                        Action::Move
                    } else {
                        Action::Select
                    };
                }
                if action == Action::SelfClick {
                    if class.name == "MCV" {
                        // Lifted off the map to check, as the original does.
                        if !self.can_deploy(i) {
                            return Action::NoDeploy;
                        }
                    } else if !class.is_transporter || self.units[i].cargo.is_empty() {
                        return Action::None;
                    }
                }
                // A harvester home to a refinery of the player's, or any
                // vehicle that can still drive to a repair bay.
                let player = Some(self.scenario.player);
                if self.owner_of(me) == player
                    && self.owner_of(object) == player
                    && let ObjectRef::Building(b) = object
                    && !self.is_stuck(me)
                {
                    if self.building_can_load(b, me) {
                        return Action::Enter;
                    }
                    // Up to one still going up.
                    if action == Action::Select
                        && self.is_repair_bay(object)
                        && self.buildings[b].radio.is_none()
                    {
                        return Action::Move;
                    }
                }
                action
            }
            ObjectRef::Infantry(i) => {
                let class = self.infantry[i].class();
                let mut action = action;
                if action == Action::SelfClick {
                    action = Action::None;
                }
                // Not in the original: an engineer to a stuck vehicle.
                if self.infantry[i].house == self.scenario.player && self.would_mend(me, object) {
                    return Action::Capture;
                }
                // Into a friendly transport with room.
                let player = self.scenario.player;
                let carrier = match object {
                    ObjectRef::Unit(u) => self.unit_can_load(u, me),
                    ObjectRef::Aircraft(a) => self.aircraft_can_load(a, me),
                    _ => false,
                };
                if self.is_ally(self.infantry[i].house, self.owner_of(object))
                    && self.infantry[i].house == player
                    && carrier
                {
                    action = Action::Enter;
                }
                // An engineer takes another house's building (but the
                // Obelisk's eye from the 13th mission on) or an empty
                // transport helicopter, rather than attacking.
                if class.is_capture && action == Action::Attack {
                    if self.would_capture(me, object) {
                        return Action::Capture;
                    }
                    if class.primary == td_data::WEAPON_NONE {
                        return Action::None;
                    }
                }
                action
            }
            ObjectRef::Aircraft(i) => {
                let a = &self.aircraft[i];
                if action == Action::SelfClick
                    && (a.cargo.is_empty() || a.altitude > 0 || self.is_tethered(me))
                {
                    return Action::None;
                }
                let mut action = action;
                if action == Action::Attack && a.class().primary == td_data::WEAPON_NONE {
                    action = Action::None;
                }
                // Home to a friendly helipad or repair bay that will take it.
                if a.house == self.scenario.player
                    && self.is_ally(a.house, self.owner_of(object))
                    && let ObjectRef::Building(b) = object
                    && self.building_can_load(b, me)
                {
                    action = Action::Enter;
                }
                action
            }
            ObjectRef::Building(i) => match action {
                Action::SelfClick | Action::Move => Action::None,
                Action::Attack if self.buildings[i].class().name == "SAM" => Action::None,
                _ => action,
            },
            _ => Action::None,
        }
    }

    /// Whether the engineer `me` would take `object`: another house's
    /// building that can be captured ([`World::can_capture`]), or another
    /// house's transport helicopter with nobody aboard.
    ///
    /// port: INFANTRY.CPP InfantryClass::What_Action (OBJECT, ACTION_CAPTURE)
    fn would_capture(&self, me: ObjectRef, object: ObjectRef) -> bool {
        if self.owner_of(object) == self.owner_of(me) {
            return false;
        }
        match object {
            ObjectRef::Aircraft(a) => {
                let aircraft = &self.aircraft[a];
                aircraft.class().name == "TRAN" && aircraft.cargo.is_empty()
            }
            ObjectRef::Building(b) => self.can_capture(b),
            _ => false,
        }
    }

    /// port: TECHNO.CPP TechnoClass::What_Action (OBJECT), with Ctrl
    /// (force fire) but not the other keyboard modifiers
    fn techno_what_action(&self, me: ObjectRef, object: ObjectRef) -> Action {
        let player = self.scenario.player;
        let mine = self.owner_of(me) == Some(player);
        if object == me && self.selection.len() == 1 && mine {
            return Action::SelfClick;
        }
        let owner = self.owner_of(me).expect("a selected object has a house");
        let force = self.force_fire;
        if mine
            && (force || !self.is_ally(owner, self.owner_of(object)))
            && (force || self.is_legal_target(object))
            && (self.can_player_move(me) || self.in_range_object(me, object, 0, true))
        {
            let ObjectRef::Aircraft(a) = object else {
                return Action::Attack;
            };
            let aircraft = &self.aircraft[a];
            let antiaircraft = if aircraft.drone.is_some() {
                self.can_hit_drones(me, 0)
            } else {
                self.weapons(me).into_iter().any(|w| {
                    td_data::WeaponType::get(w).is_some_and(|w| w.bullet().is_antiaircraft)
                })
            };
            if aircraft.class().name != "C17" && (antiaircraft || aircraft.altitude == 0) {
                return Action::Attack;
            }
        }
        let armed = self.weapons(me)[0] != td_data::WEAPON_NONE;
        if !armed || !mine || self.owner_of(object) == Some(owner) {
            if (!self.is_a_loaner(object) || !mine)
                && self.is_selectable(object)
                && (!self.selection.contains(&object) || !self.selection.is_empty())
            {
                return Action::Select;
            }
            return Action::None;
        }
        Action::None
    }

    /// Carries out a click on an object for one selected object.
    ///
    /// port: FOOT.CPP FootClass::Active_Click_With (OBJECT), AIRCRAFT.CPP
    /// AircraftClass::Active_Click_With (OBJECT), BUILDING.CPP
    /// BuildingClass::Active_Click_With (OBJECT)
    fn active_click_with_object(&mut self, me: ObjectRef, action: Action, object: ObjectRef) {
        let target = Some(Target::Object(object));
        if let ObjectRef::Building(_) = me {
            if action == Action::Attack {
                self.player_assign_mission(me, Mission::Attack, target, None);
            }
            return;
        }
        // AircraftClass::Active_Click_With: entering or unloading, then the
        // same again below.
        // (A drone isn't the original's: it's only told where to go.)
        if self.is_drone(me) {
            if action != Action::Select {
                self.player_assign_mission(me, Mission::Move, None, target);
            }
            return;
        }
        if matches!(me, ObjectRef::Aircraft(_)) {
            match action {
                Action::Enter => self.player_assign_mission(me, Mission::Enter, None, target),
                Action::SelfClick => self.player_assign_mission(me, Mission::Unload, None, None),
                _ => {}
            }
        }
        match action {
            Action::SelfClick => self.player_assign_mission(me, Mission::Unload, None, None),
            Action::Attack if self.can_player_fire(me) => {
                self.player_assign_mission(me, Mission::Attack, target, None);
            }
            Action::Move | Action::NoMove if self.can_player_move(me) => {
                self.player_assign_mission(me, Mission::Move, None, target);
            }
            Action::NoDeploy => self.speak("DEPLOY"),
            Action::Enter if self.can_player_move(me) => {
                self.player_assign_mission(me, Mission::Enter, None, target);
            }
            Action::Capture if self.can_player_move(me) && self.would_mend(me, object) => {
                if let Some(cell) = self.mending_cell(me, object) {
                    self.player_assign_mission(me, Mission::Move, None, Some(Target::Cell(cell)));
                }
            }
            Action::Capture if self.can_player_move(me) => {
                self.player_assign_mission(me, Mission::Capture, None, target);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coord::cell_coord;
    use td_data::Theater;
    use td_formats::Profile;

    const APC: ObjectRef = ObjectRef::Unit(0);
    const FOE: ObjectRef = ObjectRef::Unit(2);

    /// A carrier, a tank, and two riflemen of GDI's, and a tank of Nod's.
    fn scene(carrier: &str) -> World {
        let ini = format!(
            "[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
             0=GoodGuy,{carrier},256,1300,64,Guard,None\r\n\
             1=GoodGuy,MTNK,256,1428,64,Guard,None\r\n\
             2=BadGuy,LTNK,256,1306,64,Sleep,None\r\n[INFANTRY]\r\n\
             0=GoodGuy,E1,256,1302,0,Guard,0,None\r\n\
             1=GoodGuy,E1,256,1302,1,Guard,0,None\r\n"
        );
        let ini = Profile::new(ini.as_bytes());
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        let player = world.scenario.player;
        world.sight_from(player, 1303, 8, false);
        world
    }

    /// A click on the map, as the interface passes it on.
    fn click(world: &mut World, cell: CellNumber, shift: bool) -> Option<ObjectRef> {
        let click = world.left_click(cell_coord(cell), shift);
        world.tick(&click.orders);
        click.look_at
    }

    #[test]
    fn soldiers_board_what_is_clicked() {
        for carrier in ["APC", "MRAPMG", "MRAPGL"] {
            let mut world = scene(carrier);
            for soldier in [0, 1] {
                world.tick(&[Command::Select(ObjectRef::Infantry(soldier))]);
            }
            assert_eq!(world.hover(cell_coord(1300), false), Cursor::Enter);
            assert_eq!(click(&mut world, 1300, false), None);
            for _ in 0..500 {
                world.tick(&[]);
            }
            assert_eq!(world.units[0].cargo.len(), 2, "{carrier}");
            // Clicked again it's selected, and again it lets them out.
            click(&mut world, 1300, false);
            assert_eq!(world.selection, [APC]);
            click(&mut world, 1300, false);
            for _ in 0..500 {
                world.tick(&[]);
            }
            assert!(world.units[0].cargo.is_empty(), "{carrier}");
        }
    }

    #[test]
    fn what_soldiers_cannot_board_is_selected() {
        let mut world = scene("APC");
        world.tick(&[Command::Select(ObjectRef::Infantry(0))]);
        click(&mut world, 1428, false);
        assert_eq!(world.selection, [ObjectRef::Unit(1)]);
        // Shift adds, even what could be boarded.
        world.tick(&[
            Command::ClearSelection,
            Command::Select(ObjectRef::Infantry(0)),
        ]);
        click(&mut world, 1300, true);
        assert_eq!(world.selection, [ObjectRef::Infantry(0), APC]);
    }

    #[test]
    fn an_enemy_is_looked_at_or_attacked() {
        let mut world = scene("APC");
        assert_eq!(click(&mut world, 1306, false), Some(FOE));
        assert!(world.selection.is_empty());
        assert!(world.can_look_at(FOE) && !world.can_look_at(APC));
        click(&mut world, 1428, false);
        assert_eq!(click(&mut world, 1306, false), None);
        assert_eq!(world.selection, [ObjectRef::Unit(1)]);
        assert_eq!(world.units[1].tar_com, Some(Target::Object(FOE)));
    }
}
