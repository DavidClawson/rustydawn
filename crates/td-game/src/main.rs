//! The Bevy front end: it loads a scenario through `td-assets`, runs it (see
//! [`live`]), draws it (see [`render`]), and shows the playable area in a
//! resizable window you can pan and zoom. Without a scenario
//! named, the game starts as the original does, at its title and main menu
//! (see [`front`]).
//!
//! The screen is the 1995 game's, fitted to the window: the tab bar and the
//! sidebar (see [`sidebar`]) scaled to the window's height, and the map,
//! which can be zoomed, in the rest.

// No console window behind the game on Windows (see [`start`]).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use clap::Parser;
use td_assets::GameData;

mod battle;
mod campaign;
mod cursor;
mod editor;
mod ending;
mod finale;
mod flares;
mod fog;
mod frames;
mod front;
mod lighting;
mod live;
mod map_camera;
mod movie;
mod music;
mod options;
mod prefs;
mod render;
mod score;
mod shadows;
mod sidebar;
mod sound;
mod start;
mod thermal;
mod video;
mod window_state;

#[derive(Parser)]
#[command(
    version,
    about = "rustydawn: starts at the title and main menu, or plays the scenario named; then the campaign's next missions (Escape skips a movie; OK starts a mission after its briefing; the Options tab, Space or Escape open the Options menu (save, load, restart, abort, game controls); left click selects, moves, attacks, and shows an enemy's health when nothing is selected; right click deselects; the sidebar: left click builds, right click holds or cancels, Tab puts it away; the radar: left click looks there or sends the selection, right click or Map zooms; Repair or Sell, then a left click on a building (or wall) repairs or sells it, right click to stop; Q and a click sends the selected to fight their way there, E and a click in formation, T and a click to patrol; G has them guard where they are, X scatter and Z stop; with a factory selected, Q and a click is where its units go; P pauses; M mutes; pan with the mouse at the window's edge, the arrow keys, WASD or a right-button drag; zoom with the mouse wheel or +/-; [ and ] change the game speed)"
)]
struct Cli {
    /// Scenario to play, e.g. SCG01EA (GDI mission 1) or SCB05EA, or a path to
    /// a scenario .INI file. Without one, the game starts at its title.
    scenario: Option<String>,
    /// Show a battle between two brains, the computer's commanders, as
    /// `td-headless brains` fights them: which of the standard battles, e.g.
    /// Armour or "Combined arms". It shows both sides, whatever they see of
    /// each other, and where each was sent (`B` hides that).
    #[arg(long, conflicts_with_all = ["scenario", "edit", "load", "commands", "record"])]
    battle: Option<String>,
    /// With `--battle`: who leads GDI's side and who Nod's, e.g.
    /// `Together,Flank`. With `me` for GDI's, that side is yours.
    #[arg(long, requires = "battle", default_value = "Together,Flank")]
    brains: String,
    /// With `--battle`: which of them, from 0: each has its own places and
    /// luck.
    #[arg(long, requires = "battle", default_value_t = 0)]
    battle_number: usize,
    /// With `--battle`: cells between the two sides at the start.
    #[arg(long, requires = "battle", default_value_t = 30, value_parser = clap::value_parser!(i32).range(2..=44))]
    apart: i32,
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
    /// 4 is 15 ticks a second. Without it, the speed set in Game Controls
    /// (4 at first).
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=7))]
    speed: Option<u8>,
    /// The map's zoom to start at, in screen pixels per map pixel (0.5 to
    /// 4; the nearest step), rather than as last left.
    #[arg(long)]
    zoom: Option<f32>,
    /// Edit a map instead of playing: its `.INI` file (the ground is in the
    /// `.BIN` beside it). One that isn't there starts as a new map. The
    /// left button paints, E erases, I picks up what's under the mouse, B
    /// and a drag sets the playable area; Ctrl+Z, Ctrl+Y and Ctrl+S undo,
    /// redo and save.
    #[arg(long, conflicts_with_all = ["scenario", "load", "commands", "record"])]
    edit: Option<PathBuf>,
    /// With `--edit`: start from a copy of this scenario, e.g. SCG01EA.
    #[arg(long, requires = "edit")]
    from: Option<String>,
    /// With `--edit`: a new map's theater (TEMPERATE, WINTER or DESERT).
    #[arg(long, requires = "edit", default_value = "TEMPERATE", value_parser = parse_theater)]
    theater: td_data::Theater,
    /// With `--edit`: changes to make first (as `td-headless map edit
    /// --script` takes).
    #[arg(long, requires = "edit")]
    edit_script: Option<PathBuf>,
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
    /// Go on with a saved game: its number (`3` for SAVEGAME.003, in the
    /// saves folder) or its file.
    #[arg(long)]
    load: Option<String>,
    /// Things step from place to place each tick, as in 1995, instead of
    /// gliding between ticks.
    #[arg(long)]
    stepped: bool,
    /// Draw the map exactly as the 1995 game did: shadows and the shroud's
    /// edges through its colour tables, stepping each tick.
    #[arg(long)]
    classic_drawing: bool,
    /// The art the map and the sidebar are drawn in: the 1995 game's (the
    /// default), or the Remastered Collection's, read from its install, where
    /// it has it. The Remastered sidebar has its pictures in tabs.
    #[arg(long, value_enum, default_value_t = render::ArtSet::Classic)]
    art: render::ArtSet,
    /// An extra the original never had: the map at night, lit by gunfire,
    /// explosions, fires, the bases and Tiberium; or seen through night
    /// vision. `L` changes it while playing. Without it, the look last
    /// chosen in the Options menu's Extras (daylight, to start with).
    #[arg(long, value_enum)]
    lighting: Option<lighting::Lighting>,
    /// Fog of war, which the original never had: ground you've explored
    /// but can't see now is dimmed, with the enemy's buildings as you last
    /// saw them and none of their units.
    #[arg(long)]
    fog: bool,
    /// Night, which the original never had: with fog of war, your units
    /// see half as far (your buildings keep their lights on while the
    /// power holds), and flares show what's out there. It starts with the
    /// night look.
    #[arg(long)]
    night: bool,
    /// Night with night-vision goggles: as `--night`, but your units see
    /// three quarters as far as by day. It starts with the night-vision look.
    #[arg(long)]
    night_vision: bool,
    /// Suppression, which the original never had: shots landing near
    /// soldiers pin them down, hit or not; they go flat, crawl, and fire
    /// slower and wilder until it lets up.
    #[arg(long)]
    suppression: bool,
    /// An extra the original never had: your aircraft see 3 cells around
    /// them as they fly (in 1995 they saw nothing).
    #[arg(long)]
    aircraft_sight: bool,
    /// New units, which the original never had, can be built: the Abrams
    /// and two armoured trucks, for GDI, and a drone team, for either side. (A
    /// map made with them has them either way.)
    #[arg(long)]
    new_units: bool,
    /// Long sight, which the original never had: both sides see some
    /// three times as far; and in fog or at night the Abrams has a thermal
    /// sight where its turret points, and the computer's side fires only at
    /// what it can see.
    #[arg(long)]
    long_sight: bool,
    /// Long guns, which the original never had, for both sides: guns reach
    /// about twice as far, miss more the further off the target is, and do
    /// up to twice the damage close up, rocket soldiers set up where they
    /// stop, and everyone shoots at the worst threat first. They bring long sight with them.
    #[arg(long)]
    long_guns: bool,
    /// Side armour, which the original never had, for both sides: shells and
    /// rockets do half as much again to a tank from the side, and twice as
    /// much from behind; a tank that stands and fights turns to face it.
    #[arg(long)]
    side_armour: bool,
    /// The music: the 1995 game's (classic), or the Remastered Collection's
    /// recordings and bonus tracks in random order, read from its install;
    /// all has Red Alert's too. Without it, as last chosen in the Options
    /// menu's Extras (classic, to start with).
    #[arg(long, value_parser = ["classic", "remastered", "all"])]
    music: Option<String>,
    /// With `--lighting`: light in whole map pixels and a few steps, like
    /// the art, instead of smooth gradients (Shift+`L` while playing).
    #[arg(long)]
    banded_light: bool,
    /// Save a screenshot after each tick from `--frames-from` to
    /// `--frames-to` in this folder (as TICK.png), then quit: frames for
    /// the dev log. With `--edit`, after each of `--edit-script`'s changes.
    #[arg(long)]
    frames: Option<PathBuf>,
    #[arg(long, default_value_t = 0)]
    frames_from: u32,
    #[arg(long, default_value_t = 100)]
    frames_to: u32,
    /// With `--frames`: keep the camera on this cell (`X,Y`) through the
    /// recording.
    #[arg(long, value_parser = parse_cell)]
    frames_look: Option<(i32, i32)>,
    /// With `--frames`: change the lighting at this tick, as `L` does.
    #[arg(long)]
    frames_switch: Option<u32>,
    /// Record a video (.mp4) from `--frames-from` to `--frames-to`, then
    /// quit: 1920x1080, 60 pictures a second, with the sound but not the
    /// music. ffmpeg has to be installed.
    #[arg(long, conflicts_with_all = ["frames", "edit"])]
    video: Option<PathBuf>,
    /// With `--video`: where the camera looks, as `TICK:X,Y` or
    /// `TICK:X,Y,ZOOM` stops (cells, and screen pixels per map pixel) with
    /// spaces between them; it glides from one to the next. With `|`
    /// between stops it cuts: each shot is recorded from its first stop to
    /// its last, instead of `--frames-from` to `--frames-to`, and the game
    /// in between is left out.
    #[arg(long, requires = "video", default_value = "")]
    video_path: String,
}

impl Cli {
    /// The game is running by itself, to make pictures.
    fn is_recording(&self) -> bool {
        self.screenshot.is_some() || self.frames.is_some() || self.video.is_some()
    }
}

fn parse_cell(text: &str) -> Result<(i32, i32), String> {
    let (x, y) = text.split_once(',').ok_or("expected X,Y")?;
    let n = |s: &str| s.trim().parse::<i32>().map_err(|e| e.to_string());
    Ok((n(x)?, n(y)?))
}

fn parse_theater(s: &str) -> Result<td_data::Theater, String> {
    td_data::Theater::from_name(s).ok_or_else(|| format!("no theater {s}"))
}

#[derive(Resource)]
struct ScreenshotTo(PathBuf, f32);

/// What the game starts with.
struct Loaded {
    /// The playable area's size in pixels.
    map_size: (u32, u32),
    game: live::Game,
    /// The rules the player chose (the map's own are in its world too).
    rules: td_sim::fog::Rules,
    cursors: cursor::CursorPlugin,
    ending: ending::EndingArt,
    sound: sound::SoundData,
    sidebar: sidebar::Sidebar,
    /// The title and the rest, when no scenario was named.
    front: Option<front::FrontArt>,
}

/// The rules the options ask for.
fn flag_rules(cli: &Cli) -> td_sim::fog::Rules {
    td_sim::fog::Rules {
        fog: cli.fog,
        night: cli.night,
        night_vision: cli.night_vision,
        suppression: cli.suppression,
        aircraft_sight: cli.aircraft_sight,
        new_units: cli.new_units,
        long_sight: cli.long_sight,
        long_guns: cli.long_guns,
        side_armour: cli.side_armour,
    }
}

fn load(cli: &Cli, prefs: &prefs::Prefs) -> Result<Loaded> {
    let dir = td_assets::locate_data(cli.data.as_deref())?;
    let mut data = anyhow::Context::with_context(GameData::open(&dir), || {
        format!("opening game data in {}", dir.display())
    })?;
    // A campaign name, or a path to a scenario's .INI file. At the front of
    // the game, GDI's first stands in until a side is chosen.
    let flags = flag_rules(cli);
    let setup = match &cli.battle {
        Some(name) => {
            let chosen = if flags == td_sim::fog::Rules::default() {
                fog::extras_rules(&prefs.extras)
            } else {
                flags
            };
            let which = (cli.battle_number, cli.apart);
            Some(battle::Setup::new(name, &cli.brains, which, chosen)?)
        }
        None => None,
    };
    let file = setup.as_ref().map(battle::Setup::write).transpose()?;
    let named = match &file {
        Some(file) => file.as_str(),
        None => cli.scenario.as_deref().unwrap_or("SCG01EA"),
    };
    let scenario = if named.to_ascii_uppercase().ends_with(".INI") {
        named.to_string()
    } else {
        named.to_ascii_uppercase()
    };
    let front = match cli.scenario {
        Some(_) => None,
        None if cli.battle.is_some() => None,
        None => Some(front::FrontArt::load(&mut data)?),
    };
    let ui = td_assets::ui::UiArt::load(&mut data)?;
    let mission = campaign::load_mission(
        &mut data,
        &ui.strings,
        &scenario,
        setup.as_ref().map_or(cli.seed, battle::Setup::seed),
        0,
    );
    if let Some(file) = &file {
        let _ = std::fs::remove_file(file);
    }
    let mission = mission?;
    let (mut map, mut art) = (mission.world, mission.art);
    // The theater's palette, with the visual controls' settings.
    let base_palette = art.palette.clone();
    art.palette = prefs.settings.adjust_palette(&base_palette);
    let log = match &cli.commands {
        Some(path) => {
            let text = anyhow::Context::with_context(std::fs::read_to_string(path), || {
                format!("reading {}", path.display())
            })?;
            Some(td_sim::command::CommandLog::parse(&text).map_err(anyhow::Error::msg)?)
        }
        None => None,
    };
    // The rules: a command log's (played with fog, it's played with fog
    // again), with the flags'; or the flags'; or, with neither, those last
    // chosen in the Options menu's Extras.
    let rules = match &log {
        Some(log) => td_sim::fog::Rules {
            fog: flags.fog || log.rules.fog,
            night: flags.night || log.rules.night,
            night_vision: flags.night_vision || log.rules.night_vision,
            suppression: flags.suppression || log.rules.suppression,
            aircraft_sight: flags.aircraft_sight || log.rules.aircraft_sight,
            new_units: flags.new_units || log.rules.new_units,
            long_sight: flags.long_sight || log.rules.long_sight,
            long_guns: flags.long_guns || log.rules.long_guns,
            side_armour: flags.side_armour || log.rules.side_armour,
        },
        None if flags != td_sim::fog::Rules::default() => flags,
        None => fog::extras_rules(&prefs.extras),
    };
    map.set_rules(rules);
    let battle = setup.map(|s| s.start(&mut map));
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
    let map_size = mission.size;
    let game = live::Game {
        battle,
        initial: map.clone(),
        scenario: scenario.clone(),
        carry: 0,
        world: map,
        art,
        base_palette,
        pending: Vec::new(),
        log,
        ticks: 0,
        paused: false,
        speed: prefs.settings.game_speed,
        looked_at: None,
        dirty: false,
        briefing: mission.briefing,
        movies: mission.movies,
    };
    let mut audio = td_assets::audio::Audio::default();
    audio.volume = prefs.settings.volume;
    let sound = sound::SoundData { data, audio };
    Ok(Loaded {
        map_size,
        game,
        rules,
        cursors,
        ending,
        sound,
        sidebar,
        front,
    })
}

/// Runs the map editor: the game's drawing and camera without the rest of it.
fn edit_map(cli: &Cli, file: PathBuf, prefs: prefs::Prefs) -> Result<()> {
    editor::check_file(&file)?;
    let dir = td_assets::locate_data(cli.data.as_deref())?;
    let mut data = anyhow::Context::with_context(GameData::open(&dir), || {
        format!("opening game data in {}", dir.display())
    })?;
    let title = format!("rustydawn map editor: {}", file.display());
    let options = editor::Options {
        file,
        from: cli.from.clone(),
        theater: cli.theater,
        script: cli.edit_script.clone(),
        data: cli.data.clone(),
        frames: cli.frames.clone(),
        look: cli.frames_look,
    };
    if let Some(dir) = &cli.frames {
        anyhow::Context::with_context(std::fs::create_dir_all(dir), || {
            format!("making {}", dir.display())
        })?;
    }
    let (editor, game) = editor::Editor::open(&mut data, options)?;
    // The drawing asks the sidebar for the placement cursor; nothing is
    // ever placed with it here.
    let ui = td_assets::ui::UiArt::load(&mut data)?;
    let sidebar_art = td_assets::sidebar::SidebarArt::load(
        &mut data,
        &game.world,
        &game.art.palette,
        &ui.strings,
    )?;
    let radar_art = td_assets::radar::RadarArt::new(&game.art, game.world.theater);
    let trans = td_formats::IconSet::from_bytes(data.read("TRANS.ICN")?)?;
    let sidebar = sidebar::Sidebar::new(&game.world, sidebar_art, radar_art, trans);
    let cell = td_assets::scenario_map::CELL_PIXELS as f32;
    let b = game.world.bounds;
    let recording = cli.screenshot.is_some() || cli.frames.is_some();
    let kept = (!recording).then(window_state::WindowState::load).flatten();
    let mut window = Window {
        title,
        // (What a Linux desktop knows its launcher's icon by.)
        name: Some("rustydawn".into()),
        ..default()
    };
    if let Some(kept) = &kept {
        window.resolution = (kept.width, kept.height).into();
    }
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                // The editor asks first if there are changes to save.
                close_when_requested: false,
                ..default()
            })
            .set(ImagePlugin::default_nearest()),
    )
    .add_plugins(map_camera::MapCameraPlugin {
        map_size: Vec2::new(b.width as f32, b.height as f32) * cell,
        zoom: cli.zoom,
    })
    .add_plugins(render::RenderPlugin(
        render::Settings {
            classic: false,
            smooth: false,
        },
        std::sync::Mutex::new(remastered_art(cli)?),
    ))
    .add_plugins(editor::EditorPlugin)
    .insert_resource(ClearColor(Color::BLACK))
    .insert_resource(sidebar)
    .insert_resource(prefs)
    .insert_resource(game)
    .insert_resource(editor);
    if let Some(path) = cli.screenshot.clone() {
        screenshot_to(&mut app, path, cli.screenshot_after)?;
    }
    app.run();
    Ok(())
}

/// The Remastered art, if it's to be drawn with.
fn remastered_art(cli: &Cli) -> Result<Option<td_assets::remaster::RemasterArt>> {
    match cli.art {
        render::ArtSet::Classic => Ok(None),
        render::ArtSet::Remastered => {
            let classic = td_assets::locate_data(cli.data.as_deref())?;
            let dir = td_assets::remaster::RemasterArt::find(&classic).ok_or_else(|| {
                anyhow::anyhow!(
                    "--art remastered: no TEXTURES_TD_SRGB.MEG in the folders above {}",
                    classic.display()
                )
            })?;
            Ok(Some(td_assets::remaster::RemasterArt::open(&dir)?))
        }
    }
}

/// The Remastered sidebar, to go with its art; the classic one stays if it
/// can't be read.
fn remastered_sidebar(
    cli: &Cli,
    sidebar: &mut sidebar::Sidebar,
    strings: &td_formats::StringTable,
) -> Result<()> {
    let classic = td_assets::locate_data(cli.data.as_deref())?;
    let Some(dir) = td_assets::remaster::RemasterArt::find(&classic) else {
        return Ok(());
    };
    match td_assets::hd_sidebar::HdSidebar::open(&dir, strings) {
        Ok(hd) => sidebar.remaster(hd),
        Err(e) => eprintln!("the Remastered sidebar can't be read, so it's the classic one: {e:#}"),
    }
    Ok(())
}

/// Saves a screenshot after a while, then quits.
fn screenshot_to(app: &mut App, path: PathBuf, after: f32) -> Result<()> {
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
    app.insert_resource(ScreenshotTo(path, after))
        .add_systems(Update, take_screenshot);
    Ok(())
}

fn main() -> ExitCode {
    start::keep_crashes();
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if start::is_clicked() => {
            start::show_error(&e.to_string());
            return ExitCode::FAILURE;
        }
        Err(e) => e.exit(),
    };
    // Recordings run by themselves: nothing waits for a click.
    let boxes = start::is_clicked() && !cli.is_recording();
    match run(cli, boxes) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e:?}");
            if boxes {
                start::show_error(&format!("{e:#}"));
            }
            ExitCode::FAILURE
        }
    }
}

/// Plays the game, or edits a map. `boxes`: the player may be asked things.
fn run(mut cli: Cli, boxes: bool) -> Result<()> {
    cli.data = Some(start::data_folder(cli.data.as_deref(), boxes)?);
    let mut prefs = prefs::Prefs::load();
    if let Some(file) = cli.edit.clone() {
        return edit_map(&cli, file, prefs);
    }
    if let Some(speed) = cli.speed {
        prefs.settings.game_speed = speed;
        prefs.mark_applied();
    }
    // Load before opening a window, so a bad path or scenario is a plain error.
    let Loaded {
        map_size,
        game,
        rules,
        cursors,
        ending,
        mut sound,
        mut sidebar,
        front: front_art,
    } = load(&cli, &prefs)?;
    let mut queue = movie::MovieQueue::default();
    let mut music = music::Music::new(&sound.data);
    let s = prefs.settings;
    music.set_options(s.score_volume, s.repeat, s.shuffle);
    if let Some(word) = &cli.music {
        prefs.extras.music = td_assets::jukebox::Playlist::from_word(word);
    }
    let classic = td_assets::locate_data(cli.data.as_deref())?;
    music.set_jukebox(td_assets::jukebox::Jukebox::find(&classic));
    if cli.music.is_some() && !music.has_tunes() {
        eprintln!(
            "--music: no MUSIC.MEG in the folders above {}",
            classic.display()
        );
    }
    music.set_playlist(prefs.extras.music);
    // The look to start with.
    let look = cli
        .lighting
        .unwrap_or_else(|| fog::extras_look(&prefs.extras));
    let loaded = match &cli.load {
        Some(which) => {
            let path = match which.parse::<u32>() {
                Ok(id) => td_assets::save::save_path(&options::saves_dir(), id),
                Err(_) => PathBuf::from(which),
            };
            Some(Box::new(td_assets::save::read_save(&path)?))
        }
        None => None,
    };
    let options_art = options::OptionsRes::load(&mut sound.data)?;
    let start = if loaded.is_some() {
        ending::Ending::Advance
    } else if front_art.is_some() {
        front::start(&mut queue, &sound.data)
    } else if cli.no_briefing || game.battle.is_some() {
        music.queue_opening();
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
    let remastered = remastered_art(&cli)?;
    if remastered.is_some() {
        remastered_sidebar(&cli, &mut sidebar, &ending.ui.strings)?;
    }
    let title = match &cli.scenario {
        _ if game.battle.is_some() => format!("rustydawn: {}", cli.brains.replace(',', " v ")),
        Some(name) => format!("rustydawn: {}", name.to_ascii_uppercase()),
        None => "rustydawn".to_string(),
    };
    // Recordings open at the default size, whatever the player last left.
    let recording = cli.is_recording();
    let whole = (cli.frames_from, cli.frames_to);
    let shots = video::parse_shots(&cli.video_path, cli.zoom.unwrap_or(2.0), whole)
        .map_err(|e| anyhow::anyhow!("--video-path {e}"))?;
    let kept = (!recording).then(window_state::WindowState::load).flatten();
    let mut window = Window {
        title,
        // (What a Linux desktop knows its launcher's icon by.)
        name: Some("rustydawn".into()),
        ..default()
    };
    let mut cursor_options = bevy::window::CursorOptions::default();
    if let Some(kept) = kept {
        window.resolution = (kept.width, kept.height).into();
        if kept.fullscreen {
            window.mode = bevy::window::WindowMode::BorderlessFullscreen(
                bevy::window::MonitorSelection::Current,
            );
            // As F11 does: the mouse kept on the screen.
            cursor_options.grab_mode = bevy::window::CursorGrabMode::Confined;
        }
    }
    if cli.video.is_some() {
        window.resolution = bevy::window::WindowResolution::new(video::WIDTH, video::HEIGHT)
            .with_scale_factor_override(1.0);
        window.resizable = false;
        window.decorations = false;
        window.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                primary_cursor_options: Some(cursor_options),
                ..default()
            })
            // Pixel art: no smoothing when zoomed.
            .set(ImagePlugin::default_nearest()),
    )
    .add_plugins(map_camera::MapCameraPlugin {
        map_size: Vec2::new(map_size.0 as f32, map_size.1 as f32),
        zoom: cli.zoom.or(kept.map(|k| k.zoom)),
    })
    .add_plugins(live::LivePlugin)
    .add_plugins(cursors)
    .add_plugins(ending::EndingPlugin)
    .add_plugins(score::ScorePlugin)
    .add_plugins(campaign::CampaignPlugin)
    .add_plugins(front::FrontPlugin)
    .add_plugins(finale::FinalePlugin)
    .add_plugins(movie::MoviePlugin)
    .add_plugins(sound::SoundPlugin {
        // A video's sound goes into its file instead.
        aloud: cli.video.is_none(),
    })
    .add_plugins(sidebar::SidebarPlugin)
    .insert_resource(sidebar)
    .insert_resource(sound)
    .insert_resource(ending)
    .insert_resource(ClearColor(Color::BLACK))
    .add_plugins(render::RenderPlugin(
        render::Settings {
            classic: cli.classic_drawing,
            smooth: !cli.stepped && !cli.classic_drawing,
        },
        std::sync::Mutex::new(remastered),
    ))
    .insert_resource(campaign::Campaign {
        seed: cli.seed,
        choice: 0,
        new_game: None,
        load: loaded,
    })
    .insert_resource(options_art)
    .insert_resource(prefs)
    .add_plugins(flares::FlaresPlugin)
    .add_plugins(battle::BattlePlugin)
    .add_plugins(shadows::ShadowsPlugin)
    .add_plugins(fog::FogPlugin(rules))
    .add_plugins(lighting::LightingPlugin(lighting::LightingSettings {
        mode: look,
        banded: cli.banded_light,
    }))
    .add_plugins(prefs::PrefsPlugin)
    .add_plugins(options::OptionsPlugin)
    .insert_resource(start)
    .insert_resource(queue)
    .insert_resource(music)
    .insert_resource(game);
    if let Some(art) = front_art {
        app.insert_resource(art);
    }
    match cli.video.clone() {
        // A video has no music: the soundtrack isn't ours to post.
        Some(file) => app.add_plugins(video::VideoPlugin { file, shots }),
        None => app.add_plugins(music::MusicPlugin),
    };
    if let Some(path) = cli.record.clone() {
        app.insert_resource(live::Recorder::new(path));
    }
    if recording {
        app.add_systems(PreUpdate, ignore_input.after(bevy::input::InputSystems));
    } else {
        app.add_plugins(window_state::WindowStatePlugin { kept });
    }
    if let Some(path) = cli.screenshot.clone() {
        screenshot_to(&mut app, path, cli.screenshot_after)?;
    }
    if let Some(dir) = cli.frames.clone() {
        anyhow::Context::with_context(std::fs::create_dir_all(&dir), || {
            format!("making {}", dir.display())
        })?;
        app.add_plugins(frames::FramesPlugin(frames::Frames {
            dir,
            from: cli.frames_from,
            to: cli.frames_to,
            look: cli.frames_look,
            switch: cli.frames_switch,
        }));
    }
    app.run();
    Ok(())
}

/// Keeps whoever is at the computer out of a recording: no mouse, wheel or
/// keys (closing the window still works).
fn ignore_input(
    mut windows: Query<&mut Window>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut wheel: ResMut<Messages<bevy::input::mouse::MouseWheel>>,
) {
    for mut window in &mut windows {
        if window.cursor_position().is_some() {
            window.set_cursor_position(None);
        }
    }
    mouse.reset_all();
    keys.reset_all();
    wheel.clear();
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
