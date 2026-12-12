//! Fog of war's look (the rule itself is td-sim's `fog`): explored ground
//! the player's side can't see now is dimmed, and the enemy's buildings
//! there are drawn as they were last seen (damage and all), and one put
//! up out of sight isn't drawn until it's seen. A building destroyed out
//! of sight is forgotten at once: its explosion shows through the fog, as
//! everything that glows does (td-sim's `fog`).
//!
//! `--fog` turns it on for the missions played, or the Options menu's
//! Extras, which changes the rules (and the look) as the game goes on.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use td_assets::controls::Extras;
use td_assets::scenario_map::{CELL_PIXELS, Item};
use td_sim::coord::coord_cell;
use td_sim::fog::Rules;
use td_sim::layer::ObjectRef;
use td_sim::map::CellNumber;
use td_sim::world::World;

use crate::lighting::Lighting;
use crate::live::{Game, LiveSet};
use crate::map_camera::MapSize;
use crate::render::world_at;

/// How dark fogged ground is drawn (the alpha of black over it).
const FOG_DARKNESS: f32 = 0.6;

/// The rules the next missions are played with.
#[derive(Resource, Clone, Copy)]
pub struct GameRules(pub Rules);

pub struct FogPlugin(pub Rules);

impl Plugin for FogPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GameRules(self.0)).add_systems(
            Update,
            (
                night_look,
                apply_extras.before(LiveSet),
                draw_fog.after(LiveSet),
            ),
        );
    }
}

/// The rules the Extras dialog's choices come to.
pub(crate) fn extras_rules(extras: &Extras) -> Rules {
    Rules {
        fog: extras.fog,
        night: extras.night == 1,
        night_vision: extras.night == 2,
        suppression: extras.suppression,
        aircraft_sight: extras.aircraft_sight,
        new_units: extras.new_units,
        long_sight: extras.long_sight,
        long_guns: extras.long_guns,
        side_armour: extras.side_armour,
    }
}

/// The look the Extras dialog's choice comes to.
pub(crate) fn extras_look(extras: &Extras) -> Lighting {
    match extras.look {
        0 => Lighting::Off,
        1 => Lighting::Night,
        _ => Lighting::NightVision,
    }
}

/// The Extras dialog's choices, from the game as it is.
/// (The map's own rules are shown as that, unless they're also `chosen`.
/// The music isn't the game's: that's left to the caller.)
pub(crate) fn current_extras(world: &World, chosen: &Rules, look: Lighting) -> Extras {
    let map = world.scenario.rules;
    let rules = world.rules.chosen_of(map, *chosen);
    Extras {
        look: match look {
            Lighting::Off => 0,
            Lighting::Night => 1,
            Lighting::NightVision => 2,
        },
        fog: rules.fog,
        night: if rules.night_vision {
            2
        } else {
            u8::from(rules.night)
        },
        suppression: rules.suppression,
        aircraft_sight: rules.aircraft_sight,
        new_units: rules.new_units,
        long_sight: rules.long_sight,
        long_guns: rules.long_guns,
        side_armour: rules.side_armour,
        music: td_assets::jukebox::Playlist::Classic,
        has_tunes: false,
        by_map: [
            false,
            map.fog_of_war(),
            map.is_night(),
            map.suppression,
            map.aircraft_sight,
            map.new_units,
            map.sees_far(),
            map.long_guns,
            map.side_armour,
            false,
        ],
    }
}

/// Puts the Extras dialog's changes into effect (each change brings all
/// it shows, as it started from the game as it was): the look at once; new
/// rules as an order for the next tick (so a recording has them), and for
/// the missions after.
fn apply_extras(
    prefs: Res<crate::prefs::Prefs>,
    game: Option<ResMut<Game>>,
    mut rules: ResMut<GameRules>,
    mut lighting: ResMut<crate::lighting::LightingSettings>,
    mut last: Local<Option<Extras>>,
) {
    let now = prefs.extras;
    let Some(was) = last.replace(now) else {
        // As the game started: its flags or the extras file, already in
        // effect.
        return;
    };
    if now == was {
        return;
    }
    // The dialog started from the game as it was, so all it shows is
    // what's wanted.
    lighting.mode = extras_look(&now);
    let wanted = extras_rules(&now);
    rules.0 = wanted;
    if let Some(mut game) = game {
        game.pending
            .retain(|c| !matches!(c, td_sim::command::Command::Rules(_)));
        if game.world.rules != wanted.with(game.world.scenario.rules) {
            info!(
                "the rules change: {}",
                td_sim::command::Command::Rules(wanted)
            );
            game.pending.push(td_sim::command::Command::Rules(wanted));
        }
    }
}

/// An enemy building as the player last saw it.
#[derive(Debug, Clone)]
struct Remembered {
    btype: i8,
    corner: CellNumber,
    items: Vec<Item>,
}

/// The enemy's buildings as last seen, by building number.
#[derive(Default)]
pub(crate) struct FogMemory {
    buildings: HashMap<usize, Remembered>,
    /// The tick last drawn: an earlier one means a new or restarted game.
    frame: u32,
}

impl FogMemory {
    /// What to draw, from what there is (`items`, in drawing order): the
    /// enemy's buildings out of sight as last seen; those gone are
    /// forgotten.
    pub(crate) fn apply(&mut self, world: &World, items: Vec<Item>) -> Vec<Item> {
        if !world.rules.fog_of_war() {
            self.buildings.clear();
            return items;
        }
        if world.frame < self.frame {
            self.buildings.clear();
        }
        self.frame = world.frame;
        let player = world.scenario.player;
        let mut out = Vec::with_capacity(items.len());
        let mut start = 0;
        while start < items.len() {
            let object = items[start].object;
            let end = start
                + items[start..]
                    .iter()
                    .take_while(|i| i.object == object)
                    .count();
            let group = &items[start..end];
            start = end;
            let ObjectRef::Building(b) = object else {
                out.extend_from_slice(group);
                continue;
            };
            let building = &world.buildings[b];
            if building.house == player {
                out.extend_from_slice(group);
                continue;
            }
            let corner = coord_cell(building.coord);
            if world.shows(ObjectRef::Building(b)) {
                self.buildings.insert(
                    b,
                    Remembered {
                        btype: building.btype,
                        corner,
                        items: group.to_vec(),
                    },
                );
                out.extend_from_slice(group);
            } else {
                match self.buildings.get(&b) {
                    Some(m) if m.btype == building.btype && m.corner == corner => {
                        out.extend_from_slice(&m.items);
                    }
                    // Seen before this drawing began (a saved game): as it
                    // is now.
                    _ => out.extend_from_slice(group),
                }
            }
        }
        // Those gone are forgotten at once: a building destroyed out of
        // sight goes up in an explosion, which shows through the fog.
        self.buildings.retain(|&b, m| {
            world
                .buildings
                .get(b)
                .is_some_and(|now| now.btype == m.btype && coord_cell(now.coord) == m.corner)
        });
        out
    }
}

/// A game played at night starts with the night look (night vision's, with
/// goggles), if the map was lit by day. `L` can still change the look,
/// but not how far the units see.
fn night_look(
    game: Option<Res<Game>>,
    mut lighting: ResMut<crate::lighting::LightingSettings>,
    mut started: Local<Option<(String, u32)>>,
) {
    let Some(game) = game else {
        return;
    };
    let now = (game.scenario.clone(), game.world.frame);
    let new = match &*started {
        Some((scenario, frame)) => *scenario != now.0 || now.1 < *frame,
        None => true,
    };
    *started = Some(now);
    let rules = game.world.rules;
    if new && rules.is_night() && lighting.mode == Lighting::Off {
        lighting.mode = if rules.night_vision {
            Lighting::NightVision
        } else {
            Lighting::Night
        };
    }
}

/// The dimming over fogged ground: one pixel a cell, stretched over the
/// map and smoothed, so the fog's edge is soft.
#[derive(Component)]
struct FogLayer;

fn draw_fog(
    mut commands: Commands,
    game: Option<Res<Game>>,
    map_size: Res<MapSize>,
    mut images: ResMut<Assets<Image>>,
    mut layer: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<FogLayer>>,
    mut drawn: Local<Option<(u32, u32)>>,
) {
    let Some(game) = game else {
        return;
    };
    let world = &game.world;
    if !world.rules.fog_of_war() {
        for (_, _, mut visibility) in &mut layer {
            *visibility = Visibility::Hidden;
        }
        *drawn = None;
        return;
    }
    let b = world.bounds;
    let (w, h) = (b.width.max(1) as u32, b.height.max(1) as u32);
    let key = (world.frame, game.ticks);
    if *drawn == Some(key) && !layer.is_empty() {
        return;
    }
    *drawn = Some(key);
    let dark = (FOG_DARKNESS * 255.0) as u8;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let cell = ((b.y + y) * 64 + b.x + x) as CellNumber;
            let alpha = if world.shows_cell(cell) { 0 } else { dark };
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    let cell = CELL_PIXELS as f32;
    let middle = Vec2::new(
        (b.x as f32 + w as f32 / 2.0) * cell,
        (b.y as f32 + h as f32 / 2.0) * cell,
    );
    let at = world_at(middle, &b, map_size.0);
    // Just under the shroud (6), over everything on the map.
    let transform = Transform::from_xyz(at.x, at.y, 5.9);
    let size = Vec2::new(w as f32, h as f32) * cell;
    if let Ok((mut sprite, mut place, mut visibility)) = layer.single_mut() {
        if let Some(mut image) = images.get_mut(&sprite.image)
            && image.width() == w
            && image.height() == h
        {
            image.data = Some(rgba);
        } else {
            sprite.image = images.add(fog_image(w, h, rgba));
        }
        sprite.custom_size = Some(size);
        *place = transform;
        *visibility = Visibility::Visible;
    } else {
        commands.spawn((
            Sprite {
                image: images.add(fog_image(w, h, rgba)),
                custom_size: Some(size),
                ..default()
            },
            transform,
            FogLayer,
        ));
    }
}

fn fog_image(w: u32, h: u32, rgba: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}
