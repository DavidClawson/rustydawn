//! The map editor (`--edit FILE.INI`): the map drawn as the game draws it,
//! with a panel of terrain pieces beside it (see
//! [`td_assets::editor_panel`]). The game's clock never runs; after each
//! change the scenario is loaded again from the editor's document (see
//! [`td_assets::editor`]) and drawn.
//!
//! The left button paints (hold it to go on painting), `E` takes the
//! eraser, `I` takes what's under the mouse as the brush, `B` and a drag
//! sets the playable area. The view moves and zooms as in the game.

use std::path::{Path, PathBuf};

use anyhow::Result;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, Viewport};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PrimaryWindow, WindowCloseRequested};
use td_assets::GameData;
use td_assets::editor::{Edit, MapDoc, Stroke};
use td_assets::editor_panel::{self, Action, Brush, ERASER, Panel, brush_rgba};
use td_assets::scenario_map::{CELL_PIXELS, TheaterArt};
use td_assets::ui::{Canvas, UiArt};
use td_data::{TEMPLATE_NONE, Theater};
use td_sim::map::MapBounds;
use td_sim::world::World;

use crate::live::{Game, LiveSet, cursor_world, map_pixel};
use crate::map_camera::{MapCamera, MapSize, MapView};
use crate::render::world_at;
use crate::sidebar::UI_LAYER;

/// How far a notch of the wheel scrolls the list, in the panel's pixels.
const SCROLL_STEP: f32 = 36.0;

/// What the editor is started with.
pub struct Options {
    pub file: PathBuf,
    /// Start from a copy of this scenario in the game data.
    pub from: Option<String>,
    /// A new map's theater.
    pub theater: Theater,
    /// Changes to make first.
    pub script: Option<PathBuf>,
    /// The game data's folder, if one was named, to play the map with.
    pub data: Option<PathBuf>,
    /// Make the script's changes one at a time, with a picture of the
    /// window after each in this folder, then quit.
    pub frames: Option<PathBuf>,
    /// The cell to start looking at, rather than the playable area's middle.
    pub look: Option<(i32, i32)>,
}

/// The map being edited and the editor's state.
#[derive(Resource)]
pub struct Editor {
    doc: MapDoc,
    panel: Panel,
    ui: UiArt,
    path: PathBuf,
    data: Option<PathBuf>,
    /// The cell under the mouse.
    hover: Option<(i32, i32)>,
    /// The stroke being painted, while the button is held.
    stroke: Option<Stroke>,
    /// Setting the playable area: the corner the drag started at.
    corner: Option<(i32, i32)>,
    /// The document changed since the map was last loaded from it.
    stale: bool,
    /// The panel has to be drawn again.
    redraw: bool,
    /// The panel's size and scale when it was last laid out.
    height: i32,
    scale: f32,
    image: Handle<Image>,
    /// Closing with changes unsaved has been asked for once.
    warned: bool,
    look: Option<(i32, i32)>,
    recording: Option<Recording>,
}

/// Recording the editor for the dev log: the script's changes still to
/// make, and the pictures.
struct Recording {
    dir: PathBuf,
    edits: std::vec::IntoIter<Edit>,
    saved: u32,
    /// The picture being saved, which the next change waits for, and the
    /// frames to go until it's taken: a change takes one to show.
    waiting: Option<PathBuf>,
    frames_left: u8,
}

impl Editor {
    /// Opens the map (or starts a new one), and the game to draw it with.
    pub fn open(data: &mut GameData, options: Options) -> Result<(Self, Game)> {
        let Options {
            file,
            from,
            theater,
            script,
            data: data_dir,
            frames,
            look,
        } = options;
        let mut doc = MapDoc::start(data, &file, from.as_deref(), theater)?;
        let art = TheaterArt::load(data, doc.theater())?;
        let mut edits = match script {
            Some(script) => doc.read_script(&script)?,
            None => Vec::new(),
        };
        if frames.is_none() {
            for edit in edits.drain(..) {
                doc.apply(&art, &edit);
            }
        }
        let recording = frames.map(|dir| Recording {
            dir,
            edits: edits.into_iter(),
            saved: 0,
            waiting: None,
            frames_left: 0,
        });
        let name = file
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_uppercase())
            .unwrap_or_default();
        let world = doc.view(&name, &art, 1)?;
        let game = Game {
            initial: world.clone(),
            world,
            base_palette: art.palette.clone(),
            art,
            pending: Vec::new(),
            log: None,
            ticks: 0,
            scenario: name.clone(),
            carry: 0,
            paused: true,
            speed: crate::live::DEFAULT_SPEED,
            dirty: true,
            briefing: String::new(),
            movies: td_sim::campaign::Movies::default(),
        };
        let editor = Self {
            doc,
            panel: Panel::new(name),
            ui: UiArt::load(data)?,
            path: file,
            data: data_dir,
            hover: None,
            stroke: None,
            corner: None,
            stale: false,
            redraw: true,
            height: 0,
            scale: 1.0,
            image: Handle::default(),
            warned: false,
            look,
            recording,
        };
        Ok((editor, game))
    }

    fn say(&mut self, message: impl Into<String>) {
        self.panel.message = message.into();
        self.redraw = true;
    }

    /// The document changed (or didn't).
    fn changed(&mut self, changed: bool) {
        if changed {
            self.stale = true;
            self.warned = false;
            self.panel.message.clear();
        }
        self.redraw = true;
    }

    /// Paints at a cell, starting a stroke or going on with one.
    fn paint(&mut self, art: &TheaterArt, cell: (i32, i32)) {
        let brush = self.panel.brush;
        if let Some(template) = td_data::TemplateType::get(brush.template) {
            let changed = self
                .doc
                .paint(art, template, brush.icon, &mut self.stroke, cell);
            self.changed(changed);
        }
    }

    /// Takes the ground at a cell as the brush: that one cell of its piece.
    fn pick(&mut self, art: &TheaterArt, (x, y): (i32, i32)) {
        let brush = match self.doc.ground(x, y) {
            Some([ttype, icon]) if ttype != TEMPLATE_NONE => Brush {
                template: ttype,
                icon: Some(icon),
            },
            Some(_) => ERASER,
            None => return,
        };
        self.panel.pick(art, brush);
        self.redraw = true;
    }

    /// The playable area between the corner a drag started at and a cell.
    fn area(&self, to: (i32, i32)) -> Option<MapBounds> {
        let from = self.corner?;
        Some(MapBounds {
            x: from.0.min(to.0),
            y: from.1.min(to.1),
            width: (from.0 - to.0).abs() + 1,
            height: (from.1 - to.1).abs() + 1,
        })
    }

    fn act(&mut self, action: Action, world: &World) {
        match action {
            Action::Undo => {
                let done = self.doc.undo();
                self.changed(done);
            }
            Action::Redo => {
                let done = self.doc.redo();
                self.changed(done);
            }
            Action::Save => match self.doc.save(&self.path) {
                Ok(()) => {
                    info!("saved {}", self.path.display());
                    self.warned = false;
                    self.say("Saved.");
                }
                Err(e) => {
                    error!("{e:#}");
                    self.say("Not saved! See the log.");
                }
            },
            // All shroud, and nothing to do.
            Action::Play
                if world.units.is_empty()
                    && world.infantry.is_empty()
                    && world.buildings.is_empty() =>
            {
                self.say("There's nobody on the map to play.");
            }
            Action::Play => match self.play() {
                Ok(()) => self.say("Playing in another window."),
                Err(e) => {
                    error!("{e:#}");
                    self.say("Can't play it. See the log.");
                }
            },
        }
    }

    /// Starts the game on a copy of the map as it is now, saved or not.
    fn play(&self) -> Result<()> {
        let dir = std::env::temp_dir().join(format!("rustydawn-edit-{}", std::process::id()));
        anyhow::Context::with_context(std::fs::create_dir_all(&dir), || {
            format!("making {}", dir.display())
        })?;
        let file = dir.join(format!("{}.INI", self.panel.name));
        self.doc.clone().save(&file)?;
        let mut game = std::process::Command::new(std::env::current_exe()?);
        game.arg(&file).arg("--no-briefing");
        if let Some(data) = &self.data {
            game.arg("--data").arg(data);
        }
        let mut child = anyhow::Context::context(game.spawn(), "starting the game")?;
        // Waited for, so that it doesn't linger once it's over.
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::live::Drag>()
            .init_resource::<crate::ending::Ending>()
            .add_systems(Startup, spawn)
            .add_systems(PostStartup, look_at_the_playable_area)
            .add_systems(PreUpdate, layout)
            .add_systems(
                Update,
                (
                    (keys, mouse).run_if(|editor: Res<Editor>| editor.recording.is_none()),
                    record,
                    reload,
                    crate::render::draw,
                    outlines,
                    ghost,
                    draw_panel,
                    close,
                )
                    .chain()
                    .in_set(LiveSet),
            );
    }
}

/// The panel's picture.
#[derive(Component)]
struct PanelSprite;

/// The brush under the mouse.
#[derive(Component)]
struct Ghost;

/// One of the four shades over the ground outside the playable area.
#[derive(Component)]
struct Shade(usize);

fn blank(width: u32, height: u32) -> Image {
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; (width * height * 4) as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

fn spawn(mut commands: Commands, mut editor: ResMut<Editor>, mut images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        RenderLayers::layer(UI_LAYER),
    ));
    editor.image = images.add(blank(1, 1));
    commands.spawn((
        Sprite::from_image(editor.image.clone()),
        bevy::sprite::Anchor::TOP_LEFT,
        Transform::default(),
        RenderLayers::layer(UI_LAYER),
        PanelSprite,
    ));
    commands.spawn((
        Sprite::default(),
        bevy::sprite::Anchor::TOP_LEFT,
        Transform::from_xyz(0.0, 0.0, 8.0),
        Visibility::Hidden,
        Ghost,
    ));
    for i in 0..4 {
        commands.spawn((
            Sprite::from_color(Color::srgba(0.0, 0.0, 0.0, 0.5), Vec2::ONE),
            Transform::from_xyz(0.0, 0.0, 7.0),
            Shade(i),
        ));
    }
}

fn look_at_the_playable_area(
    editor: Res<Editor>,
    game: Res<Game>,
    map_size: Res<MapSize>,
    mut camera: Single<&mut Transform, With<MapCamera>>,
) {
    let b = editor.doc.bounds();
    let middle = match editor.look {
        Some((x, y)) => Vec2::new(x as f32 + 0.5, y as f32 + 0.5),
        None => Vec2::new(
            b.x as f32 + b.width as f32 / 2.0,
            b.y as f32 + b.height as f32 / 2.0,
        ),
    } * CELL_PIXELS as f32;
    let at = world_at(middle, &game.world.bounds, map_size.0);
    camera.translation.x = at.x;
    camera.translation.y = at.y;
}

/// The panel along the window's right edge, scaled as the game's sidebar
/// is, and the map in the rest.
fn layout(
    window: Single<&Window, With<PrimaryWindow>>,
    mut editor: ResMut<Editor>,
    mut map_view: ResMut<MapView>,
    mut camera: Single<&mut Camera, With<MapCamera>>,
    mut panel: Single<(&mut Sprite, &mut Transform), With<PanelSprite>>,
) {
    let size = window.size();
    if size.x < 1.0 || size.y < 1.0 {
        return;
    }
    let scale = crate::sidebar::scale_for(size.y);
    let height = (size.y / scale).ceil() as i32;
    if height != editor.height || scale != editor.scale {
        editor.height = height;
        editor.scale = scale;
        editor.panel.height = height;
        editor.redraw = true;
    }
    let width = editor_panel::WIDTH as f32 * scale;
    let rect = Rect::new(0.0, 0.0, (size.x - width).max(1.0), size.y);
    map_view.0 = rect;
    let factor = window.scale_factor();
    let viewport = Viewport {
        physical_position: UVec2::ZERO,
        physical_size: (rect.size() * factor).max(Vec2::ONE).as_uvec2(),
        ..default()
    };
    let same = camera.viewport.as_ref().is_some_and(|v| {
        v.physical_position == viewport.physical_position
            && v.physical_size == viewport.physical_size
    });
    if !same {
        camera.viewport = Some(viewport);
    }
    let (sprite, transform) = &mut *panel;
    sprite.custom_size = Some(Vec2::new(width, height as f32 * scale));
    transform.translation = Vec3::new(size.x / 2.0 - width, size.y / 2.0, 0.0);
}

fn keys(keys: Res<ButtonInput<KeyCode>>, game: Res<Game>, mut editor: ResMut<Editor>) {
    let held = |pair: [KeyCode; 2]| keys.any_pressed(pair);
    if held([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        let shift = held([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        if keys.just_pressed(KeyCode::KeyZ) {
            editor.act(if shift { Action::Redo } else { Action::Undo }, &game.world);
        }
        if keys.just_pressed(KeyCode::KeyY) {
            editor.act(Action::Redo, &game.world);
        }
        if keys.just_pressed(KeyCode::KeyS) {
            editor.act(Action::Save, &game.world);
        }
        return;
    }
    if keys.just_pressed(KeyCode::KeyE) {
        editor.panel.brush = ERASER;
        editor.redraw = true;
    }
    if keys.just_pressed(KeyCode::KeyI)
        && let Some(cell) = editor.hover
    {
        editor.pick(&game.art, cell);
    }
}

#[allow(clippy::too_many_arguments)]
fn mouse(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MapCamera>>,
    map_view: Res<MapView>,
    map_size: Res<MapSize>,
    game: Res<Game>,
    mut editor: ResMut<Editor>,
) {
    let editor = &mut *editor;
    let over_map = map_view.over(&window);
    let cell = cursor_world(&window, camera.0, camera.1)
        .filter(|_| over_map)
        .and_then(|world| map_pixel(world, map_size.0))
        .map(|p| (p.x as i32 / 24, p.y as i32 / 24));
    if cell != editor.hover {
        editor.hover = cell;
        editor.redraw = true;
    }
    if !buttons.pressed(MouseButton::Left) {
        editor.stroke = None;
        // The drag over the playable area ends where the mouse is now; let
        // go off the map, it's given up.
        if let Some(area) = cell.and_then(|to| editor.area(to)) {
            editor.doc.begin_step();
            let changed = editor.doc.set_bounds(area);
            editor.changed(changed);
        }
        editor.corner = None;
    }
    // Over the panel.
    if let Some(at) = window.cursor_position().filter(|_| !over_map) {
        let left = window.width() - editor_panel::WIDTH as f32 * editor.scale;
        let (x, y) = (
            ((at.x - left) / editor.scale) as i32,
            (at.y / editor.scale) as i32,
        );
        let one_cell = buttons.just_pressed(MouseButton::Right);
        if one_cell || buttons.just_pressed(MouseButton::Left) {
            editor.redraw = true;
            if let Some(action) = editor.panel.press(&game.art, x, y, one_cell)
                && !one_cell
            {
                editor.act(action, &game.world);
            }
        }
        if scroll.delta.y != 0.0 {
            let by = match scroll.unit {
                MouseScrollUnit::Line => scroll.delta.y * SCROLL_STEP,
                MouseScrollUnit::Pixel => scroll.delta.y / editor.scale,
            };
            editor.panel.scroll(&game.art, -by as i32);
            editor.redraw = true;
        }
        return;
    }
    let Some(cell) = cell else {
        return;
    };
    if buttons.just_pressed(MouseButton::Left) {
        if keys.pressed(KeyCode::KeyB) {
            editor.corner = Some(cell);
        } else {
            editor.paint(&game.art, cell);
        }
    } else if buttons.pressed(MouseButton::Left) && editor.stroke.is_some() {
        editor.paint(&game.art, cell);
    }
}

/// Makes the recording's next change, as if with the mouse, and has the
/// window saved with it. The editor quits after the last.
fn record(
    mut commands: Commands,
    mut editor: ResMut<Editor>,
    game: Res<Game>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let editor = &mut *editor;
    let Some(recording) = &mut editor.recording else {
        return;
    };
    if recording.frames_left > 0 {
        recording.frames_left -= 1;
        if recording.frames_left == 0
            && let Some(path) = recording.waiting.clone()
        {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        return;
    }
    // (The window takes a moment to show.)
    if time.elapsed_secs() < 1.5 || recording.waiting.as_ref().is_some_and(|p| !p.exists()) {
        return;
    }
    let mut next = recording.edits.next();
    // A step shows nothing, but it's what an undo goes back to.
    while next == Some(Edit::Step) {
        editor.doc.begin_step();
        next = recording.edits.next();
    }
    let Some(edit) = next else {
        info!("frames saved in {}", recording.dir.display());
        exit.write(AppExit::Success);
        return;
    };
    let path = recording.dir.join(format!("{:05}.png", recording.saved));
    recording.saved += 1;
    recording.waiting = Some(path);
    recording.frames_left = 2;
    match edit {
        Edit::Stamp {
            template,
            icon,
            x,
            y,
        } => {
            editor.panel.pick(&game.art, Brush { template, icon });
            editor.hover = Some((x, y));
        }
        Edit::Erase { x, y, .. } => {
            editor.panel.brush = ERASER;
            editor.hover = Some((x, y));
        }
        _ => editor.hover = None,
    }
    let changed = editor.doc.apply(&game.art, &edit);
    editor.changed(changed);
}

/// Loads the map again from the document after it changes.
fn reload(mut editor: ResMut<Editor>, mut game: ResMut<Game>) {
    if !editor.stale {
        return;
    }
    editor.stale = false;
    match editor.doc.view(&editor.panel.name, &game.art, 1) {
        Ok(world) => {
            game.world = world;
            game.dirty = true;
        }
        Err(e) => {
            error!("{e:#}");
            editor.say("The map doesn't load! See the log.");
        }
    }
}

/// The playable area outlined, the ground outside it shaded; and an outline
/// around what the brush would cover.
fn outlines(
    editor: Res<Editor>,
    game: Res<Game>,
    map_size: Res<MapSize>,
    mut shades: Query<(&Shade, &mut Sprite, &mut Transform)>,
    mut gizmos: Gizmos,
) {
    let cell = CELL_PIXELS as f32;
    let size = map_size.0;
    let whole = &game.world.bounds;
    let b = editor
        .hover
        .and_then(|to| editor.area(to))
        .unwrap_or_else(|| editor.doc.bounds());
    let lo = Vec2::new(b.x as f32, b.y as f32) * cell;
    let hi = lo + Vec2::new(b.width as f32, b.height as f32) * cell;
    let center = world_at((lo + hi) / 2.0, whole, size);
    gizmos.rect_2d(
        Isometry2d::from_translation(center),
        hi - lo,
        Color::srgb(1.0, 0.85, 0.2),
    );
    // Above, below, left and right of it.
    let sides = [
        (Vec2::ZERO, Vec2::new(size.x, lo.y)),
        (Vec2::new(0.0, hi.y), size),
        (Vec2::new(0.0, lo.y), Vec2::new(lo.x, hi.y)),
        (Vec2::new(hi.x, lo.y), Vec2::new(size.x, hi.y)),
    ];
    for (shade, mut sprite, mut transform) in &mut shades {
        let (from, to) = sides[shade.0];
        sprite.custom_size = Some((to - from).max(Vec2::ZERO));
        let at = world_at((from + to) / 2.0, whole, size);
        transform.translation.x = at.x;
        transform.translation.y = at.y;
    }
}

/// Shows the brush under the mouse, where it would go.
fn ghost(
    editor: Res<Editor>,
    game: Res<Game>,
    map_size: Res<MapSize>,
    mut images: ResMut<Assets<Image>>,
    ghost: Single<(&mut Sprite, &mut Transform, &mut Visibility), With<Ghost>>,
    mut shown: Local<Option<(Brush, Vec2)>>,
    mut gizmos: Gizmos,
) {
    let (mut sprite, mut transform, mut visibility) = ghost.into_inner();
    let brush = editor.panel.brush;
    let Some((x, y)) = editor.hover.filter(|_| editor.corner.is_none()) else {
        *visibility = Visibility::Hidden;
        return;
    };
    if shown.is_none_or(|(b, _)| b != brush)
        && let Some((w, h, rgba)) = brush_rgba(&game.art, brush)
    {
        let mut image = blank(w, h);
        image.data = Some(rgba);
        sprite.image = images.add(image);
        sprite.color = Color::srgba(1.0, 1.0, 1.0, 0.75);
        *shown = Some((brush, Vec2::new(w as f32, h as f32)));
    }
    let Some((_, size)) = *shown else {
        return;
    };
    let corner = Vec2::new(x as f32, y as f32) * CELL_PIXELS as f32;
    let at = world_at(corner, &game.world.bounds, map_size.0);
    transform.translation.x = at.x;
    transform.translation.y = at.y;
    *visibility = if brush == ERASER {
        Visibility::Hidden
    } else {
        Visibility::Visible
    };
    gizmos.rect_2d(
        Isometry2d::from_translation(world_at(
            corner + size / 2.0,
            &game.world.bounds,
            map_size.0,
        )),
        size,
        Color::WHITE,
    );
}

fn draw_panel(mut editor: ResMut<Editor>, game: Res<Game>, mut images: ResMut<Assets<Image>>) {
    if !editor.redraw || editor.height == 0 {
        return;
    }
    editor.redraw = false;
    let mut canvas = Canvas::new(editor_panel::WIDTH, editor.height, (0, 0));
    editor.panel.draw(
        &mut canvas,
        0,
        &editor.ui,
        &game.art,
        &editor.doc,
        editor.hover,
    );
    let Some(mut image) = images.get_mut(&editor.image) else {
        return;
    };
    let size = UVec2::new(canvas.width as u32, canvas.height as u32);
    if image.size() != size {
        *image = blank(size.x, size.y);
    }
    image.data = Some(game.art.palette.to_rgba(&canvas.pixels, false));
}

/// Closing the window: at once if everything's saved, or else the second
/// time it's asked for.
fn close(
    mut requests: MessageReader<WindowCloseRequested>,
    mut editor: ResMut<Editor>,
    mut exit: MessageWriter<AppExit>,
) {
    for _ in requests.read() {
        if editor.warned || !editor.doc.is_changed() {
            exit.write(AppExit::Success);
        } else {
            editor.warned = true;
            editor.say("Not saved! Ctrl+S saves; close again to lose the changes.");
        }
    }
}

/// Whether a file can be edited: a map is an `.INI`, with its `.BIN` beside it.
pub fn check_file(file: &Path) -> Result<()> {
    anyhow::ensure!(
        file.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("INI")),
        "--edit takes a map's .INI file, not {}",
        file.display()
    );
    Ok(())
}
