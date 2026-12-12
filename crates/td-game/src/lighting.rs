//! Night lighting: an opt-in look the original never had. The battlefield
//! goes dark, and what happens on it lights it: gunfire, explosions, fires,
//! napalm, rockets in flight, the bases' lights (which flicker when the
//! power runs short) and the glow of Tiberium. Night vision shows the same
//! in amplified green.
//!
//! It only changes how the map looks. The game is untouched, and so is what
//! the player can see: lights come only from cells the player has mapped,
//! and the shader only multiplies, so the shroud stays black.
//!
//! The parts are kept apart so another look can be tried without touching
//! the rest: [`gather`] says where the light comes from, `lighting.wgsl`
//! says how it looks, and the [`Lighting`] setting (`--lighting`, or `L`
//! while playing; Shift+`L` for the banded, pixel-sized look) picks it.

use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::schedule::{Core2d, Core2dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::{ScheduleConfigs, ScheduleLabel};
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;
use td_assets::scenario_map::CELL_PIXELS;
use td_sim::coord::{Coordinate, coord_cell, coord_x, coord_y, lepton_to_pixel};
use td_sim::world::World;

use crate::live::Game;
use crate::map_camera::{MapCamera, MapSize};
use crate::render::world_at;
use crate::thermal::{Beam, MAX_BEAMS, Thermal};

/// The most lights drawn at once (the shader's array): the strongest on
/// screen are kept.
const MAX_LIGHTS: usize = 128;

/// Moonlight: what everything gets, lit or not (linear colour).
const AMBIENT: Vec3 = Vec3::new(0.22, 0.26, 0.42);
/// How much colour is left where only moonlight falls.
const AMBIENT_COLOUR: f32 = 0.45;

/// How the map is lit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, clap::ValueEnum)]
pub enum Lighting {
    /// As the original: daylight.
    #[default]
    Off,
    Night,
    NightVision,
}

#[derive(Resource, Clone, Copy, Default)]
pub struct LightingSettings {
    pub mode: Lighting,
    /// Light in whole map pixels and a few steps, like the art, instead of
    /// smooth gradients.
    pub banded: bool,
}

pub struct LightingPlugin(pub LightingSettings);

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "lighting.wgsl");
        app.add_plugins(FullscreenMaterialPlugin::<NightLight>::default())
            .insert_resource(self.0)
            .add_systems(Update, toggle)
            .init_resource::<Thermal>()
            .add_systems(PostUpdate, (light_the_map, crate::thermal::warm).chain());
    }
}

/// One light, as the shader takes it.
#[derive(ShaderType, Clone, Copy, Default, Debug, PartialEq)]
pub struct Light {
    /// x, y in world units (map pixels), radius, unused.
    at: Vec4,
    /// Linear rgb, and strength.
    color: Vec4,
}

impl Light {
    fn new(at: Vec2, radius: f32, color: Vec3, strength: f32) -> Self {
        Self {
            at: at.extend(radius).extend(0.0),
            color: color.extend(strength),
        }
    }

    /// Its brightness at a point, as the shader has it.
    pub fn brightness(&self, p: Vec2) -> f32 {
        let d = (p - self.at.truncate().truncate()).length() / self.at.z;
        let f = (1.0 - d * d).max(0.0);
        self.color.truncate().max_element() * self.color.w * f * f
    }

    fn weight(&self) -> f32 {
        self.color.w * self.at.z
    }
}

/// The map camera's post-process, and what it needs: see `lighting.wgsl`.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType)]
#[extract_app(RenderApp)]
pub struct NightLight {
    view: Vec4,
    port: Vec4,
    params: Vec4,
    ambient: Vec4,
    lights: [Light; MAX_LIGHTS],
    /// How many beams, unused.
    thermal: Vec4,
    beams: [Beam; MAX_BEAMS],
}

impl Default for NightLight {
    fn default() -> Self {
        Self {
            view: Vec4::ZERO,
            port: Vec4::ZERO,
            params: Vec4::ZERO,
            ambient: Vec4::ZERO,
            lights: [Light::default(); MAX_LIGHTS],
            thermal: Vec4::ZERO,
            beams: [Beam::default(); MAX_BEAMS],
        }
    }
}

impl FullscreenMaterial for NightLight {
    fn fragment_shader() -> ShaderRef {
        "embedded://td_game/lighting.wgsl".into()
    }

    fn schedule() -> impl ScheduleLabel + Clone {
        Core2d
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system
            .in_set(Core2dSystems::PostProcess)
            .before(tonemapping)
    }
}

/// `L` goes from daylight to night to night vision and back; Shift+`L`
/// switches between smooth and banded light.
fn toggle(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<LightingSettings>) {
    if !keys.just_pressed(KeyCode::KeyL) {
        return;
    }
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        settings.banded = !settings.banded;
        return;
    }
    settings.mode = match settings.mode {
        Lighting::Off => Lighting::Night,
        Lighting::Night => Lighting::NightVision,
        Lighting::NightVision => Lighting::Off,
    };
    info!("lighting: {:?}", settings.mode);
}

/// The map camera, as `light_the_map` sees it.
type MapCameraLight = (
    Entity,
    &'static Camera,
    &'static Transform,
    &'static Projection,
    Option<&'static mut NightLight>,
);

/// Gives the map camera this frame's lights, or takes them away in
/// daylight.
#[allow(clippy::too_many_arguments)]
fn light_the_map(
    mut commands: Commands,
    settings: Res<LightingSettings>,
    game: Option<Res<Game>>,
    map_size: Res<MapSize>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    ending: Res<crate::ending::Ending>,
    window: Single<&Window>,
    render: Res<crate::render::MapRender>,
    mut thermal: ResMut<Thermal>,
    camera: Single<MapCameraLight, With<MapCamera>>,
) {
    let (entity, camera, transform, projection, current) = camera.into_inner();
    let (Some(game), mode) = (game, settings.mode) else {
        return;
    };
    if mode == Lighting::Off {
        thermal.clear();
        if current.is_some() {
            commands.entity(entity).remove::<NightLight>();
        }
        return;
    }
    let scale = match projection {
        Projection::Orthographic(ortho) => ortho.scale,
        _ => 1.0,
    };
    let centre = transform.translation.truncate();
    // The map's part of the window, in logical pixels.
    let factor = window.scale_factor();
    let port = match &camera.viewport {
        Some(v) => Rect::from_corners(
            v.physical_position.as_vec2() / factor,
            (v.physical_position + v.physical_size).as_vec2() / factor,
        ),
        None => Rect::from_corners(Vec2::ZERO, window.size()),
    };
    let view_size = port.size() * scale;
    let view = Rect::from_center_size(centre, view_size);
    let seconds = time.elapsed_secs_wrapped();
    let fraction = crate::flares::tick_fraction(&game, &ending, &fixed);
    let mut lights = gather(&game.world, map_size.0, seconds, fraction);
    // Those that reach the screen, strongest first.
    lights.retain(|l| view.inflate(l.at.z).contains(l.at.truncate().truncate()));
    lights.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
    lights.truncate(MAX_LIGHTS);
    // (Things stand where they are when the game does.)
    let running = ending.is_playing() && !game.paused && game.world.game_over.is_none();
    let glided = if running { fraction } else { 1.0 };
    let beams = thermal.look(&game.world, time.delta_secs(), view, &lights, |object| {
        let (x, y) = td_sim::sprites::coord_pixel(game.world.center_coord_of(object));
        let back = render.still_to_go(object, glided);
        world_at(
            Vec2::new(x as f32, y as f32) - back,
            &game.world.bounds,
            map_size.0,
        )
    });

    let mut night = NightLight {
        view: centre.extend(scale).extend(factor),
        port: port.center().extend(port.width()).extend(port.height()),
        params: Vec4::new(
            if mode == Lighting::NightVision {
                2.0
            } else {
                1.0
            },
            if settings.banded { 1.0 } else { 0.0 },
            seconds,
            lights.len() as f32,
        ),
        ambient: AMBIENT.extend(AMBIENT_COLOUR),
        thermal: Vec4::new(beams.len() as f32, 0.0, 0.0, 0.0),
        ..default()
    };
    night.lights[..lights.len()].copy_from_slice(&lights);
    night.beams[..beams.len()].copy_from_slice(beams);
    match current {
        Some(mut current) => *current = night,
        None => {
            commands.entity(entity).insert(night);
        }
    }
}

/// How an animation lights things: its colour, reach (in cells), strength,
/// and whether it fades as it plays (a flash) or flickers (a fire).
fn anim_light(name: &str) -> Option<(Vec3, f32, f32, bool)> {
    const FIRE: Vec3 = Vec3::new(1.0, 0.55, 0.22);
    const BLAST: Vec3 = Vec3::new(1.0, 0.68, 0.35);
    const GUN: Vec3 = Vec3::new(1.0, 0.85, 0.55);
    const CHEM: Vec3 = Vec3::new(0.45, 1.0, 0.3);
    Some(match name {
        // Muzzle flashes.
        "GUNFIRE" => (GUN, 2.2, 1.8, true),
        "MINIGUN" => (GUN, 1.4, 1.3, true),
        "SAMFIRE" => (GUN, 2.4, 1.8, true),
        // Hits and explosions.
        "VEH-HIT1" | "VEH-HIT2" | "VEH-HIT3" | "FRAG1" | "FRAG3" => (BLAST, 3.0, 2.0, true),
        "FBALL1" | "ART-EXP1" => (BLAST, 3.6, 2.4, true),
        "NAPALM1" | "NAPALM2" | "NAPALM3" => (FIRE, 3.6, 2.2, true),
        "IONSFX" => (Vec3::new(0.6, 0.8, 1.0), 5.0, 3.0, true),
        "ATOMSFX" => (Vec3::new(1.0, 0.9, 0.7), 10.0, 3.0, true),
        // Flames and fires.
        "FLAME-N" | "FLAME-NE" | "FLAME-E" | "FLAME-SE" | "FLAME-S" | "FLAME-SW" | "FLAME-W"
        | "FLAME-NW" | "FLMSPT" => (FIRE, 2.4, 1.6, false),
        "CHEM-N" | "CHEM-NE" | "CHEM-E" | "CHEM-SE" | "CHEM-S" | "CHEM-SW" | "CHEM-W"
        | "CHEM-NW" | "CHEMBALL" => (CHEM, 2.2, 1.2, false),
        "FIRE1" | "FIRE2" | "FIRE3" | "FIRE4" => (FIRE, 2.0, 1.1, false),
        "BURN-S" => (FIRE, 1.6, 0.9, false),
        "BURN-M" => (FIRE, 2.2, 1.1, false),
        "BURN-L" => (FIRE, 3.0, 1.3, false),
        "BEACON" => (Vec3::new(1.0, 0.2, 0.1), 1.0, 0.8, false),
        _ => return None,
    })
}

/// A flame's unsteady brightness, different for each light.
fn flicker(seed: f32, seconds: f32) -> f32 {
    0.8 + 0.12 * (seconds * 11.0 + seed).sin() + 0.08 * (seconds * 17.3 + seed * 1.7).sin()
}

/// Every light on the map now, in world units: from cells the player has
/// mapped only, so nothing hidden by the shroud gives itself away.
pub fn gather(world: &World, map_size: Vec2, seconds: f32, fraction: f32) -> Vec<Light> {
    let player = world.scenario.player;
    let cell_size = CELL_PIXELS as f32;
    let at = |coord: Coordinate| {
        let pixel = Vec2::new(
            lepton_to_pixel(i32::from(coord_x(coord))) as f32,
            lepton_to_pixel(i32::from(coord_y(coord))) as f32,
        );
        world_at(pixel, &world.bounds, map_size)
    };
    let seen = |coord: Coordinate| {
        world
            .cells
            .get(usize::from(coord_cell(coord)))
            .is_some_and(|c| c.is_mapped(player))
    };
    let mut lights = Vec::new();

    // Gunfire, explosions and fires.
    for (id, anim) in world.anims.iter() {
        // (One to be deleted may have lost what it was stuck to, and with it
        // its place on the map.)
        if anim.is_invisible || anim.delay > 0 || anim.is_to_delete {
            continue;
        }
        let class = anim.class();
        let Some((color, reach, strength, fades)) = anim_light(class.name) else {
            continue;
        };
        let coord = world.anim_center_coord(id);
        if !seen(coord) {
            continue;
        }
        let strength = if fades {
            let stages = f32::from(class.stages.max(1));
            strength * (1.0 - f32::from(anim.stage.stage) / stages).clamp(0.15, 1.0)
        } else {
            strength * flicker(id as f32 * 3.1, seconds)
        };
        lights.push(Light::new(at(coord), reach * cell_size, color, strength));
    }

    // Rockets and shells in flight.
    for (_, bullet) in world.bullets.iter() {
        let (reach, strength) = match bullet.class().name {
            "SSM" | "SSM2" | "SAM" | "TOW" | "HONEST_JOHN" => (1.3, 1.0),
            "NAPALM" => (1.0, 0.6),
            "APDS" | "HE" => (0.6, 0.5),
            _ => continue,
        };
        if seen(bullet.coord) {
            let color = Vec3::new(1.0, 0.72, 0.4);
            lights.push(Light::new(
                at(bullet.coord),
                reach * cell_size,
                color,
                strength,
            ));
        }
    }

    // Soldiers' guns: a flash from the frame of the firing animation where
    // the shot leaves, fading over the next two. (Not `is_firing`: that is
    // already off by the time the frame is drawn. The sparks where bullets
    // hit give no light, so the light is with the shooter.)
    for (_, soldier) in world.infantry.iter() {
        let class = soldier.class();
        let launch = u16::from(match soldier.doing {
            Some(td_data::DO_FIRE_WEAPON) => class.fire_launch,
            Some(td_data::DO_FIRE_PRONE) => class.prone_launch,
            _ => continue,
        });
        let since = soldier.stage.stage.wrapping_sub(launch);
        if since < 3 && class.primary != td_data::WEAPON_NONE && seen(soldier.coord) {
            let color = Vec3::new(1.0, 0.85, 0.55);
            let strength = 1.4 * (1.0 - f32::from(since) / 3.0);
            lights.push(Light::new(
                at(soldier.coord),
                1.1 * cell_size,
                color,
                strength,
            ));
        }
    }

    // The bases' lights, which flicker and fail when the power runs short:
    // a glow round each building, and a lamp at its front.
    let mut lamps = Vec::new();
    for (id, building) in world.buildings.iter() {
        let class = building.class();
        if building.is_in_limbo || building.strength <= 0 || class.is_wall {
            continue;
        }
        let coord = building.center_coord();
        if !seen(coord) {
            continue;
        }
        let h = building.house as usize;
        let civilian = class.name.starts_with('V');
        // Some of the villagers are asleep.
        if civilian && (id * 7919) % 4 == 3 {
            continue;
        }
        let mut strength = if civilian { 0.45 } else { 0.6 };
        if world.drain[h] > world.power[h] {
            let step = (seconds * 6.0).floor();
            let noise = ((step * 12.9898 + id as f32 * 78.233).sin() * 43758.547).fract();
            strength *= if noise.abs() > 0.45 { 0.45 } else { 0.08 };
        }
        let size = f32::from(class.width.max(class.height));
        let reach = if civilian { 1.9 } else { size * 0.8 + 0.9 };
        let color = Vec3::new(1.0, 0.82, 0.54);
        lights.push(Light::new(at(coord), reach * cell_size, color, strength));
        let front = Vec2::new(0.0, -0.3 * f32::from(class.height) * cell_size);
        lamps.push(Light::new(
            at(coord) + front,
            0.9 * cell_size,
            Vec3::new(1.0, 0.74, 0.4),
            strength * 1.5,
        ));
    }

    // Tiberium's glow, a light for each patch of 3×3 cells.
    let b = world.bounds;
    for by in (b.y..b.y + b.height).step_by(3) {
        for bx in (b.x..b.x + b.width).step_by(3) {
            let mut count = 0;
            for y in by..(by + 3).min(b.y + b.height) {
                for x in bx..(bx + 3).min(b.x + b.width) {
                    let cell = &world.cells[(y * 64 + x) as usize];
                    if cell.is_mapped(player)
                        && cell
                            .overlay_type()
                            .is_some_and(|o| o.land == td_data::LandType::Tiberium)
                    {
                        count += 1;
                    }
                }
            }
            if count == 0 {
                continue;
            }
            let middle = Vec2::new(bx as f32 + 1.5, by as f32 + 1.5) * cell_size;
            let pulse = 0.85 + 0.15 * (seconds * 1.3 + bx as f32 * 0.7 + by as f32 * 1.1).sin();
            let strength = (0.07 * count as f32).min(0.5) * pulse;
            let color = Vec3::new(0.3, 1.0, 0.35);
            lights.push(Light::new(
                world_at(middle, &world.bounds, map_size),
                2.4 * cell_size,
                color,
                strength,
            ));
        }
    }

    // Flares: a wide light on the ground below, widest at the top of the
    // flare's fall and closing in as it sinks, sputtering at the end; and
    // a small glow round the flare itself. The player's own light the
    // ground wherever they are (they give nothing away); another side's
    // only over ground the player has mapped.
    for (n, flare) in world.flares.iter().enumerate() {
        let (sky, ground) = crate::flares::flare_points(flare, world, map_size, fraction);
        let (x, y, _) = crate::flares::flare_position(flare, fraction);
        let under = td_sim::coord::xy_coord(x.max(0.0) as u16, y.max(0.0) as u16);
        if flare.owner != player && !seen(under) {
            continue;
        }
        let colour = crate::flares::FLARE_COLOUR;
        if flare.is_rising() {
            lights.push(Light::new(
                sky,
                1.2 * cell_size,
                Vec3::new(1.0, 0.75, 0.45),
                1.4,
            ));
            continue;
        }
        let sunk = crate::flares::flare_sunk(flare, fraction);
        let popping = ((flare.age as f32 + fraction - td_sim::flare::FLARE_RISE as f32) / 4.0)
            .clamp(0.0, 1.0);
        let wobble = 1.0
            + 0.06 * (seconds * 19.0 + n as f32 * 2.3).sin()
            + 0.04 * (seconds * 31.0 + n as f32).sin();
        let mut strength = 1.7 * popping * wobble;
        if sunk > 0.9 {
            // Sputtering out.
            let left = (1.0 - sunk) / 0.1;
            strength *= left * (0.6 + 0.4 * flicker(n as f32 * 5.7, seconds * 3.0));
        }
        // As far round as the sim's `Flare::light`, which the light fades
        // out beyond.
        let radius = (3.0 + 4.0 * (1.0 - sunk)) * cell_size;
        lights.push(Light::new(ground, radius, colour, strength));
        lights.push(Light::new(sky, 0.7 * cell_size, colour, 2.5 * popping));
    }
    // Last, so that they're the first to go when there are too many.
    lights.append(&mut lamps);
    lights
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_sim::anim::ANIM_NAPALM1;
    use td_sim::coord::cell_coord;
    use td_sim::map::MapBounds;
    use td_sim::scenario::ScenarioInfo;

    use super::*;

    #[test]
    fn nothing_under_the_shroud_gives_light() {
        let bounds = MapBounds {
            x: 1,
            y: 1,
            width: 30,
            height: 30,
        };
        let ini = td_formats::Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let scenario = ScenarioInfo::new("SCG01EA", &ini);
        let mut world = World::new(scenario, bounds, Theater::Temperate, 1);
        let player = world.scenario.player;
        let (seen, hidden) = (10 * 64 + 10, 20 * 64 + 20);
        world.cells[seen].mapped |= player.bit();
        for cell in [seen, hidden] {
            world.create_anim(ANIM_NAPALM1, cell_coord(cell as u16), 0, 1);
        }
        let size = Vec2::new(30.0, 30.0) * CELL_PIXELS as f32;
        let lights = gather(&world, size, 0.0, 0.0);
        assert_eq!(lights.len(), 1, "only the fire the player has seen");
        let expected = world_at(Vec2::new(10.5, 10.5) * CELL_PIXELS as f32, &bounds, size);
        assert_eq!(lights[0].at.truncate().truncate(), expected);
    }

    /// A fire whose tank has just blown up keeps its offset from the tank
    /// for a tick, which names no cell of the map.
    #[test]
    fn a_fire_that_lost_its_tank_gives_no_light() {
        let bounds = MapBounds {
            x: 1,
            y: 1,
            width: 30,
            height: 30,
        };
        let ini = td_formats::Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let scenario = ScenarioInfo::new("SCG01EA", &ini);
        let mut world = World::new(scenario, bounds, Theater::Temperate, 1);
        let fire = world.create_anim(ANIM_NAPALM1, cell_coord(650), 0, 1);
        let fire = fire.expect("there is room for it");
        world.anims[fire].coord = 0xffab_0000;
        assert!(gather(&world, Vec2::splat(720.0), 0.0, 0.0).is_empty());
        world.anims[fire].is_to_delete = true;
        assert!(gather(&world, Vec2::splat(720.0), 0.0, 0.0).is_empty());
    }
}
