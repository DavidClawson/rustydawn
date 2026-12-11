//! The front of the game: the title screen with its main menu, and the
//! choice of side that starts a new game.
//!
//! The main menu sits in a dialog box over the title picture: New Missions
//! (when the Covert Operations are there), Start New Game, Internet Game,
//! Load Mission, Multiplayer Game, Intro & Sneak Peek and Exit Game. A click
//! picks a button; Up and Down light one and Return picks it.
//!
//! The source has an eighth button, Bonus Missions (`BONUS_MISSIONS`), but
//! it's from a later build than the data: the shipped string table has
//! "C&C Outtakes Credits Theme" where its label would be. The menu is the
//! one without it.
//!
//! Choosing a side: GDI's eagle and Nod's scorpion turn on a globe while
//! static crackles; the names type out beneath. A click on either side
//! picks it, its announcement plays, and the globe turns on to the side's
//! frame.
//!
//! Not ported: the version number in the menu's corner, and the attract
//! mode (a recorded game played after a while untouched, which needs a
//! recording the game doesn't ship).
//!
//! port: INIT.CPP Select_Game (the title's fade), MENUS.CPP Main_Menu,
//! INTRO.CPP Choose_Side

use anyhow::{Result, bail};
use td_data::text;
use td_formats::{Font, Palette, Pcx, StringTable, Wsa, WsaPlayer};
use td_sim::house::House;

use crate::game_data::GameData;
use crate::show::{Host, Key, Show, brighten};
use crate::ui::{Canvas, UiArt, dialog_box, message_box, text_button};

/// A main menu button (the order is the menu's, and its return value's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuChoice {
    /// The Covert Operations missions.
    NewMissions,
    StartNewGame,
    Internet,
    LoadMission,
    Multiplayer,
    Intro,
    Exit,
}

const CHOICES: [MenuChoice; BUTTONS] = [
    MenuChoice::NewMissions,
    MenuChoice::StartNewGame,
    MenuChoice::Internet,
    MenuChoice::LoadMission,
    MenuChoice::Multiplayer,
    MenuChoice::Intro,
    MenuChoice::Exit,
];

/// The title picture and the menu's labels.
pub struct MenuArt {
    pub title: Pcx,
    /// Each button's label, in [`MenuChoice`]'s order.
    labels: [Vec<u8>; BUTTONS],
    /// The Covert Operations are there (`EXPAND.DAT`).
    pub expansions: bool,
}

impl MenuArt {
    /// port: MENUS.CPP Main_Menu (the labels), EXPAND.CPP Expansion_Present
    pub fn load(data: &mut GameData, strings: &StringTable) -> Result<Self> {
        let label = |n: usize| strings.get(n).to_vec();
        Ok(Self {
            title: Pcx::from_bytes(&data.read("HTITLE.PCX")?)?,
            labels: [
                label(text::TXT_NEW_MISSIONS),
                label(text::TXT_START_NEW_GAME),
                label(text::TXT_INTERNET),
                label(text::TXT_LOAD_MISSION),
                label(text::TXT_MULTIPLAYER_GAME),
                label(text::TXT_INTRO),
                label(text::TXT_EXIT_GAME),
            ],
            expansions: data.has("EXPAND.DAT"),
        })
    }
}

impl MenuArt {
    /// The title's palette, as the screen shows it.
    pub fn palette(&self) -> Palette {
        brighten(&self.title.palette)
    }
}

/// Fades the title in from black (the first time, and after the intro).
///
/// port: INIT.CPP Select_Game (`Fade_Palette_To(Palette,
/// FADE_PALETTE_SLOW)`)
pub fn fade_in_title(art: &MenuArt, host: &mut dyn Host) {
    let black = Palette::from_bytes(&[0; 768]).unwrap();
    // FADE_PALETTE_SLOW: half a second.
    fade_in(&art.title.pixels, &black, &art.palette(), 30, host);
}

/// The palette going from `from` to `to` over `ticks` ticks, `screen`
/// still.
fn fade_in(screen: &[u8], from: &Palette, to: &Palette, ticks: u32, host: &mut dyn Host) {
    for step in 1..=ticks {
        let mut raw = [0u8; 768];
        for i in 0..256 {
            let (a, b) = (from.raw(i as u8), to.raw(i as u8));
            for c in 0..3 {
                let (a, b) = (i32::from(a[c]), i32::from(b[c]));
                raw[i * 3 + c] = (a + (b - a) * step as i32 / ticks as i32) as u8;
            }
        }
        host.tick(screen, &Palette::from_bytes(&raw).unwrap());
    }
}

const BUTTONS: usize = 7;
const EXIT: usize = BUTTONS - 1;

/// The menu's buttons: where they are, and which is lit.
struct Menu {
    rects: [(i32, i32, i32, i32); BUTTONS],
    expansions: bool,
    current: usize,
}

impl Menu {
    fn new(expansions: bool) -> Self {
        const X: i32 = 98 * 2;
        const W: i32 = 125 * 2;
        const H: i32 = 9 * 2;
        const EXIT_X_W: (i32, i32) = (128 * 2, 63 * 2);
        // Each a step below the last, from 25 * 2 down; New Missions takes
        // a place only when the Covert Operations are there, and closes the
        // steps up.
        let ystep = if expansions { 13 * 2 } else { 15 * 2 };
        let mut y = 25 * 2;
        let mut rects = [(0, 0, 0, 0); BUTTONS];
        for (i, rect) in rects.iter_mut().enumerate() {
            let (x, w) = if i == EXIT { EXIT_X_W } else { (X, W) };
            *rect = (x, y, w, H);
            if i > 0 || expansions {
                y += ystep;
            }
        }
        Self {
            rects,
            expansions,
            current: usize::from(!expansions),
        }
    }

    fn shown(&self, i: usize) -> bool {
        i > 0 || self.expansions
    }

    /// What a key does: the button it presses, if any. Up and Down go round
    /// the buttons.
    fn key(&mut self, key: &Key) -> Option<usize> {
        let first = usize::from(!self.expansions);
        match *key {
            Key::Click(x, y) => (0..BUTTONS).find(|&i| {
                let (bx, by, bw, bh) = self.rects[i];
                self.shown(i) && (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
            }),
            Key::Up => {
                self.current = if self.current <= first {
                    EXIT
                } else {
                    self.current - 1
                };
                None
            }
            Key::Down => {
                self.current = if self.current >= EXIT {
                    first
                } else {
                    self.current + 1
                };
                None
            }
            Key::Return => Some(self.current),
            _ => None,
        }
    }

    fn draw(&self, art: &MenuArt, ui: &UiArt, pressed: Option<usize>) -> Vec<u8> {
        const DIALOG: (i32, i32, i32, i32) = (85 * 2, 0, 152 * 2, 136 * 2);
        let mut canvas = Canvas::new(640, 400, (0, 0));
        canvas.pixels.copy_from_slice(&art.title.pixels);
        dialog_box(&mut canvas, ui, DIALOG, false);
        for (i, &rect) in self.rects.iter().enumerate() {
            if self.shown(i) {
                let label = &art.labels[i];
                let lit = i == self.current;
                text_button(&mut canvas, ui, rect, label, lit, pressed == Some(i), false);
            }
        }
        canvas.pixels
    }
}

/// The main menu over the title, until a button is picked.
///
/// port: MENUS.CPP Main_Menu
pub fn main_menu(art: &MenuArt, ui: &UiArt, host: &mut dyn Host) -> MenuChoice {
    let mut menu = Menu::new(art.expansions);
    let palette = art.palette();
    let mut screen = menu.draw(art, ui, None);
    loop {
        for key in host.tick(&screen, &palette) {
            let lit = menu.current;
            if let Some(i) = menu.key(&key) {
                // The button shown pushed in for a moment.
                menu.current = i;
                host.tick(&menu.draw(art, ui, Some(i)), &palette);
                return CHOICES[i];
            }
            if menu.current != lit {
                screen = menu.draw(art, ui, None);
            }
        }
    }
}

/// A message over the title with an OK button, until the button is clicked
/// or Return pressed: for the menu's buttons that lead nowhere yet.
pub fn notice(art: &MenuArt, ui: &UiArt, message: &[u8], host: &mut dyn Host) {
    let palette = art.palette();
    let ok = ui.strings.get(text::TXT_OK);
    let draw = |pressed: Option<usize>| {
        let box_ = message_box(ui, None, message, &[ok], 0, pressed, false);
        let mut screen = art.title.pixels.clone();
        let (ox, oy) = box_.canvas.origin;
        let rows = box_.canvas.pixels.chunks(box_.canvas.width as usize);
        for (y, row) in rows.enumerate() {
            let at = (oy as usize + y) * 640 + ox as usize;
            screen[at..at + row.len()].copy_from_slice(row);
        }
        let (bx, by, bw, bh) = box_.buttons[0];
        (screen, (ox + bx, oy + by, bw, bh))
    };
    let (screen, (x, y, w, h)) = draw(None);
    loop {
        for key in host.tick(&screen, &palette) {
            let hit = match key {
                Key::Click(cx, cy) => (x..x + w).contains(&cx) && (y..y + h).contains(&cy),
                Key::Return => true,
                _ => false,
            };
            if hit {
                host.tick(&draw(Some(0)).0, &palette);
                return;
            }
        }
    }
}

/// The menu fading to black, as the game quits.
///
/// port: INIT.CPP Select_Game (SEL_EXIT: `Fade_Palette_To(BlackPalette,
/// FADE_PALETTE_SLOW)`)
pub fn fade_out_menu(art: &MenuArt, ui: &UiArt, host: &mut dyn Host) {
    let mut menu = Menu::new(art.expansions);
    menu.current = EXIT;
    let screen = menu.draw(art, ui, None);
    let black = Palette::from_bytes(&[0; 768]).unwrap();
    fade_in(&screen, &art.palette(), &black, 30, host);
}

/// What choosing a side shows and plays.
pub struct SideArt {
    /// `CHOOSE.WSA`: the globe.
    pub globe: Wsa,
    /// `SIDES.PAL`: the colour between each pair, for the stretch.
    pub table: Vec<u8>,
    /// `12GRNGRD.FNT`: the score screen's font.
    pub font: Font,
    /// "GLOBAL DEFENSE INITIATIVE", "BROTHERHOOD OF NOD", "SELECT
    /// TRANSMISSION".
    names: [Vec<u8>; 3],
    /// How long the static (`STRUGGLE.AUD`) and each side's announcement
    /// (`GDI_SLCT.AUD`, `NOD_SLCT.AUD`) last, in ticks.
    lengths: [u32; 3],
}

impl SideArt {
    pub fn load(data: &mut GameData, strings: &StringTable) -> Result<Self> {
        let table = data.read("SIDES.PAL")?;
        if table.len() != 65536 {
            bail!("SIDES.PAL is {} bytes, not 65536", table.len());
        }
        let name = |n: usize| strings.get(n).to_vec();
        let length = |data: &mut GameData, file: &str| -> Result<u32> {
            let aud = td_formats::Aud::from_bytes(&data.read(file)?)?;
            let frames = aud.samples.len() as u64 / if aud.stereo { 2 } else { 1 };
            Ok((frames * 60 / u64::from(aud.rate.max(1))) as u32)
        };
        Ok(Self {
            globe: Wsa::from_bytes(data.read("CHOOSE.WSA")?)?,
            table,
            font: Font::from_bytes(data.read("12GRNGRD.FNT")?)?,
            names: [
                name(text::TXT_GDI_NAME),
                name(text::TXT_NOD_NAME),
                name(text::TXT_SEL_TRANS),
            ],
            lengths: [
                length(data, "STRUGGLE.AUD")?,
                length(data, "GDI_SLCT.AUD")?,
                length(data, "NOD_SLCT.AUD")?,
            ],
        })
    }
}

/// The side picked.
///
/// port: INTRO.CPP Choose_Side
pub fn choose_side(art: &SideArt, host: &mut dyn Host) -> House {
    const YELLOW: [u8; 16] = [
        0, 0xC9, 0xBA, 0x93, 0x61, 0xEE, 0xEE, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    const RED: [u8; 16] = [
        0, 0xA8, 0xD9, 0xDA, 0xE1, 0xD4, 0xDA, 0, 0xE1, 0, 0, 0, 0, 0, 0xD4, 0,
    ];
    const GRAY: [u8; 16] = [
        0, 0x17, 0x10, 0x12, 0x14, 0x1C, 0x12, 0x1C, 0x14, 0, 0, 0, 0, 0, 0x1C, 0,
    ];
    let mut show = Show::new(&art.font, host);
    show.table.clone_from(&art.table);
    if let Some(palette) = art.globe.palette() {
        show.palette = brighten(palette);
    }
    let mut globe = WsaPlayer::new(&art.globe, None);
    // Play_Sample(staticaud, 255, 64), started again when it ends (or
    // every 0x3F ticks).
    show.host.play("STRUGGLE.AUD", 64);
    let mut static_at = show.now;
    show.print(art.names[0].clone(), 0, 180, YELLOW);
    show.print(art.names[1].clone(), 180, 180, RED);
    show.print(art.names[2].clone(), 103, 190, GRAY);
    show.keys.clear();

    let frames = art.globe.frames;
    let mut frame = 0;
    // 255 until a side is picked; then the frame the globe stops on.
    let mut endframe = 255;
    let mut house = House::Good;
    let mut speech_until = 0;
    while endframe != frame || show.now < speech_until {
        let _ = globe.show_on(&art.globe, frame, &mut show.sysmem.pixels, 320);
        frame += 1;
        // SysMemPage.Blit(*PseudoSeenBuff, 0, 22, 0, 22, 320, 156)
        let band = 22 * 320..178 * 320;
        show.pseudo.pixels[band.clone()].copy_from_slice(&show.sysmem.pixels[band]);
        if show.now - static_at >= art.lengths[0].min(0x3F) {
            show.host.play("STRUGGLE.AUD", 64);
            static_at = show.now;
        }
        show.delay(3);
        if frame >= frames {
            frame = 0;
        }
        // One key a time, as Keyboard::Get.
        if endframe == 255
            && let Some(Key::Click(x, y)) = show.keys.pop_front()
            && y > 48 * 2
            && y < 150 * 2
        {
            if x > 18 * 2 && x < 148 * 2 {
                house = House::Good;
                endframe = 0;
                show.host.play("GDI_SLCT.AUD", 255);
                speech_until = show.now + art.lengths[1];
            } else if x > 160 * 2 && x < 300 * 2 {
                house = House::Bad;
                endframe = 14;
                show.host.play("NOD_SLCT.AUD", 255);
                speech_until = show.now + art.lengths[2];
            }
        }
    }
    // The names are wiped from the picture, which is shown once more.
    show.pseudo.fill(0, 180, 319, 199, 0);
    show.hid.fill(0, 360, 638, 398, 0);
    show.interpolate();
    let (screen, palette) = (show.hid.pixels.clone(), show.palette.clone());
    show.host.tick(&screen, &palette);
    house
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(expansions: bool, keys: &[Key]) -> Option<MenuChoice> {
        let mut menu = Menu::new(expansions);
        keys.iter().find_map(|k| menu.key(k)).map(|i| CHOICES[i])
    }

    #[test]
    fn clicks_pick_buttons() {
        // Start New Game is the second button, a step of 26 down.
        assert_eq!(
            pick(true, &[Key::Click(300, 76 + 5)]),
            Some(MenuChoice::StartNewGame)
        );
        // Exit Game, narrower, at the bottom.
        let exit = 50 + 6 * 26 + 5;
        assert_eq!(pick(true, &[Key::Click(300, exit)]), Some(MenuChoice::Exit));
        assert_eq!(pick(true, &[Key::Click(200, exit)]), None);
        assert_eq!(pick(true, &[Key::Click(10, 10)]), None);
        // Without the Covert Operations, Start New Game is at the top and
        // the steps are 30.
        assert_eq!(
            pick(false, &[Key::Click(300, 55)]),
            Some(MenuChoice::StartNewGame)
        );
        assert_eq!(
            pick(false, &[Key::Click(300, 50 + 5 * 30 + 5)]),
            Some(MenuChoice::Exit)
        );
    }

    #[test]
    fn the_keys_go_round() {
        assert_eq!(pick(true, &[Key::Return]), Some(MenuChoice::NewMissions));
        assert_eq!(pick(true, &[Key::Up, Key::Return]), Some(MenuChoice::Exit));
        let round = [[Key::Down; 7].as_slice(), &[Key::Return]].concat();
        assert_eq!(pick(true, &round), Some(MenuChoice::NewMissions));
        // Without the Covert Operations, New Missions is skipped.
        assert_eq!(pick(false, &[Key::Return]), Some(MenuChoice::StartNewGame));
        assert_eq!(
            pick(false, &[Key::Up, Key::Up, Key::Return]),
            Some(MenuChoice::Intro)
        );
        let round = [[Key::Down; 6].as_slice(), &[Key::Return]].concat();
        assert_eq!(pick(false, &round), Some(MenuChoice::StartNewGame));
    }
}
