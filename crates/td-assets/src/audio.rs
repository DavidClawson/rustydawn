//! Playing the game's sounds: the original's rules for how loud a sound is
//! and where it is heard from, its five-channel sample player, and the
//! announcer's one-sound queue.
//!
//! [`Audio`] takes what the sim heard ([`td_sim::sound::Sound`]) on the game's
//! side; [`Mixer`] makes the samples, wherever they are wanted (a sound card's
//! thread, or a WAV file).
//!
//! The original mixes linearly (the DOS sound driver's volumes are linear),
//! so volumes here are linear too.
//!
//! port: AUDIO.CPP Sound_Effect, Speak, Speak_AI; the Westwood library's
//! Play_Sample and Get_Free_Sample_Handle (as in Vanilla-Conquer
//! common/soundio.cpp)

use std::collections::HashMap;
use std::sync::Arc;

use td_data::SOUND_EFFECTS;
use td_formats::{Aud, MsAdpcm};
use td_sim::coord::{Coordinate, coord_cell};
use td_sim::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use td_sim::map::CellNumber;
use td_sim::shroud::cell_distance;
use td_sim::sound::Sound;

use crate::game_data::GameData;

/// How many sounds play at once (the Westwood library's `MAX_SFX`).
pub const CHANNELS: usize = 5;
/// The samples a second the mixer makes, in stereo: the Remaster's music's
/// rate, twice the rate of the game's sounds.
pub const OUTPUT_RATE: u32 = 44100;
/// The announcer's priority: above every sound effect.
const SPEECH_PRIORITY: u8 = 254;
/// The map's width in cells (C++ `MAP_CELL_W`).
const MAP_CELL_W: i32 = 64;

/// A decoded sound, in one channel.
#[derive(Debug)]
pub struct Pcm {
    pub rate: u32,
    pub samples: Vec<f32>,
}

impl Pcm {
    /// The sound from an `.AUD` file (a stereo one is mixed down).
    pub fn from_aud(aud: &Aud) -> Self {
        let scale = 1.0 / 32768.0;
        let samples = if aud.stereo {
            aud.samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| (f32::from(p[0]) + f32::from(p[1])) * 0.5 * scale)
                .collect()
        } else {
            aud.samples.iter().map(|&s| f32::from(s) * scale).collect()
        };
        Pcm {
            rate: aud.rate.max(1),
            samples,
        }
    }

    /// How long it plays, in seconds.
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.rate)
    }
}

/// The part of the map on screen, in cells (whole and part cells counted
/// from its top-left corner, C++ `TacticalCoord`, `TacLeptonWidth` and
/// `TacLeptonHeight`), in leptons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    /// The top left corner.
    pub coord: Coordinate,
    /// Its width and height in leptons.
    pub width: i32,
    pub height: i32,
}

impl View {
    /// A view of the whole map: everything is heard at full volume.
    pub fn everything() -> Self {
        View {
            coord: 0,
            width: MAP_CELL_W * 256,
            height: MAP_CELL_W * 256,
        }
    }

    /// Whether the cell counts as on screen. The original compares signed
    /// distances, so a cell above or left of the screen counts too (and is
    /// heard at full volume).
    ///
    /// port: DISPLAY.CPP DisplayClass::In_View
    fn in_view(&self, cell: CellNumber) -> bool {
        let x = (i32::from(cell) & 0x3F) * 256;
        let y = (i32::from(cell) >> 6) * 256;
        let tx = (self.coord & 0xFF00) as i32;
        let ty = ((self.coord >> 16) & 0xFF00) as i32;
        x - tx <= self.width + 255 && y - ty <= self.height + 255
    }
}

/// How loud a sound from `coord` is (0 to 255, before the volume option)
/// and where it is heard from (-0x7FFF left to 0x7FFF right): full and
/// central on screen; off it, fainter with distance from the screen's
/// corner, down to 25, and only to one side when it is far off to that side.
///
/// port: AUDIO.CPP Sound_Effect(VocType, COORDINATE, int)
pub fn distance_volume(coord: Option<Coordinate>, view: View) -> (u32, i32) {
    let Some(coord) = coord.filter(|&c| c != 0) else {
        return (0xFF, 0);
    };
    let cell = coord_cell(coord);
    if view.in_view(cell) {
        return (0xFF, 0);
    }
    let corner = coord_cell(view.coord);
    let distance = cell_distance(cell, corner).min(MAP_CELL_W) as u32;
    let distance = cardinal_to_fixed(MAP_CELL_W as u32, distance).min(0xFF);
    let distance = ((distance ^ 0xFF) / 2).max(25);

    let lepton_to_cell = |lepton: i32| (lepton + 0x80) >> 8;
    let view_cell_x = ((view.coord & 0xFFFF) >> 8) as i32;
    let mut pan = (i32::from(cell) & 0x3F) - (view_cell_x + (lepton_to_cell(view.width) >> 1));
    if pan.abs() > lepton_to_cell(view.width >> 1) {
        pan = (pan * 0x8000 / (MAP_CELL_W >> 2)).clamp(-0x7FFF, 0x7FFF);
    } else {
        pan = 0;
    }
    (distance, pan)
}

/// The game's side of the sound: the sounds loaded so far, the volume
/// option and the announcer's queue.
pub struct Audio {
    /// The sound effects volume option, 0 to 255 (C++ `Options.Volume`;
    /// CONQUER.INI's default when it doesn't say).
    pub volume: u8,
    loaded: HashMap<String, Option<Arc<Pcm>>>,
    /// The announcement waiting its turn (C++ `SpeakQueue`).
    speak_queue: Option<u8>,
}

impl Default for Audio {
    fn default() -> Self {
        Audio {
            volume: 0xA0,
            loaded: HashMap::new(),
            speak_queue: None,
        }
    }
}

impl Audio {
    /// A sound file, decoded, or `None` if the game data hasn't it (as with
    /// some sounds the classic archives don't ship: those play nothing).
    pub fn load(&mut self, data: &mut GameData, name: &str) -> Option<Arc<Pcm>> {
        self.loaded
            .entry(name.to_string())
            .or_insert_with(|| {
                if let Some(pcm) = crate::expansion::sound(name) {
                    return Some(Arc::new(pcm));
                }
                let bytes = data.try_read(name).ok().flatten()?;
                let aud = Aud::from_bytes(&bytes).ok()?;
                Some(Arc::new(Pcm::from_aud(&aud)))
            })
            .clone()
    }

    /// The player hears something: a sound effect plays (if a channel can
    /// be had), or an announcement is queued if none is waiting.
    ///
    /// port: AUDIO.CPP Sound_Effect (both), Speak, Stop_Speaking
    pub fn hear(&mut self, data: &mut GameData, mixer: &mut Mixer, sound: Sound, view: View) {
        if self.volume == 0 {
            return;
        }
        let sound = match sound {
            Sound::QuietReply { voc, variation } => Sound::Effect {
                voc,
                variation,
                coord: None,
            },
            other => other,
        };
        match sound {
            Sound::QuietReply { .. } => unreachable!("played as an effect"),
            Sound::Effect { voc, coord, .. } => {
                let (distance, pan) = distance_volume(coord, view);
                let volume = fixed_to_cardinal(distance, u32::from(self.volume)).min(255);
                let Some(pcm) = self.load(data, &sound.file_name()) else {
                    return;
                };
                let priority = u32::from(SOUND_EFFECTS[usize::from(voc)].priority);
                let priority = fixed_to_cardinal(priority, volume).min(255) as u8;
                mixer.play(pcm, priority, volume as u8, pan as i16, false);
            }
            Sound::Speech { vox } => {
                // (The original also skips the one playing, but never
                // records which that is.)
                if self.speak_queue.is_none() {
                    self.speak_queue = Some(vox);
                }
            }
            Sound::StopSpeaking => {
                self.speak_queue = None;
                mixer.stop_speaking();
            }
        }
    }

    /// Plays a sound file at full priority, centred, at `volume` (out of
    /// 255) scaled by the volume option, as the score screen and other
    /// full-screen shows do. Returns false if it couldn't be had or played.
    ///
    /// port: Play_Sample(sample, 255, Options.Normalize_Sound(volume))
    pub fn play_sample(
        &mut self,
        data: &mut GameData,
        mixer: &mut Mixer,
        name: &str,
        volume: u8,
    ) -> bool {
        if self.volume == 0 {
            return false;
        }
        let Some(pcm) = self.load(data, name) else {
            return false;
        };
        let volume = fixed_to_cardinal(u32::from(volume), u32::from(self.volume)).min(255);
        mixer.play(pcm, 255, volume as u8, 0, false)
    }

    /// Once the announcer has finished, the waiting announcement starts.
    /// Call it every frame.
    ///
    /// port: AUDIO.CPP Speak_AI
    pub fn speak_ai(&mut self, data: &mut GameData, mixer: &mut Mixer) {
        if mixer.is_speaking() {
            return;
        }
        if let Some(vox) = self.speak_queue.take()
            && let Some(pcm) = self.load(data, &Sound::Speech { vox }.file_name())
        {
            mixer.play(pcm, SPEECH_PRIORITY, self.volume, 0, true);
        }
    }

    /// Whether an announcement is playing or waiting.
    ///
    /// port: AUDIO.CPP Is_Speaking
    pub fn is_speaking(&self, mixer: &Mixer) -> bool {
        self.speak_queue.is_some() || mixer.is_speaking()
    }
}

/// One sound playing.
#[derive(Debug, Clone)]
struct Voice {
    pcm: Arc<Pcm>,
    /// Where in the sound, in its own samples.
    at: f64,
    priority: u8,
    left: f32,
    right: f32,
    speech: bool,
}

/// A track's sound.
#[derive(Debug, Clone)]
enum Samples {
    /// Samples, interleaved if stereo, at full scale 1.0.
    Whole(Arc<Vec<f32>>),
    /// Decoded a block at a time, as it plays: the block's number and its
    /// samples.
    Packed {
        sound: Arc<MsAdpcm>,
        block: Option<usize>,
        samples: Vec<i16>,
    },
}

impl Samples {
    /// How many sample frames it has.
    fn frames(&self, stereo: bool) -> usize {
        match self {
            Samples::Whole(samples) => samples.len() / if stereo { 2 } else { 1 },
            Samples::Packed { sound, .. } => sound.frames(),
        }
    }

    /// A frame's left and right.
    fn frame(&mut self, at: usize, stereo: bool) -> [f32; 2] {
        let width = if stereo { 2 } else { 1 };
        match self {
            Samples::Whole(samples) => [samples[at * width], samples[at * width + width - 1]],
            Samples::Packed {
                sound,
                block,
                samples,
            } => {
                let wanted = at / sound.block_frames;
                if *block != Some(wanted) {
                    sound.decode(wanted, samples);
                    *block = Some(wanted);
                }
                let i = at % sound.block_frames * width;
                [samples[i], samples[i + width - 1]].map(|s| f32::from(s) / 32768.0)
            }
        }
    }
}

/// A movie's sound or a piece of music, played beside the channels.
#[derive(Debug, Clone)]
struct Track {
    samples: Samples,
    stereo: bool,
    rate: u32,
    /// Where in the sound, in its own sample frames.
    at: f64,
    /// The frame there and the one after, to play what's between them.
    near: Option<(usize, [[f32; 2]; 2])>,
    /// 1.0 at full volume, 0.0 muted.
    gain: f32,
    /// How loud the recording is to be, whatever the volume.
    loudness: f32,
    /// How far through a fade it is: 1.0 until a fade starts, down to 0.0
    /// where it stops.
    level: f32,
    /// How much `level` drops each output frame while fading.
    fade: f32,
}

impl Track {
    fn new(samples: Samples, rate: u32, stereo: bool, gain: f32) -> Self {
        Track {
            samples,
            stereo,
            rate: rate.max(1),
            at: 0.0,
            near: None,
            gain,
            loudness: 1.0,
            level: 1.0,
            fade: 0.0,
        }
    }

    /// Adds the track into `out`; false once it has ended.
    fn render(&mut self, out: &mut [f32]) -> bool {
        let frames = self.samples.frames(self.stereo);
        let step = f64::from(self.rate) / f64::from(OUTPUT_RATE);
        for frame in out.as_chunks_mut::<2>().0 {
            let i = self.at as usize;
            if i >= frames || self.level <= 0.0 {
                return false;
            }
            let [from, to] = match self.near {
                Some((at, pair)) if at == i => pair,
                _ => {
                    let from = self.samples.frame(i, self.stereo);
                    let to = match i + 1 {
                        next if next < frames => self.samples.frame(next, self.stereo),
                        _ => from,
                    };
                    self.near = Some((i, [from, to]));
                    [from, to]
                }
            };
            let gain = self.gain * self.loudness * self.level;
            let t = (self.at - i as f64) as f32;
            frame[0] += (from[0] + (to[0] - from[0]) * t) * gain;
            frame[1] += (from[1] + (to[1] - from[1]) * t) * gain;
            self.at += step;
            self.level -= self.fade;
        }
        (self.at as usize) < frames && self.level > 0.0
    }
}

/// The sample player: five channels, each a sound with a priority, a
/// movie's sound track, and the music.
#[derive(Debug, Clone, Default)]
pub struct Mixer {
    channels: [Option<Voice>; CHANNELS],
    movie: Option<Track>,
    music: Option<Track>,
}

impl Mixer {
    /// Starts a sound on a free channel (the last free one), or else on the
    /// first whose sound matters no more than this one, stopping it.
    /// Returns false if every channel's sound matters more.
    ///
    /// port: Get_Free_Sample_Handle, Play_Sample
    pub fn play(
        &mut self,
        pcm: Arc<Pcm>,
        priority: u8,
        volume: u8,
        pan: i16,
        speech: bool,
    ) -> bool {
        let index = match self.channels.iter().rposition(Option::is_none) {
            Some(free) => free,
            None => match self
                .channels
                .iter()
                .position(|c| c.as_ref().is_some_and(|v| v.priority <= priority))
            {
                Some(taken) => taken,
                None => return false,
            },
        };
        let gain = f32::from(volume) / 255.0;
        let pan = f32::from(pan) / 32767.0;
        self.channels[index] = Some(Voice {
            pcm,
            at: 0.0,
            priority,
            left: gain * (1.0 - pan.max(0.0)),
            right: gain * (1.0 + pan.min(0.0)),
            speech,
        });
        true
    }

    /// The announcer stops.
    ///
    /// port: AUDIO.CPP Stop_Speaking
    pub fn stop_speaking(&mut self) {
        for channel in &mut self.channels {
            if channel.as_ref().is_some_and(|v| v.speech) {
                *channel = None;
            }
        }
    }

    /// Whether the announcer is speaking.
    pub fn is_speaking(&self) -> bool {
        self.channels.iter().flatten().any(|v| v.speech)
    }

    /// Starts a movie's sound (signed 16-bit samples, interleaved if
    /// `stereo`), stopping any other movie's.
    pub fn play_movie(&mut self, samples: &[i16], rate: u32, stereo: bool) {
        let samples = Arc::new(samples.iter().map(|&s| f32::from(s) / 32768.0).collect());
        self.movie = Some(Track::new(Samples::Whole(samples), rate, stereo, 1.0));
    }

    /// Starts a piece of music at `volume` (out of 255), stopping any
    /// other.
    ///
    /// port: File_Stream_Sample_Vol
    pub fn play_music(&mut self, pcm: &Pcm, volume: u8) {
        let samples = Arc::new(pcm.samples.clone());
        self.music = Some(Track::new(
            Samples::Whole(samples),
            pcm.rate,
            false,
            f32::from(volume) / 255.0,
        ));
    }

    /// Starts a piece of the Remaster's music at `volume` (out of 255),
    /// stopping any other, at that `loudness` at full volume. It's decoded
    /// as it plays.
    pub fn play_tune(&mut self, sound: MsAdpcm, volume: u8, loudness: f32) {
        let (rate, stereo) = (sound.rate, sound.stereo);
        let samples = Samples::Packed {
            sound: Arc::new(sound),
            block: None,
            samples: Vec::new(),
        };
        let track = Track::new(samples, rate, stereo, f32::from(volume) / 255.0);
        self.music = Some(Track { loudness, ..track });
    }

    /// The music's volume (out of 255), as the option changes.
    pub fn set_music_volume(&mut self, volume: u8) {
        if let Some(track) = &mut self.music {
            track.gain = f32::from(volume) / 255.0;
        }
    }

    /// Fades the music out over `seconds`, then stops it.
    ///
    /// port: Fade_Sample
    pub fn fade_music(&mut self, seconds: f32) {
        if let Some(track) = &mut self.music {
            let frames = (seconds * OUTPUT_RATE as f32).max(1.0);
            track.fade = track.fade.max(1.0 / frames);
        }
    }

    pub fn stop_music(&mut self) {
        self.music = None;
    }

    /// Whether music is playing (fading out counts).
    ///
    /// port: Sample_Status
    pub fn music_playing(&self) -> bool {
        self.music.is_some()
    }

    /// The movie's sound at full volume (the original plays it so) or muted.
    pub fn mute_movie(&mut self, muted: bool) {
        if let Some(track) = &mut self.movie {
            track.gain = if muted { 0.0 } else { 1.0 };
        }
    }

    pub fn stop_movie(&mut self) {
        self.movie = None;
    }

    /// How far the movie's sound has played, in seconds; `None` if there
    /// is none (or it has ended).
    pub fn movie_time(&self) -> Option<f64> {
        self.movie.as_ref().map(|t| t.at / f64::from(t.rate))
    }

    /// How many channels are playing.
    pub fn playing(&self) -> usize {
        self.channels.iter().flatten().count()
    }

    /// Mixes the next `out.len() / 2` stereo samples at [`OUTPUT_RATE`],
    /// interleaved left and right.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        for channel in &mut self.channels {
            let Some(voice) = channel else { continue };
            let step = f64::from(voice.pcm.rate) / f64::from(OUTPUT_RATE);
            let samples = &voice.pcm.samples;
            for frame in out.as_chunks_mut::<2>().0 {
                let i = voice.at as usize;
                if i >= samples.len() {
                    break;
                }
                let next = samples.get(i + 1).copied().unwrap_or(samples[i]);
                let t = (voice.at - i as f64) as f32;
                let s = samples[i] + (next - samples[i]) * t;
                frame[0] += s * voice.left;
                frame[1] += s * voice.right;
                voice.at += step;
            }
            if voice.at as usize >= samples.len() {
                *channel = None;
            }
        }
        for track in [&mut self.movie, &mut self.music] {
            if let Some(t) = track
                && !t.render(out)
            {
                *track = None;
            }
        }
        for s in out {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_sim::coord::{cell_coord, xy_cell};

    fn pcm(len: usize) -> Arc<Pcm> {
        Arc::new(Pcm {
            rate: OUTPUT_RATE,
            samples: vec![0.5; len],
        })
    }

    #[test]
    fn channels_go_by_priority() {
        let mut mixer = Mixer::default();
        for p in [10, 20, 5, 20, 1] {
            assert!(mixer.play(pcm(100), p, 255, 0, false));
        }
        // Full: a sound that matters less than all of them isn't played...
        assert!(!mixer.play(pcm(100), 0, 255, 0, false));
        // ... and one that matters takes the first channel that matters no
        // more. The channels were filled last first: 1, 20, 5, 20, 10.
        assert!(mixer.play(pcm(100), 6, 255, 0, false));
        let priorities: Vec<u8> = mixer
            .channels
            .iter()
            .flatten()
            .map(|v| v.priority)
            .collect();
        assert_eq!(priorities, [6, 20, 5, 20, 10]);
    }

    #[test]
    fn a_movie_plays_beside_the_channels_and_keeps_time() {
        let mut mixer = Mixer::default();
        mixer.play_movie(&[16384, -16384, 16384, -16384], OUTPUT_RATE, true);
        assert_eq!(mixer.movie_time(), Some(0.0));
        let mut out = [0.0f32; 2];
        mixer.render(&mut out);
        assert_eq!(out, [0.5, -0.5]);
        assert_eq!(mixer.movie_time(), Some(1.0 / f64::from(OUTPUT_RATE)));
        let mut out = [0.0f32; 4];
        mixer.render(&mut out);
        assert_eq!(out, [0.5, -0.5, 0.0, 0.0]);
        assert_eq!(mixer.movie_time(), None);
    }

    #[test]
    fn a_tune_is_decoded_as_it_plays() {
        // Two mono blocks, each 50 and then 100 held; at half the rate, so
        // there's a sample between each two.
        let block = [0u8, 16, 0, 100, 0, 50, 0, 0];
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend(26u32.to_le_bytes());
        let half = (OUTPUT_RATE / 2) as u16;
        for v in [2, 1, half, 0, 0, 0, 8, 4, 8, 4, 1, 256, 0] {
            wav.extend(v.to_le_bytes());
        }
        wav.extend(b"data\x10\0\0\0");
        wav.extend([block, block].concat());
        let sound = MsAdpcm::from_wav(wav).unwrap();
        assert_eq!(sound.frames(), 8);
        let mut mixer = Mixer::default();
        mixer.play_tune(sound, 255, 0.5);
        let mut out = [0.0f32; 34];
        mixer.render(&mut out);
        let left: Vec<f32> = out.iter().step_by(2).map(|s| s * 65536.0).collect();
        let once = [50.0, 75.0, 100.0, 100.0, 100.0, 100.0, 100.0];
        assert_eq!(left[..7], once);
        assert_eq!(left[7], 75.0, "on into the next block");
        assert_eq!(left[8..15], once);
        assert_eq!(left[15..], [100.0, 0.0]);
        assert!(!mixer.music_playing());
    }

    #[test]
    fn music_fades_out_then_stops() {
        let mut mixer = Mixer::default();
        let pcm = Pcm {
            rate: OUTPUT_RATE,
            samples: vec![0.5; 100],
        };
        mixer.play_music(&pcm, 255);
        let mut out = [0.0f32; 2];
        mixer.render(&mut out);
        assert_eq!(out, [0.5, 0.5]);
        // Over four frames: full, then 3/4, 1/2, 1/4, and gone.
        mixer.fade_music(4.0 / OUTPUT_RATE as f32);
        let mut out = [0.0f32; 10];
        mixer.render(&mut out);
        assert_eq!(
            out,
            [0.5, 0.5, 0.375, 0.375, 0.25, 0.25, 0.125, 0.125, 0.0, 0.0]
        );
        assert!(!mixer.music_playing());
    }

    #[test]
    fn sounds_end() {
        let mut mixer = Mixer::default();
        mixer.play(pcm(10), 1, 255, 0, true);
        assert!(mixer.is_speaking());
        let mut out = [0.0; 40];
        mixer.render(&mut out);
        assert_eq!(out[0], 0.5);
        assert_eq!(out[20], 0.0);
        assert!(!mixer.is_speaking());
    }

    #[test]
    fn off_screen_is_fainter() {
        // A screen 10 cells by 8 at cell (20, 20).
        let view = View {
            coord: cell_coord(xy_cell(20, 20) as CellNumber) & 0xFF00_FF00,
            width: 10 * 256,
            height: 8 * 256,
        };
        let at = |x, y| Some(cell_coord(xy_cell(x, y) as CellNumber));
        assert_eq!(distance_volume(at(25, 24), view), (0xFF, 0));
        // Above or left of the screen counts as on it.
        assert_eq!(distance_volume(at(5, 5), view), (0xFF, 0));
        // 16 cells right of the corner: (255 - 64) / 2, from one side.
        let (volume, pan) = distance_volume(at(36, 20), view);
        assert_eq!(volume, 95);
        assert!(pan > 0);
        // Far away: as faint as it gets.
        assert_eq!(distance_volume(at(62, 62), view).0, 25);
        // No place: full.
        assert_eq!(distance_volume(None, view), (0xFF, 0));
    }
}
