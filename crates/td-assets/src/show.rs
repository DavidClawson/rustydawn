//! The machinery of the original's full-screen shows (the score screen and
//! the map where the next mission is picked): a 320×200 picture stretched
//! to 640×400 with a colour-blending table onto the even lines, a page of
//! full-resolution text copied over it through a list of rectangles, and
//! the animated objects that type text out, loop shapes and zoom letters.
//! A show is written as straight-line code against a [`Host`] that
//! presents each frame and waits for the next tick (1/60 s).
//!
//! port: SCORE.CPP (ScoreAnimClass and its children, Call_Back_Delay,
//! Animate_Score_Objs, TextBlitClass); INTERPAL.CPP Interpolate_2X_Scale
//! (Vanilla-Conquer's port of the 1995 code, mode 0),
//! Create_Palette_Interpolation_Table, Increase_Palette_Luminance

use std::collections::VecDeque;

use td_formats::{Font, Palette, Shp};

use crate::ui::Canvas;

/// A key press or mouse click, as the original's keyboard buffer holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A character key, as ASCII.
    Char(u8),
    Backspace,
    Return,
    /// The arrow keys.
    Up,
    Down,
    Left,
    Right,
    Escape,
    /// A left click, where the mouse was on the 640×400 screen.
    Click(i32, i32),
    /// A right click, anywhere.
    RightClick,
    /// The left button still held, the mouse here (once a frame).
    Hold(i32, i32),
    /// The left button let go.
    Release,
    /// Anything else: it skips ahead, but types nothing.
    Other,
}

/// What the show runs on.
pub trait Host {
    /// Shows `screen` (640×400 palette indices) in `palette`, waits for the
    /// next tick, and returns the keys pressed meanwhile.
    fn tick(&mut self, screen: &[u8], palette: &Palette) -> Vec<Key>;
    /// Plays a sound (an `.AUD` file's name) at a volume out of 255.
    fn play(&mut self, sound: &'static str, volume: u8);
    /// Queues a piece of music (see [`crate::theme`]).
    fn theme(&mut self, _song: crate::theme::Song) {}
    /// The settings changed: to take effect now.
    fn settings(&mut self, _settings: &crate::settings::Settings) {}
    /// Not in the original: the extras changed (see
    /// [`crate::controls::extras_dialog`]).
    fn extras(&mut self, _extras: &crate::controls::Extras) {}
}

// Colours of the game palette (C++ ColorType).
pub(crate) const TBLACK: u8 = 0;
pub(crate) const LTBLUE: u8 = 10;
pub(crate) const BLACK: u8 = 12;
pub(crate) const WHITE: u8 = 15;

pub(crate) const RED_PAL: [u8; 16] = [
    0x20, 0x22, 0x24, 0x26, 0x28, 0x28, 0x28, 0x28, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x21, 0x2F,
];
pub(crate) const GREEN_PAL: [u8; 16] = [
    0x10, 0x12, 0x14, 0x16, 0x18, 0x18, 0x18, 0x18, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x10, 0x1F,
];
pub(crate) const BLUE_PAL: [u8; 16] = [
    0x60, 0x62, 0x64, 0x66, 0x68, 0x68, 0x68, 0x68, 0x68, 0x69, 0x6A, 0x6B, 0x6C, 0x6D, 0x61, 0x6F,
];
pub(crate) const WHITE_PAL: [u8; 16] = [WHITE; 16];
pub(crate) const BLACK_PAL: [u8; 16] = [BLACK; 16];

/// Ticks per quick palette fade (C++ FADE_PALETTE_FAST, TIMER_SECOND / 8).
pub(crate) const FADE_FAST: u32 = 60 / 8;
/// Ticks per slower palette fade (FADE_PALETTE_MEDIUM, TIMER_SECOND / 4).
pub(crate) const FADE_MEDIUM: u32 = 60 / 4;
/// The most rectangles the text page is copied through (TEXTBLIT.H MAX_ENTRIES).
const MAX_BLITS: usize = 128;
/// The most animated objects at once (MAXSCOREOBJS).
const MAX_OBJS: usize = 8;

/// An animated thing on the screen (C++ ScoreAnimClass and its children).
pub(crate) enum Obj<'a> {
    /// A looping shape (ScoreTimeClass); the credits counter also ticks and
    /// rings (ScoreCredsClass).
    Shape {
        shape: &'a Shp,
        creds: bool,
        x: i32,
        y: i32,
        stage: u16,
        max: u16,
        reset: u32,
        due: u32,
    },
    /// Text typed out a letter a tick, each new letter white
    /// (ScorePrintClass), or ten a tick (MultiStagePrintClass).
    Print {
        text: Vec<u8>,
        x: i32,
        y: i32,
        palette: [u8; 16],
        stage: usize,
        due: u32,
        letters: u32,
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

pub(crate) struct Show<'a> {
    pub(crate) font: &'a Font,
    /// For each pair of colours, the colour between them (256×256), for
    /// stretching the picture.
    pub(crate) table: Vec<u8>,
    pub(crate) host: &'a mut dyn Host,
    /// The 320×200 picture (PseudoSeenBuff).
    pub(crate) pseudo: Canvas,
    /// A 320×200 scratch page (SysMemPage).
    pub(crate) sysmem: Canvas,
    /// The 640×400 text page (TextPrintBuffer).
    pub(crate) text: Canvas,
    /// The 640×400 screen being built (HidPage).
    pub(crate) hid: Canvas,
    /// Where the text page is copied onto the screen: source x and y, then
    /// destination x and y, width and height (TextBlitClass).
    pub(crate) blits: Vec<[i32; 6]>,
    pub(crate) objs: [Option<Obj<'a>>; MAX_OBJS],
    /// The font's colours (Set_Font_Palette).
    pub(crate) font_palette: [u8; 16],
    pub(crate) palette: Palette,
    pub(crate) keys: VecDeque<Key>,
    /// Where the mouse last was, on the 640×400 screen.
    pub(crate) mouse: (i32, i32),
    /// Set by text still typing out (StillUpdating).
    pub(crate) still_updating: bool,
    pub(crate) now: u32,
    /// The name cursor's last place, colour and next change (Animate_Cursor's
    /// statics).
    pub(crate) cursor: (i32, bool, u32),
}
impl<'a> Show<'a> {
    pub(crate) fn new(font: &'a Font, host: &'a mut dyn Host) -> Self {
        Self {
            font,
            table: (0..=255u8)
                .flat_map(|a| std::iter::repeat_n(a, 256))
                .collect(),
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
            mouse: (0, 0),
            still_updating: false,
            now: 0,
            cursor: (0, false, 0),
        }
    }
    /// Draws the picture onto the screen, stretched, then the listed parts of
    /// the text page over it.
    pub(crate) fn compose(&mut self) {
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
    pub(crate) fn interpolate(&mut self) {
        stretch(&self.table, &self.pseudo.pixels, &mut self.hid.pixels);
    }

    /// Shows the screen and waits a tick.
    pub(crate) fn tick(&mut self) {
        let keys = self.host.tick(&self.hid.pixels, &self.palette);
        for key in keys {
            if let Key::Click(x, y) = key {
                self.mouse = (x, y);
            }
            self.keys.push_back(key);
        }
        self.now += 1;
    }

    /// Runs the animations for `ticks` ticks.
    ///
    /// port: Call_Back_Delay
    pub(crate) fn delay(&mut self, ticks: u32) {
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

    /// Fades the palette to `target` over `ticks`, the screen still.
    pub(crate) fn fade_to(&mut self, target: &Palette, ticks: u32) {
        let start = self.palette.clone();
        for step in 1..=ticks {
            let mut raw = [0u8; 768];
            for i in 0..256 {
                let (a, b) = (start.raw(i as u8), target.raw(i as u8));
                for c in 0..3 {
                    let (a, b) = (i32::from(a[c]), i32::from(b[c]));
                    raw[i * 3 + c] = (a + (b - a) * step as i32 / ticks as i32) as u8;
                }
            }
            self.palette = Palette::from_bytes(&raw).unwrap();
            self.tick();
        }
    }

    pub(crate) fn blit_add(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if self.blits.len() < MAX_BLITS {
            self.blits.push([x, y, x, y, w, h]);
        }
    }

    /// Puts an object in the first free slot, if there is one, and returns
    /// the slot (0 when full, as the original).
    ///
    /// port: Alloc_Object
    pub(crate) fn alloc(&mut self, obj: Obj<'a>) -> usize {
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
    pub(crate) fn print(&mut self, text: Vec<u8>, x: i32, y: i32, palette: [u8; 16]) -> usize {
        self.print_letters(text, x, y, palette, 1)
    }

    /// Starts text typing out ten letters a tick.
    ///
    /// port: MultiStagePrintClass
    pub(crate) fn multi_print(
        &mut self,
        text: Vec<u8>,
        x: i32,
        y: i32,
        palette: [u8; 16],
    ) -> usize {
        self.print_letters(text, x, y, palette, 10)
    }

    fn print_letters(
        &mut self,
        text: Vec<u8>,
        x: i32,
        y: i32,
        palette: [u8; 16],
        letters: u32,
    ) -> usize {
        let width = self.font.text_width(&text, 0);
        self.blit_add(x * 2, y * 2, 2 * width, 16);
        self.alloc(Obj::Print {
            text,
            x,
            y,
            palette,
            stage: 0,
            due: self.now,
            letters,
        })
    }

    /// Prints on the text page in the font's current colours, `fg` for its
    /// colour 1 and `bg` for 0 (TBLACK leaves the page alone).
    ///
    /// port: Buffer_Print
    pub(crate) fn text_print(&mut self, s: &[u8], x: i32, y: i32, fg: u8, bg: u8) {
        let mut colors = self.font_palette;
        colors[0] = bg;
        colors[1] = fg;
        self.font
            .print(&mut self.text.pixels, 640, s, (x, y), 0, &colors);
    }

    /// Runs each object's animation step.
    ///
    /// port: Animate_Score_Objs
    pub(crate) fn animate(&mut self) {
        self.still_updating = false;
        for i in 0..MAX_OBJS {
            if let Some(obj) = self.objs[i].take() {
                self.objs[i] = self.update(obj);
            }
        }
    }

    /// One object's step; `None` when it's finished.
    fn update(&mut self, mut obj: Obj<'a>) -> Option<Obj<'a>> {
        let now = self.now;
        match &mut obj {
            Obj::Shape {
                shape,
                creds,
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
                    if *creds {
                        if *stage < 22 {
                            self.host.play("CLOCK1.AUD", 70);
                        } else if *stage == 24 {
                            self.host.play("CASHTURN.AUD", 70);
                        }
                    }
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
                letters,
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
                    for _ in 0..*letters {
                        let pos = *x + *stage as i32 * 6;
                        let y = *y;
                        if *stage > 0 {
                            let c = [at(*stage - 1)];
                            self.font_palette = BLACK_PAL;
                            self.text_print(&c, 2 * (pos - 6), 2 * (y - 1), TBLACK, TBLACK);
                            self.text_print(&c, 2 * (pos - 6), 2 * (y + 1), TBLACK, TBLACK);
                            self.text_print(&c, 2 * (pos - 6 + 1), 2 * y, TBLACK, TBLACK);
                            self.font_palette = *palette;
                            self.text_print(&c, 2 * (pos - 6), 2 * y, TBLACK, TBLACK);
                        }
                        if at(*stage) != 0 {
                            let c = [at(*stage)];
                            self.font_palette = WHITE_PAL;
                            self.text_print(&c, pos * 2, 2 * (y - 1), TBLACK, TBLACK);
                            self.text_print(&c, pos * 2, 2 * (y + 1), TBLACK, TBLACK);
                            self.text_print(&c, (pos + 1) * 2, 2 * y, TBLACK, TBLACK);
                        }
                        *stage += 1;
                        if at(*stage - 1) == 0 {
                            break;
                        }
                    }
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
    pub(crate) fn count_up(&mut self, format: &[u8], value: i32, max: i32, x: i32, y: i32) {
        let s = sprintf(format, &[value.min(max)]);
        let width = s.len() as i32 * 7;
        self.text
            .fill(x * 2, y * 2, (x + width) * 2, (y + 7) * 2, BLACK);
        self.text_print(&s, x * 2, y * 2, WHITE, TBLACK);
    }

    /// Shows one frame and waits a tick, as a pass of the original's loop
    /// does; Call_Back_Delay(0) took as long as drawing a frame, here a
    /// tick.
    pub(crate) fn frame(&mut self) {
        self.animate();
        self.compose();
        self.tick();
    }

    /// Dissolves the `w`×`h` rectangle at (x, y) of `from` into the
    /// picture a pixel at a time, each row's pixels at shuffled columns, two
    /// rows a frame (with `delay`, each two rows wait `delay` more ticks);
    /// with `dagger`, a V from the top middle comes in ahead of it.
    ///
    /// port: MAPSEL.CPP Bit_It_In_Scale
    pub(crate) fn bit_it_in(
        &mut self,
        from: &Canvas,
        (x, y, w, h): (usize, usize, usize, usize),
        delay: u32,
        dagger: bool,
        rng: &mut u32,
    ) {
        let mut xs: Vec<usize> = (0..w).collect();
        let mut ys: Vec<usize> = (0..h).collect();
        for i in 0..w {
            let k = random(rng) as usize % w;
            xs.swap(i, k);
        }
        for i in 0..h {
            let k = random(rng) as usize % h;
            ys.swap(i, k);
        }
        let pitch = 320;
        for j in 0..h {
            if j & 1 == 1 {
                for _ in 0..delay {
                    self.delay(1);
                }
                self.frame();
            }
            let mut j1 = j;
            for &col in &xs {
                let at = (y + ys[j1]) * pitch + x + col;
                j1 = (j1 + 1) % h;
                self.pseudo.pixels[at] = from.pixels[at];
            }
            if dagger {
                for q in (0..=j).rev() {
                    let d = (j - q) as i32;
                    for x in [160 - d, 160 + d] {
                        if (0..pitch as i32).contains(&x) {
                            let at = q * pitch + x as usize;
                            self.pseudo.pixels[at] = from.pixels[at];
                        }
                    }
                }
            }
        }
    }

    /// Shakes the screen up and down a line, `shakes` times two, a tick
    /// each (the 1995 game's way; the Remaster shakes only its own view).
    ///
    /// port: CONQUER.CPP Shake_The_Screen (Vanilla-Conquer's non-Remaster
    /// branch)
    pub(crate) fn shake(&mut self, shakes: u32, rng: &mut u32) {
        let hid = self.hid.pixels.clone();
        let mut seen = hid.clone();
        let line = 640;
        let mut old = 0;
        for _ in 0..shakes * 2 {
            let new = loop {
                let new = (random(rng) % 3) as i32 - 1;
                if new != old {
                    break new;
                }
            };
            match new {
                -1 => seen[..398 * line].copy_from_slice(&hid[2 * line..]),
                1 => seen[2 * line..].copy_from_slice(&hid[..398 * line]),
                _ => seen.copy_from_slice(&hid),
            }
            old = new;
            self.hid.pixels.copy_from_slice(&seen);
            self.tick();
        }
        self.hid.pixels = hid;
    }
}

/// Stretches a 320×200 picture onto the even lines of a 640×400 screen,
/// each pixel followed by the colour `table` gives between it and the
/// next; the odd lines are left as they were.
///
/// port: Interpolate_2X_Scale, Asm_Interpolate (mode 0)
pub(crate) fn stretch(table: &[u8], page: &[u8], screen: &mut [u8]) {
    for row in 0..200 {
        let src = &page[row * 320..][..320];
        let dst = &mut screen[row * 2 * 640..][..640];
        for i in 0..319 {
            dst[2 * i] = src[i];
            dst[2 * i + 1] = table[usize::from(src[i]) * 256 + usize::from(src[i + 1])];
        }
        dst[638] = src[319];
        dst[639] = 0;
    }
}

/// The shows' random numbers (xorshift; the original's are not needed).
pub(crate) fn random(rng: &mut u32) -> u32 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 17;
    *rng ^= *rng << 5;
    *rng
}

/// Copies a `w`×`h` rectangle from one page to another, leaving out colour 0
/// if `transparent`.
///
/// port: GraphicViewPortClass::Blit
pub(crate) fn copy_rect(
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
pub(crate) fn scale(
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
pub(crate) fn brighten(palette: &Palette) -> Palette {
    brighten_by(palette, 30)
}

/// Each colour `percent` brighter, at most 63.
///
/// port: Increase_Palette_Luminance(palette, percent, percent, percent, 63)
pub(crate) fn brighten_by(palette: &Palette, percent: u32) -> Palette {
    let mut raw = [0u8; 768];
    for i in 0..256 {
        for (c, v) in palette.raw(i as u8).into_iter().enumerate() {
            let v = u32::from(v);
            raw[i * 3 + c] = (v + v * percent / 100).min(63) as u8;
        }
    }
    Palette::from_bytes(&raw).unwrap()
}

/// C's sprintf for the formats the score screen uses: `%d`, `%3d` and `%%`.
pub(crate) fn sprintf(format: &[u8], args: &[i32]) -> Vec<u8> {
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

/// The colour-blending table for a palette: for each pair of colours, the
/// colour nearest their average, the first of any equally near. (The
/// original reads it from a file when one is shipped for the picture.)
///
/// port: INTERPAL.CPP Create_Palette_Interpolation_Table
pub(crate) fn interpolation_table(palette: &Palette) -> Vec<u8> {
    let colours: Vec<[i32; 3]> = (0..=255u8).map(|i| palette.raw(i).map(i32::from)).collect();
    let mut table = vec![0u8; 256 * 256];
    for i in 0..256 {
        for j in 0..256 {
            let (a, b) = (colours[i], colours[j]);
            let mid = [(a[0] + b[0]) >> 1, (a[1] + b[1]) >> 1, (a[2] + b[2]) >> 1];
            let mut best = (500_000, 0);
            for (p, c) in colours.iter().enumerate() {
                let d = (c[0] - mid[0]).pow(2) + (c[1] - mid[1]).pow(2) + (c[2] - mid[2]).pow(2);
                if d < best.0 {
                    best = (d, p);
                }
            }
            table[i * 256 + j] = best.1 as u8;
        }
    }
    table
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
    fn brightening_caps_at_63() {
        let mut raw = [0u8; 768];
        raw[0..3].copy_from_slice(&[10, 50, 63]);
        let p = brighten(&Palette::from_bytes(&raw).unwrap());
        assert_eq!(p.raw(0), [13, 63, 63]);
    }

    #[test]
    fn the_blending_table_picks_the_nearest_colour_to_the_average() {
        let mut raw = [0u8; 768];
        raw[3..6].copy_from_slice(&[60, 60, 60]);
        raw[6..9].copy_from_slice(&[31, 29, 30]);
        let table = interpolation_table(&Palette::from_bytes(&raw).unwrap());
        assert_eq!(table[1], 2);
        assert_eq!(table[256 + 1], 1);
        assert_eq!(table[0], 0);
    }
}
