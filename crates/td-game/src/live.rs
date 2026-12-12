//! The game running: the simulation ticks at the original's game speed (15
//! a second by default), the map is drawn again after each tick (see
//! [`crate::render`]), and the mouse gives orders.
//!
//! - Left click on one of your units or buildings: select it (shift adds it to
//!   the selection).
//! - Left drag: select your units and soldiers inside the box (shift adds).
//! - Left click on the ground with something selected: move there.
//! - Left click on an enemy with something selected: attack it.
//! - Left click on the only selected unit: an MCV unfolds into a construction
//!   yard; a loaded transport unloads.
//! - `P` pauses and resumes; `[` and `]` change the game speed.
//!
//! The sidebar's buttons and putting a building down are [`crate::sidebar`]'s.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use td_assets::scenario_map::TheaterArt;
use td_sim::command::{Command, CommandLog};
use td_sim::coord::xy_coord;
use td_sim::layer::ObjectRef;
use td_sim::map::CellNumber;
use td_sim::sprites::coord_pixel;
use td_sim::world::World;

use crate::map_camera::{MapCamera, MapView};

/// The original's default game speed.
pub const DEFAULT_SPEED: u8 = 4;

/// Seconds between ticks at a game speed: the original waits that many
/// sixtieths of a second (0, the fastest, as fast as it can, at most 60 a
/// second), so the default 4 is 15 ticks a second.
///
/// port: CONQUER.CPP Main_Loop (`FrameTimer.Set(Options.GameSpeed)`),
/// QUEUE.CPP (the frame rate a speed asks for)
pub fn tick_seconds(speed: u8) -> f64 {
    f64::from(speed.max(1)) / 60.0
}

/// The running game.
#[derive(Resource)]
pub struct Game {
    pub world: World,
    pub art: TheaterArt,
    /// The theater's palette as loaded: `art`'s is it with the visual
    /// controls' settings (see [`crate::prefs`]).
    pub base_palette: td_formats::Palette,
    /// Orders given since the last tick, carried out at the next.
    pub pending: Vec<Command>,
    /// Orders played back from a log (`--commands`), by tick.
    pub log: Option<CommandLog>,
    /// Ticks run so far.
    pub ticks: u32,
    /// The scenario: a campaign name or a path to an `.INI` file.
    pub scenario: String,
    /// The money carried over from the last mission.
    pub carry: i32,
    pub paused: bool,
    /// The game speed, 0 (fastest) to 7 (slowest).
    pub speed: u8,
    /// Someone else's object, clicked to see how it's doing.
    pub looked_at: Option<ObjectRef>,
    /// The world changed since the picture was last drawn.
    pub dirty: bool,
    /// The world as loaded, to start again from.
    pub initial: World,
    /// The battle being shown, if it's one between brains.
    pub battle: Option<crate::battle::Battle>,
    /// The mission's objective, for the briefing box.
    pub briefing: String,
    /// The mission's movies.
    pub movies: td_sim::campaign::Movies,
}

impl Game {
    /// Starts the mission again from the beginning.
    ///
    /// port: SCENARIO.CPP Do_Lose (`Start_Scenario(ScenarioName, false)`)
    pub fn restart(&mut self) {
        self.world = self.initial.clone();
        self.pending.clear();
        self.looked_at = None;
        self.ticks = 0;
        self.dirty = true;
        if let Some(battle) = &mut self.battle {
            battle.restart();
        }
    }

    /// The point under a pixel of the map picture.
    pub fn map_coord(&self, pixel: Vec2) -> td_sim::coord::Coordinate {
        let bounds = self.world.bounds;
        let lepton = |p: f32, origin: i32| ((origin * 24) as f32 + p) * 256.0 / 24.0;
        xy_coord(
            lepton(pixel.x, bounds.x) as u16,
            lepton(pixel.y, bounds.y) as u16,
        )
    }

    /// The cursor for a pointer over a pixel of the map picture, in the
    /// Repair or Sell mode if one is on; `force_fire` while Ctrl is held.
    pub fn hover(
        &mut self,
        pixel: Vec2,
        mode: Option<td_sim::click::Mode>,
        force_fire: bool,
    ) -> td_sim::click::Cursor {
        let coord = self.map_coord(pixel);
        match mode {
            Some(mode) => self.world.mode_click(mode, coord).0,
            None => self.world.hover(coord, force_fire),
        }
    }
}

/// Writes the orders given as the game is played (`--record`), as a
/// command log that `td-headless run --commands` (and the oracle, through
/// `tools/oracle/compare.py --commands`) plays back: one file for each
/// mission played, a replay included. The first is the path given; later
/// ones add `-2`, `-3` and so on to its name.
#[derive(Resource)]
pub struct Recorder {
    path: PathBuf,
    /// Missions started so far.
    count: u32,
    file: Option<std::fs::File>,
}

impl Recorder {
    pub fn new(path: PathBuf) -> Self {
        Recorder {
            path,
            count: 0,
            file: None,
        }
    }

    /// A new file, as a mission starts.
    fn start(&mut self, game: &Game, seed: u32) {
        self.count += 1;
        let path = numbered(&self.path, self.count);
        let mut header = format!(
            "# {}, played in td-game and recorded with --record.\n\
             # Replay it with `td-headless run {} TICKS --commands {}`.\n",
            game.scenario,
            game.scenario,
            path.display()
        );
        if game.carry != 0 {
            header += &format!(
                "# It started with {} credits carried over from the last mission, which a \
                 replay doesn't have.\n",
                game.carry
            );
        }
        if seed != 1 {
            header += "# It was played with a --seed other than 1, which a replay doesn't use.\n";
        }
        let rules = game.world.rules.words();
        if !rules.is_empty() {
            header += &format!("rules {}\n", rules.join(" "));
        }
        self.file = match std::fs::write(&path, header)
            .and_then(|()| std::fs::OpenOptions::new().append(true).open(&path))
        {
            Ok(file) => {
                info!("recording the orders to {}", path.display());
                Some(file)
            }
            Err(e) => {
                warn!("can't record the orders to {}: {e}", path.display());
                None
            }
        };
    }

    /// The orders carried out at a tick.
    fn write(&mut self, tick: u32, commands: &[Command]) {
        let Some(file) = &mut self.file else {
            return;
        };
        let mut text = String::new();
        for command in commands {
            text += &format!("{tick} {command}\n");
        }
        if !text.is_empty()
            && let Err(e) = std::io::Write::write_all(file, text.as_bytes())
        {
            warn!("can't record the orders: {e}");
            self.file = None;
        }
    }
}

/// The `count`th mission's log: `path` itself, then `orders-2.cmd` and so
/// on beside it.
fn numbered(path: &std::path::Path, count: u32) -> PathBuf {
    if count <= 1 {
        return path.to_path_buf();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = match path.extension() {
        Some(ext) => format!("{stem}-{count}.{}", ext.to_string_lossy()),
        None => format!("{stem}-{count}"),
    };
    path.with_file_name(name)
}

/// The game's systems that run each frame, the map's drawing last.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LiveSet;

pub struct LivePlugin;

impl Plugin for LivePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_seconds(tick_seconds(DEFAULT_SPEED)))
            .add_systems(FixedUpdate, tick)
            .init_resource::<Drag>()
            .add_systems(
                Update,
                (toggle_pause, click, draw_band, crate::render::draw)
                    .chain()
                    .in_set(LiveSet),
            );
    }
}

fn tick(
    mut game: ResMut<Game>,
    ending: Res<crate::ending::Ending>,
    recorder: Option<ResMut<Recorder>>,
    campaign: Res<crate::campaign::Campaign>,
) {
    if game.paused || game.world.game_over.is_some() || !ending.is_playing() {
        return;
    }
    let mut commands = std::mem::take(&mut game.pending);
    if let Some(log) = &game.log {
        commands.extend(log.at(game.ticks));
    }
    if let Some(mut recorder) = recorder {
        if game.ticks == 0 {
            recorder.start(&game, campaign.seed);
        }
        recorder.write(game.ticks, &commands);
    }
    let game = &mut *game;
    if let Some(battle) = &mut game.battle {
        battle.before_tick(&mut game.world, &mut commands);
    }
    game.world.tick(&commands);
    if let Some(battle) = &mut game.battle {
        battle.after_tick(&game.world);
    }
    // Until it's gone, or out of sight, or the player selects their own.
    if !game.world.selection.is_empty() {
        game.looked_at = None;
    }
    game.looked_at = game.looked_at.filter(|&o| game.world.can_look_at(o));
    game.ticks += 1;
    game.dirty = true;
}

fn toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    mut game: ResMut<Game>,
    mut prefs: ResMut<crate::prefs::Prefs>,
    mut time: ResMut<Time<Fixed>>,
    mut applied: Local<Option<u8>>,
) {
    if keys.just_pressed(KeyCode::KeyP) {
        game.paused = !game.paused;
        info!("{}", if game.paused { "paused" } else { "running" });
    }
    // Faster and slower ([ and ]); + and - zoom.
    // As the settings' game speed, which takes effect in a moment.
    let speed = &mut prefs.settings.game_speed;
    if keys.just_pressed(KeyCode::BracketRight) {
        *speed = speed.saturating_sub(1);
    }
    if keys.just_pressed(KeyCode::BracketLeft) {
        *speed = (*speed + 1).min(7);
    }
    if *applied != Some(game.speed) {
        *applied = Some(game.speed);
        time.set_timestep_seconds(tick_seconds(game.speed));
        info!(
            "game speed {}: {:.1} ticks a second",
            game.speed,
            1.0 / tick_seconds(game.speed)
        );
    }
}

/// A left-button press in progress: where it started (in world space, which
/// the map picture is centred in with y up) and where the cursor is now.
#[derive(Resource, Default)]
pub(crate) struct Drag {
    start: Option<Vec2>,
    now: Vec2,
    /// Where on the screen the right button was pressed, over the map.
    right: Option<Vec2>,
    /// A building was being put down last frame: a right click then is to
    /// put it back, and no more.
    placing: bool,
}

/// How far the mouse can move, in screen pixels, for a press to be a click.
const WOBBLE: f32 = 8.0;

impl Drag {
    /// Far enough from where it started to be a drag rather than a click:
    /// more than 8 screen pixels (at `scale` map pixels to one) on either
    /// axis, and never less than the original's 4 map pixels, so a hand's
    /// wobble on a big screen is still a click.
    ///
    /// port: DISPLAY.CPP DisplayClass::Mouse_Left_Held (the 4 pixels)
    pub(crate) fn is_band(&self, scale: f32) -> bool {
        let limit = (WOBBLE * scale).max(4.0);
        self.start.is_some_and(|start| {
            let moved = (self.now - start).abs();
            moved.x > limit || moved.y > limit
        })
    }
}

/// The cursor in world space.
pub(crate) fn cursor_world(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<Vec2> {
    let cursor = window.cursor_position()?;
    camera.viewport_to_world_2d(camera_transform, cursor).ok()
}

/// A world-space point's pixel in the map picture of size `size`, if on it.
pub(crate) fn map_pixel(world: Vec2, size: Vec2) -> Option<Vec2> {
    // The picture is centred on the origin, with y up.
    let pixel = Vec2::new(world.x + size.x / 2.0, size.y / 2.0 - world.y);
    (pixel.x >= 0.0 && pixel.y >= 0.0 && pixel.x < size.x && pixel.y < size.y).then_some(pixel)
}

/// World units per screen pixel.
fn camera_scale(projection: &Projection) -> f32 {
    match projection {
        Projection::Orthographic(ortho) => ortho.scale,
        _ => 1.0,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn click(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform, &Projection), With<MapCamera>>,
    map_view: Res<MapView>,
    map_size: Res<crate::map_camera::MapSize>,
    mut drag: ResMut<Drag>,
    mut sidebar: ResMut<crate::sidebar::Sidebar>,
    mut game: ResMut<Game>,
    ending: Res<crate::ending::Ending>,
    flare_aim: Res<crate::flares::FlareAim>,
) {
    // Before the mission starts and once it is over, orders mean nothing.
    if game.world.game_over.is_some() || !ending.is_playing() {
        return;
    }
    // While aiming a flare, the mouse is the flare's (see `flares`).
    if flare_aim.active {
        drag.start = None;
        return;
    }
    let (Ok(window), Ok((camera, camera_transform, projection))) =
        (windows.single(), cameras.single())
    else {
        return;
    };
    let size = map_size.0;
    let Some(world) = cursor_world(window, camera, camera_transform) else {
        return;
    };
    // In the Repair or Sell mode, a right click on the map ends it, and a
    // left click (never a band) repairs or sells what is under it.
    if let Some(mode) = sidebar.view.mode {
        drag.start = None;
        if !map_view.over(window) || sidebar.placing.is_some() {
            return;
        }
        if mouse.just_pressed(MouseButton::Right) {
            sidebar.view.mode = None;
            sidebar.dirty = true;
        } else if mouse.just_released(MouseButton::Left)
            && let Some(pixel) = map_pixel(world, size)
        {
            let coord = game.map_coord(pixel);
            if let (_, Some(command)) = game.world.mode_click(mode, coord) {
                game.pending.push(command);
            }
        }
        return;
    }
    // A right click empties the selection (a drag moves the map).
    //
    // port: DISPLAY.CPP DisplayClass::Mouse_Right_Press
    let was_placing = std::mem::replace(&mut drag.placing, sidebar.placing.is_some());
    let at = window.cursor_position();
    if mouse.just_pressed(MouseButton::Right) {
        let ours = map_view.over(window) && !was_placing && sidebar.placing.is_none();
        drag.right = at.filter(|_| ours);
    }
    if mouse.just_released(MouseButton::Right)
        && let (Some(from), Some(to)) = (drag.right.take(), at)
        && (to - from).abs().max_element() <= WOBBLE
    {
        game.pending.push(Command::ClearSelection);
        game.looked_at = None;
        game.dirty = true;
    }
    // A press over the sidebar, or while putting a building down, isn't
    // the map's.
    if mouse.just_pressed(MouseButton::Left) && map_view.over(window) && sidebar.placing.is_none() {
        drag.start = Some(world);
    }
    drag.now = world;
    if !mouse.just_released(MouseButton::Left) {
        return;
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let band = drag.is_band(camera_scale(projection));
    let Some(start) = drag.start.take() else {
        return;
    };
    if band {
        select_these(
            &mut game,
            map_pixel_clamped(start, size),
            map_pixel_clamped(world, size),
            shift,
        );
        return;
    }
    let Some(pixel) = map_pixel(world, size) else {
        return;
    };
    let bounds = game.world.bounds;
    let x = bounds.x + (pixel.x as i32) / 24;
    let y = bounds.y + (pixel.y as i32) / 24;
    let cell = (y * 64 + x) as CellNumber;

    let coord = game.map_coord(pixel);
    let world = &game.world;
    let player = world.scenario.player;
    let object = world.cells[usize::from(cell)]
        .is_visible(player)
        .then(|| world.close_object(coord))
        .flatten();
    // Ctrl and a click: force fire, at what's there (anyone's), or the
    // ground.
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
        && !world.selection.is_empty()
    {
        game.pending.push(match object {
            Some(o) => Command::FireAt(o),
            None => Command::Fire(cell),
        });
        return;
    }
    let click = game.world.left_click(coord, shift);
    game.pending.extend(click.orders);
    if click.look_at.is_some() {
        game.looked_at = click.look_at;
        game.dirty = true;
    }
}

/// A world-space point's pixel in the map picture, pulled onto the picture.
fn map_pixel_clamped(world: Vec2, size: Vec2) -> Vec2 {
    Vec2::new(world.x + size.x / 2.0, size.y / 2.0 - world.y).clamp(Vec2::ZERO, size)
}

/// Selects the player's units and soldiers whose centres are inside the box
/// between two map-picture pixels: not buildings, and nothing cloaked from
/// the player. Without `additive`, the selection is emptied first.
///
/// port: DISPLAY.CPP DisplayClass::Select_These
fn select_these(game: &mut Game, a: Vec2, b: Vec2, additive: bool) {
    let (lo, hi) = (a.min(b), a.max(b));
    let world = &game.world;
    let (ox, oy) = (world.bounds.x * 24, world.bounds.y * 24);
    let player = world.scenario.player;
    let chosen: Vec<ObjectRef> = world
        .layer
        .iter()
        .map(|entry| entry.object)
        .filter(|&object| {
            let selectable = match object {
                ObjectRef::Unit(i) => world.units[i].class().is_selectable,
                ObjectRef::Infantry(_) => true,
                ObjectRef::Aircraft(i) => world.aircraft[i].class().is_selectable,
                _ => false,
            };
            let (x, y) = coord_pixel(world.center_coord_of(object));
            let p = Vec2::new((x - ox) as f32, (y - oy) as f32);
            selectable
                && world.owner_of(object) == Some(player)
                && p.cmpge(lo).all()
                && p.cmple(hi).all()
        })
        .collect();
    if !additive {
        game.pending.push(Command::ClearSelection);
    }
    game.pending.extend(chosen.into_iter().map(Command::Select));
}

/// The rubber band while dragging.
fn draw_band(drag: Res<Drag>, cameras: Query<&Projection, With<MapCamera>>, mut gizmos: Gizmos) {
    let Ok(projection) = cameras.single() else {
        return;
    };
    if !drag.is_band(camera_scale(projection)) {
        return;
    }
    let start = drag.start.expect("a band has a start");
    let center = (start + drag.now) / 2.0;
    let size = (drag.now - start).abs();
    gizmos.rect_2d(Isometry2d::from_translation(center), size, Color::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_missions_are_recorded_beside_the_first() {
        let path = std::path::Path::new("logs/orders.cmd");
        assert_eq!(numbered(path, 1), PathBuf::from("logs/orders.cmd"));
        assert_eq!(numbered(path, 2), PathBuf::from("logs/orders-2.cmd"));
        assert_eq!(
            numbered(std::path::Path::new("run"), 3),
            PathBuf::from("run-3")
        );
    }

    fn drag(x: f32, y: f32) -> Drag {
        Drag {
            start: Some(Vec2::ZERO),
            now: Vec2::new(x, y),
            ..Drag::default()
        }
    }

    #[test]
    fn a_wobble_is_still_a_click() {
        // At 2x (half a map pixel a screen pixel), 8 screen pixels is 4 map
        // pixels, on either axis.
        assert!(!drag(4.0, -4.0).is_band(0.5));
        assert!(drag(4.5, 0.0).is_band(0.5));
        assert!(drag(0.0, -4.5).is_band(0.5));
        // At 1x, 8 map pixels.
        assert!(!drag(8.0, 0.0).is_band(1.0));
        // Zoomed in, never less than the original's 4 map pixels.
        assert!(!drag(4.0, 0.0).is_band(0.25));
        assert!(drag(4.5, 0.0).is_band(0.25));
    }
}
