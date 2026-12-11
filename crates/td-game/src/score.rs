//! The score screen after a win (see [`td_assets::score_screen`]), then
//! the map of the world where the player picks the next mission (see
//! [`td_assets::map_select`]), filling the window at the interface's scale
//! over black. The show runs on a thread of its own, a tick every 1/60 s
//! as the original's timer ran, sending its frames and sounds here and
//! taking the keys and clicks from here. The hall of fame is kept in
//! `HALLFAME.DAT` in the user's data folder (the original kept it beside
//! the game).
//!
//! As the original, there are neither after the campaign's last mission
//! (the ending comes instead).
//!
//! port: SCENARIO.CPP Do_Win (`Score.Presentation()`, `Map_Selection()`)

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key as LogicalKey, KeyboardInput};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use td_assets::map_select::{MapArt, map_selection};
use td_assets::score_screen::{
    Fame, Host, Key, NUM_FAME, ScoreArt, presentation, read_fame, write_fame,
};
use td_formats::Palette;
use td_sim::house::House;

use crate::campaign::Campaign;
use crate::ending::{Ending, EndingArt, EndingSet};
use crate::live::Game;
use crate::music::Music;
use crate::sidebar::{Sidebar, UI_LAYER};
use crate::sound::{Samples, SoundData};
use td_assets::theme::Song;

/// What the show's thread sends.
enum Message {
    Frame(Vec<u8>, Box<Palette>),
    Sound(&'static str, u8),
    Theme(Song),
    /// The hall of fame, if the score screen was shown, and the country
    /// picked on the map.
    Done(Option<Box<[Fame; NUM_FAME]>>, usize),
}

/// The show under way.
#[derive(Resource)]
struct Running {
    messages: Mutex<Receiver<Message>>,
    keys: Sender<Key>,
    image: Handle<Image>,
}

/// A full-screen show's picture (the score screen's, a movie's), and the
/// black behind it: kept at the interface's scale in the middle of the
/// window.
#[derive(Component)]
pub(crate) struct ScreenSprite;

/// The black behind a full-screen show.
#[derive(Component)]
pub(crate) struct Backdrop;

/// The score screen's systems, which the next mission's loading follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScoreSet;

pub struct ScorePlugin;

impl Plugin for ScorePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (start, input, show, layout)
                .chain()
                .after(EndingSet)
                .in_set(ScoreSet),
        );
    }
}

/// The show's side: frames and sounds out, keys in, a tick every 1/60 s.
struct ThreadHost {
    messages: Sender<Message>,
    keys: Receiver<Key>,
    next: Instant,
}

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

impl Host for ThreadHost {
    fn tick(&mut self, screen: &[u8], palette: &Palette) -> Vec<Key> {
        let _ = self
            .messages
            .send(Message::Frame(screen.to_vec(), Box::new(palette.clone())));
        self.next += TICK;
        let now = Instant::now();
        if self.next > now {
            std::thread::sleep(self.next - now);
        } else if now - self.next > TICK * 6 {
            // Fallen far behind (the window was dragged, say): carry on from now.
            self.next = now;
        }
        self.keys.try_iter().collect()
    }

    fn play(&mut self, sound: &'static str, volume: u8) {
        let _ = self.messages.send(Message::Sound(sound, volume));
    }

    fn theme(&mut self, song: Song) {
        let _ = self.messages.send(Message::Theme(song));
    }
}

/// Where the hall of fame is kept: the user's data folder.
fn fame_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("rustydawn").join("HALLFAME.DAT"))
}

/// After the win's banner: the score screen and the map, unless the
/// campaign has ended or there are none to show; then the next mission.
#[allow(clippy::too_many_arguments)]
fn start(
    mut commands: Commands,
    mut ending: ResMut<Ending>,
    game: Res<Game>,
    mut sound: ResMut<SoundData>,
    ending_art: Res<EndingArt>,
    mut images: ResMut<Assets<Image>>,
    mut campaign: ResMut<Campaign>,
) {
    if *ending != (Ending::Over { won: true }) {
        return;
    }
    campaign.choice = 0;
    let score = game.world.score();
    let info = &game.world.scenario;
    let last = match info.player {
        House::Good => info.number == 15,
        House::Bad => info.number == 13,
        _ => false,
    };
    if last {
        *ending = Ending::Advance;
        return;
    }
    let strings = &ending_art.ui.strings;
    let score_art = match ScoreArt::load(&mut sound.data, strings, score.house) {
        Ok(art) => Some(art),
        Err(e) => {
            warn!("no score screen: {e:#}");
            None
        }
    };
    let west = info.direction == b'W';
    let map_art = match MapArt::load(&mut sound.data, strings, info.player, info.number, west) {
        Ok(art) => art,
        Err(e) => {
            warn!("no map of the world: {e:#}");
            None
        }
    };
    if score_art.is_none() && map_art.is_none() {
        *ending = Ending::Advance;
        return;
    }
    if score_art.is_some() {
        info!(
            "score: {} (leadership {}%, efficiency {}%, {} min)",
            score.total, score.leadership, score.efficiency, score.minutes
        );
    }
    let mut fame = fame_path()
        .and_then(|p| std::fs::read(p).ok())
        .map_or_else(Default::default, |bytes| read_fame(&bytes));
    let (messages, from_show) = channel();
    let (to_show, keys) = channel();
    std::thread::spawn(move || {
        let mut host = ThreadHost {
            messages,
            keys,
            next: Instant::now(),
        };
        let fame = score_art.map(|art| {
            presentation(&art, &score, &mut fame, &mut host);
            Box::new(fame)
        });
        let choice = map_art.map_or(0, |art| map_selection(&art, &mut host));
        let _ = host.messages.send(Message::Done(fame, choice));
    });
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
    commands.insert_resource(Running {
        messages: Mutex::new(from_show),
        keys: to_show,
        image,
    });
    *ending = Ending::Score;
}

/// Keys and clicks go to the show: letters for the name, Backspace and
/// Return; a left click where it is on the 640×400 screen; anything else
/// only hurries it along.
fn input(
    running: Option<Res<Running>>,
    mut typed: MessageReader<KeyboardInput>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    sidebar: Res<Sidebar>,
) {
    let Some(running) = running else {
        typed.clear();
        return;
    };
    for event in typed.read() {
        if event.state != ButtonState::Pressed {
            continue;
        }
        let key = match &event.logical_key {
            LogicalKey::Backspace => Key::Backspace,
            LogicalKey::Enter => Key::Return,
            LogicalKey::Space => Key::Char(b' '),
            LogicalKey::Character(s) => match s.as_bytes() {
                [c] if c.is_ascii() => Key::Char(*c),
                _ => Key::Other,
            },
            _ => Key::Other,
        };
        let _ = running.keys.send(key);
    }
    for button in mouse.get_just_pressed() {
        let key = match (button, window.cursor_position()) {
            (MouseButton::Left, Some(at)) => {
                // The screen is centred in the window at the interface's scale.
                let corner = (window.size() - Vec2::new(640.0, 400.0) * sidebar.scale) / 2.0;
                let p = (at - corner) / sidebar.scale;
                Key::Click(p.x.floor() as i32, p.y.floor() as i32)
            }
            _ => Key::Other,
        };
        let _ = running.keys.send(key);
    }
}

/// Puts the latest frame on screen and its sounds into the mixer; when the
/// show is over, keeps the hall of fame and moves on to the mission picked.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    running: Option<Res<Running>>,
    mut ending: ResMut<Ending>,
    mut campaign: ResMut<Campaign>,
    mut images: ResMut<Assets<Image>>,
    mut samples: ResMut<Samples>,
    mut music: ResMut<Music>,
    sprites: Query<Entity, With<ScreenSprite>>,
) {
    let Some(running) = running else {
        return;
    };
    let mut latest = None;
    let mut done = None;
    let Ok(messages) = running.messages.lock() else {
        return;
    };
    for message in messages.try_iter() {
        match message {
            Message::Frame(pixels, palette) => latest = Some((pixels, palette)),
            Message::Sound(name, volume) => samples.0.push((name, volume)),
            Message::Theme(song) => music.queue(song),
            Message::Done(fame, choice) => done = Some((fame, choice)),
        }
    }
    drop(messages);
    if let Some((pixels, palette)) = latest
        && let Some(mut image) = images.get_mut(&running.image)
    {
        image.data = Some(palette.to_rgba(&pixels, false));
    }
    if let Some((fame, choice)) = done {
        campaign.choice = choice;
        if let Some(fame) = fame
            && let Some(path) = fame_path()
        {
            let saved = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, write_fame(&fame)));
            if let Err(e) = saved {
                warn!("couldn't keep the hall of fame in {}: {e}", path.display());
            }
        }
        for entity in &sprites {
            commands.entity(entity).despawn();
        }
        images.remove(&running.image);
        commands.remove_resource::<Running>();
        *ending = Ending::Advance;
    }
}

/// The screen at the interface's scale in the middle of the window, black
/// all round.
fn layout(
    window: Single<&Window, With<PrimaryWindow>>,
    sidebar: Res<Sidebar>,
    mut sprites: Query<(&mut Sprite, &mut Transform, Has<Backdrop>), With<ScreenSprite>>,
) {
    let size = window.size();
    let screen = Vec2::new(640.0, 400.0) * sidebar.scale;
    // Its top-left corner a quarter of a pixel past a whole one: the
    // nearest texel is then never a tie, which the quad's two triangles
    // could break differently (at 1.5× the black odd lines left a seam
    // along the diagonal).
    let factor = window.scale_factor();
    let physical = Vec2::new(
        window.physical_width() as f32,
        window.physical_height() as f32,
    );
    let corner = (physical - screen * factor) / 2.0;
    let nudge = (Vec2::splat(0.25) - corner.fract()) / factor;
    for (mut sprite, mut transform, backdrop) in &mut sprites {
        if backdrop {
            sprite.custom_size = Some(size);
        } else {
            sprite.custom_size = Some(screen);
            transform.translation.x = nudge.x;
            transform.translation.y = -nudge.y;
        }
    }
}
