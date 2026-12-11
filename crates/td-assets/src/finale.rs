//! Nod's last choice: after the final movie, a satellite's view of the
//! world in four parts, Kane's last words over a loop of music, then
//! "Select a target"; the part clicked picks the ending movie.
//!
//! The original sets the picture's palette before brightening it for the
//! blending table, so the picture is shown as `SATSEL.PAL` has it; the
//! table is shipped (`SATSELIN.PAL`), so the brightening changes nothing.
//! Not yet: the mouse hidden until the words are typed.
//!
//! port: ENDING.CPP Nod_Ending

use anyhow::{Result, bail};
use td_data::text;
use td_formats::{Cps, Font, Palette, StringTable};

use crate::GameData;
use crate::show::{Host, Key, Show};

/// What Nod's choice of target shows.
pub struct TargetArt {
    /// `SATSEL.CPS`: the world in four parts, 320×200.
    picture: Vec<u8>,
    /// `SATSEL.PAL`.
    palette: Palette,
    /// `SATSELIN.PAL`: the colour between each pair, for the stretch.
    table: Vec<u8>,
    /// `12GRNGRD.FNT`: the score screen's font.
    font: Font,
    /// "Select a target".
    words: Vec<u8>,
    /// How long Kane's words (`KANEFINL.AUD`) and the music's loop
    /// (`LOOPIE6M.AUD`) last, in ticks.
    lengths: [u32; 2],
}

impl TargetArt {
    pub fn load(data: &mut GameData, strings: &StringTable) -> Result<Self> {
        let picture = Cps::from_bytes(&data.read("SATSEL.CPS")?)?.pixels;
        if picture.len() != 320 * 200 {
            bail!("SATSEL.CPS is {} pixels, not 320×200", picture.len());
        }
        let table = data.read("SATSELIN.PAL")?;
        if table.len() != 65536 {
            bail!("SATSELIN.PAL is {} bytes, not 65536", table.len());
        }
        let length = |data: &mut GameData, file: &str| -> Result<u32> {
            let aud = td_formats::Aud::from_bytes(&data.read(file)?)?;
            let frames = aud.samples.len() as u64 / if aud.stereo { 2 } else { 1 };
            Ok((frames * 60 / u64::from(aud.rate.max(1))) as u32)
        };
        Ok(Self {
            picture,
            palette: Palette::from_bytes(&data.read("SATSEL.PAL")?)?,
            table,
            font: Font::from_bytes(data.read("12GRNGRD.FNT")?)?,
            words: strings.get(text::TXT_SEL_TARGET).to_vec(),
            lengths: [length(data, "KANEFINL.AUD")?, length(data, "LOOPIE6M.AUD")?],
        })
    }
}

/// Which part of the world `(x, y)` on the 640×400 screen picks, if any:
/// 1 at the top right, 2 the top left, 3 the bottom left and 4 the bottom
/// right (`NODEND1` to `NODEND4`).
pub fn target_at(x: i32, y: i32) -> Option<u8> {
    if !(22 * 2..=177 * 2).contains(&y) {
        return None;
    }
    Some(match (x < 160 * 2, y < 100 * 2) {
        (false, true) => 1,
        (true, true) => 2,
        (true, false) => 3,
        (false, false) => 4,
    })
}

/// The target picked: 1 to 4 (see [`target_at`]).
///
/// port: ENDING.CPP Nod_Ending (from `Set_Palette(localpal)`)
pub fn choose_target(art: &TargetArt, host: &mut dyn Host) -> u8 {
    const TAN: [u8; 16] = [
        0, 0xED, 0xED, 0x2C, 0x2C, 0xFB, 0xFB, 0xFD, 0xFD, 0, 0, 0, 0, 0, 0x52, 0,
    ];
    let mut show = Show::new(&art.font, host);
    show.table.clone_from(&art.table);
    show.palette = art.palette.clone();
    show.pseudo.pixels.copy_from_slice(&art.picture);
    // Play_Sample(kanefinl, 255, 128) and Play_Sample(loopie6m, 255, 128).
    show.host.play("KANEFINL.AUD", 128);
    show.host.play("LOOPIE6M.AUD", 128);
    let kane_until = show.now + art.lengths[0];
    let mut loop_until = show.now + art.lengths[1];
    show.keys.clear();
    let mut printed = false;
    let target = loop {
        if !printed && show.now >= kane_until {
            printed = true;
            show.print(art.words.clone(), 0, 180, TAN);
        }
        show.delay(1);
        match show.keys.pop_front() {
            None => {
                if show.now >= loop_until {
                    show.host.play("LOOPIE6M.AUD", 128);
                    loop_until = show.now + art.lengths[1];
                }
            }
            // Nothing counts while Kane speaks.
            Some(_) if show.now < kane_until => show.keys.clear(),
            Some(Key::Click(x, y)) => {
                if let Some(target) = target_at(x, y) {
                    break target;
                }
            }
            Some(_) => {}
        }
    };
    // The words go, and the picture stays up for the movie.
    show.objs = Default::default();
    show.text.fill(0, 360, 638, 398, 0);
    show.compose();
    show.hid.fill(0, 360, 638, 398, 0);
    let (screen, palette) = (show.hid.pixels.clone(), show.palette.clone());
    show.host.tick(&screen, &palette);
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_parts() {
        assert_eq!(target_at(500, 100), Some(1));
        assert_eq!(target_at(100, 100), Some(2));
        assert_eq!(target_at(100, 300), Some(3));
        assert_eq!(target_at(500, 300), Some(4));
        // The middle lines belong to the right and the bottom.
        assert_eq!(target_at(320, 200), Some(4));
        // Above and below the picture, nothing.
        assert_eq!(target_at(100, 43), None);
        assert_eq!(target_at(100, 355), None);
        assert_eq!(target_at(100, 354), Some(3));
    }
}
