//! The game's sound out of the speakers: each tick's sounds go through the
//! original's rules ([`td_assets::audio`]) with the view as it is on screen,
//! into a mixer that a never-ending audio source reads from.
//!
//! - `M` mutes and unmutes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::audio::{
    AddAudioSource, AudioPlayer, ChannelCount, Decodable, Sample, SampleRate, Source,
};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use td_assets::GameData;
use td_assets::audio::{Audio, Mixer, OUTPUT_RATE, View};
use td_sim::coord::xy_coord;

use crate::live::Game;
use crate::map_camera::MapSize;
use crate::map_camera::{MapCamera, MapView};

/// Stereo frames mixed at a time: about 23 ms.
const BLOCK: usize = 512;

/// The game data the sounds are read from, and the game's side of the sound.
#[derive(Resource)]
pub struct SoundData {
    pub data: GameData,
    pub audio: Audio,
}

/// What the interface says itself, where the classic game's buttons speak
/// and the DLL's (which the simulation follows) don't: heard with the
/// game's sounds.
#[derive(Resource, Default)]
pub struct UiSounds(pub Vec<td_sim::sound::Sound>);

impl UiSounds {
    /// A sound heard the same wherever the player looks, by its name in the
    /// effects table (`"UP"`).
    pub fn effect(&mut self, name: &str) {
        if let Some(voc) = td_data::SoundEffect::number(name) {
            self.0.push(td_sim::sound::Sound::Effect {
                voc: voc as u8,
                variation: 0,
                coord: None,
            });
        }
    }

    /// An announcement, by its name in the speech table (`"NO_FACTORY"`).
    pub fn speak(&mut self, name: &str) {
        if let Some(vox) = td_data::Speech::number(name) {
            self.0.push(td_sim::sound::Sound::Speech { vox: vox as u8 });
        }
    }
}

/// Sound files to play as they are, centred, at a volume out of 255 (scaled
/// by the volume option): the score screen's and the map's.
#[derive(Resource, Default)]
pub struct Samples(pub Vec<(&'static str, u8)>);

/// The mixer, shared with the audio thread.
#[derive(Resource, Clone)]
pub(crate) struct SharedMixer(pub(crate) Arc<Mutex<Mixer>>);

pub struct SoundPlugin {
    /// Whether it goes to the speakers.
    pub aloud: bool,
}

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<MixerStream>()
            .insert_resource(SharedMixer(Arc::new(Mutex::new(Mixer::default()))))
            .init_resource::<UiSounds>()
            .init_resource::<Samples>()
            .add_systems(Update, (mute, hear).chain());
        if self.aloud {
            app.add_systems(Startup, start_stream);
        }
    }
}

/// The mixer's output as an audio asset: playing it plays whatever the mixer
/// has, forever.
#[derive(Asset, TypePath)]
struct MixerStream(Arc<Mutex<Mixer>>);

impl Decodable for MixerStream {
    type Decoder = MixerSource;

    fn decoder(&self) -> MixerSource {
        MixerSource {
            mixer: self.0.clone(),
            block: vec![0.0; BLOCK * 2],
            at: BLOCK * 2,
        }
    }
}

/// Samples from the mixer, a block at a time.
struct MixerSource {
    mixer: Arc<Mutex<Mixer>>,
    block: Vec<f32>,
    at: usize,
}

impl Iterator for MixerSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at == self.block.len() {
            match self.mixer.lock() {
                Ok(mut mixer) => mixer.render(&mut self.block),
                Err(_) => self.block.fill(0.0),
            }
            self.at = 0;
        }
        let s = self.block[self.at];
        self.at += 1;
        Some(s as Sample)
    }
}

impl Source for MixerSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).expect("two channels")
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(OUTPUT_RATE).expect("a rate")
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn start_stream(
    mut commands: Commands,
    mixer: Res<SharedMixer>,
    mut streams: ResMut<Assets<MixerStream>>,
) {
    let handle = streams.add(MixerStream(mixer.0.clone()));
    commands.spawn(AudioPlayer::<MixerStream>(handle));
}

/// `M` mutes (the sound volume option at 0) and unmutes; not on the score
/// screen, where a name is typed, nor the map after it.
fn mute(
    keys: Res<ButtonInput<KeyCode>>,
    ending: Res<crate::ending::Ending>,
    mut sound: ResMut<SoundData>,
    prefs: Res<crate::prefs::Prefs>,
    mut volume: Local<u8>,
) {
    if keys.just_pressed(KeyCode::KeyM) && *ending != crate::ending::Ending::Score {
        if sound.audio.volume == 0 {
            sound.audio.volume = if *volume == 0 {
                prefs.settings.volume.max(1)
            } else {
                *volume
            };
            info!("sound on");
        } else {
            *volume = sound.audio.volume;
            sound.audio.volume = 0;
            info!("sound off");
        }
    }
}

/// What the game heard since the last frame plays, as loud as the view
/// makes it; and the announcer moves on to what's waiting.
#[allow(clippy::too_many_arguments)]
fn hear(
    mut game: ResMut<Game>,
    mut sound: ResMut<SoundData>,
    mut ui: ResMut<UiSounds>,
    mut samples: ResMut<Samples>,
    mixer: Res<SharedMixer>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&GlobalTransform, &Projection), With<MapCamera>>,
    map_view: Res<MapView>,
    map_size: Res<MapSize>,
) {
    let mut heard = game.world.take_sounds();
    heard.append(&mut ui.0);
    let view = view(&game, &windows, &cameras, &map_view, map_size.0).unwrap_or(View::everything());
    let Ok(mut mixer) = mixer.0.lock() else {
        return;
    };
    let SoundData { data, audio } = &mut *sound;
    for s in heard {
        audio.hear(data, &mut mixer, s, view);
    }
    for (name, volume) in samples.0.drain(..) {
        audio.play_sample(data, &mut mixer, name, volume);
    }
    audio.speak_ai(data, &mut mixer);
}

/// The part of the map on screen.
fn view(
    game: &Game,
    windows: &Query<&Window, With<PrimaryWindow>>,
    cameras: &Query<(&GlobalTransform, &Projection), With<MapCamera>>,
    map_view: &MapView,
    size: Vec2,
) -> Option<View> {
    let window = windows.single().ok()?;
    let (transform, projection) = cameras.single().ok()?;
    let Projection::Orthographic(ortho) = projection else {
        return None;
    };
    let centre = transform.translation().truncate();
    let shown = if map_view.0.is_empty() {
        window.size()
    } else {
        map_view.0.size()
    };
    let half = shown * ortho.scale / 2.0;
    // The map picture is centred on the origin, y up; its pixels count from
    // the top left of the playable area, 24 to a cell.
    let left = centre.x - half.x + size.x / 2.0;
    let top = size.y / 2.0 - (centre.y + half.y);
    let bounds = game.world.bounds;
    let lepton = |pixel: f32, origin: i32| (((origin * 24) as f32 + pixel) * 256.0 / 24.0).max(0.0);
    Some(View {
        coord: xy_coord(lepton(left, bounds.x) as u16, lepton(top, bounds.y) as u16),
        width: (half.x * 2.0 * 256.0 / 24.0) as i32,
        height: (half.y * 2.0 * 256.0 / 24.0) as i32,
    })
}
