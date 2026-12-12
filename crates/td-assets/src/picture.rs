//! Full-colour pictures for the Remastered interface: cutting, scaling and
//! laying them over each other, and text in a TrueType font.

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};

/// An RGBA picture, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

/// A part of a picture: left, top, right and bottom (exclusive).
pub type Area = (i32, i32, i32, i32);

impl Picture {
    /// See-through all over.
    pub fn new(width: i32, height: i32) -> Self {
        let (width, height) = (width.max(0), height.max(0));
        Self {
            width,
            height,
            rgba: vec![0; (width * height * 4) as usize],
        }
    }

    /// From rows of pixels, if there are as many as there should be.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        (rgba.len() == width as usize * height as usize * 4).then_some(Self {
            width: width as i32,
            height: height as i32,
            rgba,
        })
    }

    /// A PNG picture.
    pub fn from_png(bytes: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut pixels).ok()?;
        let step = info.color_type.samples();
        if step < 3 {
            return None;
        }
        let rgba = pixels[..info.buffer_size()]
            .chunks_exact(step)
            .flat_map(|p| [p[0], p[1], p[2], if step == 4 { p[3] } else { 255 }])
            .collect();
        Self::from_rgba(info.width, info.height, rgba)
    }

    fn area(&self) -> Area {
        (0, 0, self.width, self.height)
    }

    fn at(&self, x: i32, y: i32) -> usize {
        ((y * self.width + x) * 4) as usize
    }

    /// The part of it in `area`.
    pub fn cut(&self, area: Area) -> Self {
        let (x0, y0, x1, y1) = meet(area, self.area());
        let mut out = Self::new(x1 - x0, y1 - y0);
        out.rgba.clear();
        for y in y0..y1.max(y0) {
            let from = self.at(x0, y);
            out.rgba
                .extend_from_slice(&self.rgba[from..from + (out.width * 4) as usize]);
        }
        out
    }

    /// At another size: each new pixel is the average of what it covers.
    pub fn scaled(&self, width: i32, height: i32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) || self.rgba.is_empty() {
            return self.clone();
        }
        // Across, then down, the colours by how solid they are.
        let solid: Vec<[f32; 4]> = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let a = f32::from(p[3]);
                let c = |v: u8| f32::from(v) * a / 255.0;
                [c(p[0]), c(p[1]), c(p[2]), a]
            })
            .collect();
        let across = covers(self.width, width);
        let down = covers(self.height, height);
        let mut rows = Vec::with_capacity((width * self.height) as usize);
        for row in solid.chunks_exact(self.width as usize) {
            for part in &across {
                rows.push(sum(part, |i| row[i]));
            }
        }
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for part in &down {
            for x in 0..width as usize {
                let [r, g, b, a] = sum(part, |i| rows[i * width as usize + x]);
                let c = |v: f32| {
                    if a > 0.0 {
                        (v * 255.0 / a).round().min(255.0) as u8
                    } else {
                        0
                    }
                };
                rgba.extend([c(r), c(g), c(b), a.round().min(255.0) as u8]);
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// Lays `top` over it at (x, y), inside `clip`.
    pub fn lay(&mut self, top: &Picture, (x, y): (i32, i32), clip: Area) {
        let inside = meet(
            meet(clip, self.area()),
            (x, y, x + top.width, y + top.height),
        );
        let wide = (inside.2 - inside.0) as usize * 4;
        for py in inside.1..inside.3 {
            let from = top.at(inside.0 - x, py - y);
            let row = &top.rgba[from..from + wide];
            // (A solid row, as most are, goes over as it is.)
            if row.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
                let to = self.at(inside.0, py);
                self.rgba[to..to + wide].copy_from_slice(row);
                continue;
            }
            for (px, p) in (inside.0..).zip(row.as_chunks::<4>().0.iter()) {
                self.blend(px, py, [p[0], p[1], p[2]], p[3]);
            }
        }
    }

    /// Lays `top` over it at (x, y).
    pub fn put(&mut self, top: &Picture, at: (i32, i32)) {
        self.lay(top, at, self.area());
    }

    /// Lays a colour over a pixel, `a` solid.
    pub fn blend(&mut self, x: i32, y: i32, colour: [u8; 3], a: u8) {
        if a == 0 || !(0..self.width).contains(&x) || !(0..self.height).contains(&y) {
            return;
        }
        let at = self.at(x, y);
        let p = &mut self.rgba[at..at + 4];
        if a == 255 || p[3] == 0 {
            p[..3].copy_from_slice(&colour);
            p[3] = p[3].max(a);
            return;
        }
        let (top, under) = (u32::from(a), u32::from(p[3]));
        // Over something itself see-through, the colours count by how much
        // of each shows.
        let left = under * (255 - top) / 255;
        let whole = top + left;
        for (c, &t) in p.iter_mut().zip(&colour) {
            *c = ((u32::from(t) * top + u32::from(*c) * left + whole / 2) / whole) as u8;
        }
        p[3] = whole as u8;
    }

    /// Lays a colour over an area.
    pub fn fill(&mut self, area: Area, colour: [u8; 3], a: u8) {
        let (x0, y0, x1, y1) = meet(area, self.area());
        for y in y0..y1 {
            if a == 255 {
                let (from, to) = (self.at(x0, y), self.at(x1, y));
                for p in self.rgba[from..to].as_chunks_mut::<4>().0.iter_mut() {
                    p.copy_from_slice(&[colour[0], colour[1], colour[2], 255]);
                }
                continue;
            }
            for x in x0..x1 {
                self.blend(x, y, colour, a);
            }
        }
    }

    /// An area's edge, so many pixels thick, inside it.
    pub fn edge(&mut self, (x0, y0, x1, y1): Area, thick: i32, colour: [u8; 3], a: u8) {
        self.fill((x0, y0, x1, y0 + thick), colour, a);
        self.fill((x0, y1 - thick, x1, y1), colour, a);
        self.fill((x0, y0 + thick, x0 + thick, y1 - thick), colour, a);
        self.fill((x1 - thick, y0 + thick, x1, y1 - thick), colour, a);
    }

    /// With its colours multiplied (255: as they are).
    pub fn tinted(&self, by: [u16; 3]) -> Self {
        let mut out = self.clone();
        for p in out.rgba.as_chunks_mut::<4>().0.iter_mut() {
            for (c, &m) in p.iter_mut().zip(&by) {
                *c = (u32::from(*c) * u32::from(m) / 255).min(255) as u8;
            }
        }
        out
    }

    /// As high as asked, its first `top` and last `bottom` rows as they
    /// are: what's between repeats, or is cut short.
    pub fn stretched(&self, top: i32, bottom: i32, height: i32) -> Self {
        let middle = self.height - top - bottom;
        if height == self.height || middle <= 0 {
            return self.clone();
        }
        let mut out = Self::new(self.width, height);
        out.rgba.clear();
        let row = (self.width * 4) as usize;
        for y in 0..height {
            let from = if y < top {
                y
            } else if y >= height - bottom {
                self.height - (height - y)
            } else {
                top + (y - top) % middle
            };
            let at = from as usize * row;
            out.rgba.extend_from_slice(&self.rgba[at..at + row]);
        }
        out
    }
}

/// What two areas share (empty, not inside out, if nothing).
fn meet(a: Area, b: Area) -> Area {
    let (x0, y0) = (a.0.max(b.0), a.1.max(b.1));
    (x0, y0, a.2.min(b.2).max(x0), a.3.min(b.3).max(y0))
}

/// For each of `to` new pixels, the old ones it covers and how much of it
/// each makes up.
fn covers(from: i32, to: i32) -> Vec<Vec<(usize, f32)>> {
    let step = from as f32 / to as f32;
    (0..to)
        .map(|i| {
            let (start, end) = (i as f32 * step, (i + 1) as f32 * step);
            if step < 1.0 {
                // Bigger: between the two nearest.
                let middle = ((start + end) / 2.0 - 0.5).max(0.0);
                let first = middle.floor();
                let part = middle - first;
                let last = (from - 1) as usize;
                return vec![
                    ((first as usize).min(last), 1.0 - part),
                    ((first as usize + 1).min(last), part),
                ];
            }
            (start.floor() as i32..(end.ceil() as i32).min(from))
                .map(|p| {
                    let part = end.min(p as f32 + 1.0) - start.max(p as f32);
                    (p as usize, part.max(0.0) / step)
                })
                .collect()
        })
        .collect()
}

fn sum(part: &[(usize, f32)], of: impl Fn(usize) -> [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for &(i, much) in part {
        for (o, v) in out.iter_mut().zip(of(i)) {
            *o += v * much;
        }
    }
    out
}

/// A TrueType font.
pub struct Lettering(FontVec);

impl Lettering {
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        FontVec::try_from_vec(bytes).ok().map(Self)
    }

    /// How wide `text` is, its letters `size` pixels high.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        let font = self.0.as_scaled(PxScale::from(size));
        let mut last = None;
        let mut width = 0.0;
        for c in text.chars() {
            let id = font.glyph_id(c);
            if let Some(last) = last {
                width += font.kern(last, id);
            }
            width += font.h_advance(id);
            last = Some(id);
        }
        width
    }

    /// Prints `text` with its top-left corner at (x, y).
    pub fn print(
        &self,
        onto: &mut Picture,
        text: &str,
        size: f32,
        (x, y): (f32, f32),
        colour: [u8; 3],
    ) {
        let font = self.0.as_scaled(PxScale::from(size));
        let base = y + font.ascent();
        let mut at = x;
        let mut last = None;
        for c in text.chars() {
            let id = font.glyph_id(c);
            if let Some(last) = last {
                at += font.kern(last, id);
            }
            let glyph = id.with_scale_and_position(size, point(at, base));
            if let Some(outline) = self.0.outline_glyph(glyph) {
                let corner = outline.px_bounds().min;
                outline.draw(|gx, gy, much| {
                    let (px, py) = (corner.x as i32 + gx as i32, corner.y as i32 + gy as i32);
                    onto.blend(px, py, colour, (much.clamp(0.0, 1.0) * 255.0) as u8);
                });
            }
            at += font.h_advance(id);
            last = Some(id);
        }
    }

    /// Prints `text` in the middle of `area`, with a dark edge to stand out
    /// from a picture; smaller, if it wouldn't fit across.
    pub fn print_in(&self, onto: &mut Picture, text: &str, size: f32, area: Area, colour: [u8; 3]) {
        let room = (area.2 - area.0) as f32;
        let wide = self.width(text, size);
        let size = if wide > room {
            size * room / wide
        } else {
            size
        };
        let x = area.0 as f32 + (room - self.width(text, size)) / 2.0;
        let y = area.1 as f32 + ((area.3 - area.1) as f32 - size) / 2.0;
        // (Whole pixels, so the edge is even all round.)
        let (x, y) = (x.round(), y.round());
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (1.0, 1.0)] {
            self.print(onto, text, size, (x + dx, y + dy), [0; 3]);
        }
        self.print(onto, text, size, (x, y), colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: i32, height: i32, colour: [u8; 4]) -> Picture {
        Picture {
            width,
            height,
            rgba: colour.repeat((width * height) as usize),
        }
    }

    #[test]
    fn a_plain_picture_stays_plain_at_any_size() {
        let p = plain(10, 8, [200, 100, 50, 255]);
        for (w, h) in [(5, 4), (3, 7), (25, 17), (10, 8), (1, 1)] {
            let scaled = p.scaled(w, h);
            assert_eq!((scaled.width, scaled.height), (w, h));
            for pixel in scaled.rgba.as_chunks::<4>().0.iter() {
                assert_eq!(*pixel, [200, 100, 50, 255], "{w}×{h}");
            }
        }
    }

    #[test]
    fn see_through_pixels_lend_no_colour() {
        let mut p = plain(2, 1, [0, 0, 0, 0]);
        p.rgba[..4].copy_from_slice(&[250, 10, 10, 255]);
        assert_eq!(p.scaled(1, 1).rgba, [250, 10, 10, 128]);
    }

    #[test]
    fn laying_stays_inside() {
        let mut under = plain(4, 4, [0, 0, 0, 255]);
        let top = plain(4, 4, [255, 255, 255, 255]);
        under.lay(&top, (-2, 1), (0, 0, 1, 4));
        let white = |x: i32, y: i32| under.rgba[((y * 4 + x) * 4) as usize] == 255;
        assert!(white(0, 1) && white(0, 3));
        assert!(!white(0, 0) && !white(1, 1));
        // Right outside.
        under.put(&top, (9, 9));
        under.fill((-5, -5, 0, 0), [1; 3], 255);
        assert_eq!(under.cut((6, 6, 9, 9)).rgba.len(), 0);
    }

    #[test]
    fn half_a_colour_over_another() {
        let mut p = plain(1, 1, [0, 0, 0, 255]);
        p.blend(0, 0, [255, 255, 255], 128);
        assert_eq!(p.rgba, [128, 128, 128, 255]);
        let mut clear = plain(1, 1, [0, 0, 0, 0]);
        clear.blend(0, 0, [9, 9, 9], 100);
        assert_eq!(clear.rgba, [9, 9, 9, 100]);
    }

    #[test]
    fn stretching_keeps_the_ends() {
        let p = Picture {
            width: 1,
            height: 4,
            rgba: (0..4u8).flat_map(|v| [v, v, v, 255]).collect(),
        };
        let rows =
            |p: &Picture| -> Vec<u8> { p.rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect() };
        assert_eq!(rows(&p.stretched(1, 1, 7)), [0, 1, 2, 1, 2, 1, 3]);
        assert_eq!(rows(&p.stretched(1, 1, 3)), [0, 1, 3]);
    }
}
