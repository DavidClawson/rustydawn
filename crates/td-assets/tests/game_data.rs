//! Checks against the player's own copy of the game. Skipped (passing) when
//! `RUSTYDAWN_TD_DATA` isn't set, which is always the case in CI.

use std::path::PathBuf;

use td_assets::GameData;
use td_assets::scenario_map::{TheaterArt, load_map, render_cells};
use td_data::Theater;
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
        load_map(&mut data, s).unwrap_or_else(|e| panic!("{s}: {e:#}"));
    }
}

#[test]
fn gdi_mission_one_map_is_pinned() {
    let Some(mut data) = data() else { return };
    let (map, art) = load_map(&mut data, "SCG01EA").unwrap();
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
    let page = render_cells(&map.cells, &art);
    let hash = page.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    assert_eq!(
        hash, 0xcd61_58d6_59dc_54a2,
        "rendered terrain changed ({hash:#018x})"
    );
}
