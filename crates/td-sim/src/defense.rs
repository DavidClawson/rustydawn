//! Buildings fighting: guard towers, turrets, the advanced guard tower and
//! the obelisk find something in range, turn to face it if they have a
//! turret, and fire; they fire back at whoever hurts them. The SAM site
//! rises out of the ground to fire two missiles at an aircraft.
//!
//! port: BUILDING.CPP BuildingClass (Greatest_Threat, Can_Fire, Fire_At,
//! Mission_Guard, Mission_Attack)

use crate::anim::{ANIM_FIRE_MED, ANIM_FIRE_SMALL, ANIM_ON_FIRE_MED, ANIM_SMOKE_M};
use crate::combat::{
    DamageResult, FireError, SMUDGE_SCORCH1, THREAT_AIR, THREAT_AREA, THREAT_BOATS,
    THREAT_BUILDINGS, THREAT_INFANTRY, THREAT_NORMAL, THREAT_RANGE, THREAT_VEHICLES, WARHEAD_FIRE,
};
use crate::coord::cell_coord;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::logic::TICKS_PER_SECOND;
use crate::map::CellNumber;
use crate::mission::{Countdown, Mission};
use crate::smudge::SMUDGE_CRATER1;
use crate::target::Target;
use crate::world::World;
use td_data::{BSTATE_IDLE, WEAPON_NONE};

/// C++ `BULLET_BULLET`, `BULLET_LASER` and `BULLET_SPREADFIRE`.
const BULLET_BULLET: u8 = 1;
const BULLET_LASER: u8 = 12;
const BULLET_SPREADFIRE: u8 = 16;
/// C++ `ANIM_MUZZLE_FLASH` and `ANIM_GUN_N`.
const ANIM_MUZZLE_FLASH: i8 = 34;
const ANIM_GUN_N: i8 = 50;
/// C++ `ANIM_SAM_N`, the first of the SAM site's eight launch flashes.
const ANIM_SAM_N: i8 = 42;

/// Where a SAM site is in an attack (C++ `SAMState`, kept in the attack
/// mission's status).
const SAM_UNDERGROUND: i32 = 0;
const SAM_RISING: i32 = 1;
const SAM_READY: i32 = 2;
const SAM_FIRING: i32 = 3;
const SAM_READY2: i32 = 4;
const SAM_FIRING2: i32 = 5;
const SAM_LOCKING: i32 = 6;
const SAM_LOWERING: i32 = 7;

/// C++ `ANIM_ON_FIRE_SMALL` and `ANIM_ON_FIRE_BIG`.
const ANIM_ON_FIRE_SMALL: i8 = 39;
const ANIM_ON_FIRE_BIG: i8 = 41;

impl World {
    /// The computer's panic when an unarmed building or vehicle of its own
    /// is attacked by an enemy soldier or vehicle (not a boat or the
    /// hovercraft): low-priority teams are broken up for two minutes, and
    /// the house's soldiers and vehicles best placed to help (by
    /// [`World::rescue_mission`]) are sent after the enemy, strongest first,
    /// until they outweigh twice its risk. Once that many are sent it isn't
    /// panicked over again for 15 seconds.
    ///
    /// port: TECHNO.CPP TechnoClass::Base_Is_Attacked
    pub(crate) fn base_is_attacked(&mut self, object: ObjectRef, enemy: ObjectRef) {
        let house = self.owner_of(object).expect("technos have owners");
        let mut desired = self.risk_of(enemy) * 2;
        if self.is_ally(house, self.owner_of(enemy)) || self.is_human(house) {
            return;
        }
        if self.primary_of(object) != WEAPON_NONE {
            return;
        }
        match enemy {
            ObjectRef::Infantry(_) => {}
            ObjectRef::Unit(u) if !matches!(self.units[u].class().name, "BOAT" | "LST") => {}
            _ => return,
        }
        let frame = self.frame;
        if !self.foot(enemy).base_attack_timer.expired(frame) {
            return;
        }
        self.suspend_teams(20);

        // The six best placed to help, and how well.
        let mut defender: Vec<ObjectRef> = Vec::with_capacity(6);
        let mut value: Vec<i32> = Vec::with_capacity(6);
        let target = Target::Object(enemy);
        let candidates: Vec<ObjectRef> = self
            .infantry
            .iter()
            .map(|(i, _)| ObjectRef::Infantry(i))
            .chain(self.units.iter().map(|(u, _)| ObjectRef::Unit(u)))
            .collect();
        for candidate in candidates {
            // Soldiers first, then vehicles, until enough are found. (The
            // original has a loop for each, but `desired` only falls.)
            if desired <= 0 {
                break;
            }
            if self.owner_of(candidate) != Some(house) {
                continue;
            }
            let mission = self.missions(candidate).and_then(|m| m.current);
            // (A stuck vehicle comes to nobody's rescue.)
            if matches!(mission, Some(Mission::Sticky | Mission::Sleep)) || self.is_stuck(candidate)
            {
                continue;
            }
            let threat = self.rescue_mission(candidate, Some(target));
            if threat == 0 {
                continue;
            }
            if threat < 0 {
                desired += threat;
                continue;
            }
            if defender.len() < 6 {
                defender.push(candidate);
                value.push(threat);
                continue;
            }
            // The original then swaps out its weakest, but reads past the
            // end of its list doing so.
            debug_assert!(false, "a seventh defender to choose from isn't ported");
        }

        if desired > 0 {
            // Strongest first (the original's exchange sort).
            let count = defender.len();
            for lp in 0..count.saturating_sub(1) {
                for lp2 in lp + 1..count {
                    if value[lp] < value[lp2] {
                        value.swap(lp, lp2);
                        defender.swap(lp, lp2);
                    }
                }
            }
            let mut risktotal = 0;
            for d in defender {
                self.assign_mission(d, Mission::Rescue);
                self.assign_target(d, Some(target));
                risktotal += self.risk_of(d);
                if risktotal > desired {
                    break;
                }
            }
            if risktotal > desired {
                self.foot_mut(enemy).base_attack_timer = Countdown::new(frame, 15 * 15);
            }
        }
    }

    /// How well a soldier or vehicle could help against a target: 0 if it
    /// can't (no weapon, in a team, harvesting, or already busy with an
    /// armed foe), less than 0 (its risk) if already on it, otherwise its
    /// risk scaled down by how long it would take to get in range.
    ///
    /// port: FOOT.CPP FootClass::Rescue_Mission
    pub(crate) fn rescue_mission(&self, object: ObjectRef, tarcom: Option<Target>) -> i32 {
        if !self.target_legal(tarcom) {
            return 0;
        }
        let ours = self.tar_com_of(object);
        if ours == tarcom {
            return -self.risk_of(object);
        }
        if self.target_legal(ours)
            && let Some(Target::Object(t)) = ours
            && matches!(
                t,
                ObjectRef::Infantry(_)
                    | ObjectRef::Unit(_)
                    | ObjectRef::Building(_)
                    | ObjectRef::Aircraft(_)
            )
            && self.primary_of(t) != WEAPON_NONE
        {
            return 0;
        }
        let harvesting = self.missions(object).and_then(|m| m.current) == Some(Mission::Harvest);
        if self.foot(object).team.is_some() || harvesting || self.risk_of(object) == 0 {
            return 0;
        }
        let Some(target) = tarcom else { return 0 };
        let dist = self.distance_to(object, target) - self.weapon_range(object, 0);
        let mut threat = self.risk_of(object) * 256;
        if dist > 0 {
            let max_speed = match object {
                ObjectRef::Infantry(i) => self.infantry[i].class().max_speed,
                ObjectRef::Unit(u) => self.units[u].class().max_speed,
                _ => 0,
            };
            let speed = i32::from(max_speed).max(1);
            let ratio = (dist / speed).max(1);
            threat = (threat / ratio).max(1);
        }
        threat
    }

    /// Breaks up the teams below a recruiting priority for two minutes.
    ///
    /// port: TEAM.CPP TeamClass::Suspend_Teams
    pub(crate) fn suspend_teams(&mut self, priority: i32) {
        let frame = self.frame;
        let ids: Vec<usize> = self.teams.ids().to_vec();
        for id in ids {
            if self.team_class(id).recruit_priority >= priority {
                continue;
            }
            while let Some(member) = self.teams[id].member {
                self.team_remove(id, member, None);
            }
            let team = &mut self.teams[id];
            team.is_altered = true;
            team.suspend_timer = Countdown::new(frame, TICKS_PER_SECOND * 60 * 2);
            team.suspended = true;
        }
    }

    /// What a building would fire at: soldiers, vehicles and boats in range
    /// (a computer's buildings fire at buildings too), and aircraft for an
    /// anti-aircraft weapon. The SAM site looks twice as far, for aircraft
    /// only.
    ///
    /// port: BUILDING.CPP BuildingClass::Greatest_Threat
    pub(crate) fn building_greatest_threat(
        &mut self,
        id: usize,
        mut threat: u16,
    ) -> Option<Target> {
        let b = &self.buildings[id];
        let class = b.class();
        if class.name != "SAM" {
            threat |= THREAT_INFANTRY | THREAT_BOATS | THREAT_VEHICLES | THREAT_RANGE;
            if !self.is_human(b.house) {
                threat |= THREAT_BUILDINGS;
            }
        } else {
            threat |= THREAT_AREA;
        }
        if td_data::WeaponType::get(class.primary).is_some_and(|w| w.bullet().is_antiaircraft) {
            threat |= THREAT_AIR;
        }
        self.techno_greatest_threat(ObjectRef::Building(id), threat)
    }

    /// Why a building can't fire now: a turret still turning, or pointing
    /// more than about 11 degrees off; the advanced guard tower short of
    /// power; the obelisk not yet charged.
    ///
    /// port: BUILDING.CPP BuildingClass::Can_Fire
    pub(crate) fn building_can_fire(
        &self,
        id: usize,
        target: Option<Target>,
        which: i32,
    ) -> FireError {
        let object = ObjectRef::Building(id);
        let fire = self.techno_can_fire(object, target, which);
        if fire != FireError::Ok {
            return fire;
        }
        let b = &self.buildings[id];
        let class = b.class();
        if class.is_turret_equipped {
            if b.facing.is_rotating() {
                return FireError::Rotating;
            }
            let tar_com = b.tar_com.expect("it can fire, so it has a target");
            if b.facing
                .difference_to(self.direction_to(object, tar_com))
                .abs()
                > 8
            {
                return FireError::Facing;
            }
        }
        if class.name == "ATWR" && self.power_fraction(b.house) < 0x100 {
            return FireError::Busy;
        }
        if class.name == "OBLI" && !b.is_charged {
            return FireError::Busy;
        }
        FireError::Ok
    }

    /// Fires, with a flash at the barrel: a machine-gun flash pointing the
    /// way the building faces for small arms, none for the guard tower's
    /// chain gun, a muzzle flash otherwise. Firing uses up the obelisk's
    /// charge.
    ///
    /// port: BUILDING.CPP BuildingClass::Fire_At
    pub(crate) fn building_fire_at(
        &mut self,
        id: usize,
        target: Option<Target>,
        which: i32,
    ) -> Option<usize> {
        let object = ObjectRef::Building(id);
        let bullet = self.techno_fire_at(object, target, which)?;
        let class = self.buildings[id].class();
        if class.name == "SAM" {
            let facing = crate::dir::dir_facing(self.buildings[id].facing.current);
            let at = self.buildings[id].center_coord();
            if let Some(a) = self.create_anim(ANIM_SAM_N + facing as i8, at, 0, 1) {
                self.anim_attach_to(a, object);
            }
            return Some(bullet);
        }
        let fires = self.weapon(object, which).expect("it fired it").fires;
        let anim = if fires == BULLET_BULLET {
            let facing = crate::dir::dir_facing(self.buildings[id].facing.current);
            Some(ANIM_GUN_N + facing as i8)
        } else {
            match fires {
                BULLET_SPREADFIRE => None,
                BULLET_LASER => {
                    let b = &mut self.buildings[id];
                    b.is_charging = false;
                    b.is_charged = false;
                    b.stage.stage = 0;
                    b.stage.set_rate(0);
                    None
                }
                _ => Some(ANIM_MUZZLE_FLASH),
            }
        };
        if let Some(anim) = anim {
            let at = self.fire_coord(object, which);
            if let Some(a) = self.create_anim(anim, at, 0, 1) {
                self.anim_attach_to(a, object);
            }
        }
        Some(bullet)
    }

    /// The guard mission for a building. An armed one looks for something
    /// in range and attacks it; any other plays its idle animation.
    ///
    /// A repair bay starts on a vehicle that has driven on.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Guard
    pub(crate) fn building_mission_guard(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Building(id);
        if self.buildings[id].class().primary != WEAPON_NONE {
            self.buildings[id].ready_to_commence = true;
            if !self.target_legal(self.buildings[id].tar_com) {
                let target = self.greatest_threat(object, THREAT_NORMAL);
                self.assign_target(object, target);
            }
            if self.target_legal(self.buildings[id].tar_com) {
                self.assign_mission(object, Mission::Attack);
                return 1;
            }
            return TICKS_PER_SECOND / 2;
        }
        // Status 0 begins the idle animation; after that it just waits.
        if self.buildings[id].missions.status == 0 {
            self.begin_mode(id, BSTATE_IDLE, false);
            self.buildings[id].missions.status = 1;
        } else if self.customer_waits(id) {
            self.assign_mission(object, Mission::Repair);
            return 1;
        }
        TICKS_PER_SECOND * 5
    }

    /// The SAM site's attack: rise out of the ground (opening its doors),
    /// turn on an aircraft in the air, fire a missile, turn again and fire
    /// a second, then turn back north and sink, to wait three seconds before
    /// rising again. It gives up on a target that has gone, landed, or left
    /// its reach.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Attack (STRUCT_SAM)
    fn sam_mission_attack(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Building(id);
        let tar_com = self.buildings[id].tar_com;
        // Whether the target is an aircraft in the air.
        let airborne = self.target_legal(tar_com)
            && matches!(tar_com, Some(Target::Object(ObjectRef::Aircraft(a))) if self.aircraft[a].altitude != 0);
        let status = self.buildings[id].missions.status;
        match status {
            SAM_UNDERGROUND => {
                self.buildings[id].ready_to_commence = true;
                if self.target_legal(tar_com) {
                    let b = &mut self.buildings[id];
                    b.stage.set_rate(2);
                    b.stage.stage = 0;
                    b.missions.status = SAM_RISING;
                    return 1;
                }
                self.assign_mission(object, Mission::Guard);
            }
            SAM_RISING => {
                let legal = self.target_legal(tar_com);
                let b = &mut self.buildings[id];
                if b.stage.stage == 15 {
                    b.stage.set_rate(0);
                    b.facing = crate::dir::Facing::new(crate::dir::DIR_N);
                    b.missions.status = if legal { SAM_READY } else { SAM_LOWERING };
                }
                return 1;
            }
            SAM_READY | SAM_READY2 => {
                if !airborne {
                    self.assign_target(object, None);
                    self.buildings[id].missions.status = SAM_LOCKING;
                    return TICKS_PER_SECOND;
                }
                if !self.buildings[id].facing.is_rotating() {
                    let dir = self.direction_to(object, tar_com.expect("it is legal"));
                    let b = &mut self.buildings[id];
                    if b.facing.difference_to(dir) != 0 {
                        b.facing.desired = dir;
                    } else {
                        b.missions.status = if status == SAM_READY {
                            SAM_FIRING
                        } else {
                            SAM_FIRING2
                        };
                    }
                }
                return 1;
            }
            SAM_FIRING | SAM_FIRING2 => {
                if !airborne {
                    self.assign_target(object, None);
                    self.buildings[id].missions.status = SAM_LOCKING;
                    return 1;
                }
                match self.can_fire(object, tar_com, 0) {
                    FireError::Illegal | FireError::Cant | FireError::Range => {
                        self.assign_target(object, None);
                        self.buildings[id].missions.status = SAM_LOCKING;
                    }
                    FireError::Facing => {
                        self.buildings[id].missions.status = if status == SAM_FIRING {
                            SAM_READY
                        } else {
                            SAM_READY2
                        };
                    }
                    FireError::Ok => {
                        self.fire_at(object, tar_com, 0);
                        if status == SAM_FIRING {
                            self.buildings[id].missions.status = SAM_READY2;
                            return 1;
                        }
                        self.buildings[id].missions.status = SAM_LOCKING;
                        return TICKS_PER_SECOND * 3;
                    }
                    _ => {}
                }
                return 1;
            }
            SAM_LOCKING => {
                let b = &mut self.buildings[id];
                if !b.facing.is_rotating() {
                    if b.facing.current == crate::dir::DIR_N {
                        b.stage.set_rate(2);
                        b.stage.stage = 48;
                        b.missions.status = SAM_LOWERING;
                    } else {
                        b.facing.desired = crate::dir::DIR_N;
                    }
                }
                return 1;
            }
            SAM_LOWERING => {
                let b = &mut self.buildings[id];
                if b.stage.stage >= 63 {
                    b.stage.set_rate(0);
                    b.stage.stage = 0;
                    b.missions.status = SAM_UNDERGROUND;
                    return TICKS_PER_SECOND;
                }
                if b.stage.rate() == 0 {
                    b.stage.set_rate(2);
                }
                return 1;
            }
            _ => {}
        }
        TICKS_PER_SECOND
    }

    /// The attack mission for a building: fire when it can, turn a turret
    /// towards the target, and go back to guarding once the target is gone
    /// or out of range.
    ///
    /// port: BUILDING.CPP BuildingClass::Mission_Attack
    pub(crate) fn building_mission_attack(&mut self, id: usize) -> i32 {
        let object = ObjectRef::Building(id);
        if self.buildings[id].class().name == "SAM" {
            return self.sam_mission_attack(id);
        }
        self.buildings[id].ready_to_commence = true;
        let tar_com = self.buildings[id].tar_com;
        match self.can_fire(object, tar_com, 0) {
            FireError::Illegal | FireError::Cant | FireError::Range | FireError::Ammo => {
                self.assign_target(object, None);
                self.assign_mission(object, Mission::Guard);
                self.commence(object);
            }
            FireError::Facing => {
                let dir = self.direction_to(object, tar_com.expect("it is legal"));
                self.buildings[id].facing.desired = dir;
                return 2;
            }
            FireError::Rearm | FireError::Busy => return 1,
            FireError::Cloaked => {
                debug_assert!(false, "buildings don't cloak");
            }
            FireError::Ok => {
                self.fire_at(object, tar_com, 0);
                return 1;
            }
            // Buildings don't move or turn while firing.
            FireError::Moving | FireError::Rotating => {}
        }
        TICKS_PER_SECOND
    }
}

impl World {
    /// Damage to a building. Crossing half strength, or being hit while below
    /// it, sets small fires on some of its cells (more, and bigger, from
    /// fire); an armed building (but the SAM site) with nothing in range
    /// turns on an enemy that hurts it, if the computer owns it.
    ///
    /// Destroyed, it leaves a crater in each cell, with fires and a fireball,
    /// and its rubble a few frames later.
    ///
    /// A hit on one of the player's buildings springs the player's
    /// "attacked" triggers, at most once every 70 seconds.
    ///
    /// The computer calls defenders to an unarmed building that is hit (see
    /// [`World::base_is_attacked`]).
    ///
    /// Not ported yet: the temple's weakness to the ion cannon, and the oil
    /// pump's fire.
    ///
    /// port: BUILDING.CPP BuildingClass::Take_Damage
    pub(crate) fn building_take_damage(
        &mut self,
        id: usize,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let object = ObjectRef::Building(id);
        if source == Some(object) {
            return DamageResult::None;
        }
        if let Some(source) = source {
            self.base_is_attacked(object, source);
        }
        let class = self.buildings[id].class();
        let house = self.buildings[id].house;
        // Underground, the SAM site takes half (and a point).
        if class.name == "SAM" && self.buildings[id].missions.status == SAM_UNDERGROUND {
            *damage = *damage / 2 + 1;
        }
        let result = self.techno_take_damage(object, damage, distance, warhead, source);
        match result {
            DamageResult::Destroyed => {
                // A harvester inside goes with it. (The original has the
                // building, not the harvester, let go of everything.)
                while let Some(&inside) = self.buildings[id].cargo.first() {
                    self.buildings[id].cargo.remove(0);
                    self.detach_all(object, true);
                    if let ObjectRef::Unit(u) = inside {
                        self.delete_unit(u);
                    }
                }
                // A crater in each cell, maybe fires, and a fireball.
                let coord = self.buildings[id].coord;
                self.sound_effect("XPLOBIG4", coord);
                let cell = i32::from(self.buildings[id].cell());
                for &offset in class.occupy {
                    let at = cell_coord((cell + i32::from(offset)) as CellNumber);
                    let crater = self.rand.irandom(0, 5) as i8;
                    self.create_smudge(SMUDGE_CRATER1 + crater, at);
                    if self.rand.irandom(0, 1) == 0 {
                        // The compiler evaluates the arguments right to left.
                        let loops = self.rand.irandom(1, 3) as i8;
                        let delay = self.rand.irandom(0, 7) as u8;
                        let spot = self.coord_scatter(at, 0x0080);
                        self.create_anim(ANIM_FIRE_SMALL, spot, delay, loops);
                        if self.rand.irandom(0, 1) == 0 {
                            let loops = self.rand.irandom(1, 3) as i8;
                            let delay = self.rand.irandom(0, 7) as u8;
                            let spot = self.coord_scatter(at, 0x0040);
                            self.create_anim(ANIM_FIRE_MED, spot, delay, loops);
                        }
                    }
                    let delay = self.rand.irandom(0, 3) as u8;
                    let spot = self.coord_scatter(at, 0x0040);
                    self.create_anim(ANIM_FBALL1, spot, delay, 1);
                }
                // It crumbles; the rubble is left eight frames on (at once
                // if it was being sold).
                self.sound_effect("CRUMBLE", coord);
                // The finale remembers whether this was the temple, by the
                // ion cannon (which isn't ported yet).
                self.temple_ioned = class.name == "TMPL" && warhead == crate::combat::WARHEAD_PB;
                let frame = self.frame;
                let b = &mut self.buildings[id];
                if b.missions.current == Some(Mission::Deconstruction) {
                    b.count_down = Countdown::new(frame, 0);
                    b.stage.set_rate(0);
                } else {
                    b.count_down = Countdown::new(frame, 8);
                }
                // (An early win, which ends the game when a house loses its
                // last building, is off.)
            }
            DamageResult::Half | DamageResult::Major => {
                debug_assert!(class.name != "V19", "the oil pump's fire isn't ported");
                let coord = self.buildings[id].coord;
                self.sound_effect("XPLOBIG4", coord);
                let cell = i32::from(self.buildings[id].cell());
                for &offset in class.occupy {
                    let at = cell_coord((cell + i32::from(offset)) as CellNumber);
                    let anim = if warhead == WARHEAD_FIRE {
                        match self.rand.irandom(0, 13) {
                            0..=4 => {
                                let loops = self.rand.irandom(1, 3) as i8;
                                let at = self.coord_scatter(at, 0x0060);
                                self.create_anim(ANIM_ON_FIRE_SMALL, at, 0, loops)
                            }
                            5..=7 => {
                                let loops = self.rand.irandom(1, 3) as i8;
                                let at = self.coord_scatter(at, 0x0060);
                                self.create_anim(ANIM_ON_FIRE_MED, at, 0, loops)
                            }
                            8 => {
                                let at = self.coord_scatter(at, 0x0060);
                                self.create_anim(ANIM_ON_FIRE_BIG, at, 0, 1)
                            }
                            _ => None,
                        }
                    } else if self.rand.irandom(0, 1) == 0 {
                        // The compiler evaluates the arguments right to left.
                        let loops = self.rand.irandom(1, 3) as i8;
                        let delay = self.rand.irandom(0, 7) as u8;
                        let at = self.coord_scatter(at, 0x0060);
                        self.create_anim(ANIM_FIRE_SMALL, at, delay, loops)
                    } else {
                        None
                    };
                    if let Some(a) = anim {
                        self.anim_attach_to(a, object);
                    }
                }
            }
            DamageResult::Light | DamageResult::None => {}
        }
        if let Some(source) = source
            && result != DamageResult::None
        {
            self.house_attacked(house);
            let b = &self.buildings[id];
            if class.name != "SAM"
                && !self.is_ally(house, self.owner_of(source))
                && class.primary != WEAPON_NONE
                && (!self.target_legal(b.tar_com)
                    || !self.in_range_target(object, b.tar_com, 0, true))
            {
                // (Smart defence is off in a campaign.)
                if !matches!(source, ObjectRef::Aircraft(_)) && !self.is_human(house) {
                    self.assign_target(object, Some(Target::Object(source)));
                } else if !self.buildings[id].facing.is_rotating() {
                    // Random_Pick(DIR_N, DIR_MAX), DIR_MAX being 254.
                    let dir = self.rand.irandom(0, 254) as u8;
                    self.buildings[id].facing.desired = dir;
                }
            }
        }
        result
    }
}

impl World {
    /// One of the house's buildings has been hit: if it is the player's,
    /// and the warning isn't being held off, the base-under-attack warning
    /// and the house's "attacked" triggers. A trigger removed
    /// while they spring has the next one skipped, as in the original.
    ///
    /// port: HOUSE.CPP HouseClass::Attacked
    pub(crate) fn house_attacked(&mut self, house: House) {
        let frame = self.frame;
        if !self.houses[house as usize]
            .speak_attack_delay
            .expired(frame)
            || house != self.scenario.player
        {
            return;
        }
        self.speak("BASE_UNDER_ATTACK");
        let delay = self.normalize_delay(TICKS_PER_SECOND * 30 + TICKS_PER_SECOND * 5);
        self.houses[house as usize].speak_attack_delay = Countdown::new(frame, delay);
        let mut index = 0;
        while index < self.house_triggers[house as usize].len() {
            let id = self.house_triggers[house as usize][index];
            self.spring_house_trigger(id, crate::trigger::Event::Attacked, house, 0);
            index += 1;
        }
    }
}

/// C++ `ANIM_FBALL1`.
const ANIM_FBALL1: i8 = 0;

impl World {
    /// Clears away a destroyed building: it comes off the map, then leaves
    /// its rubble, and is gone.
    ///
    /// port: BUILDING.CPP BuildingClass::AI (Strength 0),
    /// BuildingClass::~BuildingClass
    pub(crate) fn building_crumble(&mut self, id: usize) {
        self.building_limbo(id);
        self.drop_debris(id);
        self.buildings.retire(id);
    }

    /// Takes a building off the map: it stops using and making power, lets
    /// go of everything, and takes its concrete with it.
    ///
    /// port: BUILDING.CPP BuildingClass::Limbo, OBJECT.CPP ObjectClass::Limbo,
    /// BuildingClass::Mark (MARK_UP), SMUDGE.CPP SmudgeClass::Disown
    pub(crate) fn building_limbo(&mut self, id: usize) {
        let object = ObjectRef::Building(id);
        let b = &self.buildings[id];
        // BuildingClass::Limbo.
        let house = b.house;
        let h = house as usize;
        if let Some(kind) = b.class().to_build {
            self.houses[h].factory_count[kind as usize] -= 1;
        }
        self.houses[h].is_recalc_needed = true;
        // The sidebar, told it's gone (it is still on the map for now).
        if house == self.scenario.player && self.scenario_init == 0 {
            self.buildings[id].is_in_limbo = true;
            self.sidebar_recalc();
            self.buildings[id].is_in_limbo = false;
        }
        let b = &self.buildings[id];
        self.power[h] -= b.power_output();
        self.drain[h] -= i32::from(b.class().drain);
        let capacity = i32::from(b.class().capacity);
        self.adjust_capacity(house, -capacity, true);
        // RadioClass::Limbo: goodbye to its contact.
        self.transmit(object, crate::harvest::Radio::OverOut, None);
        // ObjectClass::Limbo.
        self.detach_all(object, true);
        self.mark_threat(object, false);
        self.pick_up(object);
        // BuildingClass::Mark (MARK_UP): its concrete goes too, except under
        // a wall.
        self.disown_bib(id);
        self.layer.remove(object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
    }

    /// Takes up the building's concrete, except under a wall.
    ///
    /// port: SMUDGE.CPP SmudgeClass::Disown
    pub(crate) fn disown_bib(&mut self, id: usize) {
        let class = self.buildings[id].class();
        let origin = i32::from(self.buildings[id].cell());
        if let Some((bib, at)) = crate::building::bib_and_offset(class, origin) {
            for h in 0..i32::from(bib.height) {
                for w in 0..i32::from(bib.width) {
                    let n = (at + w + h * 64) as usize;
                    let c = &mut self.cells[n];
                    if !c.overlay_type().is_some_and(|o| o.is_wall) {
                        c.smudge = -1;
                        c.smudge_data = 0;
                        c.owner = None;
                    }
                }
            }
        }
    }

    /// What's left of a destroyed building, cell by cell: sometimes a
    /// survivor, who runs and then hunts (or guards, for the player); smoke
    /// half the time; and a scorch mark or a crater. A building sold before
    /// it was destroyed has already let its crew out.
    ///
    /// Not ported yet: Dr. Chan in the Nod mission, and the survivors who
    /// attack whoever planted the explosives that blew the building up
    /// (there are no commandos yet).
    ///
    /// port: BUILDING.CPP BuildingClass::Drop_Debris, BuildingClass::Crew_Type,
    /// TECHNO.CPP TechnoClass::Crew_Type
    fn drop_debris(&mut self, id: usize) {
        let b = &self.buildings[id];
        let class = b.class();
        let house = b.house;
        debug_assert!(
            class.name != "MISS",
            "the mission building's Dr. Chan isn't ported"
        );
        let cell = i32::from(b.cell());
        // (A building blown up by a commando's charge, WhomToRepay, isn't
        // ported.) A captured one's crew rarely survive.
        let odds = if self.buildings[id].is_captured { 8 } else { 2 };
        for &offset in class.occupy {
            let newcell = (cell + i32::from(offset)) as CellNumber;
            let at = cell_coord(newcell);
            // (The house isn't about to blow up: winning and losing aren't
            // ported.)
            if !self.buildings[id].is_survivorless && self.rand.irandom(0, odds) == 1 {
                let crew = self.building_crew_type(id);
                let crew = td_data::InfantryType::get(crew).expect("crew types exist");
                if let Some(i) = self.create_infantry(crew, house) {
                    // A civilian from a building that can be built is one
                    // of its technicians.
                    self.infantry[i].is_technician =
                        self.buildup_art[class.id as usize] && crew.is_civilian;
                    if self.infantry_unlimbo(i, at, crate::dir::DIR_N, true) {
                        let max = i32::from(self.infantry[i].class().strength);
                        self.infantry[i].strength = self.rand.irandom(5, max) as i16;
                        self.infantry_scatter(i, 0, true, false);
                        let mission = if self.is_human(house) {
                            Mission::Guard
                        } else {
                            Mission::Hunt
                        };
                        self.assign_mission(ObjectRef::Infantry(i), mission);
                    } else {
                        self.infantry.free(i);
                    }
                }
            }
            if self.rand.irandom(0, 5) <= 2 {
                // The compiler evaluates the arguments right to left.
                let loops = self.rand.irandom(1, 2) as i8;
                let delay = self.rand.irandom(0, 5) as u8;
                let spot = self.coord_scatter(at, 0x0050);
                self.create_anim(ANIM_SMOKE_M, spot, delay, loops);
            }
            if self.rand.irandom(0, 3) == 0 {
                let scorch = self.rand.irandom(0, 5) as i8;
                self.create_smudge(SMUDGE_SCORCH1 + scorch, at);
            } else {
                let crater = self.rand.irandom(0, 5) as i8;
                let spot = self.coord_scatter(at, 0x0080);
                self.create_smudge(SMUDGE_CRATER1 + crater, spot);
            }
        }
    }

    /// The soldier who runs out of a destroyed building: a rifleman, now and
    /// then a civilian from an unarmed building (always from a Tiberium
    /// silo), and any civilian from a neutral one.
    ///
    /// An engineer sometimes runs out of the player's construction yard,
    /// unless it was captured.
    pub(crate) fn building_crew_type(&mut self, id: usize) -> i8 {
        const E1: i8 = 0;
        // The engineer, E6 in scenarios (C++ `INFANTRY_E7`).
        const E7: i8 = 5;
        const C1: i8 = 7;
        const C7: i8 = 13;
        const C9: i8 = 15;
        let b = &self.buildings[id];
        let class = b.class();
        let house = b.house;
        let captured = b.is_captured;
        match class.name {
            "SILO" => return if self.rand.irandom(0, 1) == 0 { C1 } else { C7 },
            "FACT" if !captured && self.is_human(house) && self.rand.irandom(0, 3) == 0 => {
                return E7;
            }
            _ => {}
        }
        if self.act_like(house) == crate::house::House::Neutral {
            return self.rand.irandom(i32::from(C1), i32::from(C9)) as i8;
        }
        if class.primary == WEAPON_NONE && self.rand.irandom(0, 6) == 1 {
            return if self.rand.irandom(0, 1) == 0 { C1 } else { C7 };
        }
        E1
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use crate::coord::{Coordinate, coord_x, coord_y};
    use crate::house::House;
    use crate::layer::ObjectRef;
    use crate::target::Target;
    use crate::world::World;

    #[test]
    fn power_fraction_is_output_over_use() {
        let mut world = World::for_tests(Theater::Temperate);
        let h = House::Bad as usize;
        assert_eq!(world.power_fraction(House::Bad), 0, "no power at all");
        world.power[h] = 100;
        assert_eq!(world.power_fraction(House::Bad), 0x100, "nothing uses it");
        world.drain[h] = 170;
        assert_eq!(
            world.power_fraction(House::Bad),
            150,
            "an obelisk and a tower on 100"
        );
        world.power[h] = 200;
        assert!(world.power_fraction(House::Bad) >= 0x100);
    }

    #[test]
    fn a_guard_tower_fires_from_its_gun_pointed_at_the_target() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1558,0,Guard,192,None\r\n1=GoodGuy,E1,256,1492,0,Guard,192,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,GTWR,256,1555,0,None\r\n",
        );
        let mut world = World::for_scenario("TOWER", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        let tower = ObjectRef::Building(0);
        let target = Some(Target::Object(ObjectRef::Infantry(1)));
        // The tower only takes a target in range.
        world.assign_target(tower, target);
        assert_eq!(world.buildings[0].tar_com, target);
        // Where the real game puts its first muzzle flash (TOWER.INI, tick 2).
        let at = |c: Coordinate| (coord_x(c), coord_y(c));
        assert_eq!(at(world.fire_coord(tower, 0)), (5042, 6186));
    }
}
