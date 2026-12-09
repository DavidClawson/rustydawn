//! Panning and zooming over the map picture.
//!
//! - Pan: arrow keys or WASD, or drag with the right or middle mouse button.
//! - Zoom: mouse wheel (towards the cursor) or `+`/`-`, in fixed steps so pixels
//!   stay square; `0` returns to 2×.
//! - The view stays over the map; when the window is bigger than the map, the map
//!   is centred.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// Screen pixels per map pixel at each zoom step.
const ZOOMS: [f32; 8] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
const DEFAULT_ZOOM: usize = 3;
/// Keyboard pan speed, in screen pixels per second.
const PAN_SPEED: f32 = 900.0;
/// Pixel-based scroll (touchpads) per zoom step.
const SCROLL_PIXELS_PER_STEP: f32 = 40.0;

pub struct MapCameraPlugin {
    /// The map picture's size in pixels. It is drawn centred on the origin.
    pub map_size: Vec2,
}

impl Plugin for MapCameraPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(MapSize(self.map_size))
            .insert_resource(Zoom(DEFAULT_ZOOM))
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, (zoom, pan, clamp).chain());
    }
}

#[derive(Resource)]
struct MapSize(Vec2);

#[derive(Resource)]
struct Zoom(usize);

fn scale_for(zoom: usize) -> f32 {
    1.0 / ZOOMS[zoom]
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scale: scale_for(DEFAULT_ZOOM),
            ..OrthographicProjection::default_2d()
        }),
    ));
}

fn set_scale(projection: &mut Projection, scale: f32) {
    if let Projection::Orthographic(ortho) = projection {
        ortho.scale = scale;
    }
}

fn zoom(
    scroll: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
    mut zoom: ResMut<Zoom>,
    mut pending: Local<f32>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform, &mut Transform, &mut Projection)>,
) {
    *pending += match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / SCROLL_PIXELS_PER_STEP,
    };
    let mut step: i32 = 0;
    if *pending >= 1.0 {
        step += 1;
        *pending = 0.0;
    } else if *pending <= -1.0 {
        step -= 1;
        *pending = 0.0;
    }
    if keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        step += 1;
    }
    if keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        step -= 1;
    }
    let target = if keys.just_pressed(KeyCode::Digit0) {
        DEFAULT_ZOOM
    } else {
        (zoom.0 as i32 + step).clamp(0, ZOOMS.len() as i32 - 1) as usize
    };
    if target == zoom.0 {
        return;
    }
    let (camera, global, mut transform, mut projection) = camera.into_inner();
    let (old, new) = (scale_for(zoom.0), scale_for(target));
    // Keep the map point under the cursor where it is.
    if let Some(cursor) = window.cursor_position()
        && let Ok(point) = camera.viewport_to_world_2d(global, cursor)
    {
        let centre = zoom_about(point, transform.translation.truncate(), new / old);
        transform.translation = centre.extend(transform.translation.z);
    }
    set_scale(&mut projection, new);
    zoom.0 = target;
}

fn pan(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    zoom: Res<Zoom>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut last_cursor: Local<Option<Vec2>>,
    mut transform: Single<&mut Transform, With<Camera2d>>,
) {
    let scale = scale_for(zoom.0);
    let mut dir = Vec2::ZERO;
    for (keys_for, d) in [
        ([KeyCode::ArrowLeft, KeyCode::KeyA], Vec2::NEG_X),
        ([KeyCode::ArrowRight, KeyCode::KeyD], Vec2::X),
        ([KeyCode::ArrowUp, KeyCode::KeyW], Vec2::Y),
        ([KeyCode::ArrowDown, KeyCode::KeyS], Vec2::NEG_Y),
    ] {
        if keys.any_pressed(keys_for) {
            dir += d;
        }
    }
    let mut delta = dir.normalize_or_zero() * PAN_SPEED * scale * time.delta_secs();

    // Dragging moves the map with the cursor. Screen y points down, world y up.
    let dragging = buttons.any_pressed([MouseButton::Right, MouseButton::Middle]);
    let cursor = window.cursor_position();
    if dragging && let (Some(now), Some(before)) = (cursor, *last_cursor) {
        let moved = now - before;
        delta += Vec2::new(-moved.x, moved.y) * scale;
    }
    *last_cursor = if dragging { cursor } else { None };

    transform.translation += delta.extend(0.0);
}

/// Keeps the view over the map, centres the map when the window is larger than it,
/// and snaps the view's edge to whole screen pixels so the map doesn't shimmer.
fn clamp(
    map: Res<MapSize>,
    zoom: Res<Zoom>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut transform: Single<&mut Transform, With<Camera2d>>,
) {
    let scale = scale_for(zoom.0);
    let half_view = window.size() * scale / 2.0;
    let half_map = map.0 / 2.0;
    let t = &mut transform.translation;
    t.x = view_centre(t.x, half_view.x, half_map.x, scale);
    t.y = view_centre(t.y, half_view.y, half_map.y, scale);
}

/// The new view centre after zooming by `ratio` (new scale over old) so that `point`
/// stays at the same place on screen.
fn zoom_about(point: Vec2, centre: Vec2, ratio: f32) -> Vec2 {
    point - (point - centre) * ratio
}

/// One axis of the view centre: kept so the view stays over a map centred on 0
/// (or centred itself when the view is the larger), with the view's edge on a whole
/// screen pixel (`scale` map units).
fn view_centre(pos: f32, half_view: f32, half_map: f32, scale: f32) -> f32 {
    let pos = if half_view >= half_map {
        0.0
    } else {
        pos.clamp(-half_map + half_view, half_map - half_view)
    };
    let edge = ((pos - half_view) / scale).round() * scale;
    edge + half_view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_stays_over_the_map() {
        // Map 648 wide, view 320 wide at scale 0.5 (a 640-pixel window at 2x).
        assert_eq!(view_centre(1000.0, 160.0, 324.0, 0.5), 164.0);
        assert_eq!(view_centre(-1000.0, 160.0, 324.0, 0.5), -164.0);
        assert_eq!(view_centre(10.0, 160.0, 324.0, 0.5), 10.0);
    }

    #[test]
    fn small_maps_are_centred() {
        assert_eq!(view_centre(55.0, 400.0, 324.0, 0.5), 0.0);
    }

    #[test]
    fn view_edges_land_on_whole_screen_pixels() {
        // At 2x, a screen pixel is half a map pixel.
        let c = view_centre(10.3, 160.25, 324.0, 0.5);
        assert_eq!(((c - 160.25) / 0.5).fract(), 0.0);
    }

    #[test]
    fn zooming_keeps_the_cursor_point_fixed() {
        let (point, centre) = (Vec2::new(100.0, 50.0), Vec2::ZERO);
        // Zooming in 2x moves the centre halfway to the point.
        assert_eq!(zoom_about(point, centre, 0.5), Vec2::new(50.0, 25.0));
        assert_eq!(zoom_about(point, centre, 1.0), centre);
    }
}
