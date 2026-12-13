//! Combat: picking something to attack, whether it is in range, firing at it,
//! and the damage a hit does.
//!
//! Ported so far for soldiers: choosing a target (`Greatest_Threat`), firing
//! (`Can_Fire`, `Fire_At`), damage (`Explosion_Damage`, `Take_Damage`) and the
//! bookkeeping when something dies (`Record_The_Kill`, and every reference
//! to it being dropped). Vehicles, buildings and aircraft can be hit, but don't
//! pick targets or fire yet, and dying doesn't destroy them yet.
//!
//! Not ported yet: the house statistics only multiplayer reads (units
//! killed, who last hurt a house), teams told of damage, radio contact, cloaking, and the computer's choice of enemy
//! house (which only the multiplayer AI makes).
//!
//! port: TECHNO.CPP TechnoClass (targeting, firing, damage), COMBAT.CPP,
//! OBJECT.CPP ObjectClass::Take_Damage and Detach_This_From_All, FOOT.CPP
//! FootClass::Greatest_Threat and Take_Damage

use td_data::{
    AnimTypeInfo, BuildingType, InfantryType, SpeedType, UnitType, WARHEADS, WEAPON_NONE,
    WeaponType,
};

use crate::coord::{
    Coordinate, PIXEL2LEPTON, coord_add, coord_cell, coord_move, direction, distance,
};
use crate::dir::{DIR_E, DIR_N, DIR_W};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, cell_x, cell_y};
use crate::mission::Mission;
use crate::target::Target;
use crate::world::World;

/// What a threat scan looks for (C++ `ThreatType` bits).
pub const THREAT_NORMAL: u16 = 0x0000;
/// Only within weapon range.
pub const THREAT_RANGE: u16 = 0x0001;
/// Only within twice weapon range.
pub const THREAT_AREA: u16 = 0x0002;
pub const THREAT_AIR: u16 = 0x0004;
pub const THREAT_INFANTRY: u16 = 0x0008;
pub const THREAT_VEHICLES: u16 = 0x0010;
pub const THREAT_BUILDINGS: u16 = 0x0020;
/// Only harvesters and Tiberium stores.
pub const THREAT_TIBERIUM: u16 = 0x0040;
/// Hovercraft and gunboats too.
pub const THREAT_BOATS: u16 = 0x0080;
/// Only civilians.
pub const THREAT_CIVILIANS: u16 = 0x0100;
/// Only buildings that can be captured.
pub const THREAT_CAPTURE: u16 = 0x0200;
pub const THREAT_GROUND: u16 = THREAT_VEHICLES | THREAT_BUILDINGS | THREAT_INFANTRY;

/// The object kinds a scan accepts, one bit each (C++ `1 << RTTI_*`).
pub(crate) const MASK_INFANTRY: u32 = 1 << 1;
const MASK_UNIT: u32 = 1 << 2;
const MASK_AIRCRAFT: u32 = 1 << 3;
const MASK_BUILDING: u32 = 1 << 4;

/// C++ `WEAPON_RIFLE`, the sniper rifle; `WEAPON_NIKE`, the SAM site's missile.
const WEAPON_RIFLE: i8 = 0;
pub(crate) const WEAPON_NIKE: i8 = 21;
/// The flame, chemical spray and machine-gun muzzle animations, which come in
/// eight directions (C++ `ANIM_GUN_N`, `ANIM_CHEM_N`, `ANIM_FLAME_N`).
const ANIM_GUN_N: i8 = 50;
const ANIM_CHEM_N: i8 = 22;
const ANIM_FLAME_N: i8 = 14;
/// WarheadType numbers.
pub const WARHEAD_SA: u8 = 0;
pub const WARHEAD_HE: u8 = 1;
pub const WARHEAD_AP: u8 = 2;
pub const WARHEAD_FIRE: u8 = 3;
pub const WARHEAD_LASER: u8 = 4;
pub const WARHEAD_PB: u8 = 5;
pub const WARHEAD_FIST: u8 = 6;
pub const WARHEAD_FOOT: u8 = 7;
pub const WARHEAD_HOLLOW_POINT: u8 = 8;
pub const WARHEAD_SPORE: u8 = 9;
pub const WARHEAD_HEADBUTT: u8 = 10;
pub const WARHEAD_FEEDME: u8 = 11;
/// BulletType numbers: the flame and the laser.
const BULLET_FLAME: u8 = 8;
const BULLET_LASER: u8 = 12;
/// C++ `SMUDGE_SCORCH1`.
pub(crate) const SMUDGE_SCORCH1: i8 = 6;

/// A soldier's, vehicle's, building's or aircraft's weapon state (C++
/// TechnoClass and CrewClass members).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Arms {
    /// Ticks until it can fire again (C++ `Arm`).
    pub arm: i32,
    /// Shots left; -1 for unlimited (C++ `Ammo`).
    pub ammo: i32,
    /// Kills made (C++ `Kills`).
    pub kills: i32,
    /// The next shot is a two-shooter's second, after which it reloads (C++
    /// `IsSecondShot`). Always true for everything else.
    pub is_second_shot: bool,
    /// Was hit by an enemy (C++ `IsTickedOff`).
    pub is_ticked_off: bool,
    /// Just fired a shell, and is drawn recoiling (C++ `IsInRecoilState`).
    pub is_in_recoil_state: bool,
}

impl Arms {
    /// Loaded with `ammo` shots.
    ///
    /// port: TECHNO.CPP TechnoClass::TechnoClass, and the IsSecondShot set up
    /// in each class's constructor
    pub fn new(ammo: i16, is_two_shooter: bool) -> Self {
        Self {
            arm: 0,
            ammo: i32::from(ammo),
            kills: 0,
            is_second_shot: !is_two_shooter,
            is_ticked_off: false,
            is_in_recoil_state: false,
        }
    }
}

/// How badly a hit hurt (C++ `ResultType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DamageResult {
    None,
    Light,
    /// Dropped below half strength.
    Half,
    /// Down to 1.
    Major,
    Destroyed,
}

/// Why something can't fire (C++ `FireErrorType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FireError {
    Ok,
    Ammo,
    Facing,
    Rearm,
    Rotating,
    Illegal,
    Cant,
    Moving,
    Range,
    Cloaked,
    Busy,
}

/// Damage after armor, and after the distance from the blast (halved for each
/// step of `SpreadFactor` leptons, or so).
///
/// port: COMBAT.CPP Modify_Damage
pub fn modify_damage(damage: i32, warhead: u8, armor: usize, distance: i32) -> i32 {
    if damage == 0 {
        return 0;
    }
    let whead = &WARHEADS[usize::from(warhead)];
    let mut damage =
        crate::fixed::fixed_to_cardinal(damage as u32, u32::from(whead.modifier[armor])) as i32;
    if damage != 0 {
        // (The spore's 255 shifts by 31, as on x86.)
        let distance = (distance >> (whead.spread_factor & 31)).clamp(0, 16);
        damage >>= distance;
    }
    damage
}

impl World {
    /// The object's weapon state, for those that have one.
    pub(crate) fn arms(&self, object: ObjectRef) -> Option<&Arms> {
        match object {
            ObjectRef::Infantry(i) => Some(&self.infantry[i].arms),
            ObjectRef::Unit(i) => Some(&self.units[i].arms),
            ObjectRef::Building(i) => Some(&self.buildings[i].arms),
            ObjectRef::Aircraft(i) => Some(&self.aircraft[i].arms),
            _ => None,
        }
    }

    pub(crate) fn arms_mut(&mut self, object: ObjectRef) -> Option<&mut Arms> {
        match object {
            ObjectRef::Infantry(i) => Some(&mut self.infantry[i].arms),
            ObjectRef::Unit(i) => Some(&mut self.units[i].arms),
            ObjectRef::Building(i) => Some(&mut self.buildings[i].arms),
            ObjectRef::Aircraft(i) => Some(&mut self.aircraft[i].arms),
            _ => None,
        }
    }

    /// Whether the object is a soldier, vehicle, building or aircraft (C++
    /// `Is_Techno`).
    pub(crate) fn is_techno(object: ObjectRef) -> bool {
        matches!(
            object,
            ObjectRef::Infantry(_)
                | ObjectRef::Unit(_)
                | ObjectRef::Building(_)
                | ObjectRef::Aircraft(_)
        )
    }

    /// The object's primary and secondary weapon numbers.
    pub(crate) fn weapons_of(&self, object: ObjectRef) -> (i8, i8) {
        match object {
            ObjectRef::Infantry(i) => {
                let c = self.infantry[i].class();
                (c.primary, c.secondary)
            }
            ObjectRef::Unit(i) => {
                let c = self.units[i].class();
                (c.primary, c.secondary)
            }
            ObjectRef::Building(i) => {
                let c = self.buildings[i].class();
                (c.primary, c.secondary)
            }
            ObjectRef::Aircraft(i) => {
                let c = self.aircraft[i].class();
                (c.primary, c.secondary)
            }
            _ => (WEAPON_NONE, WEAPON_NONE),
        }
    }

    /// The primary (`which` 0) or secondary weapon, if it has one.
    pub(crate) fn weapon(&self, object: ObjectRef, which: i32) -> Option<&'static WeaponType> {
        // Not in the original: with long guns, a rocket soldier's depends on
        // his target and on how he stands (see `rocket`).
        if let ObjectRef::Infantry(i) = object
            && which == 0
            && self.is_rocketeer(object)
        {
            return WeaponType::get(self.rocketeer_weapon(i));
        }
        let (primary, secondary) = self.weapons_of(object);
        WeaponType::get(if which == 0 { primary } else { secondary })
    }

    /// How far a weapon reaches. The SAM site's missiles reach twice as far in
    /// a campaign.
    ///
    /// port: TECHNO.CPP TechnoClass::Weapon_Range
    ///
    /// Not in the original: with long sight, one of the computer's side that
    /// can't see in the dark as far as it fires goes by what it sees.
    pub(crate) fn weapon_range(&self, object: ObjectRef, which: i32) -> i32 {
        self.range_in_the_dark(object, self.full_range(object, which))
    }

    /// The range to fire at something from: the weapon's own, if its side
    /// sees the target.
    fn range_to(&self, object: ObjectRef, target: ObjectRef, which: i32) -> i32 {
        if self.is_foe_in_the_dark(object) && self.foe_knows(target) {
            self.full_range(object, which)
        } else {
            self.weapon_range(object, which)
        }
    }

    pub(crate) fn full_range(&self, object: ObjectRef, which: i32) -> i32 {
        if let ObjectRef::Infantry(i) = object
            && which == 0
            && self.is_rocketeer(object)
        {
            return self.rocketeer_reach(i);
        }
        let (primary, secondary) = self.weapons_of(object);
        let weapon = if which == 0 { primary } else { secondary };
        match WeaponType::get(weapon) {
            Some(w) if weapon == WEAPON_NIKE => w.range * 2,
            Some(w) => self.reach_of(object, w),
            None => 0,
        }
    }

    /// How far a threat scan reaches: weapon range (0, meaning "work it out"),
    /// twice the longer weapon range up to 10 cells (1), or anywhere (-1).
    /// An aircraft looks 20 cells out, or 40 (1).
    ///
    /// port: TECHNO.CPP TechnoClass::Threat_Range, AIRCRAFT.CPP
    /// AircraftClass::Threat_Range
    pub(crate) fn threat_range(&self, object: ObjectRef, control: i32) -> i32 {
        if matches!(object, ObjectRef::Aircraft(_)) {
            return match control {
                -1 => -1,
                1 => 40 * 256,
                _ => 20 * 256,
            };
        }
        match control {
            -1 => -1,
            0 => 0,
            _ => {
                let range = self
                    .weapon_range(object, 0)
                    .max(self.weapon_range(object, 1));
                (range * 2).clamp(0, 0x0A00)
            }
        }
    }

    /// Where a vehicle's barrel starts, and how far it reaches out along the
    /// way the gun faces: the turret sits a little north of the centre on
    /// some, ahead of it on the gunboat.
    ///
    /// port: TURRET.CPP TurretClass::Fire_Data
    fn turret_fire_data(&self, id: usize, which: i32) -> (Coordinate, i32) {
        let unit = &self.units[id];
        let class = unit.class();
        let coord = unit.coord;
        match class.name {
            "BOAT" => (
                coord_move(
                    coord,
                    unit.facing.current,
                    u16::from(PIXEL2LEPTON[class.turret_offset as usize]),
                ),
                0x0060,
            ),
            "ARTY" => (coord_move(coord, DIR_N, 0x0040), 0x0060),
            "FTNK" => (coord, 0x30),
            "HTNK" => (
                coord_move(coord, DIR_N, 0x0040),
                if which == 0 { 0x00C0 } else { 0x0008 },
            ),
            "LTNK" => (coord_move(coord, DIR_N, 0x0020), 0x00C0),
            "MTNK" => (coord_move(coord, DIR_N, 0x0030), 0x00C0),
            "APC" | "JEEP" | "BGGY" => (coord_move(coord, DIR_N, 0x0030), 0x0030),
            // Not in the original: where the art's barrels end.
            "ABRAMS" => (
                coord_move(coord, DIR_N, 0x0024),
                if which == 0 { 0x00A8 } else { 0x0054 },
            ),
            "MRAPMG" => (coord_move(coord, DIR_N, 0x0043), 0x0058),
            "MRAPGL" => (coord_move(coord, DIR_N, 0x0043), 0x003E),
            _ => (coord, 0),
        }
    }

    /// Where a vehicle's shots leave from: the end of its barrel, which on the
    /// two-barrelled flame tank and mammoth tank alternates sides.
    ///
    /// port: TURRET.CPP TurretClass::Fire_Coord
    fn turret_fire_coord(&self, id: usize, which: i32) -> Coordinate {
        let unit = &self.units[id];
        let class = unit.class();
        let dir = if class.is_turret_equipped {
            unit.turret_facing.current
        } else {
            unit.facing.current
        };
        let side = if unit.arms.is_second_shot {
            dir.wrapping_add(DIR_E)
        } else {
            dir.wrapping_add(DIR_W)
        };
        let (mut coord, dist) = self.turret_fire_data(id, which);
        match class.name {
            "FTNK" => coord = coord_move(coord, side, 0x20),
            "HTNK" => coord = coord_move(coord, side, if which == 0 { 0x0028 } else { 0x0040 }),
            // The machine gun is on the main gun's right.
            "ABRAMS" if which == 1 => coord = coord_move(coord, dir.wrapping_add(DIR_E), 0x0014),
            _ => {}
        }
        if dist != 0 {
            coord = coord_move(coord, dir, dist as u16);
        }
        coord
    }

    /// Where the object's weapon starts and how far its barrel reaches, for
    /// range checks.
    ///
    /// port: TURRET.CPP TurretClass::Fire_Data, OBJECT.CPP
    /// ObjectClass::Fire_Data
    fn fire_data(&self, object: ObjectRef, which: i32) -> (Coordinate, i32) {
        match object {
            ObjectRef::Unit(i) => self.turret_fire_data(i, which),
            ObjectRef::Building(i) => self.building_fire_data(i),
            _ => (self.fire_coord(object, which), 0),
        }
    }

    /// Where a defensive building's gun sits, and how far its barrel reaches
    /// (which counts towards its range).
    ///
    /// port: BUILDING.CPP BuildingClass::Fire_Data
    fn building_fire_data(&self, id: usize) -> (Coordinate, i32) {
        let b = &self.buildings[id];
        let coord = b.center_coord();
        match b.class().name {
            "GTWR" | "ATWR" => (coord_move(coord, DIR_N, 0x0030), 0x0040),
            "OBLI" => (
                coord_move(coord_move(coord, DIR_N, 0x00A8), DIR_W, 0x0018),
                0,
            ),
            "SAM" | "GUN" => (coord_move(coord, DIR_N, 0x0030), 0x0080),
            _ => (coord, 0),
        }
    }

    /// Where a defensive building's shots leave from: the end of a turret's
    /// barrel, a guard tower's gun pointed at its target, the obelisk's tip.
    ///
    /// port: BUILDING.CPP BuildingClass::Fire_Coord
    fn building_fire_coord(&self, id: usize) -> Coordinate {
        let b = &self.buildings[id];
        let coord = b.center_coord();
        match b.class().name {
            "GTWR" | "ATWR" => {
                let coord = coord_move(coord, DIR_N, 0x0030);
                match b.tar_com {
                    Some(t) if self.target_legal(b.tar_com) => {
                        coord_move(coord, direction(coord, self.target_coord(t)), 0x0040)
                    }
                    _ => coord,
                }
            }
            "OBLI" => coord_move(coord_move(coord, DIR_N, 0x00A8), DIR_W, 0x0018),
            "SAM" | "GUN" => coord_move(coord_move(coord, DIR_N, 0x0030), b.facing.current, 0x0080),
            _ => coord,
        }
    }

    /// Where shots leave from: a soldier's gun, a little above its feet (a
    /// flamethrower's from its feet), or a vehicle's barrel.
    ///
    /// port: INFANTRY.CPP InfantryClass::Fire_Coord, TURRET.CPP
    /// TurretClass::Fire_Coord, AIRCRAFT.CPP AircraftClass::Fire_Coord,
    /// OBJECT.CPP ObjectClass::Fire_Coord
    pub(crate) fn fire_coord(&self, object: ObjectRef, which: i32) -> Coordinate {
        match object {
            ObjectRef::Aircraft(i) => self.aircraft_fire_coord(i),
            ObjectRef::Unit(i) => self.turret_fire_coord(i, which),
            ObjectRef::Building(i) => self.building_fire_coord(i),
            ObjectRef::Infantry(i) => {
                let soldier = &self.infantry[i];
                if soldier.class().name == "E4" {
                    soldier.coord
                } else {
                    // XYP_COORD(0, -5).
                    coord_add(soldier.coord, 0xFFCB_0000)
                }
            }
            _ => self.center_coord_of(object),
        }
    }

    /// Whether a target is there to aim at: a cell, or an object that still
    /// exists.
    ///
    /// port: TARGET.CPP Target_Legal
    pub(crate) fn target_legal(&self, target: Option<Target>) -> bool {
        match target {
            None => false,
            Some(Target::Cell(_)) => true,
            Some(Target::Object(object)) => self.exists(object),
        }
    }

    /// Whether the object's slot is in use.
    pub(crate) fn exists(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Terrain(i) => self.terrains.get(i).is_some(),
            ObjectRef::Unit(i) => self.units.get(i).is_some(),
            ObjectRef::Infantry(i) => self.infantry.get(i).is_some(),
            ObjectRef::Building(i) => self.buildings.get(i).is_some(),
            ObjectRef::Aircraft(i) => self.aircraft.get(i).is_some(),
            ObjectRef::Anim(i) => self.anims.get(i).is_some(),
            ObjectRef::Bullet(i) => self.bullets.get(i).is_some(),
        }
    }

    /// The point to aim at on an object: its centre, or for a building, the
    /// middle of the cells it covers.
    ///
    /// port: OBJECT.CPP ObjectClass::Target_Coord, BUILDING.CPP
    /// BuildingClass::Target_Coord, UNIT.CPP UnitClass::Target_Coord,
    /// AIRCRAFT.CPP AircraftClass::Target_Coord
    pub(crate) fn object_target_coord(&self, object: ObjectRef) -> Coordinate {
        let id = match object {
            ObjectRef::Building(id) => id,
            ObjectRef::Aircraft(id) => return self.aircraft[id].target_coord(),
            _ => return self.center_coord_of(object),
        };
        let b = &self.buildings[id];
        let class = b.class();
        let mut offset = crate::building::CENTER_OFFSET[usize::from(class.size)];
        let contains = |cell: i32| class.occupy.iter().any(|&o| i32::from(o) == cell);
        let cell = i32::from(coord_cell(offset));
        if !contains(cell) {
            // South, east, south-east.
            for (adj, add) in [(64, 0x0080_0000), (1, 0x0000_0080), (65, 0x0080_0080)] {
                if contains(cell + adj) {
                    offset = coord_add(offset, add) & 0xFF80_FF80;
                    break;
                }
            }
        }
        coord_add(b.coord, offset)
    }

    /// Leptons from the object's centre to a target, less a building's
    /// average radius.
    ///
    /// port: ABSTRACT.CPP AbstractClass::Distance (TARGET)
    pub(crate) fn distance_to(&self, object: ObjectRef, target: Target) -> i32 {
        let mut dist = distance(self.center_coord_of(object), self.target_coord(target));
        if let Target::Object(ObjectRef::Building(b)) = target {
            let class = self.buildings[b].class();
            dist -= (i32::from(class.width) + i32::from(class.height)) * (0x100 / 4);
            dist = dist.max(0);
        }
        dist
    }

    /// Whether the object is fixed to the map: on it, and not leaving.
    fn is_locked(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].foot.is_locked,
            ObjectRef::Unit(i) => self.units[i].foot.is_locked,
            ObjectRef::Aircraft(i) => self.aircraft[i].foot.is_locked,
            ObjectRef::Building(i) => self
                .bounds
                .contains(i32::from(coord_cell(self.buildings[i].coord))),
            _ => false,
        }
    }

    /// A building's reach bonus: half its average side, in leptons.
    pub(crate) fn building_reach(&self, object: ObjectRef) -> i32 {
        match object {
            ObjectRef::Building(b) => {
                let class = self.buildings[b].class();
                (i32::from(class.width) + i32::from(class.height)) * (0x100 / 4)
            }
            _ => 0,
        }
    }

    /// Whether `target` is within reach of the weapon. Two objects of the same
    /// kind and reach count as in range of each other if either is
    /// (`reciprocal`), so neither stands out of range of the other.
    ///
    /// port: TECHNO.CPP TechnoClass::In_Range (ObjectClass const *)
    pub(crate) fn in_range_object(
        &self,
        object: ObjectRef,
        target: ObjectRef,
        which: i32,
        reciprocal: bool,
    ) -> bool {
        if !self.is_locked(object) {
            return false;
        }
        let range = self.range_to(object, target, which) + self.building_reach(target);
        let (center, reach) = self.fire_data(object, which);
        if (distance(center, self.center_coord_of(target)) - reach).max(0) <= range {
            return true;
        }
        if reciprocal
            && !matches!(object, ObjectRef::Building(_))
            && std::mem::discriminant(&target) == std::mem::discriminant(&object)
            && range == self.weapon_range(target, which)
            && self.in_range_object(target, object, which, false)
        {
            return true;
        }
        false
    }

    /// The same for a target, which may be a cell.
    ///
    /// port: TECHNO.CPP TechnoClass::In_Range (TARGET)
    pub(crate) fn in_range_target(
        &self,
        object: ObjectRef,
        target: Option<Target>,
        which: i32,
        reciprocal: bool,
    ) -> bool {
        if !self.is_locked(object) || !self.target_legal(target) {
            return false;
        }
        let target = target.expect("legal targets exist");
        let mut range = match target {
            Target::Object(o) => self.range_to(object, o, which),
            Target::Cell(_) => self.weapon_range(object, which),
        };
        let building = matches!(target, Target::Object(ObjectRef::Building(_)));
        if let Target::Object(o) = target {
            range += self.building_reach(o);
        }
        let (center, reach) = self.fire_data(object, which);
        if (distance(center, self.target_coord(target)) - reach).max(0) <= range {
            return true;
        }
        if reciprocal
            && !building
            && let Target::Object(other) = target
            && std::mem::discriminant(&other) == std::mem::discriminant(&object)
            && range == self.weapon_range(other, which)
            && self.in_range_target(other, Some(Target::Object(object)), which, false)
        {
            return true;
        }
        false
    }

    /// Whether a spot is within reach.
    ///
    /// port: TECHNO.CPP TechnoClass::In_Range (COORDINATE)
    pub(crate) fn in_range_coord(&self, object: ObjectRef, coord: Coordinate, which: i32) -> bool {
        self.is_locked(object)
            && distance(self.fire_coord(object, which), coord) <= self.weapon_range(object, which)
    }

    /// Kills the object has made.
    fn kills_of(&self, object: ObjectRef) -> i32 {
        self.arms(object).map_or(0, |a| a.kills)
    }

    /// How tempting a target the object is: its risk plus its reward.
    ///
    /// Not ported yet: a loaded transport's cargo, which adds to its value
    /// from build level 9 up.
    ///
    /// port: TECHNO.CPP TechnoClass::Value
    fn value_of(&self, object: ObjectRef) -> i32 {
        if !Self::is_techno(object) {
            return 0;
        }
        self.risk_of(object) + self.reward_of(object)
    }

    /// What its type is worth killing for.
    pub(crate) fn reward_of(&self, object: ObjectRef) -> i32 {
        i32::from(match object {
            ObjectRef::Infantry(i) => self.infantry[i].class().reward,
            ObjectRef::Unit(i) => self.units[i].class().reward,
            ObjectRef::Building(i) => self.buildings[i].class().reward,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().reward,
            _ => 0,
        })
    }

    /// How dangerous the object is: its main weapon's damage times its reach
    /// (in sixteenths of a cell) over its rate of fire, or 0 if unarmed. The
    /// type tables' risk figures are passed to `TechnoTypeClass`'s constructor
    /// but never used; it works this out instead.
    ///
    /// port: TECHNO.CPP TechnoClass::Risk, TechnoTypeClass::TechnoTypeClass
    pub(crate) fn risk_of(&self, object: ObjectRef) -> i32 {
        self.weapon(object, 0).map_or(0, |w| {
            i32::from(w.attack) * (w.range >> 4) / i32::from(w.rof)
        })
    }

    /// Whether the object's type may be picked as a target at all.
    pub(crate) fn is_legal_target(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Infantry(_) => true,
            ObjectRef::Unit(i) => self.units[i].class().is_legal_target,
            ObjectRef::Building(i) => self.buildings[i].class().is_legal_target,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().is_legal_target,
            _ => false,
        }
    }

    /// Whether the object is cloaked from `house`.
    ///
    /// port: TECHNO.CPP TechnoClass::Is_Cloaked
    pub(crate) fn is_cloaked(&self, object: ObjectRef, from: House) -> bool {
        // Only vehicles cloak.
        let cloaked = match object {
            ObjectRef::Unit(i) => self.units[i].cloak == crate::cloak::Cloak::Cloaked,
            _ => false,
        };
        cloaked && !self.is_ally(from, self.owner_of(object))
    }

    /// Scores `object` as a target for `me`, or `None` if it isn't one: an
    /// ally, out of range (`range` 0: weapon range; -1: anywhere), unseen by
    /// the player, not a kind the scan wants, or one the scan rules out. The
    /// score is its value, scaled down with distance.
    ///
    /// port: TECHNO.CPP TechnoClass::Evaluate_Object
    pub(crate) fn evaluate_object(
        &self,
        me: ObjectRef,
        method: u16,
        mask: u32,
        range: i32,
        object: ObjectRef,
    ) -> Option<i32> {
        if matches!(object, ObjectRef::Unit(i) if self.units[i].is_in_limbo)
            || matches!(object, ObjectRef::Aircraft(i) if self.aircraft[i].is_in_limbo)
        {
            return None;
        }
        // Not in the original: a drone is a target of its own kind (see
        // `drone_to_shoot`).
        if self.is_drone(object) {
            return None;
        }
        let house = self.owner_of(me).expect("technos have owners");
        if self.is_ally(house, self.owner_of(object)) {
            return None;
        }
        let dist = distance(self.center_coord_of(me), self.object_target_coord(object));
        if range > 0 && dist > range {
            return None;
        }
        if range == 0
            && !self.in_range_object(me, object, 0, true)
            && !self.in_range_object(me, object, 1, true)
        {
            return None;
        }
        // In a campaign only what the player has seen (or owns) is a target,
        // aircraft aside.
        let player = self.scenario.player;
        let aircraft = matches!(object, ObjectRef::Aircraft(_));
        if self.owner_of(object) != Some(player)
            && self.discovered_by(object) & player.bit() == 0
            && !aircraft
        {
            return None;
        }
        let kind = match object {
            ObjectRef::Infantry(_) => MASK_INFANTRY,
            ObjectRef::Unit(_) => MASK_UNIT,
            ObjectRef::Aircraft(_) => MASK_AIRCRAFT,
            ObjectRef::Building(_) => MASK_BUILDING,
            _ => 0,
        };
        if kind & mask == 0 {
            return None;
        }
        if self.is_cloaked(object, house) {
            return None;
        }
        // Not in the original: with fog of war, nor what it can't see. (The
        // computer's hunters know where to look.)
        let hunting = range < 0 && self.is_foe_in_the_dark(me);
        if !hunting && !self.fog_allows(me, object) {
            return None;
        }
        if !self.is_legal_target(object) {
            return None;
        }
        if let ObjectRef::Infantry(i) = object
            && self.infantry[i].class().name == "DELPHI"
        {
            return None;
        }
        if let (ObjectRef::Aircraft(a), ObjectRef::Building(b)) = (object, me)
            && self.buildings[b].class().name == "SAM"
            && self.aircraft[a].altitude == 0
        {
            return None;
        }
        if method & THREAT_CIVILIANS != 0 && self.owner_of(object) != Some(House::Neutral) {
            return None;
        }
        if method & THREAT_CAPTURE != 0
            && !matches!(object, ObjectRef::Building(b) if self.can_capture(b))
        {
            return None;
        }
        if method & THREAT_BOATS == 0
            && let ObjectRef::Unit(u) = object
            && matches!(
                self.units[u].class().speed,
                SpeedType::Hover | SpeedType::Float
            )
        {
            return None;
        }
        if self.is_human(house)
            && let ObjectRef::Building(b) = object
            && self.buildings[b].class().primary == WEAPON_NONE
        {
            return None;
        }
        debug_assert!(
            method & THREAT_TIBERIUM == 0,
            "Tiberium scans (team missions) aren't ported"
        );

        let rawval = self.value_of(object);
        let mut value = rawval + self.kills_of(object);
        // (A multiplayer computer house triples the value of its chosen enemy;
        // campaign houses never choose one.)
        if range == -1 && value != 0 {
            // A scan of the whole map divides by the distance in cells.
            value = (value * 32000) / ((dist / 0x100) + 1);
        } else {
            let mut modifier = dist;
            let crange = range / 0x100;
            if crange != 0 {
                modifier /= crange;
            }
            if modifier != 0 {
                value /= modifier;
            }
        }
        if rawval != 0 {
            value = value.max(2);
        }
        Some(value)
    }

    /// The first enemy soldier, vehicle, building or aircraft in a cell, and
    /// its score, if it is a target.
    ///
    /// port: TECHNO.CPP TechnoClass::Evaluate_Cell
    fn evaluate_cell(
        &self,
        me: ObjectRef,
        method: u16,
        mask: u32,
        cell: i32,
        range: i32,
    ) -> Option<(ObjectRef, i32)> {
        if cell & 0xF000 != 0 || !self.bounds.contains(cell) {
            return None;
        }
        let house = self.owner_of(me).expect("technos have owners");
        let tentative = self
            .occupiers(cell as CellNumber)
            .find(|&o| Self::is_techno(o) && !self.is_ally(house, self.owner_of(o)))?;
        self.evaluate_object(me, method, mask, range, tentative)
            .map(|value| (tentative, value))
    }

    /// The best target for `me`. Within a range, the scan works out from its
    /// gun in square rings, and settles on what it has found a quarter or half
    /// way out; it keeps the last one found, not the best (the original never
    /// updates its best score there). Otherwise it scores everything on the
    /// map, and picks at random among equal best.
    ///
    /// port: TECHNO.CPP TechnoClass::Greatest_Threat
    pub(crate) fn techno_greatest_threat(&mut self, me: ObjectRef, method: u16) -> Option<Target> {
        let mut mask = 0;
        if method & THREAT_CIVILIANS != 0 {
            mask |= MASK_BUILDING | MASK_INFANTRY | MASK_UNIT;
        }
        if method & THREAT_AIR != 0 {
            mask |= MASK_AIRCRAFT;
        }
        if method & (THREAT_CAPTURE | THREAT_BUILDINGS) != 0 {
            mask |= MASK_BUILDING;
        }
        if method & THREAT_INFANTRY != 0 {
            mask |= MASK_INFANTRY;
        }
        if method & THREAT_VEHICLES != 0 {
            mask |= MASK_UNIT;
        }

        let mut bestobject = None;
        let mut bestval = -1;
        let mut best_objects: Vec<ObjectRef> = Vec::new();
        if method & (THREAT_AREA | THREAT_RANGE) != 0 {
            let range = self.threat_range(me, i32::from(method & THREAT_RANGE == 0));
            // Not in the original: with long guns, the worst threat.
            if self.weighs_threats(me) {
                if method & THREAT_VEHICLES != 0 {
                    mask |= MASK_AIRCRAFT;
                }
                return self
                    .worst_threat(me, method, mask, range)
                    .map(Target::Object);
            }
            let mut crange = range / 0x100;
            if range == 0 {
                crange = self.weapon_range(me, 0).max(self.weapon_range(me, 1)) / 0x100 + 1;
            }
            let cell = coord_cell(self.fire_coord(me, 0));
            if method & THREAT_AIR != 0 {
                for &a in self.aircraft.ids() {
                    let object = ObjectRef::Aircraft(a);
                    if let Some(value) = self.evaluate_object(me, method, mask, range, object)
                        && value > bestval
                    {
                        bestobject = Some(object);
                        bestval = value;
                    }
                }
            }
            if method & THREAT_VEHICLES != 0 {
                mask |= MASK_AIRCRAFT;
            }
            let (cx, cy) = (i32::from(cell_x(cell)), i32::from(cell_y(cell)));
            let b = self.bounds;
            let consider = |x: i32, y: i32, best: &mut Option<ObjectRef>| {
                if let Some((object, value)) =
                    self.evaluate_cell(me, method, mask, y * 64 + x, range)
                    && bestval < value
                {
                    *best = Some(object);
                }
            };
            for radius in 1..crange {
                for x in -radius..=radius {
                    if cx + x < b.x || cx + x >= b.x + b.width {
                        continue;
                    }
                    if cy - radius >= b.y {
                        consider(cx + x, cy - radius, &mut bestobject);
                    }
                    if cy + radius < b.y + b.height {
                        consider(cx + x, cy + radius, &mut bestobject);
                    }
                }
                for y in -(radius - 1)..radius {
                    if cy + y < b.y || cy + y >= b.y + b.height {
                        continue;
                    }
                    if cx - radius >= b.x {
                        consider(cx - radius, cy + y, &mut bestobject);
                    }
                    if cx + radius < b.x + b.width {
                        consider(cx + radius, cy + y, &mut bestobject);
                    }
                }
                if bestobject.is_some() && (radius == crange / 4 || radius == crange / 2) {
                    return bestobject.map(Target::Object);
                }
            }
        } else {
            let consider = |object: ObjectRef,
                            bestobject: &mut Option<ObjectRef>,
                            bestval: &mut i32,
                            best_objects: &mut Vec<ObjectRef>| {
                if let Some(value) = self.evaluate_object(me, method, mask, -1, object) {
                    if value > *bestval {
                        *bestobject = Some(object);
                        *bestval = value;
                        best_objects.clear();
                        best_objects.push(object);
                    } else if value == *bestval && best_objects.len() < 128 {
                        best_objects.push(object);
                    }
                }
            };
            for &a in self.aircraft.ids() {
                consider(
                    ObjectRef::Aircraft(a),
                    &mut bestobject,
                    &mut bestval,
                    &mut best_objects,
                );
            }
            for entry in self.layer.iter() {
                if Self::is_techno(entry.object) {
                    consider(
                        entry.object,
                        &mut bestobject,
                        &mut bestval,
                        &mut best_objects,
                    );
                }
            }
        }
        if bestobject.is_some() && best_objects.len() > 1 {
            let index = self.rand.irandom(0, best_objects.len() as i32 - 1);
            bestobject = Some(best_objects[index as usize]);
        }
        bestobject.map(Target::Object)
    }

    /// Soldiers, vehicles and aircraft look for ground targets, and for
    /// aircraft too with an anti-aircraft weapon. The player's cloaked units
    /// on guard pick nothing (so they stay hidden).
    ///
    /// port: FOOT.CPP FootClass::Greatest_Threat
    fn foot_greatest_threat(&mut self, me: ObjectRef, mut method: u16) -> Option<Target> {
        let house = self.owner_of(me).expect("technos have owners");
        let cloakable = match me {
            ObjectRef::Unit(i) => self.units[i].class().is_cloakable,
            _ => false,
        };
        let mission = self.missions(me).and_then(|m| m.current);
        if self.is_human(house) && cloakable && mission == Some(Mission::Guard) {
            return None;
        }
        if self
            .weapon(me, 0)
            .is_some_and(|w| w.bullet().is_antiaircraft)
            || self
                .weapon(me, 1)
                .is_some_and(|w| w.bullet().is_antiaircraft)
        {
            method |= THREAT_AIR;
        }
        self.techno_greatest_threat(me, method | THREAT_GROUND)
    }

    /// An unarmed soldier picks nothing (except E7), and a sniper only
    /// soldiers and buildings, and nothing while the player's is guarding.
    ///
    /// port: INFANTRY.CPP InfantryClass::Greatest_Threat
    fn infantry_greatest_threat(&mut self, id: usize, mut threat: u16) -> Option<Target> {
        let me = ObjectRef::Infantry(id);
        let soldier = &self.infantry[id];
        let class: &InfantryType = soldier.class();
        if class.is_capture && class.primary == WEAPON_NONE {
            threat |= THREAT_CAPTURE;
        }
        match class.primary {
            WEAPON_NONE => {
                if class.name != "E6" {
                    return None;
                }
            }
            WEAPON_RIFLE => {
                let mission = soldier.missions.current;
                if self.is_human(soldier.house)
                    && matches!(mission, Some(Mission::Guard | Mission::GuardArea))
                {
                    return None;
                }
                return self
                    .techno_greatest_threat(me, threat | THREAT_INFANTRY | THREAT_BUILDINGS);
            }
            primary => {
                if WeaponType::get(primary).is_some_and(|w| w.bullet().is_antiaircraft) {
                    threat |= THREAT_AIR;
                }
            }
        }
        self.foot_greatest_threat(me, threat)
    }

    /// The best target for the object.
    pub(crate) fn greatest_threat(&mut self, object: ObjectRef, threat: u16) -> Option<Target> {
        self.ground_threat(object, threat)
            .or_else(|| self.drone_to_shoot(object))
    }

    /// The best target for the object, as in the original: not a drone.
    fn ground_threat(&mut self, object: ObjectRef, threat: u16) -> Option<Target> {
        match object {
            ObjectRef::Infantry(i) => self.infantry_greatest_threat(i, threat),
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => {
                self.foot_greatest_threat(object, threat)
            }
            ObjectRef::Building(i) => self.building_greatest_threat(i, threat),
            _ => None,
        }
    }

    /// Whether the object has, or now finds, something to attack. One that
    /// only looks within range (`THREAT_RANGE`) drops a target that has gone
    /// out of range. With no target it always assigns what it finds, even
    /// nothing, which makes a soldier forget its path.
    ///
    /// port: TECHNO.CPP TechnoClass::Target_Something_Nearby
    pub(crate) fn target_something_nearby(&mut self, object: ObjectRef, threat: u16) -> bool {
        let threat = threat & (THREAT_RANGE | THREAT_AREA);
        let tar_com = self.tar_com_of(object);
        if self.target_legal(tar_com)
            && threat & THREAT_RANGE != 0
            && !self.in_range_target(object, tar_com, 0, true)
        {
            self.assign_target(object, None);
        }
        // Not in the original: a drone can wait, if there's anybody else.
        if let Some(Target::Object(o)) = self.tar_com_of(object)
            && self.is_drone(o)
            && let Some(target) = self.ground_threat(object, threat)
        {
            self.assign_target(object, Some(target));
        }
        if !self.target_legal(self.tar_com_of(object)) {
            // Not in the original: with long guns, a hunter starts with what
            // can hurt it from here.
            let danger = if threat == 0 {
                self.danger_first(object)
            } else {
                None
            };
            let target = danger.or_else(|| self.greatest_threat(object, threat));
            self.assign_target(object, target);
        }
        self.target_legal(self.tar_com_of(object))
    }

    /// Why the object can't fire weapon `which` at `target` now, or
    /// [`FireError::Ok`].
    ///
    /// port: TECHNO.CPP TechnoClass::Can_Fire
    pub(crate) fn techno_can_fire(
        &self,
        object: ObjectRef,
        target: Option<Target>,
        which: i32,
    ) -> FireError {
        if !self.target_legal(target) {
            return FireError::Illegal;
        }
        let house = self.owner_of(object).expect("technos have owners");
        if let Some(Target::Object(o)) = target
            && Self::is_techno(o)
            && self.is_cloaked(o, house)
        {
            return FireError::Cant;
        }
        // Not in the original: with fog of war, the player's side doesn't
        // shoot at what it can't see; it closes in until it can.
        if let Some(Target::Object(o)) = target
            && !self.fog_allows(object, o)
        {
            return FireError::Range;
        }
        let Some(weapon) = self.weapon(object, which) else {
            return FireError::Cant;
        };
        if let Some(Target::Object(ObjectRef::Aircraft(a))) = target
            && self.aircraft[a].altitude > 0
        {
            // (A drone isn't the original's.)
            let can = if self.aircraft[a].drone.is_some() {
                self.can_hit_drones(object, which)
            } else {
                weapon.bullet().is_antiaircraft
            };
            if !can {
                return FireError::Cant;
            }
        }
        let arms = self.arms(object).expect("armed objects have arms");
        if arms.arm != 0 {
            return FireError::Rearm;
        }
        if !self.in_range_target(object, target, which, true) {
            return FireError::Range;
        }
        if arms.ammo == 0 {
            return FireError::Ammo;
        }
        // A cloaked shooter must uncloak first.
        if let ObjectRef::Unit(i) = object
            && self.units[i].cloak != crate::cloak::Cloak::Uncloaked
        {
            return FireError::Cloaked;
        }
        FireError::Ok
    }

    /// Why a vehicle can't fire now. One without a turret, or whose turret is
    /// locked forward, can't fire while it has somewhere to go; one turning
    /// can't, unless firing a homing missile; and the gun must point within
    /// about 11 degrees of the target (four times that for a homing missile,
    /// and a flame anywhere in the same eighth of the compass).
    ///
    /// Not ported yet: the dinosaurs' bite, which plays before it lands.
    ///
    /// port: UNIT.CPP UnitClass::Can_Fire, TURRET.CPP TurretClass::Can_Fire
    fn unit_can_fire(&self, id: usize, target: Option<Target>, which: i32) -> FireError {
        let object = ObjectRef::Unit(id);
        let fire = self.techno_can_fire(object, target, which);
        if fire != FireError::Ok {
            return fire;
        }
        let unit = &self.units[id];
        let class = unit.class();
        let weapon = self.weapon(object, which).expect("it has the weapon");
        let homing = weapon.bullet().is_homing;
        if (!class.is_turret_equipped || class.is_lock_turret) && self.target_legal(unit.nav_com) {
            return FireError::Moving;
        }
        if !unit.is_firing && unit.drive.is_rotating && !homing {
            return FireError::Rotating;
        }
        let dir = self.direction_to(object, target.expect("legal targets exist"));
        let mut diff = if class.is_turret_equipped {
            unit.turret_facing.difference_to(dir)
        } else {
            unit.facing.difference_to(dir)
        }
        .abs();
        if weapon.fires == BULLET_FLAME
            && crate::dir::dir_facing(dir) == crate::dir::dir_facing(unit.facing.current)
        {
            diff = 0;
        }
        if homing {
            diff >>= 2;
        }
        if diff >= 8 {
            return FireError::Facing;
        }
        debug_assert!(
            !class.is_fire_anim,
            "the dinosaurs' firing animation isn't ported"
        );
        FireError::Ok
    }

    /// Which way the target lies from the object's centre.
    ///
    /// port: ABSTRACT.H AbstractClass::Direction (TARGET)
    pub(crate) fn direction_to(&self, object: ObjectRef, target: Target) -> crate::dir::Dir {
        direction(self.center_coord_of(object), self.target_coord(target))
    }

    /// Why the object can't fire now. A soldier can't fire again until its
    /// firing animation is over, nor while it is in an animation that can't be
    /// cut short, nor while walking (defender advantage is on in a campaign).
    ///
    /// Vehicles and buildings have their own rules.
    ///
    /// Not ported yet: aircraft.
    ///
    /// port: INFANTRY.CPP InfantryClass::Can_Fire
    pub(crate) fn can_fire(
        &self,
        object: ObjectRef,
        target: Option<Target>,
        which: i32,
    ) -> FireError {
        let id = match object {
            ObjectRef::Infantry(id) => id,
            ObjectRef::Unit(id) => return self.unit_can_fire(id, target, which),
            ObjectRef::Building(id) => return self.building_can_fire(id, target, which),
            _ => return self.techno_can_fire(object, target, which),
        };
        let soldier = &self.infantry[id];
        if soldier.is_firing {
            return FireError::Rearm;
        }
        if !self.target_legal(target) {
            return FireError::Illegal;
        }
        if soldier.foot.is_driving
            || soldier
                .doing
                .is_some_and(|d| !crate::infantry::MASTER_DO_CONTROLS[d].interrupt)
        {
            return FireError::Moving;
        }
        if let Some(target) = target
            && self.is_rocketeer(object)
            && self.rocketeer_waits(id, target)
        {
            return FireError::Rearm;
        }
        self.techno_can_fire(object, target, which)
    }

    /// Ticks to reload: the weapon's rate of fire, or 9 between a
    /// two-shooter's shots.
    ///
    /// port: TECHNO.CPP TechnoClass::Rearm_Delay
    fn rearm_delay(&self, object: ObjectRef, second: bool) -> i32 {
        let delay = if second {
            // Every house's rate-of-fire bias is 1 in a campaign.
            self.weapon(object, 0).map_or(0, |w| i32::from(w.rof)) + 3
        } else {
            9
        };
        // AircraftClass::Rearm_Delay: aircraft reload twice as fast.
        if matches!(object, ObjectRef::Aircraft(_)) {
            delay / 2
        } else {
            delay
        }
    }

    /// Fires weapon `which` at `target`: makes the projectile, starts the
    /// reload, uses a shot, and puts up the muzzle flash. A computer's shot at
    /// the player's units shows the player where it came from.
    ///
    /// Not ported yet: muzzle flashes that follow the shooter (no soldier's
    /// weapon has one, bar the flamethrower's), and the obelisk's laser.
    ///
    /// port: TECHNO.CPP TechnoClass::Fire_At
    pub(crate) fn techno_fire_at(
        &mut self,
        object: ObjectRef,
        target: Option<Target>,
        which: i32,
    ) -> Option<usize> {
        let weapon = self.weapon(object, which)?;
        if !self.target_legal(target) {
            return None;
        }
        let target = target.expect("legal targets exist");
        let btype = weapon.bullet();
        let target_coord = self.target_coord(target);
        let mut fire_coord = self.fire_coord(object, which);
        let dir = if btype.is_homing || btype.is_dropping {
            if btype.is_dropping {
                fire_coord = self.center_coord_of(object);
            }
            self.fire_direction(object)
        } else {
            direction(fire_coord, target_coord)
        };
        // Every house's firepower bias is 1 in a campaign.
        // (With long guns, it goes by the distance, and so does whether it
        // hits: see `guns`.)
        let (firepower, missed) = self.aim(object, weapon, which, target);
        let bullet = self.create_bullet(weapon.fires, target, object, firepower as i16)?;
        self.bullets[bullet].is_wide = missed;
        self.bullets[bullet].is_guided = !missed && self.guides(object, weapon);
        // Defender advantage (on in a campaign) spoils the aim of a shooter on
        // the move.
        // (Aircraft never drive.)
        if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_))
            && self.foot(object).is_driving
        {
            self.bullets[bullet].is_inaccurate = true;
        }
        // Not in the original: with fog of war, shots at what's not in
        // plain sight land off target, and the computer's side's shots
        // give them away.
        if self.fog_spoils_aim(object, target) {
            self.bullets[bullet].is_inaccurate = true;
        }
        // Not in the original: a pinned soldier's shots stray (see
        // `suppress`), and so do shots at where a target was last seen (see
        // `fog`).
        let blind = self.blind_shot(object, target);
        if blind || self.is_pinned(object) {
            self.bullets[bullet].is_inaccurate = true;
        }
        self.note_flash(object);
        if !self.bullet_unlimbo(bullet, fire_coord, dir) {
            self.delete_bullet(bullet);
        }
        let two_shooter = match object {
            ObjectRef::Unit(i) => self.units[i].class().is_two_shooter,
            ObjectRef::Building(i) => self.buildings[i].class().is_two_shooter,
            ObjectRef::Aircraft(i) => self.aircraft[i].class().is_two_shooter,
            _ => false,
        };
        let second = self
            .arms(object)
            .expect("armed objects have arms")
            .is_second_shot;
        let mut delay = self.rearm_delay(object, second);
        // Not in the original: pinned down, he fires half as often.
        if self.is_pinned(object) {
            delay *= 2;
        }
        let arms = self.arms_mut(object).expect("armed objects have arms");
        if !btype.is_fueled {
            arms.is_in_recoil_state = true;
        }
        arms.arm = delay;
        if two_shooter {
            arms.is_second_shot = !arms.is_second_shot;
        }
        let mut anim = weapon.anim;
        if matches!(anim, ANIM_GUN_N | ANIM_CHEM_N | ANIM_FLAME_N) {
            anim += crate::dir::dir_facing(self.fire_direction(object)) as i8;
        }
        if anim != -1 {
            debug_assert!(
                AnimTypeInfo::get(anim).is_some(),
                "muzzle animations that follow the shooter aren't ported"
            );
            let at = self.fire_coord(object, which);
            if let Some(a) = self.create_anim(anim, at, 0, 1) {
                self.anim_attach_to(a, object);
            }
        }
        let arms = self.arms_mut(object).expect("armed objects have arms");
        if arms.ammo > 0 {
            arms.ammo -= 1;
        }
        // The target's owner, if human, sees where the shot came from.
        if let Target::Object(o) = target
            && let Some(owner) = self.owner_of(o)
            && self.is_human(owner)
        {
            let shooter = self.owner_of(object).expect("technos have owners");
            let cell = coord_cell(self.center_coord_of(object));
            if (shooter != owner && self.discovered_by(object) & owner.bit() == 0)
                || !self.cells[usize::from(cell)].is_mapped(shooter)
            {
                self.sight_from(owner, cell, 1, false);
            }
        }
        // The obelisk's laser scorches the ground where it strikes. (The beam
        // itself is only drawn.)
        if weapon.fires == BULLET_LASER {
            let scorch = self.rand.irandom(0, 5) as i8;
            self.create_smudge(SMUDGE_SCORCH1 + scorch, target_coord);
        }
        Some(bullet)
    }

    /// Which way shots leave: the way the object or its turret faces. The
    /// rocket launcher's missiles leave tilted up towards north or south. A
    /// building without a turret fires straight at its target.
    ///
    /// port: TECHNO.CPP TechnoClass::Fire_Direction, TURRET.CPP
    /// TurretClass::Fire_Direction, BUILDING.CPP BuildingClass::Fire_Direction
    fn fire_direction(&self, object: ObjectRef) -> crate::dir::Dir {
        match object {
            ObjectRef::Aircraft(i) => self.aircraft[i].body_facing.current,
            ObjectRef::Infantry(i) => self.infantry[i].facing,
            ObjectRef::Unit(i) => {
                let unit = &self.units[i];
                if !unit.class().is_turret_equipped {
                    return unit.facing.current;
                }
                let turret = unit.turret_facing;
                // UNIT_MSAM, whose scenario name is MLRS.
                if unit.class().name == "MLRS" {
                    let diff = turret
                        .difference_to(DIR_E)
                        .abs()
                        .min(turret.difference_to(DIR_W).abs());
                    let to_north = turret.difference_to(DIR_N);
                    let adj = crate::fixed::fixed_to_cardinal(
                        to_north.unsigned_abs(),
                        (64 - diff) as u32,
                    ) as u8;
                    return if to_north < 0 {
                        turret.current.wrapping_sub(adj)
                    } else {
                        turret.current.wrapping_add(adj)
                    };
                }
                turret.current
            }
            ObjectRef::Building(i) => {
                let b = &self.buildings[i];
                match b.tar_com {
                    _ if b.class().is_turret_equipped => b.facing.current,
                    Some(t) => self.direction_to(object, t),
                    // Direction(TARGET_NONE): towards the map's corner.
                    None => direction(self.center_coord_of(object), 0),
                }
            }
            _ => 0,
        }
    }

    /// Fires. A soldier's firing animation is over once it fires, and a
    /// civilian who has used up its ammunition panics.
    ///
    /// Fires the object's weapon, which is heard where it stands.
    ///
    /// port: INFANTRY.CPP InfantryClass::Fire_At, AIRCRAFT.CPP
    /// AircraftClass::Fire_At, BUILDING.CPP BuildingClass::Fire_At, TARCOM.CPP
    /// TarComClass::AI (the sounds)
    pub(crate) fn fire_at(
        &mut self,
        object: ObjectRef,
        target: Option<Target>,
        which: i32,
    ) -> Option<usize> {
        let bullet = self.fire_at_quietly(object, target, which)?;
        let sound = self.weapon(object, which).expect("it fired it").sound;
        let coord = self.coord_of(object);
        self.sound_effect(sound, coord);
        Some(bullet)
    }

    /// port: INFANTRY.CPP InfantryClass::Fire_At
    pub(crate) fn fire_at_quietly(
        &mut self,
        object: ObjectRef,
        target: Option<Target>,
        which: i32,
    ) -> Option<usize> {
        if let ObjectRef::Building(id) = object {
            return self.building_fire_at(id, target, which);
        }
        if let ObjectRef::Aircraft(id) = object {
            return self.aircraft_fire_at(id, target, which);
        }
        let ObjectRef::Infantry(id) = object else {
            return self.techno_fire_at(object, target, which);
        };
        self.infantry[id].is_firing = false;
        let rocket = self.is_rocketeer(object).then(|| self.rocketeer_weapon(id));
        let bullet = self.techno_fire_at(object, target, which)?;
        if let Some(weapon) = rocket {
            self.rocketeer_fired(id, weapon);
        }
        let soldier = &mut self.infantry[id];
        if soldier.class().is_fraidy_cat && soldier.arms.ammo == 0 {
            soldier.fear = crate::infantry::FEAR_MAXIMUM;
            if matches!(
                soldier.missions.current,
                Some(Mission::Attack | Mission::Hunt)
            ) {
                self.assign_mission(object, Mission::Guard);
            }
        }
        Some(bullet)
    }

    /// Damages everything within a cell and a half of `coord` in its own cell
    /// and the eight around it (up to 32 objects), less with distance; the
    /// shooter is spared. An explosion set off by this one (a soldier blowing
    /// up as he dies) passes over those this one hasn't reached yet. The blast
    /// thins Tiberium.
    ///
    /// Not ported yet: aircraft taking double damage from HE (none are hit
    /// while landed), and breaking walls.
    ///
    /// port: COMBAT.CPP Explosion_Damage
    pub(crate) fn explosion_damage(
        &mut self,
        coord: Coordinate,
        strength: i32,
        source: Option<ObjectRef>,
        warhead: u8,
    ) {
        if strength == 0 {
            return;
        }
        let range = 0x100 + (0x100 >> 1);
        let cell = coord_cell(coord);
        if usize::from(cell) >= crate::map::MAP_CELL_TOTAL {
            return;
        }
        let impacto = self.cells[usize::from(cell)].occupier;
        let mut objects: Vec<ObjectRef> = Vec::new();
        'cells: for face in std::iter::once(None).chain((0..8).map(Some)) {
            let c = match face {
                None => cell,
                Some(f) => match crate::map::adjacent_cell(cell, crate::map::Facing::ALL[f]) {
                    Some(c) => c,
                    None => continue,
                },
            };
            for object in self.occupiers(c).collect::<Vec<_>>() {
                if !self.to_damage.contains(&object) && Some(object) != source {
                    self.to_damage.push(object);
                    objects.push(object);
                    if objects.len() >= 32 {
                        break 'cells;
                    }
                }
            }
        }
        for object in objects {
            self.to_damage.retain(|&o| o != object);
            let distance = if matches!(object, ObjectRef::Building(_)) && impacto == Some(object) {
                0
            } else {
                distance(coord, self.center_coord_of(object))
            };
            if self.is_down(object) && distance < range {
                let mut damage = strength;
                if damage != 0 {
                    self.take_damage(object, &mut damage, distance, warhead, source);
                }
            }
        }
        let whead = &WARHEADS[usize::from(warhead)];
        self.cells[usize::from(cell)].reduce_tiberium((strength / 10).min(255) as u8);
        if let Some(wall) = td_data::OverlayType::get(self.cells[usize::from(cell)].overlay)
            && wall.is_wall
            && (whead.is_wall_destroyer || (whead.is_wood_destroyer && wall.is_wooden))
        {
            self.reduce_wall(cell, strength);
        }
    }

    /// Damages the wall in the cell: enough damage (or a lucky roll) knocks
    /// it down a level, and past its last level it goes, and its neighbours
    /// reconnect. Returns whether it went.
    ///
    /// port: CELL.CPP CellClass::Reduce_Wall
    pub(crate) fn reduce_wall(&mut self, cell: CellNumber, damage: i32) -> bool {
        let Some(wall) = td_data::OverlayType::get(self.cells[usize::from(cell)].overlay) else {
            return false;
        };
        if !wall.is_wall {
            return false;
        }
        let points = i32::from(wall.damage_points);
        let destroyed = damage >= points || self.rand.irandom(0, points) < damage;
        if !destroyed {
            return false;
        }
        let c = &mut self.cells[usize::from(cell)];
        c.overlay_data = c.overlay_data.wrapping_add(16);
        if i32::from(c.overlay_data >> 4) < i32::from(wall.damage_levels) {
            return false;
        }
        self.detach_this_from_all(Target::Cell(cell), true);
        let c = &mut self.cells[usize::from(cell)];
        c.owner = None;
        c.overlay = td_data::OVERLAY_NONE;
        c.overlay_data = 0;
        c.recalc_attributes();
        for facing in [
            crate::map::Facing::N,
            crate::map::Facing::W,
            crate::map::Facing::S,
            crate::map::Facing::E,
        ] {
            if let Some(next) = crate::map::adjacent_cell(cell, facing) {
                for fallen in crate::map::wall_update(&mut self.cells, next) {
                    self.detach_this_from_all(Target::Cell(fallen), true);
                }
            }
        }
        true
    }

    /// Whether the object is on the map (C++ `IsDown`).
    fn is_down(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Infantry(i) => self.infantry[i].foot.is_down,
            ObjectRef::Unit(i) => self.units[i].foot.is_down,
            // Everything else in a cell is down.
            _ => true,
        }
    }

    /// Damages the object.
    pub(crate) fn take_damage(
        &mut self,
        object: ObjectRef,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        match object {
            ObjectRef::Infantry(i) => {
                self.infantry_take_damage(i, damage, distance, warhead, source)
            }
            ObjectRef::Unit(i) => self.unit_take_damage(i, damage, distance, warhead, source),
            ObjectRef::Aircraft(i) => {
                self.aircraft_take_damage(i, damage, distance, warhead, source)
            }
            ObjectRef::Building(i) => {
                self.building_take_damage(i, damage, distance, warhead, source)
            }
            ObjectRef::Terrain(i) => self.terrain_take_damage(i, damage, distance, warhead, source),
            ObjectRef::Anim(_) | ObjectRef::Bullet(_) => DamageResult::None,
        }
    }

    fn strength_mut(&mut self, object: ObjectRef) -> &mut i16 {
        match object {
            ObjectRef::Infantry(i) => &mut self.infantry[i].strength,
            ObjectRef::Unit(i) => &mut self.units[i].strength,
            ObjectRef::Building(i) => &mut self.buildings[i].strength,
            ObjectRef::Aircraft(i) => &mut self.aircraft[i].strength,
            ObjectRef::Terrain(i) => &mut self.terrains[i].strength,
            _ => unreachable!("animations and bullets take no damage"),
        }
    }

    /// The object's full strength and armor.
    pub(crate) fn max_strength_and_armor(&self, object: ObjectRef) -> (i32, usize) {
        match object {
            // Soldiers have no armor.
            ObjectRef::Infantry(i) => (i32::from(self.infantry[i].class().strength), 0),
            ObjectRef::Unit(i) => {
                let c: &UnitType = self.units[i].class();
                (i32::from(c.strength), c.armor as usize)
            }
            ObjectRef::Building(i) => {
                let c: &BuildingType = self.buildings[i].class();
                (i32::from(c.max_strength), c.armor as usize)
            }
            ObjectRef::Aircraft(i) => {
                let c = self.aircraft[i].class();
                (i32::from(c.strength), c.armor as usize)
            }
            ObjectRef::Terrain(i) => {
                let c = self.terrains[i].class();
                (i32::from(c.strength), c.armor as usize)
            }
            _ => unreachable!("animations and bullets take no damage"),
        }
    }

    /// Takes the damage, after armor and distance, off the object's strength,
    /// and records the kill when it reaches 0. Says whether that crossed half
    /// strength, left it at 1, or destroyed it. `damage` comes back as the
    /// damage done.
    ///
    /// port: OBJECT.CPP ObjectClass::Take_Damage
    pub(crate) fn object_take_damage(
        &mut self,
        object: ObjectRef,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let oldstrength = i32::from(*self.strength_mut(object));
        // Only the hovercraft and trees are immune (trees check for
        // themselves).
        let immune = matches!(object, ObjectRef::Unit(i) if self.units[i].class().is_immune);
        if oldstrength == 0 || *damage == 0 || immune {
            return DamageResult::None;
        }
        let (maxstrength, armor) = self.max_strength_and_armor(object);
        *damage = modify_damage(*damage, warhead, armor, distance);
        if *damage == 0 {
            return DamageResult::None;
        }
        let mut result = DamageResult::Light;
        if oldstrength > *damage {
            if oldstrength >= (maxstrength >> 1) && (oldstrength - *damage) < (maxstrength >> 1) {
                result = DamageResult::Half;
            }
        } else {
            *damage = oldstrength;
        }
        let strength = oldstrength - *damage;
        *self.strength_mut(object) = strength as i16;
        match strength {
            0 => {
                self.record_the_kill(object, source);
                result = DamageResult::Destroyed;
                self.detach_all(object, true);
            }
            1 => result = DamageResult::Major,
            _ => {}
        }
        // A trigger attached to the object springs when it is attacked.
        if source.is_some() && result != DamageResult::Destroyed {
            self.spring_object_trigger(object, crate::trigger::Event::Attacked);
        }
        result
    }

    /// Damage to a soldier, vehicle, building or aircraft: once destroyed it
    /// drops everything it was doing; otherwise an enemy's hit annoys it,
    /// and a cloaked vehicle shimmers.
    ///
    /// port: TECHNO.CPP TechnoClass::Take_Damage
    pub(crate) fn techno_take_damage(
        &mut self,
        object: ObjectRef,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        // Every house's armor bias is 1 in a campaign.
        let result = self.object_take_damage(object, damage, distance, warhead, source);
        match result {
            DamageResult::Destroyed => self.stun(object),
            DamageResult::None => {}
            _ => {
                let house = self.owner_of(object).expect("technos have owners");
                if let Some(s) = source
                    && !self.is_ally(house, self.owner_of(s))
                    && let Some(arms) = self.arms_mut(object)
                {
                    arms.is_ticked_off = true;
                }
                self.do_shimmer(object);
            }
        }
        result
    }

    /// Damage to a soldier, vehicle or aircraft that survives it (or a near
    /// miss that does none): an armed one on a guarding or attacking mission
    /// fights back. The computer's hunts
    /// down whoever shot it; the player's shoots back if it can reach.
    ///
    /// A team member hurt by an enemy tells its team instead.
    ///
    /// port: FOOT.CPP FootClass::Take_Damage
    pub(crate) fn foot_take_damage(
        &mut self,
        object: ObjectRef,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let result = self.techno_take_damage(object, damage, distance, warhead, source);
        if result != DamageResult::None
            && let Some(team) = self.foot(object).team
        {
            if let Some(source) = source
                && !self.is_ally(
                    self.owner_of(object).expect("technos have owners"),
                    self.owner_of(source),
                )
            {
                self.team_took_damage(team, Some(source));
            }
            return result;
        }
        // Even a hit that does no damage (a near miss) gets a reaction.
        if result == DamageResult::Destroyed {
            return result;
        }
        // Not in the original.
        if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_))
            && let Some(shooter) = source
            && self.foot(object).standing.is_some()
        {
            self.note_shooter(object, shooter);
        }
        let house = self.owner_of(object).expect("technos have owners");
        let tar_com = self.tar_com_of(object);
        let weap = match tar_com {
            Some(Target::Object(o)) if Self::is_techno(o) => self.weapons_of(o).0,
            _ => WEAPON_NONE,
        };
        let tweap = weap != WEAPON_NONE && weap != WEAPON_NIKE;
        let Some(source) = source else {
            return result;
        };
        if self.missions(object).and_then(|m| m.current) == Some(Mission::Sticky) {
            self.enter_idle_mode(object);
        }
        let mission = self.missions(object).and_then(|m| m.current);
        let primary = self.weapons_of(object).0;
        let reaches = !matches!(source, ObjectRef::Aircraft(_))
            || WeaponType::get(primary).is_some_and(|w| w.bullet().is_antiaircraft);
        // Smart defense is off in a campaign.
        if !self.is_ally(house, self.owner_of(source))
            && primary != WEAPON_NONE
            && reaches
            && (!self.target_legal(tar_com)
                || (!self.is_human(house)
                    && (!tweap || !self.in_range_target(object, tar_com, 0, true))))
            && matches!(
                mission,
                Some(
                    Mission::Ambush
                        | Mission::Guard
                        | Mission::Rescue
                        | Mission::GuardArea
                        | Mission::Attack
                        | Mission::TimedHunt
                )
            )
        {
            if !self.is_human(house) {
                if mission == Some(Mission::TimedHunt) {
                    let missions = self.missions_mut(object).expect("technos have missions");
                    missions.current = Some(Mission::Hunt);
                    missions.queued = None;
                } else {
                    self.assign_mission(object, Mission::Hunt);
                }
                self.assign_target(object, Some(Target::Object(source)));
            } else if self.in_range_object(object, source, 0, true) {
                self.assign_target(object, Some(Target::Object(source)));
            }
            // (Otherwise it would scatter, but scattering is off in a
            // campaign.)
        }
        result
    }

    /// Springs the dead object's trigger (attacked and discovered if
    /// something killed it, then destroyed), credits the kill to whoever
    /// made it, and counts the loss against the owner.
    ///
    /// A building's loss counts unless it was sold, which isn't ported.
    /// Not ported either: the house noting who last hurt it, and the
    /// killer's house counting its kills, which only the multiplayer score
    /// and AI read.
    ///
    /// port: TECHNO.CPP TechnoClass::Record_The_Kill (OBJECT.CPP
    /// ObjectClass::Record_The_Kill does nothing)
    pub(crate) fn record_the_kill(&mut self, object: ObjectRef, source: Option<ObjectRef>) {
        // Only a soldier, vehicle, building or aircraft counts as a kill.
        if !World::is_techno(object) {
            return;
        }
        // Each spring may take the trigger away before the next.
        use crate::trigger::Event;
        if source.is_some() {
            self.spring_object_trigger(object, Event::Attacked);
            self.spring_object_trigger(object, Event::Discovered);
        }
        self.spring_object_trigger(object, Event::Destroyed);
        if let Some(source) = source {
            if let ObjectRef::Infantry(i) = source {
                self.infantry_made_a_kill(i);
            } else if let Some(arms) = self.arms_mut(source) {
                arms.kills += 1;
            }
        }
        let owner = self.owner_of(object).expect("technos have owners") as usize;
        match object {
            ObjectRef::Building(_) => self.houses[owner].buildings_lost += 1,
            _ => self.houses[owner].units_lost += 1,
        }
    }

    /// The object stops everything: no target, nowhere to go, and nothing
    /// refers to it any more.
    pub(crate) fn stun(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Infantry(_) | ObjectRef::Unit(_) => self.foot_stun(object),
            ObjectRef::Aircraft(_) => {
                self.assign_destination(object, None);
                self.foot_mut(object).path[0] = crate::path::END;
                self.techno_stun(object);
            }
            _ => self.techno_stun(object),
        }
    }

    /// port: TECHNO.CPP TechnoClass::Stun
    pub(crate) fn techno_stun(&mut self, object: ObjectRef) {
        self.assign_target(object, None);
        self.assign_destination(object, None);
        self.transmit(object, crate::harvest::Radio::OverOut, None);
        self.detach_all(object, true);
    }

    /// Takes the object out of its team, unselects it, and makes every other
    /// object let go of it. Not `all` (a stealth tank vanishing): it stays
    /// selected by its owner, and bullets, animations and radio contact keep
    /// hold of it.
    ///
    /// port: OBJECT.CPP ObjectClass::Detach_All, FOOT.CPP FootClass::Detach_All
    pub(crate) fn detach_all(&mut self, object: ObjectRef, all: bool) {
        // FootClass::Detach_All.
        self.leave_team(object);
        // Only the player's own objects are ever selected, so the owner's
        // selection is the only one there is. Either way its overlap is
        // marked again, which can reveal it.
        if all {
            self.selection.retain(|&o| o != object);
        }
        self.mark_overlap_down(object);
        self.detach_this_from_all(Target::Object(object), all);
    }

    /// Every object lets go of `target`, heap by heap.
    ///
    /// port: OBJECT.CPP ObjectClass::Detach_This_From_All
    pub(crate) fn detach_this_from_all(&mut self, target: Target, all: bool) {
        for t in self.teams.ids().to_vec() {
            self.team_detach(t, target);
        }
        let units: Vec<usize> = self.units.ids().to_vec();
        for i in units {
            self.foot_detach(ObjectRef::Unit(i), target, all);
        }
        let infantry: Vec<usize> = self.infantry.ids().to_vec();
        for i in infantry {
            if self.infantry[i].tar_com == Some(target) {
                self.infantry[i].is_firing = false;
            }
            self.foot_detach(ObjectRef::Infantry(i), target, all);
        }
        let aircraft: Vec<usize> = self.aircraft.ids().to_vec();
        for i in aircraft {
            self.foot_detach(ObjectRef::Aircraft(i), target, all);
        }
        let buildings: Vec<usize> = self.buildings.ids().to_vec();
        for i in buildings {
            self.techno_detach(ObjectRef::Building(i), target, all);
        }
        let bullets: Vec<usize> = self.bullets.ids().to_vec();
        for i in bullets {
            let bullet = &mut self.bullets[i];
            if Target::Object(ObjectRef::Bullet(i)) != target
                && bullet.payback.map(Target::Object) == Some(target)
            {
                bullet.payback = None;
            }
            if all && bullet.tar_com == Some(target) {
                bullet.tar_com = None;
            }
        }
        if all {
            let anims: Vec<usize> = self.anims.ids().to_vec();
            for i in anims {
                if self.anims[i].attached.map(Target::Object) == Some(target) {
                    self.anim_detach(i);
                }
            }
        }
    }

    /// A soldier, vehicle, building or aircraft lets go of `target`: its
    /// target (going back to any mission put aside), and a mission put aside
    /// to attack it.
    ///
    /// Not ported yet: radio contact.
    ///
    /// port: TECHNO.CPP TechnoClass::Detach
    fn techno_detach(&mut self, object: ObjectRef, target: Target, _all: bool) {
        if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_))
            && self.missions(object).is_some_and(|m| m.suspended.is_some())
            && self.foot(object).suspended_tar_com == Some(target)
        {
            self.missions_mut(object)
                .expect("technos have missions")
                .suspended = None;
            self.foot_mut(object).suspended_tar_com = None;
        }
        if self.tar_com_of(object) == Some(target) {
            self.assign_target(object, None);
            self.restore_mission(object);
        }
    }

    /// The same for a soldier, vehicle or aircraft, which also lets go of
    /// its post, where it was going, and where it was going before.
    ///
    /// port: FOOT.CPP FootClass::Detach
    fn foot_detach(&mut self, object: ObjectRef, target: Target, all: bool) {
        self.techno_detach(object, target, all);
        // Not while a harvester goes into a refinery (C++ `SpecialFlag`).
        let keep = self.special_flag;
        match object {
            _ if keep => {}
            ObjectRef::Infantry(i) if self.infantry[i].archive_target == Some(target) => {
                self.infantry[i].archive_target = None;
            }
            ObjectRef::Unit(i) if self.units[i].archive_target == Some(target) => {
                self.units[i].archive_target = None;
            }
            ObjectRef::Aircraft(i) if self.aircraft[i].archive_target == Some(target) => {
                self.aircraft[i].archive_target = None;
            }
            _ => {}
        }
        let walks = matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_));
        if walks && self.foot(object).suspended_nav_com == Some(target) {
            self.foot_mut(object).suspended_nav_com = None;
            self.missions_mut(object)
                .expect("technos have missions")
                .suspended = None;
        }
        if self.nav_com_of(object) == Some(target) {
            match object {
                ObjectRef::Infantry(i) => self.infantry[i].nav_com = None,
                ObjectRef::Unit(i) => self.units[i].nav_com = None,
                ObjectRef::Aircraft(i) => self.aircraft[i].nav_com = None,
                _ => {}
            }
            if walks {
                self.foot_mut(object).path[0] = crate::path::END;
            }
            self.restore_mission(object);
        }
        let house = self.owner_of(object).expect("technos have owners");
        if walks && self.tar_com_of(object) == Some(target) && self.is_human(house) {
            self.foot_mut(object).path[0] = crate::path::END;
        }
    }

    /// Goes back to the mission put aside, if there is one, with its target
    /// and destination.
    ///
    /// port: FOOT.CPP FootClass::Restore_Mission, TECHNO.CPP
    /// TechnoClass::Restore_Mission, MISSION.CPP MissionClass::Restore_Mission
    fn restore_mission(&mut self, object: ObjectRef) {
        let Some(missions) = self.missions_mut(object) else {
            return;
        };
        let Some(suspended) = missions.suspended.take() else {
            return;
        };
        self.assign_mission(object, suspended);
        if matches!(object, ObjectRef::Infantry(_) | ObjectRef::Unit(_)) {
            let tar_com = self.foot(object).suspended_tar_com;
            self.assign_target(object, tar_com);
            let nav_com = self.foot(object).suspended_nav_com;
            self.assign_destination(object, nav_com);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_data::{DO_FIRE_WEAPON, Theater};
    use td_formats::Profile;

    /// Two riflemen each side, two cells apart (tools/oracle/scenarios/FIGHT.INI).
    fn fight() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1556,1,Guard,64,None\r\n1=GoodGuy,E1,256,1556,2,Guard,64,None\r\n\
              2=BadGuy,E1,256,1558,1,Guard,192,None\r\n3=BadGuy,E1,256,1558,2,Guard,192,None\r\n",
        );
        let mut world = World::for_scenario("FIGHT", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        world
    }

    /// A Humvee's explosion can kill whoever shot it before the others it
    /// hits have reacted: they turn on him all the same, as freed objects
    /// stay in memory in the original. In a game, and against the original:
    /// tools/oracle/scenarios/BACKFIRE.INI.
    #[test]
    fn a_dead_shooter_can_still_be_blamed() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=BadGuy,LTNK,256,1700,192,Guard,None\r\n1=BadGuy,LTNK,256,1800,192,Guard,None\r\n\
              [INFANTRY]\r\n0=GoodGuy,E4,256,1556,1,Guard,64,None\r\n",
        );
        let mut world = World::for_scenario("BLAME", &ini, Theater::Temperate);
        world.allies = crate::house::read_allies(&ini);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        let (hit, tank, soldier) = (
            ObjectRef::Unit(0),
            ObjectRef::Unit(1),
            ObjectRef::Infantry(0),
        );
        world.delete_unit(1);
        world.delete_infantry(0);
        for shooter in [tank, soldier] {
            assert!(!world.exists(shooter));
            world.take_damage(hit, &mut 10, 0, 0, Some(shooter));
        }
    }

    #[test]
    fn tanks_fire_from_the_ends_of_their_barrels() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1555,64,Guard,None\r\n1=BadGuy,LTNK,256,1559,192,Guard,None\r\n",
        );
        let mut world = World::for_scenario("TANKS", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        // Where the real game puts the muzzle flashes (TANKS.INI, tick 1).
        let at = |c: Coordinate| (crate::coord::coord_x(c), crate::coord::coord_y(c));
        assert_eq!(at(world.fire_coord(ObjectRef::Unit(0), 0)), (5182, 6225));
        assert_eq!(at(world.fire_coord(ObjectRef::Unit(1), 0)), (5827, 6241));
        // In range: the barrel's reach counts towards it.
        let target = Some(Target::Object(ObjectRef::Unit(1)));
        assert!(world.in_range_target(ObjectRef::Unit(0), target, 0, false));
    }

    #[test]
    fn a_computer_rifleman_shoots_the_enemy_in_range() {
        let mut world = fight();
        world.tick(&[]); // the first update skips the logic
        world.tick(&[]);
        // The nearer pair are in range; the further one's gun is 538 leptons
        // from its target, past the rifle's 512. The player's men haven't
        // seen the enemy, so don't shoot.
        let target = Some(Target::Object(ObjectRef::Infantry(1)));
        assert_eq!(world.infantry[2].tar_com, target);
        assert_eq!(world.infantry[2].doing, Some(DO_FIRE_WEAPON));
        assert_eq!(world.infantry[3].tar_com, None);
        assert_eq!(world.infantry[1].tar_com, None);
        world.tick(&[]);
        world.tick(&[]);
        // The bullet leaves at the launch frame and arrives at once: 15
        // damage, an impact puff in the air layer, and no bullet left.
        assert_eq!(world.infantry[1].strength, 35);
        assert_eq!(world.air_layer.len(), 1);
        assert!(world.bullets.is_empty());
        // Shot at, the player's man fights back, and is frightened.
        assert_eq!(
            world.infantry[1].tar_com,
            Some(Target::Object(ObjectRef::Infantry(2)))
        );
        assert_eq!(world.infantry[1].fear, crate::infantry::FEAR_SCARED);
    }

    #[test]
    fn armor_and_distance_cut_damage() {
        // Small arms against no armor: full damage at the centre.
        assert_eq!(modify_damage(15, WARHEAD_SA, 0, 0), 15);
        // Against steel, a quarter.
        assert_eq!(modify_damage(16, WARHEAD_SA, 3, 0), 4);
        // Every 4 leptons (spread factor 2) halves it.
        assert_eq!(modify_damage(16, WARHEAD_SA, 0, 4), 8);
        assert_eq!(modify_damage(16, WARHEAD_SA, 0, 0x100), 0);
    }
}
