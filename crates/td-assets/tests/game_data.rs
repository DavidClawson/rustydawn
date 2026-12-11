//! Checks against the player's own copy of the game. Skipped (passing) when
//! `RUSTYDAWN_TD_DATA` isn't set, which is always the case in CI.

use std::path::PathBuf;

use td_assets::GameData;
use td_assets::scenario_map::{CELL_PIXELS, TheaterArt, load_map, render_ground, render_map};
use td_data::Theater;
use td_sim::house::House;
use td_sim::map::MapBounds;

fn data() -> Option<GameData> {
    let Some(dir) = std::env::var_os("RUSTYDAWN_TD_DATA") else {
        eprintln!("RUSTYDAWN_TD_DATA not set; skipping game-data checks");
        return None;
    };
    Some(GameData::open(&PathBuf::from(dir)).unwrap())
}

#[test]
fn every_theater_loads_its_templates() {
    let Some(mut data) = data() else { return };
    // (theater, icon sets, templates the C++ lists but the archives don't have)
    let expected = [
        (Theater::Desert, 165, vec!["P08.DES"]),
        (
            Theater::Temperate,
            138,
            vec!["P15.TEM", "B4.TEM", "B5.TEM", "B6.TEM"],
        ),
        (Theater::Winter, 140, vec![]),
    ];
    for (theater, loaded, missing) in expected {
        let art = TheaterArt::load(&mut data, theater).unwrap();
        assert_eq!(art.loaded(), loaded, "{theater:?}");
        assert_eq!(art.missing, missing, "{theater:?}");
        // The civilian overlays (farm fields, haystacks...) have no desert art.
        let shapes: Vec<String> = match theater {
            Theater::Desert => (12..=18).map(|n| format!("V{n}.DES")).collect(),
            _ => vec![],
        };
        assert_eq!(art.missing_shapes, shapes, "{theater:?}");
    }
}

#[test]
fn every_scenario_map_loads() {
    let Some(mut data) = data() else { return };
    let mut scenarios: Vec<String> = data
        .named_entries()
        .into_iter()
        .filter_map(|(_, n)| n.strip_suffix(".BIN").map(str::to_string))
        .filter(|n| n != "RECORD")
        .collect();
    scenarios.sort();
    scenarios.dedup();
    assert!(scenarios.len() >= 98, "{}", scenarios.len());
    for s in &scenarios {
        load_map(&mut data, s, 0).unwrap_or_else(|e| panic!("{s}: {e:#}"));
    }
}

#[test]
fn gdi_mission_one_map_is_pinned() {
    let Some(mut data) = data() else { return };
    // Seed 1: the real single-player game's starting rand() state.
    let (map, art) = load_map(&mut data, "SCG01EA", 1).unwrap();
    assert_eq!(map.theater, Theater::Temperate);
    assert_eq!(
        map.bounds,
        MapBounds {
            x: 35,
            y: 39,
            width: 27,
            height: 23
        }
    );
    // The scenario-checksum contribution of the cell data (Read_Binary's Add_CRC calls).
    assert_eq!(map.crc, 0x34E0_5DFC);
    let names = |pick: &dyn Fn(&td_sim::map::Cell) -> Option<&'static str>| {
        let mut v: Vec<(usize, &str)> = map
            .cells
            .iter()
            .enumerate()
            .filter_map(|(i, c)| pick(c).map(|n| (i, n)))
            .collect();
        v.sort();
        v
    };
    let overlays = names(&|c| c.overlay_type().map(|o| o.name));
    let smudges = names(&|c| td_data::SmudgeType::get(c.smudge).map(|s| s.name));
    let trees: Vec<(u16, &str)> = map
        .terrains_in_layer_order()
        .map(|t| (t.cell(), t.class().name))
        .collect();
    let count = |name: &str| overlays.iter().filter(|(_, n)| n.starts_with(name)).count();
    assert_eq!((overlays.len(), count("SBAG"), count("TI")), (59, 42, 17));
    assert!(smudges.is_empty());
    assert_eq!(trees.len(), 41);
    // Ground-layer order is by each object's base, not by cell number.
    assert_eq!(
        trees[..6],
        [
            (2016, "T01"),
            (2017, "TC02"),
            (2030, "T05"),
            (2032, "T07"),
            (2042, "TC01"),
            (2033, "T17")
        ]
    );
    // The opening: the MCV and gunboat, four GDI riflemen in one cell beside the
    // MCV, ten Nod riflemen, and three damaged Nod gun turrets.
    let units: Vec<_> = map
        .units
        .values()
        .map(|u| (u.cell(), u.class().name))
        .collect();
    assert_eq!(units, [(3448, "MCV"), (3829, "BOAT")]);
    assert_eq!(map.infantry.len(), 14);
    let gdi = map
        .infantry
        .values()
        .filter(|i| i.house == House::Good)
        .count();
    assert_eq!(gdi, 4);
    let turrets: Vec<_> = map
        .buildings
        .values()
        .map(|b| (b.cell(), b.class().name, b.health_ratio()))
        .collect();
    assert_eq!(
        turrets,
        [
            (3566, "GUN", 0x80),
            (3561, "GUN", 0x80),
            (3569, "GUN", 0x30)
        ]
    );
    assert_eq!(map.layer.len(), 41 + 2 + 14 + 3);
    // One lemon roll per vehicle, soldier and building: the real game's rand()
    // stands at exactly this after loading (tools/oracle).
    assert_eq!((map.rand.state(), map.rand.calls()), (0x12db_ce4a, 19));
    // The player's units have looked around. Within the playable area and a
    // one-cell border (what the oracle sees), the real game maps 97 cells.
    let b = map.bounds;
    let mapped = (b.y - 1..=b.y + b.height)
        .flat_map(|y| (b.x - 1..=b.x + b.width).map(move |x| (y * 64 + x) as usize))
        .filter(|&c| map.cells[c].is_mapped(House::Good))
        .count();
    assert_eq!(mapped, 97);
    // This Tiberium lies north of the playable area, so the final pass leaves its
    // type and placement-time density alone.
    assert_eq!(map.cells[2026].overlay_type().unwrap().name, "TI6");
    let page = render_map(&map, &art);
    let hash = page.pixels.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    assert_eq!(
        hash, 0xdd72_e696_4f9c_ea74,
        "rendered map changed ({hash:#018x})"
    );
}

#[test]
fn the_tiberium_seed_only_changes_tiberium_art() {
    let Some(mut data) = data() else { return };
    let (a, _) = load_map(&mut data, "SCB05EA", 0).unwrap();
    let (b, _) = load_map(&mut data, "SCB05EA", 1).unwrap();
    let mut differ = 0;
    for (ca, cb) in a.cells.iter().zip(b.cells.iter()) {
        assert_eq!(ca.overlay_data, cb.overlay_data);
        assert_eq!(ca.land, cb.land);
        if ca.overlay != cb.overlay {
            assert!(ca.overlay_type().unwrap().is_tiberium);
            assert!(cb.overlay_type().unwrap().is_tiberium);
            differ += 1;
        }
    }
    assert!(differ > 100, "{differ}");
}

/// The ground drawn in chunks, as td-game draws it, is the full redraw's:
/// whatever the cells around a chunk draw into it included.
#[test]
fn the_ground_in_chunks_is_the_full_redraws() {
    let Some(mut data) = data() else { return };
    // A temperate, a desert and a winter map.
    for name in ["SCG01EA", "SCB05EA", "SCG08EA", "SCG13EA"] {
        let (mut map, art) = load_map(&mut data, name, 1).unwrap();
        // Only the ground: no objects over it.
        map.layer = td_sim::layer::Layer::new();
        map.air_layer.clear();
        map.top_layer.clear();
        map.selection.clear();
        let whole = render_map(&map, &art);
        let cell = CELL_PIXELS;
        for cy in (0..64).step_by(8) {
            for cx in (0..64).step_by(8) {
                let chunk = render_ground(&map, &art, cx, cy, 8, 8);
                for row in 0..8 * cell {
                    let y = cy as usize * cell + row;
                    let x = cx as usize * cell;
                    assert_eq!(
                        &chunk.pixels[row * 8 * cell..(row + 1) * 8 * cell],
                        &whole.pixels[y * whole.width + x..y * whole.width + x + 8 * cell],
                        "{name}: chunk at cell ({cx}, {cy}), row {row}"
                    );
                }
            }
        }
    }
}

/// A game saved partway and loaded goes on exactly as it would have: the
/// world reads back equal, and both play the same from there.
#[test]
fn a_saved_game_plays_on_as_it_would_have() {
    use td_assets::save::{FORMAT, SaveInfo, SavedGame, read_save, write_save};
    let Some(mut data) = data() else { return };
    let dir = std::env::temp_dir().join(format!("rustydawn-saved-{}", std::process::id()));
    let fight = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/oracle/scenarios/FIGHT.INI"
    );
    for (name, ticks) in [("SCG08EA", 6000), ("SCB05EA", 6000), (fight, 40)] {
        let (mut world, _) = load_map(&mut data, name, 1).unwrap();
        for _ in 0..ticks {
            world.tick(&[]);
        }
        let info = SaveInfo {
            format: FORMAT,
            description: name.to_string(),
            scenario: name.to_string(),
            number: world.scenario.number,
            house: world.scenario.player,
        };
        let saved = SavedGame {
            seed: 1,
            carry: 0,
            ticks: 1500,
            world: world.clone(),
            view: None,
        };
        let path = dir.join(format!("SAVEGAME.{}", info.description.len()));
        write_save(&path, &info, &saved).unwrap();
        let (_, mut loaded) = read_save(&path).unwrap();
        assert!(loaded == saved, "{name}: the world read back differently");
        let before = world.clone();
        for _ in 0..1500 {
            world.tick(&[]);
            loaded.world.tick(&[]);
        }
        if name == fight {
            // Saved mid-battle: shots in the air, explosions under way.
            assert!(before.bullets.iter().count() + before.anims.iter().count() > 0);
            assert!(
                world.units.iter().count() + world.infantry.iter().count()
                    < before.units.iter().count() + before.infantry.iter().count(),
                "nobody fell after the save"
            );
        }
        assert!(
            loaded.world == world,
            "{name}: the loaded game went its own way"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Keys at set ticks, for a dialog with no one at it.
struct Script {
    now: u32,
    keys: Vec<(u32, td_assets::show::Key)>,
}

impl td_assets::show::Host for Script {
    fn tick(&mut self, _: &[u8], _: &td_formats::Palette) -> Vec<td_assets::show::Key> {
        self.now += 1;
        assert!(self.now < 10_000, "the dialog is still up");
        self.keys
            .iter()
            .filter(|(t, _)| *t == self.now)
            .map(|&(_, k)| k)
            .collect()
    }

    fn play(&mut self, _: &'static str, _: u8) {}
}

/// The Options menu's Save Mission saves the game under the description
/// typed, and its Load Mission gives the same game back.
#[test]
fn the_options_menu_saves_and_loads() {
    use td_assets::options::{Choice, Mission, OptionsArt, Playing, game_options};
    use td_assets::save::{FORMAT, SaveInfo, SavedGame, list_saves};
    use td_assets::show::Key;
    let Some(mut data) = data() else { return };
    let ui = td_assets::ui::UiArt::load(&mut data).unwrap();
    let art = OptionsArt::load(&mut data).unwrap();
    let (mut world, theater) = load_map(&mut data, "SCG01EA", 1).unwrap();
    for _ in 0..100 {
        world.tick(&[]);
    }
    let game = SavedGame {
        seed: 1,
        carry: 0,
        ticks: 100,
        world,
        view: Some([1.0, 2.0]),
    };
    let mission = Mission {
        playing: Playing {
            info: SaveInfo {
                format: FORMAT,
                description: String::new(),
                scenario: "SCG01EA".into(),
                number: 1,
                house: House::Good,
            },
            game: &game,
        },
        briefing: b"",
        has_movie: false,
    };
    let dir = std::env::temp_dir().join(format!("rustydawn-options-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Save Mission, "Base 2" typed (with a slip), Return; then Load
    // Mission and Return on the newest.
    let mut keys = vec![(5, Key::Click(320, 167))];
    for (i, c) in b"Base 23".iter().enumerate() {
        keys.push((10 + i as u32, Key::Char(*c)));
    }
    keys.extend([
        (20, Key::Backspace),
        (21, Key::Char(b'!')),
        (25, Key::Return),
        (200, Key::Click(320, 147)),
        (210, Key::Return),
    ]);
    let mut host = Script { now: 0, keys };
    let mut controls = td_assets::controls::Controls::new(
        td_assets::settings::Settings::default(),
        theater.palette.clone(),
        vec![],
        td_assets::theme::Song::None,
    );
    let choice = game_options(&ui, &art, &mut controls, &dir, &mission, &mut host);
    let Choice::Load(loaded) = choice else {
        panic!("not loaded");
    };
    let (info, back) = *loaded;
    assert_eq!(info.description, "Base 2");
    assert!(back == game);
    assert_eq!(list_saves(&dir).len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
