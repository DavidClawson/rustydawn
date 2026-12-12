//! Panning and zooming over the map picture.
//!
//! - Pan: arrow keys or WASD, or drag with the right or middle mouse button.
//! - Edge scroll, as the original: hold the mouse at the window's edge.
//! - Zoom: mouse wheel (towards the cursor) or `+`/`-`, in fixed steps from
//!   0.5× to 4×; `0` returns to 2×. Below 1×, for big screens and small
//!   windows, the map is smoothed as it's shrunk.
//! - F11, or Alt+Enter: fullscreen, where the mouse is kept on the screen as it was in 1995
//!   so the edges are easy to hold.
//! - The view stays over the map; when the window is bigger than the map, the map
//!   is centred.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraUpdateSystems, ClearColorConfig};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// Screen pixels per map pixel at each zoom step.
const ZOOMS: [f32; 7] = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0];
const DEFAULT_ZOOM: usize = 4;
/// Keyboard pan speed, in screen pixels per second.
const PAN_SPEED: f32 = 900.0;
/// Pixel-based scroll (touchpads) per zoom step.
pub(crate) const SCROLL_PIXELS_PER_STEP: f32 = 40.0;

pub struct MapCameraPlugin {
    /// The map picture's size in pixels. It is drawn centred on the origin.
    pub map_size: Vec2,
    /// The zoom to start at, in screen pixels per map pixel (the nearest
    /// step is taken); 2× without one.
    pub zoom: Option<f32>,
}

impl Plugin for MapCameraPlugin {
    fn build(&self, app: &mut App) {
        let start = self.zoom.map_or(DEFAULT_ZOOM, nearest_zoom);
        app.insert_resource(MapSize(self.map_size))
            .insert_resource(Zoom(start))
            .init_resource::<MapView>()
            .add_systems(Startup, spawn_camera)
            .init_resource::<EdgeScroll>()
            .add_systems(PostUpdate, marks_camera.before(CameraUpdateSystems))
            .add_systems(Update, (fullscreen, zoom, pan, edge_scroll, clamp).chain());
    }
}

#[derive(Resource)]
pub(crate) struct MapSize(pub(crate) Vec2);

/// The camera that shows the map.
#[derive(Component)]
pub(crate) struct MapCamera;

/// The layer of what's marked on the map: selections' boxes, health bars and
/// pips, and where a building would go.
pub(crate) const MARKS_LAYER: usize = 2;

/// At night, the camera that shows the marks, over the map and looking where
/// its camera does, so that the dark (see [`crate::lighting`]) leaves them
/// alone. In daylight the map's own camera shows them, each in its place
/// among the rest, as the original did.
#[derive(Component)]
struct MarksCamera;

/// The part of the window the map shows in (logical pixels), beside and
/// under the sidebar and tabs, empty until laid out; and the part of that
/// the interface lies over (the Remastered sidebar's top, when put away).
#[derive(Resource, Default, Clone, Copy)]
pub(crate) struct MapView(pub(crate) Rect, pub(crate) Rect);

impl MapView {
    /// Whether the mouse is over the map.
    pub(crate) fn over(&self, window: &Window) -> bool {
        window
            .cursor_position()
            .is_some_and(|c| self.0.is_empty() || (self.0.contains(c) && !self.1.contains(c)))
    }

    /// The view's size, or the window's before it is laid out.
    fn size_in(&self, window: &Window) -> Vec2 {
        if self.0.is_empty() {
            window.size()
        } else {
            self.0.size()
        }
    }
}

#[derive(Resource)]
pub(crate) struct Zoom(usize);

impl Zoom {
    /// Screen pixels per map pixel.
    pub(crate) fn factor(&self) -> f32 {
        ZOOMS[self.0]
    }
}

/// The zoom step nearest `factor` screen pixels per map pixel.
fn nearest_zoom(factor: f32) -> usize {
    (0..ZOOMS.len())
        .min_by(|&a, &b| {
            let d = |i: usize| (ZOOMS[i] - factor).abs();
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(DEFAULT_ZOOM)
}

/// Screen pixels per map pixel now.
fn zoom_factor(zoom: usize) -> f32 {
    ZOOMS[zoom]
}

fn scale_for(zoom: usize) -> f32 {
    1.0 / ZOOMS[zoom]
}

fn spawn_camera(mut commands: Commands, zoom: Res<Zoom>) {
    let projection = Projection::Orthographic(OrthographicProjection {
        scale: scale_for(zoom.0),
        ..OrthographicProjection::default_2d()
    });
    commands.spawn((
        Camera2d,
        MapCamera,
        projection.clone(),
        RenderLayers::from_layers(&[0, MARKS_LAYER]),
        children![(
            Camera2d,
            Camera {
                order: 1,
                clear_color: ClearColorConfig::None,
                is_active: false,
                ..default()
            },
            MarksCamera,
            projection,
            RenderLayers::layer(MARKS_LAYER),
        )],
    ));
}

/// The map's camera, as `marks_camera` sees it.
type MapCameraParts = (
    &'static Camera,
    &'static Projection,
    &'static mut RenderLayers,
    Has<crate::lighting::NightLight>,
);

/// Gives the marks to their own camera at night, and keeps it with the
/// map's.
fn marks_camera(
    map: Single<MapCameraParts, (With<MapCamera>, Without<MarksCamera>)>,
    marks: Single<(&mut Camera, &mut Projection), With<MarksCamera>>,
) {
    let (map, map_projection, mut layers, is_night) = map.into_inner();
    let (mut camera, mut projection) = marks.into_inner();
    if camera.is_active != is_night {
        camera.is_active = is_night;
        *layers = if is_night {
            RenderLayers::layer(0)
        } else {
            RenderLayers::from_layers(&[0, MARKS_LAYER])
        };
    }
    if is_night {
        camera.viewport = map.viewport.clone();
        *projection = map_projection.clone();
    }
}

pub(crate) fn set_scale(projection: &mut Projection, scale: f32) {
    if let Projection::Orthographic(ortho) = projection {
        ortho.scale = scale;
    }
}

#[allow(clippy::too_many_arguments)]
fn zoom(
    scroll: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
    mut zoom: ResMut<Zoom>,
    mut pending: Local<f32>,
    window: Single<&Window, With<PrimaryWindow>>,
    map_view: Res<MapView>,
    camera: Single<(&Camera, &GlobalTransform, &mut Transform, &mut Projection), With<MapCamera>>,
    editor: Option<Res<crate::editor::Editor>>,
) {
    let typing = editor.is_some_and(|e| e.is_typing());
    // The wheel zooms over the map (over the sidebar it scrolls a strip).
    if map_view.over(&window) {
        *pending += match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / SCROLL_PIXELS_PER_STEP,
        };
    }
    let mut step: i32 = 0;
    if *pending >= 1.0 {
        step += 1;
        *pending = 0.0;
    } else if *pending <= -1.0 {
        step -= 1;
        *pending = 0.0;
    }
    if !typing && keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        step += 1;
    }
    if !typing && keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        step -= 1;
    }
    let target = if !typing && keys.just_pressed(KeyCode::Digit0) {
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

#[allow(clippy::too_many_arguments)]
fn pan(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    zoom: Res<Zoom>,
    window: Single<&Window, With<PrimaryWindow>>,
    map_view: Res<MapView>,
    mut last_cursor: Local<Option<Vec2>>,
    mut on_map: Local<bool>,
    mut transform: Single<&mut Transform, With<MapCamera>>,
    editor: Option<Res<crate::editor::Editor>>,
) {
    // In the map editor, Ctrl and a letter is a command (Ctrl+S saves), and
    // letters may be for what's being typed.
    let command = editor.is_some_and(|e| e.is_typing() || control_held(&keys));
    let scale = scale_for(zoom.0);
    let mut dir = Vec2::ZERO;
    for (keys_for, d) in [
        ([KeyCode::ArrowLeft, KeyCode::KeyA], Vec2::NEG_X),
        ([KeyCode::ArrowRight, KeyCode::KeyD], Vec2::X),
        ([KeyCode::ArrowUp, KeyCode::KeyW], Vec2::Y),
        ([KeyCode::ArrowDown, KeyCode::KeyS], Vec2::NEG_Y),
    ] {
        if !command && keys.any_pressed(keys_for) {
            dir += d;
        }
    }
    let mut delta = dir.normalize_or_zero() * PAN_SPEED * scale * time.delta_secs();

    // Dragging moves the map with the cursor, if it started over the map.
    // Screen y points down, world y up.
    let held = [MouseButton::Right, MouseButton::Middle];
    if buttons.any_just_pressed(held) {
        *on_map = map_view.over(&window);
    }
    let dragging = *on_map && buttons.any_pressed(held);
    let cursor = window.cursor_position();
    if dragging && let (Some(now), Some(before)) = (cursor, *last_cursor) {
        let moved = now - before;
        delta += Vec2::new(-moved.x, moved.y) * scale;
    }
    *last_cursor = if dragging { cursor } else { None };

    transform.translation += delta.extend(0.0);
}

/// How wide the scrolling edge is, in screen pixels. The original's was the
/// screen's last pixel, which a mouse can't overshoot; a window's can.
const EDGE: f32 = 16.0;

/// Whether Ctrl is held; on a Mac, or Cmd.
pub(crate) fn control_held(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
        || cfg!(target_os = "macos") && keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight])
}

/// F11, or Alt and Enter (a Mac keeps F11 for itself), switches between a
/// window and fullscreen. In fullscreen the mouse is kept on the screen, where
/// the system can (a Mac can't).
fn fullscreen(
    keys: Res<ButtonInput<KeyCode>>,
    window: Single<(&mut Window, &mut bevy::window::CursorOptions), With<PrimaryWindow>>,
) {
    use bevy::window::{CursorGrabMode, MonitorSelection, WindowMode};
    let alt_enter = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
        && keys.just_pressed(KeyCode::Enter);
    if !keys.just_pressed(KeyCode::F11) && !alt_enter {
        return;
    }
    let (mut window, mut cursor) = window.into_inner();
    if window.mode == WindowMode::Windowed {
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
        cursor.grab_mode = CursorGrabMode::Confined;
    } else {
        window.mode = WindowMode::Windowed;
        cursor.grab_mode = CursorGrabMode::None;
    }
}

/// How often the edge scroll runs. The original runs it on every pass of its
/// main loop, as fast as the PC allowed; this is the rate of the timer it
/// counts its inertia in.
const SCROLL_HZ: f32 = 60.0;
/// The scroll speeds, in leptons a step, slowest last.
///
/// port: SCROLL.CPP ScrollClass::AI _rate
const RATES: [u16; 9] = [
    0x01C0, 0x0180, 0x0140, 0x0100, 0x00C0, 0x0080, 0x0040, 0x0020, 0x0010,
];
/// Leptons in a map pixel's width (a cell is 256 leptons and 24 pixels).
const LEPTONS_PER_PIXEL: f32 = 256.0 / 24.0;

/// The edge scroll's state, and the cursor it asks for: one of the eight
/// scroll arrows (0 = north, clockwise), plain or crossed out when the map
/// can't scroll that way.
#[derive(Resource, Default)]
pub(crate) struct EdgeScroll {
    inertia: i32,
    direction: u8,
    due: f32,
    pub(crate) cursor: Option<(u8, bool)>,
}

/// Scrolls the map while the mouse is at the edge of the window, speeding up
/// the longer it stays and coasting to a stop when it leaves.
///
/// Not ported: the options for free (not eight-way) scrolling and for no
/// auto-scroll (scrolling only with the left button down), and the special
/// no-scroll corners. The original scrolls only at the screen's very edge;
/// here the edge is `EDGE` pixels wide.
///
/// port: SCROLL.CPP ScrollClass::AI
#[allow(clippy::too_many_arguments)]
pub(crate) fn edge_scroll(
    map: Res<MapSize>,
    zoom: Res<Zoom>,
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    drag: Res<crate::live::Drag>,
    ending: Res<crate::ending::Ending>,
    prefs: Res<crate::prefs::Prefs>,
    window: Single<&Window, With<PrimaryWindow>>,
    map_view: Res<MapView>,
    mut scroll: ResMut<EdgeScroll>,
    mut transform: Single<&mut Transform, With<MapCamera>>,
) {
    let playing = matches!(*ending, crate::ending::Ending::Playing);
    let factor = zoom_factor(zoom.0);
    // The window in map pixels, as the original's screen.
    let size = (window.size() / factor).floor();
    let band = drag.is_band(1.0 / factor);
    let screen = window.size();
    let edge = window
        .cursor_position()
        .filter(|c| {
            playing
                && !band
                && (c.x < EDGE || c.y < EDGE || c.x >= screen.x - EDGE || c.y >= screen.y - EDGE)
        })
        // Where on the original's screen, in map pixels.
        .map(|c| (c / factor).floor());
    if edge.is_none() {
        scroll.cursor = None;
    }
    scroll.due += time.delta_secs();
    let mut steps = 0;
    while scroll.due >= 1.0 / SCROLL_HZ {
        scroll.due -= 1.0 / SCROLL_HZ;
        steps += 1;
    }
    // After a stall, don't race to catch up.
    steps = steps.min(4);
    // No scrolling while the ending shows or a rubber band is out.
    if !playing || band {
        return;
    }
    let view = map_view.size_in(&window) / factor;
    for _ in 0..steps {
        let mut tactical = Tactical::of(transform.translation.truncate(), view, map.0);
        if scroll.inertia > 0 || edge.is_some() {
            if let Some(p) = edge {
                scroll.direction = scroll_direction(p, size);
            }
            let control = td_sim::dir::dir_facing(scroll.direction);
            // The fastest is the scroll rate option's, plus 1.
            let fastest = i32::from(prefs.settings.scroll_rate) + 1;
            let mut rate = 8 - scroll.inertia;
            if rate < fastest {
                rate = fastest;
                scroll.inertia = 8 - rate;
            }
            // The right button held slows it.
            if buttons.pressed(MouseButton::Right) {
                rate = (rate + 1).clamp(4, RATES.len() as i32 - 1);
            }
            // Eight-way scrolling.
            let direction = td_sim::dir::facing_dir(control);
            let distance = RATES[rate as usize];
            if tactical.scroll(direction, distance / 2).is_none() {
                if edge.is_some() {
                    scroll.cursor = Some((control, false));
                }
            } else {
                if edge.is_some() {
                    scroll.cursor = Some((control, true));
                }
                if let Some(moved) = tactical.scroll(direction, distance) {
                    tactical = moved;
                    transform.translation =
                        tactical.centre(view, map.0).extend(transform.translation.z);
                }
                if edge.is_some() {
                    scroll.inertia += 1;
                }
            }
        }
        if edge.is_none() {
            scroll.inertia = (scroll.inertia - 1).max(0);
        }
    }
}

/// Which way to scroll for the mouse at `p` on the edge of a screen `size`
/// map pixels: the direction from the screen's centre, with the corners
/// pulled towards the sides so the straight directions win.
///
/// port: SCROLL.CPP ScrollClass::AI
fn scroll_direction(p: Vec2, size: Vec2) -> u8 {
    let (w, h) = (size.x as i32, size.y as i32);
    let (x, y) = (p.x as i32, p.y as i32);
    let mut altx = x;
    if altx < 50 {
        altx -= (50 - altx) * 2;
    }
    altx = altx.max(0);
    if altx > w - 50 {
        altx += (altx - (w - 50)) * 2;
    }
    altx = altx.min(w);
    if altx > 50 && altx < w - 50 {
        altx += (w / 2 - altx) / 2;
    }
    let mut alty = y;
    if alty < 50 {
        alty -= 50 - alty;
    }
    alty = alty.max(0);
    if alty > h - 50 {
        alty += alty - (h - 50);
    }
    alty = alty.min(h);
    td_sim::coord::desired_facing256(w / 2, h / 2, altx, alty)
}

/// The view's top left corner, in leptons from the map's, and its size and
/// the map's in leptons: the original's TacticalCoord, TacLeptonWidth and
/// so on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tactical {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    map_width: i32,
    map_height: i32,
}

impl Tactical {
    /// The view centred at `centre` in world space (the map centred on the
    /// origin, y up), `view` map pixels in size.
    fn of(centre: Vec2, view: Vec2, map: Vec2) -> Tactical {
        let leptons = |v: f32| (v * LEPTONS_PER_PIXEL).round() as i32;
        Tactical {
            x: leptons(centre.x - view.x / 2.0 + map.x / 2.0),
            y: leptons(map.y / 2.0 - (centre.y + view.y / 2.0)),
            width: leptons(view.x),
            height: leptons(view.y),
            map_width: leptons(map.x),
            map_height: leptons(map.y),
        }
    }

    /// The view's centre in world space.
    fn centre(&self, view: Vec2, map: Vec2) -> Vec2 {
        let pixels = |v: i32| v as f32 / LEPTONS_PER_PIXEL;
        Vec2::new(
            pixels(self.x) + view.x / 2.0 - map.x / 2.0,
            map.y / 2.0 - pixels(self.y) - view.y / 2.0,
        )
    }

    /// The view moved `distance` leptons in direction `facing`, kept over
    /// the map, or `None` if it can't move. At an edge, a diagonal turns
    /// along it.
    ///
    /// port: DISPLAY.CPP DisplayClass::Scroll_Map
    fn scroll(&self, mut facing: u8, distance: u16) -> Option<Tactical> {
        use td_sim::dir::{DIR_E, DIR_N, DIR_S, DIR_W, dir_facing};
        if distance == 0 {
            return None;
        }
        let crude = dir_facing(facing);
        let (n, ne, e, se, s, sw, w, nw) = (0, 1, 2, 3, 4, 5, 6, 7);
        if self.x <= 0 && crude != w {
            if crude == sw {
                facing = DIR_S;
            }
            if crude == nw {
                facing = DIR_N;
            }
        }
        if self.y <= 0 && crude != n {
            if crude == nw {
                facing = DIR_W;
            }
            if crude == ne {
                facing = DIR_E;
            }
        }
        if self.x + self.width >= self.map_width && crude != e {
            if crude == ne {
                facing = DIR_N;
            }
            if crude == se {
                facing = DIR_S;
            }
        }
        if self.y + self.height >= self.map_height && crude != s {
            if crude == se {
                facing = DIR_E;
            }
            if crude == sw {
                facing = DIR_W;
            }
        }
        let (x, y) = td_sim::coord::move_point(self.x as i16, self.y as i16, facing, distance);
        // Confine_Rect, then no further up or left than the map's corner. A
        // view bigger than the map doesn't move that way.
        let confine = |v: i32, old: i32, size: i32, map: i32| {
            if size >= map {
                old
            } else {
                v.min(map - size).max(0)
            }
        };
        let moved = Tactical {
            x: confine(i32::from(x), self.x, self.width, self.map_width),
            y: confine(i32::from(y), self.y, self.height, self.map_height),
            ..*self
        };
        (moved != *self).then_some(moved)
    }
}

/// Keeps the view over the map, centres the map when the window is larger than it,
/// and snaps the view's edge to whole screen pixels so the map doesn't shimmer.
pub(crate) fn clamp(
    map: Res<MapSize>,
    zoom: Res<Zoom>,
    window: Single<&Window, With<PrimaryWindow>>,
    map_view: Res<MapView>,
    camera: Single<(&mut Transform, &Projection), With<MapCamera>>,
) {
    let (mut transform, projection) = camera.into_inner();
    // (A recording zooms in between the steps.)
    let scale = match projection {
        Projection::Orthographic(ortho) => ortho.scale,
        _ => scale_for(zoom.0),
    };
    let half_view = map_view.size_in(&window) * scale / 2.0;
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
    fn edges_scroll_their_way() {
        let size = Vec2::new(640.0, 400.0);
        let way = |x, y| td_sim::dir::dir_facing(scroll_direction(Vec2::new(x, y), size));
        assert_eq!(way(320.0, 0.0), 0);
        assert_eq!(way(639.0, 200.0), 2);
        assert_eq!(way(320.0, 399.0), 4);
        assert_eq!(way(0.0, 200.0), 6);
        // The corners go diagonally, but only close in.
        assert_eq!(way(0.0, 0.0), 7);
        assert_eq!(way(639.0, 399.0), 3);
        assert_eq!(way(200.0, 0.0), 0);
    }

    #[test]
    fn diagonals_slide_along_an_edge() {
        let map = Vec2::new(648.0, 552.0);
        let view = Vec2::new(240.0, 160.0);
        // At the top left corner, north-west can't go, and south-west slides
        // south.
        let corner = Tactical::of(Vec2::new(-204.0, 196.0), view, map);
        assert_eq!((corner.x, corner.y), (0, 0));
        assert_eq!(corner.scroll(224, 0x80), None);
        let moved = corner.scroll(160, 0x80).unwrap();
        // (The original's tables make 0x80 leptons south 126.)
        assert_eq!((moved.x, moved.y), (0, 126));
        // It stops at the far edge.
        let far = Tactical {
            x: corner.map_width - corner.width - 5,
            ..corner
        };
        assert_eq!(
            far.scroll(64, 0x80).unwrap().x,
            corner.map_width - corner.width
        );
        // Back to the same place on screen.
        let back = Tactical::of(moved.centre(view, map), view, map);
        assert_eq!(back, moved);
    }

    #[test]
    fn a_kept_zoom_takes_the_nearest_step() {
        assert_eq!(ZOOMS[nearest_zoom(0.75)], 0.75);
        assert_eq!(ZOOMS[nearest_zoom(2.2)], 2.0);
        assert_eq!(ZOOMS[nearest_zoom(0.1)], 0.5);
        assert_eq!(ZOOMS[nearest_zoom(9.0)], 4.0);
    }

    #[test]
    fn zooming_keeps_the_cursor_point_fixed() {
        let (point, centre) = (Vec2::new(100.0, 50.0), Vec2::ZERO);
        // Zooming in 2x moves the centre halfway to the point.
        assert_eq!(zoom_about(point, centre, 0.5), Vec2::new(50.0, 25.0));
        assert_eq!(zoom_about(point, centre, 1.0), centre);
    }
}
