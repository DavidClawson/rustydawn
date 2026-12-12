//! Game Controls, from the Options menu: the game speed and scroll rate,
//! and the visual and sound controls it leads to (the palette's
//! brightness, colour, contrast and tint; the volumes, the music to play,
//! shuffle and repeat). Each runs as a loop of its own, like the menu.
//!
//! The sliders take a click either side of the thumb as a step that way,
//! and drag by the thumb. In the original, such a step on a visual
//! control's slider moved it without the palette following; here it
//! follows. Game Controls keeps its speed and scroll rate only when one of
//! its buttons is pressed (Escape leaves them as they were), as the
//! original did. There's no sound card to be without, so the original's
//! "no sound card" box is left out.
//!
//! port: GAMEDLG.CPP GameControlsClass::Process; VISUDLG.CPP
//! VisualControlsClass; SOUNDDLG.CPP SoundControlsClass, MusicListClass;
//! SLIDER.CPP SliderClass; GAUGE.CPP GaugeClass

use td_data::text::*;
use td_formats::Palette;

use crate::jukebox::{Jukebox, Playlist};
use crate::options::{FACTOR, ListBox, Look, inside, to_cardinal, to_fixed};
use crate::settings::Settings;
use crate::show::{Host, Key};
use crate::theme::{Song, THEME_NAMES, THEMES};
use crate::ui::{
    BoxStyle, Canvas, GREEN_BRIGHT, Ornament, SCREEN, Text, caption_box, draw_box, green_text,
    text_button,
};

/// A piece of the Remaster's music, as the sound controls list it.
#[derive(Debug, Clone)]
pub struct ListedTune {
    pub song: Song,
    pub title: String,
    pub seconds: u16,
    /// The playlists it's in, by [`Playlist::EACH`].
    pub lists: [bool; 3],
}

impl ListedTune {
    /// All there is.
    pub fn all(jukebox: &Jukebox) -> Vec<Self> {
        let listed = |(i, tune): (usize, &crate::jukebox::Tune)| Self {
            song: Song::Tune(i),
            title: tune.title.clone(),
            seconds: tune.seconds,
            lists: Playlist::EACH.map(|list| list.has(tune)),
        };
        jukebox.tunes.iter().enumerate().map(listed).collect()
    }
}

/// The player's settings as the controls change them, and what they show
/// them with.
pub struct Controls {
    pub settings: Settings,
    /// The theater's palette before the visual settings.
    pub base: Palette,
    /// The palette with them, as the dialogs are drawn in.
    pub palette: Palette,
    /// The music the game data has, as the sound controls list it
    /// (indices into [`THEMES`]).
    pub tracks: Vec<usize>,
    /// Not in the original: the Remaster's music, if it's there, listed
    /// instead when it's that that plays.
    pub tunes: Vec<ListedTune>,
    /// The piece playing, picked in the list to start with.
    pub playing: Song,
    /// Not in the original: the extras as they are, if the Options menu
    /// offers them (see [`extras_dialog`]).
    pub extras: Option<Extras>,
}

impl Controls {
    pub fn new(settings: Settings, base: Palette, tracks: Vec<usize>, playing: Song) -> Self {
        Self {
            palette: settings.adjust_palette(&base),
            settings,
            base,
            tracks,
            tunes: Vec::new(),
            playing,
            extras: None,
        }
    }

    /// Tells the game of the settings, the palette following them.
    fn changed(&mut self, host: &mut dyn Host) {
        self.palette = self.settings.adjust_palette(&self.base);
        host.settings(&self.settings);
    }
}

/// A slider on its own (not a list's scroll bar): a thumb along a track,
/// from 0 to `max` less the thumb's size.
///
/// port: SLIDER.CPP SliderClass; GAUGE.CPP GaugeClass
struct Slider {
    rect: (i32, i32, i32, i32),
    max: i32,
    thumb: i32,
    value: i32,
}

impl Slider {
    fn new(rect: (i32, i32, i32, i32), max: i32, thumb: i32, value: i32) -> Self {
        let mut slider = Self {
            rect,
            max,
            thumb: thumb.min(max).max(1),
            value: 0,
        };
        slider.set(value);
        slider
    }

    /// Whether it changed.
    ///
    /// port: SliderClass::Set_Value, GaugeClass::Set_Value
    fn set(&mut self, value: i32) -> bool {
        let value = value.min(self.max - self.thumb).clamp(0, self.max);
        let changed = value != self.value;
        self.value = value;
        changed
    }

    /// A thumb's worth less (`down`) or more.
    ///
    /// port: SliderClass::Bump
    fn bump(&mut self, down: bool) -> bool {
        self.set(if down {
            self.value - self.thumb
        } else {
            self.value + self.thumb
        })
    }

    /// The thumb: where it starts along the track, and how long.
    ///
    /// port: SliderClass::Recalc_Thumb
    fn thumb_at(&self) -> (i32, i32) {
        let length = self.rect.2;
        let size = to_cardinal(length, to_fixed(self.max, self.thumb)).max(4);
        let start = to_cardinal(length, to_fixed(self.max, self.value));
        (start.min(length - size), size)
    }

    /// port: GaugeClass::Value_To_Pixel
    fn value_to_pixel(&self, value: i32) -> i32 {
        self.rect.0 + to_cardinal(self.rect.2 - 2, to_fixed(self.max, value))
    }

    /// port: GaugeClass::Pixel_To_Value
    fn pixel_to_value(&self, pixel: i32) -> i32 {
        let maximum = self.rect.2 - 2;
        let pixel = (pixel - (self.rect.0 + 1)).clamp(0, maximum);
        to_cardinal(self.max, to_fixed(maximum, pixel))
    }

    /// port: GaugeClass::Draw_Me, SliderClass::Draw_Thumb
    fn draw(&self, canvas: &mut Canvas, look: &Look) {
        let (x, y, w, h) = self.rect;
        draw_box(canvas, look.ui, (x, y, w, h), BoxStyle::GreenDown, true);
        let (start, size) = self.thumb_at();
        draw_box(
            canvas,
            look.ui,
            (x + start, y, size, h),
            BoxStyle::GreenRaised,
            true,
        );
    }

    /// A press at `mx`: a step toward it, beside the thumb; on the thumb,
    /// a hold of it, how far into it (for [`Slider::drag`]). Whether the
    /// value changed.
    ///
    /// port: SliderClass::Action, GaugeClass::Action (LEFTPRESS)
    fn press(&mut self, mx: i32) -> (bool, Option<i32>) {
        let (start, size) = self.thumb_at();
        let edge = self.rect.0 + 1;
        if mx < edge + start {
            return (self.bump(true), None);
        }
        if mx > edge + start + size {
            return (self.bump(false), None);
        }
        let at = self.value_to_pixel(self.value);
        let mut diff = if mx > at && mx - at < size {
            mx - at
        } else {
            0
        };
        // Make up for rounding, so that where it was held is where it is.
        while self.pixel_to_value(mx - diff) < self.value && diff > 0 {
            diff -= 1;
        }
        (self.set(self.pixel_to_value(mx - diff)), Some(diff))
    }

    /// The thumb held and moved to `mx`: whether the value changed.
    ///
    /// port: GaugeClass::Action (LEFTHELD)
    fn drag(&mut self, mx: i32, diff: i32) -> bool {
        self.set(self.pixel_to_value(mx - diff))
    }
}

fn gradient<'a>(look: &Look<'a>) -> Text<'a> {
    green_text(&look.ui.grad6, None)
}

fn bright<'a>(look: &Look<'a>) -> Text<'a> {
    green_text(&look.ui.grad6, Some(GREEN_BRIGHT))
}

/// Prints `s` with its right edge at `x`.
fn print_right(canvas: &mut Canvas, text: &Text, s: &[u8], x: i32, y: i32) {
    canvas.print(text, s, x - text.width(s), y);
}

/// A text button as wide as its label: its height and width.
fn fitted(text: &Text, label: &[u8]) -> (i32, i32) {
    (text.width(label) + 8, text.line_height() + 2)
}

/// The most the speed and scroll-rate sliders go to (C++
/// `MAX_SPEED_SETTING`, `MAX_SCROLL_SETTING`): the slowest setting, 7,
/// can't be picked on them.
const MAX_SETTING: i32 = 7;

/// Game Controls, until it's done with.
///
/// port: GAMEDLG.CPP GameControlsClass::Process
pub fn game_controls(look: &Look, controls: &mut Controls, host: &mut dyn Host) {
    let ui = look.ui;
    let (w, h) = (232 * FACTOR, 141 * FACTOR);
    let (x, y) = ((SCREEN.0 - w) / 2, (SCREEN.1 - h) / 2);
    let (txt6_h, margin1) = (7 * FACTOR, 5 * FACTOR);
    let speed_y = y + 30 * FACTOR + margin1 + txt6_h;
    let scroll_y = speed_y + 6 * FACTOR + txt6_h + margin1 * 2 + txt6_h;
    let visual_y = scroll_y + 6 * FACTOR + txt6_h + margin1 * 2;
    let sound_y = visual_y + 9 * FACTOR + margin1;
    let slider = |y| (x + 10 * FACTOR, y, w - 20 * FACTOR, 6 * FACTOR);
    let wide = |y| (x + 20 * FACTOR, y, w - 40 * FACTOR, 9 * FACTOR);
    let ok_label = ui.strings.get(TXT_OPTIONS_MENU);
    let (ok_w, ok_h) = fitted(&gradient(look), ok_label);
    let ok = (
        (SCREEN.0 - ok_w) / 2,
        y + h - 9 * FACTOR - margin1,
        ok_w,
        ok_h,
    );
    let buttons = [
        (wide(visual_y), ui.strings.get(TXT_VISUAL_CONTROLS)),
        (wide(sound_y), ui.strings.get(TXT_SOUND_CONTROLS)),
        (ok, ok_label),
    ];
    let mut sliders = [
        Slider::new(
            slider(speed_y),
            MAX_SETTING,
            1,
            MAX_SETTING - 1 - i32::from(controls.settings.game_speed),
        ),
        Slider::new(
            slider(scroll_y),
            MAX_SETTING,
            1,
            MAX_SETTING - 1 - i32::from(controls.settings.scroll_rate),
        ),
    ];
    const VISUAL: usize = 2;
    const SOUND: usize = 3;
    const COUNT: usize = 5;
    let mut current = 0;
    let mut held: Option<(usize, i32)> = None;

    let draw = |sliders: &[Slider; 2], current: usize, pressed: Option<usize>| {
        let mut canvas = look.canvas();
        caption_box(
            &mut canvas,
            ui,
            (x, y, w, h),
            Some(ui.strings.get(TXT_GAME_CONTROLS)),
            Ornament::Controls,
            true,
        );
        for (i, (s, label)) in sliders.iter().zip([TXT_SPEED, TXT_SCROLLRATE]).enumerate() {
            let (sx, sy, sw, sh) = s.rect;
            let title = if current == i {
                bright(look)
            } else {
                gradient(look)
            };
            canvas.print(&title, ui.strings.get(label), sx, sy - txt6_h);
            let plain = gradient(look);
            canvas.print(&plain, ui.strings.get(TXT_SLOWER), sx, sy + sh + 1);
            print_right(
                &mut canvas,
                &plain,
                ui.strings.get(TXT_FASTER),
                sx + sw,
                sy + sh + 1,
            );
            s.draw(&mut canvas, look);
        }
        for (i, &(rect, label)) in buttons.iter().enumerate() {
            let i = i + VISUAL;
            text_button(
                &mut canvas,
                ui,
                rect,
                label,
                current == i,
                pressed == Some(i),
                true,
            );
        }
        canvas.pixels
    };

    loop {
        let screen = draw(&sliders, current, None);
        let mut picked = None;
        for key in host.tick(&screen, &controls.palette) {
            match key {
                Key::Click(cx, cy) => {
                    if let Some(i) = buttons.iter().position(|&(r, _)| inside(r, cx, cy)) {
                        picked = Some(i + VISUAL);
                    } else if let Some(i) = sliders.iter().position(|s| inside(s.rect, cx, cy)) {
                        let (_, grip) = sliders[i].press(cx);
                        held = grip.map(|diff| (i, diff));
                    }
                }
                Key::Hold(mx, _) => {
                    if let Some((i, diff)) = held
                        && sliders[i].drag(mx, diff)
                    {
                        current = i;
                    }
                }
                Key::Release => held = None,
                Key::Escape => return,
                Key::Left | Key::Right if current < VISUAL => {
                    sliders[current].bump(key == Key::Left);
                }
                Key::Up => current = (current + COUNT - 1) % COUNT,
                Key::Down => current = (current + 1) % COUNT,
                Key::Return => picked = Some(current),
                _ => {}
            }
            if picked.is_some() {
                break;
            }
        }
        let Some(picked) = picked else {
            continue;
        };
        if picked >= VISUAL {
            host.tick(&draw(&sliders, current, Some(picked)), &controls.palette);
        }
        let speed = (MAX_SETTING - 1 - sliders[0].value) as u8;
        let scroll = (MAX_SETTING - 1 - sliders[1].value) as u8;
        controls.settings.game_speed = speed;
        controls.settings.scroll_rate = scroll;
        controls.changed(host);
        match picked {
            VISUAL => {
                let behind = draw(&sliders, current, None);
                visual_controls(
                    &Look {
                        behind: &behind,
                        ..*look
                    },
                    controls,
                    host,
                );
            }
            SOUND => {
                let behind = draw(&sliders, current, None);
                sound_controls(
                    &Look {
                        behind: &behind,
                        ..*look
                    },
                    controls,
                    host,
                );
                // The original goes back to the Options menu from here.
                return;
            }
            _ => return,
        }
    }
}

/// The visual controls, until they're done with: each change shows at
/// once.
///
/// port: VISUDLG.CPP VisualControlsClass::Process, Init
fn visual_controls(look: &Look, controls: &mut Controls, host: &mut dyn Host) {
    let ui = look.ui;
    let (w, h) = (216 * FACTOR, 122 * FACTOR);
    let (x, y) = ((SCREEN.0 - w) / 2, (SCREEN.1 - h) / 2);
    let text_y = y + 30 * FACTOR;
    let (slider_x, slider_y) = (x + 105 * FACTOR, y + 30 * FACTOR);
    let spacing = 11 * FACTOR;
    let button_y = y + 102 * FACTOR;
    let titles = [TXT_BRIGHTNESS, TXT_COLOR, TXT_CONTRAST, TXT_TINT];
    let reset_label = ui.strings.get(TXT_RESET_MENU);
    let back_label = ui.strings.get(TXT_GAME_CONTROLS);
    let (reset_w, bh) = fitted(&gradient(look), reset_label);
    let (back_w, _) = fitted(&gradient(look), back_label);
    let buttons = [
        ((x + 15 * FACTOR, button_y, reset_w, bh), reset_label),
        (
            (x + w - back_w - 15 * FACTOR, button_y, back_w, bh),
            back_label,
        ),
    ];
    let s = controls.settings;
    let mut sliders = [s.brightness, s.color, s.contrast, s.tint]
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            Slider::new(
                (
                    slider_x,
                    slider_y + spacing * i as i32,
                    70 * FACTOR,
                    5 * FACTOR,
                ),
                255,
                20,
                v.into(),
            )
        })
        .collect::<Vec<_>>();
    const RESET: usize = 4;
    const BACK: usize = 5;
    let mut current = 0;
    let mut held: Option<(usize, i32)> = None;

    let draw = |sliders: &[Slider], current: usize, pressed: Option<usize>| {
        let mut canvas = look.canvas();
        caption_box(
            &mut canvas,
            ui,
            (x, y, w, h),
            Some(ui.strings.get(TXT_VISUAL_CONTROLS)),
            Ornament::Visual,
            true,
        );
        for (i, &title) in titles.iter().enumerate() {
            let text = if current == i {
                bright(look)
            } else {
                gradient(look)
            };
            print_right(
                &mut canvas,
                &text,
                ui.strings.get(title),
                slider_x - 8,
                text_y + i as i32 * spacing,
            );
        }
        for (i, &(rect, label)) in buttons.iter().enumerate() {
            let i = i + RESET;
            text_button(
                &mut canvas,
                ui,
                rect,
                label,
                current == i,
                pressed == Some(i),
                true,
            );
        }
        for s in sliders {
            s.draw(&mut canvas, look);
        }
        canvas.pixels
    };
    let apply = |sliders: &[Slider], controls: &mut Controls, host: &mut dyn Host| {
        let s = &mut controls.settings;
        let v = |i: usize| sliders[i].value as u8;
        (s.brightness, s.color, s.contrast, s.tint) = (v(0), v(1), v(2), v(3));
        controls.changed(host);
    };

    loop {
        let screen = draw(&sliders, current, None);
        let mut picked = None;
        let mut changed = false;
        for key in host.tick(&screen, &controls.palette) {
            match key {
                Key::Click(cx, cy) => {
                    if let Some(i) = buttons.iter().position(|&(r, _)| inside(r, cx, cy)) {
                        picked = Some(i + RESET);
                    } else if let Some(i) = sliders.iter().position(|s| inside(s.rect, cx, cy)) {
                        let (moved, grip) = sliders[i].press(cx);
                        changed |= moved;
                        held = grip.map(|diff| (i, diff));
                    } else if !inside((x, y, w, h), cx, cy) {
                        picked = Some(BACK);
                    }
                }
                Key::RightClick | Key::Escape => picked = Some(BACK),
                Key::Hold(mx, _) => {
                    if let Some((i, diff)) = held {
                        changed |= sliders[i].drag(mx, diff);
                    }
                }
                Key::Release => held = None,
                Key::Left | Key::Right if current < RESET => {
                    changed |= sliders[current].bump(key == Key::Left);
                }
                Key::Left => current = if current == RESET { BACK } else { RESET },
                Key::Right => current = if current == BACK { RESET } else { BACK },
                Key::Up => {
                    current = match current {
                        0 => RESET,
                        BACK => RESET - 1,
                        c => c - 1,
                    }
                }
                Key::Down => current = if current >= RESET { 0 } else { current + 1 },
                Key::Return if current >= RESET => picked = Some(current),
                _ => {}
            }
            if picked.is_some() {
                break;
            }
        }
        if changed {
            apply(&sliders, controls, host);
        }
        let Some(picked) = picked else {
            continue;
        };
        host.tick(&draw(&sliders, current, Some(picked)), &controls.palette);
        if picked == BACK {
            return;
        }
        for s in &mut sliders {
            s.set(128);
        }
        apply(&sliders, controls, host);
    }
}

/// The sound effects' feedback as their volume changes (`VOC_BLEEPY3`).
const BLEEP: &str = "BLEEP2.AUD";

/// The sound controls, until they're done with.
///
/// port: SOUNDDLG.CPP SoundControlsClass::Process, Init
fn sound_controls(look: &Look, controls: &mut Controls, host: &mut dyn Host) {
    let ui = look.ui;
    let art = look.art;
    let (w, h) = (292 * FACTOR, 146 * FACTOR);
    let (x, y) = ((SCREEN.0 - w) / 2, (SCREEN.1 - h) / 2);
    let text = gradient(look);
    let bh = text.line_height() + 2;
    let back = (
        x + w - (85 * FACTOR + 7 * FACTOR),
        y + 130 * FACTOR,
        85 * FACTOR,
        bh,
    );
    let shape_rect = |shape: &td_formats::Shp, sx: i32| {
        (
            x + sx,
            y + 129 * FACTOR,
            i32::from(shape.width()),
            i32::from(shape.height()),
        )
    };
    let stop = shape_rect(&art.stop, 5 * FACTOR);
    let play = shape_rect(&art.play, 23 * FACTOR);
    let toggle = |tx: i32| (x + tx, y + 130 * FACTOR, 25 * FACTOR, bh);
    let (shuffle, repeat) = (toggle(91 * FACTOR), toggle(166 * FACTOR));
    let slider = |sy: i32, value: u8| {
        Slider::new(
            (x + 147 * FACTOR, y + sy, 108 * FACTOR, 5 * FACTOR),
            255,
            16,
            value.into(),
        )
    };
    let mut sliders = [
        slider(28 * FACTOR, controls.settings.score_volume),
        slider(40 * FACTOR, controls.settings.volume),
    ];
    let list = controls.extras.map_or(Playlist::Classic, |e| e.music);
    let mut pieces: Vec<(Song, u16, &[u8])> = controls
        .tunes
        .iter()
        .filter(|t| t.lists[list as usize])
        .map(|t| (t.song, t.seconds, t.title.as_bytes()))
        .collect();
    // The Remaster's always come in random order.
    let always_shuffled = !pieces.is_empty();
    if pieces.is_empty() {
        pieces = controls
            .tracks
            .iter()
            .map(|&i| {
                let name = ui.strings.get(THEME_NAMES[i]);
                (Song::Theme(i), THEMES[i].duration, name)
            })
            .collect();
    }
    let entries: Vec<Vec<u8>> = pieces
        .iter()
        .enumerate()
        .map(|(n, (_, seconds, title))| {
            let mut line =
                format!("Track {}\t{}:{:02}\t", n + 1, seconds / 60, seconds % 60).into_bytes();
            line.extend_from_slice(title);
            line
        })
        .collect();
    let songs: Vec<Song> = pieces.into_iter().map(|p| p.0).collect();
    let count = entries.len();
    let mut list = ListBox::new(
        (x + FACTOR, y + 54 * FACTOR, 290 * FACTOR, 73 * FACTOR),
        &text,
    );
    list.tabs = Some([55 * FACTOR, 72 * FACTOR, 90 * FACTOR]);
    if let Some(i) = songs.iter().position(|&s| s == controls.playing) {
        list.select(i as isize, count);
    }
    let mut held: Option<(usize, i32)> = None;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Press {
        Stop,
        Play,
        Back,
    }
    let draw =
        |list: &ListBox, sliders: &[Slider; 2], settings: &Settings, pressed: Option<Press>| {
            let mut canvas = look.canvas();
            caption_box(
                &mut canvas,
                ui,
                (x, y, w, h),
                Some(ui.strings.get(TXT_SOUND_CONTROLS)),
                Ornament::Sound,
                true,
            );
            let labels = [
                (TXT_MUSIC_VOLUME, x + 147 * FACTOR, y + 28 * FACTOR - 2),
                (TXT_SOUND_VOLUME, x + 147 * FACTOR, y + 40 * FACTOR - 2),
                (TXT_SHUFFLE, shuffle.0, shuffle.1 + 1),
                (TXT_REPEAT, repeat.0, repeat.1 + 1),
            ];
            for (label, lx, ly) in labels {
                print_right(&mut canvas, &text, ui.strings.get(label), lx - 5, ly);
            }
            text_button(
                &mut canvas,
                ui,
                back,
                ui.strings.get(TXT_OPTIONS_MENU),
                false,
                pressed == Some(Press::Back),
                true,
            );
            list.draw(&mut canvas, look, &entries, None);
            let all = (0, 0, SCREEN.0, SCREEN.1);
            for (shape, rect, press) in [
                (&art.stop, stop, Press::Stop),
                (&art.play, play, Press::Play),
            ] {
                let frame = u16::from(pressed == Some(press));
                canvas.shape(shape, frame, (rect.0, rect.1), all, None);
            }
            let shuffled = settings.shuffle || always_shuffled;
            for (rect, on) in [(shuffle, shuffled), (repeat, settings.repeat)] {
                let label = ui.strings.get(if on { TXT_ON } else { TXT_OFF });
                text_button(&mut canvas, ui, rect, label, on, false, true);
            }
            for s in sliders {
                s.draw(&mut canvas, look);
            }
            canvas.pixels
        };

    let mut done = false;
    while !done {
        let screen = draw(&list, &sliders, &controls.settings, None);
        let mut pressed = None;
        let mut changed = [false; 2];
        for key in host.tick(&screen, &controls.palette) {
            match key {
                Key::Click(cx, cy) => {
                    if inside(back, cx, cy) {
                        pressed = Some(Press::Back);
                    } else if inside(stop, cx, cy) {
                        pressed = Some(Press::Stop);
                    } else if inside(play, cx, cy) {
                        pressed = Some(Press::Play);
                    } else if inside(shuffle, cx, cy) {
                        if always_shuffled {
                            continue;
                        }
                        controls.settings.shuffle = !controls.settings.shuffle;
                        controls.changed(host);
                    } else if inside(repeat, cx, cy) {
                        controls.settings.repeat = !controls.settings.repeat;
                        controls.changed(host);
                    } else if let Some(i) = sliders.iter().position(|s| inside(s.rect, cx, cy)) {
                        let (moved, grip) = sliders[i].press(cx);
                        changed[i] |= moved;
                        held = grip.map(|diff| (i, diff));
                    } else if list.click(look, count, cx, cy).is_some() {
                        // A line picked, or the list scrolled.
                    } else if !inside((x, y, w, h), cx, cy) {
                        pressed = Some(Press::Back);
                    }
                }
                Key::RightClick | Key::Escape => {
                    done = true;
                    break;
                }
                Key::Char(b' ') => pressed = Some(Press::Play),
                Key::Up | Key::Down => {
                    let step = if key == Key::Up { -1 } else { 1 };
                    list.select(list.selected as isize + step, count);
                }
                Key::Hold(mx, _) => {
                    if let Some((i, diff)) = held {
                        changed[i] |= sliders[i].drag(mx, diff);
                    }
                }
                Key::Release => held = None,
                _ => {}
            }
            if pressed.is_some() {
                break;
            }
        }
        if changed[0] {
            controls.settings.score_volume = sliders[0].value as u8;
        }
        if changed[1] {
            controls.settings.volume = sliders[1].value as u8;
        }
        if changed.contains(&true) {
            controls.changed(host);
            if changed[1] {
                host.play(BLEEP, 255);
            }
        }
        let Some(press) = pressed else {
            continue;
        };
        host.tick(
            &draw(&list, &sliders, &controls.settings, Some(press)),
            &controls.palette,
        );
        match press {
            Press::Back => done = true,
            Press::Stop => host.theme(Song::None),
            Press::Play => {
                if let Some(&song) = songs.get(list.selected) {
                    host.theme(song);
                    controls.playing = song;
                }
            }
        }
    }
    if controls.settings.score_volume == 0 {
        host.theme(Song::None);
    }
    controls.changed(host);
}

/// Not in the original: the extras the Extras dialog switches, each off
/// unless chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Extras {
    /// How the map is lit: 0 by day, 1 at night, 2 through night-vision
    /// goggles. Only the look (`L` changes it too).
    pub look: u8,
    /// Fog of war.
    pub fog: bool,
    /// Night rules: 0 off, 1 night, 2 night with goggles.
    pub night: u8,
    /// Suppression.
    pub suppression: bool,
    /// Aircraft sight.
    pub aircraft_sight: bool,
    /// New units to build.
    pub new_units: bool,
    /// Long sight.
    pub long_sight: bool,
    /// Long guns, which bring long sight.
    pub long_guns: bool,
    /// Side armour.
    pub side_armour: bool,
    /// Which music plays.
    pub music: Playlist,
    /// The Remaster's music is there to choose (as found, not a choice).
    pub has_tunes: bool,
    /// The rows that this map has on whatever is chosen (and the choice is
    /// for others).
    pub by_map: [bool; EXTRA_ROWS],
}

/// The Extras dialog's rows, then its button.
const EXTRA_ROWS: usize = 10;

/// From one row to the next, in the original's pixels: as close as they go
/// and still fit the screen.
const EXTRA_PITCH: i32 = 11;

/// The dialog's text for an extra's row: what it is, then how it is set.
fn extra_label(extras: &Extras, row: usize) -> Vec<u8> {
    let (name, value) = match row {
        0 => (
            "Look",
            ["Day", "Night", "Night Vision"][usize::from(extras.look.min(2))],
        ),
        1 => (
            "Fog of War",
            if extras.fog {
                "On"
            } else if extras.night > 0 {
                "With Night"
            } else {
                "Off"
            },
        ),
        2 => (
            "Night Rules",
            ["Off", "Night", "Night Vision"][usize::from(extras.night.min(2))],
        ),
        3 => ("Suppression", if extras.suppression { "On" } else { "Off" }),
        4 => (
            "Aircraft Sight",
            if extras.aircraft_sight { "On" } else { "Off" },
        ),
        5 => ("New Units", if extras.new_units { "On" } else { "Off" }),
        6 => (
            "Long Sight",
            if extras.long_sight {
                "On"
            } else if extras.long_guns {
                "With Long Guns"
            } else {
                "Off"
            },
        ),
        7 => ("Long Guns", if extras.long_guns { "On" } else { "Off" }),
        8 => ("Side Armour", if extras.side_armour { "On" } else { "Off" }),
        _ => (
            "Music",
            match extras.music {
                _ if !extras.has_tunes => "Classic (No Remaster)",
                Playlist::Classic => "Classic",
                Playlist::Remastered => "Remastered",
                Playlist::All => "Remastered and Red Alert",
            },
        ),
    };
    let map = match row {
        _ if !extras.by_map[row] => "",
        2 => " (Night on this map)",
        _ => " (On for this map)",
    };
    format!("{name}: {value}{map}").into_bytes()
}

/// What each row does, two lines of it, for the one lit.
const EXTRA_HELP: [[&str; 2]; EXTRA_ROWS] = [
    [
        "How the map is lit. Only the look: the",
        "game plays the same. L changes it too.",
    ],
    [
        "Ground your side can't see now is dimmed,",
        "and the enemy's units there are hidden.",
    ],
    [
        "Your units see less in the dark; flares",
        "light the way. It brings the fog with it.",
    ],
    [
        "Shots landing near soldiers pin them down:",
        "they go flat, and fire slower and wilder.",
    ],
    [
        "Your aircraft see 3 cells around them as",
        "they fly. In 1995 they saw nothing.",
    ],
    [
        "Units 1995 never had: a drone team, and",
        "for GDI, the Abrams and two MRAPs.",
    ],
    [
        "Both sides see much further. In the",
        "dark, the enemy must see you to hit you.",
    ],
    [
        "Guns reach further. They miss more at long",
        "range, and hit hardest close up.",
    ],
    [
        "Shells and rockets do more to a tank from",
        "the side, and twice as much from behind.",
    ],
    [
        "The Remaster's music and bonus tracks, in",
        "random order; or those and Red Alert's.",
    ],
];

/// Steps an extra's row on (or back).
fn step_extra(extras: &mut Extras, row: usize, back: bool) {
    let cycle = |v: u8| if back { (v + 2) % 3 } else { (v + 1) % 3 };
    match row {
        0 => extras.look = cycle(extras.look),
        1 => extras.fog = !extras.fog,
        3 => extras.suppression = !extras.suppression,
        4 => extras.aircraft_sight = !extras.aircraft_sight,
        5 => extras.new_units = !extras.new_units,
        6 => extras.long_sight = !extras.long_sight,
        7 => extras.long_guns = !extras.long_guns,
        8 => extras.side_armour = !extras.side_armour,
        9 => {
            if extras.has_tunes {
                extras.music = Playlist::EACH[usize::from(cycle(extras.music as u8))];
            }
        }
        _ => {
            let was = extras.night;
            extras.night = cycle(extras.night);
            // Night starts in its look, if the map was lit by day.
            if was == 0 && extras.night > 0 && extras.look == 0 {
                extras.look = extras.night;
            }
        }
    }
}

/// Not in the original: the extras, until they're done with. Each change
/// is told to the game at once (the look shows behind the dialog; the
/// rules take effect when the game goes on). It's drawn as the original's
/// dialogs are.
pub fn extras_dialog(look: &Look, controls: &mut Controls, host: &mut dyn Host) {
    let Some(mut extras) = controls.extras else {
        return;
    };
    let ui = look.ui;
    let (w, h) = (
        232 * FACTOR,
        (73 + EXTRA_PITCH * EXTRA_ROWS as i32) * FACTOR,
    );
    let (x, y) = ((SCREEN.0 - w) / 2, (SCREEN.1 - h) / 2);
    let margin = 5 * FACTOR;
    let row = |i: usize| {
        (
            x + 20 * FACTOR,
            y + 26 * FACTOR + EXTRA_PITCH * FACTOR * i as i32,
            w - 40 * FACTOR,
            9 * FACTOR,
        )
    };
    let help_y = y + 26 * FACTOR + EXTRA_PITCH * FACTOR * EXTRA_ROWS as i32 + 2 * FACTOR;
    let ok_label = ui.strings.get(TXT_OPTIONS_MENU);
    let (ok_w, ok_h) = fitted(&gradient(look), ok_label);
    let ok = (
        (SCREEN.0 - ok_w) / 2,
        y + h - 9 * FACTOR - margin,
        ok_w,
        ok_h,
    );
    const OK: usize = EXTRA_ROWS;
    const COUNT: usize = EXTRA_ROWS + 1;
    let mut current = 0;

    let draw = |extras: &Extras, current: usize, pressed: Option<usize>| {
        let mut canvas = look.canvas();
        caption_box(
            &mut canvas,
            ui,
            (x, y, w, h),
            Some(b"Extras"),
            Ornament::Controls,
            true,
        );
        for i in 0..EXTRA_ROWS {
            text_button(
                &mut canvas,
                ui,
                row(i),
                &extra_label(extras, i),
                current == i,
                pressed == Some(i),
                true,
            );
        }
        if current < EXTRA_ROWS {
            let text = gradient(look);
            for (n, line) in EXTRA_HELP[current].iter().enumerate() {
                let line = line.as_bytes();
                let lx = (SCREEN.0 - text.width(line)) / 2;
                canvas.print(&text, line, lx, help_y + text.line_height() * n as i32);
            }
        }
        text_button(
            &mut canvas,
            ui,
            ok,
            ok_label,
            current == OK,
            pressed == Some(OK),
            true,
        );
        canvas.pixels
    };

    loop {
        let screen = draw(&extras, current, None);
        let mut picked = None;
        let mut stepped = None;
        for key in host.tick(&screen, &controls.palette) {
            match key {
                Key::Click(cx, cy) => {
                    if inside(ok, cx, cy) {
                        picked = Some(OK);
                    } else if let Some(i) = (0..EXTRA_ROWS).find(|&i| inside(row(i), cx, cy)) {
                        picked = Some(i);
                    }
                }
                Key::RightClick | Key::Escape => picked = Some(OK),
                Key::Left | Key::Right if current < EXTRA_ROWS => {
                    stepped = Some((current, key == Key::Left));
                }
                Key::Up => current = (current + COUNT - 1) % COUNT,
                Key::Down => current = (current + 1) % COUNT,
                Key::Return => picked = Some(current),
                _ => {}
            }
            if picked.is_some() || stepped.is_some() {
                break;
            }
        }
        if let Some(i) = picked {
            current = i;
            for _ in 0..2 {
                host.tick(&draw(&extras, current, Some(i)), &controls.palette);
            }
            if i == OK {
                return;
            }
            stepped = Some((i, false));
        }
        if let Some((i, back)) = stepped {
            step_extra(&mut extras, i, back);
            controls.extras = Some(extras);
            host.extras(&extras);
        }
    }
}

#[cfg(test)]
mod extras_tests {
    use super::*;

    #[test]
    fn night_rules_bring_their_look() {
        let mut extras = Extras::default();
        step_extra(&mut extras, 2, false);
        assert_eq!((extras.night, extras.look), (1, 1));
        step_extra(&mut extras, 2, false);
        assert_eq!((extras.night, extras.look), (2, 1), "the look stays");
        assert_eq!(extra_label(&extras, 1), b"Fog of War: With Night");
        step_extra(&mut extras, 0, true);
        assert_eq!(extra_label(&extras, 0), b"Look: Day");
    }

    #[test]
    fn the_remaster_s_music_only_where_it_is() {
        let mut extras = Extras::default();
        step_extra(&mut extras, 9, false);
        assert_eq!(extras.music, Playlist::Classic);
        assert_eq!(extra_label(&extras, 9), b"Music: Classic (No Remaster)");
        extras.has_tunes = true;
        for list in [Playlist::Remastered, Playlist::All, Playlist::Classic] {
            step_extra(&mut extras, 9, false);
            assert_eq!(extras.music, list);
        }
        assert_eq!(extra_label(&extras, 9), b"Music: Classic");
    }
}
