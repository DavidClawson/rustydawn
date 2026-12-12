//! The mouse cursor: the original's animated shapes from `MOUSE.SHP`, drawn
//! over the window in place of the system's pointer, picked by what a click
//! would do on the map.
//!
//! port: MOUSE.CPP MouseClass::MouseControl, Override_Mouse_Shape and AI
//! (the animation); DISPLAY.CPP DisplayClass::Mouse_Left_Up (the choice);
//! SCROLL.CPP ScrollClass::AI (the scroll arrows, from `map_camera`)

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorOptions, PrimaryWindow};
use td_formats::shape_block::BlockShape;
use td_sim::click::Cursor;

use crate::ending::Ending;
use crate::live::{Game, cursor_world, map_pixel};
use crate::map_camera::MapSize;
use crate::map_camera::{EdgeScroll, MapCamera, MapView, edge_scroll};
use crate::sidebar::{Sidebar, UI_LAYER, radar_action};
use td_assets::radar::RadarSpot;

/// One cursor: its first frame in `MOUSE.SHP`, how many frames it cycles
/// through, how long each shows (in sixtieths of a second; 0 for a still
/// cursor), and its hotspot.
///
/// port: MOUSE.CPP MouseClass::MouseStruct
struct Control {
    start: usize,
    count: usize,
    rate: u32,
    hot: (i32, i32),
}

/// port: MOUSE.CPP MouseClass::MouseControl (the cursors over the map)
fn control(cursor: Cursor) -> Control {
    let (start, count, rate, hot) = match cursor {
        Cursor::Normal => (0, 1, 0, (0, 0)),
        Cursor::NoMove => (11, 1, 0, (15, 12)),
        Cursor::CanMove => (10, 1, 0, (15, 12)),
        Cursor::Deploy => (53, 9, 4, (15, 12)),
        Cursor::CanSelect => (12, 6, 4, (15, 12)),
        Cursor::CanAttack => (18, 8, 4, (15, 12)),
        Cursor::Repair => (29, 24, 2, (15, 12)),
        Cursor::NoRepair => (126, 1, 0, (15, 12)),
        Cursor::Sell => (62, 24, 2, (15, 12)),
        Cursor::NoSell => (125, 1, 0, (15, 12)),
        Cursor::Enter => (119, 3, 4, (15, 12)),
    };
    Control {
        start,
        count,
        rate,
        hot,
    }
}

/// A scroll arrow, 0 = north clockwise, plain if the map can scroll that
/// way and crossed out if not.
///
/// port: MOUSE.CPP MouseClass::MouseControl (MOUSE_N to MOUSE_NO_NW)
fn scroll_control(facing: u8, can: bool) -> Control {
    const HOT: [(i32, i32); 8] = [
        (15, 0),
        (29, 0),
        (29, 12),
        (29, 23),
        (15, 23),
        (0, 23),
        (0, 13),
        (0, 0),
    ];
    let facing = usize::from(facing & 7);
    Control {
        start: if can { 1 } else { 130 } + facing,
        count: 1,
        rate: 0,
        hot: HOT[facing],
    }
}

/// The small versions of the cursors, shown over the radar (the same
/// cursor where there's no small one).
///
/// port: MOUSE.CPP MouseClass::MouseControl (`SmallFrame`)
fn small_control(cursor: Cursor) -> Control {
    let small = |start, count, rate, hot| Control {
        start,
        count,
        rate,
        hot,
    };
    match cursor {
        Cursor::Normal => small(86, 1, 0, (0, 0)),
        Cursor::NoMove => small(27, 1, 0, (15, 12)),
        Cursor::CanMove => small(26, 1, 0, (15, 12)),
        Cursor::CanAttack => small(140, 8, 4, (15, 12)),
        Cursor::Enter => small(148, 3, 4, (15, 12)),
        Cursor::Deploy
        | Cursor::CanSelect
        | Cursor::Repair
        | Cursor::NoRepair
        | Cursor::Sell
        | Cursor::NoSell => control(cursor),
    }
}

/// What the cursor shows: a click's cursor, a scroll arrow, or over the
/// radar, the radar's own cursor (small unless zoomed in) or a click's
/// small one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Click(Cursor),
    Scroll(u8, bool),
    Radar(bool),
    Small(Cursor),
    /// Aiming a flare or a drone: the air strike cursor where one can go, and the
    /// crossed-out arrow where none can.
    Flare(bool),
}

impl Shape {
    /// port: MOUSE.CPP MouseClass::MouseControl (`MOUSE_RADAR_CURSOR`)
    fn control(self) -> Control {
        match self {
            Shape::Click(cursor) => control(cursor),
            Shape::Scroll(facing, can) => scroll_control(facing, can),
            Shape::Radar(small) => Control {
                start: if small { 151 } else { 87 },
                count: 1,
                rate: 0,
                hot: (0, 0),
            },
            Shape::Small(cursor) => small_control(cursor),
            // port: MOUSE.CPP MouseClass::MouseControl (MOUSE_AIR_STRIKE)
            Shape::Flare(true) => Control {
                start: 88,
                count: 8,
                rate: 2,
                hot: (15, 12),
            },
            Shape::Flare(false) => control(Cursor::NoMove),
        }
    }
}

/// The cursor frames as images, with their sizes.
#[derive(Resource)]
pub struct CursorFrames(pub Vec<(Handle<Image>, Vec2)>);

/// The cursor shown, its frame, and the time left on the frame.
#[derive(Resource)]
struct Shown {
    cursor: Shape,
    frame: usize,
    left: f32,
}

/// The sprite drawn as the cursor.
#[derive(Component)]
struct CursorSprite;

pub struct CursorPlugin {
    pub shapes: Vec<BlockShape>,
    pub palette: td_formats::Palette,
}

/// The cursor shapes, kept to colour again in another theater's palette.
#[derive(Resource)]
pub struct CursorShapes(pub Vec<BlockShape>);

/// Each cursor frame as an image in `palette`, with its size.
pub fn cursor_frames(
    shapes: &[BlockShape],
    palette: &td_formats::Palette,
    images: &mut Assets<Image>,
) -> CursorFrames {
    CursorFrames(
        shapes
            .iter()
            .map(|shape| {
                let image = Image::new(
                    Extent3d {
                        width: shape.width as u32,
                        height: shape.height as u32,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    palette.to_rgba(&shape.pixels, true),
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                );
                (
                    images.add(image),
                    Vec2::new(shape.width as f32, shape.height as f32),
                )
            })
            .collect(),
    )
}

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let frames = cursor_frames(&self.shapes, &self.palette, &mut images);
        app.insert_resource(frames)
            .insert_resource(CursorShapes(self.shapes.clone()))
            .insert_resource(Shown {
                cursor: Shape::Click(Cursor::Normal),
                frame: 0,
                left: 0.0,
            })
            .add_systems(Startup, spawn_cursor)
            .add_systems(Update, update_cursor.after(edge_scroll));
    }
}

fn spawn_cursor(mut commands: Commands, frames: Res<CursorFrames>) {
    let (image, _) = frames.0[0].clone();
    commands.spawn((
        Sprite { image, ..default() },
        bevy::sprite::Anchor::TOP_LEFT,
        // Above the sidebar, drawn by the interface's camera.
        Transform::from_xyz(0.0, 0.0, 10.0),
        RenderLayers::layer(UI_LAYER),
        Visibility::Hidden,
        CursorSprite,
    ));
}

/// Shows the cursor the mouse is: over the map, what a click would do
/// there; at the window's edge, a scroll arrow; elsewhere (and while a
/// building is being put down), the plain arrow. It is drawn at the
/// interface's scale, as the original's was at its screen's.
#[allow(clippy::too_many_arguments)]
fn update_cursor(
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MapCamera>>,
    map_size: Res<MapSize>,
    map_view: Res<MapView>,
    sidebar: Res<Sidebar>,
    frames: Res<CursorFrames>,
    time: Res<Time>,
    mut shown: ResMut<Shown>,
    mut game: ResMut<Game>,
    ending: Res<Ending>,
    scroll: Res<EdgeScroll>,
    flare_aim: Res<crate::flares::FlareAim>,
    keys: Res<ButtonInput<KeyCode>>,
    mut sprite: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<CursorSprite>>,
) {
    let (Ok((window, mut options)), Ok((camera, camera_transform))) =
        (windows.single_mut(), cameras.single())
    else {
        return;
    };
    let Ok((mut sprite, mut transform, mut visibility)) = sprite.single_mut() else {
        return;
    };
    // Outside the window, the system's pointer.
    let Some(mouse) = window.cursor_position() else {
        options.visible = true;
        *visibility = Visibility::Hidden;
        return;
    };
    options.visible = false;
    *visibility = Visibility::Visible;
    let size = map_size.0;
    let pixel = (map_view.over(window) && sidebar.placing.is_none())
        .then(|| cursor_world(window, camera, camera_transform))
        .flatten()
        .and_then(|w| map_pixel(w, size));
    // Over the radar's map.
    let spot = if sidebar.view.active && sidebar.placing.is_none() {
        sidebar.radar_spot(&game.world, mouse)
    } else {
        None
    };
    let cursor = match *ending {
        Ending::Playing => match (scroll.cursor, spot, pixel) {
            (Some((facing, can)), _, _) => Shape::Scroll(facing, can),
            (None, Some(RadarSpot::Cell(_)), _) if flare_aim.sends_off() => {
                Shape::Small(Cursor::CanAttack)
            }
            (None, Some(RadarSpot::Cell(cell)), _) => {
                if game.world.selection.is_empty() {
                    Shape::Radar(!sidebar.view.radar.zoomed)
                } else {
                    Shape::Small(radar_action(&mut game.world, cell).0)
                }
            }
            (None, Some(RadarSpot::Edge), _) => Shape::Click(Cursor::Normal),
            (None, None, Some(pixel)) if flare_aim.active => {
                let cell = crate::flares::cell_at(&game.world, pixel);
                match flare_aim.can_reach(&game.world, cell) {
                    true if flare_aim.sends_off() => Shape::Click(Cursor::CanAttack),
                    can => Shape::Flare(can),
                }
            }
            (None, None, Some(pixel)) => {
                // Ctrl: force fire.
                let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
                Shape::Click(game.hover(pixel, sidebar.view.mode, ctrl))
            }
            (None, None, None) => Shape::Click(Cursor::Normal),
        },
        // The original hides the mouse while the banner is up, and during
        // movies.
        Ending::Banner { .. } | Ending::Movie => {
            *visibility = Visibility::Hidden;
            return;
        }
        Ending::Briefing { .. }
        | Ending::Over { .. }
        | Ending::Replay { .. }
        | Ending::Score
        | Ending::Advance
        | Ending::Front(_)
        | Ending::Finale(_)
        | Ending::Options => Shape::Click(Cursor::Normal),
    };
    if cursor != shown.cursor {
        *shown = Shown {
            cursor,
            frame: 0,
            left: cursor.control().rate as f32 / 60.0,
        };
    } else {
        let c = cursor.control();
        if c.rate > 0 {
            shown.left -= time.delta_secs();
            while shown.left <= 0.0 {
                shown.frame = (shown.frame + 1) % c.count;
                shown.left += c.rate as f32 / 60.0;
            }
        }
    }
    let c = shown.cursor.control();
    let index = (c.start + shown.frame).min(frames.0.len() - 1);
    let (image, frame_size) = frames.0[index].clone();
    sprite.image = image;
    let scale = sidebar.scale;
    sprite.custom_size = Some(frame_size * scale);
    // The hotspot on the mouse; the interface's camera has the window's
    // centre at 0, y up.
    let half = window.size() / 2.0;
    transform.translation.x = mouse.x - half.x - c.hot.0 as f32 * scale;
    transform.translation.y = half.y - mouse.y + c.hot.1 as f32 * scale;
}
