//! The map of the world shown after a won mission, where the player picks
//! where to fight next: the grey earth fades in and takes colour, the map
//! of Europe (or Africa) shows the territory won so far and dissolves in
//! the side's advances, crosshairs find the next targets, and the player
//! clicks one; the country lights up and its statistics type out.
//!
//! It is drawn with the machinery of [`crate::show`]. The click is looked
//! up in a picture of the countries in flat colours (`CLICK_E.CPS`), as the
//! original does.
//!
//! The spinning globe between the grey earth and the map (`HEARTH_E.WSA`,
//! with its "READING IMAGE DATA" messages) isn't in the Remaster's
//! archives. Without it the original goes straight on to the map, and so
//! does this. It is played if the file is found, but that path hasn't been
//! seen. For the last mission's map the Windows 95 file (`HBOSNIA.WSA`)
//! is missing too, and the 1995 DOS one (`BOSNIA.WSA`) is used instead,
//! with the DOS game's step (its frames carry the words the Windows
//! version prints over them), as Vanilla-Conquer does at 320×200.
//!
//! Not ported yet: Ctrl+Q to skip.
//!
//! port: MAPSEL.CPP Map_Selection, Print_Statistics, Bit_It_In_Scale,
//! Cycle_Call_Back_Delay

use anyhow::{Context, Result};
use td_data::text::*;
use td_formats::{Cps, Font, Palette, Shp, StringTable, Wsa, WsaPlayer};
use td_sim::house::House;

use crate::game_data::GameData;
use crate::show::{
    BLACK, FADE_MEDIUM, Host, Key, Show, TBLACK, brighten, copy_rect, interpolation_table,
};
use crate::theme::{MAP1, Song};
use crate::ui::Canvas;

/// The map's own columns of the original's table, for one mission, picked
/// from the east or the west of the last map: the frame of the map's
/// animation with the territory held so far, the first of the crosshairs'
/// frames, and for each choice its colour in the click map and its shape in
/// `COUNTRYE.SHP`. (Where each choice leads is in
/// [`td_sim::campaign`].)
#[derive(Clone, Copy)]
struct Row {
    start: [usize; 2],
    cont: [usize; 2],
    color: [[u8; 3]; 2],
    shape: [[u16; 3]; 2],
}

const fn row(
    start: [usize; 2],
    cont: [usize; 2],
    color: [[u8; 3]; 2],
    shape: [[u16; 3]; 2],
) -> Row {
    Row {
        start,
        cont,
        color,
        shape,
    }
}

const Z: [u8; 3] = [0; 3];
const ZS: [u16; 3] = [0; 3];

/// GDI's rows (0 is never used), then Nod's from its mission 1.
///
/// port: MAPSEL.CPP CountryArray (Start, ContAnim, CountryColor,
/// CountryShape)
const ROWS: [Row; 27] = [
    row([0, 0], [0, 0], [Z, Z], [ZS, ZS]),
    // GDI
    row(
        [0, 0],
        [3, 3],
        [[0x95, 0, 0], [0x95, 0, 0]],
        [[17, 0, 0], [17, 0, 0]],
    ),
    row([16, 16], [19, 19], [[0x80, 0, 0], [0x80, 0, 0]], [ZS, ZS]),
    row(
        [32, 32],
        [35, 35],
        [[0x81, 0x82, 0x83], [0x81, 0x82, 0x83]],
        [[3, 3, 1], [3, 3, 1]],
    ),
    row(
        [48, 64],
        [51, 67],
        [[0x84, 0x85, 0], [0x86, 0x87, 0]],
        [[4, 4, 0], [2, 2, 0]],
    ),
    row(
        [99, 99],
        [102, 102],
        [[0x88, 0x89, 0], [0x88, 0x89, 0]],
        [[7, 7, 0], [7, 7, 0]],
    ),
    row(
        [80, 83],
        [86, 86],
        [[0x88, 0x89, 0], [0x88, 0x89, 0]],
        [[7, 7, 0], [7, 7, 0]],
    ),
    row(
        [115, 0],
        [118, 0],
        [[0x8B, 0x8A, 0], [0x8B, 0x8A, 0]],
        [[6, 8, 0], [6, 8, 0]],
    ),
    row(
        [131, 0],
        [134, 0],
        [[0x8C, 0, 0], [0x8C, 0, 0]],
        [[9, 0, 0], [9, 0, 0]],
    ),
    row([147, 0], [150, 0], [[0x8D, 0x8E, 0], Z], [[10, 13, 0], ZS]),
    row([163, 0], [166, 0], [[0x8F, 0, 0], Z], [[16, 0, 0], ZS]),
    row([179, 0], [182, 0], [[0x90, 0x91, 0], Z], [[14, 15, 0], ZS]),
    row([195, 0], [198, 0], [[0x92, 0x93, 0], Z], [[12, 12, 0], ZS]),
    row([211, 0], [214, 0], [[0x93, 0, 0], Z], [[12, 0, 0], ZS]),
    row([0, 0], [3, 0], [[0x81, 0x82, 0x83], Z], [ZS, ZS]),
    // Nod
    row([0, 0], [3, 0], [[0x80, 0x81, 0], Z], [[4, 4, 0], ZS]),
    row([16, 0], [19, 0], [[0x82, 0x83, 0], Z], [[6, 6, 0], ZS]),
    row([32, 0], [35, 0], [[0x84, 0x85, 0], Z], [[5, 5, 0], ZS]),
    row([48, 0], [51, 0], [[0x86, 0, 0], Z], [ZS, ZS]),
    row([64, 0], [67, 0], [[0x87, 0x88, 0x89], Z], [[1, 2, 3], ZS]),
    row([80, 0], [83, 0], [[0x8A, 0x8B, 0x8C], Z], [[9, 7, 8], ZS]),
    row([96, 0], [99, 0], [[0x8D, 0x8E, 0], Z], [[10, 10, 0], ZS]),
    row([112, 0], [115, 0], [[0xA0, 0, 0], Z], [[4, 4, 0], ZS]),
    row([128, 0], [131, 0], [[0x8F, 0x90, 0], Z], [[11, 15, 0], ZS]),
    row([144, 0], [147, 0], [[0x91, 0x92, 0], Z], [[12, 16, 0], ZS]),
    row([160, 0], [163, 0], [[0x93, 0, 0], Z], [[13, 0, 0], ZS]),
    row([0, 0], [3, 0], [[0x81, 0x82, 0x83], Z], [[14, 0, 0], ZS]),
];

/// Where each country's shape goes: GDI's 18, then Nod's 17.
///
/// port: Map_Selection's _countryx, _countryy
const COUNTRY_X: [i32; 35] = [
    195, 217, 115, 167, 244, 97, 130, 142, 171, 170, 139, 158, 180, 207, 177, 213, 201,
    198, //
    69, 82, 105, 119, 184, 149, 187, 130, 153, 124, 162, 144, 145, 164, 166, 200, 201,
];
const COUNTRY_Y: [i32; 35] = [
    35, 57, 82, 75, 93, 111, 108, 91, 100, 111, 120, 136, 136, 117, 158, 143, 167, 21, //
    45, 80, 75, 76, 31, 64, 69, 89, 88, 106, 115, 139, 168, 164, 183, 123, 154,
];

/// A GDI country's statistics, as numbers from the first string of each
/// kind: its name, population, area, capital, government, economy, point
/// of conflict and army.
///
/// port: MAPSEL.CPP GDIStats
const GDI_STATS: [[usize; 8]; 22] = [
    [0, 1, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 1, 1, 1, 1, 3],
    [1, 2, 1, 1, 1, 1, 2, 3],
    [2, 3, 2, 2, 0, 0, 3, 1],
    [3, 4, 3, 3, 3, 2, 4, 1],
    [3, 4, 3, 3, 3, 2, 4, 1],
    [4, 5, 4, 4, 2, 3, 5, 5],
    [4, 5, 4, 4, 2, 3, 6, 5],
    [5, 6, 5, 5, 0, 4, 7, 2],
    [5, 6, 5, 5, 0, 4, 7, 2],
    [6, 7, 6, 6, 0, 0, 8, 0],
    [7, 8, 7, 7, 4, 5, 0, 2],
    [8, 9, 8, 8, 4, 6, 10, 2],
    [9, 10, 9, 9, 0, 7, 11, 1],
    [10, 11, 10, 10, 0, 8, 12, 2],
    [11, 12, 11, 11, 5, 9, 13, 3],
    [12, 13, 12, 12, 6, 10, 14, 2],
    [13, 14, 13, 13, 0, 11, 15, 2],
    [14, 15, 14, 14, 0, 12, 16, 3],
    [14, 15, 14, 14, 0, 12, 17, 3],
    [15, 16, 15, 15, 7, 13, 18, 4],
    // A slot hacked in for Estonia.
    [34, 17, 16, 16, 0, 0, 19, 0],
];

/// A Nod country's: its name, population, expendability (a percentage),
/// capital, government, corruptibility (a percentage), worth, point of
/// conflict, military strength and the chance of resistance (a
/// percentage).
///
/// port: MAPSEL.CPP NodStats
const NOD_STATS: [[usize; 10]; 23] = [
    [16, 18, 38, 17, 8, 86, 14, 20, 0, 23],
    [17, 19, 75, 18, 0, 18, 15, 21, 1, 82],
    [17, 19, 75, 18, 0, 18, 15, 22, 1, 82],
    [18, 20, 50, 19, 9, 52, 16, 23, 0, 72],
    [18, 20, 50, 19, 9, 52, 16, 24, 0, 72],
    [19, 21, 80, 20, 0, 85, 17, 25, 2, 35],
    [19, 21, 80, 20, 0, 85, 17, 26, 2, 35],
    [20, 22, 50, 21, 10, 48, 17, 27, 2, 24],
    [21, 23, 33, 22, 0, 28, 18, 28, 3, 67],
    [22, 24, 75, 23, 6, 17, 19, 29, 2, 80],
    [23, 25, 60, 24, 7, 93, 20, 30, 3, 50],
    [24, 26, 5, 25, 0, 84, 21, 31, 2, 22],
    [25, 27, 55, 26, 0, 48, 22, 32, 3, 62],
    [26, 28, 65, 27, 0, 41, 23, 33, 2, 49],
    [27, 29, 72, 28, 0, 74, 24, 34, 3, 54],
    [27, 29, 72, 28, 0, 74, 24, 35, 3, 54],
    [17, 30, 45, 29, 6, 3, 15, 36, 3, 100],
    [28, 31, 45, 30, 0, 63, 25, 37, 2, 66],
    [29, 32, 55, 31, 0, 27, 26, 38, 2, 68],
    [30, 33, 5, 32, 0, 65, 27, 39, 4, 74],
    [31, 34, 65, 33, 0, 52, 19, 40, 2, 84],
    [32, 35, 2, 34, 11, 12, 28, 41, 2, 92],
    [33, 36, 10, 35, 0, 8, 29, 42, 1, 100],
];

/// The headings of Nod's statistics.
const NOD_STAT_NAMES: [usize; 9] = [
    TXT_MAP_GDISTAT0,
    TXT_MAP_NODSTAT0,
    TXT_MAP_GDISTAT0 + 2,
    TXT_MAP_GDISTAT0 + 3,
    TXT_MAP_NODSTAT0 + 1,
    TXT_MAP_NODSTAT0 + 2,
    TXT_MAP_GDISTAT0 + 5,
    TXT_MAP_NODSTAT0 + 3,
    TXT_MAP_NODSTAT0 + 4,
];

/// The words the Windows 95 version added, for tables without them.
///
/// port: Vanilla-Conquer mapsel.cpp additional_strings
const ADDED_STRINGS: [&[u8]; 7] = [
    b"READING IMAGE DATA",
    b"ANALYZING",
    b"ENHANCING IMAGE DATA",
    b"ISOLATING OPERATIONAL",
    b"ESTABLISHING TRADITIONAL",
    b"FOR VISUAL REFERENCE",
    b"ENHANCING IMAGE",
];

const GREEN: [u8; 16] = [
    0, 0x41, 0x42, 0x43, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44, 0x44,
];
const OTHER_GREEN: [u8; 16] = [
    0, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x26, 0x26, 0x26, 0x26, 0x26, 0x26, 0x26, 0x26, 0x26,
];
const REGULAR: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// The colour-blending tables the map reads, by file name.
const TABLES: [&str; 8] = [
    "MAP1.PAL",
    "MAP_LOCL.PAL",
    "MAP_GRY2.PAL",
    "MAP_PROG.PAL",
    "MAP_LOC2.PAL",
    "LASTSCNG.PAL",
    "LASTSCNB.PAL",
    "MAP_LOC3.PAL",
];

/// What the map needs, loaded before it starts.
pub struct MapArt {
    house: House,
    /// The row of the table.
    row: usize,
    /// 0 coming from the east of the last map, 1 from the west.
    from: usize,
    /// Before the campaign's last mission: the map of the last battle.
    last: bool,
    choices: usize,
    font: Font,
    grey: Wsa,
    grey2: Wsa,
    globe: Option<Wsa>,
    progress: Wsa,
    /// The last map is the 1995 DOS game's, with "ENHANCING IMAGE" in its
    /// frames: the Windows 95 version's printed words are left out, as
    /// Vanilla-Conquer does at 320×200.
    dos_progress: bool,
    /// The click map: each country in a colour of its own.
    click: Vec<u8>,
    countries: Option<Shp>,
    /// The palette the picked country is shown in, everything else dark.
    dark: Palette,
    tables: Vec<(&'static str, Vec<u8>)>,
    strings: StringTable,
}

impl MapArt {
    /// Loads the map shown after mission `number` of `house`'s campaign,
    /// picked from the west of the last map if `west`; `None` if there's
    /// none to show.
    pub fn load(
        data: &mut GameData,
        strings: &StringTable,
        house: House,
        number: u16,
        west: bool,
    ) -> Result<Option<Self>> {
        let choices = td_sim::campaign::map_choices(house, number, west);
        if choices == 0 {
            return Ok(None);
        }
        let gdi = house == House::Good;
        let last = number == if gdi { 14 } else { 12 };
        // The first of `names` there is, and which it was.
        let wsa = |data: &mut GameData, names: &[&str]| -> Result<Option<(Wsa, usize)>> {
            for (i, name) in names.iter().enumerate() {
                if let Some(bytes) = data.try_read(name)? {
                    let wsa = Wsa::from_bytes(bytes).with_context(|| format!("reading {name}"))?;
                    return Ok(Some((wsa, i)));
                }
            }
            Ok(None)
        };
        let need = |data: &mut GameData, names: &[&str]| -> Result<(Wsa, usize)> {
            wsa(data, names)?.with_context(|| format!("{} isn't in the archives", names[0]))
        };
        let (globe, progress, click, countries, dark) = if gdi {
            (
                ["HEARTH_E.WSA", "EARTH_E.WSA"],
                if last {
                    ["HBOSNIA.WSA", "BOSNIA.WSA"]
                } else {
                    ["EUROPE.WSA", "EUROPE.WSA"]
                },
                if last { "CLICK_EB.CPS" } else { "CLICK_E.CPS" },
                "COUNTRYE.SHP",
                if last { "DARK_B.PAL" } else { "DARK_E.PAL" },
            )
        } else {
            (
                ["HEARTH_A.WSA", "EARTH_A.WSA"],
                if last {
                    ["HSAFRICA.WSA", "S_AFRICA.WSA"]
                } else {
                    ["AFRICA.WSA", "AFRICA.WSA"]
                },
                if last { "CLICK_SA.CPS" } else { "CLICK_A.CPS" },
                "COUNTRYA.SHP",
                if last { "DARK_SA.PAL" } else { "DARK_E.PAL" },
            )
        };
        let mut click = Cps::from_bytes(&data.read(click)?)
            .with_context(|| format!("reading {click}"))?
            .pixels;
        click.resize(320 * 200, 0);
        let mut tables = Vec::new();
        for name in TABLES {
            if let Some(table) = data.try_read(name)?
                && table.len() == 256 * 256
            {
                tables.push((name, table));
            }
        }
        let dark = Palette::from_bytes(&data.read(dark)?)?;
        let (progress, which) = need(data, &progress)?;
        Ok(Some(Self {
            house,
            row: usize::from(number) + if gdi { 0 } else { 14 },
            from: usize::from(west),
            last,
            choices,
            font: Font::from_bytes(data.read("12GRNGRD.FNT")?)?,
            grey: need(data, &["GREYERTH.WSA"])?.0,
            grey2: need(data, &["E-BWTOCL.WSA"])?.0,
            globe: wsa(data, &globe)?.map(|(w, _)| w),
            progress,
            dos_progress: last && which == 1,
            click,
            countries: if last {
                None
            } else {
                Some(Shp::from_bytes(data.read(countries)?)?)
            },
            dark,
            tables,
            strings: strings.clone(),
        }))
    }

    fn text(&self, id: usize) -> Vec<u8> {
        let s = self.strings.get(id);
        if s.is_empty() && (TXT_READING_IMAGE_DATA..=TXT_ENHANCING_IMAGE).contains(&id) {
            return ADDED_STRINGS[id - TXT_READING_IMAGE_DATA].to_vec();
        }
        s.to_vec()
    }

    /// The blending table from the file `name`, or else made for `palette`,
    /// as the 1995 game did when the file wasn't there.
    fn table(&self, name: &str, palette: &Palette) -> Vec<u8> {
        self.tables
            .iter()
            .find(|(n, _)| *n == name)
            .map_or_else(|| interpolation_table(palette), |(_, t)| t.clone())
    }
}

/// Runs the map, returning the choice the player clicked: an index into
/// [`td_sim::campaign::next_missions`].
///
/// port: MAPSEL.CPP Map_Selection
pub fn map_selection(art: &MapArt, host: &mut dyn Host) -> usize {
    let mut show = Show::new(&art.font, host);
    show.map(art)
}

/// The palette's colours as bytes.
fn raw(palette: &Palette) -> [u8; 768] {
    let mut out = [0u8; 768];
    for i in 0..256 {
        out[i * 3..i * 3 + 3].copy_from_slice(&palette.raw(i as u8));
    }
    out
}

fn black() -> Palette {
    Palette::from_bytes(&[0; 768]).unwrap()
}

/// What the map keeps between its steps.
struct State {
    /// The map's palette, its colours 249 to 254 turning (the crosshairs'
    /// blinking).
    progress: [u8; 768],
    /// Cycle_Call_Back_Delay's count.
    counter: u32,
    /// For the dissolves' shuffles.
    rng: u32,
}

impl<'a> Show<'a> {
    fn map(&mut self, art: &'a MapArt) -> usize {
        let gdi = art.house == House::Good;
        let last = art.last;
        let from = art.from;
        let row = ROWS[art.row];
        self.host.theme(Song::Theme(MAP1));
        self.font_palette = REGULAR;
        self.palette = black();
        self.blits.clear();
        let mut state = State {
            progress: [0; 768],
            counter: 0,
            rng: 0x2545_f491,
        };

        // The grey earth dissolves in (in black), then fades in.
        let mut grey = WsaPlayer::new(&art.grey, None);
        let mut grey2 = WsaPlayer::new(&art.grey2, None);
        let mut globe = art.globe.as_ref().map(|w| (w, WsaPlayer::new(w, None)));
        let local = brighten(art.grey.palette().unwrap_or(&black()));
        let grey2_palette = brighten(art.grey2.palette().unwrap_or(&black()));
        self.sysmem.pixels.fill(0);
        self.pseudo.pixels.fill(0);
        self.hid.pixels.fill(0);
        // The original's table is for the globe's palette.
        let globe_palette = art
            .globe
            .as_ref()
            .and_then(Wsa::palette)
            .map_or_else(|| local.clone(), brighten);
        self.table = art.table("MAP1.PAL", &globe_palette);
        let _ = grey.show_on(&art.grey, 0, &mut self.sysmem.pixels, 320);
        let page = self.sysmem.clone();
        self.bit_it_in(&page, (0, 0, 320, 200), 0, false, &mut state.rng);
        self.pseudo.put(237, 92, TBLACK);
        self.pseudo.put(237, 93, TBLACK);
        self.interpolate();
        self.table = art.table("MAP_LOCL.PAL", &local);
        self.host.play("APPEAR1.AUD", 110);
        self.fade_to(&local, FADE_MEDIUM);
        for i in 1..art.grey.frames {
            self.delay(4);
            let _ = grey.show_on(&art.grey, i, &mut self.pseudo.pixels, 320);
        }
        self.delay(4);

        // It takes colour.
        self.sysmem.pixels.fill(0);
        let _ = grey2.show_on(&art.grey2, 0, &mut self.sysmem.pixels, 320);
        self.table = art.table("MAP_GRY2.PAL", &grey2_palette);
        self.palette = grey2_palette;
        self.pseudo.pixels.copy_from_slice(&self.sysmem.pixels);
        self.delay(4);
        for i in 1..art.grey2.frames {
            let _ = grey2.show_on(&art.grey2, i, &mut self.pseudo.pixels, 320);
            self.delay(4);
        }

        // The globe turns to Europe (or Africa), if it's there.
        self.sysmem.pixels.fill(0);
        if let Some((wsa, player)) = &mut globe {
            let _ = player.show_on(wsa, 1, &mut self.sysmem.pixels, 320);
        }
        self.pseudo.pixels.copy_from_slice(&self.sysmem.pixels);
        self.interpolate();
        self.interpolate();
        self.host.play("SFX4.AUD", 130);
        self.host.play("TEXT2.AUD", 90);
        let width = |s: &[u8]| art.font.text_width(s, 0);
        if let Some((wsa, player)) = &mut globe {
            let messages = [
                TXT_READING_IMAGE_DATA,
                TXT_ANALYZING,
                TXT_ENHANCING_IMAGE_DATA,
                TXT_ISOLATING_OPERATIONAL_THEATER,
            ];
            for frame in 1..wsa.frames {
                match frame {
                    16 | 33 | 44 | 70 | 73 => self.host.play("TEXT2.AUD", 90),
                    21 | 27 => self.host.play("TARGET1.AUD", 90),
                    45 | 47 | 49 => self.host.play("BEEPY6.AUD", 90),
                    51 => self.host.play("WORLD2.AUD", 90),
                    _ => {}
                }
                if frame == 70 || frame == 72 {
                    self.host.play("BEEPY2.AUD", 90);
                }
                if frame == 74 {
                    self.host.play("TARGET2.AUD", 110);
                }
                // Each message is blacked out, cleared, and the next typed.
                let ends = [16, 33, 44, 70];
                if let Some(i) = ends.iter().position(|&f| f == frame) {
                    let w = width(&art.text(messages[i]));
                    self.text.fill(0, 20, 2 * w, 44, BLACK);
                } else if let Some(i) = ends.iter().position(|&f| f + 1 == frame) {
                    let w = width(&art.text(messages[i]));
                    self.text.fill(0, 20, 2 * w, 44, TBLACK);
                    // The second is typed from a word of its own.
                    let next = match i {
                        0 => b"ANALYZING".to_vec(),
                        3 => art.text(TXT_ESTABLISHING_TRADITIONAL_BOUNDARIES),
                        _ => art.text(messages[i + 1]),
                    };
                    self.multi_print(next, 0, 10, OTHER_GREEN);
                }
                match frame {
                    1 => {
                        self.multi_print(art.text(TXT_READING_IMAGE_DATA), 0, 10, OTHER_GREEN);
                    }
                    74 => {
                        self.multi_print(art.text(TXT_FOR_VISUAL_REFERENCE), 0, 22, OTHER_GREEN);
                    }
                    _ => {}
                }
                let _ = player.show_on(wsa, frame, &mut self.pseudo.pixels, 320);
                self.delay(3);
            }
        }
        let w = width(&art.text(TXT_ESTABLISHING_TRADITIONAL_BOUNDARIES));
        self.text.fill(0, 20, 2 * w, 68, BLACK);
        self.delay(1);
        self.text.fill(0, 20, 2 * w, 68, TBLACK);
        self.delay(1);
        self.keys.clear();
        self.blits.clear();

        // The map, with the territory won so far.
        let progress_wsa = &art.progress;
        let mut progress = WsaPlayer::new(progress_wsa, None);
        self.sysmem.pixels.fill(0);
        let _ = progress.show_on(progress_wsa, 0, &mut self.sysmem.pixels, 320);
        self.pseudo.pixels.copy_from_slice(&self.sysmem.pixels);
        let progress_palette = brighten(progress_wsa.palette().unwrap_or(&black()));
        state.progress = raw(&progress_palette);
        self.table = art.table("MAP_PROG.PAL", &progress_palette);
        let europe = self.sysmem.clone();
        let start = row.start[from];
        if start != 0 {
            let _ = progress.show_on(progress_wsa, start, &mut self.sysmem.pixels, 320);
            self.pseudo.pixels.copy_from_slice(&self.sysmem.pixels);
        }
        self.palette = progress_palette.clone();
        self.delay(45);

        // The side's first advance dissolves in, ...
        let xcoord = if gdi { 0 } else { 204 };
        let mut back = Canvas::new(120, 8, (0, 0));
        copy_rect(
            &self.sysmem,
            &mut back,
            (xcoord, 1),
            (0, 0),
            (120, 8),
            false,
        );
        self.host.play("TEXT2.AUD", 90);
        let (ours, theirs) = if gdi {
            (TXT_MAP_GDI, TXT_MAP_NOD)
        } else {
            (TXT_MAP_NOD, TXT_MAP_GDI)
        };
        self.print(art.text(ours), xcoord, 2, GREEN);
        self.delay(60);
        self.host.play("COUNTRY1.AUD", 90);
        let _ = progress.show_on(progress_wsa, start + 1, &mut self.sysmem.pixels, 320);
        let page = self.sysmem.clone();
        self.bit_it_in(&page, (0, 0, 320, 200), 1, true, &mut state.rng);
        copy_rect(
            &back,
            &mut self.sysmem,
            (0, 0),
            (xcoord, 1),
            (120, 8),
            false,
        );
        self.delay(85);

        // ... then the other side's.
        self.pseudo.fill(xcoord, 0, xcoord + 6 * 16, 8, BLACK);
        self.text
            .fill(2 * xcoord, 0, 2 * (xcoord + 6 * 16), 2 * 8, BLACK);
        self.interpolate();
        copy_rect(
            &self.sysmem,
            &mut back,
            (xcoord, 1),
            (0, 0),
            (120, 8),
            false,
        );
        if !last {
            self.host.play("TEXT2.AUD", 90);
            self.print(art.text(theirs), xcoord, 12, GREEN);
            self.delay(65);
        }
        self.host.play("COUNTRY1.AUD", 90);
        let _ = progress.show_on(progress_wsa, start + 2, &mut self.sysmem.pixels, 320);
        let page = self.sysmem.clone();
        self.bit_it_in(&page, (0, 0, 320, 200), 1, true, &mut state.rng);
        // (Back a row lower than it came from, as the original has it.)
        copy_rect(
            &back,
            &mut self.sysmem,
            (0, 0),
            (xcoord, 11),
            (120, 8),
            false,
        );
        if !last {
            self.delay(85);
        }
        self.pseudo.fill(xcoord, 12, xcoord + 6 * 16, 20, BLACK);
        self.text
            .fill(2 * xcoord, 2 * 12, 2 * (xcoord + 6 * 16), 2 * 20, BLACK);
        self.interpolate();

        // The crosshairs find the next mission.
        let start = row.cont[from];
        self.host.play("TEXT2.AUD", 90);
        self.print(art.text(TXT_MAP_LOCATE), 0, 160, GREEN);
        self.delay(20);
        self.print(art.text(TXT_MAP_NEXT_MISSION), 0, 170, GREEN);
        self.delay(50);
        if last {
            self.sysmem.fill(0, 160, 20 * 6, 176, TBLACK);
            self.pseudo.fill(0, 160, 20 * 6, 176, TBLACK);
            self.text.fill(0, 2 * 160, 2 * 20 * 6, 2 * 176, BLACK);
            self.hid.fill(0, 2 * 160, 2 * 20 * 6, 2 * 176, TBLACK);
            self.blits.clear();
            let page = self.sysmem.clone();
            self.bit_it_in(&page, (0, 0, 320, 200), 0, false, &mut state.rng);
            let name = if gdi { "LASTSCNG.PAL" } else { "LASTSCNB.PAL" };
            self.table = art.table(name, &brighten(&self.palette));
            self.interpolate();
        }
        let frames = if last {
            progress_wsa.frames.saturating_sub(4)
        } else {
            13
        };
        let mut q = 0;
        let mut frame = 0;
        while frame < frames {
            if frame == 0 || frame == 2 {
                self.host.play("BEEPY3.AUD", 90);
            }
            if frame == 6 {
                self.host.play("NEWTARG1.AUD", 90);
            }
            if last && !art.dos_progress {
                let x = if gdi { 0 } else { 210 };
                let w = width(&art.text(TXT_ENHANCING_IMAGE));
                if frame == 23 {
                    self.multi_print(art.text(TXT_ENHANCING_IMAGE), x, 10, OTHER_GREEN);
                }
                // Frame 23 falls through to 35's case in the original.
                if frame == 23 || frame == 35 {
                    self.text.fill(2 * x, 20, 2 * (x + w), 44, BLACK);
                }
                if frame == 36 {
                    self.text.fill(2 * x, 20, 2 * (x + w), 44, TBLACK);
                }
            }
            let _ = progress.show_on(progress_wsa, start + frame, &mut self.pseudo.pixels, 320);
            self.delay(6);
            // The crosshairs flash on the country for a while.
            if !last && frame == 4 && q < 4 {
                frame = 2;
                q += 1;
            }
            frame += 1;
        }
        self.host.play("BEEPY6.AUD", 90);
        if !last {
            self.sysmem.fill(0, 160, 20 * 6, 176, TBLACK);
            self.pseudo.fill(0, 160, 20 * 6, 176, TBLACK);
            self.text.fill(0, 2 * 160, 2 * 20 * 6, 2 * 176, BLACK);
        }
        self.interpolate();

        // The player picks a country.
        self.sysmem.pixels.copy_from_slice(&art.click);
        let attack_x = if !gdi && last { 200 } else { 0 };
        self.host.play("TEXT2.AUD", 90);
        self.print(art.text(TXT_MAP_SELECT), attack_x, 160, GREEN);
        self.cycle_delay(16, &mut state);
        self.print(art.text(TXT_MAP_TO_ATTACK), attack_x, 170, GREEN);
        self.cycle_delay(24, &mut state);
        self.keys.clear();
        let colors = row.color[from];
        let (selection, color) = loop {
            self.cycle_delay(1, &mut state);
            let Some(key) = self.keys.pop_front() else {
                continue;
            };
            let Key::Click(x, y) = key else {
                continue;
            };
            let mut hit = None;
            for (selection, &wanted) in colors.iter().enumerate().take(art.choices) {
                let mut color = self.sysmem.pixels
                    [((y / 2).clamp(0, 199) * 320 + (x / 2).clamp(0, 319)) as usize];
                // Egypt, the second time through.
                if wanted == 0xA0 && (color == 0x80 || color == 0x81) {
                    color = 0xA0;
                }
                if wanted == color {
                    self.host.play("WORLD2.AUD", 90);
                    hit = Some((selection, color));
                    break;
                }
                self.host.play("SCOLD1.AUD", 90);
            }
            if let Some(hit) = hit {
                break hit;
            }
        };

        if !last {
            // The country lights up, the rest darkens.
            self.pseudo
                .fill(attack_x, 160, attack_x + 17 * 6, 178, BLACK);
            self.text.fill(
                2 * attack_x,
                2 * 160,
                2 * (attack_x + 17 * 6),
                2 * 178,
                BLACK,
            );
            self.interpolate();
            self.sysmem = europe;
            let shape = row.shape[from][selection];
            let at = usize::from(shape) + if gdi { 0 } else { 18 };
            let (x, y) = (COUNTRY_X[at], COUNTRY_Y[at]);
            if let Some(countries) = &art.countries {
                self.sysmem.shape_centred(countries, shape, x, y);
            }
            self.pseudo.pixels.copy_from_slice(&self.sysmem.pixels);
            self.interpolate();
            let dark = brighten(&art.dark);
            self.table = art.table("MAP_LOC2.PAL", &dark);
            self.interpolate();
            self.fade_to(&dark, FADE_MEDIUM);
            self.statistics(art, usize::from(color & 0x7F), x, y);
        } else {
            let dark = brighten(&art.dark);
            self.table = art.table("MAP_LOC3.PAL", &dark);
            self.interpolate();
            self.palette = dark.clone();
            self.pseudo
                .fill(attack_x, 160, attack_x + 17 * 6, 199, BLACK);
            self.text.fill(
                2 * attack_x,
                2 * 160,
                2 * (attack_x + 17 * 6),
                2 * 199,
                BLACK,
            );
            self.interpolate();
            let end = progress_wsa.frames.saturating_sub(1);
            let _ = progress.show_on(progress_wsa, end, &mut self.pseudo.pixels, 320);
            self.palette = dark;
            self.sysmem.pixels.copy_from_slice(&self.pseudo.pixels);
            self.statistics(art, 20, 160, if gdi { 0 } else { 160 });
        }
        self.host.theme(Song::None);
        self.fade_to(&black(), FADE_MEDIUM);
        self.blits.clear();
        selection
    }

    /// Runs the animations for `ticks` ticks, turning the map's colours 249
    /// to 254 every fourth.
    ///
    /// port: Cycle_Call_Back_Delay
    fn cycle_delay(&mut self, ticks: u32, state: &mut State) {
        for _ in 0..ticks {
            state.counter = (state.counter + 1) & 3;
            if state.counter == 0 {
                let p = &mut state.progress;
                let first = [p[249 * 3], p[249 * 3 + 1], p[249 * 3 + 2]];
                p.copy_within(250 * 3..255 * 3, 249 * 3);
                p[254 * 3..255 * 3].copy_from_slice(&first);
                self.palette = Palette::from_bytes(p).unwrap();
            }
            self.delay(1);
        }
    }

    /// Types out the picked country's statistics on the side of the map
    /// away from it, then waits for a key or a click.
    ///
    /// port: MAPSEL.CPP Print_Statistics
    fn statistics(&mut self, art: &MapArt, country: usize, x: i32, y: i32) {
        let xpos = if x > 128 { 8 } else { 136 };
        let mut ypos = if y > 100 { 8 } else { 104 - 6 };
        let len = |id: usize| art.text(id).len() as i32;
        // The original pauses for the length of the string three after
        // each heading's (adding to the string's number, not its address).
        let line = |show: &mut Self, heading: usize, value: Vec<u8>, ypos: i32| {
            show.print(art.text(heading), xpos, ypos, GREEN);
            show.delay(len(heading + 3) as u32);
            show.print(value, xpos + 6 * len(heading), ypos, GREEN);
        };
        if art.house == House::Good {
            let s = GDI_STATS[country.min(GDI_STATS.len() - 1)];
            let name = TXT_MAP_COUNTRYNAME0 + s[0];
            self.print(art.text(name), xpos, ypos, GREEN);
            self.delay(len(name) as u32 * 3);
            ypos += 16;
            let values = [
                TXT_MAP_P01 + s[1] - 1,
                TXT_MAP_A00 + s[2],
                TXT_MAP_C00 + s[3],
                TXT_MAP_GOVT0 + s[4],
                TXT_MAP_GDP00 + s[5],
                TXT_MAP_PC00 + s[6],
                TXT_MAP_ARMY0 + s[7],
            ];
            for (index, value) in values.into_iter().enumerate() {
                line(self, TXT_MAP_GDISTAT0 + index, art.text(value), ypos);
                ypos += 8;
            }
        } else {
            // Egypt comes twice.
            let country = if country > 30 {
                15
            } else if country >= 15 {
                country + 1
            } else {
                country
            } + 1;
            let s = NOD_STATS[country.min(NOD_STATS.len() - 1)];
            let name = TXT_MAP_COUNTRYNAME0 + s[0];
            self.print(art.text(name), xpos, ypos, GREEN);
            self.delay(len(name) as u32 * 3);
            ypos += 16;
            let percent = |v: usize| format!("{v}%").into_bytes();
            let values = [
                art.text(TXT_MAP_P01 + s[1] - 1),
                percent(s[2]),
                art.text(TXT_MAP_C00 + s[3]),
                art.text(TXT_MAP_GOVT0 + s[4]),
                percent(s[5]),
                art.text(TXT_MAP_GDP00 + s[6]),
                art.text(TXT_MAP_PC00 + s[7]),
                art.text(TXT_MAP_MILITARY0 + s[8]),
                percent(s[9]),
            ];
            for (heading, value) in NOD_STAT_NAMES.into_iter().zip(values) {
                line(self, heading, value, ypos);
                ypos += 8;
            }
        }
        self.print(art.text(TXT_MAP_CLICK2), 160 - 17 * 3, 193 - 6, GREEN);
        while self.objs.iter().any(Option::is_some) {
            self.delay(1);
        }
        self.keys.clear();
        while self.keys.is_empty() {
            self.delay(1);
        }
        self.keys.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_has_a_colour_and_a_place() {
        for (i, row) in ROWS.iter().enumerate().skip(1) {
            let (house, number) = if i <= 14 {
                (House::Good, i as u16)
            } else {
                (House::Bad, i as u16 - 14)
            };
            for west in [false, true] {
                let choices = td_sim::campaign::map_choices(house, number, west);
                let from = usize::from(west);
                // Nod never comes from the west, nor GDI after its sixth.
                if row.color[from][0] == 0 {
                    continue;
                }
                for c in 0..choices {
                    assert_ne!(row.color[from][c], 0, "row {i} from {from} choice {c}");
                    let at = usize::from(row.shape[from][c]) + if i <= 14 { 0 } else { 18 };
                    assert!(at < COUNTRY_X.len());
                }
            }
        }
    }

    #[test]
    fn the_crosshairs_flash_on_the_country_four_more_times() {
        let mut seen = Vec::new();
        let (mut frame, mut q) = (0, 0);
        while frame < 13 {
            seen.push(frame);
            if frame == 4 && q < 4 {
                frame = 2;
                q += 1;
            }
            frame += 1;
        }
        assert_eq!(seen.len(), 21);
        assert_eq!(&seen[..7], &[0, 1, 2, 3, 4, 3, 4]);
    }
}
