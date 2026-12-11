//! The score screen shown after a mission is won: the animated background,
//! the ratings counting up, the casualty and building graphs, the money left
//! and the hall of fame, where the player types a name.
//!
//! It is drawn with the machinery of [`crate::show`]: the original's pages
//! and steps, so the screen looks as the 1995 game's did.
//!
//! Each side has its own: GDI's casualties and buildings are bars; Nod's
//! logo dissolves in, its casualties fall as their bars pass them and a
//! commando blows up a factory.
//!
//! Not ported yet: Ctrl+Q to skip to the end.
//!
//! port: SCORE.CPP ScoreClass::Presentation

use anyhow::{Result, bail};
use td_data::text::*;
use td_data::{DO_GUN_DEATH, DO_STAND_READY, DO_WALK, DoInfo, INFANTRY};
use td_formats::{Font, Palette, Shp, StringTable, Wsa, WsaPlayer};
use td_sim::house::House;
use td_sim::score::Score;

use crate::game_data::GameData;
use crate::show::{
    BLACK, BLUE_PAL, FADE_FAST, GREEN_PAL, LTBLUE, Obj, RED_PAL, Show, TBLACK, brighten, copy_rect,
    random, sprintf,
};
pub use crate::show::{Host, Key};
use crate::theme::{Song, WIN1};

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
/// The files the score screen draws with.
pub struct ScoreArt {
    house: House,
    /// `S-GDIIN2.WSA` or `SCRSCN1.WSA` (C++ `ScreenNames`).
    background: Wsa,
    /// For each pair of colours, the colour between them (256×256):
    /// `SCORPAL1.PAL` or `SNODPAL1.PAL`.
    interpolation: Vec<u8>,
    /// `12GRNGRD.FNT`
    font: Font,
    time: Shp,
    hiscore1: Shp,
    hiscore2: Shp,
    creds: Shp,
    graphs: Graphs,
    /// Strings TXT_MAP_CLICK2 (576) to TXT_SCORE_NOD (594).
    strings: Vec<Vec<u8>>,
}

/// What each side's graphs are drawn with.
enum Graphs {
    /// Yellow and red bars.
    Gdi { yellow: Shp, red: Shp },
    /// Nod's logo, the infantrymen who fall as the casualties count up, and
    /// the factory a commando blows up.
    Nod {
        logos: Shp,
        e1: Shp,
        c1: Shp,
        fact: Shp,
        rmbo: Shp,
        fball: Shp,
    },
}

const FIRST_STRING: usize = TXT_MAP_CLICK2;

impl ScoreArt {
    /// Loads the art for `house`'s screen: GDI's, or Nod's for any other.
    pub fn load(data: &mut GameData, strings: &StringTable, house: House) -> Result<Self> {
        let shape = |data: &mut GameData, name: &str| -> Result<Shp> {
            Ok(Shp::from_bytes(data.read(name)?)?)
        };
        let house = if house == House::Good {
            House::Good
        } else {
            House::Bad
        };
        let (background, interpolation) = match house {
            House::Good => ("S-GDIIN2.WSA", "SCORPAL1.PAL"),
            _ => ("SCRSCN1.WSA", "SNODPAL1.PAL"),
        };
        let graphs = match house {
            House::Good => Graphs::Gdi {
                yellow: shape(data, "BAR3YLW.SHP")?,
                red: shape(data, "BAR3RED.SHP")?,
            },
            _ => Graphs::Nod {
                logos: shape(data, "LOGOS.SHP")?,
                e1: shape(data, "E1.SHP")?,
                c1: shape(data, "C1.SHP")?,
                fact: shape(data, "FACT.SHP")?,
                rmbo: shape(data, "RMBO.SHP")?,
                fball: shape(data, "FBALL1.SHP")?,
            },
        };
        Ok(Self {
            house,
            background: Wsa::from_bytes(data.read(background)?)?,
            interpolation: {
                let table = data.read(interpolation)?;
                if table.len() != 256 * 256 {
                    bail!("{interpolation} is {} bytes, not 65536", table.len());
                }
                table
            },
            font: Font::from_bytes(data.read("12GRNGRD.FNT")?)?,
            time: shape(data, "TIME.SHP")?,
            hiscore1: shape(data, "HISCORE1.SHP")?,
            hiscore2: shape(data, "HISCORE2.SHP")?,
            creds: shape(data, "CREDS.SHP")?,
            graphs,
            strings: (FIRST_STRING..=TXT_SCORE_NOD)
                .map(|i| strings.get(i).to_vec())
                .collect(),
        })
    }

    fn text(&self, id: usize) -> &[u8] {
        &self.strings[id - FIRST_STRING]
    }
}

const HALLFAME_X: i32 = 19;
const HALLFAME_Y: i32 = 120;
/// The longest bar of the GDI graphs (SIZEGBAR).
const SIZE_G_BAR: i32 = 119;

/// Where the score's figures are printed, and the Nod graphs' places
/// (C++ `SCORETEXT_X`, `CASUALTY_Y`, `BUILDING_X`, `BUILDING_Y`,
/// `BARGRAPH_X`, `MAX_BAR_X`).
const SCORETEXT_X: i32 = 184;
const CASUALTY_Y: i32 = 88;
const BUILDING_X: i32 = 256;
const BUILDING_Y: i32 = 128;
const BARGRAPH_X: i32 = 266;
/// The furthest a casualty bar reaches (319 less its shadow).
const MAX_BAR_X: i32 = 318;
// Infantry kinds (C++ InfantryType).
const INFANTRY_E1: usize = 0;
const INFANTRY_E5: usize = 4;
const INFANTRY_C1: usize = 7;

/// The infantrymen over Nod's casualty bars, five a row (C++
/// `NUMINFANTRYMEN`).
const MEN: usize = 15;

// Colours of the game palette (C++ ColorType).
const RED: u8 = 8;
const LTCYAN: u8 = 9;

/// One of the infantrymen over Nod's casualty bars.
///
/// port: SCORE.CPP struct InfantryAnim
struct Man<'s> {
    x: i32,
    y: i32,
    shape: &'s Shp,
    remap: [u8; 256],
    class: &'static [DoInfo],
    /// The animation (a `DO_*`), or -1 once he has fallen.
    anim: i32,
    stage: i32,
    /// Ticks to the next stage (a C `char`).
    delay: i8,
}

impl Man<'_> {
    /// port: New_Infantry_Anim
    fn start(&mut self, anim: usize, rng: &mut u32) {
        self.anim = anim as i32;
        self.stage = 0;
        self.delay = if anim >= DO_GUN_DEATH {
            1
        } else {
            (random(rng) & 15) as i8
        };
    }
}

/// A colour table, the identity but for these (colour, new colour) pairs.
fn remap(changes: &[(u8, u8)]) -> [u8; 256] {
    let mut table: [u8; 256] = std::array::from_fn(|i| i as u8);
    for &(from, to) in changes {
        table[usize::from(from)] = to;
    }
    table
}

// The score screen's colour tables, as the changes they make.
//
// port: SCORE.CPP RemapCiv, ScoreRemapGrey, ScoreRemapYellow,
// ScoreRemapBldg, ScoreRemapFBall
#[rustfmt::skip]
const CIVILIAN: [(u8, u8); 15] = [
    (0x17, 0xD0), (0x1A, 0xD1), (0x1B, 0xD2), (0x1C, 0xD3), (0x1D, 0xD4), (0x1F, 0xD5),
    (0x7A, 0xD6), (0x7B, 0xD7), (0x7C, 0xD8), (0x7D, 0xD9), (0x7F, 0xDA), (0xD7, 0xDB),
    (0xD8, 0xDC), (0xD9, 0xDD), (0xDA, 0xDE),
];
#[rustfmt::skip]
const GREY: [(u8, u8); 34] = [
    (0x15, 0xB0), (0x17, 0xD0), (0x1A, 0xD1), (0x1B, 0xD2), (0x1C, 0xD3), (0x1D, 0xD4),
    (0x1F, 0xD5), (0x7A, 0xD6), (0x7B, 0xD7), (0x7C, 0xD8), (0x7D, 0xD9), (0x7E, 0x95),
    (0x7F, 0xDA), (0x8B, 0x6C), (0xB0, 0xC0), (0xB1, 0xC1), (0xB2, 0xC2), (0xB3, 0xC3),
    (0xB4, 0xC4), (0xB5, 0xC5), (0xB6, 0xC6), (0xB7, 0xC7), (0xB8, 0xC8), (0xB9, 0xC9),
    (0xBA, 0xCA), (0xBB, 0xCB), (0xBC, 0xCC), (0xBD, 0xCD), (0xBE, 0xCE), (0xBF, 0xCF),
    (0xD7, 0xDB), (0xD8, 0xDC), (0xD9, 0xDD), (0xDA, 0xDE),
];
#[rustfmt::skip]
const YELLOW: [(u8, u8); 18] = [
    (0x15, 0xB0), (0x17, 0xD0), (0x1A, 0xD1), (0x1B, 0xD2), (0x1C, 0xD3), (0x1D, 0xD4),
    (0x1F, 0xD5), (0x7A, 0xD6), (0x7B, 0xD7), (0x7C, 0xD8), (0x7D, 0xD9), (0x7E, 0x95),
    (0x7F, 0xDA), (0x8B, 0x6C), (0xD7, 0xDB), (0xD8, 0xDC), (0xD9, 0xDD), (0xDA, 0xDE),
];
#[rustfmt::skip]
const BUILDING: [(u8, u8); 19] = [
    (0x72, 0xCE), (0x73, 0xC5), (0x74, 0x49), (0x75, 0x48), (0x76, 0x47), (0x82, 0xB8),
    (0x84, 0x7C), (0x85, 0x7A), (0x86, 0x76), (0x90, 0x74), (0x96, 0xB5), (0x99, 0xCF),
    (0x9A, 0x4B), (0x9B, 0x7F), (0xA3, 0x83), (0xA4, 0x79), (0xA8, 0x43), (0xA9, 0x99),
    (0xD8, 0xBB),
];
#[rustfmt::skip]
const FIREBALL: [(u8, u8); 20] = [
    (0x10, 0xB0), (0x11, 0xE5), (0x12, 0x82), (0x13, 0xE4), (0x14, 0xE3), (0x15, 0xE2),
    (0x16, 0xB1), (0x17, 0xD0), (0x18, 0xE1), (0x19, 0xE0), (0x1A, 0xD1), (0x1B, 0xD2),
    (0x1C, 0xD3), (0x1D, 0xD4), (0x1E, 0xDF), (0x1F, 0xD5), (0x2A, 0xE6), (0x2B, 0xE7),
    (0x2C, 0xA0), (0x2D, 0xE8),
];

/// Runs the score screen for `score`, putting the player into `fame`.
///
/// port: SCORE.CPP ScoreClass::Presentation
pub fn presentation(
    art: &ScoreArt,
    score: &Score,
    fame: &mut [Fame; NUM_FAME],
    host: &mut dyn Host,
) {
    let mut show = Show::new(&art.font, host);
    show.table.clone_from(&art.interpolation);
    show.run(art, score, fame);
}

impl<'a> Show<'a> {
    fn run(&mut self, art: &'a ScoreArt, score: &Score, fame: &mut [Fame; NUM_FAME]) {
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
        self.host.theme(Song::Theme(WIN1));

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
        self.fade_to(&target, FADE_FAST);
        self.host.play("COUNTRY4.AUD", 90);
        for frame in 1..wsa.frames {
            if let Ok(picture) = player.show(wsa, frame) {
                self.pseudo.pixels.copy_from_slice(picture);
            }
            self.delay(2);
        }

        let shape = |shape, x, y, max, reset| Obj::Shape {
            shape,
            creds: false,
            x,
            y,
            stage: 0,
            max,
            reset,
            due: 0,
        };
        self.objs[0] = Some(shape(&art.time, 233, 2, 30, 4));
        self.objs[1] = Some(shape(&art.hiscore1, 4, 97, 10, 4));
        self.objs[2] = Some(shape(&art.hiscore2, 8, 172, 10, 4));
        self.sysmem.pixels.copy_from_slice(&self.pseudo.pixels);
        let mut rng = 0x5C0E_u32 ^ (total as u32).wrapping_mul(0x9E37_79B9) | 1;
        if let Graphs::Nod { logos, .. } = &art.graphs {
            // Nod's logo dissolves in at the top left.
            self.sysmem.shape(logos, 1, (0, 0), (0, 0, 320, 200), None);
            let page = self.sysmem.clone();
            self.bit_it_in(&page, (0, 0, 128, 104 - 16), 1, false, &mut rng);
        }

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
            self.print_minutes(art, score.minutes as i32);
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
        if art.house != House::Good {
            self.show_credits(art, score.money, GREEN_PAL);
        }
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
        if art.house != House::Good {
            self.print(art.text(TXT_SCORE_NEUT).to_vec(), 200, 114, RED_PAL);
            self.delay(4);
        }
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
        match &art.graphs {
            Graphs::Gdi { yellow, red } => {
                self.gdi_graph(yellow, red, gkilled + ckilled, nkilled, 88);
            }
            Graphs::Nod { e1, c1, .. } => {
                self.nod_casualties(e1, c1, [gkilled, nkilled, ckilled], &mut rng);
            }
        }

        // Buildings lost.
        self.host.play("SFX4.AUD", 90);
        if art.house == House::Good {
            self.print(art.text(TXT_SCORE_BUIL).to_vec(), 144, 126, GREEN_PAL);
            self.delay(9);
        } else {
            self.print(art.text(TXT_SCORE_BUIL1).to_vec(), 146, 128, GREEN_PAL);
            self.print(art.text(TXT_SCORE_BUIL2).to_vec(), 146, 136, GREEN_PAL);
            self.delay(9);
            self.print(art.text(TXT_SCORE_NEUT).to_vec(), 200, 152, GREEN_PAL);
            self.delay(4);
        }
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
        match &art.graphs {
            Graphs::Gdi { yellow, red } => {
                self.gdi_graph(yellow, red, gbkilled + cbkilled, nbkilled, 136);
            }
            Graphs::Nod {
                fact, rmbo, fball, ..
            } => {
                self.delay(6);
                self.font_palette = GREEN_PAL;
                self.nod_buildings(fact, rmbo, fball, [gbkilled, nbkilled, cbkilled], &mut rng);
            }
        }
        while self.still_updating {
            self.delay(1);
        }
        self.keys.clear();
        if art.house == House::Good {
            self.show_credits(art, score.money, GREEN_PAL);
        }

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
        // The music fades with the picture: GDI's after, Nod's at once.
        let nod = house == House::Bad as usize;
        if nod {
            self.host.theme(Song::None);
        }
        self.fade_to(&Palette::from_bytes(&[0; 768]).unwrap(), FADE_FAST);
        if !nod {
            self.host.theme(Song::None);
        }
    }
    /// port: ScoreClass::Print_Minutes
    fn print_minutes(&mut self, art: &ScoreArt, mut minutes: i32) {
        let s = if minutes >= 60 {
            if minutes / 60 > 9 {
                minutes = 9 * 60 + 59;
            }
            sprintf(
                art.text(TXT_SCORE_TIMEFORMAT1),
                &[minutes / 60, minutes % 60],
            )
        } else {
            sprintf(art.text(TXT_SCORE_TIMEFORMAT2), &[minutes])
        };
        self.text_print(&s, 275 * 2, 9 * 2, TBLACK, TBLACK);
    }

    /// Two bars, GDI's yellow and Nod's red, growing to their counts.
    ///
    /// port: ScoreClass::Do_GDI_Graph
    fn gdi_graph(&mut self, yellow: &Shp, red: &Shp, gkilled: i32, nkilled: i32, ypos: i32) {
        let mut max = gkilled.max(nkilled).max(1);
        let (mut gdi, mut nod) = (gkilled * SIZE_G_BAR / max, nkilled * SIZE_G_BAR / max);
        if max < 20 {
            gdi = gkilled * 5;
            nod = nkilled * 5;
        }
        max = gdi.max(nod).max(1);
        self.sysmem.fill(0, 0, 124, 9, TBLACK);
        self.sysmem.shape(red, 120, (0, 0), (0, 0, 320, 200), None);
        for (bar, shape, killed, length) in [(0, yellow, gkilled, gdi), (12, red, nkilled, nod)] {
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

    /// The casualties as three bars, GDI's, Nod's and the civilians', with
    /// a row of infantrymen above each who fall as their bar passes them.
    ///
    /// port: ScoreClass::Do_Nod_Casualties_Graph, Draw_InfantryMen,
    /// Draw_InfantryMan, New_Infantry_Anim, Draw_Bar_Graphs
    fn nod_casualties<'s>(&mut self, e1: &'s Shp, c1: &'s Shp, killed: [i32; 3], rng: &mut u32) {
        const SPAN: i32 = MAX_BAR_X - BARGRAPH_X;
        let mut bars = killed;
        let max = killed.into_iter().max().unwrap().max(1);
        if killed.iter().any(|&k| k > SPAN) {
            bars = killed.map(|k| k * SPAN / max);
        }
        let max = bars.into_iter().max().unwrap().max(1);

        let e1_class = INFANTRY[INFANTRY_E1].do_controls;
        let c1_class = INFANTRY[INFANTRY_C1].do_controls;
        let mut men: Vec<Man<'s>> = Vec::with_capacity(MEN);
        for row in 0..3 {
            for i in 0..MEN / 3 {
                men.push(Man {
                    x: i as i32 * 10 + 7,
                    y: [11, 21, 31][row],
                    shape: if row == 2 { c1 } else { e1 },
                    remap: [remap(&YELLOW), remap(&GREY), remap(&CIVILIAN)][row],
                    class: if row == 2 { c1_class } else { e1_class },
                    anim: DO_STAND_READY as i32,
                    stage: 0,
                    delay: 0,
                });
            }
        }
        // One random delay for each column of three.
        for i in 0..MEN / 3 {
            let delay = (random(rng) & 0x1F) as i8;
            for row in 0..3 {
                men[row * MEN / 3 + i].delay = delay;
            }
        }

        self.draw_men(&mut men, rng);
        self.show_men();
        self.delay(40);

        for row in 0..3 {
            self.blit_add(
                2 * (SCORETEXT_X + 64),
                2 * (CASUALTY_Y + 2 + 12 * row),
                5 * 12,
                12,
            );
        }
        for i in 1..=max {
            for _ in 0..3 {
                self.draw_men(&mut men, rng);
                self.bar_graphs(i, bars, &mut men, rng);
                self.show_men();
                for (row, &k) in killed.iter().enumerate() {
                    let y = CASUALTY_Y + 2 + 12 * row as i32;
                    self.count_up(b"%d", i * k / max, k, SCORETEXT_X + 64, y);
                }
                if self.keys.is_empty() {
                    self.delay(3);
                }
            }
            self.host.play("BEEPY6.AUD", 110);
        }
        self.keys.clear();
        for (row, &k) in killed.iter().enumerate() {
            let y = CASUALTY_Y + 2 + 12 * row as i32;
            self.count_up(b"%d", k, k, SCORETEXT_X + 64, y);
        }

        // Let the dying finish falling.
        loop {
            let dying = men.iter().any(|m| m.anim >= DO_GUN_DEATH as i32);
            if dying {
                self.draw_men(&mut men, rng);
            }
            self.bar_graphs(max, bars, &mut men, rng);
            self.show_men();
            self.delay(1);
            if !dying {
                break;
            }
        }
    }

    /// Puts the background back behind the men on the scratch page and
    /// draws them, each a step further on.
    ///
    /// port: Draw_InfantryMen, Draw_InfantryMan
    fn draw_men(&mut self, men: &mut [Man], rng: &mut u32) {
        let page = self.sysmem.clone();
        copy_rect(
            &page,
            &mut self.sysmem,
            (BARGRAPH_X, CASUALTY_Y),
            (0, 0),
            (320 - BARGRAPH_X, 34),
            false,
        );
        for man in men.iter_mut() {
            if man.anim < 0 {
                continue;
            }
            let control = man.class[man.anim as usize];
            let frame = man.stage + i32::from(control.frame);
            self.sysmem
                .shape_remapped(man.shape, frame as u16, (man.x, man.y), true, &man.remap);
            man.delay -= 1;
            if man.delay < 0 {
                man.delay = 3;
                man.stage += 1;
                if man.stage >= i32::from(control.count) {
                    if man.anim >= DO_GUN_DEATH as i32 {
                        man.anim = -1;
                    } else {
                        man.start(DO_STAND_READY, rng);
                    }
                }
            }
        }
    }

    /// Copies the men and their bars from the scratch page to the picture.
    fn show_men(&mut self) {
        copy_rect(
            &self.sysmem,
            &mut self.pseudo,
            (0, 0),
            (BARGRAPH_X, CASUALTY_Y),
            (320 - BARGRAPH_X, 34),
            false,
        );
    }

    /// The three bars `i` long (at most their own lengths), the man each
    /// has reached falling.
    ///
    /// port: Draw_Bar_Graphs
    fn bar_graphs(&mut self, i: i32, bars: [i32; 3], men: &mut [Man], rng: &mut u32) {
        for (row, &length) in bars.iter().enumerate() {
            if length == 0 {
                continue;
            }
            let y = 12 * row as i32;
            let end = i.min(length);
            let color = if row == 0 { LTCYAN } else { RED };
            self.sysmem.fill(0, y + 4, end, y + 5, color);
            self.sysmem.line(1, y + 6, end + 1, y + 6, TBLACK);
            self.sysmem.line(end + 1, y + 5, end + 1, y + 5, TBLACK);
            if i <= length {
                let man = &mut men[row * MEN / 3 + (i / 11) as usize];
                if man.anim != -1 && man.anim < DO_GUN_DEATH as i32 {
                    if i / 11 != 0 {
                        let death = DO_GUN_DEATH + (random(rng) & 3) as usize;
                        man.start(death, rng);
                    } else {
                        man.start(DO_GUN_DEATH, rng);
                    }
                }
            }
        }
    }

    /// The buildings lost: a commando runs from a factory as it blows up,
    /// then three counts.
    ///
    /// port: ScoreClass::Do_Nod_Buildings_Graph
    fn nod_buildings(
        &mut self,
        fact: &Shp,
        rmbo: &Shp,
        fball: &Shp,
        killed: [i32; 3],
        rng: &mut u32,
    ) {
        self.sysmem.pixels.copy_from_slice(&self.pseudo.pixels);
        self.delay(30);
        for row in 0..3 {
            let y = BUILDING_Y + 12 * row;
            self.blit_add(2 * (BUILDING_X + 8), 2 * y, 5 * 12, 12);
        }
        for row in 0..3 {
            let y = BUILDING_Y + 12 * row;
            self.text_print(b"0", (BUILDING_X + 8) * 2, y * 2, TBLACK, TBLACK);
        }

        // The commando's shapes, stepped as the chemical warrior walks.
        let walk = INFANTRY[INFANTRY_E5].do_controls[DO_WALK];
        let damaged = fact.frame_count().saturating_sub(2);
        let (bldg, fire, yellow) = (remap(&BUILDING), remap(&FIREBALL), remap(&YELLOW));
        for i in 0..98 {
            let page = self.sysmem.clone();
            copy_rect(
                &page,
                &mut self.sysmem,
                (BUILDING_X, BUILDING_Y),
                (0, 0),
                (320 - BUILDING_X, 48),
                false,
            );
            let mut frame = 0;
            if i >= 60 {
                frame = damaged;
                if i == 60 {
                    self.shake(6, rng);
                    self.host.play("CRUMBLE.AUD", 255);
                }
                if i > 65 {
                    frame = damaged + 1;
                }
            }
            if i < 68 {
                self.sysmem
                    .shape_remapped(fact, frame, (0, 0), false, &bldg);
            }
            if i >= 61 {
                let count = i32::from(fball.frame_count());
                let index = (i - 61) >> 1;
                if index < count {
                    self.sysmem
                        .shape_remapped(fball, index as u16, (10, 10), true, &fire);
                }
                if i > 64 {
                    let index = (i - 64) >> 1;
                    if index < count {
                        self.sysmem
                            .shape_remapped(fball, index as u16, (50, 30), true, &fire);
                    }
                }
            }
            let step = (i >> 1) % i32::from(walk.count);
            let frame = i32::from(walk.frame) + i32::from(walk.jump) * 6 + step;
            self.sysmem
                .shape_remapped(rmbo, frame as u16, (i + 32, 40), true, &yellow);
            copy_rect(
                &self.sysmem,
                &mut self.pseudo,
                (0, 0),
                (BUILDING_X, BUILDING_Y),
                (320 - BUILDING_X, 48),
                false,
            );
            self.compose();
            if self.keys.is_empty() {
                self.delay(1);
            }
        }

        let most = killed.into_iter().max().unwrap();
        for q in 0..=most {
            for (row, &k) in killed.iter().enumerate() {
                let y = BUILDING_Y + 12 * row as i32;
                self.count_up(b"%d", q, k, BUILDING_X + 8, y);
            }
            if self.keys.is_empty() {
                self.host.play("BEEPY6.AUD", 110);
                self.delay(1);
            }
        }
    }

    /// The money left counting up, beside a spinning counter.
    ///
    /// port: ScoreClass::Show_Credits
    fn show_credits(&mut self, art: &'a ScoreArt, money: i32, palette: [u8; 16]) {
        const CREDS_X: [i32; 2] = [276, 276];
        const CREDS_Y: [i32; 2] = [173, 58];
        const CREDP_X: [i32; 2] = [228, 236];
        const CREDP_Y: [i32; 2] = [189 - 12, 74];
        const CREDT_X: [i32; 2] = [182, 182];
        const CREDT_Y: [i32; 2] = [179 - 12, 62];
        let house = art.house as usize;
        let text = art.text(TXT_SCORE_ENDCRED).to_vec();
        self.print(text, CREDT_X[house], CREDT_Y[house], palette);
        self.delay(15);
        let slot = self.alloc(Obj::Shape {
            shape: &art.creds,
            creds: true,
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
                        let width = self.font.text_width(&[c], 0);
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
                Key::Click(..)
                | Key::RightClick
                | Key::Hold(..)
                | Key::Release
                | Key::Up
                | Key::Down
                | Key::Left
                | Key::Right
                | Key::Escape
                | Key::Other => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nod_soldiers_are_yellow_less_their_yellow() {
        // ScoreRemapGrey is ScoreRemapYellow with the yellows (0xB0 to
        // 0xBF) turned to the greys after them.
        let (grey, yellow) = (remap(&GREY), remap(&YELLOW));
        for c in 0..=255u8 {
            let want = match c {
                0xB0..=0xBF => c + 0x10,
                _ => yellow[usize::from(c)],
            };
            assert_eq!(grey[usize::from(c)], want, "colour {c:#04X}");
        }
        assert_eq!(remap(&[])[0x42], 0x42);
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
}
