//! The movies between missions: each one's frames decoded on a thread of
//! its own (see [`td_assets::movie`]) and shown at the interface's scale
//! over black, its sound through the mixer, the pictures kept in step with
//! the sound. Escape skips a movie, as the original allows.
//!
//! A mission starts with its intro, briefing and action movies (see
//! [`td_sim::campaign::Movies::at_start`]); its win or loss movie follows
//! the banner. The briefing box comes after them only when there is no
//! briefing movie, as the original's code shows it for a mission whose
//! movie is missing.
//!
//! The endings' movies are queued by [`crate::finale`].
//!
//! Not yet: the fade to black before each movie.
//!
//! port: CONQUER.CPP Play_Movie, VQ_Call_Back; SCENARIO.CPP
//! Start_Scenario, Do_Win, Do_Lose (`Play_Movie`)

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use td_assets::GameData;
use td_assets::movie::MovieScreen;
use td_formats::{Palette, Vqa};
use td_sim::campaign::Movies;
use td_sim::scenario::ScenarioInfo;

use crate::ending::{Ending, EndingSet};
use crate::music::Music;
use crate::score::{Backdrop, ScreenSprite};
use crate::sidebar::UI_LAYER;
use crate::sound::{SharedMixer, SoundData};

/// The movies still to play, and where the game goes after them.
#[derive(Resource, Default)]
pub struct MovieQueue {
    names: VecDeque<String>,
    then: Option<Ending>,
}

impl MovieQueue {
    /// Plays the movies of `names` that the data has, then goes to `then`:
    /// returns the state to go to now.
    pub fn play(&mut self, data: &GameData, names: Vec<String>, then: Ending) -> Ending {
        self.names = names
            .into_iter()
            .filter(|n| data.has(&format!("{n}.VQA")))
            .collect();
        if self.names.is_empty() {
            self.then = None;
            then
        } else {
            self.then = Some(then);
            Ending::Movie
        }
    }

    /// A mission's start: its movies and music, then its briefing box if
    /// it has a briefing (`text`) but no briefing movie, else play. A
    /// replay has no briefing; a new game begun by choosing a side has the
    /// side's first briefing first (and GDI's isn't played twice).
    ///
    /// port: SCENARIO.CPP Start_Scenario; INTRO.CPP Choose_Side (the
    /// briefing)
    pub fn mission_start(
        &mut self,
        music: &mut Music,
        data: &GameData,
        movies: &Movies,
        (info, text): (&ScenarioInfo, &str),
        start: Start,
    ) -> Ending {
        let briefing = start != Start::Replay;
        let chose_side = start == Start::ChoseSide;
        let mut names = movies.at_start(info, briefing, chose_side);
        if chose_side {
            let first = match info.player {
                td_sim::house::House::Good => "GDI1",
                _ => "NOD1PRE",
            };
            names.insert(0, first.to_string());
        }
        let briefed = names.contains(&movies.brief) && data.has(&format!("{}.VQA", movies.brief));
        music.mission_start(info, movies, briefing, briefed);
        let then = if briefing && !briefed && !text.is_empty() {
            Ending::Briefing { pressed: None }
        } else {
            Ending::Playing
        };
        self.play(data, names, then)
    }
}

/// How a mission comes to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Named on the command line, or next in the campaign.
    Mission,
    /// Played again after a loss: no briefing.
    Replay,
    /// A new game, begun by choosing a side.
    ChoseSide,
}

/// What the decoding thread sends.
enum Message {
    /// The sound: samples, rate, and whether stereo.
    Sound(Vec<i16>, u32, bool),
    /// A frame: the 640×400 screen and its palette.
    Frame(Vec<u8>, Box<Palette>),
}

/// The movie playing.
#[derive(Resource)]
struct Playing {
    name: String,
    messages: Mutex<Receiver<Message>>,
    frame_rate: f64,
    sound: Option<(Vec<i16>, u32, bool)>,
    /// When the first frame was shown, and whether the sound started then.
    started: Option<(Instant, bool)>,
    /// Frames shown so far.
    shown: usize,
    image: Handle<Image>,
}

pub struct MoviePlugin;

impl Plugin for MoviePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MovieQueue>()
            .add_systems(Update, (next, show).chain().after(EndingSet));
    }
}

/// Starts the next movie in the queue, or when there are no more, takes
/// the movies' screen away and goes on.
fn next(
    mut commands: Commands,
    playing: Option<Res<Playing>>,
    mut queue: ResMut<MovieQueue>,
    mut ending: ResMut<Ending>,
    mut sound: ResMut<SoundData>,
    mut images: ResMut<Assets<Image>>,
    sprites: Query<Entity, With<ScreenSprite>>,
) {
    if *ending != Ending::Movie || playing.is_some() {
        return;
    }
    let Some(name) = queue.names.pop_front() else {
        for entity in &sprites {
            commands.entity(entity).despawn();
        }
        *ending = queue.then.take().unwrap_or(Ending::Playing);
        return;
    };
    let vqa = match td_assets::movie::load(&mut sound.data, &name) {
        Ok(Some(vqa)) => vqa,
        Ok(None) => return,
        Err(e) => {
            warn!("can't play {name}: {e:#}");
            return;
        }
    };
    info!("movie {name}");
    let frame_rate = f64::from(vqa.header.frame_rate.max(1));
    let (to_main, messages) = sync_channel(4);
    std::thread::spawn(move || decode(vqa, to_main));
    let image = images.add(Image::new(
        Extent3d {
            width: 640,
            height: 400,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; 640 * 400 * 4],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    ));
    for entity in &sprites {
        commands.entity(entity).despawn();
    }
    commands.spawn((
        Sprite::from_color(Color::BLACK, Vec2::ONE),
        Transform::from_xyz(0.0, 0.0, 8.0),
        RenderLayers::layer(UI_LAYER),
        ScreenSprite,
        Backdrop,
    ));
    commands.spawn((
        Sprite::from_image(image.clone()),
        Transform::from_xyz(0.0, 0.0, 8.5),
        RenderLayers::layer(UI_LAYER),
        ScreenSprite,
    ));
    commands.insert_resource(Playing {
        name,
        messages: Mutex::new(messages),
        frame_rate,
        sound: None,
        started: None,
        shown: 0,
        image,
    });
}

/// The decoding thread: the sound, then the frames as they're wanted.
fn decode(vqa: Vqa, to_main: SyncSender<Message>) {
    let h = vqa.header;
    if h.sample_rate > 0 {
        let sound = Message::Sound(vqa.audio(), u32::from(h.sample_rate), h.channels == 2);
        if to_main.send(sound).is_err() {
            return;
        }
    }
    let mut screen = MovieScreen::new(&vqa);
    loop {
        match screen.advance(&vqa) {
            Ok(true) => {
                let frame =
                    Message::Frame(screen.screen().to_vec(), Box::new(screen.palette().clone()));
                if to_main.send(frame).is_err() {
                    return;
                }
            }
            Ok(false) => return,
            Err(e) => {
                warn!("movie: {e}");
                return;
            }
        }
    }
}

/// Shows the frame the sound has got to (or the clock, for a silent
/// movie); Escape skips the movie. At its end the next one starts.
fn show(
    mut commands: Commands,
    playing: Option<ResMut<Playing>>,
    mixer: Res<SharedMixer>,
    sound: Res<SoundData>,
    keys: Res<ButtonInput<KeyCode>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(mut playing) = playing else {
        return;
    };
    // M mutes the movie as it does the game.
    if let Ok(mut mixer) = mixer.0.lock() {
        mixer.mute_movie(sound.audio.volume == 0);
    }
    let mut done = keys.just_pressed(KeyCode::Escape);
    if done {
        info!("movie {} skipped", playing.name);
    }
    let mut latest = None;
    while !done {
        // Which frame is due: by the sound's clock while it plays and keeps
        // up, else by the wall clock.
        let due = match playing.started {
            None => 0,
            Some((start, with_sound)) => {
                let wall = start.elapsed().as_secs_f64();
                let heard = if with_sound {
                    mixer.0.lock().ok().and_then(|m| m.movie_time())
                } else {
                    None
                };
                let t = heard.filter(|h| (wall - h).abs() < 0.5).unwrap_or(wall);
                (t * playing.frame_rate) as usize
            }
        };
        if playing.started.is_some() && playing.shown > due {
            break;
        }
        let message = match playing.messages.lock() {
            Ok(messages) => messages.try_recv(),
            Err(_) => Err(std::sync::mpsc::TryRecvError::Disconnected),
        };
        match message {
            Ok(Message::Sound(samples, rate, stereo)) => {
                playing.sound = Some((samples, rate, stereo))
            }
            Ok(Message::Frame(screen, palette)) => {
                if playing.started.is_none() {
                    // The sound starts with the first frame.
                    let sound = playing.sound.take();
                    if let (Some((samples, rate, stereo)), Ok(mut mixer)) = (&sound, mixer.0.lock())
                    {
                        mixer.play_movie(samples, *rate, *stereo);
                    }
                    playing.started = Some((Instant::now(), sound.is_some()));
                }
                playing.shown += 1;
                latest = Some((screen, palette));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => done = true,
        }
    }
    if let Some((screen, palette)) = latest
        && let Some(mut image) = images.get_mut(&playing.image)
    {
        image.data = Some(palette.to_rgba(&screen, false));
    }
    if done {
        let secs = playing
            .started
            .map_or(0.0, |(start, _)| start.elapsed().as_secs_f64());
        info!(
            "movie {}: {} frames in {secs:.1}s",
            playing.name, playing.shown
        );
        if let Ok(mut mixer) = mixer.0.lock() {
            mixer.stop_movie();
        }
        images.remove(&playing.image);
        commands.remove_resource::<Playing>();
    }
}
