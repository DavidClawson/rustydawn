//! The Abrams's thermal sight, and a rocket soldier's, by night (td-sim's
//! fog.rs has what they see): a beam where the turret points, in which the
//! ground is a dim grey-green and the living and the running glow white. A
//! drone's is a round patch of the same below it. Where there's light to see
//! by, the picture keeps its own colours.
//!
//! The ground is the lighting shader's work (`lighting.wgsl`), which knows
//! the beams. What's warm is made much brighter here, before the shader
//! sees it, so it takes no second picture to tell a tank from a rock.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;
use td_assets::scenario_map::CELL_PIXELS;
use td_sim::drone::DroneKind;
use td_sim::fog::BEAM_CELLS;
use td_sim::layer::ObjectRef;
use td_sim::world::World;

use crate::lighting::Light;
use crate::live::Game;
use crate::map_camera::MapSize;
use crate::render::{MapRender, PoolSprite, world_at};

/// The most beams drawn at once (the shader's array).
pub const MAX_BEAMS: usize = 16;

/// The longest beam's reach, in map pixels.
const REACH: f32 = (BEAM_CELLS * CELL_PIXELS as i32) as f32;
/// How much wider it is to each side for each pixel further out: the
/// tangent of 10 degrees.
const SLOPE: f32 = 0.176;
/// How much brighter soldiers are drawn, and vehicles: these less, so their
/// shape still shows.
const WARMTH_SOLDIER: f32 = 14.0;
const WARMTH_VEHICLE: f32 = 4.5;
/// How fast the drawn beam follows the turret, per second. (The turret
/// turns in steps, which would show at the beam's far end.)
const FOLLOW: f32 = 12.0;

/// One beam, as the shader takes it.
#[derive(ShaderType, Clone, Copy, Default, Debug, PartialEq)]
pub struct Beam {
    /// Where it starts, in world units; and which way it points (a unit
    /// vector, y up).
    at: Vec4,
    /// Its reach, its slope, and 1 if it's a round patch, not a beam.
    shape: Vec4,
}

impl Beam {
    fn new(at: Vec2, angle: f32, reach: f32) -> Self {
        Self {
            at: at.extend(angle.sin()).extend(angle.cos()),
            shape: Vec4::new(reach, SLOPE, 0.0, 0.0),
        }
    }

    /// The patch below a drone.
    fn below(at: Vec2, kind: DroneKind) -> Self {
        let reach = f32::from(kind.sight()) + 0.5;
        Self {
            at: at.extend(0.0).extend(1.0),
            shape: Vec4::new(reach * CELL_PIXELS as f32, 0.0, 1.0, 0.0),
        }
    }

    /// How much of the beam there is at a point, 0 to 1: as the shader's
    /// `beam_at`.
    fn strength(&self, p: Vec2) -> f32 {
        let to = p - self.at.truncate().truncate();
        let far = 1.0 - smoothstep(0.9, 1.0, to.length() / self.shape.x);
        if self.shape.z > 0.5 {
            return far;
        }
        let dir = Vec2::new(self.at.z, self.at.w);
        let (along, across) = (to.dot(dir), to.perp_dot(dir).abs());
        let edge = along * self.shape.y + 8.0;
        (1.0 - smoothstep(edge - 6.0, edge + 4.0, across)) * smoothstep(8.0, 30.0, along) * far
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// This frame's beams and lights, for [`warm`].
#[derive(Resource, Default)]
pub struct Thermal {
    beams: Vec<Beam>,
    lights: Vec<Light>,
    /// The way each beam is drawn now, in radians from north.
    angles: HashMap<ObjectRef, f32>,
}

impl Thermal {
    /// No beams, as by day.
    pub fn clear(&mut self) {
        self.beams.clear();
        self.lights.clear();
        self.angles.clear();
    }

    /// Works out the player's beams. `place` says where an object is drawn,
    /// between ticks.
    pub fn look(
        &mut self,
        world: &World,
        seconds: f32,
        view: Rect,
        lights: &[Light],
        place: impl Fn(ObjectRef) -> Vec2,
    ) -> &[Beam] {
        let player = world.scenario.player;
        let mut angles = HashMap::new();
        self.beams.clear();
        for (object, facing, cells) in world.beams() {
            if world.owner_of(object) != Some(player) {
                continue;
            }
            let turn = std::f32::consts::TAU;
            let target = f32::from(facing) / 256.0 * turn;
            let angle = match self.angles.get(&object) {
                Some(&was) => {
                    let off = (target - was + turn / 2.0).rem_euclid(turn) - turn / 2.0;
                    was + off * (1.0 - (-FOLLOW * seconds).exp())
                }
                None => target,
            };
            angles.insert(object, angle);
            let at = place(object);
            if view.inflate(REACH).contains(at) && self.beams.len() < MAX_BEAMS {
                let reach = (cells * CELL_PIXELS as i32) as f32;
                self.beams.push(Beam::new(at, angle, reach));
            }
        }
        self.angles = angles;
        for (id, drone) in world.aircraft.iter() {
            let object = ObjectRef::Aircraft(id);
            if drone.house == player
                && let Some(kind) = world.drone_kind(object)
            {
                let at = place(object);
                if view.inflate(REACH).contains(at) && self.beams.len() < MAX_BEAMS {
                    self.beams.push(Beam::below(at, kind));
                }
            }
        }
        self.lights.clear();
        self.lights.extend_from_slice(lights);
        &self.beams
    }

    /// How much a thing at a point shows as warm: in a beam, and out of the
    /// light.
    fn warmth(&self, p: Vec2) -> f32 {
        let beam = self.beams.iter().map(|b| b.strength(p)).fold(0.0, f32::max);
        if beam == 0.0 {
            return 0.0;
        }
        let light: f32 = self.lights.iter().map(|l| l.brightness(p)).sum();
        beam * (1.0 - smoothstep(0.1, 0.5, light))
    }
}

/// Soldiers, vehicles and aircraft are warm. The player's own keep their
/// looks, so that white means someone else.
pub fn warm(
    thermal: Res<Thermal>,
    game: Option<Res<Game>>,
    render: Res<MapRender>,
    map_size: Res<MapSize>,
    mut sprites: Query<&mut Sprite, With<PoolSprite>>,
    mut was: Local<bool>,
) {
    let Some(game) = game else {
        return;
    };
    let any = !thermal.beams.is_empty();
    if !any && !*was {
        return;
    }
    *was = any;
    for (placed, &entity) in render.placed.iter().zip(&render.pool) {
        let (Some((object, _)), Some((_, _, size))) = (placed.part, &placed.shape) else {
            continue;
        };
        let most = match object {
            ObjectRef::Infantry(_) => WARMTH_SOLDIER,
            ObjectRef::Unit(_) | ObjectRef::Aircraft(_) => WARMTH_VEHICLE,
            _ => continue,
        };
        let ours = game.world.owner_of(object) == Some(game.world.scenario.player);
        let at = world_at(placed.at + *size / 2.0, &game.world.bounds, map_size.0);
        let warmth = if ours { 0.0 } else { thermal.warmth(at) };
        let bright = 1.0 + (most - 1.0) * warmth;
        let color = Color::linear_rgb(bright, bright, bright);
        if let Ok(mut sprite) = sprites.get_mut(entity)
            && sprite.color != color
        {
            sprite.color = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beam_is_where_the_turret_points() {
        // East.
        let beam = Beam::new(Vec2::new(100.0, 50.0), std::f32::consts::FRAC_PI_2, REACH);
        let at = |x: f32, y: f32| beam.strength(Vec2::new(100.0 + x, 50.0 + y));
        assert!(at(150.0, 0.0) > 0.99);
        assert!(at(150.0, 20.0) > 0.99 && at(150.0, -20.0) > 0.99);
        assert_eq!(at(150.0, 50.0), 0.0);
        assert_eq!(at(-150.0, 0.0), 0.0);
        assert_eq!(at(0.0, 0.0), 0.0, "not on the tank itself");
        assert_eq!(at(REACH + 1.0, 0.0), 0.0);
        // A drone's is all round it.
        let patch = Beam::below(Vec2::new(100.0, 50.0), DroneKind::Recon);
        let at = |x: f32, y: f32| patch.strength(Vec2::new(100.0 + x, 50.0 + y));
        assert!(at(0.0, 0.0) > 0.99 && at(-100.0, 0.0) > 0.99 && at(0.0, 100.0) > 0.99);
        assert_eq!(at(0.0, 140.0), 0.0);
    }
}
