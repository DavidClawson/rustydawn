//! The art and sounds of the units the original never had (td-data's
//! `expansion`), which come with rustydawn, in the repository's `expansion/`
//! folder: none of it is EA's.
//!
//! The art is laid out as the Remastered Collection's, so it's drawn as it
//! is with that art set. For the classic art, the same pictures are made
//! into 1995-style shapes as they're loaded: shrunk to the classic size, in
//! the theater's palette, with the house's colours in the 16 the game remaps
//! and the shadow in the one it draws as shade.

use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use td_formats::fading::color;
use td_formats::zip::Zip;
use td_formats::{Font, Palette, Shp};

use crate::audio::Pcm;
use crate::remaster::{HdFrame, picture_in};

/// What comes with rustydawn for a new unit.
struct Pack {
    name: &'static str,
    art: &'static [u8],
    /// Whose name its pictures have in there.
    drawn_as: &'static str,
    /// The size it's drawn at, next to what its art was made at.
    size: f32,
    /// Its picture for the sidebar, if it can be built.
    icon: Option<&'static [u8]>,
    /// The same for the Remastered sidebar, whose pictures are bigger.
    large_icon: Option<&'static [u8]>,
}

static UNITS: [Pack; 7] = [
    Pack {
        name: "ABRAMS",
        art: include_bytes!("../../../expansion/UNITS/ABRAMS.ZIP"),
        drawn_as: "ABRAMS",
        // Between EA's medium tank and their mammoth; as made, its hull is as
        // long as the mammoth's.
        size: 0.88,
        icon: Some(include_bytes!("../../../expansion/ICONS/ABRAMS.png")),
        large_icon: Some(include_bytes!("../../../expansion/ICONS/ABRAMS_HD.png")),
    },
    Pack {
        name: "MRAPMG",
        art: include_bytes!("../../../expansion/UNITS/MRAPMG.ZIP"),
        drawn_as: "MRAPMG",
        size: MRAP_SIZE,
        icon: Some(include_bytes!("../../../expansion/ICONS/MRAPMG.png")),
        large_icon: Some(include_bytes!("../../../expansion/ICONS/MRAPMG_HD.png")),
    },
    Pack {
        name: "MRAPGL",
        art: include_bytes!("../../../expansion/UNITS/MRAPGL.ZIP"),
        drawn_as: "MRAPGL",
        size: MRAP_SIZE,
        icon: Some(include_bytes!("../../../expansion/ICONS/MRAPGL.png")),
        large_icon: Some(include_bytes!("../../../expansion/ICONS/MRAPGL_HD.png")),
    },
    Pack {
        name: "UAVTEAM",
        art: include_bytes!("../../../expansion/UNITS/UAVTEAM.ZIP"),
        drawn_as: "UAVTEAM",
        size: 1.0,
        icon: Some(include_bytes!("../../../expansion/ICONS/UAVTEAM.png")),
        large_icon: Some(include_bytes!("../../../expansion/ICONS/UAVTEAM_HD.png")),
    },
    Pack {
        name: "UAV",
        art: DRONE,
        drawn_as: "UAV",
        size: 1.1,
        icon: None,
        large_icon: None,
    },
    // (The same picture, a little smaller and a little bigger, until each
    // has its own.)
    Pack {
        name: "UAVATK",
        art: DRONE,
        drawn_as: "UAV",
        size: 0.95,
        icon: None,
        large_icon: None,
    },
    Pack {
        name: "UAVBOMB",
        art: DRONE,
        drawn_as: "UAV",
        size: 1.35,
        icon: None,
        large_icon: None,
    },
];

static DRONE: &[u8] = include_bytes!("../../../expansion/UNITS/UAV.ZIP");

/// Longer and taller than EA's APC and Humvee, shorter than the Abrams.
const MRAP_SIZE: f32 = 0.95;

static SOUNDS: [(&str, &[u8]); 10] = [
    (
        "ABGUN1.WAV",
        include_bytes!("../../../expansion/SOUNDS/ABGUN1.WAV"),
    ),
    (
        "ABGUN2.WAV",
        include_bytes!("../../../expansion/SOUNDS/ABGUN2.WAV"),
    ),
    (
        "FIFTY1.WAV",
        include_bytes!("../../../expansion/SOUNDS/FIFTY1.WAV"),
    ),
    (
        "FIFTY2.WAV",
        include_bytes!("../../../expansion/SOUNDS/FIFTY2.WAV"),
    ),
    (
        "FIFTY3.WAV",
        include_bytes!("../../../expansion/SOUNDS/FIFTY3.WAV"),
    ),
    (
        "GLAUNCH1.WAV",
        include_bytes!("../../../expansion/SOUNDS/GLAUNCH1.WAV"),
    ),
    (
        "GLBLAST1.WAV",
        include_bytes!("../../../expansion/SOUNDS/GLBLAST1.WAV"),
    ),
    (
        "GLBLAST2.WAV",
        include_bytes!("../../../expansion/SOUNDS/GLBLAST2.WAV"),
    ),
    (
        "DRONELOW1.WAV",
        include_bytes!("../../../expansion/SOUNDS/DRONELOW1.WAV"),
    ),
    (
        "MRAPDOOR1.WAV",
        include_bytes!("../../../expansion/SOUNDS/MRAPDOOR.WAV"),
    ),
];

fn pack(name: &str) -> Option<&'static Pack> {
    UNITS.iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

/// A new unit's Remastered-style art.
pub fn art(name: &str) -> Option<Zip> {
    Zip::from_bytes(pack(name)?.art.to_vec()).ok()
}

/// A frame of a new unit's art, at the size it's drawn at.
pub(crate) fn picture(zip: &Zip, name: &str, frame: u16) -> Option<HdFrame> {
    let pack = pack(name)?;
    let picture = picture_in(zip, pack.drawn_as, frame)?;
    Some(resize(picture, pack.size))
}

/// The frame drawn smaller, about its canvas's middle: each pixel is the
/// average of what it covers.
fn resize(frame: HdFrame, size: f32) -> HdFrame {
    let side = |canvas: u32, offset: u32, length: u32| {
        let middle = canvas as f32 / 2.0;
        let edge = |at: f32| middle + (at - middle) * size;
        let from = edge(offset as f32).floor();
        let to = edge(offset as f32 + length as f32).ceil();
        // The first pixel's place in the frame as it was, and how many.
        let start = middle + (from - middle) / size - offset as f32;
        (from as u32, start, (to - from) as u32)
    };
    let (left, x0, width) = side(frame.canvas.0, frame.offset.0, frame.width);
    let (top, y0, height) = side(frame.canvas.1, frame.offset.1, frame.height);
    // The pixels from `at` on that one new pixel covers, and how much of
    // each.
    let covers = |at: f32, length: u32| {
        let end = at + 1.0 / size;
        (at.floor() as i32..end.ceil() as i32)
            .filter(move |p| (0..length as i32).contains(p))
            .map(move |p| (p as usize, end.min(p as f32 + 1.0) - at.max(p as f32)))
    };
    let mut rgba = Vec::with_capacity((width * height) as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let (mut color, mut alpha) = ([0.0f32; 3], 0.0f32);
            for (py, tall) in covers(y0 + y as f32 / size, frame.height) {
                for (px, wide) in covers(x0 + x as f32 / size, frame.width) {
                    let i = (py * frame.width as usize + px) * 4;
                    let part = tall * wide * f32::from(frame.rgba[i + 3]);
                    alpha += part;
                    for (sum, &c) in color.iter_mut().zip(&frame.rgba[i..i + 3]) {
                        *sum += part * f32::from(c);
                    }
                }
            }
            let of = |sum: f32| {
                if alpha > 0.0 {
                    (sum / alpha).round() as u8
                } else {
                    0
                }
            };
            rgba.extend(color.map(of));
            rgba.push((alpha * size * size).round() as u8);
        }
    }
    HdFrame {
        width,
        height,
        rgba,
        canvas: frame.canvas,
        offset: (left, top),
    }
}

/// A new unit's sound, by its file's name.
pub fn sound(name: &str) -> Option<Pcm> {
    let (_, bytes) = SOUNDS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    wav(bytes).ok()
}

/// A plain WAV file's sound: 16 bits, one channel.
fn wav(bytes: &[u8]) -> Result<Pcm> {
    let u16_at = |b: &[u8], i: usize| Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]));
    let u32_at = |b: &[u8], i: usize| {
        Some(u32::from_le_bytes(
            b.get(i..i + 4)?.try_into().expect("four bytes"),
        ))
    };
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        bail!("not a WAV file");
    }
    let mut at = 12;
    let mut rate = None;
    while let (Some(id), Some(size)) = (bytes.get(at..at + 4), u32_at(bytes, at + 4)) {
        let size = size as usize;
        let body = bytes.get(at + 8..at + 8 + size).context("cut short")?;
        match id {
            b"fmt " => {
                let plain = (u16_at(body, 0), u16_at(body, 2), u16_at(body, 14));
                if plain != (Some(1), Some(1), Some(16)) {
                    bail!("not 16 bits in one channel");
                }
                rate = u32_at(body, 4);
            }
            b"data" => {
                let samples = body.as_chunks::<2>().0.iter();
                return Ok(Pcm {
                    rate: rate.context("no format")?,
                    samples: samples
                        .map(|&s| f32::from(i16::from_le_bytes(s)) / 32768.0)
                        .collect(),
                });
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    bail!("no sound in it")
}

/// How many Remastered pixels a classic one is, along each side.
const SCALE: f32 = 16.0 / 3.0;

/// A classic pixel of a new unit's art, before it has a theater's colours:
/// how light its house's colour is, or its own colour (both of sRGB, 0 to
/// 255).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pixel {
    Clear,
    Shadow,
    House(f32),
    Own([f32; 3]),
}

/// A unit's shape, shrunk: its size, and each frame's pixels.
struct Small {
    size: (u16, u16),
    frames: Vec<Vec<Pixel>>,
}

/// The shapes made so far, by name.
type Made = Vec<(&'static str, Arc<Small>)>;

/// The unit's art shrunk to the classic size, kept once made.
fn small(name: &str) -> Option<Arc<Small>> {
    static MADE: OnceLock<Mutex<Made>> = OnceLock::new();
    let pack = pack(name)?;
    let mut made = MADE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some((_, small)) = made.iter().find(|(n, _)| *n == pack.name) {
        return Some(small.clone());
    }
    let zip = art(name)?;
    let mut size = (0, 0);
    let mut frames = Vec::new();
    while let Some(frame) = picture(&zip, pack.name, frames.len() as u16) {
        size = (
            (frame.canvas.0 as f32 / SCALE) as u16,
            (frame.canvas.1 as f32 / SCALE) as u16,
        );
        frames.push(shrink(&frame, size));
    }
    stretch(&mut frames);
    for frame in &mut frames {
        // A turret casts none: what looks it is the edge of something dark.
        let shadow = |p: &&mut Pixel| **p == Pixel::Shadow;
        if frame.iter_mut().filter(shadow).count() < frame.len() / 50 {
            for pixel in frame.iter_mut().filter(shadow) {
                *pixel = Pixel::Clear;
            }
        }
    }
    let small = Arc::new(Small { size, frames });
    made.push((pack.name, small.clone()));
    Some(small)
}

/// Makes the house's colour go from quite dark to quite light, as in the
/// 1995 art: shrinking evens it out.
fn stretch(frames: &mut [Vec<Pixel>]) {
    let mut lights: Vec<f32> = frames
        .iter()
        .flatten()
        .filter_map(|p| match p {
            Pixel::House(light) => Some(*light),
            _ => None,
        })
        .collect();
    if lights.is_empty() {
        return;
    }
    lights.sort_by(f32::total_cmp);
    let at = |part: f32| lights[(part * (lights.len() - 1) as f32) as usize];
    let (low, high) = (at(0.04), at(0.96).max(at(0.04) + 1.0));
    for pixel in frames.iter_mut().flatten() {
        if let Pixel::House(light) = pixel {
            *light = ((*light - low) / (high - low) * 255.0).clamp(0.0, 255.0);
        }
    }
}

/// Shrinks a frame: each classic pixel is what most of it covers.
fn shrink(frame: &HdFrame, (w, h): (u16, u16)) -> Vec<Pixel> {
    let at = |x: i32, y: i32| -> [u8; 4] {
        let (x, y) = (x - frame.offset.0 as i32, y - frame.offset.1 as i32);
        let inside = (0..frame.width as i32).contains(&x) && (0..frame.height as i32).contains(&y);
        if !inside {
            return [0; 4];
        }
        let i = (y as usize * frame.width as usize + x as usize) * 4;
        frame.rgba[i..i + 4].try_into().expect("four bytes")
    };
    let mut out = Vec::with_capacity(usize::from(w) * usize::from(h));
    for py in 0..h {
        for px in 0..w {
            let span = |p: u16| {
                let from = f32::from(p) * SCALE;
                (from as i32, (from + SCALE).ceil() as i32)
            };
            let ((x0, x1), (y0, y1)) = (span(px), span(py));
            let (mut body, mut shadow, mut house) = (0.0, 0.0, 0.0);
            let (mut light, mut own) = (0.0, [0.0f32; 3]);
            for y in y0..y1 {
                for x in x0..x1 {
                    let [r, g, b, a] = at(x, y);
                    let alpha = f32::from(a) / 255.0;
                    let most = r.max(g).max(b);
                    // As `split_hd_shadow` in td-game tells them apart.
                    if a < 255 && most < 48 {
                        // (It's see-through; what counts is how much of the
                        // ground it's on. Less than this is only an edge.)
                        shadow += f32::from(u8::from(alpha > 0.2));
                        continue;
                    }
                    body += alpha;
                    // Painted the green that's turned into a house's colour.
                    if g > r && g > b && f32::from(g - r.max(b)) > 0.3 * f32::from(g) {
                        house += alpha;
                        light += alpha * f32::from(g);
                    } else {
                        for (sum, c) in own.iter_mut().zip([r, g, b]) {
                            *sum += alpha * f32::from(c);
                        }
                    }
                }
            }
            let all = ((x1 - x0) * (y1 - y0)) as f32;
            out.push(if body >= all * 0.45 {
                if house * 2.0 >= body {
                    // What's dark among it (seams, tracks) darkens it.
                    Pixel::House((light + own.iter().sum::<f32>() / 3.0) / body)
                } else {
                    Pixel::Own(own.map(|c| c / (body - house)))
                }
            } else if shadow > body && shadow + body >= all * 0.5 {
                Pixel::Shadow
            } else {
                Pixel::Clear
            });
        }
    }
    out
}

/// The 16 colours the game swaps for a house's.
const HOUSE_COLORS: std::ops::Range<u8> = 176..192;

fn lightness(rgb: [f32; 3]) -> f32 {
    0.3 * rgb[0] + 0.59 * rgb[1] + 0.11 * rgb[2]
}

fn rgb(palette: &Palette, index: u8) -> [f32; 3] {
    palette.rgb8(index).map(f32::from)
}

/// The palette's nearest colour, among those that always look the same: not
/// the first 16 (the shadow's and the interface's), the ones that are
/// animated, or the houses'.
fn nearest(palette: &Palette, wanted: [f32; 3]) -> u8 {
    let off = |index: u8| -> f32 {
        let c = rgb(palette, index);
        (0..3).map(|i| (c[i] - wanted[i]).powi(2)).sum()
    };
    (16..=254)
        .filter(|i| !HOUSE_COLORS.contains(i) && !(32..39).contains(i))
        .min_by(|&a, &b| off(a).total_cmp(&off(b)))
        .expect("a palette has colours")
}

/// A new unit's shape for the classic art, in a theater's palette.
pub fn shape(name: &str, palette: &Palette) -> Option<Shp> {
    let small = small(name)?;
    // The house's colours from dark to light.
    let mut ramp: Vec<(f32, u8)> = HOUSE_COLORS
        .map(|i| (lightness(rgb(palette, i)), i))
        .collect();
    ramp.sort_by(|a, b| a.0.total_cmp(&b.0));
    let frames: Vec<Vec<u8>> = small
        .frames
        .iter()
        .map(|frame| {
            frame
                .iter()
                .map(|&pixel| match pixel {
                    Pixel::Clear => 0,
                    Pixel::Shadow => color::LTGREEN,
                    Pixel::House(light) => {
                        let at = (light / 256.0 * ramp.len() as f32) as usize;
                        ramp[at.min(ramp.len() - 1)].1
                    }
                    Pixel::Own(rgb) => nearest(palette, rgb),
                })
                .collect()
        })
        .collect();
    Shp::from_frames(small.size, &frames).ok()
}

/// A new unit's picture for the Remastered sidebar.
pub fn large_icon(name: &str) -> Option<crate::picture::Picture> {
    crate::picture::Picture::from_png(pack(name)?.large_icon?)
}

/// A new unit's picture for the sidebar, in a theater's palette, with what
/// it's called along the bottom in `font`, as on the game's own.
pub fn icon(name: &str, title: &str, font: Option<&Font>, palette: &Palette) -> Option<Shp> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(pack(name)?.icon?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut bytes = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut bytes).ok()?;
    let step = info.color_type.samples();
    if step < 3 {
        return None;
    }
    let mut pixels: Vec<u8> = bytes[..info.buffer_size()]
        .chunks_exact(step)
        .map(|p| nearest(palette, [p[0], p[1], p[2]].map(f32::from)))
        .collect();
    let size = (info.width as u16, info.height as u16);
    if let Some(font) = font {
        let title = title.to_ascii_uppercase();
        let width = info.width as usize;
        let x = (info.width as i32 - font.text_width(title.as_bytes(), 0)) / 2;
        let y = info.height as i32 - 7;
        let mut print = |dx, dy, ink| {
            let mut colors = [ink; 16];
            colors[0] = 0;
            font.print(
                &mut pixels,
                width,
                title.as_bytes(),
                (x + dx, y + dy),
                0,
                &colors,
            );
        };
        // Black all round, then white.
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (1, 1)] {
            print(dx, dy, color::BLACK);
        }
        print(0, 0, color::WHITE);
    }
    // Edged as the game's own are: light from the top left.
    let (w, h) = (info.width as usize, info.height as usize);
    for x in 0..w {
        pixels[(h - 1) * w + x] = color::BLACK;
        pixels[x] = color::LTGREY;
    }
    for y in 0..h {
        pixels[y * w + w - 1] = color::BLACK;
        pixels[y * w] = color::LTGREY;
    }
    Shp::from_frames(size, &[pixels]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Greys, with the houses' colours a ramp of yellow.
    fn palette() -> Palette {
        let mut bytes = Vec::new();
        for i in 0..=255u8 {
            let grey = i / 4;
            bytes.extend(if HOUSE_COLORS.contains(&i) {
                [(i - 176) * 4, (i - 176) * 4, 0]
            } else {
                [grey; 3]
            });
        }
        Palette::from_bytes(&bytes).unwrap()
    }

    #[test]
    fn every_new_unit_has_its_art_and_sounds() {
        for unit in td_data::UNITS.iter().filter(|u| u.is_new()) {
            let shape = shape(unit.name, &palette()).expect(unit.name);
            assert_eq!((shape.width(), shape.height()), (48, 48));
            assert!(shape.frame_count() >= 64);
            // A hull has a shadow and its house's colours; a turret no
            // shadow.
            let hull = shape.frame(0).unwrap();
            let turret = shape.frame(32).unwrap();
            assert!(hull.contains(&color::LTGREEN) && !turret.contains(&color::LTGREEN));
            // (The trucks' turrets are little more than a gun.)
            for (frame, least) in [(hull, 50), (turret, 10)] {
                let house = frame.iter().filter(|c| HOUSE_COLORS.contains(c));
                let count = house.count();
                assert!(count > least, "{}: {count}", unit.name);
            }
            let icon = icon(unit.name, unit.full_name, None, &palette()).expect(unit.name);
            assert_eq!((icon.width(), icon.height()), (64, 48));
        }
        for soldier in td_data::INFANTRY.iter().filter(|i| i.is_new()) {
            let shape = shape(soldier.name, &palette()).expect(soldier.name);
            for control in soldier.do_controls {
                let last = i32::from(control.frame)
                    + 7 * i32::from(control.jump)
                    + i32::from(control.count);
                assert!(last <= shape.frame_count() as i32);
            }
            assert!(icon(soldier.name, soldier.full_name, None, &palette()).is_some());
        }
        for craft in td_data::AIRCRAFT.iter().filter(|a| a.is_new()) {
            let shape = shape(craft.name, &palette()).expect(craft.name);
            assert_eq!(shape.frame_count(), 32);
            // Its shadow is drawn apart from it.
            assert!(!shape.frame(0).unwrap().contains(&color::LTGREEN));
        }
        for effect in &td_data::SOUND_EFFECTS {
            if let td_data::SoundContext::OneOf(n) = effect.context {
                for i in 0..i32::from(n) {
                    let name = effect.file_name(i);
                    let pcm = sound(&name).unwrap_or_else(|| panic!("no {name}"));
                    assert!(pcm.rate == 22050 && pcm.seconds() > 0.2, "{name}");
                }
            }
        }
    }
}
