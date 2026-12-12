//! The map editor's panel, beside the map where the game has its sidebar:
//! buttons, the terrain pieces to choose from (a group at a time, drawn as
//! they'll look on the ground), and what's under the mouse. It's drawn as
//! the original draws its dialogs. Not in the original, of course.

use td_data::{LandType, TEMPLATE_CLEAR1, TEMPLATES, TemplateType};

use crate::editor::MapDoc;
use crate::scenario_map::{CELL_PIXELS, TheaterArt};
use crate::ui::{BoxStyle, Canvas, GREEN_BRIGHT, UiArt, draw_box, green_text, text_button};

/// The panel's width, in pixels of the original's 640×400 screen: the
/// sidebar's.
pub const WIDTH: i32 = 160;

const MARGIN: i32 = 4;
const BUTTON_H: i32 = 16;
/// The buttons start here, under the map's name.
const BUTTONS_TOP: i32 = 17;
/// The list's box: from here down to the status lines.
const LIST_TOP: i32 = BUTTONS_TOP + 3 * (BUTTON_H + 2);
const STATUS_H: i32 = 52;
const GAP: i32 = 4;
const WHITE: u8 = 15;
const CELL: i32 = CELL_PIXELS as i32;

/// The terrain pieces' groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Ground,
    Shore,
    River,
    Cliffs,
    Roads,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Ground,
        Group::Shore,
        Group::River,
        Group::Cliffs,
        Group::Roads,
    ];

    fn name(self) -> &'static str {
        match self {
            Group::Ground => "Ground",
            Group::Shore => "Water and Shore",
            Group::River => "Rivers and Bridges",
            Group::Cliffs => "Cliffs",
            Group::Roads => "Roads",
        }
    }

    /// The group a piece is in, by the original's names: `SH` shores, `S`
    /// slopes, `RV` rivers, `D` (dirt) roads; `P` patches, `B` boulders and
    /// `BR` brush are ground.
    pub fn of(template: &TemplateType) -> Group {
        let name = template.name;
        let starts = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
        if starts(&["SH", "W"]) {
            Group::Shore
        } else if starts(&["RV", "FORD", "FALLS", "BRIDGE"]) {
            Group::River
        } else if starts(&["S"]) {
            Group::Cliffs
        } else if starts(&["D"]) {
            Group::Roads
        } else {
            Group::Ground
        }
    }
}

/// What's painted with: a whole terrain piece, or one cell of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Brush {
    pub template: u8,
    pub icon: Option<u8>,
}

/// Clear ground.
pub const ERASER: Brush = Brush {
    template: TEMPLATE_CLEAR1,
    icon: None,
};

/// What a press on the panel asks for, beyond the panel's own state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Undo,
    Redo,
    Save,
    /// Try the map out in the game.
    Play,
}

/// A piece in the list: where it's drawn, from the list's top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    template: u8,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// The panel's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    pub group: Group,
    pub brush: Brush,
    /// How far the list is scrolled down, in pixels.
    scroll: i32,
    /// The panel's height.
    pub height: i32,
    /// The map's name, for the top line.
    pub name: String,
    /// What was last done, or went wrong.
    pub message: String,
}

impl Panel {
    pub fn new(name: String) -> Self {
        Self {
            group: Group::Ground,
            brush: ERASER,
            scroll: 0,
            height: 400,
            name,
            message: String::new(),
        }
    }

    fn list_height(&self) -> i32 {
        (self.height - LIST_TOP - STATUS_H).max(CELL)
    }

    /// The group's pieces that this theater has, in rows as wide as fit.
    fn entries(&self, art: &TheaterArt) -> Vec<Entry> {
        let room = WIDTH - 2 * MARGIN - 4;
        let (mut x, mut y, mut row) = (0, 0, 0);
        let mut out = Vec::new();
        for t in &TEMPLATES {
            if Group::of(t) != self.group || art.set(t.id).is_none() {
                continue;
            }
            let (w, h) = (i32::from(t.width) * CELL, i32::from(t.height) * CELL);
            if x > 0 && x + w > room {
                x = 0;
                y += row + GAP;
                row = 0;
            }
            out.push(Entry {
                template: t.id,
                x,
                y,
                w,
                h,
            });
            x += w + GAP;
            row = row.max(h);
        }
        out
    }

    /// Scrolls the list (down, if `by` is positive), as far as it goes.
    pub fn scroll(&mut self, art: &TheaterArt, by: i32) {
        let bottom = self
            .entries(art)
            .iter()
            .map(|e| e.y + e.h)
            .max()
            .unwrap_or(0);
        let most = (bottom + 4 - self.list_height()).max(0);
        self.scroll = (self.scroll + by).clamp(0, most);
    }

    fn turn_to(&mut self, group: Group) {
        self.group = group;
        self.scroll = 0;
    }

    /// Takes up a brush, and shows its group.
    pub fn pick(&mut self, art: &TheaterArt, brush: Brush) {
        self.brush = brush;
        let Some(template) = TemplateType::get(brush.template) else {
            return;
        };
        if Group::of(template) != self.group {
            self.turn_to(Group::of(template));
        }
        let at = self
            .entries(art)
            .into_iter()
            .find(|e| e.template == brush.template);
        if let Some(e) = at
            && (e.y < self.scroll || e.y + e.h > self.scroll + self.list_height())
        {
            self.scroll = 0;
            self.scroll(art, e.y);
        }
    }

    /// A press on the panel at (x, y). The left button takes a whole piece,
    /// the right (`one_cell`) the one cell of it pressed.
    pub fn press(&mut self, art: &TheaterArt, x: i32, y: i32, one_cell: bool) -> Option<Action> {
        for (button, (bx, by, bw, bh)) in buttons() {
            if (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y) {
                let turn = |step: usize| {
                    let at = Group::ALL.iter().position(|&g| g == self.group);
                    Group::ALL[(at.unwrap_or(0) + step) % Group::ALL.len()]
                };
                match button {
                    Button::Action(action, _) => return Some(action),
                    Button::Erase => self.brush = ERASER,
                    Button::Back => self.turn_to(turn(Group::ALL.len() - 1)),
                    Button::Next => self.turn_to(turn(1)),
                }
                return None;
            }
        }
        if !(LIST_TOP..LIST_TOP + self.list_height()).contains(&y) {
            return None;
        }
        let (x, y) = (x - MARGIN - 2, y - LIST_TOP - 2 + self.scroll);
        let entry = self
            .entries(art)
            .into_iter()
            .find(|e| (e.x..e.x + e.w).contains(&x) && (e.y..e.y + e.h).contains(&y))?;
        let icon = ((y - entry.y) / CELL * (entry.w / CELL) + (x - entry.x) / CELL) as u8;
        self.brush = Brush {
            template: entry.template,
            icon: (one_cell && entry.template != TEMPLATE_CLEAR1).then_some(icon),
        };
        None
    }

    /// Draws the panel, with its top-left at `left`. `hover` is the cell
    /// under the mouse.
    pub fn draw(
        &self,
        canvas: &mut Canvas,
        left: i32,
        ui: &UiArt,
        art: &TheaterArt,
        doc: &MapDoc,
        hover: Option<(i32, i32)>,
    ) {
        let mut panel = Canvas::new(WIDTH, self.height, (0, 0));
        draw_box(
            &mut panel,
            ui,
            (0, 0, WIDTH, self.height),
            BoxStyle::GreenRaised,
            true,
        );
        let text = green_text(&ui.grad6, None);
        let bright = green_text(&ui.grad6, Some(GREEN_BRIGHT));
        let changed = if doc.is_changed() { "*" } else { "" };
        panel.print(
            &bright,
            format!("{}{changed}", self.name).as_bytes(),
            MARGIN,
            2,
        );
        for (button, rect) in buttons() {
            let (label, lit) = match button {
                Button::Action(_, label) => (label, false),
                Button::Erase => ("Erase", self.brush == ERASER),
                Button::Back => ("<", false),
                Button::Next => (">", false),
            };
            text_button(&mut panel, ui, rect, label.as_bytes(), lit, lit, true);
        }
        let name = self.group.name().as_bytes();
        panel.print(
            &text,
            name,
            (WIDTH - text.width(name)) / 2,
            LIST_TOP - BUTTON_H - 1,
        );
        self.draw_list(&mut panel, ui, art);
        let mut y = LIST_TOP + self.list_height() + 2;
        for line in [
            self.brush_line(),
            hover.map_or(String::new(), |(x, y)| ground_line(doc, x, y)),
            self.message.clone(),
        ] {
            for part in wrap(&line, |s| text.width(s.as_bytes()) <= WIDTH - 2 * MARGIN) {
                panel.print(&text, part.as_bytes(), MARGIN, y);
                y += text.line_height();
            }
        }
        for row in 0..panel.height {
            for col in 0..panel.width {
                let p = panel.pixels[(row * panel.width + col) as usize];
                canvas.put(left + col, row, p);
            }
        }
    }

    fn draw_list(&self, panel: &mut Canvas, ui: &UiArt, art: &TheaterArt) {
        let (w, h) = (WIDTH - 2 * MARGIN, self.list_height());
        draw_box(
            panel,
            ui,
            (MARGIN, LIST_TOP, w, h),
            BoxStyle::GreenBox,
            true,
        );
        // Drawn apart, so that it's cut off at the box.
        let mut list = Canvas::new(w - 4, h - 4, (0, 0));
        for e in self.entries(art) {
            let y = e.y - self.scroll;
            if y >= list.height || y + e.h <= 0 {
                continue;
            }
            let across = e.w / CELL;
            for icon in 0..across * (e.h / CELL) {
                let at = (e.x + icon % across * CELL, y + icon / across * CELL);
                draw_icon(&mut list, art, e.template, icon as u8, at);
            }
            if self.brush.template == e.template {
                let (x, y, w, h) = match self.brush.icon.map(i32::from) {
                    Some(i) => (e.x + i % across * CELL, y + i / across * CELL, CELL, CELL),
                    None => (e.x, y, e.w, e.h),
                };
                list.rect(x, y, x + w - 1, y + h - 1, WHITE);
            }
        }
        for row in 0..list.height {
            for col in 0..list.width {
                let p = list.pixels[(row * list.width + col) as usize];
                if p != 0 {
                    panel.put(MARGIN + 2 + col, LIST_TOP + 2 + row, p);
                }
            }
        }
    }

    fn brush_line(&self) -> String {
        if self.brush == ERASER {
            return "Clear ground".to_string();
        }
        let Some(t) = TemplateType::get(self.brush.template) else {
            return String::new();
        };
        match self.brush.icon {
            Some(icon) => format!("{} cell {icon}", t.name),
            None => format!("{} {}x{}", t.name, t.width, t.height),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Action(Action, &'static str),
    Erase,
    Back,
    Next,
}

/// The buttons and where they are: x, y, width and height.
fn buttons() -> [(Button, (i32, i32, i32, i32)); 7] {
    let row = |n: i32| BUTTONS_TOP + n * (BUTTON_H + 2);
    let third = (WIDTH - 2 * MARGIN - 4) / 3;
    let half = (WIDTH - 2 * MARGIN - 2) / 2;
    let at = |col: i32, w: i32, r: i32| (MARGIN + col * (w + 2), row(r), w, BUTTON_H);
    [
        (Button::Action(Action::Undo, "Undo"), at(0, third, 0)),
        (Button::Action(Action::Redo, "Redo"), at(1, third, 0)),
        (Button::Action(Action::Save, "Save"), at(2, third, 0)),
        (Button::Erase, at(0, half, 1)),
        (Button::Action(Action::Play, "Play"), at(1, half, 1)),
        (Button::Back, (MARGIN, row(2), 16, BUTTON_H)),
        (Button::Next, (WIDTH - MARGIN - 16, row(2), 16, BUTTON_H)),
    ]
}

/// One cell of a terrain piece, its gaps see-through.
fn draw_icon(canvas: &mut Canvas, art: &TheaterArt, template: u8, icon: u8, (x, y): (i32, i32)) {
    let Some(stamp) = art.set(template).and_then(|set| set.stamp(icon)) else {
        return;
    };
    for (i, &p) in stamp.pixels.iter().enumerate() {
        if p != 0 {
            let i = i as i32;
            canvas.put(x + i % CELL, y + i / CELL, p);
        }
    }
}

/// A terrain piece, or one cell of it, as a picture: its size in pixels and
/// its colours, for showing it under the mouse.
pub fn brush_rgba(art: &TheaterArt, brush: Brush) -> Option<(u32, u32, Vec<u8>)> {
    let t = TemplateType::get(brush.template)?;
    let (across, down) = match brush.icon {
        Some(_) => (1, 1),
        None => (i32::from(t.width), i32::from(t.height)),
    };
    let mut canvas = Canvas::new(across * CELL, down * CELL, (0, 0));
    for i in 0..across * down {
        let icon = brush.icon.unwrap_or(i as u8);
        draw_icon(
            &mut canvas,
            art,
            t.id,
            icon,
            (i % across * CELL, i / across * CELL),
        );
    }
    Some((
        canvas.width as u32,
        canvas.height as u32,
        art.palette.to_rgba(&canvas.pixels, true),
    ))
}

/// What a cell is, for the status lines.
fn ground_line(doc: &MapDoc, x: i32, y: i32) -> String {
    let Some([ttype, icon]) = doc.ground(x, y) else {
        return String::new();
    };
    match TemplateType::get(ttype) {
        Some(t) => {
            let land = if t.alt_icons.contains(&icon) {
                t.alt_land
            } else {
                t.land
            };
            format!("{x},{y}: {} {icon}, {}", t.name, land_name(land))
        }
        None => format!("{x},{y}: clear"),
    }
}

fn land_name(land: LandType) -> String {
    format!("{land:?}").to_lowercase()
}

/// Splits a line at its spaces into parts that fit.
fn wrap(line: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for word in line.split_whitespace() {
        if let Some(last) = parts.last_mut() {
            let longer = format!("{last} {word}");
            if fits(&longer) {
                *last = longer;
                continue;
            }
        }
        parts.push(word.to_string());
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_is_in_its_group() {
        let group = |name| Group::of(TemplateType::from_name(name).unwrap());
        assert_eq!(group("CLEAR1"), Group::Ground);
        assert_eq!(group("BR1"), Group::Ground);
        assert_eq!(group("BRIDGE1"), Group::River);
        assert_eq!(group("S01"), Group::Cliffs);
        assert_eq!(group("SH1"), Group::Shore);
        assert_eq!(group("W2"), Group::Shore);
        assert_eq!(group("D01"), Group::Roads);
        assert_eq!(group("FALLS1"), Group::River);
    }

    #[test]
    fn buttons_are_on_the_panel_and_apart() {
        let all = buttons();
        for (i, &(_, (x, y, w, h))) in all.iter().enumerate() {
            assert!(x >= 0 && x + w <= WIDTH && y + h <= LIST_TOP);
            for &(_, (x2, y2, w2, h2)) in &all[i + 1..] {
                assert!(x + w <= x2 || x2 + w2 <= x || y + h <= y2 || y2 + h2 <= y);
            }
        }
    }

    #[test]
    fn lines_wrap_at_spaces() {
        assert_eq!(
            wrap("one two three", |s| s.len() <= 7),
            ["one two", "three"]
        );
        assert!(wrap("", |_| true).is_empty());
    }
}
