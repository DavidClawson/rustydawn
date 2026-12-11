//! The movies, as the 1995 Windows game showed them: each frame of the VQA
//! drawn into the middle of a 320×200 page, then stretched to 640×400 onto
//! the even lines with a colour-blending table, the odd lines left black.
//! The palette comes from the movie, 15% brighter.
//!
//! The Windows game read each movie's blending tables from a `.VQP` file
//! beside it. The Remastered Collection has none, and the original then
//! blanks its table, leaving every other column black too. In their place
//! the table is worked out from the palette by the 1995 routine that makes
//! such tables (`Create_Palette_Interpolation_Table`).
//!
//! port: CONQUER.CPP Play_Movie, VQ_Call_Back; INIT.CPP Anim_Init (the
//! picture centred on a 320×200 page); Vanilla-Conquer common/vqapalette.cpp
//! VQA_SetPalette

use anyhow::Result;
use td_formats::{Palette, Vqa, VqaError, VqaPlayer};

use crate::game_data::GameData;
use crate::show::{brighten_by, interpolation_table, stretch};

/// Reads the movie `name` (without `.VQA`), or `None` for the original's
/// "no movie" names (`x`, empty) and movies the data hasn't got.
pub fn load(data: &mut GameData, name: &str) -> Result<Option<Vqa>> {
    if name.is_empty() || name.eq_ignore_ascii_case("x") {
        return Ok(None);
    }
    let Some(bytes) = data.try_read(&format!("{name}.VQA"))? else {
        return Ok(None);
    };
    Ok(Some(Vqa::from_bytes(bytes)?))
}

/// A movie being played onto a 640×400 screen.
pub struct MovieScreen {
    player: VqaPlayer,
    /// The 320×200 page the frames are drawn into (SysMemPage).
    page: Vec<u8>,
    /// Where the frames go on the page: centred.
    origin: (usize, usize),
    screen: Vec<u8>,
    table: Vec<u8>,
    palette: Palette,
}

impl MovieScreen {
    pub fn new(vqa: &Vqa) -> Self {
        let (w, h) = (
            usize::from(vqa.header.width),
            usize::from(vqa.header.height),
        );
        Self {
            player: VqaPlayer::new(vqa),
            page: vec![0; 320 * 200],
            origin: (
                320usize.saturating_sub(w) / 2,
                200usize.saturating_sub(h) / 2,
            ),
            screen: vec![0; 640 * 400],
            table: vec![0; 256 * 256],
            palette: Palette::from_bytes(&[0; 768]).unwrap(),
        }
    }

    /// Draws the next frame; `false` after the last.
    pub fn advance(&mut self, vqa: &Vqa) -> Result<bool, VqaError> {
        let (w, h) = (
            usize::from(vqa.header.width),
            usize::from(vqa.header.height),
        );
        let Some(frame) = self.player.next_frame(vqa) else {
            return Ok(false);
        };
        let frame = frame?;
        let (x, y) = self.origin;
        for row in 0..h.min(200 - y) {
            let cols = w.min(320 - x);
            let at = (y + row) * 320 + x;
            self.page[at..at + cols].copy_from_slice(&frame.pixels[row * w..row * w + cols]);
        }
        if let Some(raw) = frame.palette {
            let mut bytes = [0u8; 768];
            for (b, &v) in bytes.iter_mut().zip(raw) {
                *b = v & 0x3F;
            }
            self.palette = brighten_by(&Palette::from_bytes(&bytes).unwrap(), 15);
            self.table = interpolation_table(&self.palette);
        }
        stretch(&self.table, &self.page, &mut self.screen);
        Ok(true)
    }

    /// The 640×400 screen, as palette indices.
    pub fn screen(&self) -> &[u8] {
        &self.screen
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }
}
