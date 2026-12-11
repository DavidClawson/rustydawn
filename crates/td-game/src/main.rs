//! The Bevy front end: it loads a scenario through `td-assets`, runs it (see
//! [`live`]), draws it with the reference renderer, and shows the playable
//! area in a resizable window you can pan and zoom. Without a scenario
//! named, the game starts as the original does, at its title and main menu
//! (see [`front`]).
//!
//! The screen is the 1995 game's, fitted to the window: the tab bar and the
//! sidebar (see [`sidebar`]) scaled to the window's height, and the map,
//! which can be zoomed, in the rest.

use std::path::PathBuf;

use anyhow::Result;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use clap::Parser;
use td_assets::GameData;

mod campaign;
mod cursor;
mod ending;
mod finale;
mod front;
mod live;
mod map_camera;
mod movie;
mod music;
mod score;
mod sidebar;
mod sound;

#[derive(Parser)]
#[command(
    about = "rustydawn: starts at the title and main menu, or plays the scenario named; then the campaign's next missions (Escape skips a movie; OK starts a mission after its briefing; left click selects and moves; the sidebar: left click builds, right click holds or cancels, Tab puts it away; the radar: left click looks there or sends the selection, right click or Map zooms; Repair or Sell, then a left click on a building (or wall) repairs or sells it, right click to stop; P pauses; M mutes; pan with the mouse at the window's edge, the arrow keys, WASD or a right-button drag; zoom with the mouse wheel or +/-; [ and ] change the game speed)"
)]
struct Cli {
    /// Scenario to play, e.g. SCG01EA (GDI mission 1) or SCB05EA, or a path to
    /// a scenario .INI file. Without one, the game starts at its title.
    scenario: Option<String>,
    /// The game's classic data folder: `.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN`.
    /// Found in the usual Steam libraries if not given.
    #[arg(long, env = "RUSTYDAWN_TD_DATA")]
    data: Option<PathBuf>,
    /// The C runtime rand()'s starting state, which picks Tiberium art. The real
    /// single-player game starts it at 1.
    #[arg(long, default_value_t = 1)]
    seed: u32,
    /// Save a screenshot here once the map is on screen, then quit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Play back orders from a command log (the format `td-headless run
    /// --commands` takes), as well as the mouse's.
    #[arg(long)]
    commands: Option<PathBuf>,
    /// Game speed, as the original's setting: 0 (fastest) to 7 (slowest);
    /// 4, the default, is 15 ticks a second.
    #[arg(long, default_value_t = live::DEFAULT_SPEED, value_parser = clap::value_parser!(u8).range(0..=7))]
    speed: u8,
    /// Seconds to wait before the screenshot.
    #[arg(long, default_value_t = 1.5)]
    screenshot_after: f32,
    /// Start the first mission without its movies or briefing.
    #[arg(long)]
    no_briefing: bool,
    /// Record the orders given to this file, as a command log that
    /// `td-headless run --commands` plays back; each later mission (or
    /// replay) to another file beside it, named with -2, -3 and so on.
    #[arg(long)]
    record: Option<PathBuf>,
}

/// The map picture, built before the app starts.
#[derive(Resource)]
struct MapPicture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[derive(Resource)]
struct ScreenshotTo(PathBuf, f32);

/// What the game starts with.
struct Loaded {
    picture: MapPicture,
    game: live::Game,
    cursors: cursor::CursorPlugin,
    ending: ending::EndingArt,
    sound: sound::SoundData,
    sidebar: sidebar::Sidebar,
    /// The title and the rest, when no scenario was named.
    front: Option<front::FrontArt>,
}

fn load(cli: &Cli) -> Result<Loaded> {
    let dir = td_assets::locate_data(cli.data.as_deref())?;
    let mut data = anyhow::Context::with_context(GameData::open(&dir), || {
        format!("opening game data in {}", dir.display())
    })?;
    // A campaign name, or a path to a scenario's .INI file. At the front of
    // the game, GDI's first stands in until a side is chosen.
    let named = cli.scenario.as_deref().unwrap_or("SCG01EA");
    let scenario = if named.to_ascii_uppercase().ends_with(".INI") {
        named.to_string()
    } else {
        named.to_ascii_uppercase()
    };
    let front = match cli.scenario {
        Some(_) => None,
        None => Some(front::FrontArt::load(&mut data)?),
    };
    let ui = td_assets::ui::UiArt::load(&mut data)?;
    let mission = campaign::load_mission(&mut data, &ui.strings, &scenario, cli.seed, 0)?;
    let (map, art) = (mission.world, mission.art);
    let log = match &cli.commands {
        Some(path) => {
            let text = anyhow::Context::with_context(std::fs::read_to_string(path), || {
                format!("reading {}", path.display())
            })?;
            Some(td_sim::command::CommandLog::parse(&text).map_err(anyhow::Error::msg)?)
        }
        None => None,
    };
    let mouse = data.read("MOUSE.SHP")?;
    let cursors = cursor::CursorPlugin {
        shapes: td_formats::shape_block::parse_shape_block(&mouse)?,
        palette: art.palette.clone(),
    };
    let ending = ending::EndingArt {
        ui,
        palette: art.palette.clone(),
    };
    let trans = td_formats::IconSet::from_bytes(data.read("TRANS.ICN")?)?;
    let sidebar = sidebar::Sidebar::new(&map, mission.sidebar_art, mission.radar_art, trans);
    let (width, height, rgba) = mission.picture;
    let picture = MapPicture {
        width,
        height,
        rgba,
    };
    let game = live::Game {
        initial: map.clone(),
        scenario: scenario.clone(),
        carry: 0,
        world: map,
        art,
        pending: Vec::new(),
        log,
        ticks: 0,
        paused: false,
        speed: cli.speed,
        dirty: false,
        briefing: mission.briefing,
        movies: mission.movies,
    };
    let sound = sound::SoundData {
        data,
        audio: td_assets::audio::Audio::default(),
    };
    Ok(Loaded {
        picture,
        game,
        cursors,
        ending,
        sound,
        sidebar,
        front,
    })
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    // Load before opening a window, so a bad path or scenario is a plain error.
    let Loaded {
        picture,
        game,
        cursors,
        ending,
        sound,
        sidebar,
        front: front_art,
    } = load(&cli)?;
    let mut queue = movie::MovieQueue::default();
    let mut music = music::Music::new(&sound.data);
    let start = if front_art.is_some() {
        front::start(&mut queue, &sound.data)
    } else if cli.no_briefing {
        music.queue(td_assets::theme::Song::Theme(td_assets::theme::AOI));
        ending::Ending::Playing
    } else {
        queue.mission_start(
            &mut music,
            &sound.data,
            &game.movies,
            (&game.world.scenario, &game.briefing),
            movie::Start::Mission,
        )
    };
    let title = match &cli.scenario {
        Some(name) => format!("rustydawn: {}", name.to_ascii_uppercase()),
        None => "rustydawn".to_string(),
    };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window { title, ..default() }),
                ..default()
            })
            // Pixel art: no smoothing when zoomed.
            .set(ImagePlugin::default_nearest()),
    )
    .add_plugins(map_camera::MapCameraPlugin {
        map_size: Vec2::new(picture.width as f32, picture.height as f32),
    })
    .add_plugins(live::LivePlugin)
    .add_plugins(cursors)
    .add_plugins(ending::EndingPlugin)
    .add_plugins(score::ScorePlugin)
    .add_plugins(campaign::CampaignPlugin)
    .add_plugins(front::FrontPlugin)
    .add_plugins(finale::FinalePlugin)
    .add_plugins(movie::MoviePlugin)
    .add_plugins(music::MusicPlugin)
    .add_plugins(sound::SoundPlugin)
    .add_plugins(sidebar::SidebarPlugin)
    .insert_resource(sidebar)
    .insert_resource(sound)
    .insert_resource(ending)
    .insert_resource(ClearColor(Color::BLACK))
    .insert_resource(picture)
    .insert_resource(campaign::Campaign {
        seed: cli.seed,
        choice: 0,
        new_game: None,
    })
    .insert_resource(start)
    .insert_resource(queue)
    .insert_resource(music)
    .insert_resource(game)
    .add_systems(Startup, spawn_map);
    if let Some(art) = front_art {
        app.insert_resource(art);
    }
    if let Some(path) = cli.record.clone() {
        app.insert_resource(live::Recorder::new(path));
    }
    if let Some(path) = cli.screenshot {
        // The screenshot counts as saved once the file exists, so an old one would
        // end the run before the new one is written.
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(
                    anyhow::Error::new(e).context(format!("removing the old {}", path.display()))
                );
            }
        }
        app.insert_resource(ScreenshotTo(path, cli.screenshot_after))
            .add_systems(Update, take_screenshot);
    }
    app.run();
    Ok(())
}

fn spawn_map(mut commands: Commands, picture: Res<MapPicture>, mut images: ResMut<Assets<Image>>) {
    let image = campaign::map_image(picture.width, picture.height, picture.rgba.clone());
    // The sprite is centred on the origin; the camera module keeps the view on it.
    let handle = images.add(image);
    commands.spawn((Sprite::from_image(handle.clone()), live::MapSprite));
    commands.insert_resource(live::MapImage(handle));
    commands.remove_resource::<MapPicture>();
}

/// Waits for the window to be on screen (frame counts alone aren't enough: the
/// compositor can take a moment to show a new window), saves a screenshot, then
/// quits once the file exists, or after 20 seconds if it never appears.
fn take_screenshot(
    mut commands: Commands,
    target: Res<ScreenshotTo>,
    time: Res<Time>,
    mut requested: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    let elapsed = time.elapsed_secs();
    if !*requested && elapsed > target.1 {
        *requested = true;
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(target.0.clone()));
    }
    if *requested && target.0.exists() {
        info!("screenshot saved to {}", target.0.display());
        exit.write(AppExit::Success);
    } else if elapsed > target.1 + 20.0 {
        error!("no screenshot after {elapsed:.0} s");
        exit.write(AppExit::error());
    }
}
