//! The tab bar and the sidebar on screen ([`td_assets::sidebar`] draws
//! them), their buttons, and putting a finished building down.
//!
//! They are laid out as the 1995 game's 640×400 screen, scaled up to fit the
//! window's height, with the sidebar against the window's right edge, its
//! strips as long as there's room for; the
//! map shows in the rest, through its own camera.
//!
//! - Left click on a picture: build it; resume it if on hold; pick up a
//!   finished building to put it down.
//! - Right click on a picture: put it on hold, or cancel it if on hold or
//!   done.
//! - The arrows under a strip (or the mouse wheel over it) scroll it.
//! - The Sidebar tab, or the Tab key, puts the sidebar away and back.
//! - The radar (with a Communications Center and the power for it): a left
//!   click moves the view there, or with something selected sends it there;
//!   a right click, or the Map button, zooms it in and out.
//! - With a building picked up, the map shows where it would go, its
//!   concrete apron (bib) and all, from the cell under the mouse down and
//!   right: white where it may, red where not. Left click puts it there,
//!   right click puts it back.
//! - The Repair and Sell buttons switch their mode on and off (not while a
//!   building is picked up, nor with no buildings), emptying the selection.
//!   In it a left click on one of the player's buildings repairs it (or
//!   stops repairing it), or sells it or a wall; a right click on the map
//!   ends the mode. Selling the last building ends the Sell mode.
//!
//! With `--art remastered` it's the Remastered Collection's sidebar instead
//! ([`td_assets::hd_sidebar`]), drawn in the screen's own pixels, with the
//! map the window's whole height beside it: the same clicks do the same
//! things, the pictures are in tabs, and a note beside the panel says what
//! the mouse is over.
//!
//! port: SIDEBAR.CPP StripClass::SelectClass::Action (what a click on a
//! picture does), SidebarClass::AI (the Tab key), TAB.CPP TabClass
//! (the Sidebar tab); DISPLAY.CPP DisplayClass::Set_Cursor_Pos (the
//! footprint under the mouse), Mouse_Right_Press (putting it back, ending
//! a mode), Repair_Mode_Control, Sell_Mode_Control; HOUSE.CPP
//! HouseClass::AI (Sell mode with no buildings left);
//! RADAR.CPP RadarClass::TacticalClass::Action (clicks on the radar)

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, Viewport};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use td_assets::hd_sidebar::{HdHit, HdSidebar};
use td_assets::picture::Picture;
use td_assets::radar::{RadarArt, RadarSpot, Tactical};
use td_assets::sidebar::{Hit, SCREEN_H, SidebarArt, SidebarView};
use td_assets::ui::Canvas;
use td_data::BuildKind;
use td_formats::IconSet;
use td_sim::click::{Cursor, Mode};
use td_sim::command::Command;
use td_sim::coord::cell_coord;
use td_sim::map::CellNumber;
use td_sim::sidebar::{Buildable, Construction};
use td_sim::world::World;

use crate::live::{Game, cursor_world, map_pixel};
use crate::map_camera::{MapCamera, MapView, SCROLL_PIXELS_PER_STEP};
use crate::sound::UiSounds;

/// The layer the interface (and the cursor) draw on, seen only by its
/// camera.
pub(crate) const UI_LAYER: usize = 1;

/// The sidebar's art, its state, and the picture it is drawn into.
#[derive(Resource)]
pub struct Sidebar {
    pub view: SidebarView,
    art: SidebarArt,
    radar_art: RadarArt,
    /// The map's view, for the radar's corners.
    pub(crate) tactical: Tactical,
    /// `TRANS.ICN`: the placement cursor's hatching.
    pub(crate) trans: IconSet,
    image: Handle<Image>,
    /// Window pixels to a pixel of the original's screen.
    pub(crate) scale: f32,
    /// The original's screen, stretched to the window's shape.
    pub(crate) size: (i32, i32),
    /// A finished building picked up to put down: its type.
    pub placing: Option<i8>,
    /// Where it would go now: the footprint's top-left cell.
    pub zone: Option<CellNumber>,
    /// The game tick the interface last moved on.
    seen: u32,
    pub(crate) dirty: bool,
    /// The Remastered sidebar, if that's the one shown.
    hd: Option<HdSidebar>,
    /// Where its panel is in the window, and the screen's pixels to one of
    /// the window's.
    panel: Rect,
    factor: f32,
    /// What the mouse is over on it.
    hover: Option<HdHit>,
    wheel_left: f32,
    tip: Handle<Image>,
}

impl Sidebar {
    pub fn new(world: &World, art: SidebarArt, radar_art: RadarArt, trans: IconSet) -> Self {
        Self {
            view: SidebarView::new(world),
            art,
            radar_art,
            tactical: Tactical::default(),
            trans,
            image: Handle::default(),
            scale: 1.0,
            size: (0, 0),
            placing: None,
            zone: None,
            seen: 0,
            dirty: true,
            hd: None,
            panel: Rect::default(),
            factor: 1.0,
            hover: None,
            wheel_left: 0.0,
            tip: Handle::default(),
        }
    }

    /// Shows the Remastered sidebar from here on.
    pub fn remaster(&mut self, hd: HdSidebar) {
        self.hd = Some(hd);
        self.whole_radar();
        self.dirty = true;
    }

    /// The Remastered radar is big enough to start with the whole map.
    fn whole_radar(&mut self) {
        if self.hd.is_some() {
            self.view.radar.zoomed = false;
        }
    }

    /// A point of the window in the Remastered panel's pixels, if it's on
    /// the panel.
    fn on_panel(&self, at: Vec2) -> Option<(i32, i32)> {
        let on = (at - self.panel.min) * self.factor;
        self.panel
            .contains(at)
            .then_some((on.x as i32, on.y as i32))
    }

    /// Whether a point of the window is on the button for the options.
    pub(crate) fn over_options(&self, world: &World, at: Vec2) -> bool {
        if let Some(hd) = &self.hd {
            return self
                .on_panel(at)
                .is_some_and(|on| hd.hit(world, self.view.active, on) == HdHit::Menu);
        }
        let (x, y) = ((at.x / self.scale) as i32, (at.y / self.scale) as i32);
        self.view.hit(self.size.0, x, y) == Hit::OptionsTab
    }

    /// What a point of the window is over on the radar's map.
    pub(crate) fn radar_spot(&self, world: &World, at: Vec2) -> Option<RadarSpot> {
        if let Some(hd) = &self.hd {
            let on = self.on_panel(at)?;
            return hd.spot(&self.view, world, &self.tactical, on);
        }
        let (x, y) = ((at.x / self.scale) as i32, (at.y / self.scale) as i32);
        self.view
            .radar
            .spot(world, &self.tactical, self.size.0, x, y)
    }

    /// Starts over for another mission (maybe in another theater): its
    /// art, and the sidebar as the mission starts. The picture and the
    /// layout stay.
    pub fn reload(&mut self, world: &World, art: SidebarArt, radar_art: RadarArt) {
        self.view = SidebarView::new(world);
        self.view.set_height(self.size.1);
        self.art = art;
        self.radar_art = radar_art;
        self.tactical = Tactical::default();
        self.placing = None;
        self.zone = None;
        self.seen = 0;
        self.dirty = true;
        self.hover = None;
        if let Some(hd) = &mut self.hd {
            hd.reload();
        }
        self.whole_radar();
    }

    /// Draws the placement cursor onto the map's page, if a building is
    /// picked up and the mouse is over the map.
    pub fn draw_placement(&self, world: &World, page: &mut td_assets::scenario_map::Page) {
        let (Some(_), Some(zone)) = (self.placing, self.zone) else {
            return;
        };
        let Some((_, building)) = world.pending_building() else {
            return;
        };
        let marks = world.placement_marks(building, zone);
        td_assets::sidebar::draw_placement(page, &self.trans, &marks);
    }
}

/// The camera the interface is drawn by, over the whole window.
#[derive(Component)]
pub(crate) struct UiCamera;

/// The sprite the tabs and sidebar are drawn on.
#[derive(Component)]
struct Overlay;

/// The sprite the note beside the Remastered sidebar is drawn on.
#[derive(Component)]
struct Tip;

pub struct SidebarPlugin;

impl Plugin for SidebarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(PreUpdate, layout)
            .add_systems(
                Update,
                (follow_game, track_view, input, radar_input, placement, draw)
                    .chain()
                    .before(crate::live::click),
            );
    }
}

fn spawn(mut commands: Commands, mut sidebar: ResMut<Sidebar>, mut images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        Camera {
            order: 2,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        RenderLayers::layer(UI_LAYER),
        UiCamera,
    ));
    sidebar.image = images.add(blank(1, 1));
    commands.spawn((
        Sprite::from_image(sidebar.image.clone()),
        bevy::sprite::Anchor::TOP_LEFT,
        Transform::from_xyz(0.0, 0.0, 0.0),
        RenderLayers::layer(UI_LAYER),
        Overlay,
    ));
    sidebar.tip = images.add(blank(1, 1));
    commands.spawn((
        Sprite::from_image(sidebar.tip.clone()),
        bevy::sprite::Anchor::CENTER_RIGHT,
        Transform::from_xyz(0.0, 0.0, 1.0),
        Visibility::Hidden,
        RenderLayers::layer(UI_LAYER),
        Tip,
    ));
}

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

/// The interface's sizes, largest first: whole numbers, and 1.5 so that a
/// 720-line window isn't left with the smallest.
const SCALES: [f32; 5] = [4.0, 3.0, 2.0, 1.5, 1.0];

/// The interface's scale in a window this high.
pub(crate) fn scale_for(height: f32) -> f32 {
    SCALES
        .into_iter()
        .find(|&s| SCREEN_H as f32 * s <= height)
        .unwrap_or(1.0)
}

/// Fits the original's screen to the window: scaled up as far as its height
/// allows (see [`SCALES`]), and as wide as the window. The map's camera shows the
/// map in the part left to it.
fn layout(
    window: Single<&Window, With<PrimaryWindow>>,
    mut sidebar: ResMut<Sidebar>,
    mut map_view: ResMut<MapView>,
    mut camera: Single<&mut Camera, With<MapCamera>>,
    mut overlay: Single<(&mut Sprite, &mut Transform), With<Overlay>>,
) {
    let size = window.size();
    if size.x < 1.0 || size.y < 1.0 {
        return;
    }
    let scale = scale_for(size.y);
    let classic = (
        (size.x / scale).ceil() as i32,
        (size.y / scale).ceil() as i32,
    );
    if sidebar.view.height() != classic.1 {
        sidebar.view.set_height(classic.1);
        sidebar.dirty = true;
    }
    if classic != sidebar.size || scale != sidebar.scale {
        sidebar.size = classic;
        sidebar.scale = scale;
        sidebar.dirty = true;
    }
    let factor = window.scale_factor();
    let out = sidebar.view.active;
    let fitted = sidebar.hd.as_mut().map(|hd| {
        let physical = (
            window.physical_width() as i32,
            window.physical_height() as i32,
        );
        (hd.fit(physical), hd.size(out))
    });
    let rect = if let Some((changed, (w, h))) = fitted {
        let panel = Vec2::new(w as f32, h as f32) / factor;
        let corner = Vec2::new(size.x - panel.x, 0.0);
        let panel = Rect::from_corners(corner, corner + panel);
        sidebar.dirty |= changed || panel != sidebar.panel;
        sidebar.panel = panel;
        sidebar.factor = factor;
        // Put away, its top lies over the map.
        map_view.1 = if out { Rect::default() } else { panel };
        Rect::new(0.0, 0.0, if out { panel.min.x } else { size.x }, size.y)
    } else {
        let (left, top, right, bottom) = sidebar.view.map_rect(classic.0, classic.1);
        Rect::new(
            left as f32 * scale,
            top as f32 * scale,
            (right as f32 * scale).min(size.x),
            (bottom as f32 * scale).min(size.y),
        )
    };
    map_view.0 = rect;
    let viewport = Viewport {
        physical_position: (rect.min * factor).as_uvec2(),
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
    let (sprite, transform) = &mut *overlay;
    let place = if fitted.is_some() {
        sidebar.panel
    } else {
        Rect::from_corners(
            Vec2::ZERO,
            Vec2::new(classic.0 as f32, classic.1 as f32) * scale,
        )
    };
    sprite.custom_size = Some(place.size());
    transform.translation = Vec3::new(place.min.x - size.x / 2.0, size.y / 2.0 - place.min.y, 0.0);
}

/// Moves the interface on with the game: once a tick, as the original's
/// did; afresh after a restart. A building no longer waiting is no longer
/// held.
fn follow_game(game: Res<Game>, mut sidebar: ResMut<Sidebar>, mut ui_sounds: ResMut<UiSounds>) {
    let ticks = game.ticks;
    if ticks < sidebar.seen {
        sidebar.view = SidebarView::new(&game.world);
        let height = sidebar.size.1;
        sidebar.view.set_height(height);
        sidebar.whole_radar();
        sidebar.placing = None;
    } else {
        for _ in sidebar.seen..ticks {
            // The credits tick as they count; the radar hums on and off.
            for sound in sidebar.view.ai(&game.world) {
                ui_sounds.effect(sound);
            }
        }
    }
    if ticks != sidebar.seen {
        sidebar.seen = ticks;
        sidebar.dirty = true;
        if let Some(hd) = &mut sidebar.hd {
            hd.settle(&game.world);
        }
    }
    // No buildings left, nothing to sell.
    let player = game.world.scenario.player as usize;
    if sidebar.view.mode == Some(Mode::Sell) && game.world.bscan[player] == 0 {
        sidebar.view.mode = None;
        sidebar.dirty = true;
    }
    if sidebar.placing.is_some() && game.world.pending_building().is_none() {
        sidebar.placing = None;
        sidebar.zone = None;
    }
}

/// The mouse and keys on the tabs and sidebar.
#[allow(clippy::too_many_arguments)]
fn input(
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    wheel: Res<AccumulatedMouseScroll>,
    mut sidebar: ResMut<Sidebar>,
    mut game: ResMut<Game>,
    mut ui_sounds: ResMut<UiSounds>,
    mut wheel_left: Local<f32>,
    ending: Res<crate::ending::Ending>,
) {
    if game.world.game_over.is_some() || !ending.is_playing() {
        if sidebar.hover.take().is_some() {
            sidebar.dirty = true;
        }
        return;
    }
    if keys.just_pressed(KeyCode::Tab) {
        sidebar.view.active = !sidebar.view.active;
        sidebar.dirty = true;
    }
    if mouse.just_released(MouseButton::Left) && sidebar.view.pressed.take().is_some() {
        sidebar.dirty = true;
    }
    if sidebar.hd.is_some() {
        let turned = (wheel.unit, wheel.delta.y);
        let cursor = window.cursor_position();
        let sounds = &mut ui_sounds;
        input_remastered(&mut sidebar, &mut game, sounds, cursor, &mouse, turned);
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let scale = sidebar.scale;
    let (x, y) = ((cursor.x / scale) as i32, (cursor.y / scale) as i32);
    let hit = sidebar.view.hit(sidebar.size.0, x, y);
    // The wheel scrolls a strip it is over.
    if let Hit::Cameo(column, _) | Hit::Up(column) | Hit::Down(column) = hit {
        let steps = wheel_steps(&mut wheel_left, wheel.unit, wheel.delta.y);
        for _ in 0..steps.abs() {
            sidebar.view.scroll(column, steps > 0);
        }
    } else {
        *wheel_left = 0.0;
    }
    if mouse.just_pressed(MouseButton::Left) {
        match hit {
            Hit::Up(column) | Hit::Down(column) => {
                sidebar.view.scroll(column, matches!(hit, Hit::Up(_)));
                sidebar.view.pressed = Some(hit);
            }
            Hit::SidebarTab => sidebar.view.active = !sidebar.view.active,
            Hit::MapButton if sidebar.view.radar.active => {
                sidebar.view.radar.toggle_zoom();
                sidebar.view.pressed = Some(hit);
            }
            Hit::RepairButton => mode_control(&mut sidebar, &mut game, Mode::Repair),
            Hit::SellButton => mode_control(&mut sidebar, &mut game, Mode::Sell),
            Hit::Cameo(column, slot) => {
                if let Some(entry) = sidebar.view.entry(&game.world, column, slot) {
                    left_click(&mut sidebar, &mut game, &mut ui_sounds, entry);
                }
            }
            _ => {}
        }
        sidebar.dirty = true;
    }
    if mouse.just_pressed(MouseButton::Right)
        && let Hit::Cameo(column, slot) = hit
        && let Some(entry) = sidebar.view.entry(&game.world, column, slot)
    {
        right_click(&mut sidebar, &mut game, entry);
    }
}

/// The mouse on the Remastered sidebar. (Its options button is
/// [`crate::options`]'s, and the radar [`radar_input`]'s, as the classic
/// one's are.)
fn input_remastered(
    sidebar: &mut Sidebar,
    game: &mut Game,
    ui_sounds: &mut UiSounds,
    cursor: Option<Vec2>,
    mouse: &ButtonInput<MouseButton>,
    (unit, turned): (MouseScrollUnit, f32),
) {
    let on = cursor.and_then(|at| sidebar.on_panel(at));
    let out = sidebar.view.active;
    let Some(hd) = &mut sidebar.hd else {
        return;
    };
    let world = &game.world;
    let hit = on.map(|on| hd.hit(world, out, on));
    if hit != sidebar.hover {
        sidebar.hover = hit;
        sidebar.dirty = true;
    }
    let Some(hit) = hit else {
        return;
    };
    // The wheel scrolls the pictures, over them or beside them.
    if let HdHit::Slot(_) | HdHit::PageUp | HdHit::PageDown | HdHit::Panel = hit {
        let rows = wheel_steps(&mut sidebar.wheel_left, unit, turned);
        if rows != 0 {
            hd.scroll(world, -rows);
            sidebar.dirty = true;
        }
    } else {
        sidebar.wheel_left = 0.0;
    }
    let left = mouse.just_pressed(MouseButton::Left);
    if left {
        sidebar.dirty = true;
    }
    match hit {
        HdHit::Tab(tab) if left => hd.choose(world, tab),
        HdHit::PageUp if left => hd.scroll(world, -hd.page()),
        HdHit::PageDown if left => hd.scroll(world, hd.page()),
        HdHit::PutAway if left => sidebar.view.active = !out,
        HdHit::Map if left => sidebar.view.radar.toggle_zoom(),
        HdHit::Repair if left => mode_control(sidebar, game, Mode::Repair),
        HdHit::Sell if left => mode_control(sidebar, game, Mode::Sell),
        HdHit::Slot(index) => {
            let Some(entry) = hd.entry(world, index) else {
                return;
            };
            if left {
                left_click(sidebar, game, ui_sounds, entry);
            } else if mouse.just_pressed(MouseButton::Right) {
                right_click(sidebar, game, entry);
            }
        }
        _ => {}
    }
}

/// How many pictures the wheel has been turned by, up if positive, with what
/// it was turned before; what's left of a step is kept.
fn wheel_steps(left: &mut f32, unit: MouseScrollUnit, turned: f32) -> i32 {
    *left += match unit {
        MouseScrollUnit::Line => turned,
        MouseScrollUnit::Pixel => turned / SCROLL_PIXELS_PER_STEP,
    };
    let steps = left.trunc();
    *left -= steps;
    steps as i32
}

/// The Repair or Sell button: switches its mode on (the other off), or off.
/// Nothing changes while a building is picked up, and a mode only comes on
/// if the player has a building; coming on, it empties the selection.
///
/// port: DISPLAY.CPP DisplayClass::Repair_Mode_Control,
/// DisplayClass::Sell_Mode_Control (-1)
fn mode_control(sidebar: &mut Sidebar, game: &mut Game, mode: Mode) {
    if sidebar.placing.is_some() {
        return;
    }
    let player = game.world.scenario.player as usize;
    if sidebar.view.mode != Some(mode) && game.world.bscan[player] != 0 {
        sidebar.view.mode = Some(mode);
        game.pending.push(Command::ClearSelection);
    } else {
        sidebar.view.mode = None;
    }
}

/// A left click on a picture: build it, resume it, or pick up a finished
/// building. With something else of its kind under way: "unable to comply,
/// building in progress".
///
/// port: SIDEBAR.CPP StripClass::SelectClass::Action (LEFTPRESS)
fn left_click(sidebar: &mut Sidebar, game: &mut Game, ui_sounds: &mut UiSounds, entry: Buildable) {
    let world = &game.world;
    let player = world.scenario.player as usize;
    let busy = world.houses[player].production[entry.kind as usize].is_some();
    let command = |c| Command::Sidebar(c, entry.kind, entry.id);
    match entry.factory.and_then(|f| world.factories.get(f)) {
        // The DLL says nothing here; the classic button scolds. (The game
        // says the rest itself.)
        None if busy => ui_sounds.speak("NO_FACTORY"),
        Some(f) if f.has_completed() && entry.kind == BuildKind::Building => {
            game.pending.push(command(Construction::StartPlacement));
            sidebar.placing = Some(entry.id);
            sidebar.zone = None;
        }
        // Soldiers and vehicles come out by themselves.
        Some(f) if f.has_completed() => {}
        _ => game.pending.push(command(Construction::Start)),
    }
}

/// A right click on a picture being built: hold it; on hold or finished,
/// cancel it (and put down any building picked up).
///
/// port: SIDEBAR.CPP StripClass::SelectClass::Action (RIGHTPRESS)
fn right_click(sidebar: &mut Sidebar, game: &mut Game, entry: Buildable) {
    let world = &game.world;
    let Some(f) = entry.factory.and_then(|f| world.factories.get(f)) else {
        return;
    };
    sidebar.placing = None;
    sidebar.zone = None;
    let action = if f.is_building() {
        Construction::Hold
    } else {
        Construction::Cancel
    };
    game.pending
        .push(Command::Sidebar(action, entry.kind, entry.id));
    sidebar.dirty = true;
}

/// With a building picked up: its footprint follows the mouse over the map,
/// a left click puts it down there, and a right click puts it back.
///
/// port: DISPLAY.CPP DisplayClass::Set_Cursor_Shape, Get_Occupy_Dimensions
#[allow(clippy::too_many_arguments)]
fn placement(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MapCamera>>,
    mouse: Res<ButtonInput<MouseButton>>,
    map_view: Res<MapView>,
    map_size: Res<crate::map_camera::MapSize>,
    mut sidebar: ResMut<Sidebar>,
    mut game: ResMut<Game>,
) {
    let Some(id) = sidebar.placing else {
        return;
    };
    let over_map = map_view.over(&window);
    if mouse.just_pressed(MouseButton::Right) && over_map {
        sidebar.placing = None;
        sidebar.zone = None;
        game.dirty = true;
        return;
    }
    let size = map_size.0;
    let (camera, transform) = *camera;
    let pixel = over_map
        .then(|| cursor_world(&window, camera, transform))
        .flatten()
        .and_then(|w| map_pixel(w, size));
    // The footprint's top-left cell under the mouse. (The original meant to
    // centre it, but `Get_Occupy_Dimensions` tests its list backwards and
    // always gives no size, so the offset is always 0.)
    let zone = pixel.and_then(|p| {
        let bounds = game.world.bounds;
        let cell = (bounds.y + p.y as i32 / 24) * 64 + bounds.x + p.x as i32 / 24;
        CellNumber::try_from(cell).ok()
    });
    if zone != sidebar.zone {
        sidebar.zone = zone;
        game.dirty = true;
    }
    if mouse.just_pressed(MouseButton::Left)
        && let Some(corner) = zone
    {
        game.pending.push(Command::Place(id, corner));
    }
}

/// The map's view in leptons, from its camera: what the radar's corners
/// show.
fn view_of(
    world: &World,
    map_view: &MapView,
    window: &Window,
    (transform, projection): (&Transform, &Projection),
    picture: Vec2,
) -> Option<Tactical> {
    let Projection::Orthographic(ortho) = projection else {
        return None;
    };
    let shown = if map_view.0.is_empty() {
        window.size()
    } else {
        map_view.0.size()
    };
    let half = shown * ortho.scale / 2.0;
    let centre = transform.translation.truncate();
    // The map picture is centred on the origin, y up, 24 pixels a cell.
    let left = centre.x - half.x + picture.x / 2.0;
    let top = picture.y / 2.0 - (centre.y + half.y);
    let b = world.bounds;
    let lepton = |pixel: f32| (pixel * 256.0 / 24.0).round() as i32;
    Some(Tactical {
        x: b.x * 256 + lepton(left),
        y: b.y * 256 + lepton(top),
        width: lepton(half.x * 2.0),
        height: lepton(half.y * 2.0),
    })
}

/// Keeps the radar's corners on the view.
fn track_view(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Transform, &Projection), With<MapCamera>>,
    map_view: Res<MapView>,
    map_size: Res<crate::map_camera::MapSize>,
    game: Res<Game>,
    mut sidebar: ResMut<Sidebar>,
) {
    let picture = map_size.0;
    let (transform, projection) = *camera;
    let Some(tactical) = view_of(
        &game.world,
        &map_view,
        &window,
        (transform, projection),
        picture,
    ) else {
        return;
    };
    if tactical != sidebar.tactical {
        sidebar.tactical = tactical;
        if sidebar.view.radar.active {
            sidebar.dirty = true;
        }
    }
}

/// What the cursor would be over a cell of the radar with something
/// selected: only moving and attacking make sense there; over one of the
/// selection, nothing; elsewhere, "can't move there".
///
/// port: RADAR.CPP RadarClass::TacticalClass::Action (the action)
pub(crate) fn radar_action(
    world: &mut World,
    cell: CellNumber,
) -> (Cursor, Option<td_sim::layer::ObjectRef>) {
    let player = world.scenario.player;
    let coord = cell_coord(cell);
    let object = world.cells[usize::from(cell)]
        .is_visible(player)
        .then(|| world.close_object(coord))
        .flatten();
    match world.hover(coord, false) {
        c @ (Cursor::CanMove | Cursor::NoMove | Cursor::CanAttack) => (c, object),
        _ if object.is_some_and(|o| world.selection.contains(&o)) => (Cursor::Normal, None),
        _ => (Cursor::NoMove, object),
    }
}

/// Clicks on the radar: with nothing selected a left click moves the view
/// there and a right click zooms; with something selected a left click
/// sends it there.
///
/// port: RADAR.CPP RadarClass::TacticalClass::Action
#[allow(clippy::too_many_arguments)]
fn radar_input(
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut camera: Single<(&mut Transform, &Projection), With<MapCamera>>,
    map_view: Res<MapView>,
    map_size: Res<crate::map_camera::MapSize>,
    mut sidebar: ResMut<Sidebar>,
    mut game: ResMut<Game>,
    ending: Res<crate::ending::Ending>,
    mut aim: ResMut<crate::flares::FlareAim>,
) {
    let left = mouse.just_pressed(MouseButton::Left);
    let right = mouse.just_pressed(MouseButton::Right);
    if !(left || right)
        || !sidebar.view.active
        || game.world.game_over.is_some()
        || !ending.is_playing()
    {
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let tactical = sidebar.tactical;
    let Some(RadarSpot::Cell(cell)) = sidebar.radar_spot(&game.world, cursor) else {
        return;
    };
    if left && aim.sends_off() {
        game.pending.push(aim.order(cell));
        aim.active = false;
        return;
    }
    if !game.world.selection.is_empty() {
        if left {
            let (action, object) = radar_action(&mut game.world, cell);
            match (action, object) {
                (Cursor::CanAttack, Some(o)) => game.pending.push(Command::Click(o)),
                (Cursor::CanAttack | Cursor::CanMove | Cursor::NoMove, _) => {
                    game.pending.push(Command::Move(cell))
                }
                _ => {}
            }
        }
        return;
    }
    if right {
        sidebar.view.radar.toggle_zoom();
        sidebar.dirty = true;
        return;
    }
    let (lx, ly) = sidebar.view.radar.centre_on(&game.world, &tactical, cell);
    // The view's new top-left, from leptons to the map picture's pixels.
    let picture = map_size.0;
    let (transform, projection) = &mut *camera;
    let Projection::Orthographic(ortho) = &**projection else {
        return;
    };
    let shown = if map_view.0.is_empty() {
        window.size()
    } else {
        map_view.0.size()
    };
    let half = shown * ortho.scale / 2.0;
    let b = game.world.bounds;
    let left_px = lx as f32 * 24.0 / 256.0 - (b.x * 24) as f32;
    let top_px = ly as f32 * 24.0 / 256.0 - (b.y * 24) as f32;
    transform.translation.x = left_px + half.x - picture.x / 2.0;
    transform.translation.y = picture.y / 2.0 - top_px - half.y;
    sidebar.dirty = true;
}

fn draw(
    mut sidebar: ResMut<Sidebar>,
    game: Res<Game>,
    mut images: ResMut<Assets<Image>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut tip: Single<(&mut Sprite, &mut Transform, &mut Visibility), With<Tip>>,
) {
    if !sidebar.dirty || sidebar.size.0 == 0 {
        return;
    }
    sidebar.dirty = false;
    let s = &mut *sidebar;
    if let Some(hd) = &mut s.hd {
        let world = &game.world;
        let art = (&s.art, &game.art);
        let panel = hd.draw(&s.view, art, world, &s.tactical, s.hover);
        show(&mut images, &s.image, panel);
        let note = s.hover.and_then(|hit| hd.tip(&s.view, world, hit));
        let (sprite, transform, visibility) = &mut *tip;
        let Some((note, y)) = note else {
            **visibility = Visibility::Hidden;
            return;
        };
        let size = Vec2::new(note.width as f32, note.height as f32) / s.factor;
        // Beside the panel, and all of it in the window; with the panel put
        // away, under its top.
        let half = window.size() / 2.0;
        let (right, middle) = if s.view.active {
            (s.panel.min.x - 6.0, y as f32 / s.factor)
        } else {
            (s.panel.max.x, s.panel.max.y + 6.0 + size.y / 2.0)
        };
        let middle = middle.clamp(size.y / 2.0, half.y * 2.0 - size.y / 2.0);
        // (On whole pixels, or the letters blur.)
        let whole = |v: f32| (v * s.factor).round() / s.factor;
        let top = whole(middle - size.y / 2.0);
        transform.translation.x = whole(right) - half.x;
        transform.translation.y = half.y - top - size.y / 2.0;
        sprite.custom_size = Some(size);
        show(&mut images, &s.tip, note);
        **visibility = Visibility::Visible;
        return;
    }
    let (w, h) = sidebar.size;
    let mut canvas = Canvas::new(w, h, (0, 0));
    let radar = (&sidebar.radar_art, &game.art, &sidebar.tactical);
    sidebar
        .view
        .draw(&sidebar.art, &game.world, Some(radar), &mut canvas);
    let rgba = game.art.palette.to_rgba(&canvas.pixels, true);
    let Some(mut image) = images.get_mut(&sidebar.image) else {
        return;
    };
    if image.size() != UVec2::new(w as u32, h as u32) {
        *image = blank(w as u32, h as u32);
    }
    image.data = Some(rgba);
}

/// Puts a picture where a sprite shows it.
fn show(images: &mut Assets<Image>, handle: &Handle<Image>, picture: Picture) {
    let (w, h) = (picture.width.max(1) as u32, picture.height.max(1) as u32);
    let Some(mut image) = images.get_mut(handle) else {
        return;
    };
    if image.size() != UVec2::new(w, h) {
        *image = blank(w, h);
    }
    if !picture.rgba.is_empty() {
        image.data = Some(picture.rgba);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_wheel_scrolls_nothing() {
        use MouseScrollUnit::{Line, Pixel};
        let mut left = 0.0;
        assert!((0..100).all(|_| wheel_steps(&mut left, Line, 0.0) == 0));
        assert_eq!(wheel_steps(&mut left, Line, -1.0), -1);
        assert_eq!(wheel_steps(&mut left, Line, 2.0), 2);
        // A touchpad's small moves add up.
        let steps: i32 = (0..12).map(|_| wheel_steps(&mut left, Pixel, -10.0)).sum();
        assert_eq!(steps, -3);
    }
}
