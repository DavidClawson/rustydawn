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
