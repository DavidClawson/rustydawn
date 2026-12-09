//! Animations: explosions, fire, smoke, the flash where a move order lands. An
//! animation is an object of its own. It sits in a display layer and takes a
//! turn in the logic like a unit, and deletes itself when it has played.
//!
//! Ported so far: making, playing, looping, chaining and removing them. Not yet:
//! what some do to the world (scorch marks and craters, fire spreading from a
//! flame thrower, damage to what they're stuck to, the nuke and ion cannon), the
//! air layer, sounds, sticking to objects, and the Remaster's "virtual"
//! high-resolution stand-ins.
//!
//! port: ANIM.CPP AnimClass

use td_data::{ANIM_NONE, AnimTypeInfo};

use crate::coord::{Coordinate, coord_add};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::stage::Stage;
use crate::world::World;

/// The move flash's AnimType number.
pub const ANIM_MOVE_FLASH: i8 = 71;
/// The drop zone smoke's AnimType number.
pub const ANIM_LZ_SMOKE: i8 = 73;
/// The temple door's AnimType number (the nuke's launch).
pub const ANIM_ATOM_DOOR: i8 = 69;

#[derive(Debug, Clone, PartialEq, Eq)]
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
}

impl Anim {
    pub fn class(&self) -> &'static AnimTypeInfo {
        AnimTypeInfo::get(self.atype).expect("animations are built from valid types")
    }

    /// The frame drawn: the stage from the type's first frame.
    pub fn shape(&self) -> u16 {
        (i32::from(self.class().start) + i32::from(self.stage.stage)) as u16
    }

    /// port: ANIM.CPP AnimClass::Sort_Y (not attached to an object)
    pub fn sort_y(&self) -> Coordinate {
        match self.atype {
            // A move flash sorts a cell (24 pixels) higher, the drop zone smoke
            // 14 pixels lower.
            ANIM_MOVE_FLASH => coord_add(self.coord, 0xFF00_0000),
            ANIM_LZ_SMOKE => coord_add(self.coord, 0x0095_0000),
            _ => self.coord,
        }
    }
}

impl World {
    /// The number of frames an animation type plays: its table's count, or its
    /// art's when the table says -1.
    pub fn anim_stages(&self, atype: i8) -> i16 {
        self.anim_stages[atype as usize]
    }

    /// Makes an animation at `coord`, starting after `delay` ticks and playing
    /// `loops` times its type's count. Like the original, a full animation heap
    /// makes nothing.
    ///
    /// Not ported yet: the temple door's offset, the Remaster's virtual
    /// animations (beacons), and animations in the air layer (only ground-layer
    /// ones are placed).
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
        debug_assert!(
            class.virtual_anim == ANIM_NONE,
            "virtual animations aren't ported"
        );
        let mut stage = Stage::default();
        let rate = if class.is_normalized {
            self.normalize_delay(i32::from(class.delay))
        } else {
            i32::from(class.delay)
        };
        stage.set_rate(rate as u8);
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
        };
        let id = self.anims.alloc(anim).ok()?;
        // Unlimbo: into its layer, and the logic (animations are sentient).
        let object = ObjectRef::Anim(id);
        if class.is_ground_layer {
            self.layer.sorted_add(self.anims[id].sort_y(), object);
        } else {
            // Not ported yet: the air layer.
        }
        self.logic.push(object);
        if atype == ANIM_LZ_SMOKE {
            let player = self.scenario.player;
            self.sight_from(player, crate::coord::coord_cell(coord), 4, false);
        }
        if delay == 0 {
            self.anim_start(id);
        }
        Some(id)
    }

    /// The animation begins: its sound plays, and one whose biggest frame is
    /// its first changes the ground now.
    ///
    /// port: ANIM.CPP AnimClass::Start
    fn anim_start(&mut self, id: usize) {
        if self.anims[id].class().biggest == 0 {
            self.anim_middle(id);
        }
    }

    /// The animation's effect on the world, at its biggest frame.
    ///
    /// Not ported yet: everything. None of the animations made so far has an
    /// effect, and each type with one says so.
    ///
    /// port: ANIM.CPP AnimClass::Middle
    fn anim_middle(&mut self, id: usize) {
        let class = self.anims[id].class();
        debug_assert!(
            !class.is_scorcher && !class.is_crater_forming && !class.is_flame_thrower,
            "{}: animations that change the ground aren't ported",
            class.name
        );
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
        // Not ported yet: damage to an attached object.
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
        } else if class.virtual_stages < 0 || stage >= i32::from(class.virtual_stages) {
            if class.chain_to != ANIM_NONE {
                self.anim_chain(id);
            } else {
                self.delete_anim(id);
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
        self.layer.remove(object);
        if let Some(at) = self.logic.iter().position(|&o| o == object) {
            self.logic.remove(at);
        }
        self.anims.free(id);
    }
}
