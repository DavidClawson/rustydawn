//! Sounds: what the game plays, collected each tick for the player's ears.
//!
//! The sim only says what was heard and where; how loud it is, and which
//! sounds get a channel, are decided where it is played (the original's
//! `Sound_Effect` and `Speak` work against the screen and the sound card,
//! not the game). Nothing here changes the game: the only random numbers
//! the original spends on sound (`Sim_Random_Pick` for the words of a reply
//! or a scream) are drawn where it draws them, and the words follow them.
//!
//! One rule is the classic game's rather than the Remaster DLL's. The DLL
//! leaves voices off after the first selection until the next order, as its
//! own client speaks for the units; the classic game has one reply for each
//! thing the player does. So a selection the DLL leaves silent still speaks
//! here if nothing else answers that tick, its words picked by a random
//! number of its own that the game never reads.
//!
//! port: AUDIO.CPP Sound_Effect, Speak

use td_data::{SOUND_EFFECTS, SPEECH, SoundContext, SoundEffect, Speech};

use crate::coord::Coordinate;
use crate::layer::ObjectRef;
use crate::world::World;

/// Something heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Sound {
    /// A sound effect (an index into [`SOUND_EFFECTS`]). `coord` is where on
    /// the map it comes from, or `None` for one heard the same wherever the
    /// player looks (a reply). `variation` picks a soldier's voice: see
    /// [`SoundEffect::file_name`].
    Effect {
        voc: u8,
        variation: i32,
        coord: Option<Coordinate>,
    },
    /// An announcement (an index into [`SPEECH`]).
    Speech { vox: u8 },
    /// The announcer stops, and forgets what was waiting (C++
    /// `Stop_Speaking`).
    StopSpeaking,
    /// A reply the classic game makes and the Remaster DLL leaves silent
    /// (see above): played as an [`Sound::Effect`] with no place.
    QuietReply { voc: u8, variation: i32 },
}

impl Sound {
    /// The sound's file name in the game data (empty for
    /// [`Sound::StopSpeaking`]).
    pub fn file_name(&self) -> String {
        match *self {
            Sound::Effect { voc, variation, .. } | Sound::QuietReply { voc, variation } => {
                SOUND_EFFECTS[usize::from(voc)].file_name(variation)
            }
            Sound::Speech { vox } => format!("{}.AUD", SPEECH[usize::from(vox)].file),
            Sound::StopSpeaking => String::new(),
        }
    }
}

/// The sound effect number of a VocType name (without `VOC_`).
fn voc(name: &str) -> u8 {
    SoundEffect::number(name).unwrap_or_else(|| panic!("no sound effect {name}")) as u8
}

/// What a reply is to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reply {
    Select,
    Move,
    Attack,
}

impl World {
    /// The sounds heard since the last call.
    pub fn take_sounds(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.sounds)
    }

    /// A sound effect from a place on the map.
    ///
    /// port: AUDIO.CPP Sound_Effect(VocType, COORDINATE, int)
    pub(crate) fn sound_effect(&mut self, name: &str, coord: Coordinate) {
        if name != "NONE" {
            let voc = voc(name);
            // (Only the new units' sounds have several.)
            let variation = match SOUND_EFFECTS[usize::from(voc)].context {
                SoundContext::OneOf(n) => self.sound_pick(n.into()) as i32,
                _ => 0,
            };
            self.sounds.push(Sound::Effect {
                voc,
                variation,
                coord: Some(coord),
            });
        }
    }

    /// A sound effect from nowhere in particular, heard at full volume.
    ///
    /// port: AUDIO.CPP Sound_Effect(VocType, COORDINATE, int) (no coordinate)
    pub(crate) fn sound_effect_unplaced(&mut self, name: &str) {
        self.sounds.push(Sound::Effect {
            voc: voc(name),
            variation: 0,
            coord: None,
        });
    }

    /// An announcement by the EVA voice.
    ///
    /// port: AUDIO.CPP Speak
    pub(crate) fn speak(&mut self, name: &str) {
        let vox = Speech::number(name).unwrap_or_else(|| panic!("no speech {name}"));
        self.sounds.push(Sound::Speech { vox: vox as u8 });
    }

    /// A soldier, vehicle or aircraft has died: the player hears of losing
    /// one (not to Rambo, and not a civilian; the option to hear of every
    /// death is off).
    ///
    /// port: FOOT.CPP FootClass::Death_Announcement
    pub(crate) fn death_announcement(&mut self, object: ObjectRef, source: Option<ObjectRef>) {
        if self.owner_of(object) != Some(self.scenario.player) {
            return;
        }
        if let Some(ObjectRef::Infantry(i)) = source
            && self.infantry[i].class().name == "RMBO"
        {
            return;
        }
        if let ObjectRef::Infantry(i) = object
            && self.infantry[i].class().is_civilian
            && !self.infantry[i].is_technician
        {
            return;
        }
        self.speak("UNIT_LOST");
    }

    /// The words the object might answer with, and whether the original
    /// picks one with `Sim_Random_Pick` (a table of one is said without).
    ///
    /// port: INFANTRY.CPP, UNIT.CPP, AIRCRAFT.CPP Response_Select,
    /// Response_Move, Response_Attack
    pub(crate) fn replies(
        &self,
        object: ObjectRef,
        reply: Reply,
    ) -> (&'static [&'static str], bool) {
        const UNIT_SELECT: &[&str] = &["VEHIC", "UNIT", "YESSIR", "YESSIR", "YESSIR", "AWAIT"];
        const UNIT_MOVE: &[&str] = &[
            "MOVEOUT", "MOVEOUT", "MOVEOUT", "ACKNOWL", "AFFIRM", "AFFIRM",
        ];
        const UNIT_ATTACK: &[&str] = &["AFFIRM", "ACKNOWL", "YESSIR", "YESSIR", "YESSIR"];
        match object {
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => {
                let table = match reply {
                    Reply::Select => UNIT_SELECT,
                    Reply::Move => UNIT_MOVE,
                    Reply::Attack => UNIT_ATTACK,
                };
                (table, true)
            }
            ObjectRef::Infantry(i) => {
                let class = self.infantry[i].class();
                let civilian = |female: &'static [&'static str], male: &'static [&'static str]| {
                    (if class.is_female { female } else { male }, false)
                };
                match (class.name, reply) {
                    ("RMBO", Reply::Select) => (&["RAMBO_YEA", "RAMBO_YES", "RAMBO_YO"], true),
                    ("RMBO", Reply::Move) => {
                        (&["RAMBO_UGOTIT", "RAMBO_ONIT", "RAMBO_NOPROB"], true)
                    }
                    ("RMBO", Reply::Attack) => (
                        &["RAMBO_NOPROB", "RAMBO_UGOTIT", "RAMBO_NOPROB", "RAMBO_ONIT"],
                        true,
                    ),
                    ("MOEBIUS", Reply::Select) => (&["YES", "COMMANDER", "HELLO", "HMMM"], true),
                    ("MOEBIUS", Reply::Move) => (&["OF_COURSE", "YESYES"], true),
                    (_, Reply::Select) if class.is_civilian => {
                        civilian(&["GIRL_YEAH"], &["GUY_YEAH"])
                    }
                    (_, _) if class.is_civilian => civilian(&["GIRL_OKAY"], &["GUY_OKAY"]),
                    (_, Reply::Select) => (
                        &[
                            "ACKNOWL", "REPORT", "REPORT", "YESSIR", "YESSIR", "READY", "AWAIT",
                        ],
                        true,
                    ),
                    (_, Reply::Move) => (
                        &[
                            "MOVEOUT",
                            "MOVEOUT",
                            "MOVEOUT",
                            "ROGER",
                            "RIGHT_AWAY",
                            "UGOTIT",
                            "AFFIRM",
                            "AFFIRM",
                        ],
                        true,
                    ),
                    (_, Reply::Attack) => (
                        &[
                            "RIGHT_AWAY",
                            "AFFIRM",
                            "AFFIRM",
                            "UGOTIT",
                            "NO_PROB",
                            "YESSIR",
                            "YESSIR",
                            "YESSIR",
                        ],
                        true,
                    ),
                }
            }
            _ => (&[], false),
        }
    }

    /// The object answers the player. Where the DLL would (`draw`), the
    /// original's `Sim_Random_Pick` picks the words and they are heard.
    /// Otherwise the sound-only random number picks them, and they are
    /// heard only if nothing else answered the player's orders this tick
    /// ([`World::end_of_orders`]).
    ///
    /// port: INFANTRY.CPP, UNIT.CPP, AIRCRAFT.CPP Response_Select,
    /// Response_Move, Response_Attack
    pub(crate) fn respond(&mut self, object: ObjectRef, reply: Reply, draw: bool) {
        let (table, picked) = self.replies(object, reply);
        if table.is_empty() {
            return;
        }
        let pick = if picked && draw {
            self.sim_random.irandom(0, table.len() as i32 - 1) as usize
        } else if picked {
            self.sound_pick(table.len())
        } else {
            0
        };
        let mut name = table[pick];
        // Dinosaurs have their own words.
        if let ObjectRef::Unit(i) = object
            && matches!(
                self.units[i].class().name,
                "TRIC" | "TREX" | "RAPT" | "STEG"
            )
        {
            name = if reply == Reply::Select {
                "DINOYES"
            } else {
                "DINOMOUT"
            };
        }
        // Soldiers' voices go by their number; vehicles' by theirs, negated.
        let variation = match object {
            ObjectRef::Infantry(i) => i as i32 + 1,
            ObjectRef::Unit(i) | ObjectRef::Aircraft(i) => -(i as i32 + 1),
            _ => 0,
        };
        let voc = voc(name);
        if draw {
            self.sounds.push(Sound::Effect {
                voc,
                variation,
                coord: None,
            });
            self.replied = true;
        } else if self.quiet_reply.is_none() {
            self.quiet_reply = Some(Sound::QuietReply { voc, variation });
        }
    }

    /// The player's orders this tick are done: if nothing answered them, the
    /// first reply the DLL left silent is heard.
    pub(crate) fn end_of_orders(&mut self) {
        if let Some(sound) = self.quiet_reply.take()
            && !self.replied
        {
            self.sounds.push(sound);
        }
        self.replied = false;
    }

    /// A number from 0 to `n - 1` from the sound-only random numbers (a
    /// 32-bit linear congruential generator).
    fn sound_pick(&mut self, n: usize) -> usize {
        self.sound_random = self
            .sound_random
            .wrapping_mul(1_103_515_245)
            .wrapping_add(12345);
        ((self.sound_random >> 16) as usize) % n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_sound() {
        for name in [
            "VEHIC",
            "UNIT",
            "YESSIR",
            "AWAIT",
            "MOVEOUT",
            "ACKNOWL",
            "AFFIRM",
            "RAMBO_YEA",
            "RAMBO_YES",
            "RAMBO_YO",
            "RAMBO_UGOTIT",
            "RAMBO_ONIT",
            "RAMBO_NOPROB",
            "YES",
            "COMMANDER",
            "HELLO",
            "HMMM",
            "OF_COURSE",
            "YESYES",
            "GIRL_YEAH",
            "GUY_YEAH",
            "GIRL_OKAY",
            "GUY_OKAY",
            "REPORT",
            "READY",
            "ROGER",
            "RIGHT_AWAY",
            "UGOTIT",
            "NO_PROB",
            "DINOYES",
            "DINOMOUT",
        ] {
            voc(name);
        }
    }
}
