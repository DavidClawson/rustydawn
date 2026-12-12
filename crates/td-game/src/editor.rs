//! The map editor (`--edit FILE.INI`): the map drawn as the game draws it,
//! with a panel of what there is to put on it beside it (see
//! [`td_assets::editor_panel`]). The game's clock never runs; after each
//! change the scenario is loaded again from the editor's document (see
//! [`td_assets::editor`]) and drawn.
//!
//! The left button paints terrain, Tiberium and walls (hold it to go on
//! painting), and puts down everything else one by one; pressed on a thing
//! of the kind shown in the panel, it selects it, and drags it. `R` turns
//! what's selected, Delete takes it off the map. `E` takes the eraser, `I`
//! takes what's under the mouse as the brush, `B` and a drag sets the
//! playable area. The view moves and zooms as in the game.
//!
//! The triggers, teams and mission have pages of text in the panel instead
//! (see [`td_assets::editor_form`]), some of it typed; while it is, the
//! keys are letters. With a trigger's or a team's page open, the left
//! button on the map puts the trigger on things or sends the team there.

use std::path::{Path, PathBuf};

use anyhow::Result;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, Viewport};
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key as LogicalKey, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PrimaryWindow, WindowCloseRequested};
use td_assets::GameData;
use td_assets::editor::{Edit, MapDoc, Stroke};
use td_assets::editor_form::Key;
use td_assets::editor_objects::{Kind, Settings, spot_at};
use td_assets::editor_panel::{
    self, Action, Brush, ERASER, Group, Panel, Preview, brush_cells, brush_of, label_rgba, preview,
    thing_cells, waypoint_name,
};
use td_assets::editor_script::HOLDERS;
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

/// A cell, and which of the five places in it soldiers stand in.
type Spot = ((i32, i32), u8);

/// The map being edited and the editor's state.
#[derive(Resource)]
pub struct Editor {
    doc: MapDoc,
    panel: Panel,
    ui: UiArt,
    path: PathBuf,
    data: Option<PathBuf>,
    /// The cell under the mouse, and which of its five places.
    hover: Option<Spot>,
    /// What's being dragged: the cell the mouse has it by, from the thing's
    /// own, and where the mouse last was.
    grab: Option<((i32, i32), Spot)>,
    /// The stroke being painted, while the button is held.
    stroke: Option<Stroke>,
    /// Putting a trigger on cells (or taking it off), while the button is
    /// held.
    linking: Option<bool>,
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
                doc.apply(&art, &edit)?;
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
            battle: None,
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
            looked_at: None,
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
            grab: None,
            stroke: None,
            linking: None,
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

    /// The keys are letters for a page of the panel.
    pub fn is_typing(&self) -> bool {
        self.panel.form.is_typing()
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

    /// A change that may have failed: shows why.
    fn tried(&mut self, done: Result<bool>) {
        match done {
            Ok(changed) => self.changed(changed),
            Err(e) => self.say(format!("{e:#}")),
        }
    }

    /// A press on the map with one of the triggers', teams' and mission's
    /// pages open: puts the open trigger on what's there, or sends the open
    /// team there.
    fn link(&mut self, (cell, spot): Spot, first: bool) {
        if first {
            let done = self.panel.form.finish(&mut self.doc);
            self.tried(done);
            self.linking = None;
            self.stroke = None;
            self.doc.begin_step();
        }
        if let Some(name) = self.panel.form.trigger().map(str::to_string) {
            if first || self.linking.is_some() {
                // Every cell on the way, however fast the mouse goes.
                for cell in Stroke::go_on(&mut self.stroke, (1, 1), cell) {
                    let done = self.doc.link(&name, cell, spot, &mut self.linking);
                    self.tried(done);
                }
            }
        } else if let Some(name) = self.panel.form.team().map(str::to_string)
            && first
        {
            let done = self.doc.add_stop(&name, cell);
            self.tried(done);
        }
    }

    /// The left button pressed on the map (`first`), or the mouse moved
    /// with it held.
    fn brush(&mut self, art: &TheaterArt, (cell, spot): Spot, first: bool) {
        let brush = self.panel.brush;
        if brush == Brush::Link {
            self.link((cell, spot), first);
            return;
        }
        let kind = self.panel.group.kind();
        if first && let Some(kind) = kind.filter(|k| !k.is_painted()) {
            // On a thing of this kind: select it, and hold on to it.
            let there = self.doc.thing_at(kind, cell.0, cell.1, spot);
            match there.filter(|_| !matches!(brush, Brush::Remove(_))) {
                Some(thing) => {
                    self.doc.begin_step();
                    self.panel.select(art, &thing);
                    let by = (cell.0 - thing.x, cell.1 - thing.y);
                    self.grab = Some((by, (cell, spot)));
                    self.panel.message.clear();
                    self.redraw = true;
                    return;
                }
                None => self.panel.selected = None,
            }
        }
        if first {
            self.stroke = None;
            self.doc.begin_step();
        } else if self.stroke.is_none() {
            return;
        }
        match brush {
            Brush::Terrain { template, icon } => {
                if let Some(template) = td_data::TemplateType::get(template) {
                    let changed = self.doc.paint(art, template, icon, &mut self.stroke, cell);
                    self.changed(changed);
                }
            }
            Brush::Remove(kind) => {
                for (x, y) in Stroke::go_on(&mut self.stroke, (1, 1), cell) {
                    if let Some(thing) = self.doc.thing_at(kind, x, y, spot) {
                        let changed = self.doc.remove(kind, &thing.key);
                        self.changed(changed);
                    }
                }
            }
            Brush::Thing(kind, name) if kind.is_painted() => {
                for at in Stroke::go_on(&mut self.stroke, (1, 1), cell) {
                    let settings = self.panel.settings;
                    match self.doc.place(kind, name, at, 0, &settings) {
                        Ok(_) => self.changed(true),
                        Err(e) => self.say(format!("{e:#}")),
                    }
                }
            }
            // The rest one at a time: pressed, not dragged.
            Brush::Link => {}
            Brush::Thing(..) | Brush::Waypoint(_) => {
                let (kind, name) = match brush {
                    Brush::Thing(kind, name) => (kind, name.to_string()),
                    Brush::Waypoint(n) => (Kind::Waypoint, n.to_string()),
                    _ => return,
                };
                let settings = self.panel.settings;
                match self.doc.place(kind, &name, cell, spot, &settings) {
                    Ok(key) => {
                        self.changed(true);
                        // It can be dragged, turned and so on at once.
                        self.panel.selected = Some((kind, key));
                        self.grab = Some(((0, 0), (cell, spot)));
                    }
                    Err(e) => self.say(format!("{e:#}")),
                }
            }
        }
    }

    /// Drags what's held on to to where the mouse is.
    fn drag(&mut self, (cell, spot): Spot) {
        let Some((by, last)) = self.grab else {
            return;
        };
        if last == (cell, spot) {
            return;
        }
        self.grab = Some((by, (cell, spot)));
        let Some((kind, key)) = self.panel.selected.clone() else {
            return;
        };
        // Only a soldier moves within a cell.
        if last.0 == cell && kind != Kind::Soldier {
            return;
        }
        let to = (cell.0 - by.0, cell.1 - by.1);
        match self.doc.move_to(kind, &key, to, spot) {
            Ok(key) => {
                self.panel.selected = Some((kind, key));
                self.changed(true);
            }
            Err(e) => self.say(format!("{e:#}")),
        }
    }

    /// Takes what's under the mouse as the brush: the thing on top, or that
    /// one cell of the ground.
    fn pick(&mut self, art: &TheaterArt, ((x, y), spot): Spot) {
        let thing = Kind::ALL
            .into_iter()
            .filter(|&k| k != Kind::Waypoint)
            .find_map(|k| self.doc.thing_at(k, x, y, spot));
        let brush = match (thing, self.doc.ground(x, y)) {
            (Some(thing), _) => {
                let Some(brush) = brush_of(&thing) else {
                    return;
                };
                if thing.kind.is_owned() {
                    self.panel.settings = thing.settings;
                }
                brush
            }
            (None, Some([ttype, icon])) if ttype != TEMPLATE_NONE => Brush::Terrain {
                template: ttype,
                icon: Some(icon),
            },
            (None, Some(_)) => ERASER,
            (None, None) => return,
        };
        self.panel.pick(art, brush);
        self.redraw = true;
    }

    /// Takes what's selected off the map.
    fn remove_selected(&mut self) {
        if let Some((kind, key)) = self.panel.selected.take() {
            self.doc.begin_step();
            let changed = self.doc.remove(kind, &key);
            self.changed(changed);
        }
    }

    /// After an undo or redo: what was selected may be gone, or changed.
    fn look_again(&mut self) {
        self.panel.form.look_again(&self.doc);
        if let Some((kind, key)) = &self.panel.selected {
            match self.doc.thing_with(*kind, key) {
                Some(thing) if kind.is_owned() => self.panel.settings = thing.settings,
                Some(_) => {}
                None => self.panel.selected = None,
            }
        }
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
                self.look_again();
            }
            Action::Redo => {
                let done = self.doc.redo();
                self.changed(done);
                self.look_again();
            }
            Action::Settings => {
                if let Some((kind, key)) = self.panel.selected.clone() {
                    self.doc.begin_step();
                    let settings = self.panel.settings;
                    let changed = self.doc.set_settings(kind, &key, &settings);
                    self.changed(changed);
                }
                self.redraw = true;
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
                Ok(()) if self.doc.problems().is_empty() => {
                    self.say("Playing in another window.");
                }
                Ok(()) => self.say("Playing. Mission says what's still to do."),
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
                    labels,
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

/// A waypoint's label.
#[derive(Component)]
struct Label;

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
            order: 2,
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

fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    game: Res<Game>,
    mut editor: ResMut<Editor>,
) {
    let held = |pair: [KeyCode; 2]| keys.any_pressed(pair);
    // Typing on a page: the keys are letters.
    if editor.panel.form.is_typing() {
        let editor = &mut *editor;
        for event in typed.read().filter(|e| e.state == ButtonState::Pressed) {
            let letters: Vec<Key> = match &event.logical_key {
                LogicalKey::Backspace => vec![Key::Backspace],
                LogicalKey::Enter => vec![Key::Enter],
                LogicalKey::Escape => vec![Key::Escape],
                LogicalKey::Space => vec![Key::Char(' ')],
                LogicalKey::Character(s) => s.chars().map(Key::Char).collect(),
                _ => Vec::new(),
            };
            for key in letters {
                let done = editor.panel.form.key(&mut editor.doc, key);
                editor.tried(done);
            }
        }
        return;
    }
    typed.clear();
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
        editor.panel.erase();
        editor.redraw = true;
    }
    if keys.just_pressed(KeyCode::KeyR) && editor.panel.group.kind().is_some_and(Kind::is_owned) {
        let back = held([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        editor.panel.turn(if back { -1 } else { 1 });
        editor.act(Action::Settings, &game.world);
    }
    if keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace]) {
        editor.remove_selected();
    }
    if keys.just_pressed(KeyCode::Escape) {
        editor.panel.selected = None;
        editor.redraw = true;
    }
    if keys.just_pressed(KeyCode::KeyI)
        && let Some(at) = editor.hover
    {
        editor.pick(&game.art, at);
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
    let at = cursor_world(&window, camera.0, camera.1)
        .filter(|_| over_map)
        .and_then(|world| map_pixel(world, map_size.0))
        .map(|p| {
            let (x, y) = (p.x as i32, p.y as i32);
            ((x / 24, y / 24), spot_at(x % 24, y % 24))
        });
    let cell = at.map(|(cell, _)| cell);
    if at != editor.hover {
        editor.hover = at;
        editor.redraw = true;
    }
    if !buttons.pressed(MouseButton::Left) {
        editor.stroke = None;
        editor.grab = None;
        editor.linking = None;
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
            if !one_cell
                && let Some(done) = editor.panel.press_form(&mut editor.doc, &editor.ui, (x, y))
            {
                editor.tried(done);
                return;
            }
            // Pressing anything else ends what was being typed.
            let done = editor.panel.form.finish(&mut editor.doc);
            editor.tried(done);
            if let Some(action) = editor.panel.press(&game.art, x, y, one_cell) {
                editor.act(action, &game.world);
            }
        }
        if scroll.delta.y != 0.0 {
            let by = match scroll.unit {
                MouseScrollUnit::Line => scroll.delta.y * SCROLL_STEP,
                MouseScrollUnit::Pixel => scroll.delta.y / editor.scale,
            };
            editor
                .panel
                .scroll(&game.art, &editor.ui, &editor.doc, -by as i32);
            editor.redraw = true;
        }
        return;
    }
    let Some(at) = at else {
        return;
    };
    if buttons.just_pressed(MouseButton::Left) {
        if keys.pressed(KeyCode::KeyB) {
            editor.corner = cell;
        } else {
            editor.brush(&game.art, at, true);
        }
    } else if buttons.pressed(MouseButton::Left) {
        if editor.grab.is_some() {
            editor.drag(at);
        } else {
            editor.brush(&game.art, at, false);
        }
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
    let mut after = None;
    editor.hover = None;
    match &edit {
        &Edit::Stamp {
            template,
            icon,
            x,
            y,
        } => {
            editor
                .panel
                .pick(&game.art, Brush::Terrain { template, icon });
            editor.hover = Some(((x, y), 0));
        }
        &Edit::Erase { x, y, .. } => {
            editor.panel.pick(&game.art, ERASER);
            editor.hover = Some(((x, y), 0));
        }
        Edit::Place { kind, at, spot, .. } => after = Some((*kind, *at, *spot)),
        Edit::Move {
            kind, to, to_spot, ..
        } => after = Some((*kind, *to, *to_spot)),
        _ => editor.panel.selected = None,
    }
    match editor.doc.apply(&game.art, &edit) {
        Ok(changed) => editor.changed(changed),
        Err(e) => {
            error!("{e:#}");
            exit.write(AppExit::error());
        }
    }
    // What was put down is selected, as it is with the mouse.
    if let Some((kind, (x, y), spot)) = after {
        editor.hover = Some(((x, y), spot));
        let there = editor.doc.things(kind).into_iter().rev();
        if let Some(thing) = there
            .filter(|t| (t.x, t.y, t.spot) == (x, y, spot))
            .find(|t| t.kind == kind)
        {
            editor.panel.select(&game.art, &thing);
            if kind.is_painted() {
                editor.panel.selected = None;
            }
        }
    }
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

/// The playable area outlined, and what's selected; the ground outside the
/// playable area shaded.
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
        .and_then(|(to, _)| editor.area(to))
        .unwrap_or_else(|| editor.doc.bounds());
    let lo = Vec2::new(b.x as f32, b.y as f32) * cell;
    let hi = lo + Vec2::new(b.width as f32, b.height as f32) * cell;
    let center = world_at((lo + hi) / 2.0, whole, size);
    gizmos.rect_2d(
        Isometry2d::from_translation(center),
        hi - lo,
        Color::srgb(1.0, 0.85, 0.2),
    );
    if let Some((kind, key)) = &editor.panel.selected
        && let Some(thing) = editor.doc.thing_with(*kind, key)
    {
        let ((dx, dy), (w, h)) = thing_cells(*kind, &thing.name);
        let lo = Vec2::new((thing.x + dx) as f32, (thing.y + dy) as f32) * cell;
        let across = Vec2::new(w as f32, h as f32) * cell;
        gizmos.rect_2d(
            Isometry2d::from_translation(world_at(lo + across / 2.0, whole, size)),
            across,
            Color::srgb(0.4, 1.0, 0.4),
        );
    }
    script_outlines(&editor, whole, size, &mut gizmos);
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

/// What the open trigger is on, and the way the open team goes.
fn script_outlines(editor: &Editor, whole: &MapBounds, size: Vec2, gizmos: &mut Gizmos) {
    let cell = CELL_PIXELS as f32;
    let doc = &editor.doc;
    let color = Color::srgb(0.4, 1.0, 0.4);
    if let Some(name) = editor.panel.form.trigger() {
        let things = doc.holders(name).into_iter().filter_map(|(kind, key)| {
            let t = doc.thing_with(kind, &key)?;
            let ((dx, dy), across) = thing_cells(kind, &t.name);
            Some(((t.x + dx, t.y + dy), across))
        });
        let cells = doc.cells_with(name).into_iter().map(|c| (c, (1, 1)));
        for ((x, y), (w, h)) in things.chain(cells) {
            let across = Vec2::new(w as f32, h as f32) * cell;
            let lo = Vec2::new(x as f32, y as f32) * cell;
            gizmos.rect_2d(
                Isometry2d::from_translation(world_at(lo + across / 2.0, whole, size)),
                across,
                color,
            );
        }
    }
    if let Some(name) = editor.panel.form.team() {
        let middle = |(x, y): (i32, i32)| {
            let at = (Vec2::new(x as f32, y as f32) + 0.5) * cell;
            world_at(at, whole, size)
        };
        for leg in doc.route(name).windows(2).filter(|w| w[0] != w[1]) {
            gizmos.arrow_2d(middle(leg[0]), middle(leg[1]), color);
        }
    }
}

/// What to label on the map: the waypoints, and with the triggers' pages
/// open, what they're on (a stretch of cells once, at its top left).
fn to_label(editor: &Editor) -> Vec<(String, i32, i32)> {
    let doc = &editor.doc;
    let mut labels: Vec<(String, i32, i32)> = doc
        .things(Kind::Waypoint)
        .into_iter()
        .map(|t| {
            (
                t.name.parse().map(waypoint_name).unwrap_or_default(),
                t.x,
                t.y,
            )
        })
        .collect();
    if editor.panel.group == Group::Triggers {
        for kind in HOLDERS {
            for t in doc.things(kind) {
                if let Some(name) = doc.trigger_on(kind, &t.key) {
                    labels.push((name, t.x, t.y));
                }
            }
        }
        let cells = doc.cell_triggers();
        let has = |name: &str, x: i32, y: i32| cells.contains(&(x, y, name.to_string()));
        for (x, y, name) in &cells {
            if !has(name, x - 1, *y) && !has(name, *x, y - 1) {
                labels.push((name.clone(), *x, *y));
            }
        }
    }
    labels
}

/// Labels the waypoints and triggers, at their cells' top-left corners.
fn labels(
    mut commands: Commands,
    editor: Res<Editor>,
    game: Res<Game>,
    map_size: Res<MapSize>,
    mut images: ResMut<Assets<Image>>,
    old: Query<Entity, With<Label>>,
    mut shown: Local<Vec<(String, i32, i32)>>,
) {
    if !editor.is_changed() {
        return;
    }
    let now = to_label(&editor);
    if *shown == now {
        return;
    }
    for label in &old {
        commands.entity(label).despawn();
    }
    for (i, (name, x, y)) in now.iter().enumerate() {
        let (w, h, rgba) = label_rgba(&editor.ui, &game.art, name);
        let mut image = blank(w, h);
        image.data = Some(rgba);
        // Two at the same cell go one under the other.
        let above = now[..i].iter().filter(|t| (t.1, t.2) == (*x, *y)).count();
        let corner = Vec2::new(*x as f32, *y as f32) * CELL_PIXELS as f32
            + Vec2::new(0.0, above as f32 * h as f32);
        let at = world_at(corner, &game.world.bounds, map_size.0);
        commands.spawn((
            Sprite::from_image(images.add(image)),
            bevy::sprite::Anchor::TOP_LEFT,
            Transform::from_xyz(at.x, at.y, 7.5),
            Label,
        ));
    }
    *shown = now;
}

/// What the picture under the mouse was made for, and where it goes from
/// the cell's corner.
type Shown = Option<((Brush, u8, Settings), Vec2)>;

/// Shows the brush under the mouse, where it would go, with an outline
/// around the cells it would cover.
#[allow(clippy::too_many_arguments)]
fn ghost(
    editor: Res<Editor>,
    game: Res<Game>,
    map_size: Res<MapSize>,
    mut images: ResMut<Assets<Image>>,
    ghost: Single<(&mut Sprite, &mut Transform, &mut Visibility), With<Ghost>>,
    mut shown: Local<Shown>,
    mut gizmos: Gizmos,
) {
    let (mut sprite, mut transform, mut visibility) = ghost.into_inner();
    *visibility = Visibility::Hidden;
    let Some(((x, y), spot)) = editor.hover else {
        return;
    };
    if editor.corner.is_some() || editor.grab.is_some() {
        return;
    }
    let brush = editor.panel.brush;
    // Over a thing of the same kind, a press would select it instead.
    let there = editor
        .panel
        .group
        .kind()
        .filter(|k| !k.is_painted() && !matches!(brush, Brush::Remove(_)))
        .and_then(|k| editor.doc.thing_at(k, x, y, spot));
    let corner = Vec2::new(x as f32, y as f32) * CELL_PIXELS as f32;
    let (from, across) = match &there {
        Some(t) => {
            let ((dx, dy), size) = thing_cells(t.kind, &t.name);
            ((t.x + dx - x, t.y + dy - y), size)
        }
        None => brush_cells(brush),
    };
    let size = Vec2::new(across.0 as f32, across.1 as f32) * CELL_PIXELS as f32;
    let lo = corner + Vec2::new(from.0 as f32, from.1 as f32) * CELL_PIXELS as f32;
    let whole = &game.world.bounds;
    gizmos.rect_2d(
        Isometry2d::from_translation(world_at(lo + size / 2.0, whole, map_size.0)),
        size,
        Color::WHITE,
    );
    if there.is_some() || brush == ERASER || brush == Brush::Link {
        return;
    }
    let is_soldier = matches!(brush, Brush::Thing(Kind::Soldier, _));
    let wanted = (
        brush,
        if is_soldier { spot } else { 0 },
        editor.panel.settings,
    );
    if shown.is_none_or(|(now, _)| now != wanted) {
        let Some(Preview { at, size, rgba }) = preview(&game.art, brush, spot, &wanted.2) else {
            return;
        };
        let mut image = blank(size.0, size.1);
        image.data = Some(rgba);
        sprite.image = images.add(image);
        sprite.color = Color::srgba(1.0, 1.0, 1.0, 0.75);
        *shown = Some((wanted, Vec2::new(at.0 as f32, at.1 as f32)));
    }
    let Some((_, offset)) = *shown else {
        return;
    };
    let at = world_at(corner + offset, whole, map_size.0);
    transform.translation.x = at.x;
    transform.translation.y = at.y;
    *visibility = Visibility::Visible;
}

fn draw_panel(mut editor: ResMut<Editor>, game: Res<Game>, mut images: ResMut<Assets<Image>>) {
    if !editor.redraw || editor.height == 0 {
        return;
    }
    editor.redraw = false;
    let editor = &mut *editor;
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
