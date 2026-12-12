//! Infantry: placement from a scenario's `[INFANTRY]` section, and each
//! soldier's turn. Up to five soldiers share a cell, one in each of its spots
//! (centre and four corners).
//!
//! port: INFANTRY.CPP InfantryClass

use td_data::{
    DO_COUNT, DO_CRAWL, DO_EXPLOSION_DEATH, DO_EXPLOSION2_DEATH, DO_FIRE_DEATH, DO_FIRE_PRONE,
    DO_FIRE_WEAPON, DO_GESTURE1, DO_GESTURE2, DO_GET_UP, DO_GRENADE_DEATH, DO_GUN_DEATH, DO_IDLE1,
    DO_IDLE2, DO_KICK_DEATH, DO_LIE_DOWN, DO_PRONE, DO_PUNCH_DEATH, DO_SALUTE1, DO_SALUTE2,
    DO_STAND_GUARD, DO_STAND_READY, DO_WALK, InfantryType, WEAPON_NONE,
};
use td_formats::{Profile, atoi, strtok};

use crate::anim::{ANIM_ART_EXP1, ANIM_CHEM_BALL, ANIM_NAPALM1};
use crate::combat::{
    Arms, DamageResult, FireError, WARHEAD_AP, WARHEAD_FEEDME, WARHEAD_FIRE, WARHEAD_FIST,
    WARHEAD_FOOT, WARHEAD_HE, WARHEAD_LASER, WARHEAD_PB,
};
use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell, direction8, spot_index};
use crate::dir::Dir;
use crate::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use crate::foot::Foot;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::{Countdown, Mission, Missions};
use crate::stage::Stage;
use crate::target::Target;
use crate::world::{INFANTRY_MAX, World};

impl World {
    /// A soldier's turn: its mission, reloading and animation frame (the
    /// parts of `TechnoClass::AI` ported so far), then its own logic: fear,
    /// firing, the end of its animation (and of a dying soldier), and walking.
    ///
    /// Not ported yet: unloading, and boxing. (Soldiers only cloak with a
    /// multiplayer crate.)
    ///
    /// port: INFANTRY.CPP InfantryClass::AI, TECHNO.CPP TechnoClass::AI
    pub(crate) fn infantry_ai(&mut self, id: usize) {
        let object = ObjectRef::Infantry(id);
        self.mission_ai(object);
        let soldier = &mut self.infantry[id];
        if soldier.arms.arm != 0 {
            soldier.arms.arm -= 1;
        }
        soldier.stage.graphic_logic();

        if soldier.is_firing && soldier.stage.rate() == 0 {
            soldier.is_firing = false;
        }

        // A soldier left on guard outside the map, in no team, goes away.
        if soldier.foot.team.is_none()
            && soldier.missions.current == Some(Mission::Guard)
            && !self.bounds.contains(i32::from(soldier.cell()))
        {
            self.foot_stun(object);
            self.delete_infantry(id);
            return;
        }

        // A soldier standing between moves takes up any new orders.
        let frame = self.frame;
        let soldier = &mut self.infantry[id];
        if !soldier.foot.is_driving
            && soldier
                .doing
                .is_none_or(|d| MASTER_DO_CONTROLS[d].interrupt)
        {
            soldier.missions.commence(frame);
        }

        // Fear fades. A frightened soldier lies down (unless walking, but
        // pinned down by suppression he does that too), and gets up once
        // calm.
        let suppression = self.rules.suppression;
        let soldier = &mut self.infantry[id];
        if soldier.fear != 0 {
            let class = soldier.class();
            if class.name != "C10" {
                soldier.fear -= 1;
                if soldier.fear == 0 && soldier.arms.ammo == 0 && class.primary != WEAPON_NONE {
                    soldier.arms.ammo = i32::from(class.ammo);
                }
            }
            if soldier.is_prone {
                if soldier.fear < FEAR_ANXIOUS && !soldier.rocketeer.is_set_up {
                    self.infantry_do_action(id, DO_GET_UP, false);
                }
            } else if soldier.fear >= FEAR_ANXIOUS
                && ((soldier.nav_com.is_none() && !soldier.foot.is_driving) || suppression)
            {
                // (Without defender advantage it would lie down on the move
                // too; the option is on in a campaign.)
                self.infantry_do_action(id, DO_LIE_DOWN, false);
            }
        }

        // Not in the original: with long guns, a rocket soldier sets up.
        self.rocketeer_ai(id);

        // Nor this: a drone team sends up its drone.
        self.pilot_ai(id);

        // A frightened civilian runs.
        let soldier = &self.infantry[id];
        if soldier.class().is_fraidy_cat
            && soldier.fear > FEAR_ANXIOUS
            && !soldier.foot.is_driving
            && soldier.nav_com.is_none()
        {
            self.infantry_scatter(id, 0, false, false);
        }

        // One standing guard on a building steps off it.
        let soldier = &self.infantry[id];
        if !soldier.is_firing
            && !soldier.foot.is_driving
            && matches!(
                soldier.missions.current,
                Some(Mission::Guard | Mission::GuardArea)
            )
            && soldier.missions.queued.is_none()
            && self.cells[usize::from(soldier.cell())].building
        {
            self.infantry_scatter(id, 0, true, true);
        }

        // A soldier who made a kill celebrates once things are quiet.
        let soldier = &self.infantry[id];
        if soldier.nav_com.is_none()
            && !soldier.is_prone
            && soldier.is_stoked
            && soldier.comment.expired(self.frame)
        {
            self.infantry[id].is_stoked = false;
            let gesture = if self.rand.irandom(0, 1) == 0 {
                DO_GESTURE1
            } else {
                DO_GESTURE2
            };
            self.infantry_do_action(id, gesture, false);
            if self.infantry[id].class().name == "RMBO" {
                const QUIPS: [&str; 4] =
                    ["RAMBO_LEFTY", "RAMBO_LAUGH", "RAMBO_COMIN", "RAMBO_TUFF"];
                let quip = QUIPS[self.sim_random.irandom(0, 3) as usize];
                let coord = self.infantry[id].coord;
                self.sound_effect(quip, coord);
            }
        }

        // Fire when ready: start the firing animation, facing the target.
        let tar_com = self.infantry[id].tar_com;
        if self.can_fire(object, tar_com, 0) == FireError::Ok {
            let todo = if self.infantry[id].is_prone {
                DO_FIRE_PRONE
            } else {
                DO_FIRE_WEAPON
            };
            self.infantry_do_action(id, todo, false);
            let target = self.target_coord(tar_com.expect("can fire at a legal target"));
            let soldier = &mut self.infantry[id];
            soldier.is_firing = true;
            soldier.facing = direction8(soldier.coord, target);
            if soldier.tar_com == soldier.nav_com {
                soldier.nav_com = None;
                soldier.foot.path[0] = crate::path::END;
            }
        }

        // The shot leaves at the animation's launch frame.
        let soldier = &self.infantry[id];
        let class = soldier.class();
        let firestage = if soldier.is_prone {
            class.prone_launch
        } else {
            class.fire_launch
        };
        if soldier.is_firing && soldier.stage.stage == u16::from(firestage) {
            let tar_com = soldier.tar_com;
            let coord = soldier.coord;
            self.fire_at(object, tar_com, 0);
            // A grenade warns those where it will land, who may run.
            if class.primary == WEAPON_GRENADE
                && let Some(t) = tar_com
            {
                let cell = coord_cell(self.target_coord(t));
                self.incoming(cell, coord, true, false);
            }
        }

        // At the end of an animation (or before the first), walk, crawl,
        // stand or lie; a dying soldier is gone.
        let soldier = &self.infantry[id];
        let finished = match soldier.doing {
            None => true,
            Some(d) => usize::from(soldier.stage.stage) >= usize::from(class.do_controls[d].count),
        };
        if finished {
            match soldier.doing {
                Some(
                    DO_PUNCH_DEATH | DO_KICK_DEATH | DO_GUN_DEATH | DO_EXPLOSION_DEATH
                    | DO_EXPLOSION2_DEATH | DO_GRENADE_DEATH | DO_FIRE_DEATH,
                ) => {
                    self.delete_infantry(id);
                    return;
                }
                _ => {
                    let next = match (soldier.foot.is_driving, soldier.is_prone) {
                        (true, true) => DO_CRAWL,
                        (true, false) => DO_WALK,
                        (false, true) => DO_PRONE,
                        (false, false) => DO_STAND_READY,
                    };
                    self.infantry_do_action(id, next, true);
                }
            }
        }

        if !self.infantry[id].is_firing {
            self.infantry_movement(id);
        }
    }

    /// Starts an animation, unless the current one can't be cut short (and
    /// `force` isn't set). Returns whether it started. Lying down and getting
    /// up change whether the soldier is prone; a dead soldier stops walking.
    ///
    /// Not ported yet: boxing.
    ///
    /// port: INFANTRY.CPP InfantryClass::Do_Action
    pub(crate) fn infantry_do_action(&mut self, id: usize, todo: usize, force: bool) -> bool {
        let doing = self.infantry[id].doing;
        let may = match doing {
            None => true,
            Some(d) => force || MASTER_DO_CONTROLS[d].interrupt,
        };
        if doing == Some(todo) || !may {
            return false;
        }
        let rate = i32::from(MASTER_DO_CONTROLS[todo].rate);
        let rate = if todo == DO_IDLE1 || todo == DO_IDLE2 {
            self.normalize_delay(rate)
        } else {
            rate
        };
        let soldier = &mut self.infantry[id];
        soldier.doing = Some(todo);
        soldier.stage.set_rate(rate as u8);
        soldier.stage.stage = 0;
        if soldier.strength == 0 {
            self.infantry_stop_driver(id);
        }
        let soldier = &mut self.infantry[id];
        match todo {
            DO_LIE_DOWN => soldier.is_prone = true,
            DO_GET_UP => soldier.is_prone = false,
            _ => {}
        }
        true
    }

    /// Damage to a soldier. Lying down halves it. One that dies drops
    /// everything and plays the death that suits the weapon; one that lives
    /// may run from the shooter, and is frightened.
    ///
    /// The flamethrower, grenadier and chem warrior blow up when they die,
    /// and a hit on a flamethrower that leaves him alive does 5 more.
    ///
    /// Not ported yet: the visceroid healing on a kill, and boxing.
    ///
    /// port: INFANTRY.CPP InfantryClass::Take_Damage
    pub(crate) fn infantry_take_damage(
        &mut self,
        id: usize,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let object = ObjectRef::Infantry(id);
        self.infantry[id].is_firing = false;
        if self.infantry[id].is_prone && *damage != 0 {
            *damage >>= 1;
        }
        let mut res = self.foot_take_damage(object, damage, distance, warhead, source);
        // The flamethrower's fuel tank: any hit that leaves him alive does 5
        // more.
        if *damage != 0 && res != DamageResult::Destroyed && self.infantry[id].class().name == "E4"
        {
            *damage = 5;
            let newres = self.foot_take_damage(object, damage, distance, warhead, source);
            res = res.max(newres);
        }
        if res == DamageResult::None {
            return res;
        }
        if res == DamageResult::Destroyed {
            self.death_announcement(object, source);
            self.infantry_stop_driver(id);
            self.foot_stun(object);
            let frame = self.frame;
            let missions = &mut self.infantry[id].missions;
            missions.current = None;
            missions.assign(Mission::Guard);
            missions.commence(frame);
            // The flamethrower, grenadier and chem warrior blow up.
            let name = self.infantry[id].class().name;
            let coord = self.infantry[id].coord;
            let blast = match name {
                "E4" => Some((ANIM_NAPALM1, 80, WARHEAD_FIRE)),
                "E2" => Some((ANIM_ART_EXP1, 30, WARHEAD_HE)),
                "E5" => Some((ANIM_CHEM_BALL, 80, WARHEAD_HE)),
                _ => None,
            };
            if let Some((anim, strength, warhead)) = blast {
                self.create_anim(anim, coord, 0, 1);
                self.explosion_damage(coord, strength, None, warhead);
            }
            // The scream; Rambo yells instead. Burning, it's a yell.
            let (scream, yell) = if name == "RMBO" {
                ("RAMBO_YELL", "RAMBO_YELL")
            } else {
                let first = td_data::SoundEffect::number("SCREAM1").expect("a scream");
                let last = td_data::SoundEffect::number("SCREAM5").expect("a scream");
                let pick = self.sim_random.irandom(first as i32, last as i32) as usize;
                (td_data::SOUND_EFFECTS[pick].name, "YELL1")
            };
            let burnt = matches!(warhead, WARHEAD_PB | WARHEAD_LASER | WARHEAD_FIRE);
            self.sound_effect(if burnt { yell } else { scream }, coord);
            let death = match warhead {
                WARHEAD_HE => DO_EXPLOSION_DEATH,
                WARHEAD_AP => DO_GRENADE_DEATH,
                WARHEAD_PB | WARHEAD_LASER | WARHEAD_FIRE => DO_FIRE_DEATH,
                WARHEAD_FIST => DO_PUNCH_DEATH,
                WARHEAD_FOOT => DO_KICK_DEATH,
                _ => {
                    debug_assert!(warhead != WARHEAD_FEEDME, "the visceroid isn't ported");
                    DO_GUN_DEATH
                }
            };
            self.infantry_do_action(id, death, true);
            return res;
        }
        if let Some(s) = source {
            let threat = self.coord_of(s);
            self.infantry_scatter(id, threat, false, false);
        }
        let ratio = cardinal_to_fixed(
            u32::from(self.infantry[id].class().strength),
            self.infantry[id].strength as u32,
        );
        let soldier = &mut self.infantry[id];
        if source.is_some() && soldier.fear < FEAR_SCARED {
            soldier.fear = if soldier.class().is_fraidy_cat {
                FEAR_PANIC
            } else {
                FEAR_SCARED
            };
        } else {
            let mut morefear = i32::from(FEAR_ANXIOUS);
            if ratio > 0x0080 {
                morefear /= 4;
            }
            soldier.fear = (i32::from(soldier.fear) + morefear).min(i32::from(FEAR_MAXIMUM)) as u8;
        }
        res
    }

    /// A kill: now and then (always for Rambo) the soldier is pleased with
    /// itself, and celebrates two seconds later.
    ///
    /// port: INFANTRY.CPP InfantryClass::Made_A_Kill, CREW.H
    /// CrewClass::Made_A_Kill
    pub(crate) fn infantry_made_a_kill(&mut self, id: usize) {
        let kills = self.infantry[id].arms.kills;
        if self.infantry[id].class().name == "RMBO" || self.rand.irandom(0, 5) < kills {
            let frame = self.frame;
            let soldier = &mut self.infantry[id];
            soldier.is_stoked = true;
            soldier.comment = Countdown::new(frame, crate::logic::TICKS_PER_SECOND * 2);
        }
        self.infantry[id].arms.kills += 1;
    }

    /// Runs from `threat` (or from the middle of the cell when 0) to a
    /// neighbouring cell. Only a civilian runs unless `forced`; a soldier
    /// with a target stays put unless forced; and the player's soldiers don't
    /// scatter on their own in a campaign unless `nokidding`. Every free
    /// neighbouring cell is tried in turn and the last one wins.
    ///
    /// port: INFANTRY.CPP InfantryClass::Scatter
    pub(crate) fn infantry_scatter(
        &mut self,
        id: usize,
        threat: Coordinate,
        forced: bool,
        nokidding: bool,
    ) {
        let soldier = &self.infantry[id];
        let class = soldier.class();
        let mut forced = forced;
        if soldier.foot.is_driving || soldier.nav_com.is_some() {
            forced = false;
        }
        if !class.is_fraidy_cat && self.target_legal(soldier.tar_com) && !forced {
            return;
        }
        if soldier
            .doing
            .is_some_and(|d| !MASTER_DO_CONTROLS[d].interrupt)
        {
            return;
        }
        // Scattering is off in a campaign.
        if !nokidding && self.is_human(soldier.house) && !forced {
            return;
        }
        if !(forced || class.is_fraidy_cat) {
            return;
        }
        let coord = soldier.coord;
        let toface = if threat != 0 {
            crate::dir::dir_facing(direction8(threat, coord)) as i32
        } else {
            let sub = coord & 0x00FF_00FF;
            if sub != 0x0080_0080 {
                crate::dir::dir_facing(crate::coord::desired_facing8(
                    0x0080,
                    0x0080,
                    crate::coord::coord_x(sub) as i32,
                    crate::coord::coord_y(sub) as i32,
                )) as i32
            } else {
                crate::dir::dir_facing(soldier.facing) as i32
            }
        };
        let toface = toface + (self.rand.irandom(0, 4) - 2);
        let cell = i32::from(coord_cell(coord));
        for face in 0..8 {
            let newcell = crate::path::adjacent(cell, ((toface + face) & 7) as i8);
            if self.bounds.contains(newcell)
                && self.infantry_can_enter_cell(id, newcell) == crate::path::MoveType::Ok
            {
                // (Soldiers don't avoid Tiberium.)
                self.assign_mission(ObjectRef::Infantry(id), Mission::Move);
                self.assign_destination(
                    ObjectRef::Infantry(id),
                    Some(Target::Cell(newcell as CellNumber)),
                );
            }
        }
    }

    /// Something is about to land on the cell (a grenade, or a tank driving
    /// in): those in it may scatter. The computer's do; the player's only when
    /// `nokidding` (scattering is off in a campaign).
    ///
    /// port: CELL.CPP CellClass::Incoming
    pub(crate) fn incoming(
        &mut self,
        cell: CellNumber,
        threat: Coordinate,
        forced: bool,
        nokidding: bool,
    ) {
        let occupiers: Vec<ObjectRef> = self.occupiers(cell).collect();
        for object in occupiers {
            let computer = World::is_techno(object)
                && self.owner_of(object).is_some_and(|h| !self.is_human(h));
            if nokidding || self.special_is_scatter || computer {
                match object {
                    ObjectRef::Infantry(i) => self.infantry_scatter(i, threat, forced, nokidding),
                    ObjectRef::Unit(i) => self.unit_scatter(i, threat, forced, nokidding),
                    // Buildings don't move. (Landed aircraft aren't on the
                    // map's cells.)
                    _ => {}
                }
            }
        }
    }

    /// A new soldier for the house, not yet on the map: `new InfantryClass`,
    /// which rolls for a lemon. None if every slot is taken.
    ///
    /// port: INFANTRY.CPP InfantryClass::InfantryClass
    pub(crate) fn create_infantry(&mut self, class: &InfantryType, house: House) -> Option<usize> {
        if self.infantry.len() >= INFANTRY_MAX {
            return None;
        }
        let is_a_lemon = self.roll_lemon(house);
        // ObjectClass starts it at a bogus coordinate, all ones.
        let mut soldier = Infantry::new(class, house, 0xFFFF_FFFF, 0, self.frame);
        soldier.is_a_lemon = is_a_lemon;
        self.infantry.alloc(soldier).ok()
    }

    /// Puts a new soldier on the map at the free spot nearest `coord`, if it
    /// may stand there, facing `dir`, and starts it on its idle mission. The
    /// computer's soldiers with no sight that the player can't see stay
    /// undiscovered. While a scenario loads (`scenario_init`, which a
    /// destroyed building's survivors are placed under too) any spot will do
    /// and nothing stops it.
    ///
    /// port: INFANTRY.CPP InfantryClass::Unlimbo, FOOT.CPP FootClass::Unlimbo,
    /// TECHNO.CPP TechnoClass::Unlimbo, OBJECT.CPP ObjectClass::Unlimbo
    pub(crate) fn infantry_unlimbo(
        &mut self,
        id: usize,
        coord: Coordinate,
        dir: Dir,
        scenario_init: bool,
    ) -> bool {
        let coord = self.closest_free_spot(coord, scenario_init);
        if coord == 0 {
            return false;
        }
        let cell = coord_cell(coord);
        self.infantry[id].coord = coord;
        if !scenario_init
            && self.infantry_can_enter_cell(id, i32::from(cell)) != crate::path::MoveType::Ok
        {
            return false;
        }
        let object = ObjectRef::Infantry(id);
        self.foot_mark(object, true);
        self.layer_add(object);
        self.logic.push(object);
        // TechnoClass::Unlimbo.
        self.infantry[id].facing = dir;
        self.infantry_enter_idle_mode(id);
        let frame = self.frame;
        self.infantry[id].missions.commence(frame);
        self.infantry[id].foot.is_locked = self.bounds.contains(i32::from(cell));
        // FootClass::Unlimbo.
        let house = self.infantry[id].house;
        self.revealed(object, house);
        self.infantry[id].foot.path[0] = crate::path::END;
        // InfantryClass::Unlimbo.
        let player = self.scenario.player;
        if self.infantry[id].class().sight_range == 0
            && !self.is_human(house)
            && !self.cells[usize::from(cell)].is_visible(player)
        {
            self.infantry[id].discovered &= !player.bit();
        }
        self.set_occupy_bit(id, coord);
        true
    }

    /// Takes a soldier off the map (it must be on it), as into a transport:
    /// it stops, lets go of
    /// its spot and of any radio contact, leaves its team and the selection,
    /// and every object lets go of it.
    ///
    /// port: INFANTRY.CPP InfantryClass::Limbo, FOOT.CPP FootClass::Limbo,
    /// RADIO.CPP RadioClass::Limbo, OBJECT.CPP ObjectClass::Limbo
    pub(crate) fn infantry_limbo(&mut self, id: usize) {
        let object = ObjectRef::Infantry(id);
        self.infantry_stop_driver(id);
        let coord = self.infantry[id].coord;
        self.clear_occupy_bit(coord);
        self.leave_team(object);
        self.transmit(object, crate::harvest::Radio::OverOut, None);
        self.detach_all(object, true);
        self.foot_mark(object, false);
        self.layer.remove(object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
    }

    /// Takes a soldier off the map and frees its slot: it lets go of its spot
    /// and every object lets go of it.
    ///
    /// port: INFANTRY.CPP InfantryClass::~InfantryClass, InfantryClass::Limbo,
    /// OBJECT.CPP ObjectClass::Limbo
    pub(crate) fn delete_infantry(&mut self, id: usize) {
        let object = ObjectRef::Infantry(id);
        self.infantry_stop_driver(id);
        let coord = self.infantry[id].coord;
        self.clear_occupy_bit(coord);
        self.detach_all(object, true);
        if self.infantry[id].foot.is_down {
            self.infantry[id].foot.is_down = false;
            self.mark_threat(object, false);
        }
        self.pick_up(object);
        self.layer.remove(object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
        self.infantry.retire(id);
    }

    /// A soldier standing about does something now and then: salutes,
    /// gestures, stretches, or turns to look another way.
    ///
    /// A frightened computer civilian runs instead, and now and then one
    /// wanders off. Moebius and the player's Rambo sometimes speak.
    ///
    /// port: INFANTRY.CPP InfantryClass::Random_Animate
    pub(crate) fn infantry_random_animate(&mut self, id: usize) {
        let soldier = &self.infantry[id];
        if soldier.foot.is_driving
            || soldier.is_prone
            || !matches!(soldier.doing, Some(DO_STAND_GUARD | DO_STAND_READY))
            || soldier.is_firing
            || soldier.pilot.post.is_some()
            || soldier.pilot.drone.is_some()
        {
            return;
        }
        let class = soldier.class();
        let house = soldier.house;
        if class.is_fraidy_cat && !self.is_human(house) && soldier.fear > FEAR_ANXIOUS {
            self.infantry_scatter(id, 0, true, false);
            return;
        }
        if class.name == "C10" && self.rand.irandom(0, 3) == 0 {
            // Nikoomba.
            self.infantry_do_action(id, DO_IDLE2, false);
        }
        match self.rand.irandom(0, 55) {
            10 => _ = self.infantry_do_action(id, DO_SALUTE1, false),
            11 => _ = self.infantry_do_action(id, DO_SALUTE2, false),
            12 => _ = self.infantry_do_action(id, DO_GESTURE1, false),
            13 => _ = self.infantry_do_action(id, DO_GESTURE2, false),
            0 | 3 | 4 => self.infantry_face_randomly(id),
            1 => {
                self.infantry_do_action(id, DO_IDLE1, false);
                self.infantry_face_randomly(id);
                // Moebius sometimes speaks; the first pick is made for anyone.
                let player = self.scenario.player;
                if self.sim_random.irandom(1, 20) == 1
                    && !self.selection.contains(&ObjectRef::Infantry(id))
                    && class.name == "MOEBIUS"
                    && self.infantry[id].discovered & player.bit() != 0
                {
                    let words = ["EXCELLENT3", "QUIP1"][self.sim_random.irandom(0, 1) as usize];
                    let coord = self.infantry[id].coord;
                    self.sound_effect(words, coord);
                }
            }
            2 => {
                self.infantry_do_action(id, DO_IDLE2, false);
                self.infantry_face_randomly(id);
                // The player's Rambo sometimes speaks, unless selected.
                if !self.selection.contains(&ObjectRef::Infantry(id))
                    && house == self.scenario.player
                    && class.name == "RMBO"
                    && self.sim_random.irandom(0, 2) == 0
                {
                    let coord = self.infantry[id].coord;
                    self.sound_effect("RAMBO_CMON", coord);
                }
            }
            5..=9 if !self.is_human(house) && class.is_fraidy_cat => {
                self.infantry_scatter(id, 0, true, false);
            }
            _ => {}
        }
    }

    /// port: INFANTRY.CPP InfantryClass::Random_Animate (PrimaryFacing.Set(Facing_Dir(Random_Pick(FACING_N, FACING_NW))))
    fn infantry_face_randomly(&mut self, id: usize) {
        let facing = self.rand.irandom(0, 7);
        self.infantry[id].facing = (facing << 5) as Dir;
    }
}

/// The grenadier's weapon (C++ `WEAPON_GRENADE`).
const WEAPON_GRENADE: i8 = 8;

/// How frightened a soldier is (C++ `FEAR_*`): enough to lie down, scared
/// (shot at), panicking (a civilian shot at), and the most.
pub const FEAR_ANXIOUS: u8 = 10;
pub const FEAR_SCARED: u8 = 100;
pub const FEAR_PANIC: u8 = 200;
pub const FEAR_MAXIMUM: u8 = 255;

/// Offsets from a cell's top-left corner to its five spots: centre, top-left,
/// top-right, bottom-left, bottom-right.
///
/// port: CONST.CPP StoppingCoordAbs
pub const STOPPING_COORD_ABS: [Coordinate; 5] = [
    0x0080_0080,
    0x0040_0040,
    0x0040_00C0,
    0x00C0_0040,
    0x00C0_00C0,
];

/// How each animation behaves, whatever the soldier: whether another action may
/// cut it short, whether the soldier can move during it, whether it starts on
/// a random frame, and its ticks per frame.
///
/// port: DEFINES.H DoStruct
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoControl {
    pub interrupt: bool,
    pub is_mobile: bool,
    pub random_start: bool,
    pub rate: u8,
}

const fn dc(interrupt: bool, is_mobile: bool, random_start: bool, rate: u8) -> DoControl {
    DoControl {
        interrupt,
        is_mobile,
        random_start,
        rate,
    }
}

/// Indexed by `DO_*`.
///
/// port: INFANTRY.CPP InfantryClass::MasterDoControls
#[rustfmt::skip]
pub const MASTER_DO_CONTROLS: [DoControl; DO_COUNT] = [
    dc(true,  false, false, 0), // DO_STAND_READY
    dc(true,  false, false, 0), // DO_STAND_GUARD
    dc(true,  false, false, 0), // DO_PRONE
    dc(true,  true,  true,  2), // DO_WALK
    dc(true,  false, false, 1), // DO_FIRE_WEAPON
    dc(false, true,  false, 2), // DO_LIE_DOWN
    dc(true,  true,  true,  2), // DO_CRAWL
    dc(false, false, false, 3), // DO_GET_UP
    dc(true,  false, false, 1), // DO_FIRE_PRONE
    dc(true,  false, false, 2), // DO_IDLE1
    dc(true,  false, false, 2), // DO_IDLE2
    dc(false, false, false, 2), // DO_ON_GUARD
    dc(true,  false, false, 2), // DO_FIGHT_READY
    dc(false, false, false, 2), // DO_PUNCH
    dc(false, false, false, 2), // DO_KICK
    dc(false, false, false, 2), // DO_PUNCH_HIT1
    dc(false, false, false, 2), // DO_PUNCH_HIT2
    dc(false, false, false, 1), // DO_PUNCH_DEATH
    dc(false, false, false, 2), // DO_KICK_HIT1
    dc(false, false, false, 2), // DO_KICK_HIT2
    dc(false, false, false, 1), // DO_KICK_DEATH
    dc(false, false, false, 2), // DO_READY_WEAPON
    dc(false, false, false, 2), // DO_GUN_DEATH
    dc(false, false, false, 2), // DO_EXPLOSION_DEATH
    dc(false, false, false, 2), // DO_EXPLOSION2_DEATH
    dc(false, false, false, 2), // DO_GRENADE_DEATH
    dc(false, false, false, 2), // DO_FIRE_DEATH
    dc(false, false, false, 2), // DO_GESTURE1
    dc(false, false, false, 2), // DO_SALUTE1
    dc(false, false, false, 2), // DO_GESTURE2
    dc(false, false, false, 2), // DO_SALUTE2
    dc(true,  false, false, 2), // DO_PULL_GUN
    dc(true,  false, false, 2), // DO_PLEAD
    dc(true,  false, false, 2), // DO_PLEAD_DEATH
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Infantry {
    pub itype: i8,
    pub house: House,
    /// The soldier's spot in its cell.
    pub coord: Coordinate,
    pub facing: Dir,
    pub strength: i16,
    pub missions: Missions,
    /// What it means to attack (C++ `TarCom`).
    pub tar_com: Option<Target>,
    /// Where it means to go (C++ `NavCom`).
    pub nav_com: Option<Target>,
    /// Where it returns to: its post in guard-area mode (C++ `ArchiveTarget`).
    pub archive_target: Option<Target>,
    /// The animation it is playing (a `DO_*` number), `None` before its first
    /// turn (C++ `Doing`, `DO_NOTHING`).
    pub doing: Option<usize>,
    /// The animation's frame count and pace.
    pub stage: Stage,
    /// Rolled when the soldier is made (see [`World::roll_lemon`]); never true.
    pub is_a_lemon: bool,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house (C++
    /// `IsDiscoveredByPlayerMask`).
    pub discovered: u16,
    /// Its path, the spot it is walking to, and the rest of its movement.
    pub foot: Foot,
    /// How frightened it is, 0 to 255 (C++ `Fear`).
    pub fear: u8,
    /// Lying down (C++ `IsProne`).
    pub is_prone: bool,
    /// Playing its firing animation, and not yet fired (C++ `IsFiring`).
    pub is_firing: bool,
    /// Pleased with a kill, and about to celebrate (C++ `IsStoked`).
    pub is_stoked: bool,
    /// A civilian crewman from an unarmed vehicle, or a technician from a
    /// building (C++ `IsTechnician`).
    pub is_technician: bool,
    /// Who it is in radio contact with (C++ `RadioClass::Radio`).
    pub radio: Option<ObjectRef>,
    /// Held by its radio contact, as a passenger getting out (C++
    /// `IsTethered`).
    pub is_tethered: bool,
    /// When it celebrates (C++ `Comment`).
    pub comment: Countdown,
    /// Its weapon's state.
    pub arms: Arms,
    /// The frame it last stopped walking, -1 for never. The Remaster keeps
    /// drawing a soldier who stopped within two frames, and has a path, as
    /// walking (C++ `StopDriverFrame`).
    pub stop_driver_frame: i32,
    /// The scenario trigger attached to it (C++ `ObjectClass::Trigger`).
    pub trigger: Option<usize>,
    /// Not in the original: a rocket soldier's launcher (see
    /// [`crate::rocket`]).
    #[serde(default)]
    pub rocketeer: crate::rocket::Rocketeer,
    /// Not in the original: a drone team's drone (see [`crate::drone`]).
    #[serde(default)]
    pub pilot: crate::drone::Pilot,
}

impl Infantry {
    /// A fresh soldier at `coord` facing `facing`, made at `frame`: full
    /// strength, unafraid, standing, with nothing to do and outside the map
    /// until it is placed.
    ///
    /// port: INFANTRY.CPP InfantryClass::InfantryClass
    pub fn new(
        class: &InfantryType,
        house: House,
        coord: Coordinate,
        facing: Dir,
        frame: u32,
    ) -> Self {
        Self {
            next: None,
            discovered: 0,
            itype: class.id,
            house,
            coord,
            facing,
            strength: class.strength as i16,
            missions: Missions::new(frame),
            tar_com: None,
            nav_com: None,
            archive_target: None,
            doing: None,
            stage: Stage::default(),
            is_a_lemon: false,
            foot: Foot::new(frame, false),
            stop_driver_frame: -1,
            fear: 0,
            is_prone: false,
            is_firing: false,
            is_stoked: false,
            is_technician: false,
            radio: None,
            is_tethered: false,
            comment: Countdown::new(frame, 0),
            arms: Arms::new(class.ammo, false),
            trigger: None,
            pilot: crate::drone::Pilot::default(),
            rocketeer: crate::rocket::Rocketeer {
                walked: frame,
                ..Default::default()
            },
        }
    }

    pub fn class(&self) -> &'static InfantryType {
        InfantryType::get(self.itype).expect("infantry is built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// See [`crate::world::World::sort_y`] for one getting out of a vehicle.
    ///
    /// port: FOOT.CPP FootClass::Sort_Y
    pub fn sort_y(&self) -> Coordinate {
        coord_add(self.coord, 0x0030_0000)
    }
}

/// Places the `[INFANTRY]` section:
/// `key=HOUSE,TYPE,strength,cell,spot,mission,direction,trigger`. Note mission
/// comes before direction here, unlike `[UNITS]`. Unknown houses and types, and
/// spots outside 0 to 4 (out of bounds in the original), are skipped.
///
/// Two missions get special treatment: GDI 8B swaps its C7 civilians for C5, and
/// Nod 10A drops the placed Chan, who appears from the tech centre instead.
///
/// While a scenario loads, a soldier takes the spot it asks for even if it's
/// taken (Closest_Free_Spot with `any`).
///
/// Not ported yet: cell occupancy.
///
/// port: INFANTRY.CPP InfantryClass::Read_INI, InfantryClass::Unlimbo,
/// CELL.CPP CellClass::Closest_Free_Spot
pub fn read_ini(ini: &Profile, world: &mut World) {
    let scenario = world.scenario;
    for key in ini.entries("INFANTRY") {
        let value = ini.string("INFANTRY", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let Some(house) = tokens.next().and_then(House::from_name) else {
            continue;
        };
        let Some(mut class) = tokens.next().and_then(InfantryType::from_name) else {
            continue;
        };
        if scenario.is_gdi(8, 1) && class.name == "C7" {
            class = InfantryType::from_name("C5").expect("C5 exists");
        }
        // `new InfantryClass` happens here, before the rest of the line is read: a
        // soldier the checks below reject has already rolled, and is deleted again.
        if world.infantry.len() >= INFANTRY_MAX {
            continue;
        }
        let is_a_lemon = world.roll_lemon(house);
        let strength = atoi(tokens.next().unwrap_or_default());
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let Some(&spot) = usize::try_from(atoi(tokens.next().unwrap_or_default()))
            .ok()
            .and_then(|s| STOPPING_COORD_ABS.get(s))
        else {
            continue;
        };
        let mission = Mission::from_name(tokens.next().unwrap_or_default());
        let dir = atoi(tokens.next().unwrap_or_default()) as Dir;
        let trigger = world.attach_trigger(tokens.next().unwrap_or_default());

        if scenario.is_nod(10, 0) && class.name == "CHAN" {
            continue;
        }
        let corner = cell_coord(cell) & 0xFF00_FF00;
        let coord = coord_add(corner, spot);
        // Closest_Free_Spot(coord, any): the requested spot, re-derived.
        let coord = coord_add(corner, STOPPING_COORD_ABS[usize::from(spot_index(coord))]);
        let mut soldier = Infantry::new(class, house, coord, dir, world.frame);
        soldier.strength = fixed_to_cardinal(u32::from(class.strength), strength as u32) as i16;
        soldier.is_a_lemon = is_a_lemon;
        soldier.trigger = trigger;
        // TechnoClass::Unlimbo: locked inside the map once placed there.
        soldier.foot.is_locked = world.bounds.contains(i32::from(coord_cell(coord)));
        if let Ok(id) = world.infantry.alloc(soldier) {
            // Unlimbo, as for vehicles.
            let object = ObjectRef::Infantry(id);
            world.place_down(object);
            world.infantry[id].foot.is_down = true;
            world.mark_threat(object, true);
            world.set_occupy_bit(id, coord);
            world.layer_add(object);
            world.logic.push(object);
            // Enter_Idle_Mode: nothing to attack and nowhere to go.
            let frame = world.frame;
            world.infantry[id].missions.assign(Mission::Guard);
            world.infantry[id].missions.commence(frame);
            world.revealed(object, house);
            let missions = &mut world.infantry[id].missions;
            if let Some(mission) = mission {
                missions.assign(mission);
            }
            missions.commence(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::{DO_SALUTE1, Theater};

    fn load(ini: &[u8], name: &str) -> Vec<Infantry> {
        let ini = Profile::new(ini);
        let mut world = World::for_scenario(name, &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        world.infantry.values().cloned().collect()
    }

    fn one_soldier() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("T", &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn a_soldier_stands_ready_after_its_first_turn() {
        let mut world = one_soldier();
        assert_eq!(world.infantry[0].doing, None);
        world.tick(&[]); // the first update skips the logic
        world.tick(&[]);
        assert_eq!(world.infantry[0].doing, Some(DO_STAND_READY));
    }

    #[test]
    fn salutes_cannot_be_cut_short_but_idles_can() {
        let mut world = one_soldier();
        assert!(world.infantry_do_action(0, DO_SALUTE1, false));
        assert!(!world.infantry_do_action(0, DO_IDLE1, false));
        assert!(world.infantry_do_action(0, DO_IDLE1, true));
        // Idling follows the game speed: rate 2 stays 2 at speed 3.
        assert_eq!(world.infantry[0].stage.rate(), 2);
        assert!(world.infantry_do_action(0, DO_STAND_READY, false));
        assert!(!world.infantry_do_action(0, DO_STAND_READY, false));
    }

    #[test]
    fn fidgets_end_back_at_stand_ready() {
        let mut world = one_soldier();
        world.tick(&[]);
        world.tick(&[]);
        world.infantry_do_action(0, DO_SALUTE1, false);
        let count = world.infantry[0].class().do_controls[DO_SALUTE1].count;
        for _ in 0..u32::from(count) * 2 + 1 {
            world.infantry_ai(0);
        }
        assert_eq!(world.infantry[0].doing, Some(DO_STAND_READY));
    }

    #[test]
    fn soldiers_take_their_spots() {
        let men = load(
            b"[INFANTRY]\r\n0=GoodGuy,E1,256,2000,0,Guard,96,None\r\n\
              1=GoodGuy,E1,256,2000,4,Guard,32,None\r\n",
            "SCG01EA",
        );
        assert_eq!(men[0].coord, cell_coord(2000));
        assert_eq!(men[0].facing, 96);
        assert_eq!(men[0].missions.current, Some(Mission::Guard));
        assert_eq!(
            men[1].coord,
            coord_add(cell_coord(2000) & 0xFF00_FF00, 0x00C0_00C0)
        );
        assert_eq!(men[1].class().name, "E1");
    }

    #[test]
    fn bad_spots_are_skipped_after_rolling() {
        let ini = Profile::new(b"[INFANTRY]\r\n0=GoodGuy,E1,256,2000,5,Guard,0\r\n");
        let mut world = World::for_scenario("SCG01EA", &ini, Theater::Temperate);
        read_ini(&ini, &mut world);
        assert!(world.infantry.is_empty());
        assert_eq!(world.rand.calls(), 1);
    }

    #[test]
    fn mission_special_cases() {
        let ini = b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n0=Neutral,C7,256,2000,0,Guard,0\r\n";
        assert_eq!(load(ini, "SCG08EB")[0].class().name, "C5");
        assert_eq!(load(ini, "SCG08EA")[0].class().name, "C7");

        let ini =
            b"[Basic]\r\nPlayer=BadGuy\r\n[INFANTRY]\r\n0=Neutral,CHAN,256,2000,0,Guard,0\r\n";
        assert!(load(ini, "SCB10EA").is_empty());
        assert_eq!(load(ini, "SCB10EB").len(), 1);
    }
}
