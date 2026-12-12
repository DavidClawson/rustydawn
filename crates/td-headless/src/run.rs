//! `td-headless run`: plays a scenario headless and prints its state every tick,
//! in the same format as the oracle driver (tools/oracle), so the two diff line
//! for line.

use std::path::Path;

use anyhow::{Context, Result, bail};
use td_assets::GameData;
use td_assets::scenario_map::{TheaterArt, load_map, playable_rgba, render_view};
use td_sim::command::CommandLog;
use td_sim::coord::{Coordinate, coord_add, coord_x, coord_y};
use td_sim::dir::{BODY_SHAPE, facing_to_32};
use td_sim::layer::ObjectRef;
use td_sim::sound::Sound;
use td_sim::sprites::{Art, building_sprites, infantry_sprite, unit_sprites};
use td_sim::world::World;

/// One object as the oracle reports it.
struct Record {
    /// The GlyphX `DllObjectTypeEnum` (DLLInterface.h) and our short name for it.
    kind: (i32, &'static str),
    name: &'static str,
    id: usize,
    /// The HousesType number; -1 for none.
    owner: i32,
    center: Coordinate,
    strength: i32,
    /// The body's frame.
    shape: i32,
}

const INFANTRY: (i32, &str) = (1, "INF");
const UNIT: (i32, &str) = (2, "UNIT");
const AIRCRAFT: (i32, &str) = (3, "AIR");
const BUILDING: (i32, &str) = (4, "BLDG");
const TERRAIN: (i32, &str) = (5, "TERR");
const ANIM: (i32, &str) = (6, "ANIM");
const BULLET: (i32, &str) = (7, "BULL");

/// The objects on the map in draw order (ground, air and top layers), as `CNC_Get_Game_State(LAYERS)`
/// reports them. The frame each object draws with needs the art: a damaged
/// building's frame depends on how many frames its shape has.
/// Whether the object is held by radio by a weapons factory letting it out.
fn in_weapons_factory(world: &World, object: ObjectRef) -> bool {
    let radio = match object {
        ObjectRef::Unit(i) => world.units[i].radio,
        ObjectRef::Infantry(i) => world.infantry[i].radio,
        ObjectRef::Aircraft(i) => world.aircraft[i].radio,
        ObjectRef::Building(i) => world.buildings[i].radio,
        _ => None,
    };
    matches!(radio, Some(ObjectRef::Building(b))
        if world.buildings[b].is_tethered && world.buildings[b].class().name == "WEAP")
}

fn records(world: &World, art: &TheaterArt) -> Vec<Record> {
    world
        .objects()
        // Invisible projectiles (bullets, flames) aren't drawn, so aren't listed.
        .filter(|&object| !matches!(object, ObjectRef::Bullet(i) if world.bullets[i].class().is_invisible))
        // An animation with a Remaster stand-in is drawn as the stand-in;
        // other invisible ones (stand-ins themselves) aren't drawn.
        // port: ANIM.CPP AnimClass::Draw_It (WINDOW_VIRTUAL)
        .filter_map(|object| match object {
            ObjectRef::Anim(i) => {
                let a = &world.anims[i];
                if let Some(v) = a.virtual_anim {
                    Some(ObjectRef::Anim(v))
                } else if a.is_invisible || a.class().virtual_anim != td_data::ANIM_NONE {
                    None
                } else {
                    Some(object)
                }
            }
            _ => Some(object),
        })
        // A vehicle the weapons factory is letting out is drawn by the
        // factory, after itself.
        // port: DLLInterface.cpp DLLExportClass::Get_Layer_State
        .filter(|&object| !in_weapons_factory(world, object))
        // The hovercraft draws its passengers on its deck, so they are
        // listed after it (where they are: nowhere, until put down).
        // port: UNIT.CPP UnitClass::Draw_It (UNIT_HOVER)
        .flat_map(|object| {
            let mut drawn = vec![object];
            if let ObjectRef::Unit(i) = object
                && world.units[i].class().name == "LST"
            {
                drawn.extend(world.units[i].cargo.iter().copied());
            }
            // port: BUILDING.CPP BuildingClass::Draw_It (STRUCT_WEAP)
            if let ObjectRef::Building(i) = object {
                let b = &world.buildings[i];
                if b.class().name == "WEAP"
                    && b.bstate != Some(td_data::BSTATE_CONSTRUCTION)
                    && b.is_tethered
                    && let Some(contact @ ObjectRef::Unit(u)) = b.radio
                    && !world.units[u].is_in_limbo
                {
                    drawn.push(contact);
                }
            }
            drawn
        })
        .map(|object| match object {
            ObjectRef::Terrain(i) => {
                let t = &world.terrains[i];
                let class = t.class();
                Record {
                    kind: TERRAIN,
                    name: class.name,
                    id: i,
                    owner: -1,
                    center: coord_add(t.coord, class.center_base),
                    strength: i32::from(t.strength),
                    shape: i32::from(t.shape()),
                }
            }
            ObjectRef::Building(i) => {
                let b = &world.buildings[i];
                let frames = art
                    .object(Art::Building(b.btype))
                    .map_or(0, |s| s.frame_count());
                // The building's own shape comes first.
                let buildup = world.buildup_anims[b.btype as usize];
                let shape = building_sprites(b, frames, world.silo_level(b.house), buildup)
                    .first()
                    .map_or(0, |s| s.frame);
                Record {
                    kind: BUILDING,
                    name: b.class().name,
                    id: i,
                    owner: b.house as i32,
                    center: b.center_coord(),
                    strength: i32::from(b.strength),
                    shape: i32::from(shape),
                }
            }
            ObjectRef::Unit(i) => {
                let u = &world.units[i];
                let shape = unit_sprites(u)
                    .iter()
                    .find(|s| s.art == Art::Unit(u.utype))
                    .map_or(0, |s| s.frame);
                Record {
                    kind: UNIT,
                    name: u.class().name,
                    id: i,
                    owner: u.house as i32,
                    center: u.coord,
                    strength: i32::from(u.strength),
                    shape: i32::from(shape),
                }
            }
            ObjectRef::Aircraft(i) => {
                let a = &world.aircraft[i];
                Record {
                    kind: AIRCRAFT,
                    name: a.class().name,
                    id: i,
                    owner: a.house as i32,
                    center: a.coord,
                    strength: i32::from(a.strength),
                    shape: i32::from(a.shape()),
                }
            }
            ObjectRef::Infantry(i) => {
                let f = &world.infantry[i];
                Record {
                    kind: INFANTRY,
                    name: f.class().name,
                    id: i,
                    owner: f.house as i32,
                    center: f.coord,
                    strength: i32::from(f.strength),
                    shape: i32::from(infantry_sprite(f, world.frame).frame),
                }
            }
            ObjectRef::Anim(i) => {
                let a = &world.anims[i];
                // Animations have ObjectClass's default strength.
                Record {
                    kind: ANIM,
                    name: a.class().name,
                    id: i,
                    owner: a.owner.map_or(-1, |h| h as i32),
                    center: world.anim_center_coord(i),
                    strength: 255,
                    shape: i32::from(a.shape()),
                }
            }
            ObjectRef::Bullet(i) => {
                let b = &world.bullets[i];
                let class = b.class();
                // port: BULLET.CPP BulletClass::Draw_It
                let mut shape = if class.is_faceless {
                    0
                } else {
                    i32::from(BODY_SHAPE[facing_to_32(b.facing.current)])
                };
                match class.name {
                    "NAPALM" => shape += (world.frame % 6) as i32,
                    "GRENADE" => shape += (world.frame % 8) as i32,
                    _ => {}
                }
                Record {
                    kind: BULLET,
                    name: class.ini_name,
                    id: i,
                    owner: -1,
                    center: b.coord,
                    strength: i32::from(b.strength),
                    shape,
                }
            }
        })
        .collect()
}

/// FNV-1a over each object's name and fields, exactly as the oracle driver hashes
/// them (the fields as little-endian 32-bit integers).
fn digest(records: &[Record]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |bytes: &[u8]| {
        for &b in bytes {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for r in records {
        add(r.name.as_bytes());
        for field in [
            r.kind.0,
            r.id as i32,
            r.owner,
            // The driver's fields are unsigned shorts.
            i32::from(coord_x(r.center) as u16),
            i32::from(coord_y(r.center) as u16),
            r.strength,
            r.shape,
        ] {
            add(&field.to_le_bytes());
        }
    }
    hash
}

/// The player's shroud as the oracle summarises it: how many cells are mapped and
/// how many visible, and a hash over every cell's (mapped, visible, shadow
/// piece), over the playable area plus a one-cell border.
///
/// port: DLLInterface.cpp DLLExportClass::Get_Shroud_State
fn shroud(world: &World) -> (u32, u32, u32) {
    let b = world.bounds;
    let (mut x0, mut width, mut y0, mut height) = (b.x, b.width, b.y, b.height);
    if x0 > 0 {
        x0 -= 1;
        width += 1;
    }
    if width < 64 {
        width += 1;
    }
    if y0 > 0 {
        y0 -= 1;
        height += 1;
    }
    if height < 64 {
        height += 1;
    }
    let player = world.scenario.player;
    let (mut mapped, mut visible) = (0, 0);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for y in y0..y0 + height {
        for x in x0..x0 + width {
            // XY_Cell, then the round trip through a coordinate.
            let cell = (((y << 6) | x) & 0xFFF) as u16;
            let c = &world.cells[usize::from(cell)];
            let (m, v) = (c.is_mapped(player), c.is_visible(player));
            let shadow = if !m && v {
                world.cell_shadow(cell, player)
            } else {
                -1
            };
            mapped += u32::from(m);
            visible += u32::from(v);
            for byte in [u8::from(m), u8::from(v), shadow as u8] {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    (mapped, visible, (hash ^ (hash >> 32)) as u32)
}

/// The lines for the state after `tick` ticks.
fn tick_lines(world: &World, art: &TheaterArt, tick: u32, objects: bool) -> Vec<String> {
    let records = records(world, art);
    let (mapped, visible, shroud_hash) = shroud(world);
    let mut lines = Vec::new();
    if objects {
        for r in &records {
            lines.push(format!(
                "  {} {} id={} owner={} center={},{} strength={} shape={}",
                r.kind.1,
                r.name,
                r.id,
                r.owner,
                coord_x(r.center) as u16,
                coord_y(r.center) as u16,
                r.strength,
                r.shape
            ));
        }
    }
    lines.push(format!(
        "tick {tick} objects={} rand={:08x}/{} sim_random={} shroud={}/{}/{:08x} digest={:016x}",
        records.len(),
        world.rand.state(),
        world.rand.calls(),
        world.sim_random.index(),
        mapped,
        visible,
        shroud_hash,
        digest(&records)
    ));
    lines
}

/// Every line a run prints, after the header.
pub(crate) fn run_lines(
    data: &mut GameData,
    scenario: &str,
    ticks: u32,
    objects: bool,
    every: u32,
    log: &CommandLog,
    mut heard: Option<&mut Vec<(u32, Sound)>>,
) -> Result<(Vec<String>, World, TheaterArt)> {
    // The real single-player game never seeds rand(): it starts at 1.
    let (mut world, art) = load_map(data, scenario, 1)?;
    world.set_rules(log.rules);
    let every = every.max(1);
    let mut lines = Vec::new();
    for tick in 0..=ticks {
        if tick > 0 {
            // The commands given after the previous tick's line.
            world.tick(&log.at(tick - 1));
            let sounds = world.take_sounds();
            if let Some(heard) = heard.as_deref_mut() {
                heard.extend(sounds.into_iter().map(|s| (tick, s)));
            }
            // As the oracle's driver reports the game ending.
            if world.game_over.is_some() {
                lines.push(format!(
                    "# advance returned false at tick {tick} (game over)"
                ));
                break;
            }
        }
        if tick % every == 0 || tick == ticks {
            lines.extend(tick_lines(&world, &art, tick, objects));
        }
    }
    Ok((lines, world, art))
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    data: &mut GameData,
    scenario: &str,
    ticks: u32,
    objects: bool,
    every: u32,
    determinism: bool,
    log: &CommandLog,
    png: Option<(&Path, u32, bool)>,
    screen: Option<Screen>,
    sound: Option<&Path>,
    print_sounds: bool,
) -> Result<()> {
    println!("# rustydawn {scenario}, {ticks} ticks");
    let mut heard = Vec::new();
    let (lines, world, art) = run_lines(
        data,
        scenario,
        ticks,
        objects,
        every,
        log,
        (sound.is_some() || print_sounds).then_some(&mut heard),
    )?;
    for line in &lines {
        println!("{line}");
    }
    if print_sounds {
        for &(tick, s) in &heard {
            println!("{}", sound_line(tick, s));
        }
    }
    if determinism {
        let (again, _, _) = run_lines(data, scenario, ticks, objects, every, log, None)?;
        if let Some(i) = (0..lines.len()).find(|&i| lines.get(i) != again.get(i)) {
            bail!(
                "a second run differs at line {}: {:?} vs {:?}",
                i + 1,
                lines.get(i),
                again.get(i)
            );
        }
        println!(
            "# determinism: a second run printed the same {} lines",
            lines.len()
        );
    }
    if let Some((path, scale, unshroud)) = png {
        // The playable area as the player sees it, shroud and all (unless not).
        let viewer = (!unshroud).then_some(world.scenario.player);
        let page = render_view(&world, &art, viewer);
        let (w, h, rgba) = playable_rgba(&page, &world.bounds, &art.palette);
        let (rgba, w, h) = crate::shapes::upscale(rgba, w, h, scale.max(1));
        crate::shapes::write_png(path, w, h, &rgba)?;
        println!("# {}: the view after tick {ticks}", path.display());
    }
    if let Some(screen) = screen {
        save_screen(data, &world, &art, &screen)?;
        println!("# {}: the screen after tick {ticks}", screen.path.display());
    }
    if let Some(path) = sound {
        save_sound(data, &heard, ticks, path)?;
    }
    Ok(())
}

/// What `--screen` saves.
pub struct Screen<'a> {
    pub path: &'a Path,
    /// The screen's height, at least the original's.
    pub height: i32,
    /// The map cell at the screen's top-left.
    pub view: Option<u16>,
    /// Where a waiting building's placement cursor shows.
    pub cursor: Option<u16>,
    /// The Repair or Sell mode, and the cell the mouse is over.
    pub mode: Option<(td_sim::click::Mode, u16)>,
}

/// The 1995 game's screen: the map under the tab bar from the view's cell
/// (kept over the map), and the sidebar (settled, as if it had been out a
/// while, its radar open if the player has one); with a waiting building's
/// placement cursor, if asked; or in the Repair or Sell mode, with its
/// cursor.
fn save_screen(
    data: &mut GameData,
    world: &World,
    art: &TheaterArt,
    screen: &Screen,
) -> Result<()> {
    use td_assets::sidebar::{SCREEN_H, SidebarArt, SidebarView};
    let (w, h) = (640, screen.height.max(SCREEN_H));
    let ui = td_assets::ui::UiArt::load(data)?;
    let sidebar_art = SidebarArt::load(data, world, &art.palette, &ui.strings)?;
    let mut view = SidebarView::new(world);
    view.set_height(h);
    for _ in 0..240 {
        view.ai(world);
    }
    view.mode = screen.mode.map(|(mode, _)| mode);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for p in rgba.chunks_mut(4) {
        p[3] = 255;
    }
    let mut page = render_view(world, art, Some(world.scenario.player));
    if let (Some(corner), Some((_, building))) = (screen.cursor, world.pending_building()) {
        let trans = td_formats::IconSet::from_bytes(data.read("TRANS.ICN")?)?;
        let marks = world.placement_marks(building, corner);
        td_assets::sidebar::draw_placement(&mut page, &trans, &marks);
    }
    let (mw, mh, map) = playable_rgba(&page, &world.bounds, &art.palette);
    let (left, top, right, bottom) = view.map_rect(w, h);
    // The view's offset into the playable area, kept over it.
    let b = world.bounds;
    let (cx, cy) = screen
        .view
        .map_or((b.x, b.y), |c| (i32::from(c % 64), i32::from(c / 64)));
    let ox = ((cx - b.x) * 24).clamp(0, (mw as i32 - (right - left)).max(0)) as u32;
    let oy = ((cy - b.y) * 24).clamp(0, (mh as i32 - (bottom - top)).max(0)) as u32;
    for y in top..bottom {
        for x in left..right {
            let (mx, my) = ((x - left) as u32 + ox, (y - top) as u32 + oy);
            if mx < mw && my < mh {
                let from = ((my * mw + mx) * 4) as usize;
                let to = ((y * w + x) * 4) as usize;
                rgba[to..to + 4].copy_from_slice(&map[from..from + 4]);
            }
        }
    }
    // The radar shows the same view, if it's on.
    let radar_art = td_assets::radar::RadarArt::new(art, world.theater);
    let lepton = |px: i32| px * 256 / 24;
    let tactical = td_assets::radar::Tactical {
        x: b.x * 256 + lepton(ox as i32),
        y: b.y * 256 + lepton(oy as i32),
        width: lepton(right - left),
        height: lepton(bottom - top),
    };
    let mut canvas = td_assets::ui::Canvas::new(w, h, (0, 0));
    view.draw(
        &sidebar_art,
        world,
        Some((&radar_art, art, &tactical)),
        &mut canvas,
    );
    let over = art.palette.to_rgba(&canvas.pixels, true);
    for (to, from) in rgba.chunks_mut(4).zip(over.chunks(4)) {
        if from[3] != 0 {
            to.copy_from_slice(from);
        }
    }
    // The mode's cursor (its first frame), its hotspot on the cell's middle.
    // port: MOUSE.CPP MouseClass::MouseControl (MOUSE_REPAIR to
    // MOUSE_NO_SELL_BACK)
    if let Some((mode, cell)) = screen.mode {
        use td_sim::click::Cursor;
        let frame = match world.mode_click(mode, td_sim::coord::cell_coord(cell)).0 {
            Cursor::Repair => 29,
            Cursor::Sell => 62,
            Cursor::NoSell => 125,
            _ => 126,
        };
        let shapes = td_formats::shape_block::parse_shape_block(&data.read("MOUSE.SHP")?)?;
        let shape = &shapes[frame];
        let (cx, cy) = (i32::from(cell % 64), i32::from(cell / 64));
        let x0 = left + (cx - b.x) * 24 + 12 - ox as i32 - 15;
        let y0 = top + (cy - b.y) * 24 + 12 - oy as i32 - 12;
        let colours = art.palette.to_rgba(&shape.pixels, true);
        for (i, from) in colours.chunks(4).enumerate() {
            let (x, y) = (x0 + (i % shape.width) as i32, y0 + (i / shape.width) as i32);
            if from[3] != 0 && (0..w).contains(&x) && (0..h).contains(&y) {
                let to = ((y * w + x) * 4) as usize;
                rgba[to..to + 4].copy_from_slice(from);
            }
        }
    }
    crate::shapes::write_png(screen.path, w as u32, h as u32, &rgba)
}

/// Plays what was heard through the original's mixer into a WAV file, at
/// the default game speed (15 ticks a second) with the whole map on screen,
/// and prints how many of each sound there were.
fn save_sound(data: &mut GameData, heard: &[(u32, Sound)], ticks: u32, path: &Path) -> Result<()> {
    use td_assets::audio::{Audio, Mixer, OUTPUT_RATE, View};
    let per_tick = (f64::from(OUTPUT_RATE) * td_game_tick_seconds()) as usize;
    let mut audio = Audio::default();
    let mut mixer = Mixer::default();
    let mut out: Vec<i16> = Vec::new();
    let mut buffer = vec![0.0f32; per_tick * 2];
    let mut counts: std::collections::BTreeMap<String, (u32, bool)> = Default::default();
    let mut next = heard.iter().peekable();
    let mut tick = 0;
    // Every tick, then until the last sound ends.
    while tick <= ticks || mixer.playing() > 0 || audio.is_speaking(&mixer) {
        while let Some(&&(t, s)) = next.peek()
            && t <= tick
        {
            next.next();
            if s != Sound::StopSpeaking {
                let name = s.file_name();
                let found = audio.load(data, &name).is_some();
                counts.entry(name).or_insert((0, found)).0 += 1;
            }
            audio.hear(data, &mut mixer, s, View::everything());
        }
        audio.speak_ai(data, &mut mixer);
        mixer.render(&mut buffer);
        out.extend(buffer.iter().map(|&s| (s * 32767.0) as i16));
        tick += 1;
    }
    std::fs::write(path, crate::wav_bytes(OUTPUT_RATE, true, &out))
        .with_context(|| format!("writing {}", path.display()))?;
    println!(
        "# sound: {} heard, {:.1} s, in {}",
        heard.len(),
        out.len() as f64 / 2.0 / f64::from(OUTPUT_RATE),
        path.display()
    );
    for (name, (count, found)) in counts {
        let missing = if found { "" } else { " (not in the game data)" };
        println!("#   {count:5} {name}{missing}");
    }
    Ok(())
}

/// Seconds a tick lasts at the original's default speed (4: 15 a second).
fn td_game_tick_seconds() -> f64 {
    4.0 / 60.0
}

/// A sound as the oracle's driver prints it: the DLL's name for it (the
/// file name, `.AUD` left off) and where it is in world pixels.
fn sound_line(tick: u32, sound: Sound) -> String {
    let name = sound.file_name();
    let name = name.strip_suffix(".AUD").unwrap_or(&name);
    match sound {
        Sound::Effect { coord, .. } => {
            let pixel = |lepton: i16| (i32::from(lepton) * 24 + 128) / 256;
            let (x, y) = match coord.filter(|&c| c != 0) {
                Some(c) => (pixel(coord_x(c)), pixel(coord_y(c))),
                None => (-1, -1),
            };
            format!("# sound {tick} {name} {x} {y}")
        }
        Sound::Speech { .. } => format!("# speech {tick} {name}"),
        Sound::StopSpeaking => format!("# stop-speaking {tick}"),
        Sound::QuietReply { .. } => format!("# quiet-reply {tick} {name}"),
    }
}
