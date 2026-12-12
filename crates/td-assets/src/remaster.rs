//! The Remastered Collection's art, read from the player's own copy, for
//! drawing the map in high definition (td-game's `--art remastered`).
//!
//! Not in the original, and not EA's drawing code: the Remaster draws its art
//! in its own closed client. What's known comes from the files:
//!
//! - `Data/TEXTURES_TD_SRGB.MEG` holds Tiberian Dawn's art at 128 pixels a
//!   cell, against the classic 24 (16/3 times as many each way).
//! - A unit's, soldier's, building's or effect's frames are a ZIP
//!   (`...\UNITS\MTNK.ZIP`, `STRUCTURES`, `VFX`; the helicopters' rotors in
//!   `TEXTURES_COMMON_SRGB.MEG`), of TGA pictures numbered as the classic
//!   shape's frames (`mtnk-0000.tga` is `MTNK.SHP`'s frame 0), each with a
//!   `.meta` (`{"size":[192,192],"crop":[59,57,134,152]}`): the picture is
//!   the `crop` rectangle of a `size` canvas, which is the classic frame
//!   scaled up and rounded, with the same top-left corner.
//! - Terrain is a DDS picture a frame, canvas-sized:
//!   `...\TERRAIN\TEMPERATE\T01\T01.TEM-0000.DDS` (a tree), a template's
//!   cells by icon number (`CLEAR1.TEM-0005.DDS`), animated water with a
//!   step on the end (`W1.TEM-0000-06.DDS`, `SH10.TEM-0003-0005.DDS`).
//!   Outside Temperate the folders have the theater's suffix
//!   (`WINTER\SH10.WIN\`).
//! - House colours: the art paints them green (hues between two colours,
//!   `Data/XML/CNCTDTEAMCOLORS.XML` in `CONFIG.MEG`), and each house turns
//!   that green its own way (a hue, saturation and value shift).
//!
//! Nothing of this is in the repository; it's read from the player's install.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use td_data::{OVERLAYS, SMUDGES, TEMPLATES, Theater};
use td_formats::meg::{Meg, normal};
use td_formats::shp::Shp;
use td_formats::zip::Zip;
use td_sim::sprites::Art;

use td_sim::map::{MAP_CELL_H, MAP_CELL_W};
use td_sim::world::World;

use crate::scenario_map::{CELL_PIXELS, ShapeRef, TheaterArt};

/// Remastered pixels a cell, each way (the classic art has 24).
pub const HD_CELL: usize = 128;

const TD: &str = "DATA\\ART\\TEXTURES\\SRGB\\TIBERIAN_DAWN";
const COMMON: &str = "DATA\\ART\\TEXTURES\\SRGB\\COMMON";

/// One frame of Remastered art.
#[derive(Debug, Clone)]
pub struct HdFrame {
    /// The picture, RGBA rows from the top.
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The canvas it's cut from (the classic frame, scaled up), and where in
    /// it the picture's top-left corner is.
    pub canvas: (u32, u32),
    pub offset: (u32, u32),
}

/// How a house turns the art's green. All of it is of linear colour (as
/// the Remaster's shaders see its sRGB pictures), not of the pictures'
/// sRGB numbers: the art's green is a hue of 0.33 so, and GDI's 0.777 turns
/// it to the gold of its radar colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeamColor {
    /// The green's hue band, in turns (0 to 1).
    pub hue_low: f32,
    pub hue_high: f32,
    /// Added to the hue (in turns), the saturation and the value.
    pub shift: [f32; 3],
}

/// An archive of the Remaster's.
pub(crate) struct Archive {
    meg: Meg,
    by_name: HashMap<String, usize>,
    file: BufReader<File>,
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let mut file = BufReader::new(
            File::open(path).with_context(|| format!("opening {}", path.display()))?,
        );
        let meg = Meg::read_index(&mut file).with_context(|| path.display().to_string())?;
        let by_name = meg
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (normal(&e.name), i))
            .collect();
        Ok(Self { meg, by_name, file })
    }

    /// Each file's name, and where its bytes are in the archive.
    pub(crate) fn files(&self) -> impl Iterator<Item = (&str, u64, u64)> {
        self.meg
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.start, e.size))
    }

    pub(crate) fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let &i = self.by_name.get(&normal(path))?;
        Meg::read(&self.meg.entries[i], &mut self.file).ok()
    }

    /// Part of a file, for one too big to read whole.
    pub(crate) fn read_part(&mut self, path: &str, at: u64, length: usize) -> Option<Vec<u8>> {
        let &i = self.by_name.get(&normal(path))?;
        let entry = &self.meg.entries[i];
        if at + length as u64 > entry.size {
            return None;
        }
        self.file.seek(SeekFrom::Start(entry.start + at)).ok()?;
        let mut bytes = vec![0; length];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
}

/// The Remaster's art, as far as it's been asked for.
pub struct RemasterArt {
    td: Archive,
    common: Option<Archive>,
    /// Each object's ZIP by name (`MTNK`), none if it has none.
    zips: HashMap<String, Option<Zip>>,
    /// Each frame asked for, by name and number.
    frames: HashMap<(String, u16), Option<Arc<HdFrame>>>,
    teams: HashMap<String, TeamColor>,
}

impl RemasterArt {
    /// The frames asked for that it hasn't got (drawn in the classic art),
    /// as `NAME FRAME`, sorted.
    pub fn missing(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .frames
            .iter()
            .filter(|(_, found)| found.is_none())
            .map(|((name, frame), _)| format!("{name} {frame}"))
            .collect();
        out.sort();
        out
    }
}

impl RemasterArt {
    /// The Remaster's `Data` folder, from the classic data folder
    /// (`Data/CNCDATA/TIBERIAN_DAWN`), if it holds the art.
    pub fn find(classic_data: &Path) -> Option<PathBuf> {
        classic_data
            .ancestors()
            .find(|dir| dir.join("TEXTURES_TD_SRGB.MEG").is_file())
            .map(Path::to_path_buf)
    }

    /// Opens the art in the Remaster's `Data` folder.
    pub fn open(data: &Path) -> Result<Self> {
        let td = Archive::open(&data.join("TEXTURES_TD_SRGB.MEG"))?;
        let common = Archive::open(&data.join("TEXTURES_COMMON_SRGB.MEG")).ok();
        let teams = Archive::open(&data.join("CONFIG.MEG"))
            .ok()
            .and_then(|mut config| config.read("DATA\\XML\\CNCTDTEAMCOLORS.XML"))
            .map(|xml| team_colors(&String::from_utf8_lossy(&xml)))
            .unwrap_or_default();
        Ok(Self {
            td,
            common,
            zips: HashMap::new(),
            frames: HashMap::new(),
            teams,
        })
    }

    /// How many files the art has.
    pub fn len(&self) -> usize {
        self.td.meg.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.td.meg.entries.is_empty()
    }

    /// A team colour by name (`GOOD`, `BAD_UNIT`, ...).
    pub fn team(&self, name: &str) -> Option<TeamColor> {
        self.teams.get(name).copied()
    }

    /// The frame of an object's or a terrain thing's art, if the Remaster has
    /// it. The theater's terrain is looked for first, for a name in both.
    pub fn frame(&mut self, theater: Theater, name: &str, frame: u16) -> Option<Arc<HdFrame>> {
        let key = (name.to_ascii_uppercase(), frame);
        if let Some(found) = self.frames.get(&key) {
            return found.clone();
        }
        let found = self
            .terrain_frame(theater, name, frame)
            .or_else(|| self.zip_frame(name, frame))
            .map(Arc::new);
        self.frames.insert(key, found.clone());
        found
    }

    /// The ground of the cells `x..x+width`, `y..y+height` at
    /// [`HD_CELL`] pixels a cell, RGBA: as
    /// [`render_ground`](crate::scenario_map::render_ground) draws it, each
    /// cell's template, smudge and overlay, in the Remaster's art where it has
    /// it, and otherwise the classic art scaled up.
    pub fn ground(
        &mut self,
        map: &World,
        art: &TheaterArt,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> (u32, u32, Vec<u8>) {
        let theater = map.theater;
        let mut page = Canvas {
            x: x * HD_CELL as i32,
            y: y * HD_CELL as i32,
            width: width as usize * HD_CELL,
            height: height as usize * HD_CELL,
            rgba: vec![0; width as usize * height as usize * HD_CELL * HD_CELL * 4],
        };
        // Opaque black under it all, as the classic page starts.
        for px in page.rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let (w, h) = (i32::from(MAP_CELL_W), i32::from(MAP_CELL_H));
        let cells = || {
            ((y - 1).max(0)..(y + height + 1).min(h)).flat_map(move |cy| {
                ((x - 1).max(0)..(x + width + 1).min(w)).map(move |cx| (cx, cy))
            })
        };
        for (cx, cy) in cells() {
            let i = (cy * w + cx) as usize;
            let cell = &map.cells[i];
            let (x0, y0) = (cx * HD_CELL as i32, cy * HD_CELL as i32);
            let (ttype, icon) = cell.drawn_template(i as u16);
            let name = TEMPLATES.get(usize::from(ttype)).map(|t| t.name);
            match name.and_then(|n| self.frame(theater, n, u16::from(icon))) {
                Some(hd) => page.draw(&hd, x0, y0),
                None => {
                    if let Some(stamp) = art.set(ttype).and_then(|s| s.stamp(icon)) {
                        page.draw_classic(
                            art,
                            stamp.pixels,
                            CELL_PIXELS,
                            x0,
                            y0,
                            stamp.transparent,
                        );
                    }
                }
            }
            if let Ok(id) = usize::try_from(cell.smudge)
                && let Some(smudge) = SMUDGES.get(id)
            {
                let frame = u16::from(cell.smudge_data);
                match self.frame(theater, smudge.name, frame) {
                    Some(hd) => page.draw(&hd, x0, y0),
                    None => {
                        if let Some(shape) = art.smudge(cell.smudge) {
                            page.draw_shape(art, shape, frame, x0, y0);
                        }
                    }
                }
            }
            if let Ok(id) = usize::try_from(cell.overlay)
                && let Some(overlay) = OVERLAYS.get(id)
                && let Some(shape) = art.overlay(cell.overlay)
            {
                // Centred on the cell's middle, by half the classic shape's
                // size, as the classic art is.
                let half = CELL_PIXELS as i32 / 2;
                let left = hd_pixels(half - i32::from(shape.width()) / 2);
                let top = hd_pixels(half - i32::from(shape.height()) / 2);
                let frame = u16::from(cell.overlay_data);
                match self.frame(theater, overlay.name, frame) {
                    Some(hd) => page.draw(&hd, x0 + left, y0 + top),
                    None => page.draw_shape(art, shape, frame, x0 + left, y0 + top),
                }
            }
        }
        (page.width as u32, page.height as u32, page.rgba)
    }

    /// A frame from an object's ZIP.
    fn zip_frame(&mut self, name: &str, frame: u16) -> Option<HdFrame> {
        let key = name.to_ascii_uppercase();
        if !self.zips.contains_key(&key) {
            let mut bytes = None;
            for folder in ["UNITS", "STRUCTURES", "VFX"] {
                bytes = self.td.read(&format!("{TD}\\{folder}\\{key}.ZIP"));
                if bytes.is_some() {
                    break;
                }
            }
            if bytes.is_none()
                && let Some(common) = &mut self.common
            {
                bytes = common.read(&format!("{COMMON}\\VFX\\{key}.ZIP"));
            }
            // A new unit's comes with rustydawn.
            let zip = match bytes {
                Some(b) => Zip::from_bytes(b).ok(),
                None => crate::expansion::art(&key),
            };
            self.zips.insert(key.clone(), zip);
        }
        let zip = self.zips.get(&key)?.as_ref()?;
        crate::expansion::picture(zip, &key, frame).or_else(|| picture_in(zip, &key, frame))
    }

    /// A terrain frame: a tree's, a smudge's, an overlay's, or a template's
    /// cell (by icon). Animated water's first step.
    pub fn terrain_frame(&mut self, theater: Theater, name: &str, frame: u16) -> Option<HdFrame> {
        let dir = theater_folder(theater)?;
        let name = name.to_ascii_uppercase();
        let suffix = theater.suffix();
        // Temperate's folders are the names alone, the others' have the
        // theater's suffix (`SH10.WIN`).
        let folder = match theater {
            Theater::Temperate => name.clone(),
            _ => format!("{name}.{suffix}"),
        };
        let base = format!("{TD}\\TERRAIN\\{dir}\\{folder}\\{name}.{suffix}-{frame:04}");
        // Animated (the shore's water): the first of its steps, numbered in
        // two digits or in four.
        // One (TI8) leaves the theater out of its files' names.
        let bytes = ["", "-00", "-0000"]
            .iter()
            .find_map(|step| self.td.read(&format!("{base}{step}.DDS")))
            .or_else(|| {
                self.td.read(&format!(
                    "{TD}\\TERRAIN\\{dir}\\{folder}\\{name}-{frame:04}.DDS"
                ))
            })?;
        let picture = td_formats::dds::decode(&bytes).ok()?;
        Some(HdFrame {
            width: picture.width,
            height: picture.height,
            canvas: (picture.width, picture.height),
            offset: (0, 0),
            rgba: picture.pixels,
        })
    }
}

/// A frame in an object's ZIP.
pub(crate) fn picture_in(zip: &Zip, name: &str, frame: u16) -> Option<HdFrame> {
    let stem = format!("{}-{frame:04}", name.to_ascii_lowercase());
    let tga = zip.read(zip.find(&format!("{stem}.tga"))?).ok()?;
    let picture = td_formats::tga::decode(&tga).ok()?;
    let meta = zip
        .find(&format!("{stem}.meta"))
        .and_then(|e| zip.read(e).ok())
        .and_then(|m| serde_json::from_slice::<Meta>(&m).ok());
    let (canvas, offset) = match meta {
        Some(Meta { size, crop }) => ((size[0], size[1]), (crop[0], crop[1])),
        None => ((picture.width, picture.height), (0, 0)),
    };
    Some(HdFrame {
        width: picture.width,
        height: picture.height,
        rgba: picture.pixels,
        canvas,
        offset,
    })
}

/// Classic pixels in Remastered ones: 16/3 as many, rounded.
pub fn hd_pixels(classic: i32) -> i32 {
    (classic * 16 + if classic < 0 { -1 } else { 1 }) / 3
}

/// A picture being drawn on, in Remastered pixels.
struct Canvas {
    /// Its top-left corner on the map.
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    /// Draws a frame (its canvas's top-left corner at `x`, `y`), blended
    /// over what's there.
    fn draw(&mut self, frame: &HdFrame, x: i32, y: i32) {
        let (left, top) = (
            x + frame.offset.0 as i32 - self.x,
            y + frame.offset.1 as i32 - self.y,
        );
        for row in 0..frame.height as i32 {
            let py = top + row;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            for col in 0..frame.width as i32 {
                let px = left + col;
                if px < 0 || px >= self.width as i32 {
                    continue;
                }
                let s = ((row * frame.width as i32 + col) * 4) as usize;
                let d = (py as usize * self.width + px as usize) * 4;
                blend(&mut self.rgba[d..d + 4], &frame.rgba[s..s + 4]);
            }
        }
    }

    /// Draws classic palette pixels (`width` a row), scaled up.
    fn draw_classic(
        &mut self,
        art: &TheaterArt,
        pixels: &[u8],
        width: usize,
        x: i32,
        y: i32,
        transparent: bool,
    ) {
        let height = pixels.len() / width.max(1);
        let (w, h) = (hd_pixels(width as i32), hd_pixels(height as i32));
        for row in 0..h {
            let py = y + row - self.y;
            if py < 0 || py >= self.height as i32 {
                continue;
            }
            for col in 0..w {
                let px = x + col - self.x;
                if px < 0 || px >= self.width as i32 {
                    continue;
                }
                let sx = (col as usize * 3 / 16).min(width - 1);
                let sy = (row as usize * 3 / 16).min(height - 1);
                let p = pixels[sy * width + sx];
                if transparent && p == 0 {
                    continue;
                }
                let [r, g, b] = art.palette.rgb8(p);
                let d = (py as usize * self.width + px as usize) * 4;
                self.rgba[d..d + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }

    /// Draws a classic shape's frame, scaled up (colour 0 see-through).
    fn draw_shape(&mut self, art: &TheaterArt, shape: &Shp, frame: u16, x: i32, y: i32) {
        if frame >= shape.frame_count() {
            return;
        }
        if let Ok(pixels) = shape.frame(frame) {
            self.draw_classic(art, &pixels, usize::from(shape.width()), x, y, true);
        }
    }
}

/// `src` over `dst`, both straight RGBA.
pub fn blend(dst: &mut [u8], src: &[u8]) {
    let a = u32::from(src[3]);
    if a == 0 {
        return;
    }
    if a == 255 {
        dst.copy_from_slice(src);
        return;
    }
    let da = u32::from(dst[3]);
    // The result's alpha, out of 255 × 255.
    let out = a * 255 + da * (255 - a);
    for c in 0..3 {
        let v = (u32::from(src[c]) * a * 255 + u32::from(dst[c]) * da * (255 - a)) / out.max(1);
        dst[c] = v as u8;
    }
    dst[3] = (out / 255) as u8;
}

/// A frame's `.meta`.
#[derive(serde::Deserialize)]
struct Meta {
    size: [u32; 2],
    crop: [u32; 4],
}

/// The Remaster's folder for a theater's terrain.
fn theater_folder(theater: Theater) -> Option<&'static str> {
    match theater {
        Theater::Temperate => Some("TEMPERATE"),
        Theater::Desert => Some("DESERT"),
        Theater::Winter => Some("WINTER"),
        Theater::Jungle => None,
    }
}

/// The name of a shape's Remastered art: the classic shape file's, without
/// its extension (`MTNK`, `NUKEMAKE`, `T01`).
pub fn art_name(shape: ShapeRef) -> Option<String> {
    let name = match shape {
        ShapeRef::Terrain(id) => td_data::TERRAINS
            .get(usize::try_from(id).ok()?)?
            .name
            .to_string(),
        ShapeRef::Object(art) => match art {
            Art::Building(id) => td_data::BUILDINGS
                .get(usize::try_from(id).ok()?)?
                .name
                .to_string(),
            Art::BuildUp(id) => format!(
                "{}MAKE",
                td_data::BUILDINGS.get(usize::try_from(id).ok()?)?.name
            ),
            Art::Unit(id) => td_data::UNITS
                .get(usize::try_from(id).ok()?)?
                .name
                .to_string(),
            Art::Infantry(id) => td_data::INFANTRY
                .get(usize::try_from(id).ok()?)?
                .name
                .to_string(),
            Art::Aircraft(id) => td_data::AIRCRAFT
                .get(usize::try_from(id).ok()?)?
                .name
                .to_string(),
            Art::Anim(id) => td_data::ANIMS
                .get(usize::try_from(id).ok()?)?
                .name
                .to_string(),
            Art::Bullet(id) => td_data::BULLETS
                .get(usize::from(id))?
                .ini_name
                .to_ascii_uppercase(),
            Art::Wake => "WAKE".into(),
            Art::WarFactoryDoor => "WEAP2".into(),
            Art::Select => "SELECT".into(),
            Art::Pips => "PIPS".into(),
            Art::RightRotor => "RROTOR".into(),
            Art::LeftRotor => "LROTOR".into(),
        },
    };
    Some(name)
}

/// The team colour drawn for a classic colour remap
/// ([`House::remap`](td_sim::house::House::remap)): GDI's gold, Nod's
/// blue-grey vehicles and red buildings, and the other houses'.
pub fn team_of_remap(remap: &str) -> Option<&'static str> {
    Some(match remap {
        "gold" => "GOOD",
        "ltblue" => "BAD_UNIT",
        "red" => "BAD_STRUCTURE",
        "none" => "NEUTRAL",
        "orange" => "MULTI2",
        "green" => "MULTI3",
        "blue" => "MULTI4",
        _ => return None,
    })
}

/// Turns the art's green into a team's colour.
pub fn recolor(rgba: &mut [u8], team: &TeamColor) {
    let linear: [f32; 256] = std::array::from_fn(|i| to_linear(i as f32 / 255.0));
    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] == 0 {
            continue;
        }
        let [h, s, v] = to_hsv([px[0], px[1], px[2]].map(|c| linear[usize::from(c)]));
        if s < 0.15 || v < 0.002 || h < team.hue_low || h > team.hue_high {
            continue;
        }
        let h = (h + team.shift[0]).rem_euclid(1.0);
        let s = (s + team.shift[1]).clamp(0.0, 1.0);
        let v = (v + team.shift[2]).clamp(0.0, 1.0);
        let rgb = from_hsv([h, s, v]).map(|c| (to_srgb(c) * 255.0).round().clamp(0.0, 255.0) as u8);
        px[..3].copy_from_slice(&rgb);
    }
}

/// An sRGB level (0 to 1) as linear light.
fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light (0 to 1) as an sRGB level.
fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// RGB (0 to 1) to hue (in turns), saturation and value.
fn to_hsv([r, g, b]: [f32; 3]) -> [f32; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    [h, s, max]
}

fn from_hsv([h, s, v]: [f32; 3]) -> [f32; 3] {
    let c = v * s;
    let h6 = h * 6.0;
    let x = c * (1.0 - (h6.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h6 as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// The team colours in `CNCTDTEAMCOLORS.XML`, by name. A team's green is
/// the hues between its `LowerBounds` and `UpperBounds` colours.
pub fn team_colors(xml: &str) -> HashMap<String, TeamColor> {
    let mut out = HashMap::new();
    for part in xml.split("<TeamColorTypeClass").skip(1) {
        let Some(name) = part
            .split("Name=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
        else {
            continue;
        };
        let (Some(low), Some(high), Some(shift)) = (
            triple(part, "LowerBounds", ["R", "G", "B"]),
            triple(part, "UpperBounds", ["R", "G", "B"]),
            triple(part, "HSVShift", ["X", "Y", "Z"]),
        ) else {
            continue;
        };
        let rgb = |c: [f32; 3]| c.map(|v| v.clamp(0.0, 1.0));
        let (a, b) = (to_hsv(rgb(low))[0], to_hsv(rgb(high))[0]);
        out.insert(
            name.to_string(),
            TeamColor {
                hue_low: a.min(b),
                hue_high: a.max(b),
                shift,
            },
        );
    }
    out
}

/// Three numbers in an element: `<Tag><R>..</R><G>..</G><B>..</B></Tag>`.
fn triple(xml: &str, tag: &str, names: [&str; 3]) -> Option<[f32; 3]> {
    let inner = xml
        .split(&format!("<{tag}>"))
        .nth(1)?
        .split(&format!("</{tag}>"))
        .next()?;
    let mut out = [0.0; 3];
    for (o, n) in out.iter_mut().zip(names) {
        *o = inner
            .split(&format!("<{n}>"))
            .nth(1)?
            .split(&format!("</{n}>"))
            .next()?
            .trim()
            .parse()
            .ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<CNCTDTeamColors>
	<TeamColorTypeClass Name="BASE_TEAM">
		<ColorTexture>TeamColorLarge.tga</ColorTexture>
	</TeamColorTypeClass>
	<TeamColorTypeClass Name="GOOD" Variant="BASE_TEAM">
		<LowerBounds><R>0.26</R><G>1</G><B>0</B></LowerBounds>
		<UpperBounds><R>0</R><G>1</G><B>0.22</B></UpperBounds>
		<HSVShift><X>0.777</X><Y>-0.196</Y><Z>-0</Z></HSVShift>
	</TeamColorTypeClass>
</CNCTDTeamColors>"#;

    #[test]
    fn green_turns_gold_for_gdi() {
        let teams = team_colors(XML);
        assert_eq!(teams.len(), 1, "the base has no colours");
        let good = teams["GOOD"];
        assert!((good.hue_low - 0.29).abs() < 0.01 && (good.hue_high - 0.37).abs() < 0.01);
        // The art's green (a hue of 0.30 in sRGB numbers, 0.33 in linear
        // light), a green outside the band, and grey.
        let mut rgba = [60, 200, 30, 255, 0, 200, 200, 255, 90, 90, 90, 255];
        recolor(&mut rgba, &good);
        let [h, s, _] = to_hsv([rgba[0], rgba[1], rgba[2]].map(|c| f32::from(c) / 255.0));
        assert!((0.11..0.14).contains(&h), "gold, not {h}");
        assert!(s > 0.4, "{s}");
        assert_eq!(&rgba[4..], &[0, 200, 200, 255, 90, 90, 90, 255]);
    }

    #[test]
    fn classic_pixels_scale_up_rounded() {
        assert_eq!(hd_pixels(24), 128);
        assert_eq!(hd_pixels(36), 192);
        assert_eq!(hd_pixels(50), 267);
        assert_eq!(hd_pixels(-6), -32);
    }

    #[test]
    fn half_see_through_blends() {
        let mut dst = [0, 0, 0, 255];
        blend(&mut dst, &[255, 255, 255, 128]);
        assert_eq!(dst, [128, 128, 128, 255]);
        let mut clear = [0, 0, 0, 0];
        blend(&mut clear, &[200, 100, 0, 128]);
        assert_eq!(clear, [200, 100, 0, 128]);
    }

    #[test]
    fn hsv_round_trips() {
        for c in [
            [1.0, 0.0, 0.0],
            [0.05, 0.8, 0.35],
            [0.98, 0.98, 0.98],
            [0.0; 3],
        ] {
            let back = from_hsv(to_hsv(c));
            assert!(
                back.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-5),
                "{c:?}"
            );
        }
    }

    #[test]
    fn shapes_are_named_as_the_classic_files() {
        let mtnk = td_data::UNITS
            .iter()
            .position(|u| u.name == "MTNK")
            .unwrap() as i8;
        assert_eq!(
            art_name(ShapeRef::Object(Art::Unit(mtnk))).as_deref(),
            Some("MTNK")
        );
        let nuke = td_data::BUILDINGS
            .iter()
            .position(|b| b.name == "NUKE")
            .unwrap() as i8;
        assert_eq!(
            art_name(ShapeRef::Object(Art::BuildUp(nuke))).as_deref(),
            Some("NUKEMAKE")
        );
    }
}
