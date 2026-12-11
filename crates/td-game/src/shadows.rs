//! Shadows from flares, with the night look: everything near a burning
//! flare casts a shadow away from it, which swings round and stretches as
//! the flare drifts and sinks. Only the look; the sim knows nothing of it.
//!
//! Each shadow is the thing's own picture, drawn black and translucent on
//! the ground and skewed away from the flare. Tall things (soldiers,
//! trees) stretch along the ground, further the further they stand from
//! the flare and the lower it hangs; flat things (vehicles, buildings) cast
//! their outline, moved away from the light by their height. In a shadow
//! only the moonlight falls, so it's darkest near the flare and fades out
//! towards the edge of its light.
//!
//! The original's art has its shadows painted in, all falling the same way
//! (`render` keeps each such picture also in two: without its shadow, and
//! the shadow alone). In a flare's light the painted shadow fades as the
//! flare's takes over, and the flare's is cast from the picture without it.
//!
//! Bevy's transforms can't skew, so each shadow is a pair: a parent that
//! turns and scales, and its child, the sprite, which turns again. Any 2×2
//! transform is one turn, a scale and another turn (its singular value
//! decomposition).

use bevy::prelude::*;
use bevy::sprite::Anchor;
use td_assets::scenario_map::{CELL_PIXELS, ShapeRef};
use td_sim::layer::ObjectRef;
use td_sim::sprites::{Art, coord_pixel};
use td_sim::world::World;

use crate::ending::Ending;
use crate::flares::{flare_points, flare_sunk, tick_fraction};
use crate::lighting::{Lighting, LightingSettings};
use crate::live::Game;
use crate::map_camera::MapSize;
use crate::render::{MapRender, PoolSprite};

/// How dark a shadow is at its darkest.
const DARKEST: f32 = 0.8;
/// The moonlight's brightness, about (see `lighting`'s `AMBIENT`).
const MOONLIGHT: f32 = 0.26;
/// A flare's light at its brightest (see `lighting`).
const FLARE_LIGHT: f32 = 1.7;
/// The most shadows drawn at once.
const MOST: usize = 400;
/// The most a tall thing's shadow stretches, per pixel of its height.
const LONGEST: f32 = 3.0;

pub struct ShadowsPlugin;

impl Plugin for ShadowsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, cast.after(crate::render::glide));
    }
}

/// A shadow's parent, which turns and scales it.
#[derive(Component)]
struct Shadow;

/// A shadow's sprite.
#[derive(Component)]
struct ShadowSprite;

/// How a thing casts its shadow: how tall it stands (1 for a soldier or
/// tree, whose picture is all height; 0 for a vehicle seen from above),
/// how high its body is if flat, in pixels, and where its foot is from its
/// centre, in map pixels.
struct Caster {
    tall: f32,
    height: f32,
    foot: Vec2,
}

fn caster(object: ObjectRef, shape: ShapeRef) -> Option<Caster> {
    match (object, shape) {
        (ObjectRef::Terrain(_), ShapeRef::Terrain(_)) => Some(Caster {
            tall: 1.0,
            height: 0.0,
            foot: Vec2::ZERO,
        }),
        (ObjectRef::Infantry(_), ShapeRef::Object(Art::Infantry(_))) => Some(Caster {
            tall: 1.0,
            height: 0.0,
            foot: Vec2::new(0.0, 4.0),
        }),
        (ObjectRef::Unit(_), ShapeRef::Object(Art::Unit(_))) => Some(Caster {
            tall: 0.0,
            height: 6.0,
            foot: Vec2::ZERO,
        }),
        (
            ObjectRef::Building(_),
            ShapeRef::Object(Art::Building(_) | Art::BuildUp(_) | Art::WarFactoryDoor),
        ) => Some(Caster {
            tall: 0.0,
            height: 12.0,
            foot: Vec2::ZERO,
        }),
        _ => None,
    }
}

/// The thing is there to cast a shadow: it still exists, and a building
/// is in sight. (With fog of war, an enemy building out of sight is drawn
/// as last seen, perhaps since destroyed, or its slot taken by another.)
fn standing(world: &World, object: ObjectRef) -> bool {
    match object {
        ObjectRef::Terrain(i) => world.terrains.get(i).is_some(),
        ObjectRef::Unit(i) => world.units.get(i).is_some(),
        ObjectRef::Infantry(i) => world.infantry.get(i).is_some(),
        ObjectRef::Building(i) => world.buildings.get(i).is_some() && world.sees_object(object),
        _ => false,
    }
}

/// A burning flare as it lights the ground: the ground under it and its
/// height (world units), how far round it lights (pixels), and how
/// strongly (0 to 1).
struct Lamp {
    ground: Vec2,
    height: f32,
    reach: f32,
    strength: f32,
}

fn lamps(world: &World, size: Vec2, fraction: f32) -> Vec<Lamp> {
    let cell = CELL_PIXELS as f32;
    world
        .flares
        .iter()
        .filter(|f| !f.is_rising())
        .map(|flare| {
            let (sky, ground) = flare_points(flare, world, size, fraction);
            let sunk = flare_sunk(flare, fraction);
            let popping = ((flare.age as f32 + fraction - td_sim::flare::FLARE_RISE as f32) / 4.0)
                .clamp(0.0, 1.0);
            let ending = if sunk > 0.9 { (1.0 - sunk) / 0.1 } else { 1.0 };
            Lamp {
                ground,
                height: (sky.y - ground.y).max(cell / 2.0),
                // As the light's own reach (see `lighting`).
                reach: (3.0 + 4.0 * (1.0 - sunk)) * cell,
                strength: popping * ending,
            }
        })
        .collect()
}

/// The skew that lays a thing's picture on the ground as its shadow, as
/// a 2×2 transform of its picture (x right, y up from its foot) and a
/// shift, both in world units.
fn lay(caster: &Caster, foot: Vec2, lamp: &Lamp) -> (Mat2, Vec2) {
    let mut away = (foot - lamp.ground) / lamp.height;
    if away.length() > LONGEST {
        away = away.normalize() * LONGEST;
    }
    let k = caster.tall;
    let up = Vec2::new(0.0, 1.0 - k) + away * k;
    (
        Mat2::from_cols(Vec2::X, up),
        away * caster.height * (1.0 - k),
    )
}

/// A 2×2 transform as a turn, a scale and a turn: `m` = R(`outer`) ·
/// diag(`scale`) · R(`inner`).
fn decompose(m: Mat2) -> (f32, Vec2, f32) {
    let (a, b, c, d) = (m.x_axis.x, m.y_axis.x, m.x_axis.y, m.y_axis.y);
    let e = (a + d) / 2.0;
    let f = (a - d) / 2.0;
    let g = (c + b) / 2.0;
    let h = (c - b) / 2.0;
    let q = (e * e + h * h).sqrt();
    let r = (f * f + g * g).sqrt();
    let a1 = g.atan2(f);
    let a2 = h.atan2(e);
    ((a2 + a1) / 2.0, Vec2::new(q + r, q - r), (a2 - a1) / 2.0)
}

/// The map's sprites, the shadows' parents and the shadows' sprites, kept
/// apart for the queries.
type Things = (With<PoolSprite>, Without<Shadow>, Without<ShadowSprite>);
type Parents = (With<Shadow>, Without<ShadowSprite>, Without<PoolSprite>);
type Sprites = (With<ShadowSprite>, Without<Shadow>, Without<PoolSprite>);

/// A shadow wanted: its parent's transform, its sprite, the sprite's turn
/// and its anchor.
type Wanted = (Transform, Sprite, Transform, Anchor);

/// A shadow's parent and sprite, from the pool (made if need be: it shows
/// from the next frame).
fn pair(commands: &mut Commands, pool: &mut Vec<(Entity, Entity)>, n: usize) -> (Entity, Entity) {
    if let Some(&pair) = pool.get(n) {
        return pair;
    }
    let child = commands
        .spawn((Sprite::default(), Anchor::CENTER, ShadowSprite))
        .id();
    let parent = commands
        .spawn((Transform::default(), Visibility::Hidden, Shadow))
        .add_child(child)
        .id();
    pool.push((parent, child));
    (parent, child)
}

#[allow(clippy::too_many_arguments)]
fn cast(
    mut commands: Commands,
    game: Option<Res<Game>>,
    ending: Res<Ending>,
    fixed: Res<Time<Fixed>>,
    map_size: Res<MapSize>,
    lighting: Res<LightingSettings>,
    render: Res<MapRender>,
    mut things: Query<(&Transform, &mut Sprite), Things>,
    mut parents: Query<(&mut Transform, &mut Visibility), Parents>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Anchor), Sprites>,
    mut pool: Local<Vec<(Entity, Entity)>>,
) {
    let Some(game) = game else {
        return;
    };
    let world = &game.world;
    let fraction = tick_fraction(&game, &ending, &fixed);
    let lamps = if lighting.mode == Lighting::Off {
        Vec::new()
    } else {
        lamps(world, map_size.0, fraction)
    };
    let mut used = 0;
    // Each shadow wanted: its pair's transform, and its sprite.
    let mut wanted: Vec<Wanted> = Vec::new();
    for (placed, &entity) in render.placed.iter().zip(&render.pool) {
        let (Some((object, _)), Some((shape, image, size))) = (placed.part, &placed.shape) else {
            continue;
        };
        let Some(caster) = caster(object, *shape) else {
            continue;
        };
        if !standing(world, object) {
            continue;
        }
        let Ok((drawn, mut drawn_sprite)) = things.get_mut(entity) else {
            continue;
        };
        // The foot, in map pixels from the picture's top-left corner, and
        // in the world where the picture is now (it may be gliding).
        let (x, y) = coord_pixel(world.center_coord_of(object));
        let from_corner = Vec2::new(x as f32, y as f32) + caster.foot - placed.at;
        let foot = drawn.translation.truncate() + from_corner * Vec2::new(1.0, -1.0);
        // The anchor, as Bevy has it: -0.5 to 0.5 across, y up.
        let anchor = Vec2::new(from_corner.x / size.x - 0.5, 0.5 - from_corner.y / size.y);
        // Cast from the picture without its painted shadow, if it has one.
        let body = placed.parts.as_ref().map_or(image, |(body, _)| body);
        let mut lit: f32 = 0.0;
        for lamp in &lamps {
            // The flare's light here, as the lighting has it; the shadow
            // takes it away, leaving the moonlight.
            let d = ((foot - lamp.ground).length() / lamp.reach).min(1.0);
            let light = FLARE_LIGHT * lamp.strength * (1.0 - d * d).powi(2);
            let alpha = (light / (MOONLIGHT + light)).min(DARKEST);
            if alpha < 0.02 || wanted.len() >= MOST {
                continue;
            }
            lit = lit.max(alpha / DARKEST);
            let (m, shift) = lay(&caster, foot, lamp);
            let (outer, scale, inner) = decompose(m);
            let at = foot + shift;
            wanted.push((
                // Just over the ground (0), under everything on it (1 up).
                Transform {
                    translation: Vec3::new(at.x, at.y, 0.9),
                    rotation: Quat::from_rotation_z(outer),
                    scale: scale.extend(1.0),
                },
                Sprite {
                    image: body.clone(),
                    color: Color::BLACK.with_alpha(alpha),
                    custom_size: Some(*size),
                    ..default()
                },
                Transform::from_rotation(Quat::from_rotation_z(inner)),
                Anchor(anchor),
            ));
        }
        // The painted shadow, which falls the same way whatever the light,
        // fades as the flare's takes over: the thing is drawn without it,
        // and it is drawn on its own, fainter.
        if let Some((body, painted)) = &placed.parts {
            let show = if lit > 0.0 { body } else { image };
            if drawn_sprite.image != *show {
                drawn_sprite.image = show.clone();
            }
            if lit > 0.0 && lit < 1.0 && wanted.len() < MOST {
                let corner = drawn.translation;
                wanted.push((
                    Transform::from_xyz(corner.x, corner.y, 0.9),
                    Sprite {
                        image: painted.clone(),
                        color: Color::WHITE.with_alpha(1.0 - lit),
                        custom_size: Some(*size),
                        ..default()
                    },
                    Transform::IDENTITY,
                    Anchor::TOP_LEFT,
                ));
            }
        }
    }
    for (place, sprite, turn, anchor) in wanted {
        let (parent, child) = pair(&mut commands, &mut pool, used);
        used += 1;
        if let Ok((mut transform, mut visibility)) = parents.get_mut(parent) {
            *transform = place;
            *visibility = Visibility::Visible;
        }
        if let Ok((mut s, mut transform, mut pin)) = sprites.get_mut(child) {
            *s = sprite;
            *transform = turn;
            *pin = anchor;
        }
    }
    for &(parent, _) in &pool[used.min(pool.len())..] {
        if let Ok((_, mut visibility)) = parents.get_mut(parent) {
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rebuild(outer: f32, scale: Vec2, inner: f32) -> Mat2 {
        Mat2::from_angle(outer) * Mat2::from_diagonal(scale) * Mat2::from_angle(inner)
    }

    #[test]
    fn nothing_gone_casts_a_shadow() {
        let bounds = td_sim::map::MapBounds {
            x: 1,
            y: 1,
            width: 30,
            height: 30,
        };
        let ini = td_formats::Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let scenario = td_sim::scenario::ScenarioInfo::new("SCG01EA", &ini);
        let world = World::new(scenario, bounds, td_data::Theater::Temperate, 1);
        for object in [
            ObjectRef::Building(2),
            ObjectRef::Unit(0),
            ObjectRef::Infantry(3),
            ObjectRef::Terrain(1),
        ] {
            assert!(!standing(&world, object), "{object:?}");
        }
    }

    #[test]
    fn any_skew_is_a_turn_a_scale_and_a_turn() {
        for m in [
            Mat2::IDENTITY,
            Mat2::from_cols(Vec2::X, Vec2::new(0.8, 1.3)),
            Mat2::from_cols(Vec2::X, Vec2::new(-1.5, -0.4)),
            Mat2::from_cols(Vec2::X, Vec2::new(2.0, 0.0)),
            Mat2::from_cols(Vec2::new(0.5, 0.2), Vec2::new(-0.3, 0.9)),
        ] {
            let (outer, scale, inner) = decompose(m);
            let back = rebuild(outer, scale, inner);
            assert!(back.abs_diff_eq(m, 1e-5), "{m} came back as {back}");
        }
    }

    #[test]
    fn a_soldier_south_of_a_flare_casts_his_shadow_south() {
        let soldier = Caster {
            tall: 1.0,
            height: 0.0,
            foot: Vec2::ZERO,
        };
        let lamp = Lamp {
            ground: Vec2::new(0.0, 48.0),
            height: 96.0,
            reach: 168.0,
            strength: 1.0,
        };
        let (m, shift) = lay(&soldier, Vec2::ZERO, &lamp);
        // The top of his picture lands half his height south (y down).
        let top = m * Vec2::new(0.0, 10.0);
        assert!((top - Vec2::new(0.0, -5.0)).length() < 1e-4, "{top}");
        assert_eq!(shift, Vec2::ZERO);
    }
}
