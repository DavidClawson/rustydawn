//! The score screen shown after a mission is won: the animated background,
//! the ratings counting up, the casualty and building graphs, the money left
//! and the hall of fame, where the player types a name.
//!
//! The original draws a 320×200 picture, stretches it to 640×400 with a
//! colour-blending table (filling only the even lines), and prints its text
//! at full resolution on a page of its own that it copies over the picture
//! in listed rectangles. This port keeps those pages and steps, so the
//! screen looks as the 1995 game's did. The show is written as straight-line
//! code, as the original is, and runs against a [`Host`] that presents each
//! frame and waits for the next tick (1/60 s).
//!
//! Not ported yet: Nod's version (its graphs of infantrymen falling and a
//! factory blowing up, and its logo), the win music (THEME_WIN1), and
//! Ctrl+Q to skip to the end.
//!
//! port: SCORE.CPP ScoreClass::Presentation and the classes it animates;
//! INTERPAL.CPP Interpolate_2X_Scale (Vanilla-Conquer's port of the 1995
//! code, mode 0) and Increase_Palette_Luminance

use std::collections::VecDeque;

use anyhow::{Result, bail};
use td_data::text::*;
use td_formats::{Font, Palette, Shp, StringTable, Wsa, WsaPlayer};
use td_sim::house::House;
use td_sim::score::Score;

use crate::game_data::GameData;
use crate::ui::Canvas;

/// The number of names in the hall of fame (C++ `NUMFAMENAMES`).
pub const NUM_FAME: usize = 7;
/// A hall-of-fame name's bytes, with its terminating NUL (`MAX_FAMENAME_LENGTH`).
const FAME_NAME: usize = 12;

/// One line of the hall of fame, as `HALLFAME.DAT` stores it (20 bytes:
/// the name, then the score and the scenario number as 32-bit integers).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fame {
    pub name: [u8; FAME_NAME],
    pub score: i32,
    pub level: i32,
}

impl Fame {
    /// The name, up to its NUL.
    pub fn name(&self) -> &[u8] {
        let end = self.name.iter().position(|&c| c == 0).unwrap_or(FAME_NAME);
        &self.name[..end]
    }
}

/// Reads a hall of fame; what's missing is blank.
pub fn read_fame(bytes: &[u8]) -> [Fame; NUM_FAME] {
    std::array::from_fn(|i| {
        let Some(entry) = bytes.get(i * 20..i * 20 + 20) else {
            return Fame::default();
        };
        let int = |at: usize| i32::from_le_bytes(entry[at..at + 4].try_into().unwrap());
        Fame {
            name: entry[..FAME_NAME].try_into().unwrap(),
            score: int(12),
            level: int(16),
        }
    })
}

pub fn write_fame(fame: &[Fame; NUM_FAME]) -> Vec<u8> {
    let mut out = Vec::with_capacity(NUM_FAME * 20);
    for f in fame {
        out.extend_from_slice(&f.name);
        out.extend_from_slice(&f.score.to_le_bytes());
        out.extend_from_slice(&f.level.to_le_bytes());
    }
    out
}

/// A key press or mouse click, as the original's keyboard buffer holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A character key, as ASCII.
    Char(u8),
    Backspace,
    Return,
    /// Anything else, mouse clicks included: it skips ahead, but types nothing.
    Other,
}

/// What the show runs on.
pub trait Host {
    /// Shows `screen` (640×400 palette indices) in `palette`, waits for the
    /// next tick, and returns the keys pressed meanwhile.
    fn tick(&mut self, screen: &[u8], palette: &Palette) -> Vec<Key>;
    /// Plays a sound (an `.AUD` file's name) at a volume out of 255.
    fn play(&mut self, sound: &'static str, volume: u8);
}

/// The files the score screen draws with.
pub struct ScoreArt {
    house: House,
    background: Wsa,
    /// For each pair of colours, the colour between them (256×256).
    interpolation: Vec<u8>,
    /// `12GRNGRD.FNT`
    font: Font,
    time: Shp,
    hiscore1: Shp,
    hiscore2: Shp,
    bar_yellow: Shp,
    bar_red: Shp,
    creds: Shp,
    /// Strings TXT_MAP_CLICK2 (576) to TXT_SCORE_NOD (594).
    strings: Vec<Vec<u8>>,
}

const FIRST_STRING: usize = TXT_MAP_CLICK2;

impl ScoreArt {
    /// Loads the art for `house`'s screen. Only GDI's is ported so far.
    pub fn load(data: &mut GameData, strings: &StringTable, house: House) -> Result<Self> {
        if house != House::Good {
            bail!("only GDI's score screen is ported so far");
        }
        let shape = |data: &mut GameData, name: &str| -> Result<Shp> {
            Ok(Shp::from_bytes(data.read(name)?)?)
        };
        Ok(Self {
            house,
            background: Wsa::from_bytes(data.read("S-GDIIN2.WSA")?)?,
            interpolation: {
                let table = data.read("SCORPAL1.PAL")?;
                if table.len() != 256 * 256 {
                    bail!("SCORPAL1.PAL is {} bytes, not 65536", table.len());
                }
                table
            },
            font: Font::from_bytes(data.read("12GRNGRD.FNT")?)?,
            time: shape(data, "TIME.SHP")?,
            hiscore1: shape(data, "HISCORE1.SHP")?,
            hiscore2: shape(data, "HISCORE2.SHP")?,
            bar_yellow: shape(data, "BAR3YLW.SHP")?,
            bar_red: shape(data, "BAR3RED.SHP")?,
            creds: shape(data, "CREDS.SHP")?,
            strings: (FIRST_STRING..=TXT_SCORE_NOD)
                .map(|i| strings.get(i).to_vec())
                .collect(),
        })
    }

    fn text(&self, id: usize) -> &[u8] {
        &self.strings[id - FIRST_STRING]
    }
}

// Colours of the game palette (C++ ColorType).
const TBLACK: u8 = 0;
const LTBLUE: u8 = 10;
const BLACK: u8 = 12;
const WHITE: u8 = 15;

const RED_PAL: [u8; 16] = [
    0x20, 0x22, 0x24, 0x26, 0x28, 0x28, 0x28, 0x28, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x21, 0x2F,
];
const GREEN_PAL: [u8; 16] = [
    0x10, 0x12, 0x14, 0x16, 0x18, 0x18, 0x18, 0x18, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x10, 0x1F,
];
const BLUE_PAL: [u8; 16] = [
    0x60, 0x62, 0x64, 0x66, 0x68, 0x68, 0x68, 0x68, 0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x6D, 0x61, 0x6F,
];
const WHITE_PAL: [u8; 16] = [WHITE; 16];
const BLACK_PAL: [u8; 16] = [BLACK; 16];

/// Ticks per palette fade (C++ FADE_PALETTE_FAST, TIMER_SECOND / 8).
const FADE_FAST: u32 = 60 / 8;
/// The most rectangles the text page is copied through (TEXTBLIT.H MAX_ENTRIES).
const MAX_BLITS: usize = 128;
/// The most animated objects at once (MAXSCOREOBJS).
const MAX_OBJS: usize = 8;
const HALLFAME_X: i32 = 19;
const HALLFAME_Y: i32 = 120;
/// The longest bar of the GDI graphs (SIZEGBAR).
const SIZE_G_BAR: i32 = 119;

#[derive(Clone, Copy)]
enum Anim {
    Time,
    Hiscore1,
    Hiscore2,
    Creds,
}

/// An animated thing on the screen (C++ ScoreAnimClass and its children).
enum Obj {
    /// A looping shape (ScoreTimeClass); the credits counter also ticks and
    /// rings (ScoreCredsClass).
    Shape {
        anim: Anim,
        x: i32,
        y: i32,
        stage: u16,
        max: u16,
        reset: u32,
        due: u32,
    },
    /// Text typed out a letter a tick, each new letter white (ScorePrintClass).
    Print {
        text: Vec<u8>,
        x: i32,
        y: i32,
        palette: [u8; 16],
        stage: usize,
        due: u32,
    },
    /// A typed letter zooming down into place (ScoreScaleClass).
    Scale {
        letter: u8,
        x: i32,
        y: i32,
        palette: [u8; 16],
        stage: usize,
        due: u32,
    },
}

/// Runs the score screen for `score`, putting the player into `fame`.
///
/// port: SCORE.CPP ScoreClass::Presentation
pub fn presentation(
    art: &ScoreArt,
    score: &Score,
    fame: &mut [Fame; NUM_FAME],
    host: &mut dyn Host,
) {
    let mut show = Show::new(art, host);
    show.run(score, fame);
}

struct Show<'a> {
    art: &'a ScoreArt,
    host: &'a mut dyn Host,
    /// The 320×200 picture (PseudoSeenBuff).
    pseudo: Canvas,
    /// A 320×200 scratch page (SysMemPage).
    sysmem: Canvas,
    /// The 640×400 text page (TextPrintBuffer).
    text: Canvas,
    /// The 640×400 screen being built (HidPage).
    hid: Canvas,
    /// Where the text page is copied onto the screen: source x and y, then
    /// destination x and y, width and height (TextBlitClass).
    blits: Vec<[i32; 6]>,
    objs: [Option<Obj>; MAX_OBJS],
    /// The font's colours (Set_Font_Palette).
    font_palette: [u8; 16],
    palette: Palette,
    keys: VecDeque<Key>,
    /// Set by text still typing out (StillUpdating).
    still_updating: bool,
    now: u32,
    /// The name cursor's last place, colour and next change (Animate_Cursor's
    /// statics).
    cursor: (i32, bool, u32),
}

impl<'a> Show<'a> {
    fn new(art: &'a ScoreArt, host: &'a mut dyn Host) -> Self {
        Self {
            art,
            host,
            pseudo: Canvas::new(320, 200, (0, 0)),
            sysmem: Canvas::new(320, 200, (0, 0)),
            text: Canvas::new(640, 400, (0, 0)),
            hid: Canvas::new(640, 400, (0, 0)),
            blits: Vec::new(),
            objs: Default::default(),
            font_palette: [0; 16],
            palette: Palette::from_bytes(&[0; 768]).unwrap(),
            keys: VecDeque::new(),
            still_updating: false,
            now: 0,
            cursor: (0, false, 0),
        }
    }

    fn run(&mut self, score: &Score, fame: &mut [Fame; NUM_FAME]) {
        let art = self.art;
        let house = art.house as usize;
        let (gkilled, nkilled, ckilled) = (
            score.units_lost[0] as i32,
            score.units_lost[1] as i32,
            score.units_lost[2] as i32,
        );
        let (gbkilled, nbkilled, cbkilled) = (
            score.buildings_lost[0] as i32,
            score.buildings_lost[1] as i32,
            score.buildings_lost[2] as i32,
        );
        let (leadership, efficiency) = (score.leadership as i32, score.efficiency as i32);
        let total = score.total as i32;

        // The background builds itself up, fading in from black.
        let wsa = &art.background;
        let mut player = WsaPlayer::new(wsa, None);
        let target = match wsa.palette() {
            Some(p) => brighten(p),
            None => self.palette.clone(),
        };
        if let Ok(picture) = player.show(wsa, 1) {
            self.pseudo.pixels.copy_from_slice(picture);
        }
        self.interpolate();
        self.fade_to(&target);
        self.host.play("COUNTRY4.AUD", 90);
        for frame in 1..wsa.frames {
            if let Ok(picture) = player.show(wsa, frame) {
                self.pseudo.pixels.copy_from_slice(picture);
            }
            self.delay(2);
        }

        let shape = |anim, x, y, max, reset| Obj::Shape {
            anim,
            x,
            y,
            stage: 0,
            max,
            reset,
            due: 0,
        };
        self.objs[0] = Some(shape(Anim::Time, 233, 2, 30, 4));
        self.objs[1] = Some(shape(Anim::Hiscore1, 4, 97, 10, 4));
        self.objs[2] = Some(shape(Anim::Hiscore2, 8, 172, 10, 4));
        self.sysmem.pixels.copy_from_slice(&self.pseudo.pixels);

        // The ratings count up.
        self.print(art.text(TXT_SCORE_TIME).to_vec(), 206, 3, GREEN_PAL);
        self.print(art.text(TXT_SCORE_LEAD).to_vec(), 182, 26, GREEN_PAL);
        self.print(art.text(TXT_SCORE_EFFI).to_vec(), 182, 38, GREEN_PAL);
        self.print(art.text(TXT_SCORE_TOTA).to_vec(), 182, 50, GREEN_PAL);
        self.host.play("SFX4.AUD", 120);
        self.delay(13);
        let max = leadership.max(efficiency);
        let mut counter = 0;
        self.keys.clear();
        self.blit_add(264 * 2, 26 * 2, 4 * 12, 12);
        self.blit_add(264 * 2, 38 * 2, 4 * 12, 12);
        self.blit_add(264 * 2, 50 * 2, 4 * 12, 12);
        self.blit_add(275 * 2, 9 * 2, 64, 12);
        let mut i = 0;
        while i <= 160 {
            self.font_palette = GREEN_PAL;
            self.count_up(b"%3d%%", i, leadership, 264, 26);
            if i >= 30 {
                self.count_up(b"%3d%%", i - 30, efficiency, 264, 38);
            }
            if i >= 60 {
                self.count_up(b"%3d", counter, total, 264, 50);
                counter += total / 100;
            }
            self.print_minutes(score.minutes as i32);
            self.delay(1);
            self.host.play("BEEPY6.AUD", 60);
            if !self.keys.is_empty() && i < max - 5 {
                i = 158;
                self.keys.clear();
            }
            i += 1;
        }
        self.count_up(b"%3d", total, total, 264, 50);
        self.delay(60);

        // Casualties.
        const CASUALTIES_X: [i32; 2] = [144, 146];
        const CASUALTIES_Y: [i32; 2] = [78, 90];
        const GDI_X: [i32; 2] = [150, 224];
        const GDI_Y: [i32; 2] = [90, 90];
        const NOD_X: [i32; 2] = [150, 224];
        const NOD_Y: [i32; 2] = [102, 102];
        const BUILDINGS_GDI_Y: [i32; 2] = [138, 128];
        const BUILDINGS_NOD_Y: [i32; 2] = [150, 140];
        self.host.play("SFX4.AUD", 90);
        self.print(
            art.text(TXT_SCORE_CASU).to_vec(),
            CASUALTIES_X[house],
            CASUALTIES_Y[house],
            RED_PAL,
        );
        self.delay(9);
        self.print(
            art.text(TXT_SCORE_GDI).to_vec(),
            GDI_X[house],
            GDI_Y[house],
            RED_PAL,
        );
        self.print(
            art.text(TXT_SCORE_NOD).to_vec(),
            NOD_X[house],
            NOD_Y[house],
            RED_PAL,
        );
        self.delay(6);
        self.font_palette = RED_PAL;
        self.gdi_graph(gkilled + ckilled, nkilled, 88);

        // Buildings lost.
        self.host.play("SFX4.AUD", 90);
        self.print(art.text(TXT_SCORE_BUIL).to_vec(), 144, 126, GREEN_PAL);
        self.delay(9);
        self.print(
            art.text(TXT_SCORE_GDI).to_vec(),
            GDI_X[house],
            BUILDINGS_GDI_Y[house],
            GREEN_PAL,
        );
        self.print(
            art.text(TXT_SCORE_NOD).to_vec(),
            GDI_X[house],
            BUILDINGS_NOD_Y[house],
            GREEN_PAL,
        );
        self.delay(7);
        self.gdi_graph(gbkilled + cbkilled, nbkilled, 136);
        while self.still_updating {
            self.delay(1);
        }
        self.keys.clear();
        self.show_credits(score.money, GREEN_PAL);

        // The hall of fame.
        self.host.play("SFX4.AUD", 90);
        self.print(art.text(TXT_SCORE_TOP).to_vec(), 28, 110, BLUE_PAL);
        self.delay(9);
        if fame[NUM_FAME - 1].score >= total {
            fame[NUM_FAME - 1].score = 0;
        }
        let index = (0..NUM_FAME).find(|&i| total > fame[i].score);
        if let Some(index) = index {
            fame[index..].rotate_right(1);
            let mut name = [b' '; FAME_NAME];
            name[FAME_NAME - 1] = 0;
            fame[index] = Fame {
                name,
                score: total,
                level: i32::from(score.level),
            };
        }
        for (i, entry) in fame.iter().enumerate() {
            let y = HALLFAME_Y + i as i32 * 8;
            self.print(entry.name().to_vec(), HALLFAME_X, y, BLUE_PAL);
            if entry.score != 0 {
                let score = sprintf(b"%d", &[entry.score]);
                self.print(score, HALLFAME_X + 6 * 15, y, BLUE_PAL);
                let level = if entry.level < 20 {
                    sprintf(b"%d", &[entry.level])
                } else {
                    b"**".to_vec()
                };
                self.print(level, HALLFAME_X + 6 * 12, y, BLUE_PAL);
                self.delay(13);
            }
        }
        while self.still_updating {
            self.delay(1);
        }
        self.keys.clear();
        // The player always gets onto the list: the last place is cleared
        // when its score is no lower (so the original's "click to continue"
        // branch is never taken).
        if let Some(index) = index {
            let y = HALLFAME_Y + index as i32 * 8;
            self.input_name(&mut fame[index].name, HALLFAME_X, y, BLUE_PAL);
        }

        self.keys.clear();
        self.objs = Default::default();
        self.fade_to(&Palette::from_bytes(&[0; 768]).unwrap());
    }

    /// Draws the picture onto the screen, stretched, then the listed parts of
    /// the text page over it.
    fn compose(&mut self) {
        self.interpolate();
        for &[sx, sy, dx, dy, w, h] in &self.blits {
            for row in 0..h {
                for col in 0..w {
                    let (x, y) = (sx + col, sy + row);
                    if !(0..640).contains(&x) || !(0..400).contains(&y) {
                        continue;
                    }
                    let p = self.text.pixels[(y * 640 + x) as usize];
                    let (x, y) = (dx + col, dy + row);
                    if p != 0 && (0..640).contains(&x) && (0..400).contains(&y) {
                        self.hid.pixels[(y * 640 + x) as usize] = p;
                    }
                }
            }
        }
    }

    /// Stretches the 320×200 picture onto the even lines of the screen, each
    /// pixel followed by the colour between it and the next.
    ///
    /// port: Interpolate_2X_Scale, Asm_Interpolate (mode 0)
    fn interpolate(&mut self) {
        let table = &self.art.interpolation;
        for row in 0..200 {
            let src = &self.pseudo.pixels[row * 320..][..320];
            let dst = &mut self.hid.pixels[row * 2 * 640..][..640];
            for i in 0..319 {
                dst[2 * i] = src[i];
                dst[2 * i + 1] = table[usize::from(src[i]) * 256 + usize::from(src[i + 1])];
            }
            dst[638] = src[319];
            dst[639] = 0;
        }
    }

    /// Shows the screen and waits a tick.
    fn tick(&mut self) {
        let keys = self.host.tick(&self.hid.pixels, &self.palette);
        self.keys.extend(keys);
        self.now += 1;
    }

    /// Runs the animations for `ticks` ticks.
    ///
    /// port: Call_Back_Delay
    fn delay(&mut self, ticks: u32) {
        let end = self.now + ticks;
        loop {
            self.animate();
            self.compose();
            if self.now >= end {
                break;
            }
            self.tick();
        }
    }

    /// Fades the palette to `target` (FADE_PALETTE_FAST), the screen still.
    fn fade_to(&mut self, target: &Palette) {
        let start = self.palette.clone();
        for step in 1..=FADE_FAST {
            let mut raw = [0u8; 768];
            for i in 0..256 {
                let (a, b) = (start.raw(i as u8), target.raw(i as u8));
                for c in 0..3 {
                    let (a, b) = (i32::from(a[c]), i32::from(b[c]));
                    raw[i * 3 + c] = (a + (b - a) * step as i32 / FADE_FAST as i32) as u8;
                }
            }
            self.palette = Palette::from_bytes(&raw).unwrap();
            self.tick();
        }
    }

    fn blit_add(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if self.blits.len() < MAX_BLITS {
            self.blits.push([x, y, x, y, w, h]);
        }
    }

    /// Puts an object in the first free slot, if there is one, and returns
    /// the slot (0 when full, as the original).
    ///
    /// port: Alloc_Object
    fn alloc(&mut self, obj: Obj) -> usize {
        match self.objs.iter().position(Option::is_none) {
            Some(i) => {
                self.objs[i] = Some(obj);
                i
            }
            None => 0,
        }
    }

    /// Starts text typing out at (x, y) on the 320×200 grid.
    ///
    /// port: ScorePrintClass::ScorePrintClass, ScoreAnimClass::ScoreAnimClass
    fn print(&mut self, text: Vec<u8>, x: i32, y: i32, palette: [u8; 16]) -> usize {
        let width = self.art.font.text_width(&text, 0);
        self.blit_add(x * 2, y * 2, 2 * width, 16);
        self.alloc(Obj::Print {
            text,
            x,
            y,
            palette,
            stage: 0,
            due: self.now,
        })
    }

    /// Prints on the text page in the font's current colours, `fg` for its
    /// colour 1 and `bg` for 0 (TBLACK leaves the page alone).
    ///
    /// port: Buffer_Print
    fn text_print(&mut self, s: &[u8], x: i32, y: i32, fg: u8, bg: u8) {
        let mut colors = self.font_palette;
        colors[0] = bg;
        colors[1] = fg;
        self.art
            .font
            .print(&mut self.text.pixels, 640, s, (x, y), 0, &colors);
    }

    /// Runs each object's animation step.
    ///
    /// port: Animate_Score_Objs
    fn animate(&mut self) {
        self.still_updating = false;
        for i in 0..MAX_OBJS {
            if let Some(obj) = self.objs[i].take() {
                self.objs[i] = self.update(obj);
            }
        }
    }

    /// One object's step; `None` when it's finished.
    fn update(&mut self, mut obj: Obj) -> Option<Obj> {
        let now = self.now;
        match &mut obj {
            Obj::Shape {
                anim,
                x,
                y,
                stage,
                max,
                reset,
                due,
            } => {
                if now >= *due {
                    *due = now + *reset;
                    *stage += 1;
                    if *stage >= *max {
                        *stage = 0;
                    }
                    let art = self.art;
                    let shape = match anim {
                        Anim::Time => &art.time,
                        Anim::Hiscore1 => &art.hiscore1,
                        Anim::Hiscore2 => &art.hiscore2,
                        Anim::Creds => {
                            if *stage < 22 {
                                self.host.play("CLOCK1.AUD", 70);
                            } else if *stage == 24 {
                                self.host.play("CASHTURN.AUD", 70);
                            }
                            &art.creds
                        }
                    };
                    self.pseudo
                        .shape(shape, *stage, (*x, *y), (0, 0, 320, 200), None);
                }
            }
            Obj::Print {
                text,
                x,
                y,
                palette,
                stage,
                due,
            } => {
                let at = |i: usize| text.get(i).copied().unwrap_or(0);
                if *stage > 0 && at(*stage - 1) == 0 {
                    let w = *stage as i32 * 6 + 14;
                    self.blit_add(*x * 2, *y * 2, w, 16);
                    return None;
                }
                self.still_updating = true;
                if now >= *due {
                    *due = now + 1;
                    let pos = *x + *stage as i32 * 6;
                    let (x, y) = (pos, *y);
                    if *stage > 0 {
                        let c = [at(*stage - 1)];
                        self.font_palette = BLACK_PAL;
                        self.text_print(&c, 2 * (x - 6), 2 * (y - 1), TBLACK, TBLACK);
                        self.text_print(&c, 2 * (x - 6), 2 * (y + 1), TBLACK, TBLACK);
                        self.text_print(&c, 2 * (x - 6 + 1), 2 * y, TBLACK, TBLACK);
                        self.font_palette = *palette;
                        self.text_print(&c, 2 * (x - 6), 2 * y, TBLACK, TBLACK);
                    }
                    if at(*stage) != 0 {
                        let c = [at(*stage)];
                        self.font_palette = WHITE_PAL;
                        self.text_print(&c, x * 2, 2 * (y - 1), TBLACK, TBLACK);
                        self.text_print(&c, x * 2, 2 * (y + 1), TBLACK, TBLACK);
                        self.text_print(&c, (x + 1) * 2, 2 * y, TBLACK, TBLACK);
                    }
                    *stage += 1;
                }
            }
            Obj::Scale {
                letter,
                x,
                y,
                palette,
                stage,
                due,
            } => {
                const DEST_X: [i32; 6] = [0, 80, 107, 134, 180, 228];
                const DEST_W: [i32; 6] = [6, 20, 30, 40, 60, 80];
                if now >= *due {
                    *due = now + 1;
                    if *stage != 5 {
                        // Put back what the last, bigger letter covered.
                        let (dx, w) = (DEST_X[*stage + 1] * 2, DEST_W[*stage + 1] * 2);
                        copy_rect(
                            &self.text,
                            &mut self.hid,
                            (dx, *y * 2),
                            (dx, *y * 2),
                            (w, w),
                            false,
                        );
                    }
                    self.font_palette = *palette;
                    if *stage > 0 {
                        self.text.fill(0, 0, 7 * 2, 7 * 2, TBLACK);
                        self.text_print(&[*letter], 0, 0, TBLACK, TBLACK);
                        let w = DEST_W[*stage] * 2;
                        scale(
                            &self.text,
                            (0, 0, 5 * 2, 5 * 2),
                            &mut self.hid,
                            (DEST_X[*stage] * 2, *y * 2, w, w),
                        );
                        *stage -= 1;
                    } else {
                        self.text_print(&[*letter], *x * 2, *y * 2, TBLACK, TBLACK);
                        return None;
                    }
                }
            }
        }
        Some(obj)
    }

    /// Prints a number (at most `max`) over a black box on the text page.
    ///
    /// port: ScoreClass::Count_Up_Print
    fn count_up(&mut self, format: &[u8], value: i32, max: i32, x: i32, y: i32) {
        let s = sprintf(format, &[value.min(max)]);
        let width = s.len() as i32 * 7;
        self.text
            .fill(x * 2, y * 2, (x + width) * 2, (y + 7) * 2, BLACK);
        self.text_print(&s, x * 2, y * 2, WHITE, TBLACK);
    }

    /// port: ScoreClass::Print_Minutes
    fn print_minutes(&mut self, mut minutes: i32) {
        let s = if minutes >= 60 {
            if minutes / 60 > 9 {
                minutes = 9 * 60 + 59;
            }
            sprintf(
                self.art.text(TXT_SCORE_TIMEFORMAT1),
                &[minutes / 60, minutes % 60],
            )
        } else {
            sprintf(self.art.text(TXT_SCORE_TIMEFORMAT2), &[minutes])
        };
        self.text_print(&s, 275 * 2, 9 * 2, TBLACK, TBLACK);
    }

    /// Two bars, GDI's yellow and Nod's red, growing to their counts.
    ///
    /// port: ScoreClass::Do_GDI_Graph
    fn gdi_graph(&mut self, gkilled: i32, nkilled: i32, ypos: i32) {
        let art = self.art;
        let mut max = gkilled.max(nkilled).max(1);
        let (mut gdi, mut nod) = (gkilled * SIZE_G_BAR / max, nkilled * SIZE_G_BAR / max);
        if max < 20 {
            gdi = gkilled * 5;
            nod = nkilled * 5;
        }
        max = gdi.max(nod).max(1);
        self.sysmem.fill(0, 0, 124, 9, TBLACK);
        self.sysmem
            .shape(&art.bar_red, 120, (0, 0), (0, 0, 320, 200), None);
        for (bar, shape, killed, length) in [
            (0, &art.bar_yellow, gkilled, gdi),
            (12, &art.bar_red, nkilled, nod),
        ] {
            let y = ypos + bar;
            self.blit_add(2 * 297, 2 * (y + 2), 5 * 12, 12);
            for i in 1..=length {
                if i != length {
                    self.pseudo
                        .shape(shape, i as u16, (172, y), (0, 0, 320, 200), None);
                } else {
                    copy_rect(
                        &self.sysmem,
                        &mut self.pseudo,
                        (0, 0),
                        (172, y),
                        (3 + length, 9),
                        false,
                    );
                }
                self.count_up(b"%d", i * killed / max, killed, 297, y + 2);
                if self.keys.is_empty() {
                    self.host.play("BEEPY6.AUD", 110);
                    self.delay(2);
                }
            }
            self.pseudo
                .shape(shape, length as u16, (172, y), (0, 0, 320, 200), None);
            self.count_up(b"%d", killed, killed, 297, y + 2);
            if self.keys.is_empty() {
                self.delay(40);
            }
        }
    }

    /// The money left counting up, beside a spinning counter.
    ///
    /// port: ScoreClass::Show_Credits
    fn show_credits(&mut self, money: i32, palette: [u8; 16]) {
        const CREDS_X: [i32; 2] = [276, 276];
        const CREDS_Y: [i32; 2] = [173, 58];
        const CREDP_X: [i32; 2] = [228, 236];
        const CREDP_Y: [i32; 2] = [189 - 12, 74];
        const CREDT_X: [i32; 2] = [182, 182];
        const CREDT_Y: [i32; 2] = [179 - 12, 62];
        let house = self.art.house as usize;
        let text = self.art.text(TXT_SCORE_ENDCRED).to_vec();
        self.print(text, CREDT_X[house], CREDT_Y[house], palette);
        self.delay(15);
        let slot = self.alloc(Obj::Shape {
            anim: Anim::Creds,
            x: CREDS_X[house],
            y: CREDS_Y[house],
            stage: 0,
            max: 32,
            reset: 2,
            due: self.now,
        });
        let min = money / 100;
        let mut i = -50;
        let (px, py) = (CREDP_X[house], CREDP_Y[house]);
        self.blit_add(2 * px, 2 * py, 5 * 12, 12);
        loop {
            let mut add = 5;
            if money - i > 100 {
                add += 15;
            }
            if money - i > 1000 {
                add += 30;
            }
            add = add.max(min);
            i = (i + add).max(0);
            self.font_palette = palette;
            self.count_up(b"%d", i, money, px, py);
            self.delay(2);
            if !self.keys.is_empty() {
                i = money - 5;
                self.keys.clear();
            }
            if i >= money {
                break;
            }
        }
        while matches!(self.objs[slot], Some(Obj::Shape { stage, .. }) if stage >= 20) {
            self.delay(1);
        }
        self.objs[slot] = None;
    }

    /// The player types a name, each letter zooming into place, until Return.
    ///
    /// port: ScoreClass::Input_Name, Animate_Cursor
    fn input_name(&mut self, name: &mut [u8; FAME_NAME], x: i32, y: i32, palette: [u8; 16]) {
        let last = FAME_NAME as i32 - 2;
        let mut index = 0;
        self.sysmem.pixels.copy_from_slice(&self.pseudo.pixels);
        loop {
            self.animate();
            self.animate_cursor(index, y);
            self.compose();
            self.tick();
            let Some(mut key) = self.keys.pop_front() else {
                continue;
            };
            if index == last {
                self.keys.clear();
            }
            if key == Key::Backspace && index == last {
                let c = name[index as usize];
                if c != 0 && c != b' ' {
                    key = Key::Char(b' ');
                }
            }
            match key {
                Key::Return => break,
                Key::Backspace => {
                    if index > 0 {
                        index -= 1;
                        name[index as usize] = 0;
                        let x6 = x + index * 6;
                        self.pseudo.fill(x6, y, x6 + 6, y + 6, TBLACK);
                        self.sysmem.fill(x6, y, x6 + 6, y + 6, TBLACK);
                        self.text
                            .fill(x6 * 2, y * 2, (x6 + 6) * 2, (y + 6) * 2, BLACK);
                    }
                }
                Key::Char(c) => {
                    let c = c.to_ascii_uppercase();
                    if (b'!'..=b'~').contains(&c) || c == b' ' {
                        let x6 = x + index * 6;
                        self.pseudo.fill(x6, y, x6 + 6, y + 5, TBLACK);
                        self.sysmem.fill(x6, y, x6 + 6, y + 5, TBLACK);
                        self.text
                            .fill(2 * x6, y * 2, 2 * (x6 + 6), 2 * (y + 6), BLACK);
                        name[index as usize] = c;
                        name[index as usize + 1] = 0;
                        self.host.play("KEYSTROK.AUD", 255);
                        let width = self.art.font.text_width(&[c], 0);
                        self.blit_add(x6 * 2, y * 2, 2 * width, 16);
                        let slot = self.alloc(Obj::Scale {
                            letter: c,
                            x: x6,
                            y,
                            palette,
                            stage: 5,
                            due: self.now,
                        });
                        while self.objs[slot].is_some() {
                            self.delay(1);
                        }
                        if index < last {
                            index += 1;
                        }
                    }
                }
                Key::Other => {}
            }
        }
    }

    /// port: Animate_Cursor
    fn animate_cursor(&mut self, pos: i32, y: i32) {
        let y = y + 7;
        let (last, state, due) = &mut self.cursor;
        let at = |p: i32| HALLFAME_X + p * 6;
        if pos != *last {
            self.pseudo.line(at(*last), y, at(*last) + 5, y, TBLACK);
            self.text
                .fill(2 * at(*last), 2 * y, 2 * (at(*last) + 5), 2 * y + 1, BLACK);
            *last = pos;
            *state = false;
        }
        let (line, fill) = if *state {
            (LTBLUE, LTBLUE)
        } else {
            (TBLACK, BLACK)
        };
        self.pseudo.line(at(pos), y, at(pos) + 5, y, line);
        self.text
            .fill(2 * at(pos), 2 * y, 2 * (at(pos) + 5), 2 * y + 1, fill);
        if self.now >= *due {
            *state = !*state;
            *due = self.now + 5;
        }
    }
}

/// Copies a `w`×`h` rectangle from one page to another, leaving out colour 0
/// if `transparent`.
///
/// port: GraphicViewPortClass::Blit
fn copy_rect(
    from: &Canvas,
    to: &mut Canvas,
    (sx, sy): (i32, i32),
    (dx, dy): (i32, i32),
    (w, h): (i32, i32),
    transparent: bool,
) {
    for row in 0..h {
        for col in 0..w {
            let (x, y) = (sx + col, sy + row);
            if !(0..from.width).contains(&x) || !(0..from.height).contains(&y) {
                continue;
            }
            let p = from.pixels[(y * from.width + x) as usize];
            if transparent && p == 0 {
                continue;
            }
            to.put(dx + col, dy + row, p);
        }
    }
}

/// Stretches a rectangle of one page onto another, leaving out colour 0.
///
/// port: GraphicViewPortClass::Scale (transparent)
fn scale(
    from: &Canvas,
    (sx, sy, sw, sh): (i32, i32, i32, i32),
    to: &mut Canvas,
    (dx, dy, dw, dh): (i32, i32, i32, i32),
) {
    for row in 0..dh {
        for col in 0..dw {
            let (x, y) = (sx + col * sw / dw, sy + row * sh / dh);
            let p = from.pixels[(y * from.width + x) as usize];
            if p != 0 {
                to.put(dx + col, dy + row, p);
            }
        }
    }
}

/// Each colour component raised by 30%, at most 63.
///
/// port: Increase_Palette_Luminance(palette, 30, 30, 30, 63)
fn brighten(palette: &Palette) -> Palette {
    let mut raw = [0u8; 768];
    for i in 0..256 {
        for (c, v) in palette.raw(i as u8).into_iter().enumerate() {
            let v = u32::from(v);
            raw[i * 3 + c] = (v + v * 30 / 100).min(63) as u8;
        }
    }
    Palette::from_bytes(&raw).unwrap()
}

/// C's sprintf for the formats the score screen uses: `%d`, `%3d` and `%%`.
fn sprintf(format: &[u8], args: &[i32]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut args = args.iter();
    let mut i = 0;
    while i < format.len() {
        let c = format[i];
        i += 1;
        if c != b'%' {
            out.push(c);
            continue;
        }
        let mut width = 0;
        while let Some(d) = format.get(i).filter(|d| d.is_ascii_digit()) {
            width = width * 10 + usize::from(d - b'0');
            i += 1;
        }
        match format.get(i) {
            Some(b'd') => {
                let n = args.next().copied().unwrap_or(0).to_string();
                out.extend(std::iter::repeat_n(b' ', width.saturating_sub(n.len())));
                out.extend_from_slice(n.as_bytes());
            }
            Some(&other) => out.push(other),
            None => {}
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprintf_pads_and_escapes() {
        assert_eq!(sprintf(b"%3d%%", &[7]), b"  7%");
        assert_eq!(sprintf(b"%3d", &[1234]), b"1234");
        assert_eq!(sprintf(b"%dh %dm", &[2, 5]), b"2h 5m");
    }

    #[test]
    fn the_hall_of_fame_round_trips() {
        let mut fame: [Fame; NUM_FAME] = Default::default();
        fame[0].name[..4].copy_from_slice(b"ABBY");
        fame[0].score = 400;
        fame[0].level = 3;
        let bytes = write_fame(&fame);
        assert_eq!(bytes.len(), 140);
        assert_eq!(read_fame(&bytes), fame);
        assert_eq!(read_fame(&bytes)[0].name(), b"ABBY");
        assert_eq!(read_fame(&[]), <[Fame; NUM_FAME]>::default());
    }

    #[test]
    fn brightening_caps_at_63() {
        let mut raw = [0u8; 768];
        raw[0..3].copy_from_slice(&[10, 50, 63]);
        let p = brighten(&Palette::from_bytes(&raw).unwrap());
        assert_eq!(p.raw(0), [13, 63, 63]);
    }
}
