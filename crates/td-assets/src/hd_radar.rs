//! The radar's map for the Remastered interface (see
//! [`crate::hd_sidebar`]): what the classic one shows ([`crate::radar`],
//! which also decides when it's on), drawn as finely as its bigger window
//! allows. The ground, Tiberium, walls and trees are the map's own pictures
//! shrunk, buildings their house's colour, soldiers and vehicles dots where
//! they are, and the view a frame.
//!
//! Drawn out, the whole map fits the window; zoomed in, it follows the view.

use std::collections::HashMap;

use td_formats::Palette;
use td_sim::coord::{coord_x, coord_y};
use td_sim::layer::ObjectRef;
use td_sim::map::CellNumber;
use td_sim::world::World;

use crate::picture::Picture;
use crate::radar::{RadarSpot, RadarView, Tactical, dot_of, house_colors, terrain_by_cell};
use crate::scenario_map::{CELL_PIXELS, TheaterArt, render_ground};

/// Zoomed in, about this many cells across, as the classic radar has.
const ZOOMED_CELLS: i32 = 24;
/// Around the map, where it doesn't fill the window.
const AROUND: [u8; 3] = [12, 16, 18];
const SHROUD: [u8; 3] = [0; 3];
const VIEW: [u8; 3] = [120, 255, 90];
/// Shadows, in the trees' and walls' shapes.
const SHADOW: u8 = 4;

/// How the map lies in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    /// Pixels a cell.
    zoom: i32,
    /// The cell at its top left, and how many show.
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    /// Where it starts in the window.
    left: i32,
    top: i32,
}

impl Layout {
    fn new(view: &RadarView, world: &World, tactical: &Tactical, (w, h): (i32, i32)) -> Self {
        let b = world.bounds;
        let (bw, bh) = (b.width.max(1), b.height.max(1));
        let whole = (w / bw).min(h / bh).max(1);
        let zoom = if view.zoomed {
            (w.min(h) / ZOOMED_CELLS).max(whole * 2)
        } else {
            whole
        };
        let (width, height) = (bw.min(w / zoom), bh.min(h / zoom));
        // The view in the middle, the radar kept on the map.
        let first = |from: i32, length: i32, start: i32, all: i32, shown: i32| {
            let middle = (from + length / 2) >> 8;
            (middle - shown / 2).clamp(start, start + all - shown)
        };
        Self {
            zoom,
            x: first(tactical.x, tactical.width, b.x, bw, width),
            y: first(tactical.y, tactical.height, b.y, bh, height),
            width,
            height,
            left: (w - width * zoom) / 2,
            top: (h - height * zoom) / 2,
        }
    }
}

/// What a point of a `size` window is over, while it shows the map.
pub fn spot(
    view: &RadarView,
    world: &World,
    tactical: &Tactical,
    size: (i32, i32),
    (x, y): (i32, i32),
) -> Option<RadarSpot> {
    if !view.active || !(0..size.0).contains(&x) || !(0..size.1).contains(&y) {
        return None;
    }
    let at = Layout::new(view, world, tactical, size);
    let (cx, cy) = (
        (x - at.left).div_euclid(at.zoom),
        (y - at.top).div_euclid(at.zoom),
    );
    if !(0..at.width).contains(&cx) || !(0..at.height).contains(&cy) {
        return Some(RadarSpot::Edge);
    }
    Some(RadarSpot::Cell(
        ((at.y + cy) * 64 + at.x + cx) as CellNumber,
    ))
}

/// What a cell's ground looks like comes down to this: its template,
/// overlay and smudge, and the trees on it.
#[derive(PartialEq, Eq)]
struct Look {
    template: (u8, u8),
    overlay: (i8, u8),
    smudge: (i8, u8),
    trees: Vec<(i8, u32)>,
}

/// The ground as last drawn, kept: little of it changes.
#[derive(Default)]
pub struct HdRadar {
    zoom: i32,
    palette: Option<Palette>,
    cells: HashMap<CellNumber, (Look, Vec<[u8; 3]>)>,
}

impl HdRadar {
    /// Draws the map into a window-sized picture.
    pub fn draw(
        &mut self,
        view: &RadarView,
        art: &TheaterArt,
        world: &World,
        tactical: &Tactical,
        (w, h): (i32, i32),
    ) -> Picture {
        let mut out = Picture::new(w, h);
        out.fill((0, 0, w, h), AROUND, 255);
        let at = Layout::new(view, world, tactical, (w, h));
        let zoom = at.zoom;
        if self.zoom != zoom || self.palette.as_ref() != Some(&art.palette) {
            self.cells.clear();
            self.zoom = zoom;
            self.palette = Some(art.palette.clone());
        }
        let player = world.scenario.player;
        let trees = terrain_by_cell(world);
        let mut dots = Vec::new();
        for cy in 0..at.height {
            for cx in 0..at.width {
                let cell = ((at.y + cy) * 64 + at.x + cx) as CellNumber;
                let (x, y) = (at.left + cx * zoom, at.top + cy * zoom);
                let area = (x, y, x + zoom, y + zoom);
                if !world.cells[usize::from(cell)].is_visible(player) {
                    out.fill(area, SHROUD, 255);
                    continue;
                }
                let owner = world.cell_building(cell).and_then(|o| world.owner_of(o));
                if let Some(house) = owner {
                    out.fill(area, art.palette.rgb8(house_colors(house).0), 255);
                } else {
                    let ground = self.ground(art, world, &trees[usize::from(cell)], cell);
                    for (i, &colour) in ground.iter().enumerate() {
                        let (px, py) = (i as i32 % zoom, i as i32 / zoom);
                        out.blend(x + px, y + py, colour, 255);
                    }
                }
                for object in world.occupiers(cell) {
                    if let Some(house) = dot_of(world, object) {
                        dots.push((object, house));
                    }
                }
            }
        }
        // Over all the ground, so that none is cut off at its cell's edge.
        let map = (
            at.left,
            at.top,
            at.left + at.width * zoom,
            at.top + at.height * zoom,
        );
        let place = |x: i32, y: i32| {
            (
                at.left + (x - at.x * 256) * zoom / 256,
                at.top + (y - at.y * 256) * zoom / 256,
            )
        };
        for (object, house) in dots {
            let (coord, size) = match object {
                ObjectRef::Infantry(i) => (world.infantry[i].coord, (zoom * 2 / 5).max(1)),
                ObjectRef::Unit(u) => (world.units[u].coord, (zoom * 4 / 5).max(2)),
                ObjectRef::Aircraft(a) => (world.aircraft[a].coord, (zoom * 4 / 5).max(2)),
                _ => continue,
            };
            let (x, y) = place(i32::from(coord_x(coord)), i32::from(coord_y(coord)));
            let (x, y) = (x - size / 2, y - size / 2);
            if zoom >= 5 {
                let around = (x - 1, y - 1, x + size + 1, y + size + 1);
                out.edge(clip(around, map), 1, [0; 3], 150);
            }
            let colour = art.palette.rgb8(house_colors(house).1);
            out.fill(clip((x, y, x + size, y + size), map), colour, 255);
        }
        // The view, closing in for a few ticks after a click moves it.
        let more = view.special_frame * (w / 128).max(1);
        let (x0, y0) = place(tactical.x, tactical.y);
        let (x1, y1) = place(tactical.x + tactical.width, tactical.y + tactical.height);
        let thick = (w / 250).max(1);
        let frame = clip((x0 - more, y0 - more, x1 + more, y1 + more), map);
        if frame.2 - frame.0 > 2 * thick && frame.3 - frame.1 > 2 * thick {
            out.edge(frame, thick, VIEW, 255);
        }
        out
    }

    /// A cell's ground, `zoom` pixels a side.
    fn ground(
        &mut self,
        art: &TheaterArt,
        world: &World,
        trees: &[usize],
        cell: CellNumber,
    ) -> &[[u8; 3]] {
        let c = &world.cells[usize::from(cell)];
        let mut trees: Vec<usize> = trees.to_vec();
        trees.sort_by_key(|&t| coord_y(world.terrains[t].sort_y()));
        let look = Look {
            template: c.drawn_template(cell),
            overlay: (c.overlay, c.overlay_data),
            smudge: (c.smudge, c.smudge_data),
            trees: trees
                .iter()
                .map(|&t| (world.terrains[t].ttype, world.terrains[t].coord))
                .collect(),
        };
        if self.cells.get(&cell).is_none_or(|(old, _)| *old != look) {
            let drawn = shrunk(art, world, &look, cell, self.zoom);
            self.cells.insert(cell, (look, drawn));
        }
        &self.cells[&cell].1
    }
}

fn clip(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

/// A cell of the map as it's drawn, trees and all, shrunk.
fn shrunk(
    art: &TheaterArt,
    world: &World,
    look: &Look,
    cell: CellNumber,
    zoom: i32,
) -> Vec<[u8; 3]> {
    let side = CELL_PIXELS as i32;
    let (cx, cy) = (i32::from(cell % 64), i32::from(cell / 64));
    let page = render_ground(world, art, cx, cy, 1, 1);
    let rgba = art.palette.to_rgba(&page.pixels, false);
    let Some(mut picture) = Picture::from_rgba(side as u32, side as u32, rgba) else {
        return vec![[0; 3]; (zoom * zoom) as usize];
    };
    for &(ttype, coord) in &look.trees {
        let Some(shape) = art.terrain(ttype) else {
            continue;
        };
        let Ok(pixels) = shape.frame(0) else {
            continue;
        };
        let left = i32::from(coord_x(coord)) * side / 256 - cx * side;
        let top = i32::from(coord_y(coord)) * side / 256 - cy * side;
        for (i, &p) in pixels.iter().enumerate() {
            let (x, y) = (
                i as i32 % i32::from(shape.width()),
                i as i32 / i32::from(shape.width()),
            );
            match p {
                0 => {}
                SHADOW => picture.blend(left + x, top + y, [0; 3], 128),
                _ => picture.blend(left + x, top + y, art.palette.rgb8(p), 255),
            }
        }
    }
    picture
        .scaled(zoom, zoom)
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_formats::Profile;
    use td_sim::map::MapBounds;
    use td_sim::scenario::ScenarioInfo;

    fn world(width: i32, height: i32) -> World {
        let ini = Profile::new(b"[Basic]\r\nPlayer=GoodGuy\r\n");
        let bounds = MapBounds {
            x: 3,
            y: 5,
            width,
            height,
        };
        World::new(
            ScenarioInfo::new("TEST", &ini),
            bounds,
            td_data::Theater::Temperate,
            1,
        )
    }

    fn open(zoomed: bool) -> RadarView {
        RadarView {
            active: true,
            zoomed,
            ..Default::default()
        }
    }

    #[test]
    fn the_whole_map_fits_in_the_middle() {
        let world = world(31, 29);
        let at = Layout::new(&open(false), &world, &Tactical::default(), (400, 350));
        assert_eq!((at.zoom, at.x, at.y), (12, 3, 5));
        assert_eq!((at.left, at.top), (14, 1));
    }

    #[test]
    fn clicks_find_their_cell() {
        let world = world(31, 29);
        let spot = |view: &RadarView, x, y| {
            super::spot(view, &world, &Tactical::default(), (400, 350), (x, y))
        };
        let out = open(false);
        assert_eq!(spot(&out, 14, 1), Some(RadarSpot::Cell(5 * 64 + 3)));
        assert_eq!(
            spot(&out, 14 + 12 * 31 - 1, 1),
            Some(RadarSpot::Cell(5 * 64 + 33))
        );
        assert_eq!(spot(&out, 13, 1), Some(RadarSpot::Edge));
        assert_eq!(spot(&out, 400, 1), None);
        assert_eq!(spot(&RadarView::default(), 14, 1), None);
    }

    #[test]
    fn zoomed_in_it_follows_the_view_but_stays_on_the_map() {
        let world = world(60, 50);
        let at = |x: i32, y: i32| {
            let tactical = Tactical {
                x: x * 256,
                y: y * 256,
                width: 10 * 256,
                height: 10 * 256,
            };
            let at = Layout::new(&open(true), &world, &tactical, (400, 350));
            assert!(at.width <= 400 / at.zoom && at.height <= 350 / at.zoom);
            (at.x, at.y)
        };
        assert_eq!(at(0, 0), (3, 5));
        let (x, y) = at(30, 30);
        assert!((10..30).contains(&x) && (15..30).contains(&y));
        let (x, y) = at(60, 60);
        assert!(x > 30 && x < 63 && y > 25 && y < 55);
    }
}
