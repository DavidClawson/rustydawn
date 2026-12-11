//! The Options menu the tab bar's button opens during a mission, and the
//! dialogs it leads to: loading, saving and deleting games (also reached
//! from the main menu's Load Mission), restating the objective, and
//! aborting or restarting the mission.
//!
//! Each runs as the original's did, as a loop of its own over the paused
//! game: drawn onto a screen of see-through colour 0 (the map shows
//! through it), or over the title in the menus.
//!
//! Game Controls is in [`crate::controls`].
//!
//! Left out: the version number the original printed in the Options box's
//! corner, and dragging a list's slider (a click above or below it still
//! pages).
//!
//! port: GOPTIONS.CPP GameOptionsClass::Process; LOADDLG.CPP
//! LoadOptionsClass; LIST.CPP ListClass; EDIT.CPP EditClass; SLIDER.CPP
//! SliderClass (as a list's scroll bar); MSGBOX.CPP CCMessageBox::Process

use std::path::Path;

use anyhow::Result;
use td_data::text::*;
use td_formats::{Palette, Shp};

use crate::controls::{Controls, extras_dialog, game_controls};
use crate::game_data::GameData;
use crate::save::{
    SaveFile, SaveInfo, SavedGame, free_id, list_saves, read_save, save_path, write_save,
};
use crate::show::{Host, Key};
use crate::ui::{
    BoxStyle, Canvas, GREEN_BRIGHT, GREEN_MEDIUM, Ornament, SCREEN, Text, UiArt, caption_box,
    draw_box, green_text, message_box, text_button,
};

/// The screen scale of the original's high-resolution mode.
pub(crate) const FACTOR: i32 = 2;

/// The list box's scroll arrows, as drawn in the menus (`BTN-UP2.SHP`,
/// `BTN-DN2.SHP`) and in the game (`BTN-UP.SHP`, `BTN-DN.SHP`), the
/// high-resolution `H` versions.
///
/// port: CONQUER.CPP Hires_Retrieve
pub struct OptionsArt {
    up: [Shp; 2],
    down: [Shp; 2],
    /// The sound controls' stop and play buttons (`BTN-STH.SHP`,
    /// `BTN-PLH.SHP`).
    pub(crate) stop: Shp,
    pub(crate) play: Shp,
}

impl OptionsArt {
    pub fn load(data: &mut GameData) -> Result<Self> {
        let mut shape = |name: &str| -> Result<Shp> { Ok(Shp::from_bytes(data.read(name)?)?) };
        Ok(Self {
            up: [shape("HBTN-UP2.SHP")?, shape("HBTN-UP.SHP")?],
            down: [shape("HBTN-DN2.SHP")?, shape("HBTN-DN.SHP")?],
            stop: shape("BTN-STH.SHP")?,
            play: shape("BTN-PLH.SHP")?,
        })
    }
}

/// What a dialog is drawn with, and onto.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub ui: &'a UiArt,
    pub art: &'a OptionsArt,
    pub palette: &'a Palette,
    /// In the game (the map behind) or in the menus (the title behind).
    pub in_main_loop: bool,
    /// What's behind: 640×400 palette indices.
    pub behind: &'a [u8],
}

impl Look<'_> {
    /// A screen of what's behind, to draw a dialog on.
    pub(crate) fn canvas(&self) -> Canvas {
        let mut canvas = Canvas::new(SCREEN.0, SCREEN.1, (0, 0));
        canvas.pixels.copy_from_slice(self.behind);
        canvas
    }
}

/// A canvas laid over a screen, its colour 0 see-through.
pub(crate) fn over(screen: &[u8], canvas: &Canvas) -> Vec<u8> {
    let mut out = screen.to_vec();
    let (ox, oy) = canvas.origin;
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let p = canvas.pixels[(y * canvas.width + x) as usize];
            let (sx, sy) = (ox + x, oy + y);
            if p != 0 && (0..SCREEN.0).contains(&sx) && (0..SCREEN.1).contains(&sy) {
                out[(sy * SCREEN.0 + sx) as usize] = p;
            }
        }
    }
    out
}

pub(crate) fn inside((x, y, w, h): (i32, i32, i32, i32), px: i32, py: i32) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// A message box over `look.behind` until one of its buttons is picked
/// (by a click, or Return on the lit one): which, as an index into
/// `buttons`. The arrow keys light the next button, in the order the
/// original keeps them (the first, the third, the second); Escape picks
/// the second of two or three. With no buttons the box stays up a second.
///
/// The 1995 game returned its answer as a `bool`, so that Cancel and
/// Restart both came back as 1; this follows the Remaster, which made it
/// an `int`.
///
/// port: MSGBOX.CPP CCMessageBox::Process
pub fn ask(
    look: &Look,
    caption: Option<&[u8]>,
    message: &[u8],
    buttons: &[&[u8]],
    host: &mut dyn Host,
) -> usize {
    let ui = look.ui;
    if buttons.is_empty() {
        let drawn = message_box(ui, caption, message, &[], 0, None, look.in_main_loop);
        let screen = over(look.behind, &drawn.canvas);
        // TICKS_PER_SECOND * 4 on the 60 Hz system timer.
        for _ in 0..60 {
            host.tick(&screen, look.palette);
        }
        return 0;
    }
    let order: Vec<usize> = if buttons.len() == 3 {
        vec![0, 2, 1]
    } else {
        (0..buttons.len()).collect()
    };
    let n = order.len();
    let mut current = 0;
    let draw = |current: usize, pressed: Option<usize>| {
        message_box(
            ui,
            caption,
            message,
            buttons,
            order[current],
            pressed,
            look.in_main_loop,
        )
    };
    loop {
        let drawn = draw(current, None);
        let (ox, oy) = drawn.canvas.origin;
        let screen = over(look.behind, &drawn.canvas);
        for key in host.tick(&screen, look.palette) {
            let pick = match key {
                Key::Click(x, y) => drawn
                    .buttons
                    .iter()
                    .position(|&(bx, by, bw, bh)| inside((ox + bx, oy + by, bw, bh), x, y)),
                Key::Return => Some(order[current]),
                Key::Escape => Some(usize::from(n > 1)),
                Key::Left => {
                    current = (current + n - 1) % n;
                    None
                }
                Key::Right => {
                    current = (current + 1) % n;
                    None
                }
                _ => None,
            };
            if let Some(i) = pick {
                let pressed = draw(current, Some(i));
                host.tick(&over(look.behind, &pressed.canvas), look.palette);
                return i;
            }
        }
    }
}

/// A game being played, as the Save dialog saves it.
pub struct Playing<'a> {
    /// Its info, the description left to the player.
    pub info: SaveInfo,
    pub game: &'a SavedGame,
}

/// What the Options menu came to.
pub enum Choice {
    /// Back to the game.
    Resume,
    /// Play the mission's briefing movie, then back to the game.
    Restate,
    /// A game was loaded.
    Load(Box<(SaveInfo, SavedGame)>),
    /// Out of the mission, to the main menu.
    Abort,
    /// The mission from its start.
    Restart,
}

/// The mission the menu is over: what Restate shows and Save saves.
pub struct Mission<'a> {
    pub playing: Playing<'a>,
    /// The objective.
    pub briefing: &'a [u8],
    /// Whether there's a briefing (or action) movie to see again.
    pub has_movie: bool,
}

const BUTTONS: [usize; 7] = [
    TXT_LOAD_MISSION,
    TXT_SAVE_MISSION,
    TXT_DELETE_MISSION,
    TXT_GAME_CONTROLS,
    TXT_QUIT_MISSION,
    TXT_RESUME_MISSION,
    TXT_RESTATE_MISSION,
];
const LOAD: usize = 0;
const SAVE: usize = 1;
const DELETE: usize = 2;
const GAME: usize = 3;
const QUIT: usize = 4;
const RESUME: usize = 5;
const RESTATE: usize = 6;
/// Not in the original: Extras, under Quit Mission, if offered.
const EXTRAS: usize = 7;

/// The Options menu, until it's done with. Resume starts lit. A right
/// click anywhere, or a left click off the box, resumes.
///
/// port: GOPTIONS.CPP GameOptionsClass::Process (single player),
/// Adjust_Variables_For_Resolution
pub fn game_options(
    ui: &UiArt,
    art: &OptionsArt,
    controls: &mut Controls,
    saves: &Path,
    mission: &Mission,
    host: &mut dyn Host,
) -> Choice {
    let clear = vec![0; (SCREEN.0 * SCREEN.1) as usize];
    // The palette follows the visual controls.
    let mut palette = controls.palette.clone();
    // With Extras offered, a row more, and the box that much taller.
    let extra = controls.extras.is_some();
    let (w, h) = (
        (216 + 8) * FACTOR,
        (100 + if extra { 11 } else { 0 }) * FACTOR,
    );
    let (x, y) = ((SCREEN.0 - w) / 2, (SCREEN.1 - h) / 2);
    let text = green_text(&ui.grad6, None);
    let mut labels: Vec<&[u8]> = BUTTONS.iter().map(|&t| ui.strings.get(t)).collect();
    if extra {
        labels.push(b"Extras");
    }
    let count = labels.len();
    let height = text.line_height() + 2;
    let widest = labels.iter().map(|l| text.width(l) + 8).max().unwrap_or(0);
    let width = widest.max(90 * FACTOR);
    let rects: Vec<(i32, i32, i32, i32)> = (0..count)
        .map(|i| match i {
            RESUME => (x + 5 * FACTOR, y + h - 15 * FACTOR, 90 * FACTOR, height),
            RESTATE => (
                x + w - (90 * FACTOR + 5 * FACTOR),
                y + h - 15 * FACTOR,
                90 * FACTOR,
                height,
            ),
            _ => {
                // Extras goes under Quit Mission.
                let at = if i == EXTRAS { QUIT + 1 } else { i };
                (
                    x + (w - width) / 2,
                    (SCREEN.1 - h) / 2 + 21 * FACTOR + (9 * FACTOR + 2) * at as i32,
                    width,
                    height,
                )
            }
        })
        .collect();
    let draw = |look: &Look, current: usize, pressed: Option<usize>| {
        let mut canvas = look.canvas();
        caption_box(
            &mut canvas,
            ui,
            (x, y, w, h),
            Some(ui.strings.get(TXT_OPTIONS)),
            Ornament::Controls,
            true,
        );
        for (i, &rect) in rects.iter().enumerate() {
            text_button(
                &mut canvas,
                ui,
                rect,
                labels[i],
                i == current,
                pressed == Some(i),
                true,
            );
        }
        canvas.pixels
    };
    let mut current = RESUME;
    loop {
        let look = Look {
            ui,
            art,
            palette: &palette,
            in_main_loop: true,
            behind: &clear,
        };
        let screen = draw(&look, current, None);
        let mut picked = None;
        for key in host.tick(&screen, &palette) {
            picked =
                match key {
                    Key::Click(cx, cy) => rects
                        .iter()
                        .position(|&r| inside(r, cx, cy))
                        .or((!inside((x, y, w, h), cx, cy)).then_some(RESUME)),
                    Key::RightClick | Key::Escape => Some(RESUME),
                    Key::Return => Some(current),
                    Key::Up => {
                        current = (current + count - 1) % count;
                        None
                    }
                    Key::Down => {
                        current = (current + 1) % count;
                        None
                    }
                    _ => None,
                };
            if picked.is_some() {
                break;
            }
        }
        let Some(picked) = picked else {
            continue;
        };
        current = picked;
        host.tick(&draw(&look, current, Some(picked)), &palette);
        let menu = draw(&look, current, None);
        let on_menu = Look {
            behind: &menu,
            ..look
        };
        match picked {
            RESTATE => {
                if restate(&on_menu, mission, host) {
                    return Choice::Restate;
                }
            }
            LOAD => {
                if let Some(loaded) = files_dialog(&look, Style::Load, saves, None, host) {
                    return Choice::Load(loaded);
                }
            }
            SAVE => {
                files_dialog(&look, Style::Save, saves, Some(&mission.playing), host);
            }
            DELETE => {
                files_dialog(&look, Style::Delete, saves, None, host);
            }
            GAME => {
                game_controls(&look, controls, host);
                palette = controls.palette.clone();
            }
            EXTRAS => extras_dialog(&look, controls, host),
            QUIT => {
                let buttons = [
                    ui.strings.get(TXT_ABORT),
                    ui.strings.get(TXT_CANCEL),
                    ui.strings.get(TXT_RESTART),
                ];
                match ask(
                    &on_menu,
                    None,
                    ui.strings.get(TXT_CONFIRM_EXIT),
                    &buttons,
                    host,
                ) {
                    0 => return Choice::Abort,
                    2 => {
                        // Do_Restart's box, before the mission starts again.
                        ask(&on_menu, None, ui.strings.get(TXT_RESTARTING), &[], host);
                        return Choice::Restart;
                    }
                    _ => {}
                }
            }
            _ => return Choice::Resume,
        }
    }
}

/// The objective again, with a button for the briefing movie (or just OK,
/// without one): whether the movie was asked for.
///
/// port: SCENARIO.CPP Restate_Mission (NEWMENU)
fn restate(look: &Look, mission: &Mission, host: &mut dyn Host) -> bool {
    let ui = look.ui;
    if mission.briefing.is_empty() {
        return false;
    }
    let buttons: Vec<&[u8]> = if mission.has_movie {
        vec![ui.strings.get(TXT_VIDEO), ui.strings.get(TXT_OPTIONS)]
    } else {
        vec![ui.strings.get(TXT_OK)]
    };
    ask(
        look,
        Some(ui.strings.get(TXT_OBJECTIVE)),
        mission.briefing,
        &buttons,
        host,
    ) == 0
}

/// Which of the three dialogs.
///
/// port: LOADDLG.H LoadOptionsClass::OperationModeEnum
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Load,
    Save,
    Delete,
}

/// A save in the list.
struct Entry {
    description: Vec<u8>,
    /// The file's number (the empty slot's, saving).
    id: u32,
    valid: bool,
}

/// The list: the empty slot first when saving, then the saves, newest
/// first, those this build can't load marked "(old)".
///
/// port: LOADDLG.CPP LoadOptionsClass::Fill_List
fn fill_list(ui: &UiArt, style: Style, dir: &Path) -> Vec<Entry> {
    let saves = list_saves(dir);
    let mut entries = Vec::new();
    if style == Style::Save {
        entries.push(Entry {
            description: ui.strings.get(TXT_EMPTY_SLOT).to_vec(),
            id: free_id(&saves),
            valid: true,
        });
    }
    for save in &saves {
        let SaveFile { id, info, .. } = save;
        let mut description = Vec::new();
        if !save.valid() {
            description.extend_from_slice(ui.strings.get(TXT_OLD_GAME));
        }
        if let Some(info) = info {
            description.extend_from_slice(info.description.as_bytes());
        }
        description.truncate(39);
        entries.push(Entry {
            description,
            id: *id,
            valid: save.valid(),
        });
    }
    entries
}

/// A list box, with its scroll bar when its lines don't all fit.
///
/// port: LIST.CPP ListClass; SLIDER.CPP SliderClass
pub(crate) struct ListBox {
    rect: (i32, i32, i32, i32),
    pub(crate) selected: usize,
    top: usize,
    line_height: i32,
    line_count: usize,
    /// Where a line's tabs go, from its left.
    pub(crate) tabs: Option<[i32; 3]>,
}

impl ListBox {
    pub(crate) fn new(rect: (i32, i32, i32, i32), text: &Text) -> Self {
        // FontHeight + FontYSpacing - 1.
        let line_height = text.line_height() - 1;
        Self {
            rect,
            selected: 0,
            top: 0,
            line_height,
            line_count: ((rect.3 - 1) / line_height).max(1) as usize,
            tabs: None,
        }
    }

    fn arrows<'a>(&self, look: &Look<'a>) -> (&'a Shp, &'a Shp) {
        let i = usize::from(look.in_main_loop);
        (&look.art.up[i], &look.art.down[i])
    }

    /// The up arrow, the down arrow and the slider, if the list scrolls.
    #[allow(clippy::type_complexity)]
    fn scroll_bar(&self, look: &Look, count: usize) -> Option<[(i32, i32, i32, i32); 3]> {
        if count <= self.line_count {
            return None;
        }
        let (x, y, w, h) = self.rect;
        let (up, down) = self.arrows(look);
        let (uw, uh) = (i32::from(up.width()), i32::from(up.height()));
        let (dw, dh) = (i32::from(down.width()), i32::from(down.height()));
        let sw = uw.max(dw);
        Some([
            (x + w - uw, y, uw, uh),
            (x + w - dw, y + h - dh, dw, dh),
            (x + w - sw, y + uh, sw, h - uh - dh),
        ])
    }

    /// The list's own width, less the scroll bar's.
    fn width(&self, look: &Look, count: usize) -> i32 {
        match self.scroll_bar(look, count) {
            Some([.., slider]) => self.rect.2 - slider.2,
            None => self.rect.2,
        }
    }

    /// The slider's thumb: where it starts down the slider, and how long.
    ///
    /// port: SLIDER.CPP SliderClass::Recalc_Thumb
    fn thumb(&self, length: i32, count: usize) -> (i32, i32) {
        let max = count as i32;
        let thumb = (self.line_count as i32).min(max).max(1);
        let size = to_cardinal(length, to_fixed(max, thumb)).max(4);
        let start = to_cardinal(length, to_fixed(max, self.top as i32));
        (start.min(length - size), size)
    }

    /// The top line shown, kept so the list fills the box.
    ///
    /// port: LIST.CPP ListClass::Set_View_Index
    fn view(&mut self, top: isize, count: usize) {
        let last = count.saturating_sub(self.line_count) as isize;
        self.top = top.clamp(0, last.max(0)) as usize;
    }

    /// port: LIST.CPP ListClass::Set_Selected_Index
    pub(crate) fn select(&mut self, index: isize, count: usize) {
        if index < 0 || index as usize >= count {
            return;
        }
        self.selected = index as usize;
        if self.selected < self.top {
            self.view(self.selected as isize, count);
        }
        if self.selected >= self.top + self.line_count {
            self.view((self.selected + 1 - self.line_count) as isize, count);
        }
    }

    /// port: LIST.CPP ListClass::Draw_Me, Draw_Entry; SLIDER.CPP
    /// SliderClass::Draw_Me, Draw_Thumb; SHAPEBTN.CPP
    /// ShapeButtonClass::Draw_Me
    pub(crate) fn draw(
        &self,
        canvas: &mut Canvas,
        look: &Look,
        items: &[Vec<u8>],
        pressed: Option<usize>,
    ) {
        let (x, y, _, h) = self.rect;
        let width = self.width(look, items.len());
        draw_box(canvas, look.ui, (x, y, width, h), BoxStyle::GreenBox, true);
        for row in 0..self.line_count {
            let line = self.top + row;
            let Some(item) = items.get(line) else {
                break;
            };
            let (ex, ey) = (x + 1, y + self.line_height * row as i32 + 1);
            let shade = if line == self.selected {
                canvas.fill(ex, ey, ex + width - 3, ey + self.line_height - 1, 140);
                GREEN_BRIGHT
            } else {
                GREEN_MEDIUM
            };
            let text = green_text(&look.ui.grad6, Some(shade));
            match self.tabs {
                Some(tabs) => print_tabbed(canvas, &text, item, ex, ey, width - 2, &tabs),
                None => canvas.print(&text, &clip(&text, item, width - 2), ex, ey),
            }
        }
        if let Some([up, down, slider]) = self.scroll_bar(look, items.len()) {
            let (up_shape, down_shape) = self.arrows(look);
            let clip_all = (0, 0, SCREEN.0, SCREEN.1);
            let frame = |i| u16::from(pressed == Some(i));
            canvas.shape(up_shape, frame(0), (up.0, up.1), clip_all, None);
            canvas.shape(down_shape, frame(1), (down.0, down.1), clip_all, None);
            draw_box(canvas, look.ui, slider, BoxStyle::GreenDown, true);
            let (start, size) = self.thumb(slider.3, items.len());
            draw_box(
                canvas,
                look.ui,
                (slider.0, slider.1 + start, slider.2, size),
                BoxStyle::GreenRaised,
                true,
            );
        }
    }

    /// A click: whether it picked a line (or else scrolled, or missed).
    ///
    /// port: LIST.CPP ListClass::Action, Peer_To_Peer, Step, Bump;
    /// SLIDER.CPP SliderClass::Action
    pub(crate) fn click(&mut self, look: &Look, count: usize, cx: i32, cy: i32) -> Option<bool> {
        let (x, y, _, h) = self.rect;
        if let Some([up, down, slider]) = self.scroll_bar(look, count) {
            if inside(up, cx, cy) {
                self.view(self.top as isize - 1, count);
                return Some(false);
            }
            if inside(down, cx, cy) {
                self.view(self.top as isize + 1, count);
                return Some(false);
            }
            if inside(slider, cx, cy) {
                let (start, size) = self.thumb(slider.3, count);
                let edge = slider.1 + 1;
                let page = self.line_count as isize;
                if cy < edge + start {
                    self.view(self.top as isize - page, count);
                } else if cy > edge + start + size {
                    self.view(self.top as isize + page, count);
                }
                return Some(false);
            }
        }
        if !inside((x, y, self.width(look, count), h), cx, cy) || count == 0 {
            return None;
        }
        let line = self.top + ((cy - (y + 1)) / self.line_height).max(0) as usize;
        self.selected = line.min(count - 1);
        Some(true)
    }
}

/// A fraction of `base` as a fixed-point number out of 256.
///
/// port: Cardinal_To_Fixed
pub(crate) fn to_fixed(base: i32, cardinal: i32) -> i32 {
    if base == 0 {
        0xFFFF
    } else {
        (cardinal << 8) / base
    }
}

/// A fixed-point fraction (out of 256) of `base`, rounded.
///
/// port: Fixed_To_Cardinal
pub(crate) fn to_cardinal(base: i32, fixed: i32) -> i32 {
    ((base * fixed + 0x80) >> 8).min(0xFFFF)
}

/// Text cut to fit `width`, whole characters only.
///
/// port: CONQUER.CPP Conquer_Clip_Text_Print
fn clip(text: &Text, s: &[u8], width: i32) -> Vec<u8> {
    let mut used = 0;
    s.iter()
        .take_while(|&&c| {
            used += text.font.char_width(c) as i32 + text.xspace;
            used <= width
        })
        .copied()
        .collect()
}

/// Text with tabs, each going on to the next of `tabs` past where the
/// text has got to, cut to fit `width`.
///
/// port: DIALOG.CPP Conquer_Clip_Text_Print
fn print_tabbed(
    canvas: &mut Canvas,
    text: &Text,
    s: &[u8],
    x: i32,
    y: i32,
    width: i32,
    tabs: &[i32],
) {
    let mut offset = 0;
    let mut tabs = tabs.iter().copied().peekable();
    for (i, part) in s.split(|&c| c == b'\t').enumerate() {
        if i > 0 {
            while tabs.next_if(|&t| offset > t).is_some() {}
            offset = tabs.peek().copied().unwrap_or(offset);
        }
        if offset >= width {
            break;
        }
        let fitted = clip(text, part, width - offset);
        canvas.print(text, &fitted, x + offset, y);
        offset += text.width(&fitted);
        if fitted.len() < part.len() {
            break;
        }
    }
}

/// A character the description box takes: a letter, a digit, or a space
/// after the first character; and only while it fits.
///
/// port: EDIT.CPP EditClass::Handle_Key (EditClass::ALPHANUMERIC)
fn type_into(description: &mut Vec<u8>, c: u8, text: &Text, width: i32) {
    let fits = text.width(description) + text.font.char_width(c) as i32 + text.xspace < width - 2;
    let allowed = c.is_ascii_alphanumeric() || (c == b' ' && !description.is_empty());
    if fits && allowed && description.len() < 40 {
        description.push(c);
    }
}

/// The Load, Save or Delete dialog, until it's done with: a game loaded,
/// if one was.
///
/// port: LOADDLG.CPP LoadOptionsClass::Process
fn files_dialog(
    look: &Look,
    style: Style,
    dir: &Path,
    playing: Option<&Playing>,
    host: &mut dyn Host,
) -> Option<Box<(SaveInfo, SavedGame)>> {
    let ui = look.ui;
    let ok = ui.strings.get(TXT_OK);
    let (w, h) = (250 * FACTOR, 156 * FACTOR);
    let (x, y) = ((SCREEN.0 - w) >> 1, (SCREEN.1 - h) >> 1);
    let cx = x + (w >> 1);
    let (txt8_h, margin) = (11 * FACTOR, 7 * FACTOR);
    let list_h = 104 * FACTOR - if style == Style::Save { 30 } else { 0 };
    let list = (x + margin, y + margin + txt8_h + margin);
    let edit_y = list.1 + 104 * FACTOR - 30 * FACTOR + margin + txt8_h;
    let gradient = green_text(&ui.grad6, None);
    let edit = (
        x + margin,
        edit_y,
        w - margin * 2,
        i32::from(ui.grad6.height) + 2,
    );
    let button_h = gradient.line_height() + 2;
    let button_y = y + h - 13 * FACTOR - margin;
    let action = (cx - 40 * FACTOR - margin, button_y, 40 * FACTOR, button_h);
    let cancel = (cx + margin, button_y, 40 * FACTOR, button_h);
    let (caption, label) = match style {
        Style::Load => (TXT_LOAD_MISSION, TXT_LOAD_BUTTON),
        Style::Save => (TXT_SAVE_MISSION, TXT_SAVE_BUTTON),
        Style::Delete => (TXT_DELETE_MISSION, TXT_DELETE_BUTTON),
    };

    let mut entries = fill_list(ui, style, dir);
    if style != Style::Save && entries.is_empty() {
        ask(look, None, ui.strings.get(TXT_NO_SAVES), &[ok], host);
        return None;
    }
    let mut list_box = ListBox::new((list.0, list.1, w - margin * 2, list_h), &gradient);
    let mut description: Vec<u8> = Vec::new();

    let draw =
        |list_box: &ListBox, entries: &[Entry], description: &[u8], pressed: Option<usize>| {
            let mut canvas = look.canvas();
            caption_box(
                &mut canvas,
                ui,
                (x, y, w, h),
                Some(ui.strings.get(caption)),
                Ornament::Delete,
                look.in_main_loop,
            );
            if style == Style::Save {
                let title = ui.strings.get(TXT_MISSION_DESCRIPTION);
                canvas.print(
                    &gradient,
                    title,
                    cx - (gradient.width(title) >> 1),
                    edit_y - txt8_h,
                );
            }
            let items: Vec<Vec<u8>> = entries.iter().map(|e| e.description.clone()).collect();
            list_box.draw(
                &mut canvas,
                look,
                &items,
                pressed.filter(|&p| p >= 10).map(|p| p - 10),
            );
            if style == Style::Save {
                draw_box(&mut canvas, ui, edit, BoxStyle::GreenBox, true);
                // Always in focus: bright, with the cursor after the text.
                let bright = green_text(&ui.grad6, Some(GREEN_BRIGHT));
                canvas.print(
                    &bright,
                    &clip(&bright, description, edit.2 - 2),
                    edit.0 + 1,
                    edit.1 + 1,
                );
                let end = bright.width(description);
                if description.len() < 40 && end + bright.width(b"_") < edit.2 - 2 {
                    canvas.print(&bright, b"_", edit.0 + 1 + end, edit.1 + 1);
                }
            }
            let action_label = ui.strings.get(label);
            let in_loop = look.in_main_loop;
            text_button(
                &mut canvas,
                ui,
                action,
                action_label,
                false,
                pressed == Some(0),
                in_loop,
            );
            let cancel_label = ui.strings.get(TXT_CANCEL);
            text_button(
                &mut canvas,
                ui,
                cancel,
                cancel_label,
                false,
                pressed == Some(1),
                in_loop,
            );
            canvas.pixels
        };

    loop {
        let screen = draw(&list_box, &entries, &description, None);
        let mut act = false;
        for key in host.tick(&screen, look.palette) {
            match key {
                Key::Click(px, py) if inside(action, px, py) => {
                    host.tick(
                        &draw(&list_box, &entries, &description, Some(0)),
                        look.palette,
                    );
                    act = true;
                }
                Key::Click(px, py) if inside(cancel, px, py) => {
                    host.tick(
                        &draw(&list_box, &entries, &description, Some(1)),
                        look.palette,
                    );
                    return None;
                }
                Key::Escape => return None,
                Key::Return => act = true,
                Key::Click(px, py) => {
                    let before = list_box.selected;
                    let picked = list_box.click(look, entries.len(), px, py);
                    // A line picked while saving: its description to change.
                    if picked == Some(true) && style == Style::Save && list_box.selected != before {
                        description = if list_box.selected == 0 {
                            Vec::new()
                        } else {
                            entries[list_box.selected].description.clone()
                        };
                    }
                }
                Key::Up | Key::Down if style != Style::Save => {
                    let step = if key == Key::Up { -1 } else { 1 };
                    list_box.select(list_box.selected as isize + step, entries.len());
                }
                Key::Char(c) if style == Style::Save => {
                    type_into(&mut description, c, &gradient, edit.2);
                }
                Key::Backspace if style == Style::Save => {
                    description.pop();
                }
                _ => {}
            }
            if act {
                break;
            }
        }
        if !act {
            continue;
        }
        let shown = draw(&list_box, &entries, &description, None);
        let on_dialog = Look {
            behind: &shown,
            ..*look
        };
        let Some(entry) = entries.get(list_box.selected) else {
            continue;
        };
        match style {
            Style::Load => {
                if !entry.valid {
                    ask(
                        &on_dialog,
                        None,
                        ui.strings.get(TXT_OBSOLETE_SAVEGAME),
                        &[ok],
                        host,
                    );
                    continue;
                }
                ask(&on_dialog, None, ui.strings.get(TXT_LOADING), &[], host);
                match read_save(&save_path(dir, entry.id)) {
                    Ok(loaded) => return Some(Box::new(loaded)),
                    Err(e) => {
                        eprintln!("{e:#}");
                        ask(
                            &on_dialog,
                            None,
                            ui.strings.get(TXT_ERROR_LOADING_GAME),
                            &[ok],
                            host,
                        );
                    }
                }
            }
            Style::Save => {
                if description.is_empty() {
                    ask(
                        &on_dialog,
                        None,
                        ui.strings.get(TXT_MUSTENTER_DESCRIPTION),
                        &[ok],
                        host,
                    );
                    continue;
                }
                let playing = playing?;
                let info = SaveInfo {
                    description: String::from_utf8_lossy(&description).into_owned(),
                    ..playing.info.clone()
                };
                match write_save(&save_path(dir, entry.id), &info, playing.game) {
                    Ok(()) => {
                        ask(
                            &on_dialog,
                            None,
                            ui.strings.get(TXT_GAME_WAS_SAVED),
                            &[],
                            host,
                        );
                    }
                    Err(e) => {
                        eprintln!("{e:#}");
                        ask(
                            &on_dialog,
                            None,
                            ui.strings.get(TXT_ERROR_SAVING_GAME),
                            &[ok],
                            host,
                        );
                    }
                }
                return None;
            }
            Style::Delete => {
                let yes_no = [ui.strings.get(TXT_YES), ui.strings.get(TXT_NO)];
                if ask(
                    &on_dialog,
                    None,
                    ui.strings.get(TXT_DELETE_FILE_QUERY),
                    &yes_no,
                    host,
                ) == 0
                {
                    let path = save_path(dir, entry.id);
                    if let Err(e) = std::fs::remove_file(&path) {
                        eprintln!("deleting {}: {e}", path.display());
                    }
                    entries = fill_list(ui, style, dir);
                    if entries.is_empty() {
                        return None;
                    }
                    list_box.select(
                        list_box.selected.min(entries.len() - 1) as isize,
                        entries.len(),
                    );
                    list_box.view(list_box.top as isize, entries.len());
                }
            }
        }
    }
}

/// The main menu's Load Mission: the Load dialog over the title. The game
/// loaded, if one was.
///
/// port: INIT.CPP Select_Game (SEL_LOAD_MISSION:
/// `LoadOptionsClass(LoadOptionsClass::LOAD).Process()`)
pub fn load_from_menu(
    look: &Look,
    saves: &Path,
    host: &mut dyn Host,
) -> Option<Box<(SaveInfo, SavedGame)>> {
    files_dialog(look, Style::Load, saves, None, host)
}
