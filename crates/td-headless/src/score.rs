//! `score`: plays a scenario, then runs the score screen without a window,
//! saving frames of it as PNG files.

use std::path::Path;

use anyhow::{Context, Result, bail};
use td_assets::GameData;
use td_assets::score_screen::{Fame, Host, Key, NUM_FAME, ScoreArt, presentation};
use td_formats::{Palette, StringTable};
use td_sim::command::CommandLog;

/// Records frames, plays keys at set ticks, and ends the show after `limit`
/// ticks by pressing Return.
struct Recorder<'a> {
    now: u32,
    shots: &'a [u32],
    out: &'a Path,
    keys: Vec<(u32, Key)>,
    limit: u32,
    sounds: Vec<(u32, &'static str)>,
}

impl Host for Recorder<'_> {
    fn tick(&mut self, screen: &[u8], palette: &Palette) -> Vec<Key> {
        if self.shots.contains(&self.now) {
            let path = self.out.with_file_name(format!(
                "{}-{:05}.png",
                self.out.file_stem().unwrap_or_default().to_string_lossy(),
                self.now
            ));
            let rgba = palette.to_rgba(screen, false);
            if let Err(e) = crate::shapes::write_png(&path, 640, 400, &rgba) {
                eprintln!("{}: {e}", path.display());
            } else {
                println!("# {}: tick {}", path.display(), self.now);
            }
        }
        self.now += 1;
        let mut keys: Vec<Key> = self
            .keys
            .iter()
            .filter(|&&(t, _)| t == self.now)
            .map(|&(_, k)| k)
            .collect();
        if self.now >= self.limit {
            keys.push(Key::Return);
        }
        keys
    }

    fn play(&mut self, sound: &'static str, _volume: u8) {
        self.sounds.push((self.now, sound));
    }
}

/// Parses `TICK:TEXT`, typing TEXT a letter a tick from TICK, then Return;
/// a bare TICK is a click.
fn parse_keys(specs: &[String]) -> Result<Vec<(u32, Key)>> {
    let mut keys = Vec::new();
    for spec in specs {
        let (tick, text) = spec.split_once(':').unwrap_or((spec, ""));
        let tick: u32 = tick
            .parse()
            .with_context(|| format!("a tick in {spec:?}"))?;
        if text.is_empty() {
            keys.push((tick, Key::Other));
            continue;
        }
        let mut t = tick;
        for c in text.bytes() {
            keys.push((t, Key::Char(c)));
            t += 30;
        }
        keys.push((t, Key::Return));
    }
    Ok(keys)
}

#[allow(clippy::too_many_arguments)]
pub fn score(
    data: &mut GameData,
    scenario: &str,
    ticks: u32,
    log: &CommandLog,
    out: &Path,
    shots: &[u32],
    keys: &[String],
    limit: u32,
) -> Result<()> {
    let (_, world, _) =
        crate::run::run_lines(data, scenario, ticks, false, ticks.max(1), log, None)?;
    if world.game_over != Some(true) {
        bail!("the scenario wasn't won by tick {ticks}");
    }
    let score = world.score();
    println!("# {score:?}");
    let strings = StringTable::from_bytes(data.read("CONQUER.ENG")?);
    let art = ScoreArt::load(data, &strings, score.house)?;
    let mut fame: [Fame; NUM_FAME] = Default::default();
    let mut host = Recorder {
        now: 0,
        shots,
        out,
        keys: parse_keys(keys)?,
        limit,
        sounds: Vec::new(),
    };
    presentation(&art, &score, &mut fame, &mut host);
    println!("# the show took {} ticks", host.now);
    let mut counts = std::collections::BTreeMap::new();
    for (_, s) in &host.sounds {
        *counts.entry(*s).or_insert(0) += 1;
    }
    println!("# sounds: {counts:?}");
    for f in &fame {
        if f.score != 0 {
            println!(
                "# fame: {:?} {} {}",
                String::from_utf8_lossy(f.name()),
                f.score,
                f.level
            );
        }
    }
    Ok(())
}
