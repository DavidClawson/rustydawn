//! `td-headless map ...`: rendering scenario terrain and checking every map loads.

use std::path::Path;

use anyhow::Result;
use td_assets::GameData;
use td_assets::editor::MapDoc;
use td_assets::editor_objects::Kind;
use td_assets::scenario_map::{CELL_PIXELS, TheaterArt, load_map, render_map};
use td_data::Theater;
use td_sim::coord::coord_cell;
use td_sim::team::TeamType;
use td_sim::trigger::TriggerLine;
use td_sim::world::World;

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
pub fn check(data: &mut GameData, list_problems: bool) -> Result<()> {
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
    let (mut ok, mut same, mut things) = (0, 0, 0);
    let (mut triggers, mut teams, mut complaints) = (0, 0, 0);
    let (mut units, mut infantry, mut buildings) = (0, 0, 0);
    for s in &scenarios {
        match load_map(data, s, 0) {
            Ok((map, _)) => {
                ok += 1;
                units += map.units.len();
                infantry += map.infantry.len();
                buildings += map.buildings.len();
                // Opened in the editor and written back, it's the same map.
                let (ini, bin) = (
                    data.read(&format!("{s}.INI"))?,
                    data.read(&format!("{s}.BIN"))?,
                );
                let doc = MapDoc::from_bytes(&ini, Some(&bin));
                if doc.ini_bytes() == ini && doc.bin_bytes() == bin {
                    same += 1;
                } else {
                    println!("{s}: the editor writes it back differently");
                }
                // Its triggers and teams, written anew, mean the same.
                for name in doc.triggers() {
                    triggers += 1;
                    if let Some(line) = doc.trigger(&name)
                        && TriggerLine::parse(&line.to_line()) != line
                    {
                        println!("{s}: trigger {name} changes when it's written");
                    }
                }
                for name in doc.teams() {
                    teams += 1;
                    if let Some(team) = doc.team(&name)
                        && TeamType::from_line(&name, &team.to_line()) != team
                    {
                        println!("{s}: team {name} changes when it's written");
                    }
                }
                let problems = doc.problems();
                complaints += problems.len();
                if list_problems {
                    for p in problems {
                        println!("{s}: {p}");
                    }
                }
                // And it sees the things on it that the game does.
                for (kind, editor, game) in things_in_both(&doc, &map) {
                    things += game.len();
                    if editor != game {
                        let only = |a: &[(String, i32)], b: &[(String, i32)]| {
                            let mut a = a.to_vec();
                            a.retain(|t| !b.contains(t));
                            a
                        };
                        println!(
                            "{s}: {}: only the editor has {:?}, only the game {:?}",
                            kind.section(),
                            only(&editor, &game),
                            only(&game, &editor)
                        );
                    }
                }
            }
            Err(e) => println!("FAIL {s}: {e:#}"),
        }
    }
    println!(
        "{ok} of {} scenario maps loaded, placing {units} units, {infantry} infantry \
         and {buildings} buildings",
        scenarios.len()
    );
    println!("{same} of them are the same after the editor opens and writes them");
    println!(
        "{triggers} triggers and {teams} teams read and written; the editor finds \
         {complaints} things wrong with the missions"
    );
    println!("{things} units, soldiers, buildings and trees on them compared with the editor's");
    Ok(())
}

/// Things on a map: each one's type and cell.
type Placed = Vec<(String, i32)>;

/// The units, soldiers, buildings and trees on a map, as the editor reads
/// them from its files and as the game has loaded them.
fn things_in_both(doc: &MapDoc, map: &World) -> [(Kind, Placed, Placed); 4] {
    let editor = |kind: Kind| -> Placed {
        let mut things: Placed = doc
            .things(kind)
            .into_iter()
            .map(|t| (t.name, t.y * 64 + t.x))
            .collect();
        things.sort();
        things
    };
    let sorted = |mut things: Placed| {
        things.sort();
        things
    };
    let cell = |coord| i32::from(coord_cell(coord));
    let units = map.units.values();
    let soldiers = map.infantry.values();
    let buildings = map.buildings.values();
    let trees = map.terrains.values();
    [
        (
            Kind::Vehicle,
            editor(Kind::Vehicle),
            sorted(
                units
                    .map(|u| (u.class().name.into(), cell(u.coord)))
                    .collect(),
            ),
        ),
        (
            Kind::Soldier,
            editor(Kind::Soldier),
            sorted(
                soldiers
                    .map(|i| (i.class().name.into(), cell(i.coord)))
                    .collect(),
            ),
        ),
        (
            Kind::Building,
            editor(Kind::Building),
            sorted(
                buildings
                    .map(|b| (b.class().name.into(), cell(b.coord)))
                    .collect(),
            ),
        ),
        (
            Kind::Terrain,
            editor(Kind::Terrain),
            sorted(
                trees
                    .map(|t| (t.class().name.into(), i32::from(t.cell())))
                    .collect(),
            ),
        ),
    ]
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

/// Opens a map in the editor (from a file, or a copy of one in the game
/// data, or a new one), makes a script's changes, and saves it.
pub fn edit(
    data: &mut GameData,
    file: &Path,
    from: Option<&str>,
    theater: Theater,
    script: Option<&Path>,
) -> Result<()> {
    let mut doc = MapDoc::start(data, file, from, theater)?;
    let art = TheaterArt::load(data, doc.theater())?;
    let changes = match script {
        Some(script) => doc.run_script(&art, script)?,
        None => 0,
    };
    // It must load in the game before it replaces anything.
    doc.world(&file.display().to_string(), &art, 1)?;
    doc.save(file)?;
    let b = doc.bounds();
    println!(
        "{}: {} theater, playable {}×{} cells at ({}, {}); {changes} changes made",
        file.display(),
        doc.theater().name(),
        b.width,
        b.height,
        b.x,
        b.y
    );
    Ok(())
}
