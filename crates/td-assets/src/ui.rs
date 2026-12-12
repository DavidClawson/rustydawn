//! The original's interface drawing: boxes, buttons and text in its fonts,
//! onto a canvas of palette indices. Laid out for the 640×400 screen of the
//! game's high-resolution mode (the code's `factor` of 2).
//!
//! port: DIALOG.CPP Draw_Box, Dialog_Box, Fancy_Text_Print,
//! Format_Window_String; GOPTIONS.CPP Draw_Caption; TEXTBTN.CPP
//! TextButtonClass::Draw_Background, Draw_Text; MSGBOX.CPP
//! CCMessageBox::Process (the layout)

use anyhow::Result;
use td_formats::{Font, Shp, StringTable};

use crate::game_data::GameData;

/// The original's screen, which dialogs are centred on and the box texture
/// is tiled from.
pub const SCREEN: (i32, i32) = (640, 400);

/// The interface's fonts, strings and art.
pub struct UiArt {
    /// `VCR.FNT`: the big "Mission accomplished" lettering.
    pub vcr: Font,
    /// `GRAD6FNT.FNT`: dialog text and buttons.
    pub grad6: Font,
    /// `CONQUER.ENG`
    pub strings: StringTable,
    /// `BTEXTURE.SHP`: what dialogs and buttons are filled with.
    pub texture: Shp,
    /// `OPTIONS.SHP`: the ornaments at a dialog's top corners.
    pub options: Shp,
}

impl UiArt {
    pub fn load(data: &mut GameData) -> Result<Self> {
        Ok(Self {
            vcr: Font::from_bytes(data.read("VCR.FNT")?)?,
            grad6: Font::from_bytes(data.read("GRAD6FNT.FNT")?)?,
            strings: StringTable::from_bytes(data.read("CONQUER.ENG")?),
            texture: Shp::from_bytes(data.read("BTEXTURE.SHP")?)?,
            options: Shp::from_bytes(data.read("OPTIONS.SHP")?)?,
        })
    }
}

/// A rectangle of palette indices (0 is see-through), placed at `origin` on
/// the original's screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
    pub origin: (i32, i32),
}

impl Canvas {
    pub fn new(width: i32, height: i32, origin: (i32, i32)) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width.max(0) * height.max(0)) as usize],
            origin,
        }
    }

    pub(crate) fn put(&mut self, x: i32, y: i32, color: u8) {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            self.pixels[(y * self.width + x) as usize] = color;
        }
    }

    /// A horizontal or vertical line, both ends included.
    pub(crate) fn line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u8) {
        for y in y1.min(y2)..=y1.max(y2) {
            for x in x1.min(x2)..=x1.max(x2) {
                self.put(x, y, color);
            }
        }
    }

    /// A rectangle's outline, corners included.
    pub(crate) fn rect(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u8) {
        self.line(x1, y1, x2, y1, color);
        self.line(x1, y2, x2, y2, color);
        self.line(x1, y1, x1, y2, color);
        self.line(x2, y1, x2, y2, color);
    }

    /// Fills `w`×`h` with a texture tiled from the screen's corner.
    ///
    /// port: GraphicViewPortClass::Texture_Fill_Rect (Vanilla-Conquer)
    fn texture_fill(&mut self, x: i32, y: i32, w: i32, h: i32, texture: &Shp, frame: u16) {
        let Ok(pixels) = texture.frame(frame) else {
            return;
        };
        let (tw, th) = (i32::from(texture.width()), i32::from(texture.height()));
        for yy in y..y + h {
            for xx in x..x + w {
                let (sx, sy) = (xx + self.origin.0, yy + self.origin.1);
                let p = pixels[(sy.rem_euclid(th) * tw + sx.rem_euclid(tw)) as usize];
                self.put(xx, yy, p);
            }
        }
    }

    /// A filled rectangle, both corners included.
    pub(crate) fn fill(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u8) {
        for y in y1..=y2 {
            for x in x1..=x2 {
                self.put(x, y, color);
            }
        }
    }

    /// A shape frame with its top-left at (x, y), colour 0 see-through,
    /// kept inside `clip` (left, top, right and bottom, exclusive). A ghost
    /// table turns its translucent colours into shades of what is under
    /// them.
    ///
    /// port: CC_Draw_Shape (SHAPE_NORMAL, and SHAPE_GHOST with a table)
    pub(crate) fn shape(
        &mut self,
        shape: &Shp,
        frame: u16,
        (x, y): (i32, i32),
        clip: (i32, i32, i32, i32),
        ghost: Option<&td_formats::TranslucentTable>,
    ) {
        let Ok(pixels) = shape.frame(frame) else {
            return;
        };
        let (w, h) = (i32::from(shape.width()), i32::from(shape.height()));
        let (left, top) = (clip.0.max(0), clip.1.max(0));
        let (right, bottom) = (clip.2.min(self.width), clip.3.min(self.height));
        for row in 0..h {
            let py = y + row;
            if py < top || py >= bottom {
                continue;
            }
            for col in 0..w {
                let px = x + col;
                if px < left || px >= right {
                    continue;
                }
                let p = pixels[(row * w + col) as usize];
                if p == 0 {
                    continue;
                }
                let at = (py * self.width + px) as usize;
                self.pixels[at] = match ghost {
                    Some(table) => table.blend(p, self.pixels[at]),
                    None => p,
                };
            }
        }
    }

    /// A shape frame's colours through `remap`, colour 0 see-through, its
    /// top-left at (x, y), or its middle if `centred`.
    ///
    /// port: CC_Draw_Shape (SHAPE_FADING, with SHAPE_CENTER if `centred`)
    pub(crate) fn shape_remapped(
        &mut self,
        shape: &Shp,
        frame: u16,
        (x, y): (i32, i32),
        centred: bool,
        remap: &[u8; 256],
    ) {
        let Ok(pixels) = shape.frame(frame) else {
            return;
        };
        let (w, h) = (i32::from(shape.width()), i32::from(shape.height()));
        let (x0, y0) = if centred {
            (x - w / 2, y - h / 2)
        } else {
            (x, y)
        };
        for row in 0..h {
            for col in 0..w {
                let p = pixels[(row * w + col) as usize];
                if p != 0 {
                    self.put(x0 + col, y0 + row, remap[usize::from(p)]);
                }
            }
        }
    }

    /// A shape frame centred on (x, y), colour 0 see-through.
    pub(crate) fn shape_centred(&mut self, shape: &Shp, frame: u16, x: i32, y: i32) {
        let Ok(pixels) = shape.frame(frame) else {
            return;
        };
        let (w, h) = (i32::from(shape.width()), i32::from(shape.height()));
        let (x0, y0) = (x - w / 2, y - h / 2);
        for row in 0..h {
            for col in 0..w {
                let p = pixels[(row * w + col) as usize];
                if p != 0 {
                    self.put(x0 + col, y0 + row, p);
                }
            }
        }
    }

    /// Prints text, lines split at `\r`.
    pub(crate) fn print(&mut self, text: &Text, s: &[u8], x: i32, y: i32) {
        for (i, line) in s.split(|&c| c == b'\r').enumerate() {
            let y = y + i as i32 * text.line_height();
            // Characters that don't fit whole are left out, as the original
            // leaves text that doesn't fit.
            let mut page = std::mem::take(&mut self.pixels);
            text.font.print(
                &mut page,
                self.width as usize,
                line,
                (x, y),
                text.xspace,
                &text.colors,
            );
            self.pixels = page;
        }
    }
}

/// A font with the spacing and colours a kind of text prints in.
pub struct Text<'a> {
    pub font: &'a Font,
    pub xspace: i32,
    pub yspace: i32,
    pub colors: [u8; 16],
}

impl Text<'_> {
    /// A line's width (`String_Pixel_Width`).
    pub fn width(&self, s: &[u8]) -> i32 {
        s.split(|&c| c == b'\r')
            .map(|line| self.font.text_width(line, self.xspace))
            .max()
            .unwrap_or(0)
    }

    pub fn line_height(&self) -> i32 {
        i32::from(self.font.height) + self.yspace
    }
}

/// Not in the original: a line of text in a dark box, each part in its own
/// colour (white, or a house's as on the radar).
pub fn banner(ui: &UiArt, parts: &[(&str, Option<td_sim::house::House>)]) -> Canvas {
    let text = |house: Option<td_sim::house::House>| {
        let shade = house.map_or(crate::show::WHITE, |h| crate::radar::house_colors(h).0);
        green_text(&ui.grad6, Some(shade))
    };
    let widths = parts.iter().map(|(s, _)| text(None).width(s.as_bytes()));
    let (width, height) = (widths.sum::<i32>() + 12, text(None).line_height() + 8);
    let mut canvas = Canvas::new(width, height, (0, 0));
    canvas.fill(0, 0, width - 1, height - 1, crate::show::BLACK);
    let mut x = 6;
    for &(s, house) in parts {
        let text = text(house);
        canvas.print(&text, s.as_bytes(), x, 4);
        x += text.width(s.as_bytes());
    }
    canvas
}

/// CC_GREEN, the colour of dialog text.
const CC_GREEN: usize = 3;

/// The gradient font's colours for green text: drawn in its gradient, or
/// all in one medium or bright shade.
///
/// port: DIALOG.CPP Simple_Text_Print (_textfontpal, _textpalmedium,
/// _textpalbright)
const GREEN_GRADIENT: [u8; 16] = [0, 159, 0, 0, 0, 0, 0, 0, 0, 0, 0, 142, 143, 159, 41, 167];
pub(crate) const GREEN_MEDIUM: u8 = 41;
pub(crate) const GREEN_BRIGHT: u8 = 4;

/// The 6-point gradient font in green, without a shadow: in its gradient,
/// or flat in `shade`.
///
/// port: DIALOG.CPP Fancy_Text_Print (TPF_6PT_GRAD|TPF_USE_GRAD_PAL|
/// TPF_NOSHADOW, fore CC_GREEN, back TBLACK; with TPF_MEDIUM_COLOR or
/// TPF_BRIGHT_COLOR)
pub fn green_text(font: &Font, shade: Option<u8>) -> Text<'_> {
    debug_assert_eq!(CC_GREEN, 3);
    let mut colors = GREEN_GRADIENT;
    if let Some(shade) = shade {
        colors[4..].fill(shade);
        colors[1] = shade;
    }
    // TPF_NOSHADOW: colours 2 and 3 take the (see-through) background.
    colors[2] = 0;
    colors[3] = 0;
    Text {
        font,
        // 1, less 1 for the 6-point font and 1 for no shadow.
        xspace: -1,
        // Less 2 for no shadow.
        yspace: -2,
        colors,
    }
}

/// Box styles: the filling and edge colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxStyle {
    /// A green button pressed.
    GreenDown,
    /// A green button.
    GreenRaised,
    /// A dialog's frame.
    GreenBorder,
    /// A list or text box: black, edged in green.
    GreenBox,
}

/// Draws a box filled with the dialog texture, edged in its style's colours.
/// The texture's frame is 1 in the game's main loop, 0 in the menus
/// before it.
///
/// port: DIALOG.CPP Draw_Box (BOXSTYLE_GREEN_DOWN, _RAISED and _BORDER,
/// filled; `InMainLoop` picks the texture frame)
pub(crate) fn draw_box(
    canvas: &mut Canvas,
    art: &UiArt,
    (x, y, w, h): (i32, i32, i32, i32),
    style: BoxStyle,
    in_main_loop: bool,
) {
    let (w, h) = (w - 1, h - 1);
    if style == BoxStyle::GreenBox {
        canvas.fill(x, y, x + w, y + h, crate::show::BLACK);
        canvas.rect(x, y, x + w, y + h, 14);
        return;
    }
    canvas.texture_fill(x, y, w, h, &art.texture, u16::from(in_main_loop));
    let (shadow, highlight, corner) = match style {
        BoxStyle::GreenDown => (14, 12, 13),
        BoxStyle::GreenRaised => (12, 14, 13),
        BoxStyle::GreenBorder => {
            canvas.rect(x + 1, y + 1, x + w - 1, y + h - 1, 14);
            return;
        }
        BoxStyle::GreenBox => unreachable!(),
    };
    canvas.line(x, y + h, x + w, y + h, shadow);
    canvas.line(x + w, y, x + w, y + h, shadow);
    canvas.line(x, y, x + w, y, highlight);
    canvas.line(x, y, x, y + h, highlight);
    canvas.put(x, y + h, corner);
    canvas.put(x + w, y, corner);
}

/// Splits text into lines no wider than `max`, breaking at spaces, and
/// gives the widest line's width and the lines' total height.
///
/// port: DIALOG.CPP Format_Window_String
fn format_window_string(text: &Text, s: &[u8], max: i32) -> (Vec<u8>, i32, i32) {
    let mut out = s.to_vec();
    let (mut width, mut height) = (0, 0);
    let mut i = 0;
    let char_width = |c: u8| text.font.char_width(c) as i32 + text.xspace;
    while i < out.len() {
        let mut len = 0;
        height += text.line_height();
        while len < max && i < out.len() && out[i] != b'\r' {
            len += char_width(out[i]);
            i += 1;
        }
        if len >= max {
            while i > 0 && i < out.len() && out[i] != b' ' && out[i] != b'\r' {
                len -= char_width(out[i]);
                i -= 1;
            }
        }
        width = width.max(len);
        if i < out.len() {
            out[i] = b'\r';
            i += 1;
        }
    }
    (out, width, height)
}

/// A dialog's frame with the ornaments at its top corners, filled with the
/// texture (as in the game's main loop or not).
///
/// port: DIALOG.CPP Dialog_Box; GOPTIONS.CPP Draw_Caption (TXT_NONE:
/// OPTION_DIALOG's filigree)
pub fn dialog_box(
    canvas: &mut Canvas,
    art: &UiArt,
    (x, y, w, h): (i32, i32, i32, i32),
    in_main_loop: bool,
) {
    draw_box(
        canvas,
        art,
        (x, y, w, h),
        BoxStyle::GreenBorder,
        in_main_loop,
    );
    canvas.shape_centred(&art.options, 0, x + 12, y + 11);
    canvas.shape_centred(&art.options, 1, x + w - 14, y + 11);
}

/// The ornaments a dialog's caption brings (C++ `OptionControlType`): the
/// first of the two `OPTIONS.SHP` frames for its top corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ornament {
    /// Small dialog boxes (OPTION_DIALOG).
    Dialog = 0,
    /// The options and game controls (OPTION_CONTROLS).
    Controls = 2,
    /// Loading, saving and deleting games (OPTION_DELETE).
    Delete = 4,
    /// The visual controls (OPTION_VISUAL).
    Visual = 10,
    /// The sound controls (OPTION_SOUND).
    Sound = 16,
}

/// A dialog's frame, filled with the texture, with its caption's ornaments
/// at its top corners and the caption (if any) centred along its top,
/// underlined.
///
/// port: DIALOG.CPP Dialog_Box; GOPTIONS.CPP Draw_Caption
pub fn caption_box(
    canvas: &mut Canvas,
    art: &UiArt,
    (x, y, w, h): (i32, i32, i32, i32),
    caption: Option<&[u8]>,
    ornament: Ornament,
    in_main_loop: bool,
) {
    const FACTOR: i32 = 2;
    draw_box(
        canvas,
        art,
        (x, y, w, h),
        BoxStyle::GreenBorder,
        in_main_loop,
    );
    let frame = ornament as u16;
    canvas.shape_centred(&art.options, frame, x + 12, y + 11);
    canvas.shape_centred(&art.options, frame + 1, x + w - 14, y + 11);
    if let Some(caption) = caption {
        let text = green_text(&art.grad6, None);
        let length = text.width(caption);
        canvas.print(&text, caption, x + w / 2 - (length >> 1), y + 5 * FACTOR);
        let line = y + text.line_height() + 5 * FACTOR;
        canvas.line(
            x + w / 2 - length / 2,
            line,
            x + w / 2 + length / 2,
            line,
            CC_GREEN as u8,
        );
    }
}

/// A button with its label centred in green: raised, or pushed in; the
/// label bright when the button is lit (or pushed in).
///
/// port: TEXTBTN.CPP TextButtonClass::Draw_Me, Draw_Background, Draw_Text
/// (TPF_6PT_GRAD|TPF_USE_GRAD_PAL|TPF_NOSHADOW)
pub fn text_button(
    canvas: &mut Canvas,
    art: &UiArt,
    (x, y, w, h): (i32, i32, i32, i32),
    label: &[u8],
    lit: bool,
    pressed: bool,
    in_main_loop: bool,
) {
    let style = if pressed {
        BoxStyle::GreenDown
    } else {
        BoxStyle::GreenRaised
    };
    draw_box(canvas, art, (x, y, w, h), style, in_main_loop);
    let shade = if pressed || lit {
        GREEN_BRIGHT
    } else {
        GREEN_MEDIUM
    };
    let text = green_text(&art.grad6, Some(shade));
    let lx = x + (w >> 1) - 1 - (text.width(label) >> 1);
    canvas.print(&text, label, lx, y + 1);
}

/// A message box: its picture, and where its buttons are on it.
pub struct MessageBox {
    pub canvas: Canvas,
    /// Each button's x, y, width and height on the canvas.
    pub buttons: Vec<(i32, i32, i32, i32)>,
}

/// Draws a message box with up to three buttons, as `CCMessageBox::Process`
/// lays it out: centred on the screen, its caption (if any) underlined
/// along the top, the text near its top left, the buttons along its
/// bottom (the first at the left, the second at the right, a third in the
/// middle, as wide as its label). Of two or more buttons, `current` is lit
/// (a lone button never is), and `pressed` (if any) is drawn pushed in.
/// `in_main_loop` picks the texture (see [`dialog_box`]).
///
/// port: MSGBOX.CPP CCMessageBox::Process, GOPTIONS.CPP Draw_Caption
pub fn message_box(
    art: &UiArt,
    caption: Option<&[u8]>,
    message: &[u8],
    buttons: &[&[u8]],
    current: usize,
    pressed: Option<usize>,
    in_main_loop: bool,
) -> MessageBox {
    const FACTOR: i32 = 2;
    let text = green_text(&art.grad6, None);
    let mut bwidth = 0;
    let bheight = text.line_height() + 2 * FACTOR;
    // The third button doesn't count: it's as wide as its own label.
    for b in buttons.iter().take(2) {
        bwidth = bwidth.max((text.width(b) + 8 * FACTOR).max(30 * FACTOR));
    }
    let (message, width, height) = format_window_string(&text, message, 255 * FACTOR);
    let width = width.max(50 * FACTOR) + 40 * FACTOR;
    let height = height + if buttons.is_empty() { 30 } else { 60 } * FACTOR;
    let origin = ((SCREEN.0 - width) / 2, (SCREEN.1 - height) / 2);
    let mut canvas = Canvas::new(width, height, origin);

    // Dialog_Box, then Draw_Caption's ornaments (OPTION_DIALOG), then the text.
    dialog_box(&mut canvas, art, (0, 0, width, height), in_main_loop);
    if let Some(caption) = caption {
        // Centred along the top, underlined in CC_GREEN.
        let length = text.width(caption);
        canvas.print(&text, caption, width / 2 - (length >> 1), 5 * FACTOR);
        let y = text.line_height() + 5 * FACTOR;
        canvas.line(
            width / 2 - length / 2,
            y,
            width / 2 + length / 2,
            y,
            CC_GREEN as u8,
        );
    }
    canvas.print(&text, &message, 20 * FACTOR, 25 * FACTOR);

    // The buttons: TextButtonClass sized to the font, at the box's corners
    // (or centred, alone).
    let button_height = text.line_height() + 2;
    let y = height - (bheight + 5 * FACTOR);
    let mut rects = Vec::new();
    for (i, label) in buttons.iter().enumerate().take(3) {
        let (x, w) = match (buttons.len(), i) {
            (1, _) => ((width - bwidth) >> 1, bwidth),
            (_, 0) => (10 * FACTOR, bwidth),
            (_, 1) => (width - (bwidth + 10 * FACTOR), bwidth),
            _ => {
                let w = text.width(label) + 8;
                ((width - w) >> 1, w)
            }
        };
        let rect = (x, y, w, button_height);
        // CCMessageBox turns a button on only when there are two.
        let lit = buttons.len() > 1 && i == current;
        let down = pressed == Some(i);
        text_button(&mut canvas, art, rect, label, lit, down, in_main_loop);
        rects.push(rect);
    }
    MessageBox {
        canvas,
        buttons: rects,
    }
}
