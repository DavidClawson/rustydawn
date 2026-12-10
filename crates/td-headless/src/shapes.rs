//! `td-headless shp ...`: inspecting and rendering keyframe shapes.

use std::path::Path;

use anyhow::{Context, Result};
use td_formats::{Palette, Shp, ShpError, parse_shape_block};

use td_assets::GameData;

pub fn info(data: &mut GameData, name: &str) -> Result<()> {
    let shp = Shp::from_bytes(data.read(name)?)?;
    let h = shp.header();
    println!(
        "{name}: {} frames, {}×{}, largest frame {} bytes, flags {:#x}",
        h.frames, h.width, h.height, h.largest_frame_size, h.flags
    );
    let mut kinds = std::collections::BTreeMap::new();
    for f in 0..shp.frame_count() {
        *kinds.entry(shp.frame_flags(f)?).or_insert(0) += 1;
    }
    for (flags, n) in kinds {
        let kind = match flags {
            0x80 => "key frame",
            0x40 => "key delta",
            0x20 => "delta",
            _ => "other",
        };
        println!("  {n:>4} × {kind} ({flags:#04x})");
    }
    Ok(())
}

/// Renders frames as a contact sheet: a grid, `cols` wide, with a 1-pixel gap.
/// Index 0 (transparent) and the gaps are written with alpha 0.
pub fn png(
    data: &mut GameData,
    name: &str,
    palette: &str,
    frames: Option<(u16, u16)>,
    cols: u16,
    scale: u32,
    out: &Path,
) -> Result<()> {
    let bytes = data.read(name)?;
    let pal = Palette::from_bytes(&data.read(palette)?)?;
    // Each frame's size and palette indices. MOUSE.SHP is the older shape-block
    // format, without a keyframe header, and its shapes vary in size.
    let shapes: Vec<(u32, u32, Vec<u8>)> = match Shp::from_bytes(bytes.clone()) {
        Ok(shp) => {
            let (fw, fh) = (u32::from(shp.width()), u32::from(shp.height()));
            (0..shp.frame_count())
                .map(|f| {
                    let pixels = shp.frame(f).with_context(|| format!("{name} frame {f}"))?;
                    Ok((fw, fh, pixels))
                })
                .collect::<Result<_>>()?
        }
        Err(ShpError::EmptySize { .. }) => parse_shape_block(&bytes)?
            .into_iter()
            .map(|s| (s.width as u32, s.height as u32, s.pixels))
            .collect(),
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(!shapes.is_empty(), "{name} has no frames");
    let total = u16::try_from(shapes.len()).unwrap_or(u16::MAX);
    let (first, last) = frames.unwrap_or((0, total - 1));
    let last = last.min(total - 1);
    let count = u32::from(last - first + 1);
    let cols = u32::from(cols).min(count).max(1);
    let rows = count.div_ceil(cols);
    let shown = &shapes[usize::from(first)..=usize::from(last)];
    let fw = shown.iter().map(|s| s.0).max().unwrap_or(1);
    let fh = shown.iter().map(|s| s.1).max().unwrap_or(1);
    let (cell_w, cell_h) = (fw + 1, fh + 1);
    let (w, h) = (cols * cell_w - 1, rows * cell_h - 1);

    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (i, (sw, sh, pixels)) in shown.iter().enumerate() {
        let colours = pal.to_rgba(pixels, true);
        let (cx, cy) = ((i as u32 % cols) * cell_w, (i as u32 / cols) * cell_h);
        for y in 0..*sh {
            let src = (y * sw * 4) as usize..((y + 1) * sw * 4) as usize;
            let dst = (((cy + y) * w + cx) * 4) as usize;
            rgba[dst..dst + src.len()].copy_from_slice(&colours[src]);
        }
    }
    let (rgba, w, h) = upscale(rgba, w, h, scale.max(1));
    write_png(out, w, h, &rgba)?;
    println!(
        "{}: frames {first}-{last} of {name}, {w}×{h}",
        out.display()
    );
    Ok(())
}

/// Decodes every frame of every shape in the archives, reporting failures.
pub fn check(data: &mut GameData) -> Result<()> {
    let shape_exts = [".SHP", ".TEM", ".DES", ".WIN"];
    let (mut ok, mut frames, mut other, mut failed) = (0, 0u32, 0, 0);
    let mut largest = (0usize, String::new());
    for (archive, name) in data.named_entries() {
        if !shape_exts.iter().any(|e| name.ends_with(e)) {
            continue;
        }
        // Terrain templates share the theater extensions, and MOUSE.SHP uses the
        // older shape-block format; neither has a keyframe header.
        let shp = match Shp::from_bytes(data.read_from(&archive, &name)?) {
            Ok(shp) => shp,
            Err(ShpError::EmptySize { .. } | ShpError::TooShort(_)) => {
                other += 1;
                continue;
            }
            Err(e) => {
                failed += 1;
                println!("FAIL {archive}/{name}: {e}");
                continue;
            }
        };
        match (0..shp.frame_count()).try_for_each(|f| shp.frame(f).map(drop)) {
            Ok(()) => {
                ok += 1;
                frames += u32::from(shp.frame_count());
                if shp.frame_len() > largest.0 {
                    largest = (
                        shp.frame_len(),
                        format!("{archive}/{name} {}×{}", shp.width(), shp.height()),
                    );
                }
            }
            Err(e) => {
                failed += 1;
                println!("FAIL {archive}/{name}: {e}");
            }
        }
    }
    println!("{ok} shapes decoded ({frames} frames), {failed} failed, {other} not keyframe shapes");
    println!("largest frame: {} pixels ({})", largest.0, largest.1);
    Ok(())
}

pub fn upscale(rgba: Vec<u8>, w: u32, h: u32, scale: u32) -> (Vec<u8>, u32, u32) {
    if scale == 1 {
        return (rgba, w, h);
    }
    let (sw, sh) = (w * scale, h * scale);
    let mut out = vec![0u8; (sw * sh * 4) as usize];
    for y in 0..sh {
        for x in 0..sw {
            let s = (((y / scale) * w + x / scale) * 4) as usize;
            let d = ((y * sw + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (out, sw, sh)
}

pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let file =
        std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}
