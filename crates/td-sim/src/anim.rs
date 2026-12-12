//! Animations: explosions, fire, smoke, the flash where a move order lands. An
//! animation is an object of its own. It sits in a display layer and takes a
//! turn in the logic like a unit, and deletes itself when it has played.
//!
//! Ported: making, playing, looping, chaining and removing them, what some do
//! to the world (scorch marks and craters, fire spreading from a flame thrower,
//! damage to what they're stuck to), and the Remaster's "virtual"
//! high-resolution stand-ins. Not yet: the nuke and ion cannon.
//!
//! port: ANIM.CPP AnimClass

use td_data::{ANIM_NONE, AnimTypeInfo};

use crate::coord::{Coordinate, coord_add};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::stage::Stage;
use crate::target::Target;
use crate::world::World;

/// AnimType numbers the code singles out (C++ `ANIM_*`); a test checks each
/// against the table.
pub const ANIM_ART_EXP1: i8 = 7;
pub const ANIM_NAPALM1: i8 = 8;
pub const ANIM_NAPALM2: i8 = 9;
pub const ANIM_NAPALM3: i8 = 10;
pub const ANIM_FLAME_N: i8 = 14;
pub const ANIM_FIRE_SMALL: i8 = 30;
pub const ANIM_FIRE_MED: i8 = 31;
pub const ANIM_FIRE_MED2: i8 = 32;
pub const ANIM_SMOKE_M: i8 = 35;
pub const ANIM_ON_FIRE_MED: i8 = 40;
pub const ANIM_BURN_MED: i8 = 37;
pub const ANIM_BURN_BIG: i8 = 38;
/// The drop zone smoke.
pub const ANIM_LZ_SMOKE: i8 = 58;
pub const ANIM_ION_CANNON: i8 = 59;
pub const ANIM_ATOM_BLAST: i8 = 60;
/// The temple door (the nuke's launch).
pub const ANIM_ATOM_DOOR: i8 = 70;
pub const ANIM_MOVE_FLASH: i8 = 71;
pub const ANIM_CHEM_BALL: i8 = 77;
/// The first scorch mark's SmudgeType number; there are six in a row.
const SMUDGE_SCORCH1: i8 = 6;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Anim {
    /// The AnimType number; chaining changes it.
    pub atype: i8,
    pub coord: Coordinate,
    /// The house it is blamed on, if any (C++ `OwnerHouse`).
    pub owner: Option<House>,
    /// The frame, counted from the type's start frame.
    pub stage: Stage,
    /// Ticks left before it starts (C++ `Delay`).
    pub delay: u8,
    /// Plays left; -1 forever (C++ `Loops`).
    pub loops: i8,
    /// Skips its first logic pass, so its first frame is drawn (C++
    /// `IsBrandNew`).
    pub is_brand_new: bool,
    /// Removed at its next turn (C++ `IsToDelete`).
    pub is_to_delete: bool,
    /// The object it is stuck to, which it follows (C++ `Object`). Its
    /// coordinate is then an offset from that object's centre.
    pub attached: Option<ObjectRef>,
    /// What it is drawn just above (C++ `SortTarget`).
    pub sort_target: Option<Target>,
    /// Fire damage built up for what it is stuck to, in 256ths (C++
    /// `Accum`).
    pub accum: u8,
    /// Not drawn (C++ `IsInvisible`): a Remaster stand-in, or an animation
    /// that has finished but waits for its stand-in.
    pub is_invisible: bool,
    /// The Remaster's stand-in, which plays alongside it, invisible, and is
    /// what the Remaster draws in its place (C++ `VirtualAnim`).
    pub virtual_anim: Option<usize>,
}

impl Anim {
    pub fn class(&self) -> &'static AnimTypeInfo {
        AnimTypeInfo::get(self.atype).expect("animations are built from valid types")
    }

    /// The frame drawn: the stage from the type's first frame.
    pub fn shape(&self) -> u16 {
        (i32::from(self.class().start) + i32::from(self.stage.stage)) as u16
    }
}

impl World {
    /// The animation's centre: its coordinate, or for one stuck to an object,
    /// that offset from the object's centre.
    ///
    /// port: ANIM.CPP AnimClass::Center_Coord
    pub fn anim_center_coord(&self, id: usize) -> Coordinate {
        let anim = &self.anims[id];
        match anim.attached {
            Some(object) => coord_add(anim.coord, self.center_coord_of(object)),
            None => anim.coord,
        }
    }

    /// Where the animation sorts: just in front of what it is stuck to or
    /// drawn above, else at its centre.
    ///
    /// port: ANIM.CPP AnimClass::Sort_Y
    pub fn anim_sort_y(&self, id: usize) -> Coordinate {
        let anim = &self.anims[id];
        if let Some(object) = anim.attached {
            return coord_add(self.sort_y(object), 0x0001_0000);
        }
        if let Some(Target::Object(object)) = anim.sort_target
            && self.exists(object)
        {
            return coord_add(self.sort_y(object), 0x0001_0000);
        }
        match anim.atype {
            // A move flash sorts a cell (24 pixels) higher, the drop zone smoke
            // 14 pixels lower.
            ANIM_MOVE_FLASH => coord_add(anim.coord, 0xFF00_0000),
            ANIM_LZ_SMOKE => coord_add(anim.coord, 0x0095_0000),
            _ => anim.coord,
        }
    }

    /// Whether the animation is in the ground layer (else the air layer).
    ///
    /// port: ANIM.CPP AnimClass::In_Which_Layer
    fn anim_on_ground(&self, id: usize) -> bool {
        let anim = &self.anims[id];
        anim.attached.is_some() || anim.class().is_ground_layer
    }

    /// Takes the animation out of its layer.
    fn anim_remove_from_layer(&mut self, id: usize) {
        let object = ObjectRef::Anim(id);
        if self.anim_on_ground(id) {
            self.layer.remove(object);
        } else {
            self.air_layer.retain(|&o| o != object);
        }
    }

    /// Sticks the animation to an object, which puts it in the ground layer
    /// just in front of the object.
    ///
    /// port: ANIM.CPP AnimClass::Attach_To
    pub(crate) fn anim_attach_to(&mut self, id: usize, object: ObjectRef) {
        self.anim_remove_from_layer(id);
        let center = self.center_coord_of(object);
        let anim = &mut self.anims[id];
        anim.attached = Some(object);
        if let ObjectRef::Unit(u) = object {
            self.units[u].is_anim_attached = true;
        }
        // With something on it, the object spills further: its overlap is
        // marked again, which can reveal it.
        self.mark_overlap_down(object);
        self.layer_add(ObjectRef::Anim(id));
        let anim = &mut self.anims[id];
        anim.coord = crate::coord::coord_sub(anim.coord, center);
    }

    /// Whether any animation is stuck to the object (C++ `IsAnimAttached`,
    /// which `Attach_To` sets and the last one's destructor clears). A unit
    /// being destroyed still says so after [`World::anim_detach`]: the blast
    /// of a flame tank, which hits the dying tank too, starts no new smoke.
    pub(crate) fn has_anim_attached(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Unit(u) if self.units[u].is_anim_attached)
            || self.anims.values().any(|a| a.attached == Some(object))
    }

    /// The object the animation is stuck to is going: the animation leaves the
    /// map, and is removed at its next turn. Until then its coordinate is
    /// still its offset from the object: no place on the map.
    ///
    /// port: ANIM.CPP AnimClass::Detach
    pub(crate) fn anim_detach(&mut self, id: usize) {
        self.anim_remove_from_layer(id);
        let anim = &mut self.anims[id];
        anim.attached = None;
        anim.is_to_delete = true;
    }

    /// Blames the animation (and its stand-in) on `owner`.
    ///
    /// port: ANIM.CPP AnimClass::Set_Owner
    pub(crate) fn set_anim_owner(&mut self, id: usize, owner: House) {
        self.anims[id].owner = Some(owner);
        if let Some(v) = self.anims[id].virtual_anim {
            self.set_anim_owner(v, owner);
        }
    }

    /// The number of frames an animation type plays: its table's count, or its
    /// art's when the table says -1.
    pub fn anim_stages(&self, atype: i8) -> i16 {
        self.anim_stages[atype as usize]
    }

    /// Makes an animation at `coord`, starting after `delay` ticks and playing
    /// `loops` times its type's count. Like the original, a full animation heap
    /// makes nothing.
    ///
    /// A type with a Remaster stand-in makes it last, invisible, with the
    /// same settings.
    ///
    /// Not ported yet: the temple door's offset.
    ///
    /// port: ANIM.CPP AnimClass::AnimClass
    pub fn create_anim(
        &mut self,
        atype: i8,
        coord: Coordinate,
        delay: u8,
        loops: i8,
    ) -> Option<usize> {
        let class = AnimTypeInfo::get(atype)?;
        debug_assert!(
            atype != ANIM_ATOM_DOOR,
            "the temple door's offset isn't ported"
        );
        let mut stage = Stage::default();
        let rate = if class.is_normalized {
            self.normalize_delay(i32::from(class.delay))
        } else {
            i32::from(class.delay)
        };
        stage.set_rate(rate as u8);
        let loops_arg = loops;
        let loops = if class.loops >= 0 {
            (loops.max(1).wrapping_mul(class.loops)).max(1)
        } else {
            class.loops
        };
        let anim = Anim {
            atype,
            coord,
            owner: None,
            stage,
            delay,
            loops,
            is_brand_new: true,
            is_to_delete: false,
            attached: None,
            sort_target: None,
            accum: 0,
            is_invisible: false,
            virtual_anim: None,
        };
        let id = self.anims.alloc(anim).ok()?;
        // Unlimbo: into its layer, and the logic (animations are sentient).
        let object = ObjectRef::Anim(id);
        if class.is_ground_layer {
            self.layer_add(object);
        } else {
            self.air_layer.push(object);
        }
        self.logic.push(object);
        if atype == ANIM_LZ_SMOKE {
            let player = self.scenario.player;
            self.sight_from(player, crate::coord::coord_cell(coord), 4, false);
        }
        if delay == 0 {
            self.anim_start(id);
        }
        if class.virtual_anim != ANIM_NONE {
            let coord = self.anims[id].coord;
            let stand_in = self.create_anim(class.virtual_anim, coord, delay, loops_arg);
            if let Some(v) = stand_in {
                self.anims[v].is_invisible = true;
            }
            self.anims[id].virtual_anim = stand_in;
        }
        Some(id)
    }

    /// The animation begins: its sound plays, and one whose biggest frame is
    /// its first changes the ground now. A sticky one (a hit) landing on a
    /// gunboat sticks to it.
    ///
    /// port: ANIM.CPP AnimClass::Start
    fn anim_start(&mut self, id: usize) {
        let (sound, coord) = (self.anims[id].class().sound, self.anims[id].coord);
        self.sound_effect(sound, coord);
        if self.anims[id].class().biggest == 0 {
            self.anim_middle(id);
        }
        let anim = &self.anims[id];
        let cell = crate::coord::coord_cell(anim.coord);
        if anim.attached.is_none()
            && anim.class().is_sticky
            && self.bounds.contains(i32::from(cell))
        {
            let unit = self
                .occupiers(cell)
                .find(|o| matches!(o, ObjectRef::Unit(_)));
            if let Some(ObjectRef::Unit(u)) = unit
                && self.units[u].class().name == "BOAT"
            {
                self.anim_attach_to(id, ObjectRef::Unit(u));
            }
        }
    }

    /// The animation's effect on the world, at its biggest frame: a scorch
    /// mark or crater (which thins Tiberium); a flamethrower's flame sets
    /// small fires and smoke ahead of it; napalm spreads fire; a big fire on
    /// something leaves a small one on it.
    ///
    /// Not ported yet: the nuke and the ion cannon.
    ///
    /// port: ANIM.CPP AnimClass::Middle
    fn anim_middle(&mut self, id: usize) {
        let class = self.anims[id].class();
        let center = self.anim_center_coord(id);
        let cell = crate::coord::coord_cell(center);
        debug_assert!(
            class.id != ANIM_ATOM_BLAST && class.id != ANIM_ION_CANNON,
            "the nuke and the ion cannon aren't ported"
        );
        if class.is_scorcher {
            let scorch = self.rand.irandom(0, 5) as i8;
            self.create_smudge(SMUDGE_SCORCH1 + scorch, center);
        }
        if class.is_crater_forming {
            self.cells[usize::from(cell)].reduce_tiberium(6);
            self.create_smudge(crate::smudge::SMUDGE_CRATER1, center);
        }
        if class.is_flame_thrower {
            let dir = ((class.id - ANIM_FLAME_N) << 5) as crate::dir::Dir;
            let c2 = crate::coord::coord_move(center, dir, 0x00E0);
            let c3 = self.closest_free_spot(crate::coord::coord_move(center, dir, 0x0140), true);
            let c2 = self.closest_free_spot(c2, true);
            if c3 != 0 && self.rand.irandom(0, 1) == 1 && !self.has_tree(c3) {
                self.create_anim(ANIM_FIRE_SMALL, c3, 0, 2);
            }
            if c2 != 0 && self.rand.irandom(0, 1) == 1 && !self.has_tree(c2) {
                self.create_anim(ANIM_FIRE_SMALL, c2, 0, 2);
            }
            self.create_smudge(SMUDGE_SCORCH1, c2);
            if c3 != 0 && self.rand.irandom(0, 1) == 1 && !self.has_tree(c3) {
                self.create_anim(ANIM_SMOKE_M, c3, 0, 1);
            }
        }
        match class.id {
            ANIM_NAPALM1 | ANIM_NAPALM2 | ANIM_NAPALM3 => {
                for (always, anim, spread) in [
                    (true, ANIM_FIRE_SMALL, 0x0040),
                    (false, ANIM_FIRE_SMALL, 0x00A0),
                    (false, ANIM_FIRE_MED, 0x0070),
                ] {
                    if always || self.rand.irandom(0, 1) == 1 {
                        // The compiler evaluates the arguments right to left:
                        // the loop count is rolled before the spot.
                        let loops = if self.rand.irandom(0, 1) == 1 { 1 } else { 2 };
                        let at = self.coord_scatter(center, spread);
                        let at = self.closest_free_spot(at, true);
                        self.create_anim(anim, at, 0, loops);
                    }
                }
            }
            ANIM_FIRE_MED | ANIM_FIRE_MED2 => {
                let loops = if self.rand.irandom(0, 1) == 1 { 1 } else { 2 };
                if let Some(new) = self.create_anim(ANIM_FIRE_SMALL, center, 0, loops)
                    && let Some(object) = self.anims[id].attached
                {
                    self.anim_attach_to(new, object);
                }
            }
            _ => {}
        }
    }

    /// Whether a tree or rock stands in the cell `coord` is in.
    ///
    /// port: CELL.CPP CellClass::Cell_Terrain
    fn has_tree(&self, coord: Coordinate) -> bool {
        self.occupiers(crate::coord::coord_cell(coord))
            .any(|o| matches!(o, ObjectRef::Terrain(_)))
    }

    /// One animation's turn.
    ///
    /// port: ANIM.CPP AnimClass::AI
    pub(crate) fn anim_ai(&mut self, id: usize) {
        if self.anims[id].is_to_delete {
            self.delete_anim(id);
            return;
        }
        let anim = &mut self.anims[id];
        if anim.is_brand_new {
            anim.is_brand_new = false;
            return;
        }
        if anim.delay > 0 {
            anim.delay -= 1;
            if anim.delay == 0 {
                self.anim_start(id);
            }
            return;
        }
        if !anim.stage.graphic_logic() {
            return;
        }
        let class = anim.class();
        let stage = i32::from(anim.stage.stage);
        let (attached, accum) = (anim.attached, anim.accum);
        // A fire burns what it is stuck to, a little each frame.
        if let Some(object) = attached
            && class.damage != 0
            && stage < i32::from(self.anim_stages(class.id))
        {
            let accum = u32::from(accum) + u32::from(class.damage);
            if accum > 255 {
                let mut damage = (accum >> 8) as i32;
                let result =
                    self.take_damage(object, &mut damage, 0, crate::combat::WARHEAD_FIRE, None);
                if result == crate::combat::DamageResult::Destroyed {
                    if let Some(v) = self.anims[id].virtual_anim {
                        self.delete_anim(v);
                    }
                    self.delete_anim(id);
                    return;
                }
            }
            self.anims[id].accum = (accum & 0xFF) as u8;
        }
        if i32::from(class.start) + stage == i32::from(class.biggest) {
            self.anim_middle(id);
        }
        let stages = i32::from(self.anim_stages(class.id));
        let loop_end = if class.loop_end == -1 {
            stages
        } else {
            i32::from(class.loop_end)
        };
        let anim = &mut self.anims[id];
        let done = if anim.loops <= 1 {
            stage >= stages
        } else {
            stage >= loop_end - i32::from(class.start)
        };
        if !done {
            return;
        }
        if anim.loops > 0 {
            anim.loops -= 1;
        }
        if anim.loops != 0 {
            anim.stage.stage = class.loop_start as u16;
        } else if class.virtual_anim != ANIM_NONE {
            // Done, but its stand-in plays on: it waits, unseen, and goes with it.
            anim.is_invisible = true;
            if anim.virtual_anim.is_none() {
                if class.chain_to != ANIM_NONE {
                    self.anim_chain(id);
                } else {
                    self.delete_anim(id);
                }
            }
        } else if class.virtual_stages < 0 || stage >= i32::from(class.virtual_stages) {
            if class.chain_to != ANIM_NONE {
                self.anim_chain(id);
            } else {
                self.delete_anim(id);
            }
        }
    }

    /// Everything stuck to the object plays out its current loop and stops.
    ///
    /// port: ANIM.CPP Shorten_Attached_Anims
    pub(crate) fn shorten_attached_anims(&mut self, object: ObjectRef) {
        let anims: Vec<usize> = self.anims.ids().to_vec();
        for i in anims {
            if self.anims[i].attached == Some(object) {
                self.anims[i].loops = 0;
            }
        }
    }

    /// Turns into the next animation in its chain.
    ///
    /// port: ANIM.CPP AnimClass::Chain
    fn anim_chain(&mut self, id: usize) {
        let next = self.anims[id].class().chain_to;
        let Some(class) = AnimTypeInfo::get(next) else {
            return;
        };
        let rate = if class.is_normalized {
            self.normalize_delay(i32::from(class.delay))
        } else {
            i32::from(class.delay)
        };
        let anim = &mut self.anims[id];
        anim.atype = next;
        anim.stage.set_rate(rate as u8);
        anim.stage.stage = class.start as u16;
    }

    /// Takes an animation off the map and out of the logic, and frees its slot.
    ///
    /// port: ANIM.CPP AnimClass::~AnimClass (through Delete_This)
    pub(crate) fn delete_anim(&mut self, id: usize) {
        let object = ObjectRef::Anim(id);
        // The last fire on something going out tells it so.
        if let Some(on) = self.anims[id].attached {
            self.anim_remove_from_layer(id);
            self.anims[id].attached = None;
            let others = self
                .anims
                .ids()
                .iter()
                .any(|&i| self.anims[i].attached == Some(on));
            if !others {
                if let ObjectRef::Terrain(t) = on {
                    self.terrain_fire_out(t);
                }
                if let ObjectRef::Unit(u) = on {
                    self.units[u].is_anim_attached = false;
                }
                self.mark_overlap_down(on);
            }
        }
        // An animation waiting on this one as its stand-in goes too.
        // port: ANIM.CPP AnimClass::Detach (the VirtualAnim part)
        let anims: Vec<usize> = self.anims.ids().to_vec();
        for i in anims {
            let anim = &mut self.anims[i];
            if anim.virtual_anim == Some(id) {
                anim.virtual_anim = None;
                if anim.is_invisible {
                    anim.is_to_delete = true;
                }
            }
        }
        // (One detached from its object has already left; removing is harmless.)
        self.anim_remove_from_layer(id);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
        self.anims.free(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_numbers_name_the_right_animations() {
        for (atype, name) in [
            (ANIM_ART_EXP1, "ART-EXP1"),
            (ANIM_NAPALM1, "NAPALM1"),
            (ANIM_NAPALM2, "NAPALM2"),
            (ANIM_NAPALM3, "NAPALM3"),
            (ANIM_FLAME_N, "FLAME-N"),
            (ANIM_FIRE_SMALL, "FIRE3"),
            (ANIM_FIRE_MED, "FIRE2"),
            (ANIM_FIRE_MED2, "FIRE1"),
            (ANIM_SMOKE_M, "SMOKE_M"),
            (ANIM_ON_FIRE_MED, "BURN-M"),
            (ANIM_BURN_MED, "BURN-M"),
            (ANIM_BURN_BIG, "BURN-L"),
            (ANIM_LZ_SMOKE, "SMOKLAND"),
            (ANIM_ION_CANNON, "IONSFX"),
            (ANIM_ATOM_BLAST, "ATOMSFX"),
            (ANIM_ATOM_DOOR, "ATOMDOOR"),
            (ANIM_MOVE_FLASH, "MOVEFLSH"),
            (ANIM_CHEM_BALL, "CHEMBALL"),
        ] {
            assert_eq!(AnimTypeInfo::get(atype).unwrap().name, name, "{atype}");
        }
        assert_eq!(
            td_data::SmudgeType::get(SMUDGE_SCORCH1).unwrap().name,
            "SC1"
        );
    }
}
