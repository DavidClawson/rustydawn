//! Flares, an extra for night battles (see td-sim's `flare`): aiming them,
//! and drawing them in the sky. Their light is `lighting`'s.
//!
//! A flare is drawn as a sputtering point of light trailing smoke on the
//! wind; there's no art for it in the original.
//!
//! With night lighting on and a Humvee or buggy selected, `F` starts
//! aiming: a faint circle shows each one's reach (red while it reloads),
//! and the air strike cursor shows where a flare can go. A left click sends
//! the nearest ready one's flare there (Shift+click to keep aiming); a
//! right click, Escape or `F` again stops.
//!
//! A drone team's drone is aimed the same way, day or night (see td-sim's
//! `drone`). With both kinds selected, `F` goes from the drone to the flare.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use td_assets::scenario_map::CELL_PIXELS;
use td_sim::command::Command;
use td_sim::coord::{coord_x, coord_y, move_delta};
use td_sim::flare::{FLARE_APEX, FLARE_HANG, FLARE_RANGE, FLARE_RELOAD, FLARE_RISE, Flare};
use td_sim::layer::ObjectRef;
use td_sim::map::CellNumber;
use td_sim::world::World;

use crate::ending::Ending;
use crate::lighting::{Lighting, LightingSettings};
use crate::live::{Game, LiveSet, cursor_world, map_pixel};
use crate::map_camera::{MapCamera, MapSize, MapView};
use crate::render::world_at;
use crate::sidebar::Sidebar;

/// Aiming a flare, or a drone.
#[derive(Resource, Default)]
pub struct FlareAim {
    pub active: bool,
    /// It's a drone.
    pub drone: bool,
}

impl FlareAim {
    /// Whether one of the selected can send what's being aimed to the cell.
    pub fn can_reach(&self, world: &World, cell: CellNumber) -> bool {
        if self.drone {
            world.drone_sender(cell).is_some()
        } else {
            world.flare_launcher(cell).is_some()
        }
    }
}

pub struct FlaresPlugin;

impl Plugin for FlaresPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FlareAim>()
            .add_systems(Startup, make_glow)
            .add_systems(
                Update,
                (aim, draw_reach, draw_flares).chain().after(LiveSet),
            );
    }
}

/// Map pixels a lepton.
const PIXELS: f32 = CELL_PIXELS as f32 / 256.0;

/// A flare's colour: a magnesium white, a little warm.
pub const FLARE_COLOUR: Vec3 = Vec3::new(1.0, 0.94, 0.84);

/// The round spots drawn for a burning flare (a hot core in a soft
/// glow) and for a puff of its smoke (soft all through).
#[derive(Resource)]
struct Glow {
    flare: Handle<Image>,
    smoke: Handle<Image>,
}

fn make_glow(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let flare = spot(|r| ((1.0 - r).max(0.0).powf(1.6) + (1.0 - r * 3.0).max(0.0)).min(1.0));
    let smoke = spot(|r| (-r * r * 4.0).exp() * (1.0 - r).max(0.0));
    commands.insert_resource(Glow {
        flare: images.add(flare),
        smoke: images.add(smoke),
    });
}

/// A white spot whose opacity at `r` (0 at the middle, 1 at the edge) is
/// `alpha(r)`.
fn spot(alpha: impl Fn(f32) -> f32) -> Image {
    const SIZE: u32 = 32;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / SIZE as f32 * 2.0 - Vec2::ONE;
            let a = alpha(d.length()).clamp(0.0, 1.0);
            pixels.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// The player's selected units that carry flares.
fn launchers(world: &World) -> impl Iterator<Item = ObjectRef> + '_ {
    let player = world.scenario.player;
    world
        .selection
        .iter()
        .copied()
        .filter(move |&o| world.can_flare(o) && world.owner_of(o) == Some(player))
}

/// The player's selected drone teams.
fn drone_teams(world: &World) -> impl Iterator<Item = ObjectRef> + '_ {
    let player = world.scenario.player;
    world
        .selection
        .iter()
        .copied()
        .filter(move |&o| world.is_drone_team(o) && world.owner_of(o) == Some(player))
}

/// The cell under the cursor, if it is over the map.
pub(crate) fn cell_at(world: &World, pixel: Vec2) -> CellNumber {
    let x = world.bounds.x + (pixel.x as i32) / CELL_PIXELS as i32;
    let y = world.bounds.y + (pixel.y as i32) / CELL_PIXELS as i32;
    (y * 64 + x) as CellNumber
}

/// Starts, stops and fires: see the module's notes. It runs after the
/// map's clicks, which leave the mouse alone while aiming.
#[allow(clippy::too_many_arguments)]
fn aim(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MapCamera>>,
    map_view: Res<MapView>,
    map_size: Res<MapSize>,
    sidebar: Res<Sidebar>,
    lighting: Res<LightingSettings>,
    ending: Res<Ending>,
    mut aim: ResMut<FlareAim>,
    mut game: ResMut<Game>,
) {
    let playing = ending.is_playing() && game.world.game_over.is_none();
    let night = lighting.mode != Lighting::Off || game.world.rules.is_night();
    let flares = playing && night && launchers(&game.world).next().is_some();
    let drones = playing && drone_teams(&game.world).next().is_some();
    if !flares && !drones {
        aim.active = false;
        if playing && keys.just_pressed(KeyCode::KeyF) && !night {
            info!("flares are for the night: press L first");
        }
        return;
    }
    if aim.active && !(if aim.drone { drones } else { flares }) {
        aim.active = false;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        *aim = match (aim.active, aim.drone) {
            (false, _) => FlareAim {
                active: true,
                drone: drones,
            },
            (true, true) => FlareAim {
                active: flares,
                drone: false,
            },
            (true, false) => FlareAim::default(),
        };
        return;
    }
    if !aim.active {
        return;
    }
    if mouse.just_pressed(MouseButton::Right) {
        aim.active = false;
        return;
    }
    if !mouse.just_pressed(MouseButton::Left)
        || !map_view.over(&window)
        || sidebar.placing.is_some()
    {
        return;
    }
    let (camera, transform) = *camera;
    let Some(pixel) =
        cursor_world(&window, camera, transform).and_then(|w| map_pixel(w, map_size.0))
    else {
        return;
    };
    let cell = cell_at(&game.world, pixel);
    if aim.can_reach(&game.world, cell) {
        game.pending.push(if aim.drone {
            Command::Drone(cell)
        } else {
            Command::Flare(cell)
        });
        if !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            aim.active = false;
        }
    }
}

/// While aiming, a faint circle round each launcher: how far its flare
/// reaches, white when ready, red while it reloads, with a small clock on
/// the unit showing how far it has reloaded. A drone team's the same; and
/// with a drone selected, the circle it can't leave.
fn draw_reach(aim: Res<FlareAim>, game: Res<Game>, map_size: Res<MapSize>, mut gizmos: Gizmos) {
    let world = &game.world;
    let mut circles = Vec::new();
    if aim.active && aim.drone {
        circles.extend(drone_teams(world).map(|o| {
            let left = match o {
                ObjectRef::Infantry(i) => world.infantry[i].pilot.ready,
                _ => 0,
            };
            (o, td_sim::drone::REACH, left, td_sim::drone::REBUILD)
        }));
    } else if aim.active {
        circles.extend(launchers(world).map(|o| {
            let left = world.frame + world.flare_reload_left(o);
            (o, FLARE_RANGE, left, FLARE_RELOAD)
        }));
    } else {
        circles.extend(world.selection.iter().filter_map(|&o| match o {
            ObjectRef::Aircraft(i) => {
                let team = ObjectRef::Infantry(world.team_of_drone(i)?);
                Some((team, td_sim::drone::REACH, 0, 1))
            }
            _ => None,
        }));
    }
    for (object, range, ready, reload) in circles {
        let radius = range as f32 * PIXELS;
        let coord = world.center_coord_of(object);
        let pixel = Vec2::new(
            f32::from(coord_x(coord)) * PIXELS,
            f32::from(coord_y(coord)) * PIXELS,
        );
        let at = Isometry2d::from_translation(world_at(pixel, &world.bounds, map_size.0));
        let left = ready.saturating_sub(world.frame);
        if left == 0 {
            gizmos
                .circle_2d(at, radius, Color::srgba(1.0, 1.0, 1.0, 0.55))
                .resolution(96);
        } else {
            gizmos
                .circle_2d(at, radius, Color::srgba(1.0, 0.3, 0.25, 0.35))
                .resolution(96);
            // How far it has reloaded, as a small clock round the unit
            // filling clockwise from the top, like the sidebar's.
            let done = 1.0 - left as f32 / reload as f32;
            let angle = std::f32::consts::TAU * done;
            let ring = 14.0;
            gizmos
                .circle_2d(at, ring, Color::srgba(0.5, 0.5, 0.5, 0.5))
                .resolution(32);
            // An arc runs anticlockwise from the top: start it `angle`
            // round, to end at the top.
            let arc = Isometry2d::new(at.translation, Rot2::radians(-angle));
            gizmos
                .arc_2d(arc, angle, ring, Color::srgba(1.0, 1.0, 1.0, 0.9))
                .resolution(32);
        }
    }
}

/// Where a flare is, `fraction` of a tick on from its last: over the
/// ground (x, y in leptons) and how high (leptons). It climbs out along the
/// line to its spot, slowing, then hangs there, sinking steadily as the
/// wind carries it.
pub(crate) fn flare_position(flare: &Flare, fraction: f32) -> (f32, f32, f32) {
    let t = flare.age as f32 + fraction;
    let (fx, fy) = (
        f32::from(coord_x(flare.from)),
        f32::from(coord_y(flare.from)),
    );
    let (tx, ty) = (f32::from(coord_x(flare.to)), f32::from(coord_y(flare.to)));
    let rise = FLARE_RISE as f32;
    if t < rise {
        let k = t / rise;
        let ease = 1.0 - (1.0 - k) * (1.0 - k);
        return (
            fx + (tx - fx) * ease,
            fy + (ty - fy) * ease,
            FLARE_APEX as f32 * ease,
        );
    }
    (
        tx + flare.drift.0 as f32 / 16.0,
        ty + flare.drift.1 as f32 / 16.0,
        FLARE_APEX as f32 * (1.0 - flare_sunk(flare, fraction)),
    )
}

/// How far through its hang a flare is, 0 at the pop to 1 as it lands.
pub(crate) fn flare_sunk(flare: &Flare, fraction: f32) -> f32 {
    ((flare.age as f32 + fraction - FLARE_RISE as f32) / FLARE_HANG as f32).clamp(0.0, 1.0)
}

/// A flare in the sky: where it is drawn (world units), and the ground
/// under it.
pub(crate) fn flare_points(
    flare: &Flare,
    world: &World,
    size: Vec2,
    fraction: f32,
) -> (Vec2, Vec2) {
    let (x, y, h) = flare_position(flare, fraction);
    let ground = Vec2::new(x, y) * PIXELS;
    let sky = ground - Vec2::new(0.0, h * PIXELS);
    (
        world_at(sky, &world.bounds, size),
        world_at(ground, &world.bounds, size),
    )
}

/// How far into this tick the picture is, for smooth movement.
pub(crate) fn tick_fraction(game: &Game, ending: &Ending, fixed: &Time<Fixed>) -> f32 {
    let running = ending.is_playing() && !game.paused && game.world.game_over.is_none();
    if running {
        fixed.overstep_fraction().clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The flare sprites.
#[derive(Component)]
struct FlareSprite;

/// A cheap hash to 0..1, for the sputter and the puffs' wobble.
fn noise(n: f32) -> f32 {
    (n.sin() * 43_758.547).fract().abs()
}

/// Draws each flare: a sputtering point of light, and the smoke it leaves,
/// which hangs above it as it sinks and drifts downwind a little faster
/// than the flare does, spreading and thinning as it goes.
#[allow(clippy::too_many_arguments)]
fn draw_flares(
    mut commands: Commands,
    game: Res<Game>,
    ending: Res<Ending>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    map_size: Res<MapSize>,
    glow: Option<Res<Glow>>,
    old: Query<Entity, With<FlareSprite>>,
) {
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let Some(glow) = glow else {
        return;
    };
    let world = &game.world;
    let fraction = tick_fraction(&game, &ending, &fixed);
    let seconds = time.elapsed_secs_wrapped();
    // The wind, in world units (y up) a tick, beyond the flare's own drift.
    let (wx, wy) = move_delta(world.wind(), 256);
    let shear = Vec2::new(f32::from(wx), -f32::from(wy)) / 256.0 * 0.45;
    let sprite = |image: &Handle<Image>, at: Vec2, z: f32, size: f32, colour: Color| {
        (
            Sprite {
                image: image.clone(),
                color: colour,
                custom_size: Some(Vec2::splat(size)),
                ..default()
            },
            Transform::from_translation(at.extend(z)),
            FlareSprite,
        )
    };
    for (n, flare) in world.flares.iter().enumerate() {
        let (sky, _) = flare_points(flare, world, map_size.0, fraction);
        let age = flare.age as f32 + fraction;
        // Smoke: puffs along the last six seconds of its path, close
        // enough to run together (closer while it climbs fast), oldest
        // (largest, faintest) first, so newer ones lie over them. Each
        // puff's wobble comes from when it was left, so it holds still.
        const SMOKE_TICKS: f32 = 90.0;
        let mut puffs = Vec::new();
        let mut back = 0.25;
        while back <= SMOKE_TICKS && back <= age {
            let then = age - back;
            let past = Flare {
                age: then.floor() as u32,
                ..*flare
            };
            // Where the flare was then, at its height then but carried on
            // since by the wind as far as the flare has been (`past` keeps
            // today's drift), and a little further: the smoke runs ahead.
            let (was, _) = flare_points(&past, world, map_size.0, then.fract());
            let seed = n as f32 * 17.3 + (then * 4.0).floor();
            let spread = 0.3 + back * 0.1;
            let wobble = Vec2::new(noise(seed) - 0.5, noise(seed + 9.1) - 0.5) * spread;
            let at = was + shear * back + wobble + Vec2::new(0.0, back * 0.08);
            let fade = 1.0 - back / SMOKE_TICKS;
            let grey = 0.6 + 0.12 * noise(seed + 3.3);
            let step = if then < td_sim::flare::FLARE_RISE as f32 {
                0.125
            } else {
                0.5
            };
            puffs.push((
                at,
                back,
                2.5 + back * 0.24,
                grey,
                0.2 * step * 2.0 * fade * fade,
            ));
            back += step;
        }
        for &(at, back, size, grey, alpha) in puffs.iter().rev() {
            commands.spawn(sprite(
                &glow.smoke,
                at,
                7.4 - back * 0.0001,
                size,
                Color::srgba(grey, grey, grey * 0.97, alpha),
            ));
        }
        // The flare: a hot point that sputters, flaring and dimming.
        let spit = noise((seconds * 30.0).floor() + n as f32 * 7.7);
        let (size, colour) = if flare.is_rising() {
            (4.0 + 1.5 * spit, Color::srgb(1.0, 0.72, 0.4))
        } else {
            let left = 1.0 - flare_sunk(flare, fraction);
            (
                (5.0 + 4.0 * spit) * (0.5 + 0.5 * left.sqrt()),
                Color::srgb(FLARE_COLOUR.x, FLARE_COLOUR.y, FLARE_COLOUR.z),
            )
        };
        // Above the shroud and the placement marks: it's in the sky.
        commands.spawn(sprite(&glow.flare, sky, 7.5, size, colour));
    }
}

#[cfg(test)]
mod tests {
    use td_sim::coord::cell_coord;
    use td_sim::house::House;

    use super::*;

    #[test]
    fn a_flare_climbs_pops_and_sinks() {
        let flare = Flare {
            owner: House::Good,
            from: cell_coord(10 * 64 + 10),
            to: cell_coord(10 * 64 + 15),
            drift: (0, 0),
            age: 0,
        };
        let (x, _, h) = flare_position(&flare, 0.0);
        assert_eq!((x, h), (f32::from(coord_x(flare.from)), 0.0));
        let top = Flare {
            age: FLARE_RISE,
            ..flare
        };
        let (x, _, h) = flare_position(&top, 0.0);
        assert_eq!((x, h), (f32::from(coord_x(flare.to)), FLARE_APEX as f32));
        let low = Flare {
            age: FLARE_RISE + FLARE_HANG / 2,
            ..flare
        };
        assert_eq!(flare_position(&low, 0.0).2, FLARE_APEX as f32 / 2.0);
        assert!(flare_sunk(&top, 0.0) == 0.0 && flare_sunk(&low, 0.0) == 0.5);
    }
}
