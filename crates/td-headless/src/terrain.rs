//! `td-headless map ...`: rendering scenario terrain and checking every map loads.

use std::path::Path;

use anyhow::Result;
use td_assets::GameData;
use td_assets::scenario_map::{CELL_PIXELS, TheaterArt, load_map, render_map};
use td_data::Theater;

use crate::shapes::write_png;

pub fn png(
    data: &mut GameData,
    scenario: &str,
    full: bool,
    seed: u32,
    scale: u32,
    out: &Path,
) -> Result<()> {
    let (map, art) = load_map(data, scenario, seed)?;
    let pal = &art.palette;
    let page = render_map(&map, &art);
    let page_w = page.width;

    let b = map.bounds;
    let inside = |cx: usize, cy: usize| {
        let (cx, cy) = (cx as i32, cy as i32);
        cx >= b.x && cx < b.x + b.width && cy >= b.y && cy < b.y + b.height
    };
    let (cx0, cy0, cw, ch) = if full {
        (0, 0, 64, 64)
    } else {
        (
            b.x as usize,
            b.y as usize,
            b.width as usize,
            b.height as usize,
        )
    };
    let (w, h) = (cw * CELL_PIXELS, ch * CELL_PIXELS);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (cx0 * CELL_PIXELS + x, cy0 * CELL_PIXELS + y);
            let [mut r, mut g, mut bl] = pal.rgb8(page.pixels[py * page_w + px]);
            if full && !inside(px / CELL_PIXELS, py / CELL_PIXELS) {
                // Outside the playable area: darkened (a presentation aid only).
                (r, g, bl) = (r / 3, g / 3, bl / 3);
            }
            rgba.extend_from_slice(&[r, g, bl, 255]);
        }
    }
    let (rgba, w, h) = crate::shapes::upscale(rgba, w as u32, h as u32, scale.max(1));
    write_png(out, w, h, &rgba)?;
    println!(
        "{}: {scenario}, {} theater, playable {}×{} cells at ({}, {}), map CRC {:08X}",
        out.display(),
        map.theater.name(),
        b.width,
        b.height,
        b.x,
        b.y,
        map.crc
    );
    Ok(())
}

/// Loads every template in every theater, and every scenario map in the archives.
pub fn check(data: &mut GameData) -> Result<()> {
    for theater in [Theater::Desert, Theater::Temperate, Theater::Winter] {
        let art = TheaterArt::load(data, theater)?;
        let loaded = art.loaded();
        let list = |names: &[String]| {
            if names.is_empty() {
                "none".to_string()
            } else {
                names.join(" ")
            }
        };
        println!(
            "{}: {loaded} template icon sets; listed but absent: {}; absent shapes: {}; \
             absent object shapes: {}",
            theater.name(),
            list(&art.missing),
            list(&art.missing_shapes),
            list(&art.missing_objects)
        );
    }
    let scenarios = scenario_names(data);
    let mut ok = 0;
    let (mut units, mut infantry, mut buildings) = (0, 0, 0);
    for s in &scenarios {
        match load_map(data, s, 0) {
            Ok((map, _)) => {
                ok += 1;
                units += map.units.len();
                infantry += map.infantry.len();
                buildings += map.buildings.len();
            }
            Err(e) => println!("FAIL {s}: {e:#}"),
        }
    }
    println!(
        "{ok} of {} scenario maps loaded, placing {units} units, {infantry} infantry \
         and {buildings} buildings",
        scenarios.len()
    );
    Ok(())
}

/// Every scenario with a map in the archives (a `.BIN`), sorted.
fn scenario_names(data: &GameData) -> Vec<String> {
    let mut scenarios: Vec<String> = data
        .named_entries()
        .into_iter()
        .filter_map(|(_, name)| name.strip_suffix(".BIN").map(str::to_string))
        .collect();
    scenarios.sort();
    scenarios.dedup();
    scenarios
}

/// Prints the scenario names, one per line; `campaign` keeps only the single-player
/// ones (SCG, SCB, SCJ), which the oracle driver can start.
pub fn list(data: &GameData, campaign: bool) {
    for name in scenario_names(data) {
        if !campaign || ["SCG", "SCB", "SCJ"].iter().any(|p| name.starts_with(p)) {
            println!("{name}");
        }
    }
}
