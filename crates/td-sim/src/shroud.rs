//! Placing objects into cells, and what the player has seen: the cells they have
//! mapped, the shroud's soft edge, and objects being "revealed" as cells are
//! mapped around them.
//!
//! Only the human player maps cells in a single-player game: vehicles and
//! soldiers only look around for a human house, and buildings only look when
//! revealed to their own human owner. Revealing still matters to the computer's
//! houses, though: a computer house's helipad gets its free aircraft that way.
//!
//! port: MAP.CPP MapClass::Place_Down and Sight_From, CELL.CPP
//! CellClass::Occupy_Down and Cell_Techno, DISPLAY.CPP DisplayClass::Map_Cell and
//! Cell_Shadow, TECHNO.CPP TechnoClass::Revealed, BUILDING.CPP
//! BuildingClass::Revealed and Grand_Opening, and each class's Look

use td_data::AircraftType;

use crate::aircraft::Aircraft;
use crate::coord::{Coordinate, coord_cell, coord_x, coord_y, distance};
use crate::fixed::fixed_to_cardinal;
use crate::harvest::Radio;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL, MAP_CELL_W};
use crate::mission::Mission;
use crate::world::World;

const W: i16 = MAP_CELL_W as i16;

/// Cell offsets in rings of growing distance, for sighting.
///
/// port: MAP.CPP MapClass::RadiusOffset
/// Transcribed as written, with `MCW` (MAP_CELL_W) as `W`.
#[rustfmt::skip]
#[allow(clippy::identity_op)]
pub(crate) const RADIUS_OFFSET: [i16; 309] = [
    // 0
    0,
    // 1
    (-W*1)-1, (-W*1)+0, (-W*1)+1, -1, 1, (W*1)-1,
    (W*1)+0, (W*1)+1,
    // 2
    (-W*2)-1, (-W*2)+0, (-W*2)+1, (-W*1)-2, (-W*1)+2, -2,
    2, (W*1)-2, (W*1)+2, (W*2)-1, (W*2)+0, (W*2)+1,
    // 3
    (-W*3)-1, (-W*3)+0, (-W*3)+1, (-W*2)-2, (-W*2)+2, (-W*1)-3,
    (-W*1)+3, -3, 3, (W*1)-3, (W*1)+3, (W*2)-2,
    (W*2)+2, (W*3)-1, (W*3)+0, (W*3)+1,
    // 4
    (-W*4)-1, (-W*4)+0, (-W*4)+1, (-W*3)-3, (-W*3)-2, (-W*3)+2,
    (-W*3)+3, (-W*2)-3, (-W*2)+3, (-W*1)-4, (-W*1)+4, -4,
    4, (W*1)-4, (W*1)+4, (W*2)-3, (W*2)+3, (W*3)-3,
    (W*3)-2, (W*3)+2, (W*3)+3, (W*4)-1, (W*4)+0, (W*4)+1,
    // 5
    (-W*5)-1, (-W*5)+0, (-W*5)+1, (-W*4)-3, (-W*4)-2, (-W*4)+2,
    (-W*4)+3, (-W*3)-4, (-W*3)+4, (-W*2)-4, (-W*2)+4, (-W*1)-5,
    (-W*1)+5, -5, 5, (W*1)-5, (W*1)+5, (W*2)-4,
    (W*2)+4, (W*3)-4, (W*3)+4, (W*4)-3, (W*4)-2, (W*4)+2,
    (W*4)+3, (W*5)-1, (W*5)+0, (W*5)+1,
    // 6
    (-W*6)-1, (-W*6)+0, (-W*6)+1, (-W*5)-3, (-W*5)-2, (-W*5)+2,
    (-W*5)+3, (-W*4)-4, (-W*4)+4, (-W*3)-5, (-W*3)+5, (-W*2)-5,
    (-W*2)+5, (-W*1)-6, (-W*1)+6, -6, 6, (W*1)-6,
    (W*1)+6, (W*2)-5, (W*2)+5, (W*3)-5, (W*3)+5, (W*4)-4,
    (W*4)+4, (W*5)-3, (W*5)-2, (W*5)+2, (W*5)+3, (W*6)-1,
    (W*6)+0, (W*6)+1,
    // 7
    (-W*7)-1, (-W*7)+0, (-W*7)+1, (-W*6)-3, (-W*6)-2, (-W*6)+2,
    (-W*6)+3, (-W*5)-5, (-W*5)-4, (-W*5)+4, (-W*5)+5, (-W*4)-5,
    (-W*4)+5, (-W*3)-6, (-W*3)+6, (-W*2)-6, (-W*2)+6, (-W*1)-7,
    (-W*1)+7, -7, 7, (W*1)-7, (W*1)+7, (W*2)-6,
    (W*2)+6, (W*3)-6, (W*3)+6, (W*4)-5, (W*4)+5, (W*5)-5,
    (W*5)-4, (W*5)+4, (W*5)+5, (W*6)-3, (W*6)-2, (W*6)+2,
    (W*6)+3, (W*7)-1, (W*7)+0, (W*7)+1,
    // 8
    (-W*8)-1, (-W*8)+0, (-W*8)+1, (-W*7)-3, (-W*7)-2, (-W*7)+2,
    (-W*7)+3, (-W*6)-5, (-W*6)-4, (-W*6)+4, (-W*6)+5, (-W*5)-6,
    (-W*5)+6, (-W*4)-6, (-W*4)+6, (-W*3)-7, (-W*3)+7, (-W*2)-7,
    (-W*2)+7, (-W*1)-8, (-W*1)+8, -8, 8, (W*1)-8,
    (W*1)+8, (W*2)-7, (W*2)+7, (W*3)-7, (W*3)+7, (W*4)-6,
    (W*4)+6, (W*5)-6, (W*5)+6, (W*6)-5, (W*6)-4, (W*6)+4,
    (W*6)+5, (W*7)-3, (W*7)-2, (W*7)+2, (W*7)+3, (W*8)-1,
    (W*8)+0, (W*8)+1,
    // 9
    (-W*9)-1, (-W*9)+0, (-W*9)+1, (-W*8)-3, (-W*8)-2, (-W*8)+2,
    (-W*8)+3, (-W*7)-5, (-W*7)-4, (-W*7)+4, (-W*7)+5, (-W*6)-6,
    (-W*6)+6, (-W*5)-7, (-W*5)+7, (-W*4)-7, (-W*4)+7, (-W*3)-8,
    (-W*3)+8, (-W*2)-8, (-W*2)+8, (-W*1)-9, (-W*1)+9, -9,
    9, (W*1)-9, (W*1)+9, (W*2)-8, (W*2)+8, (W*3)-8,
    (W*3)+8, (W*4)-7, (W*4)+7, (W*5)-7, (W*5)+7, (W*6)-6,
    (W*6)+6, (W*7)-5, (W*7)-4, (W*7)+4, (W*7)+5, (W*8)-3,
    (W*8)-2, (W*8)+2, (W*8)+3, (W*9)-1, (W*9)+0, (W*9)+1,
    // 10
    (-W*10)-1, (-W*10)+0, (-W*10)+1, (-W*9)-3, (-W*9)-2, (-W*9)+2,
    (-W*9)+3, (-W*8)-5, (-W*8)-4, (-W*8)+4, (-W*8)+5, (-W*7)-7,
    (-W*7)-6, (-W*7)+6, (-W*7)+7, (-W*6)-7, (-W*6)+7, (-W*5)-8,
    (-W*5)+8, (-W*4)-8, (-W*4)+8, (-W*3)-9, (-W*3)+9, (-W*2)-9,
    (-W*2)+9, (-W*1)-10, (-W*1)+10, -10, 10, (W*1)-10,
    (W*1)+10, (W*2)-9, (W*2)+9, (W*3)-9, (W*3)+9, (W*4)-8,
    (W*4)+8, (W*5)-8, (W*5)+8, (W*6)-7, (W*6)+7, (W*7)-7,
    (W*7)-6, (W*7)+6, (W*7)+7, (W*8)-5, (W*8)-4, (W*8)+4,
    (W*8)+5, (W*9)-3, (W*9)-2, (W*9)+2, (W*9)+3, (W*10)-1,
    (W*10)+0, (W*10)+1,];

/// How many of [`RADIUS_OFFSET`] lie within each sight range, 0 to 10.
///
/// port: MAP.CPP MapClass::RadiusCount
pub(crate) const RADIUS_COUNT: [usize; 11] = [1, 9, 21, 37, 61, 89, 121, 161, 205, 253, 309];

/// The cell offsets of the eight neighbours, clockwise from north.
///
/// port: CONST.CPP AdjacentCell
const ADJACENT_CELL: [i16; 8] = [-W, -(W - 1), 1, W + 1, W, W - 1, -1, -(W + 1)];

/// The distance between two cells, in cells: the larger axis difference plus
/// half the smaller.
///
/// port: FUNCTION.H Distance(CELL, CELL)
pub fn cell_distance(a: CellNumber, b: CellNumber) -> i32 {
    let dy = (i32::from(a >> 6) - i32::from(b >> 6)).abs();
    let dx = (i32::from(a & 0x3F) - i32::from(b & 0x3F)).abs();
    if dy > dx {
        dy + (dx >> 1)
    } else {
        dx + (dy >> 1)
    }
}

impl World {
    /// Whether a house is played by a person: in a single-player game, only the
    /// player's.
    pub fn is_human(&self, house: House) -> bool {
        house == self.scenario.player
    }

    /// The house whose units a house builds and whose rules it follows.
    ///
    /// Not ported: in the dinosaur missions the player acts like the side they
    /// chose.
    ///
    /// port: HOUSE.CPP HouseClass::ActLike
    pub fn act_like(&self, house: House) -> House {
        house
    }

    /// The object's position (C++ `Coord`).
    pub fn coord_of(&self, object: ObjectRef) -> Coordinate {
        match object {
            ObjectRef::Terrain(i) => self.terrains[i].coord,
            ObjectRef::Unit(i) => self.units[i].coord,
            ObjectRef::Infantry(i) => self.infantry[i].coord,
            ObjectRef::Building(i) => self.buildings[i].coord,
            ObjectRef::Aircraft(i) => self.aircraft[i].coord,
            ObjectRef::Anim(i) => self.anims[i].coord,
            ObjectRef::Bullet(i) => self.bullets[i].coord,
        }
    }

    /// The object's centre (C++ `Center_Coord`): its position, except for
    /// buildings, whose position is their top-left corner.
    pub fn center_coord_of(&self, object: ObjectRef) -> Coordinate {
        match object {
            ObjectRef::Building(i) => self.buildings[i].center_coord(),
            ObjectRef::Terrain(i) => {
                let t = &self.terrains[i];
                crate::coord::coord_add(t.coord, t.class().center_base)
            }
            ObjectRef::Anim(i) => self.anim_center_coord(i),
            _ => self.coord_of(object),
        }
    }

    /// Who owns the object; trees and rocks belong to no one.
    pub fn owner_of(&self, object: ObjectRef) -> Option<House> {
        match object {
            ObjectRef::Terrain(_) => None,
            ObjectRef::Unit(i) => Some(self.units[i].house),
            ObjectRef::Infantry(i) => Some(self.infantry[i].house),
            ObjectRef::Building(i) => Some(self.buildings[i].house),
            ObjectRef::Aircraft(i) => Some(self.aircraft[i].house),
            ObjectRef::Anim(i) => self.anims[i].owner,
            // Projectiles have ObjectClass's owner: none.
            ObjectRef::Bullet(_) => None,
        }
    }

    fn next_of(&self, object: ObjectRef) -> Option<ObjectRef> {
        match object {
            ObjectRef::Terrain(i) => self.terrains[i].next,
            ObjectRef::Unit(i) => self.units[i].next,
            ObjectRef::Infantry(i) => self.infantry[i].next,
            ObjectRef::Building(i) => self.buildings[i].next,
            ObjectRef::Aircraft(i) => self.aircraft[i].next,
            // Animations and projectiles don't occupy cells.
            ObjectRef::Anim(_) | ObjectRef::Bullet(_) => None,
        }
    }

    fn set_next(&mut self, object: ObjectRef, next: Option<ObjectRef>) {
        match object {
            ObjectRef::Terrain(i) => self.terrains[i].next = next,
            ObjectRef::Unit(i) => self.units[i].next = next,
            ObjectRef::Infantry(i) => self.infantry[i].next = next,
            ObjectRef::Building(i) => self.buildings[i].next = next,
            ObjectRef::Aircraft(i) => self.aircraft[i].next = next,
            ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {
                unreachable!("animations and projectiles don't occupy cells")
            }
        }
    }

    /// Which houses have discovered the object (none for trees and rocks).
    pub fn discovered_by(&self, object: ObjectRef) -> u16 {
        match object {
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => 0,
            ObjectRef::Unit(i) => self.units[i].discovered,
            ObjectRef::Infantry(i) => self.infantry[i].discovered,
            ObjectRef::Building(i) => self.buildings[i].discovered,
            ObjectRef::Aircraft(i) => self.aircraft[i].discovered,
        }
    }

    fn set_discovered(&mut self, object: ObjectRef, house: House) {
        let bit = house.bit();
        match object {
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {}
            ObjectRef::Unit(i) => self.units[i].discovered |= bit,
            ObjectRef::Infantry(i) => self.infantry[i].discovered |= bit,
            ObjectRef::Building(i) => self.buildings[i].discovered |= bit,
            ObjectRef::Aircraft(i) => self.aircraft[i].discovered |= bit,
        }
    }

    /// The objects in a cell, first to last.
    pub fn occupiers(&self, cell: CellNumber) -> impl Iterator<Item = ObjectRef> + '_ {
        std::iter::successors(self.cells[usize::from(cell)].occupier, |&o| self.next_of(o))
    }

    /// The cells an object covers, as offsets from its own cell.
    ///
    /// port: each type's Occupy_List (BuildingTypeClass's without placement)
    pub(crate) fn occupy_list(&self, object: ObjectRef) -> &'static [i16] {
        match object {
            ObjectRef::Terrain(i) => self.terrains[i].class().occupy,
            ObjectRef::Building(i) => self.buildings[i].class().occupy,
            // The gunboat is three cells long.
            ObjectRef::Unit(i) if self.units[i].class().name == "BOAT" => &[0, -1, 1],
            _ => &[0],
        }
    }

    /// Puts an object into the cells it covers, and the cells it overlaps.
    ///
    /// port: MAP.CPP MapClass::Place_Down
    pub(crate) fn place_down(&mut self, object: ObjectRef) {
        let origin = i32::from(coord_cell(self.coord_of(object)));
        for &offset in self.occupy_list(object) {
            let n = origin + i32::from(offset);
            if (0..MAP_CELL_TOTAL as i32).contains(&n) {
                self.occupy_down(n as CellNumber, object);
                self.cells[n as usize].recalc_attributes();
            }
        }
        self.overlap_down(object);
    }

    /// Puts an object into the cells it overlaps (drawn over, not
    /// occupied): one that overlaps a cell the player can see is revealed to
    /// them.
    ///
    /// Not kept: the cells' lists of overlappers, which are only used for
    /// drawing. (The original reveals nothing through a cell whose list
    /// still holds the object from an earlier time down with a bigger
    /// overlap, which only matters for an object the player hasn't found.)
    ///
    /// port: MAP.CPP MapClass::Overlap_Down, CELL.CPP CellClass::Overlap_Down
    pub(crate) fn overlap_down(&mut self, object: ObjectRef) {
        let origin = i32::from(coord_cell(self.coord_of(object)));
        let player = self.scenario.player;
        for offset in self.overlap_list(object) {
            let n = origin + i32::from(offset);
            if (0..MAP_CELL_TOTAL as i32).contains(&n) && self.cells[n as usize].is_visible(player)
            {
                self.revealed(object, player);
            }
        }
    }

    /// The object is put back into the cells it overlaps, after a change to
    /// how far it spills (selected, or something burning on it).
    ///
    /// port: OBJECT.CPP ObjectClass::Mark (MARK_OVERLAP_DOWN), for an object
    /// in the ground layer
    pub(crate) fn mark_overlap_down(&mut self, object: ObjectRef) {
        let down = match object {
            ObjectRef::Building(i) => !self.buildings[i].is_in_limbo,
            ObjectRef::Unit(i) => !self.units[i].is_in_limbo && self.units[i].foot.is_down,
            // (A soldier in limbo is never down.)
            ObjectRef::Infantry(i) => self.infantry[i].foot.is_down,
            ObjectRef::Aircraft(i) => {
                let a = &self.aircraft[i];
                !a.is_in_limbo && a.foot.is_down && a.altitude == 0
            }
            _ => false,
        };
        if down {
            self.overlap_down(object);
        }
    }

    /// The cells an object spills into when drawn, as offsets from its own
    /// cell: a building's are fixed; a vehicle's and soldier's follow where
    /// it is within its cell and how big it is drawn (bigger when selected
    /// by the player, firing, big, or with fire or smoke on it); a
    /// helicopter's, all round and the three rows above it while flying.
    /// Trees, animations and bullets have nothing to reveal.
    ///
    /// port: BDATA.CPP BuildingTypeClass::Overlap_List, UNIT.CPP
    /// UnitClass::Overlap_List, INFANTRY.CPP InfantryClass::Overlap_List,
    /// AIRCRAFT.CPP AircraftClass::Overlap_List, AADATA.CPP
    /// AircraftTypeClass::Overlap_List
    fn overlap_list(&self, object: ObjectRef) -> Vec<i16> {
        let selected = self.selection.contains(&object);
        match object {
            ObjectRef::Building(i) => self.buildings[i].class().overlap.to_vec(),
            ObjectRef::Unit(i) => {
                let unit = &self.units[i];
                let class = unit.class();
                if class.name == "BOAT" {
                    return vec![-3, -2, 2, 3];
                }
                let mut size = ICON_PIXEL_W;
                if selected || unit.is_firing {
                    size += 24;
                }
                if selected || class.is_gigundo || self.has_anim_attached(object) {
                    size = ICON_PIXEL_W * 2;
                }
                // Without its own cell, which it occupies.
                coord_spillage_list(unit.coord, size)[1..].to_vec()
            }
            ObjectRef::Infantry(i) => {
                let soldier = &self.infantry[i];
                let big = soldier.doing.is_some_and(|d| d > td_data::DO_WALK);
                let size = 24 + if big || selected { 12 } else { 0 };
                coord_spillage_list(soldier.coord, size)
            }
            ObjectRef::Aircraft(i) if self.aircraft[i].altitude != 0 => {
                vec![
                    -(W - 1),
                    -W,
                    -(W + 1),
                    -1,
                    0,
                    1,
                    W - 1,
                    W,
                    W + 1,
                    -(W * 2 - 1),
                    -(W * 2),
                    -(W * 2 + 1),
                    -(W * 3 - 1),
                    -(W * 3),
                    -(W * 3 + 1),
                ]
            }
            ObjectRef::Aircraft(_) => {
                vec![-(W - 1), -W, -(W + 1), -1, 1, W - 1, W, W + 1]
            }
            ObjectRef::Terrain(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => Vec::new(),
        }
    }

    /// Adds an object to the front of a cell's list. An object put into a cell the
    /// player can see is revealed to them.
    ///
    /// port: CELL.CPP CellClass::Occupy_Down
    fn occupy_down(&mut self, cell: CellNumber, object: ObjectRef) {
        if self.occupiers(cell).any(|o| o == object) {
            return;
        }
        let c = usize::from(cell);
        self.set_next(object, self.cells[c].occupier);
        self.cells[c].occupier = Some(object);
        let player = self.scenario.player;
        if self.cells[c].is_visible(player) {
            self.revealed(object, player);
        }
        match object {
            ObjectRef::Building(_) => self.cells[c].building = true,
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => self.cells[c].vehicle = true,
            ObjectRef::Terrain(_) => self.cells[c].has_terrain = true,
            ObjectRef::Infantry(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {}
        }
    }

    /// Takes an object out of the cells it covers.
    ///
    /// port: MAP.CPP MapClass::Pick_Up
    pub(crate) fn pick_up(&mut self, object: ObjectRef) {
        let origin = i32::from(coord_cell(self.coord_of(object)));
        for &offset in self.occupy_list(object) {
            let n = origin + i32::from(offset);
            if (0..MAP_CELL_TOTAL as i32).contains(&n) {
                self.occupy_up(n as CellNumber, object);
                self.cells[n as usize].recalc_attributes();
            }
        }
    }

    /// Removes an object from a cell's list.
    ///
    /// port: CELL.CPP CellClass::Occupy_Up
    fn occupy_up(&mut self, cell: CellNumber, object: ObjectRef) {
        let c = usize::from(cell);
        if self.cells[c].occupier == Some(object) {
            self.cells[c].occupier = self.next_of(object);
            self.set_next(object, None);
        } else {
            let mut cursor = self.cells[c].occupier;
            while let Some(o) = cursor {
                let next = self.next_of(o);
                if next == Some(object) {
                    let after = self.next_of(object);
                    self.set_next(o, after);
                    self.set_next(object, None);
                    break;
                }
                cursor = next;
            }
        }
        match object {
            ObjectRef::Building(_) => self.cells[c].building = false,
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => self.cells[c].vehicle = false,
            ObjectRef::Terrain(_) => self.cells[c].has_terrain = false,
            ObjectRef::Infantry(_) | ObjectRef::Anim(_) | ObjectRef::Bullet(_) => {}
        }
    }

    /// The vehicle, soldier, building or aircraft in a cell whose centre is
    /// nearest the cell's top-left corner.
    ///
    /// port: CELL.CPP CellClass::Cell_Techno (with no click position)
    pub fn cell_techno(&self, cell: CellNumber) -> Option<ObjectRef> {
        let mut closest = None;
        let mut closest_distance = 0;
        for object in self.occupiers(cell) {
            if let ObjectRef::Terrain(_) = object {
                continue;
            }
            let d = distance(self.center_coord_of(object) & 0x00FF_00FF, 0);
            if closest.is_none() || d < closest_distance {
                closest = Some(object);
                closest_distance = d;
            }
        }
        closest
    }

    /// Tells an object that a house has found it. The first time the player finds
    /// one of their own, it looks around; a building revealed to its own house
    /// opens for business, which gives a helipad its aircraft, and has its
    /// house work out again what it can build. Returns whether this was news.
    ///
    /// The player finding another house's object springs the object's
    /// "discovered" trigger and marks its house discovered.
    ///
    /// Not ported: a computer house's ambushers turning to hunt.
    ///
    /// port: TECHNO.CPP TechnoClass::Revealed (single player), BUILDING.CPP
    /// BuildingClass::Revealed
    pub(crate) fn revealed(&mut self, object: ObjectRef, house: House) -> bool {
        let Some(owner) = self.owner_of(object) else {
            // ObjectClass::Revealed: nothing more to a tree.
            return true;
        };
        if self.discovered_by(object) & house.bit() != 0 {
            return false;
        }
        // Only the player is recorded as having discovered something (a
        // computer house's `IsDiscoveredByComputer` is never set in single
        // player), so a computer house is told again every time.
        if house == self.scenario.player {
            if owner != house {
                // The player finding someone else's object springs its
                // trigger, and the owner's "house discovered" ones.
                self.spring_object_trigger(object, crate::trigger::Event::Discovered);
                self.houses[owner as usize].is_discovered = true;
                self.set_discovered(object, house);
            } else {
                self.set_discovered(object, house);
                self.look(object, false);
            }
        }
        if let ObjectRef::Building(id) = object {
            // Outside the scenario's loading, the owner notes its newest
            // building.
            if self.scenario_init == 0 {
                self.houses[owner as usize].just_built = Some(self.buildings[id].btype);
            }
            self.houses[owner as usize].is_recalc_needed = true;
            // One going up opens once it is up.
            let b = &self.buildings[id];
            if b.radio.is_none()
                && house == owner
                && b.missions.current != Some(crate::mission::Mission::Construction)
            {
                self.grand_opening(id, false);
            }
        }
        true
    }

    /// Maps the cells around an object that belongs to a person. An
    /// `incremental` look (a soldier stepping into a new cell) only maps the
    /// sight circle's rim.
    ///
    /// Aircraft don't look in the original (their sight is 0); with the
    /// aircraft sight extra, they do, as far as
    /// [`AIRCRAFT_SIGHT`](crate::fog::AIRCRAFT_SIGHT).
    ///
    /// port: UNIT.CPP UnitClass::Look, INFANTRY.CPP InfantryClass::Look,
    /// BUILDING.CPP BuildingClass::Look (trees don't look)
    pub(crate) fn look(&mut self, object: ObjectRef, incremental: bool) {
        let (house, cell, range) = match object {
            ObjectRef::Unit(i) => {
                let u = &self.units[i];
                (
                    u.house,
                    u.cell(),
                    self.mapping_sight(object, u.class().sight_range),
                )
            }
            ObjectRef::Infantry(i) => {
                let s = &self.infantry[i];
                (
                    s.house,
                    s.cell(),
                    self.mapping_sight(object, s.class().sight_range),
                )
            }
            ObjectRef::Building(i) => {
                let b = &self.buildings[i];
                let range = self.mapping_sight(object, b.class().sight_range);
                if range == 0 {
                    return;
                }
                // Buildings look whoever owns them; only the player's ever do.
                self.sight_from(b.house, coord_cell(b.center_coord()), range, false);
                return;
            }
            ObjectRef::Aircraft(i) if let Some(kind) = self.drone_kind(object) => {
                let a = &self.aircraft[i];
                (a.house, a.cell(), kind.sight())
            }
            ObjectRef::Aircraft(i) if self.rules.aircraft_sight => {
                let a = &self.aircraft[i];
                (a.house, a.cell(), crate::fog::AIRCRAFT_SIGHT)
            }
            ObjectRef::Terrain(_)
            | ObjectRef::Aircraft(_)
            | ObjectRef::Anim(_)
            | ObjectRef::Bullet(_) => return,
        };
        if self.is_human(house) && range > 0 {
            self.sight_from(house, cell, range, incremental);
        }
    }

    /// Maps every cell within `range` of `cell` for `house`. An incremental look
    /// only maps the outer two rings, for an object that moved one cell.
    ///
    /// port: MAP.CPP MapClass::Sight_From (with the DLL's ShareAllyVisibility on)
    pub(crate) fn sight_from(
        &mut self,
        house: House,
        cell: CellNumber,
        range: u8,
        incremental: bool,
    ) {
        if !self.bounds.contains(i32::from(cell)) {
            return;
        }
        let range = usize::from(range);
        if range == 0 || range > 10 {
            return;
        }
        let x = i32::from(cell & 0x3F);
        let mut start = 0;
        let mut count = RADIUS_COUNT[range];
        if incremental && range > 1 {
            start = RADIUS_COUNT[range - 2];
            count -= start;
        }
        for &offset in &RADIUS_OFFSET[start..start + count] {
            let n = i32::from(cell) + i32::from(offset);
            if !(0..MAP_CELL_TOTAL as i32).contains(&n) {
                continue;
            }
            let n = n as CellNumber;
            if (i32::from(n & 0x3F) - x).abs() > range as i32 {
                continue;
            }
            if cell_distance(n, cell) > range as i32 {
                continue;
            }
            self.map_cell(n, house, true);
        }
    }

    /// Maps one cell for a house: it becomes mapped and visible, the unmapped
    /// cells around it either get mapped too (when every side is mapped) or show
    /// a shroud edge, and the object in it is revealed. Returns whether the cell
    /// was new.
    ///
    /// With ShareAllyVisibility on, `and_for_allies` also maps the cell for every
    /// allied house, but only human houses map cells, and there is one of those.
    ///
    /// port: DISPLAY.CPP DisplayClass::Map_Cell, RADAR.CPP RadarClass::Map_Cell
    pub(crate) fn map_cell(
        &mut self,
        cell: CellNumber,
        house: House,
        and_for_allies: bool,
    ) -> bool {
        if usize::from(cell) >= MAP_CELL_TOTAL {
            return false;
        }
        if !self.is_human(house) && !and_for_allies {
            return false;
        }
        let c = usize::from(cell);
        if self.cells[c].is_mapped(house) {
            return false;
        }
        self.cells[c].mapped |= house.bit();
        self.cells[c].visible |= house.bit();

        let x = i32::from(cell & 0x3F);
        for offset in ADJACENT_CELL {
            let n = i32::from(cell) + i32::from(offset);
            if !(0..MAP_CELL_TOTAL as i32).contains(&n) {
                continue;
            }
            let n = n as CellNumber;
            if (i32::from(n & 0x3F) - x).abs() > 1 {
                continue;
            }
            if !self.cells[usize::from(n)].is_mapped(house) {
                match self.cell_shadow(n, house) {
                    -1 => {
                        self.map_cell(n, house, false);
                    }
                    -2 => {}
                    _ => self.cells[usize::from(n)].visible |= house.bit(),
                }
            }
        }
        if let Some(techno) = self.cell_techno(cell) {
            self.revealed(techno, house);
        }
        true
    }

    /// Which shroud-edge piece an unmapped cell shows, from which of its
    /// neighbours are mapped: 0-7 for edges, 8-11 for corners, -1 when it should be
    /// mapped itself (surrounded) and -2 for none (or off the map's inner area).
    ///
    /// port: DISPLAY.CPP DisplayClass::Cell_Shadow
    pub fn cell_shadow(&self, cell: CellNumber, house: House) -> i8 {
        const CARD_SHADOW: [i8; 16] = [-2, 0, 1, 2, 3, -1, 4, -1, 5, 6, -1, -1, 7, -1, -1, -1];
        const DIAG_SHADOW: [i8; 16] =
            [-2, 8, 9, -1, 10, -1, -1, -1, 11, -1, -1, -1, -1, -1, -1, -1];
        let (x, y) = (cell & 0x3F, cell >> 6);
        if x.wrapping_sub(1) >= MAP_CELL_W - 2 || y.wrapping_sub(1) >= MAP_CELL_W - 2 {
            return -2;
        }
        let mapped = |offset: i16| {
            self.cells[(i32::from(cell) + i32::from(offset)) as usize].is_mapped(house)
        };
        if mapped(0) {
            return -1;
        }
        let bits = |n: i16, e: i16, s: i16, w: i16| {
            usize::from(mapped(w)) << 3
                | usize::from(mapped(s)) << 2
                | usize::from(mapped(e)) << 1
                | usize::from(mapped(n))
        };
        let value = CARD_SHADOW[bits(-W, 1, W, -1)];
        if value != -2 {
            return value;
        }
        DIAG_SHADOW[bits(-(W - 1), W + 1, W - 1, -(W + 1))]
    }

    /// A building's opening: it starts using power and storing Tiberium. A
    /// refinery built during the game comes with a free harvester, by its
    /// south-west corner or (if that's taken) the nearest clear cell, and the
    /// money back if there's nowhere. A helipad comes with an aircraft parked
    /// on it, an Orca for GDI and an attack helicopter for anyone else; but
    /// not one `captured`. The house works out again what it can build.
    ///
    /// port: BUILDING.CPP BuildingClass::Grand_Opening
    pub(crate) fn grand_opening(&mut self, building: usize, captured: bool) {
        let b = &self.buildings[building];
        self.drain[b.house as usize] += i32::from(b.class().drain);
        let (house, capacity) = (b.house, i32::from(b.class().capacity));
        self.adjust_capacity(house, capacity, false);
        self.houses[house as usize].is_recalc_needed = true;
        let b = &self.buildings[building];
        // (The player's gets one too: one built cost more than its raw cost,
        // and one there from the start cost nothing.)
        if b.class().name == "PROC" && self.scenario_init == 0 && !captured {
            let center = i32::from(coord_cell(b.center_coord()));
            let cell = (center + crate::map::Facing::SW.cell_offset()) as CellNumber;
            let harv = td_data::UnitType::from_name("HARV").expect("the harvester exists");
            let Some(u) = self.create_unit(harv, house) else {
                self.credits[house as usize] += i32::from(harv.cost);
                return;
            };
            const DIR_SW: crate::dir::Dir = 160;
            if !self.unit_unlimbo(u, crate::coord::cell_coord(cell), DIR_SW, false) {
                let cell = self.techno_nearby_location(ObjectRef::Building(building));
                if !self.unit_unlimbo(u, crate::coord::cell_coord(cell), DIR_SW, false) {
                    self.credits[house as usize] += i32::from(harv.cost);
                    self.delete_unit(u);
                }
            }
        }
        let b = &self.buildings[building];
        if b.class().name != "HPAD" || captured {
            return;
        }
        let house = b.house;
        let name = if self.act_like(house) == House::Good {
            "ORCA"
        } else {
            "HELI"
        };
        let class = AircraftType::from_name(name).expect("ORCA and HELI exist");
        self.scenario_init += 1;
        // `new AircraftClass`: a heap slot, then the constructor's lemon roll.
        if let Ok(id) = self.aircraft.alloc(Aircraft::new(class, house, self.frame)) {
            self.aircraft[id].is_a_lemon = self.roll_lemon(house);
            self.aircraft[id].altitude = 0;
            let dock = self.docking_coord(building);
            let dir = self.aircraft[id].pose_dir();
            self.aircraft_unlimbo(id, dock, dir);
            let object = ObjectRef::Aircraft(id);
            self.assign_mission(object, Mission::Guard);
            self.transmit(object, Radio::Hello, Some(ObjectRef::Building(building)));
            self.transmit(ObjectRef::Building(building), Radio::Tether, None);
        }
        self.scenario_init -= 1;
    }
}

/// Pixels across a cell.
const ICON_PIXEL_W: i32 = 24;

/// Leptons for each pixel offset across a cell.
///
/// port: CONST.CPP Pixel2Lepton
const PIXEL2LEPTON: [i32; 24] = [
    0x00, 0x0B, 0x15, 0x20, 0x2B, 0x35, 0x40, 0x4B, 0x55, 0x60, 0x6B, 0x75, 0x80, 0x8B, 0x95, 0xA0,
    0xAB, 0xB5, 0xC0, 0xCB, 0xD5, 0xE0, 0xEB, 0xF5,
];

/// The cells something `maxsize` pixels across at `coord` spills into, as
/// offsets from its cell, its own first. Up to a cell across, it spills
/// towards whichever sides it is off centre; up to two, into the sides and
/// corners it reaches; anything bigger, the 5x5 cells round it.
///
/// port: COORD.CPP Coord_Spillage_List
pub fn coord_spillage_list(coord: Coordinate, maxsize: i32) -> Vec<i16> {
    if maxsize > ICON_PIXEL_W * 2 {
        let mut list = Vec::with_capacity(25);
        for row in -2..=2 {
            for col in -2..=2 {
                list.push(row * W + col);
            }
        }
        return list;
    }
    let xl = i32::from(coord_x(coord)) & 0xFF;
    let yl = i32::from(coord_y(coord)) & 0xFF;
    if maxsize > ICON_PIXEL_W {
        let half = maxsize.min(ICON_PIXEL_W * 2) / 2;
        let x = fixed_to_cardinal(ICON_PIXEL_W as u32, xl as u32) as i32;
        let y = fixed_to_cardinal(ICON_PIXEL_W as u32, yl as u32) as i32;
        let (left, right) = (x - half < 0, x + half >= ICON_PIXEL_W);
        let (top, bottom) = (y - half < 0, y + half >= ICON_PIXEL_W);
        let mut list = vec![0];
        if left {
            list.push(-1);
        }
        if right {
            list.push(1);
        }
        if top {
            list.push(-W);
        }
        if bottom {
            list.push(W);
        }
        if left && top {
            list.push(-(W + 1));
        }
        if right && bottom {
            list.push(W + 1);
        }
        if left && bottom {
            list.push(W - 1);
        }
        if right && top {
            list.push(-(W - 1));
        }
        return list;
    }
    let posval = PIXEL2LEPTON[((ICON_PIXEL_W - maxsize) / 2) as usize];
    let (x, y) = (xl - 0x80, yl - 0x80);
    let south = y > posval;
    let north = y < -posval;
    let east = x > posval;
    let west = x < -posval;
    match (north, south, east, west) {
        (true, _, false, false) => vec![0, -W],
        (true, _, true, _) => vec![0, -W, 1, -(W - 1)],
        (false, false, true, _) => vec![0, 1],
        (_, true, true, _) => vec![0, 1, W, W + 1],
        (_, true, false, false) => vec![0, W],
        (_, true, false, true) => vec![0, -1, W, W - 1],
        (false, false, false, true) => vec![0, -1],
        (true, _, false, true) => vec![0, -1, -W, -(W + 1)],
        (false, false, false, false) => vec![0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::coord::coord_add;
    use td_data::Theater;
    use td_formats::Profile;

    #[test]
    fn spillage_follows_position_and_size() {
        use crate::coord::xy_coord;
        // A cell's size: only off-centre sides.
        assert_eq!(coord_spillage_list(xy_coord(0x80, 0x80), 24), [0]);
        assert_eq!(coord_spillage_list(xy_coord(0x81, 0x80), 24), [0, 1]);
        assert_eq!(
            coord_spillage_list(xy_coord(0x40, 0x40), 24),
            [0, -1, -W, -(W + 1)]
        );
        assert_eq!(
            coord_spillage_list(xy_coord(0xC0, 0x40), 24),
            [0, -W, 1, -(W - 1)]
        );
        // A soldier firing (36 pixels) near the west edge: 3 pixels in, it
        // reaches west but not east, and both ways up and down.
        assert_eq!(
            coord_spillage_list(xy_coord(0x20, 0x80), 36),
            [0, -1, -W, W, -(W + 1), W - 1]
        );
        // Two cells' size: all round.
        assert_eq!(
            coord_spillage_list(xy_coord(0x80, 0x80), 48),
            [0, -1, 1, -W, W, -(W + 1), W + 1, W - 1, -(W - 1)]
        );
        assert_eq!(coord_spillage_list(0, 49).len(), 25);
    }

    #[test]
    fn each_radius_ring_lies_at_its_distance() {
        let centre: CellNumber = 32 * 64 + 32;
        for range in 0..RADIUS_COUNT.len() {
            let start = if range == 0 {
                0
            } else {
                RADIUS_COUNT[range - 1]
            };
            for &offset in &RADIUS_OFFSET[start..RADIUS_COUNT[range]] {
                let cell = (i32::from(centre) + i32::from(offset)) as CellNumber;
                assert_eq!(cell_distance(cell, centre), range as i32, "offset {offset}");
            }
        }
    }

    #[test]
    fn sight_maps_a_disc_with_a_shroud_edge() {
        let ini = Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let mut world = World::for_scenario("SCG01EA", &ini, Theater::Temperate);
        let centre = 32 * 64 + 32;
        world.sight_from(House::Good, centre, 2, false);
        let mapped: Vec<_> = (0..MAP_CELL_TOTAL as CellNumber)
            .filter(|&c| world.cells[usize::from(c)].is_mapped(House::Good))
            .collect();
        assert_eq!(mapped.len(), RADIUS_COUNT[2]);
        assert!(mapped.iter().all(|&c| cell_distance(c, centre) <= 2));
        // Straight above the disc: the edge piece for "mapped to the south",
        // visible but not mapped.
        let above = centre - 3 * 64;
        assert_eq!(world.cell_shadow(above, House::Good), 3);
        assert!(world.cells[usize::from(above)].is_visible(House::Good));
        assert!(!world.cells[usize::from(centre)].is_mapped(House::Bad));
    }

    #[test]
    fn computer_helipads_get_their_aircraft_and_the_players_stay_hidden() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[STRUCTURES]\r\n\
              0=BadGuy,HPAD,256,1000,0,None\r\n1=GoodGuy,HPAD,256,1500,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG01EA", &ini, Theater::Temperate);
        crate::building::read_ini(&ini, &mut world);
        assert_eq!(world.aircraft.len(), 1);
        let heli = &world.aircraft[0];
        assert_eq!((heli.class().name, heli.house), ("HELI", House::Bad));
        assert_eq!(heli.coord, coord_add(world.buildings[0].coord, 0x00C0_0100));
        assert_eq!(world.buildings[0].radio, Some(ObjectRef::Aircraft(0)));
        // Two buildings, one lemon roll each, and the helicopter's.
        assert_eq!(world.rand.calls(), 3);
    }
}
