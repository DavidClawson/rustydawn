//! Checks against the player's own copy of the game. Skipped (passing) when
//! `RUSTYDAWN_TD_DATA` isn't set, which is always the case in CI.
//!
//! Point it at the Remastered Collection's classic data folder, e.g.
//! `RUSTYDAWN_TD_DATA=.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN cargo test`.

use std::path::PathBuf;

use td_formats::{MixArchive, MixFormat};

fn data_dir() -> Option<PathBuf> {
    match std::env::var_os("RUSTYDAWN_TD_DATA") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => {
            eprintln!("RUSTYDAWN_TD_DATA not set; skipping game-data checks");
            None
        }
    }
}

#[test]
fn every_classic_archive_parses() {
    let Some(dir) = data_dir() else { return };
    let mut count = 0;
    for disc in ["CD1", "CD2"] {
        for entry in std::fs::read_dir(dir.join(disc)).unwrap() {
            let path = entry.unwrap().path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mix"))
            {
                continue;
            }
            let mix = MixArchive::open(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            assert_eq!(mix.index().format(), MixFormat::Classic, "{path:?}");
            count += 1;
        }
    }
    assert!(count >= 40, "found only {count} archives in {dir:?}");
}

#[test]
fn known_files_are_found_by_name() {
    let Some(dir) = data_dir() else { return };
    let cd1 = dir.join("CD1");
    let read = |mix: &str, name: &str| {
        MixArchive::open(cd1.join(mix))
            .unwrap()
            .read(name)
            .unwrap()
            .unwrap_or_else(|| panic!("{name} not in {mix}"))
    };

    // A theater palette: 256 colours of 6-bit RGB.
    let pal = read("TEMPERAT.MIX", "TEMPERAT.PAL");
    assert_eq!(pal.len(), 768);
    assert!(pal.iter().all(|&c| c < 64));

    // GDI mission 1's scenario is plain INI text (DOS line endings, after a blank line).
    let ini = read("GENERAL.MIX", "scg01ea.ini");
    assert!(ini.starts_with(b"\r\n[BASIC]\r\n"));

    assert!(!read("CONQUER.MIX", "E1.SHP").is_empty());
    assert!(!read("LOCAL.MIX", "CONQUER.ENG").is_empty());
}

/// FNV-1a, to pin decoded output without storing any of it.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn shapes_decode_to_pinned_output() {
    let Some(dir) = data_dir() else { return };
    let conquer = dir.join("CD1").join("CONQUER.MIX");
    let mut mix = MixArchive::open(conquer).unwrap();
    // (name, frames, width, height, FNV-1a of every frame's pixels in order).
    // E1 mixes key, key-delta and delta frames; FACT is one key frame and 48 deltas.
    let expected = [
        ("E1.SHP", 532, 50, 39, 0x423f_bd9a_70fd_618a),
        ("HTNK.SHP", 64, 48, 48, 0x6e8a_2a03_3722_9a8f),
        ("FACT.SHP", 49, 72, 48, 0x3082_ddfa_1fd4_5ada),
    ];
    for (name, frames, width, height, hash) in expected {
        let shp = td_formats::Shp::from_bytes(mix.read(name).unwrap().unwrap()).unwrap();
        assert_eq!(
            (shp.frame_count(), shp.width(), shp.height()),
            (frames, width, height),
            "{name}"
        );
        let mut h = 0xcbf2_9ce4_8422_2325;
        for f in 0..shp.frame_count() {
            h = fnv1a(h, &shp.frame(f).unwrap());
        }
        assert_eq!(h, hash, "{name}: decoded output changed ({h:#018x})");
    }
}
