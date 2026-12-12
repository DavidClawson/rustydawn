//! Drawing the map. The reference renderer (see
//! [`td_assets::scenario_map`]) draws the whole map into one picture of
//! palette colours, as the original drew its screen; here Bevy draws it
//! instead, from the same parts:
//!
//! - the ground (templates, smudges, overlay) in chunks of 8×8 cells, each
//!   drawn by the reference renderer and kept as a texture, drawn again
//!   only when one of its cells changes;
//! - everything over the ground ([`td_assets::scenario_map::scene`]) as
//!   sprites in the original's drawing order, each shape's frame turned
//!   into an image once, in its house's colours;
//! - the shroud over it all, in chunks of its own.
//!
//! Shadows, the shroud's soft edges and the shadows of things in the air
//! are translucent, where the original darkens each pixel beneath through
//! a table. Units glide between ticks unless `--stepped`; with
//! `--classic-drawing` the reference renderer draws the map exactly, as
//! before, a whole picture after each tick.
//!
//! With `--art remastered`, the ground and the shapes are drawn from the
//! Remastered Collection's art instead ([`td_assets::remaster`]), where it
//! has them: the same chunks and sprites, at 128 pixels a cell, sized down
//! to the map's 24 and smoothed (with smaller copies for zooming out).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use std::sync::Mutex;

use bevy::camera::visibility::RenderLayers;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use td_assets::remaster::{HD_CELL, RemasterArt, art_name, recolor, team_of_remap};
use td_assets::scenario_map::{
    CELL_PIXELS, Draw, ShapeRef, Shroud, page_rgba, playable_rgba, render_ground, render_view,
    scene, shape_rgba, shroud_at, shroud_rgba,
};
use td_sim::layer::ObjectRef;
use td_sim::map::{MAP_CELL_H, MAP_CELL_W, MapBounds};
use td_sim::sprites::Ghost;

use crate::campaign::map_image;
use crate::live::Game;
use crate::map_camera::{MARKS_LAYER, MapSize};

/// Cells along each side of a chunk.
const CHUNK: i32 = 8;
/// The most a thing moves in a tick and still glides there, in map
/// pixels; further, it has jumped (or its slot was taken by another).
const MAX_GLIDE: i32 = 48;

/// How the map is drawn.
#[derive(Resource, Clone, Copy)]
pub struct Settings {
    /// The reference renderer's exact picture, redrawn after each tick.
    pub classic: bool,
    /// Things glide between ticks (not with `classic`).
    pub smooth: bool,
}

/// The art the map is drawn in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum ArtSet {
    /// The 1995 game's.
    Classic,
    /// The Remastered Collection's, where it has it.
    Remastered,
}

/// The settings, and the Remastered art if it's drawn with (taken when the
/// plugin is built).
pub struct RenderPlugin(pub Settings, pub Mutex<Option<RemasterArt>>);

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        let hd = self.1.lock().ok().and_then(|mut hd| hd.take());
        app.insert_resource(self.0)
            .insert_resource(MapRender { hd, ..default() })
            .add_systems(Update, glide.after(crate::live::LiveSet));
    }
}

/// A chunk of the ground or the shroud: its sprite and image, the cells
/// it covers, and what they held when it was last drawn.
struct Chunk {
    entity: Entity,
    image: Handle<Image>,
    cells: IRect,
    signature: u64,
}

/// A thing drawn over the ground, as placed after the last tick.
pub(crate) struct Placed {
    /// Its top-left corner, in map pixels.
    pub(crate) at: Vec2,
    /// Whose part it is, and which of its parts (an aircraft's shadow and
    /// its body move apart as it climbs).
    pub(crate) part: Option<(ObjectRef, usize)>,
    /// The shape drawn, its image and its size (none for a rectangle).
    pub(crate) shape: Option<(ShapeRef, Handle<Image>, Vec2)>,
    /// For a shape with a shadow painted in: the shape without it, and the
    /// shadow alone (see [`MapRender::parts`]).
    pub(crate) parts: Option<ShadowParts>,
}

/// Something to draw on one of the pool's sprites: an image (or, with
/// none, a colour) of a size at a map pixel, and whose it is.
struct Wanted {
    shape: Option<ShapeRef>,
    parts: Option<ShadowParts>,
    image: Option<Handle<Image>>,
    color: Color,
    size: Vec2,
    at: Vec2,
    /// Where the classic shape's top-left corner is, which moves as the
    /// thing does (a Remastered frame's picture is placed from it by its
    /// crop, which changes from frame to frame).
    anchor: Vec2,
    object: Option<ObjectRef>,
    /// A selection's box, health bar or pips, or a placement mark.
    is_mark: bool,
}

/// A shape's frame in the Remastered art, as drawn: its image, its size
/// and its offset from the classic shape's corner, in map pixels, and its
/// painted shadow split off.
#[derive(Clone)]
struct HdSprite {
    image: Handle<Image>,
    size: Vec2,
    offset: Vec2,
    parts: Option<ShadowParts>,
}

/// A shape's picture without its painted shadow, and the shadow alone.
pub(crate) type ShadowParts = (Handle<Image>, Handle<Image>);

/// A shape's frame as drawn: the shape, the frame, its shadow and its
/// house colours.
type ShapeKey = (ShapeRef, u16, Ghost, Option<&'static str>);

#[derive(Resource, Default)]
pub(crate) struct MapRender {
    /// The scenario and its playable area the drawing is of: when they
    /// change, it all starts again.
    of: Option<(String, (i32, i32, i32, i32))>,
    /// `--classic-drawing`'s picture.
    classic: Option<(Entity, Handle<Image>)>,
    ground: Vec<Chunk>,
    shroud: Vec<Chunk>,
    /// Each shape's frame as an image, with its size (none if it has no
    /// such frame).
    shapes: HashMap<ShapeKey, Option<(Handle<Image>, Vec2)>>,
    /// Each shape's frame with a shadow painted in, as two images: without
    /// the shadow, and the shadow alone (its translucent pixels), for
    /// `shadows` to fade the painted shadow under a flare.
    parts: HashMap<ShapeKey, Option<ShadowParts>>,
    /// The Remastered art, with `--art remastered`.
    hd: Option<RemasterArt>,
    /// Each shape's frame in the Remastered art (none if it has no such
    /// frame, and the classic is drawn).
    hd_shapes: HashMap<ShapeKey, Option<HdSprite>>,
    /// The placement marks: where a building may go, and where not.
    marks: Option<[Handle<Image>; 2]>,
    /// The sprites things are drawn with, in drawing order.
    pub(crate) pool: Vec<Entity>,
    pub(crate) placed: Vec<Placed>,
    /// Where each part of each object was drawn at the tick before and at
    /// the last.
    moves: HashMap<(ObjectRef, usize), (Vec2, Vec2)>,
    /// The tick the drawing is of.
    ticks: u32,
    /// With fog of war, the enemy's buildings as last seen.
    fog: crate::fog::FogMemory,
}

impl MapRender {
    /// Draws it all again (in another palette).
    pub(crate) fn redraw(&mut self) {
        self.of = None;
    }
}

/// A shape's picture split in two: its solid pixels, and its painted
/// shadow (the translucent ones).
fn split_shadow(images: &mut Assets<Image>, w: u32, h: u32, rgba: &[u8]) -> ShadowParts {
    let mut body = rgba.to_vec();
    let mut shadow = rgba.to_vec();
    let pixels = body.as_chunks_mut::<4>().0.iter_mut();
    for (b, s) in pixels.zip(shadow.as_chunks_mut::<4>().0) {
        if b[3] == 255 {
            s.fill(0);
        } else {
            b.fill(0);
        }
    }
    (
        images.add(pixel_image(w, h, body)),
        images.add(pixel_image(w, h, shadow)),
    )
}

/// The Remastered art's frame for a shape, made into an image: in its
/// house's colours, or as a shade (a thing in the air's shadow), with its
/// painted shadow split off.
fn hd_sprite(
    hd: &mut RemasterArt,
    images: &mut Assets<Image>,
    theater: td_data::Theater,
    key: ShapeKey,
) -> Option<HdSprite> {
    let (shape, frame, ghost, remap) = key;
    let found = hd.frame(theater, &art_name(shape)?, frame)?;
    let mut rgba = found.rgba.clone();
    match ghost {
        Ghost::Shade => {
            for px in rgba.as_chunks_mut::<4>().0 {
                *px = [0, 0, 0, px[3] / 2];
            }
        }
        _ => {
            if let Some(team) = remap.and_then(team_of_remap).and_then(|t| hd.team(t)) {
                recolor(&mut rgba, &team);
            }
        }
    }
    let (w, h) = (found.width, found.height);
    let parts = (ghost == Ghost::Shadow).then(|| split_hd_shadow(images, w, h, &rgba));
    let scale = CELL_PIXELS as f32 / HD_CELL as f32;
    Some(HdSprite {
        image: images.add(hd_image(w, h, rgba)),
        size: Vec2::new(w as f32, h as f32) * scale,
        offset: Vec2::new(found.offset.0 as f32, found.offset.1 as f32) * scale,
        parts,
    })
}

/// A Remastered picture split in two: without its painted shadow (its
/// dark see-through pixels), and the shadow alone.
fn split_hd_shadow(images: &mut Assets<Image>, w: u32, h: u32, rgba: &[u8]) -> ShadowParts {
    let mut body = rgba.to_vec();
    let mut shadow = rgba.to_vec();
    let pixels = body.as_chunks_mut::<4>().0.iter_mut();
    for (b, s) in pixels.zip(shadow.as_chunks_mut::<4>().0) {
        let dark = b[3] < 255 && b[0].max(b[1]).max(b[2]) < 48;
        if dark {
            b.fill(0);
        } else {
            s.fill(0);
        }
    }
    (
        images.add(hd_image(w, h, body)),
        images.add(hd_image(w, h, shadow)),
    )
}

/// A picture of classic art as an image: its pixels sharp when drawn
/// bigger, smoothed when drawn smaller (zoomed out below 1×), where taking
/// every other pixel would make it shimmer.
fn pixel_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    let mut image = map_image(width, height, rgba);
    image.sampler = ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
        mag_filter: bevy::image::ImageFilterMode::Nearest,
        min_filter: bevy::image::ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// A Remastered picture as an image: smoothed when drawn bigger or smaller,
/// with smaller copies for drawing it small.
pub(crate) fn hd_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    let (levels, data) = mip_chain(width, height, rgba);
    let mut image = map_image(width, height, vec![0; (width * height * 4) as usize]);
    image.texture_descriptor.mip_level_count = levels;
    image.data = Some(data);
    image.sampler = ImageSampler::linear();
    image
}

/// A picture and its smaller copies, each half the last (to 1×1), one
/// after another: each pixel of a copy the four beneath it averaged, their
/// colours weighted by how solid they are.
fn mip_chain(width: u32, height: u32, rgba: Vec<u8>) -> (u32, Vec<u8>) {
    let mut levels = 1;
    let mut data = rgba;
    let (mut w, mut h) = (width as usize, height as usize);
    let mut start = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        {
            let last = &data[start..start + w * h * 4];
            for y in 0..nh {
                for x in 0..nw {
                    let (mut sum, mut alpha) = ([0u32; 3], 0u32);
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                        let p = &last[(sy * w + sx) * 4..][..4];
                        let a = u32::from(p[3]);
                        for c in 0..3 {
                            sum[c] += u32::from(p[c]) * a;
                        }
                        alpha += a;
                    }
                    let out = &mut next[(y * nw + x) * 4..][..4];
                    for c in 0..3 {
                        if let Some(v) = sum[c].checked_div(alpha) {
                            out[c] = v as u8;
                        }
                    }
                    out[3] = ((alpha + 2) / 4) as u8;
                }
            }
        }
        start = data.len();
        data.extend_from_slice(&next);
        (w, h) = (nw, nh);
        levels += 1;
    }
    (levels, data)
}

/// One of the sprites things are drawn with.
#[derive(Component)]
pub(crate) struct PoolSprite;

/// What's set on the pool's sprites each tick.
type PoolParts = (
    &'static mut Sprite,
    &'static mut Transform,
    &'static mut Visibility,
    &'static mut RenderLayers,
);

/// A ground or shroud chunk's sprite, or the classic picture's.
#[derive(Component)]
struct MapPart;

/// The map pixel's place in the world: the playable area is centred on
/// the origin, y up.
pub(crate) fn world_at(pixel: Vec2, bounds: &MapBounds, size: Vec2) -> Vec2 {
    let origin = Vec2::new(bounds.x as f32, bounds.y as f32) * CELL_PIXELS as f32;
    let p = pixel - origin;
    Vec2::new(p.x - size.x / 2.0, size.y / 2.0 - p.y)
}

fn hash_of(value: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// Draws the map after the world changes: the classic picture, or the
/// chunks and sprites.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    mut commands: Commands,
    mut game: ResMut<Game>,
    sidebar: Res<crate::sidebar::Sidebar>,
    settings: Res<Settings>,
    mut render: ResMut<MapRender>,
    mut images: ResMut<Assets<Image>>,
    map_size: Res<MapSize>,
    mut sprites: Query<PoolParts, With<PoolSprite>>,
) {
    let world = &game.world;
    let b = world.bounds;
    let of = (game.scenario.clone(), (b.x, b.y, b.width, b.height));
    if render.of.as_ref() != Some(&of) {
        start_again(&mut commands, &mut render);
        render.of = Some(of);
        game.dirty = true;
    }
    if !game.dirty {
        return;
    }
    game.dirty = false;
    let game = &*game;
    let size = map_size.0;
    if settings.classic {
        let mut page = render_view(&game.world, &game.art, Some(game.world.scenario.player));
        sidebar.draw_placement(&game.world, &mut page);
        let (w, h, rgba) = playable_rgba(&page, &game.world.bounds, &game.art.palette);
        match &render.classic {
            Some((_, image)) => {
                if let Some(mut image) = images.get_mut(image) {
                    image.data = Some(rgba);
                }
            }
            None => {
                let image = images.add(pixel_image(w, h, rgba));
                let entity = commands
                    .spawn((Sprite::from_image(image.clone()), MapPart))
                    .id();
                render.classic = Some((entity, image));
            }
        }
        return;
    }
    if render.ground.is_empty() {
        let hd = render.hd.is_some();
        render.ground = chunks(&mut commands, &mut images, game, size, false, hd);
        render.shroud = chunks(&mut commands, &mut images, game, size, true, false);
    }
    draw_chunks(&mut commands, &mut render, &mut images, game);
    place(
        &mut commands,
        &mut render,
        &mut images,
        game,
        &sidebar,
        size,
        &mut sprites,
    );
}

/// Throws away the drawing of the last map.
fn start_again(commands: &mut Commands, render: &mut MapRender) {
    let parts = render.ground.drain(..).chain(render.shroud.drain(..));
    for chunk in parts {
        commands.entity(chunk.entity).despawn();
    }
    if let Some((entity, _)) = render.classic.take() {
        commands.entity(entity).despawn();
    }
    for entity in render.pool.drain(..) {
        commands.entity(entity).despawn();
    }
    // The theater's palette may be another.
    render.shapes.clear();
    render.parts.clear();
    render.hd_shapes.clear();
    render.marks = None;
    render.placed.clear();
    render.moves.clear();
}

/// The ground's chunks over the playable area, or the shroud's over the
/// whole map (so that nothing outside the playable area shows), each with
/// a blank image to be drawn (`hd`: at the Remastered art's size).
fn chunks(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    game: &Game,
    size: Vec2,
    shroud: bool,
    hd: bool,
) -> Vec<Chunk> {
    let b = game.world.bounds;
    let area = if shroud {
        IRect::new(0, 0, i32::from(MAP_CELL_W), i32::from(MAP_CELL_H))
    } else {
        IRect::new(b.x, b.y, b.x + b.width, b.y + b.height)
    };
    let mut out = Vec::new();
    for y in (area.min.y..area.max.y).step_by(CHUNK as usize) {
        for x in (area.min.x..area.max.x).step_by(CHUNK as usize) {
            let cells = IRect::new(
                x,
                y,
                (x + CHUNK).min(area.max.x),
                (y + CHUNK).min(area.max.y),
            );
            let (w, h) = (
                (cells.width() * CELL_PIXELS as i32) as u32,
                (cells.height() * CELL_PIXELS as i32) as u32,
            );
            let image = if hd {
                let (hw, hh) = (
                    cells.width() as u32 * HD_CELL as u32,
                    cells.height() as u32 * HD_CELL as u32,
                );
                images.add(hd_image(hw, hh, vec![0; (hw * hh * 4) as usize]))
            } else {
                images.add(pixel_image(w, h, vec![0; (w * h * 4) as usize]))
            };
            let corner = (cells.min * CELL_PIXELS as i32).as_vec2();
            let at = world_at(corner, &b, size);
            let entity = commands
                .spawn((
                    Sprite {
                        image: image.clone(),
                        custom_size: Some(Vec2::new(w as f32, h as f32)),
                        ..default()
                    },
                    Anchor::TOP_LEFT,
                    Transform::from_xyz(at.x, at.y, if shroud { 6.0 } else { 0.0 }),
                    MapPart,
                ))
                .id();
            out.push(Chunk {
                entity,
                image,
                cells,
                // Nothing hashes to this: every chunk is drawn the first time.
                signature: u64::MAX,
            });
        }
    }
    out
}

/// Draws again each chunk whose cells have changed.
fn draw_chunks(
    commands: &mut Commands,
    render: &mut MapRender,
    images: &mut Assets<Image>,
    game: &Game,
) {
    let world = &game.world;
    let w = i32::from(MAP_CELL_W);
    let cell_index = |x: i32, y: i32| (y * w + x) as usize;
    let render = &mut *render;
    for chunk in &mut render.ground {
        // The cells around it too: their overlay can reach into it.
        let margin = chunk
            .cells
            .inflate(1)
            .intersect(IRect::new(0, 0, w, i32::from(MAP_CELL_H)));
        let mut cells = Vec::new();
        for y in margin.min.y..margin.max.y {
            for x in margin.min.x..margin.max.x {
                let i = cell_index(x, y);
                let c = &world.cells[i];
                cells.push((
                    c.drawn_template(i as u16),
                    c.smudge,
                    c.smudge_data,
                    c.overlay,
                    c.overlay_data,
                ));
            }
        }
        let signature = hash_of(&cells);
        if signature == chunk.signature {
            continue;
        }
        chunk.signature = signature;
        let c = chunk.cells;
        match &mut render.hd {
            Some(hd) => {
                // A new image, not new data in the old: Bevy copies changed
                // data into only a texture's biggest level, and the chunk,
                // drawn smaller, would go on showing its old ground.
                let (w, h, rgba) =
                    hd.ground(world, &game.art, c.min.x, c.min.y, c.width(), c.height());
                let image = images.add(hd_image(w, h, rgba));
                images.remove(&chunk.image);
                commands.entity(chunk.entity).insert(Sprite {
                    image: image.clone(),
                    custom_size: Some((c.size() * CELL_PIXELS as i32).as_vec2()),
                    ..default()
                });
                chunk.image = image;
            }
            None => {
                let page = render_ground(world, &game.art, c.min.x, c.min.y, c.width(), c.height());
                if let Some(mut image) = images.get_mut(&chunk.image) {
                    image.data = Some(page_rgba(&page, &game.art.palette));
                }
            }
        }
    }
    let house = world.scenario.player;
    let b = world.bounds;
    for chunk in &mut render.shroud {
        let mut states = Vec::new();
        for y in chunk.cells.min.y..chunk.cells.max.y {
            for x in chunk.cells.min.x..chunk.cells.max.x {
                // Outside the playable area, black.
                let inside =
                    (b.x..b.x + b.width).contains(&x) && (b.y..b.y + b.height).contains(&y);
                states.push(if inside {
                    shroud_at(world, house, cell_index(x, y))
                } else {
                    Shroud::Black
                });
            }
        }
        let signature = hash_of(&states);
        if signature == chunk.signature {
            continue;
        }
        chunk.signature = signature;
        let rgba = shroud_rgba(&game.art, &states, chunk.cells.width() as usize);
        if let Some(mut image) = images.get_mut(&chunk.image) {
            image.data = Some(rgba);
        }
    }
}

/// Places everything over the ground on the pool's sprites, in drawing
/// order, and notes where each object has moved since the tick before.
#[allow(clippy::too_many_arguments)]
fn place(
    commands: &mut Commands,
    render: &mut MapRender,
    images: &mut Assets<Image>,
    game: &Game,
    sidebar: &crate::sidebar::Sidebar,
    size: Vec2,
    sprites: &mut Query<PoolParts, With<PoolSprite>>,
) {
    let world = &game.world;
    let art = &game.art;
    // What to draw: an image (or a colour) of a size at a map pixel.
    let mut wanted: Vec<Wanted> = Vec::new();
    let items = render.fog.apply(world, scene(world, art, game.looked_at));
    for item in items {
        match item.draw {
            Draw::Shape {
                shape,
                frame,
                x,
                y,
                ghost,
                remap,
            } => {
                let key = (shape, frame, ghost, remap.map(|r| r.name));
                let anchor = Vec2::new(x as f32, y as f32);
                if let Some(hd) = &mut render.hd {
                    let theater = world.theater;
                    let found = render
                        .hd_shapes
                        .entry(key)
                        .or_insert_with(|| hd_sprite(hd, images, theater, key))
                        .clone();
                    if let Some(found) = found {
                        wanted.push(Wanted {
                            shape: Some(shape),
                            parts: found.parts,
                            image: Some(found.image),
                            color: Color::WHITE,
                            size: found.size,
                            at: anchor + found.offset,
                            anchor,
                            object: Some(item.object),
                            is_mark: shape == ShapeRef::Object(td_sim::sprites::Art::Pips),
                        });
                        continue;
                    }
                }
                let found = render.shapes.entry(key).or_insert_with(|| {
                    shape_rgba(art, shape, frame, ghost, remap).map(|(w, h, rgba)| {
                        (
                            images.add(pixel_image(w, h, rgba)),
                            Vec2::new(w as f32, h as f32),
                        )
                    })
                });
                let found = found.clone();
                let parts = if ghost == Ghost::Shadow {
                    render
                        .parts
                        .entry(key)
                        .or_insert_with(|| {
                            shape_rgba(art, shape, frame, ghost, remap)
                                .map(|(w, h, rgba)| split_shadow(images, w, h, &rgba))
                        })
                        .clone()
                } else {
                    None
                };
                if let Some((image, size)) = &found {
                    wanted.push(Wanted {
                        shape: Some(shape),
                        parts,
                        image: Some(image.clone()),
                        color: Color::WHITE,
                        size: *size,
                        at: anchor,
                        anchor,
                        object: Some(item.object),
                        is_mark: shape == ShapeRef::Object(td_sim::sprites::Art::Pips),
                    });
                }
            }
            Draw::Rect {
                x1,
                y1,
                x2,
                y2,
                color,
            } => {
                let [r, g, b] = art.palette.rgb8(color);
                let size = Vec2::new((x2 - x1 + 1) as f32, (y2 - y1 + 1) as f32);
                let at = Vec2::new(x1 as f32, y1 as f32);
                wanted.push(Wanted {
                    shape: None,
                    parts: None,
                    image: None,
                    color: Color::srgb_u8(r, g, b),
                    size,
                    at,
                    anchor: at,
                    object: Some(item.object),
                    is_mark: true,
                });
            }
        }
    }
    let things = wanted.len();
    // The placement marks, over everything.
    if let (Some(_), Some(zone)) = (sidebar.placing, sidebar.zone)
        && let Some((_, building)) = world.pending_building()
    {
        let marks =
            render.marks.get_or_insert_with(|| {
                [0, 2].map(|icon| {
                    let (w, h, rgba) =
                        td_assets::sidebar::stamp_rgba(&sidebar.trans, icon, &art.palette)
                            .unwrap_or((1, 1, vec![0; 4]));
                    images.add(pixel_image(w, h, rgba))
                })
            });
        let cell = CELL_PIXELS as f32;
        for (at, good) in world.placement_marks(building, zone) {
            let corner = Vec2::new(f32::from(at % 64), f32::from(at / 64)) * cell;
            let image = marks[usize::from(!good)].clone();
            wanted.push(Wanted {
                shape: None,
                parts: None,
                image: Some(image),
                color: Color::WHITE,
                size: Vec2::splat(cell),
                at: corner,
                anchor: corner,
                object: None,
                is_mark: true,
            });
        }
    }

    // Each part of each object: which it is, and where it was.
    let ticked = game.ticks != render.ticks || game.ticks == 0;
    let mut moves = HashMap::new();
    let mut parts: Vec<Option<(ObjectRef, usize)>> = Vec::with_capacity(wanted.len());
    let mut last: Option<(ObjectRef, usize)> = None;
    for &Wanted {
        anchor: at, object, ..
    } in &wanted
    {
        let part = object.map(|o| match last {
            Some((p, k)) if p == o => (o, k + 1),
            _ => (o, 0),
        });
        last = part;
        parts.push(part);
        if let Some(part) = part {
            let before = match render.moves.get(&part) {
                Some(&(before, now)) => {
                    if ticked {
                        now
                    } else {
                        before
                    }
                }
                None => at,
            };
            moves.insert(part, (before, at));
        }
    }
    render.moves = moves;
    render.ticks = game.ticks;

    render.placed.clear();
    let count = wanted.len().max(1) as f32;
    for (i, (w, part)) in wanted.into_iter().zip(parts).enumerate() {
        let Wanted {
            shape,
            parts: shape_parts,
            image,
            color,
            size: size_px,
            at,
            is_mark,
            ..
        } = w;
        let layer = RenderLayers::layer(if is_mark { MARKS_LAYER } else { 0 });
        render.placed.push(Placed {
            at,
            part,
            shape: shape.zip(image.clone()).map(|(s, i)| (s, i, size_px)),
            parts: shape_parts,
        });
        let w = world_at(at, &world.bounds, size);
        // In drawing order, between the ground (0) and the shroud (6); the
        // placement marks above the shroud.
        let z = if i < things {
            1.0 + 4.0 * i as f32 / count
        } else {
            7.0
        };
        let sprite = Sprite {
            image: image.unwrap_or_default(),
            color,
            custom_size: Some(size_px),
            ..default()
        };
        let transform = Transform::from_xyz(w.x, w.y, z);
        match render.pool.get(i) {
            Some(&entity) => {
                if let Ok((mut s, mut t, mut v, mut l)) = sprites.get_mut(entity) {
                    if *l != layer {
                        *l = layer;
                    }
                    *s = sprite;
                    *t = transform;
                    *v = Visibility::Visible;
                }
            }
            None => {
                let entity = commands
                    .spawn((
                        sprite,
                        Anchor::TOP_LEFT,
                        transform,
                        Visibility::Visible,
                        layer,
                        PoolSprite,
                    ))
                    .id();
                render.pool.push(entity);
            }
        }
    }
    for &entity in &render.pool[render.placed.len()..] {
        if let Ok((_, _, mut visibility, _)) = sprites.get_mut(entity) {
            *visibility = Visibility::Hidden;
        }
    }
}

impl MapRender {
    /// How far an object still has to glide to where it is, in map pixels,
    /// this far into the tick.
    pub(crate) fn still_to_go(&self, object: ObjectRef, fraction: f32) -> Vec2 {
        match self.moves.get(&(object, 0)) {
            Some(&(before, now)) => {
                let step = now - before;
                if step.abs().max_element() as i32 > MAX_GLIDE {
                    Vec2::ZERO
                } else {
                    step * (1.0 - fraction)
                }
            }
            None => Vec2::ZERO,
        }
    }
}

/// Between ticks, things glide from where they were to where they are.
pub(crate) fn glide(
    settings: Res<Settings>,
    render: Res<MapRender>,
    game: Res<Game>,
    ending: Res<crate::ending::Ending>,
    fixed: Res<Time<Fixed>>,
    map_size: Res<MapSize>,
    mut sprites: Query<&mut Transform, With<PoolSprite>>,
) {
    if settings.classic || !settings.smooth {
        return;
    }
    let running = ending.is_playing() && !game.paused && game.world.game_over.is_none();
    let alpha = if running {
        fixed.overstep_fraction().clamp(0.0, 1.0)
    } else {
        1.0
    };
    for (placed, &entity) in render.placed.iter().zip(&render.pool) {
        let Ok(mut transform) = sprites.get_mut(entity) else {
            continue;
        };
        // Moves are of the classic corner; the picture keeps its offset.
        let back = match placed.part.and_then(|part| render.moves.get(&part)) {
            Some(&(before, now)) => {
                let step = now - before;
                if step.x.abs() as i32 > MAX_GLIDE || step.y.abs() as i32 > MAX_GLIDE {
                    Vec2::ZERO
                } else {
                    step * (1.0 - alpha)
                }
            }
            None => Vec2::ZERO,
        };
        let w = world_at(placed.at - back, &game.world.bounds, map_size.0);
        transform.translation.x = w.x;
        transform.translation.y = w.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_playable_area_is_centred() {
        let bounds = MapBounds {
            x: 2,
            y: 3,
            width: 10,
            height: 5,
        };
        let size = Vec2::new(240.0, 120.0);
        // The playable area's top-left corner, and its middle.
        assert_eq!(
            world_at(Vec2::new(48.0, 72.0), &bounds, size),
            Vec2::new(-120.0, 60.0)
        );
        assert_eq!(world_at(Vec2::new(168.0, 132.0), &bounds, size), Vec2::ZERO);
    }
}
