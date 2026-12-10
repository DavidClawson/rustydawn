//! The mouse cursor: the original's animated shapes from `MOUSE.SHP`, drawn
//! over the map in place of the system's pointer, picked by what a click
//! would do there.
//!
//! port: MOUSE.CPP MouseClass::MouseControl, Override_Mouse_Shape and AI
//! (the animation); DISPLAY.CPP DisplayClass::Mouse_Left_Up (the choice)

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorOptions, PrimaryWindow};
use td_formats::shape_block::BlockShape;
use td_sim::click::Cursor;

use crate::ending::Ending;
use crate::live::{Game, MapImage, cursor_world, map_pixel};

/// One cursor: its first frame in `MOUSE.SHP`, how many frames it cycles
/// through, how long each shows (in sixtieths of a second; 0 for a still
/// cursor), and its hotspot.
///
/// port: MOUSE.CPP MouseClass::MouseStruct (without the small radar
/// versions)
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
    };
    Control {
        start,
        count,
        rate,
        hot,
    }
}

/// The cursor frames as images, with their sizes.
#[derive(Resource)]
pub struct CursorFrames(pub Vec<(Handle<Image>, Vec2)>);

/// The cursor shown, its frame, and the time left on the frame.
#[derive(Resource)]
struct Shown {
    cursor: Cursor,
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

impl Plugin for CursorPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let frames = self
            .shapes
            .iter()
            .map(|shape| {
                let image = Image::new(
                    Extent3d {
                        width: shape.width as u32,
                        height: shape.height as u32,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    self.palette.to_rgba(&shape.pixels, true),
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                );
                (
                    images.add(image),
                    Vec2::new(shape.width as f32, shape.height as f32),
                )
            })
            .collect();
        app.insert_resource(CursorFrames(frames))
            .insert_resource(Shown {
                cursor: Cursor::Normal,
                frame: 0,
                left: 0.0,
            })
            .add_systems(Startup, spawn_cursor)
            .add_systems(Update, update_cursor);
    }
}

fn spawn_cursor(mut commands: Commands, frames: Res<CursorFrames>) {
    let (image, _) = frames.0[0].clone();
    commands.spawn((
        Sprite { image, ..default() },
        bevy::sprite::Anchor::TOP_LEFT,
        // Above the map.
        Transform::from_xyz(0.0, 0.0, 10.0),
        Visibility::Hidden,
        CursorSprite,
    ));
}

#[allow(clippy::too_many_arguments)]
fn update_cursor(
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    images: Res<Assets<Image>>,
    map_image: Res<MapImage>,
    frames: Res<CursorFrames>,
    time: Res<Time>,
    mut shown: ResMut<Shown>,
    mut game: ResMut<Game>,
    ending: Res<Ending>,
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
    let size = images
        .get(&map_image.0)
        .map_or(Vec2::ZERO, |i| i.size().as_vec2());
    let world = cursor_world(window, camera, camera_transform);
    let on_map = world.and_then(|w| map_pixel(w, size).map(|p| (w, p)));
    // Off the map (or the window), the system's pointer.
    let Some((world, pixel)) = on_map else {
        options.visible = true;
        *visibility = Visibility::Hidden;
        return;
    };
    options.visible = false;
    *visibility = Visibility::Visible;

    let cursor = match *ending {
        Ending::Playing => game.hover(pixel),
        // The original hides the mouse while the banner is up.
        Ending::Banner { .. } => {
            *visibility = Visibility::Hidden;
            return;
        }
        Ending::Over { .. } | Ending::Replay { .. } => Cursor::Normal,
    };
    if cursor != shown.cursor {
        *shown = Shown {
            cursor,
            frame: 0,
            left: control(cursor).rate as f32 / 60.0,
        };
    } else {
        let c = control(cursor);
        if c.rate > 0 {
            shown.left -= time.delta_secs();
            while shown.left <= 0.0 {
                shown.frame = (shown.frame + 1) % c.count;
                shown.left += c.rate as f32 / 60.0;
            }
        }
    }
    let c = control(shown.cursor);
    let index = (c.start + shown.frame).min(frames.0.len() - 1);
    sprite.image = frames.0[index].0.clone();
    // The hotspot on the point, in map pixels (world units), with y up.
    transform.translation.x = world.x - c.hot.0 as f32;
    transform.translation.y = world.y + c.hot.1 as f32;
}
