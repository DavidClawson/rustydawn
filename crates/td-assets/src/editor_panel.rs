//! The map editor's panel, beside the map where the game has its sidebar:
//! buttons, what there is to put on the map (a group at a time, drawn as
//! it'll look there) or the pages for triggers, teams and the mission (see
//! [`crate::editor_form`]), and what's under the mouse. It's drawn as
//! the original draws its dialogs. Not in the original, of course.

use anyhow::Result;
use td_data::{
    BUILDINGS, BuildingType, INFANTRY, LandType, OVERLAYS, SMUDGES, TEMPLATE_CLEAR1, TEMPLATES,
    TERRAINS, TemplateType, UNITS,
};
use td_sim::house::House;
use td_sim::map::MapBounds;
use td_sim::mission::Mission;
use td_sim::trigger::WAYPT_COUNT;

use crate::editor::MapDoc;
use crate::editor_form::{Form, Topic};
use crate::editor_objects::{Kind, Settings, TIBERIUM, Thing, footprint};
use crate::editor_script::HOLDERS;
use crate::scenario_map::{CELL_PIXELS, Page, TheaterArt, render_view};
use crate::ui::{BoxStyle, Canvas, GREEN_BRIGHT, Text, UiArt, draw_box, green_text, text_button};

/// The panel's width, in pixels of the original's 640×400 screen: the
/// sidebar's.
pub const WIDTH: i32 = 160;

const MARGIN: i32 = 4;
const BUTTON_H: i32 = 16;
/// The buttons start here, under the map's name.
const BUTTONS_TOP: i32 = 17;
/// The room there is in the list: six cells, and a little.
const LIST_W: i32 = WIDTH - 2 * MARGIN - 4;
const STATUS_H: i32 = 52;
const GAP: i32 = 4;
const WHITE: u8 = 15;
const CELL: i32 = CELL_PIXELS as i32;

/// What there is to put on the map, in groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Ground,
    Shore,
    River,
    Cliffs,
    Roads,
    Trees,
    Overlays,
    Craters,
    Buildings,
    Village,
    Vehicles,
    Soldiers,
    Waypoints,
    Triggers,
    Teams,
    Mission,
}

impl Group {
    pub const ALL: [Group; 16] = [
        Group::Ground,
        Group::Shore,
        Group::River,
        Group::Cliffs,
        Group::Roads,
        Group::Trees,
        Group::Overlays,
        Group::Craters,
        Group::Buildings,
        Group::Village,
        Group::Vehicles,
        Group::Soldiers,
        Group::Waypoints,
        Group::Triggers,
        Group::Teams,
        Group::Mission,
    ];

    fn name(self) -> &'static str {
        match self {
            Group::Ground => "Ground",
            Group::Shore => "Water and Shore",
            Group::River => "Rivers and Bridges",
            Group::Cliffs => "Cliffs",
            Group::Roads => "Roads",
            Group::Trees => "Trees and Rocks",
            Group::Overlays => "Tiberium, Walls",
            Group::Craters => "Craters",
            Group::Buildings => "Base Buildings",
            Group::Village => "Village",
            Group::Vehicles => "Vehicles",
            Group::Soldiers => "Soldiers",
            Group::Waypoints => "Waypoints",
            Group::Triggers => "Triggers",
            Group::Teams => "Teams",
            Group::Mission => "Mission",
        }
    }

    /// The group a terrain piece is in, by the original's names: `SH`
    /// shores, `S` slopes, `RV` rivers, `D` (dirt) roads; `P` patches, `B`
    /// boulders and `BR` brush are ground.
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

    /// The kind of thing the group has, if not terrain pieces.
    pub fn kind(self) -> Option<Kind> {
        match self {
            Group::Ground | Group::Shore | Group::River | Group::Cliffs | Group::Roads => None,
            Group::Triggers | Group::Teams | Group::Mission => None,
            Group::Trees => Some(Kind::Terrain),
            Group::Overlays => Some(Kind::Overlay),
            Group::Craters => Some(Kind::Smudge),
            Group::Buildings | Group::Village => Some(Kind::Building),
            Group::Vehicles => Some(Kind::Vehicle),
            Group::Soldiers => Some(Kind::Soldier),
            Group::Waypoints => Some(Kind::Waypoint),
        }
    }

    /// The pages the group has instead of things to put down.
    pub fn topic(self) -> Option<Topic> {
        match self {
            Group::Triggers => Some(Topic::Triggers),
            Group::Teams => Some(Topic::Teams),
            Group::Mission => Some(Topic::Mission),
            _ => None,
        }
    }

    /// The group a brush is in, unless it's an eraser, which is in several.
    fn of_brush(brush: Brush) -> Option<Group> {
        Some(match brush {
            Brush::Terrain { template, .. } => Group::of(TemplateType::get(template)?),
            Brush::Thing(Kind::Building, name) if is_village(name) => Group::Village,
            Brush::Thing(kind, _) => Group::ALL.into_iter().find(|g| g.kind() == Some(kind))?,
            Brush::Waypoint(_) => Group::Waypoints,
            Brush::Remove(_) | Brush::Link => return None,
        })
    }

    /// The names of the group's things in this theater.
    fn names(self, art: &TheaterArt) -> Vec<&'static str> {
        match self {
            Group::Trees => TERRAINS
                .iter()
                .filter(|t| art.terrain(t.id).is_some())
                .map(|t| t.name)
                .collect(),
            // One Tiberium for its twelve looks. Concrete doesn't load, the
            // flag's spot is the game's own, and squashed soldiers don't
            // show.
            Group::Overlays => std::iter::once(TIBERIUM)
                .chain(
                    OVERLAYS
                        .iter()
                        .filter(|o| {
                            !o.is_tiberium
                                && !matches!(o.name, "CONC" | "FPLS" | "SQUISH")
                                && art.overlay(o.id).is_some()
                        })
                        .map(|o| o.name),
                )
                .collect(),
            // The game makes every crater it loads the first kind.
            Group::Craters => SMUDGES
                .iter()
                .filter(|s| !s.is_bib && (!s.is_crater || s.name == "CR1"))
                .map(|s| s.name)
                .collect(),
            Group::Buildings | Group::Village => BUILDINGS
                .iter()
                .filter(|b| {
                    !b.is_wall
                        && is_village(b.name) == (self == Group::Village)
                        && art
                            .object(td_sim::sprites::Art::Building(b.id))
                            .is_some_and(|s| s.frame_count() > 0)
                })
                .map(|b| b.name)
                .collect(),
            Group::Vehicles => UNITS.iter().map(|u| u.name).collect(),
            Group::Soldiers => INFANTRY.iter().map(|i| i.name).collect(),
            _ => Vec::new(),
        }
    }
}

/// A civilian building: `V01` to `V37`.
fn is_village(building: &str) -> bool {
    building.starts_with('V')
}

/// What's put on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brush {
    /// A whole terrain piece, or one cell of it.
    Terrain {
        template: u8,
        icon: Option<u8>,
    },
    /// A thing, by its type's name.
    Thing(Kind, &'static str),
    Waypoint(u8),
    /// Takes things of a kind off.
    Remove(Kind),
    /// Puts the open trigger on things, or sends the open team places.
    Link,
}

/// Clear ground.
pub const ERASER: Brush = Brush::Terrain {
    template: TEMPLATE_CLEAR1,
    icon: None,
};

/// The houses the panel offers, the orders, and how damaged.
pub(crate) const HOUSES: [(House, &str); 4] = [
    (House::Good, "GDI"),
    (House::Bad, "Nod"),
    (House::Neutral, "Neutral"),
    (House::Jp, "Special"),
];
const ORDERS: [Mission; 7] = [
    Mission::Guard,
    Mission::GuardArea,
    Mission::Hunt,
    Mission::Ambush,
    Mission::Sticky,
    Mission::Sleep,
    Mission::Harvest,
];
const STRENGTHS: [u16; 4] = [256, 192, 128, 64];
const FACINGS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

pub(crate) fn house_name(house: House) -> &'static str {
    HOUSES
        .iter()
        .find(|(h, _)| *h == house)
        .map_or(house.ini_name(), |(_, name)| name)
}

/// The next of a few choices; the first, after one that isn't among them.
fn next<T: PartialEq + Copy>(choices: &[T], now: T) -> T {
    let at = choices.iter().position(|&c| c == now);
    choices[at.map_or(0, |i| (i + 1) % choices.len())]
}

/// What a press on the panel asks for, beyond the panel's own state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Undo,
    Redo,
    Save,
    /// Try the map out in the game.
    Play,
    /// The settings changed: they're for the selected thing too.
    Settings,
}

/// Something in the list: where it's drawn, from the list's top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    brush: Brush,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// A group's list, drawn.
#[derive(Debug, Clone)]
struct List {
    /// What it was drawn for.
    group: Group,
    house: House,
    entries: Vec<Entry>,
    picture: Canvas,
}

/// The panel's state.
#[derive(Debug, Clone)]
pub struct Panel {
    pub group: Group,
    pub brush: Brush,
    /// For what's put on the map next, and for what's selected.
    pub settings: Settings,
    /// The thing selected on the map: its kind and key.
    pub selected: Option<(Kind, String)>,
    /// The list shows the groups to choose from.
    menu: bool,
    /// How far the list is scrolled down, in pixels.
    scroll: i32,
    list: Option<List>,
    /// The panel's height.
    pub height: i32,
    /// The map's name, for the top line.
    pub name: String,
    /// What was last done, or went wrong.
    pub message: String,
    /// The triggers', teams' and mission's pages.
    pub form: Form,
}

impl Panel {
    pub fn new(name: String) -> Self {
        Self {
            group: Group::Ground,
            brush: ERASER,
            settings: Settings::default(),
            selected: None,
            menu: false,
            scroll: 0,
            list: None,
            height: 400,
            name,
            message: String::new(),
            form: Form::default(),
        }
    }

    /// The list's box starts here, under the buttons, and goes down to the
    /// status lines.
    fn list_top(&self) -> i32 {
        let rows = match self.group.kind() {
            Some(kind) if kind.is_owned() => 5,
            _ => 3,
        };
        BUTTONS_TOP + rows * (BUTTON_H + 2)
    }

    fn list_height(&self) -> i32 {
        (self.height - self.list_top() - STATUS_H).max(CELL)
    }

    /// The group's list, drawn the first time it's asked for.
    fn list(&mut self, art: &TheaterArt) -> &List {
        let (group, house) = (self.group, self.settings.house);
        let fresh = self
            .list
            .as_ref()
            .is_some_and(|l| l.group == group && (l.house == house || group.kind().is_none()));
        if !fresh {
            let (entries, picture) = match group.kind() {
                None => terrain_list(art, group),
                Some(Kind::Waypoint) => (waypoint_list(), Canvas::new(0, 0, (0, 0))),
                Some(kind) => thing_list(art, kind, &group.names(art), house),
            };
            self.list = Some(List {
                group,
                house,
                entries,
                picture,
            });
        }
        self.list.as_ref().expect("just drawn")
    }

    /// Scrolls the list (down, if `by` is positive), as far as it goes.
    pub fn scroll(&mut self, art: &TheaterArt, ui: &UiArt, doc: &MapDoc, by: i32) {
        if self.group.topic().is_some() {
            if !self.menu {
                let size = (LIST_W, self.list_height() - 4);
                self.form.scroll(doc, ui, size, by);
            }
            return;
        }
        self.scroll_list(art, by);
    }

    fn scroll_list(&mut self, art: &TheaterArt, by: i32) {
        let entries = &self.list(art).entries;
        let bottom = entries.iter().map(|e| e.y + e.h).max().unwrap_or(0);
        let most = (bottom + 4 - self.list_height()).max(0);
        self.scroll = (self.scroll + by).clamp(0, most);
    }

    pub fn turn_to(&mut self, group: Group) {
        if group != self.group {
            self.group = group;
            self.scroll = 0;
            self.selected = None;
            self.brush = self.eraser();
            if let Some(topic) = group.topic() {
                self.form.turn_to(topic);
            }
        }
        self.menu = false;
    }

    /// The group's eraser.
    pub fn eraser(&self) -> Brush {
        match (self.group.topic(), self.group.kind()) {
            (Some(_), _) => Brush::Link,
            (None, Some(kind)) => Brush::Remove(kind),
            (None, None) => ERASER,
        }
    }

    /// Takes up the group's eraser.
    pub fn erase(&mut self) {
        self.take(self.eraser());
    }

    /// Takes up a brush, and shows its group.
    pub fn pick(&mut self, art: &TheaterArt, brush: Brush) {
        if let Some(group) = Group::of_brush(brush) {
            self.turn_to(group);
        }
        self.take(brush);
        let at = self
            .list(art)
            .entries
            .iter()
            .copied()
            .find(|e| same_entry(e.brush, brush));
        if let Some(e) = at
            && (e.y < self.scroll || e.y + e.h > self.scroll + self.list_height())
        {
            self.scroll = 0;
            self.scroll_list(art, e.y);
        }
    }

    /// Takes up a brush, with nothing selected.
    fn take(&mut self, brush: Brush) {
        self.brush = brush;
        self.selected = None;
        // A harvester harvests, and nothing else does.
        let harvests = self.settings.mission == Mission::Harvest;
        if brush == Brush::Thing(Kind::Vehicle, "HARV") {
            self.settings.mission = Mission::Harvest;
        } else if harvests {
            self.settings.mission = Mission::Guard;
        }
    }

    /// Selects a thing on the map. The brush and the settings become its
    /// own, for more like it.
    pub fn select(&mut self, art: &TheaterArt, thing: &Thing) {
        if let Some(brush) = brush_of(thing) {
            self.pick(art, brush);
        }
        if thing.kind.is_owned() {
            self.settings = thing.settings;
        }
        self.selected = Some((thing.kind, thing.key.clone()));
    }

    /// Turns what's put down next, and what's selected.
    pub fn turn(&mut self, by: i32) {
        let eighth = (i32::from(self.settings.dir) + 16) / 32 + by;
        self.settings.dir = (eighth.rem_euclid(8) * 32) as u8;
    }

    /// The buttons: what each does, where it is, its label, and whether
    /// it's lit.
    fn buttons(&self) -> Vec<(Button, Area, String, bool)> {
        let row = |n: i32| BUTTONS_TOP + n * (BUTTON_H + 2);
        let third = (WIDTH - 2 * MARGIN - 4) / 3;
        let half = (WIDTH - 2 * MARGIN - 2) / 2;
        let at = |col: i32, w: i32, r: i32| (MARGIN + col * (w + 2), row(r), w, BUTTON_H);
        let action = |a| Button::Action(a);
        let erasing = self.brush == self.eraser() && self.group.topic().is_none();
        let mut buttons = vec![
            (action(Action::Undo), at(0, third, 0), "Undo", false),
            (action(Action::Redo), at(1, third, 0), "Redo", false),
            (action(Action::Save), at(2, third, 0), "Save", false),
            (Button::Erase, at(0, half, 1), "Erase", erasing),
            (action(Action::Play), at(1, half, 1), "Play", false),
            (Button::Back, (MARGIN, row(2), 16, BUTTON_H), "<", false),
            (
                Button::Next,
                (WIDTH - MARGIN - 16, row(2), 16, BUTTON_H),
                ">",
                false,
            ),
            (
                Button::Menu,
                (MARGIN + 18, row(2), WIDTH - 2 * MARGIN - 36, BUTTON_H),
                self.group.name(),
                self.menu,
            ),
        ]
        .into_iter()
        .map(|(b, at, label, lit)| (b, at, label.to_string(), lit))
        .collect::<Vec<_>>();
        if self.group.kind().is_some_and(Kind::is_owned) {
            let s = self.settings;
            let house = house_name(s.house);
            let facing = FACINGS[(usize::from(s.dir) + 16) / 32 % 8];
            let health = u32::from(s.strength) * 100 / 256;
            buttons.extend([
                (Button::House, at(0, half, 3), house.to_string(), false),
                (
                    Button::Facing,
                    at(1, half, 3),
                    format!("Faces {facing}"),
                    false,
                ),
                (
                    Button::Strength,
                    at(0, half, 4),
                    format!("Health {health}"),
                    false,
                ),
            ]);
            if self.group.kind() != Some(Kind::Building) {
                buttons.push((
                    Button::Orders,
                    at(1, half, 4),
                    s.mission.name().to_string(),
                    false,
                ));
            }
        }
        buttons
    }

    /// A press on the pages' part of the panel, if that's where (x, y) is
    /// and they're shown. Returns whether the document changed, or what's
    /// wrong with what was typed.
    pub fn press_form(
        &mut self,
        doc: &mut MapDoc,
        ui: &UiArt,
        (x, y): (i32, i32),
    ) -> Option<Result<bool>> {
        let top = self.list_top();
        let inside = (top..top + self.list_height()).contains(&y);
        (inside && !self.menu && self.group.topic().is_some()).then(|| {
            self.form
                .press(doc, ui, LIST_W, (x - MARGIN - 2, y - top - 2))
        })
    }

    /// A press on the panel at (x, y). The left button takes a whole piece,
    /// the right (`one_cell`) the one cell of it pressed.
    pub fn press(&mut self, art: &TheaterArt, x: i32, y: i32, one_cell: bool) -> Option<Action> {
        let pressed = self
            .buttons()
            .into_iter()
            .find(|&(_, (bx, by, bw, bh), ..)| {
                (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
            });
        if let Some((button, ..)) = pressed {
            return self.button(button, if one_cell { -1 } else { 1 });
        }
        let top = self.list_top();
        if !(top..top + self.list_height()).contains(&y) {
            return None;
        }
        if self.menu {
            let at = (y - top - MENU_TOP) / MENU_ROW;
            if let Some(&group) = usize::try_from(at).ok().and_then(|i| Group::ALL.get(i)) {
                self.turn_to(group);
            }
            return None;
        }
        if self.group.topic().is_some() {
            return None;
        }
        let (x, y) = (x - MARGIN - 2, y - top - 2 + self.scroll);
        let entry = self
            .list(art)
            .entries
            .iter()
            .copied()
            .find(|e| (e.x..e.x + e.w).contains(&x) && (e.y..e.y + e.h).contains(&y))?;
        let mut brush = entry.brush;
        if let Brush::Terrain { template, icon } = &mut brush
            && one_cell
            && *template != TEMPLATE_CLEAR1
        {
            let cell = (y - entry.y) / CELL * (entry.w / CELL) + (x - entry.x) / CELL;
            *icon = Some(cell as u8);
        }
        self.take(brush);
        None
    }

    /// Does what a button does; the right mouse button (`by` is -1) turns
    /// the other way.
    fn button(&mut self, button: Button, by: i32) -> Option<Action> {
        let turn = |step: usize| {
            let at = Group::ALL.iter().position(|&g| g == self.group);
            Group::ALL[(at.unwrap_or(0) + step) % Group::ALL.len()]
        };
        match button {
            Button::Action(action) => return (by > 0).then_some(action),
            Button::Erase => self.take(self.eraser()),
            Button::Back => self.turn_to(turn(Group::ALL.len() - 1)),
            Button::Next => self.turn_to(turn(1)),
            Button::Menu => self.menu = !self.menu,
            Button::House => {
                self.settings.house = next(&HOUSES.map(|(h, _)| h), self.settings.house);
                return Some(Action::Settings);
            }
            Button::Facing => {
                self.turn(by);
                return Some(Action::Settings);
            }
            Button::Strength => {
                self.settings.strength = next(&STRENGTHS, self.settings.strength);
                return Some(Action::Settings);
            }
            Button::Orders => {
                self.settings.mission = next(&ORDERS, self.settings.mission);
                return Some(Action::Settings);
            }
        }
        None
    }

    /// Draws the panel, with its top-left at `left`. `hover` is the cell
    /// under the mouse, and the place in it.
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        left: i32,
        ui: &UiArt,
        art: &TheaterArt,
        doc: &MapDoc,
        hover: Option<((i32, i32), u8)>,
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
        for (_, rect, label, lit) in self.buttons() {
            text_button(&mut panel, ui, rect, label.as_bytes(), lit, lit, true);
        }
        self.draw_list(&mut panel, ui, art, doc);
        let mut y = self.list_top() + self.list_height() + 2;
        for line in [
            self.brush_line(),
            hover.map_or(String::new(), |((x, y), spot)| {
                let trigger = (self.group == Group::Triggers)
                    .then(|| trigger_line(doc, x, y, spot))
                    .flatten();
                trigger.unwrap_or_else(|| hover_line(doc, self.group.kind(), x, y, spot))
            }),
            self.message.clone(),
        ] {
            for part in wrap(&line, |s| text.width(s.as_bytes()) <= WIDTH - 2 * MARGIN) {
                panel.print(&text, part.as_bytes(), MARGIN, y);
                y += text.line_height();
            }
        }
        copy(&panel, canvas, (left, 0), false);
    }

    fn draw_list(&mut self, panel: &mut Canvas, ui: &UiArt, art: &TheaterArt, doc: &MapDoc) {
        let (top, h) = (self.list_top(), self.list_height());
        draw_box(
            panel,
            ui,
            (MARGIN, top, WIDTH - 2 * MARGIN, h),
            BoxStyle::GreenBox,
            true,
        );
        let text = green_text(&ui.grad6, None);
        let bright = green_text(&ui.grad6, Some(GREEN_BRIGHT));
        // Drawn apart, so that it's cut off at the box.
        let mut list = Canvas::new(LIST_W, h - 4, (0, 0));
        if self.menu {
            for (i, group) in Group::ALL.into_iter().enumerate() {
                let style = if group == self.group { &bright } else { &text };
                let y = MENU_TOP + i as i32 * MENU_ROW;
                list.print(style, group.name().as_bytes(), 4, y);
            }
        } else if self.group.topic().is_some() {
            self.form.draw(&mut list, doc, ui);
        } else {
            let (scroll, brush) = (self.scroll, self.brush);
            let List {
                entries, picture, ..
            } = self.list(art);
            copy(picture, &mut list, (0, -scroll), true);
            for e in entries {
                let y = e.y - scroll;
                if let Brush::Waypoint(n) = e.brush {
                    let set = doc.thing_with(Kind::Waypoint, &n.to_string()).is_some();
                    let style = if set { &bright } else { &text };
                    print_centred(&mut list, style, &waypoint_name(n), (e.x, y, e.w, e.h));
                }
                if same_entry(e.brush, brush) {
                    let (x, y, w, h) = match brush {
                        Brush::Terrain { icon: Some(i), .. } => {
                            let (i, across) = (i32::from(i), e.w / CELL);
                            (e.x + i % across * CELL, y + i / across * CELL, CELL, CELL)
                        }
                        _ => (e.x, y, e.w, e.h),
                    };
                    list.rect(x, y, x + w - 1, y + h - 1, WHITE);
                }
            }
        }
        copy(&list, panel, (MARGIN + 2, top + 2), true);
    }

    fn brush_line(&self) -> String {
        let what = self.brush_name();
        match self.selected {
            Some(_) => format!("{what} selected"),
            None => what,
        }
    }

    fn brush_name(&self) -> String {
        match self.brush {
            ERASER => "Clear ground".to_string(),
            Brush::Terrain { template, icon } => match (TemplateType::get(template), icon) {
                (Some(t), Some(icon)) => format!("{} cell {icon}", t.name),
                (Some(t), None) => format!("{} {}x{}", t.name, t.width, t.height),
                (None, _) => String::new(),
            },
            Brush::Thing(_, TIBERIUM) => "Tiberium".to_string(),
            Brush::Thing(_, name) => name.to_string(),
            Brush::Waypoint(n) => format!("Waypoint {}", waypoint_name(n)),
            Brush::Remove(_) => "Click on what to take off".to_string(),
            Brush::Link if self.form.is_typing() => "Enter when done".to_string(),
            Brush::Link => String::new(),
        }
    }
}

/// Left, top, width and height.
type Area = (i32, i32, i32, i32);

const MENU_TOP: i32 = 4;
const MENU_ROW: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Action(Action),
    Erase,
    Back,
    Next,
    /// The group's name, for the list of groups.
    Menu,
    House,
    Facing,
    Strength,
    Orders,
}

/// A list's entry is the brush's, or the brush is one cell of it.
fn same_entry(entry: Brush, brush: Brush) -> bool {
    match (entry, brush) {
        (Brush::Terrain { template: a, .. }, Brush::Terrain { template: b, .. }) => a == b,
        _ => entry == brush,
    }
}

/// The brush that puts down more of a thing.
pub fn brush_of(thing: &Thing) -> Option<Brush> {
    Some(match thing.kind {
        Kind::Waypoint => Brush::Waypoint(thing.name.parse().ok()?),
        Kind::Overlay
            if td_data::OverlayType::from_name(&thing.name).is_some_and(|o| o.is_tiberium) =>
        {
            Brush::Thing(Kind::Overlay, TIBERIUM)
        }
        kind => Brush::Thing(kind, kind.type_name(&thing.name)?),
    })
}

/// A waypoint's name: the last three have uses of their own.
pub fn waypoint_name(n: u8) -> String {
    match n {
        25 => "Flare".to_string(),
        26 => "Home".to_string(),
        27 => "Reinforce".to_string(),
        n => n.to_string(),
    }
}

/// Places boxes in rows as wide as fit.
struct Rows {
    x: i32,
    y: i32,
    row: i32,
    gap: i32,
}

impl Rows {
    fn new(gap: i32) -> Self {
        Self {
            x: 0,
            y: 0,
            row: 0,
            gap,
        }
    }

    fn put(&mut self, w: i32, h: i32) -> (i32, i32) {
        if self.x > 0 && self.x + w > LIST_W {
            self.x = 0;
            self.y += self.row + self.gap;
            self.row = 0;
        }
        let at = (self.x, self.y);
        self.x += w + self.gap;
        self.row = self.row.max(h);
        at
    }
}

/// The terrain pieces of a group that this theater has.
fn terrain_list(art: &TheaterArt, group: Group) -> (Vec<Entry>, Canvas) {
    let mut rows = Rows::new(GAP);
    let entries: Vec<Entry> = TEMPLATES
        .iter()
        .filter(|t| Group::of(t) == group && art.set(t.id).is_some())
        .map(|t| {
            let (w, h) = (i32::from(t.width) * CELL, i32::from(t.height) * CELL);
            let (x, y) = rows.put(w, h);
            let brush = Brush::Terrain {
                template: t.id,
                icon: None,
            };
            Entry { brush, x, y, w, h }
        })
        .collect();
    let mut picture = Canvas::new(LIST_W, rows.y + rows.row, (0, 0));
    for e in &entries {
        let Brush::Terrain { template, .. } = e.brush else {
            continue;
        };
        let across = e.w / CELL;
        for icon in 0..across * (e.h / CELL) {
            let at = (e.x + icon % across * CELL, e.y + icon / across * CELL);
            draw_icon(&mut picture, art, template, icon as u8, at);
        }
    }
    (entries, picture)
}

fn waypoint_list() -> Vec<Entry> {
    let mut rows = Rows::new(0);
    (0..WAYPT_COUNT as u8)
        .map(|n| {
            let w = if n < 25 { LIST_W / 5 } else { LIST_W / 2 };
            let (x, y) = rows.put(w, BUTTON_H);
            let brush = Brush::Waypoint(n);
            let h = BUTTON_H;
            Entry { brush, x, y, w, h }
        })
        .collect()
}

/// The size of a thing's box in the list, in cells, and which of the cells
/// it's put at.
fn list_box(art: &TheaterArt, kind: Kind, name: &str) -> ((i32, i32), (i32, i32)) {
    match kind {
        Kind::Building => {
            let (w, h) = BuildingType::from_name(name).map_or((1, 1), |t| {
                (
                    i32::from(t.width),
                    i32::from(t.height) + i32::from(t.is_bibbed),
                )
            });
            ((w, h), (0, 0))
        }
        // As big as its picture.
        Kind::Terrain => {
            let shape = td_data::TerrainType::from_name(name).and_then(|t| art.terrain(t.id));
            let cells = |p: u16| (i32::from(p) + CELL - 1) / CELL;
            let size = shape.map_or((1, 1), |s| (cells(s.width()), cells(s.height())));
            (size, (0, 0))
        }
        // It grows thicker among its own.
        Kind::Overlay if name == TIBERIUM => ((3, 2), (0, 0)),
        _ => ((1, 1), (0, 0)),
    }
}

/// A kind's things laid out on a little map of their own, drawn as the game
/// draws it.
fn thing_list(
    art: &TheaterArt,
    kind: Kind,
    names: &[&'static str],
    house: House,
) -> (Vec<Entry>, Canvas) {
    let mut doc = blank_map(art);
    let settings = Settings {
        house,
        ..Settings::default()
    };
    // A vehicle's picture is up to two cells across, centred on its cell:
    // its box is that, so half a cell over.
    let wide = kind == Kind::Vehicle;
    let origin = if wide { CELL / 2 } else { 0 };
    let mut rows = Rows::new(0);
    let mut entries = Vec::new();
    for &name in names {
        let ((w, h), put) = if wide {
            ((2, 2), (1, 1))
        } else {
            list_box(art, kind, name)
        };
        // (As many as the map has room for, which is more than there are.)
        let (x, y) = rows.put(w * CELL, h * CELL);
        // One down, as overlays can't be in the top row.
        let at = (x / CELL + put.0, y / CELL + put.1 + 1);
        let fill = if kind == Kind::Overlay {
            (w, h)
        } else {
            (1, 1)
        };
        for (dx, dy) in (0..fill.1).flat_map(|dy| (0..fill.0).map(move |dx| (dx, dy))) {
            if let Err(e) = doc.place(kind, name, (at.0 + dx, at.1 + dy), 0, &settings) {
                debug_assert!(false, "{name}: {e:#}");
            }
        }
        entries.push(Entry {
            brush: Brush::Thing(kind, name),
            x,
            y,
            w: w * CELL,
            h: h * CELL,
        });
    }
    let height = rows.y + rows.row;
    let mut picture = Canvas::new(LIST_W, height, (0, 0));
    if let Ok(world) = doc.view("LIST", art, 1) {
        let page = render_view(&world, art, None);
        // Six cells: the last few pixels of the box are left black.
        for y in 0..height {
            for x in 0..6 * CELL {
                picture.put(x, y, pixel(&page, x + origin, y + origin + CELL));
            }
        }
    }
    (entries, picture)
}

/// An empty map in the art's theater.
fn blank_map(art: &TheaterArt) -> MapDoc {
    let bounds = MapBounds {
        x: 0,
        y: 0,
        width: 64,
        height: 64,
    };
    MapDoc::new(art.theater, bounds)
}

fn pixel(page: &Page, x: i32, y: i32) -> u8 {
    let (w, h) = (page.width as i32, page.height as i32);
    if (0..w).contains(&x) && (0..h).contains(&y) {
        page.pixels[(y * w + x) as usize]
    } else {
        0
    }
}

/// Copies a canvas onto another; with `see_through`, without its colour 0.
fn copy(from: &Canvas, to: &mut Canvas, (x, y): (i32, i32), see_through: bool) {
    for row in (-y).max(0)..from.height.min(to.height - y) {
        for col in 0..from.width {
            let p = from.pixels[(row * from.width + col) as usize];
            if p != 0 || !see_through {
                to.put(x + col, y + row, p);
            }
        }
    }
}

fn print_centred(canvas: &mut Canvas, text: &Text, s: &str, (x, y, w, h): (i32, i32, i32, i32)) {
    let x = x + (w - text.width(s.as_bytes())) / 2;
    canvas.print(text, s.as_bytes(), x, y + (h - text.line_height()) / 2);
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

/// A picture to show under the mouse: where it goes from the cell's corner,
/// its size, in pixels, and its colours.
pub struct Preview {
    pub at: (i32, i32),
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

/// What the brush would put down, as a picture.
pub fn preview(art: &TheaterArt, brush: Brush, spot: u8, settings: &Settings) -> Option<Preview> {
    match brush {
        Brush::Terrain { template, icon } => terrain_preview(art, template, icon),
        Brush::Thing(kind, name) => thing_preview(art, kind, name, spot, settings),
        Brush::Waypoint(_) | Brush::Remove(_) | Brush::Link => None,
    }
}

fn terrain_preview(art: &TheaterArt, template: u8, icon: Option<u8>) -> Option<Preview> {
    let t = TemplateType::get(template)?;
    let (across, down) = match icon {
        Some(_) => (1, 1),
        None => (i32::from(t.width), i32::from(t.height)),
    };
    let mut canvas = Canvas::new(across * CELL, down * CELL, (0, 0));
    for i in 0..across * down {
        let icon = icon.unwrap_or(i as u8);
        let at = (i % across * CELL, i / across * CELL);
        draw_icon(&mut canvas, art, t.id, icon, at);
    }
    Some(Preview {
        at: (0, 0),
        size: (canvas.width as u32, canvas.height as u32),
        rgba: art.palette.to_rgba(&canvas.pixels, true),
    })
}

/// A thing on an empty map, and what of the picture it changes.
fn thing_preview(
    art: &TheaterArt,
    kind: Kind,
    name: &str,
    spot: u8,
    settings: &Settings,
) -> Option<Preview> {
    const AT: i32 = 4;
    const SIZE: i32 = 12 * CELL;
    let mut doc = blank_map(art);
    let before = render_view(&doc.view("EMPTY", art, 1).ok()?, art, None);
    doc.place(kind, name, (AT, AT), spot, settings).ok()?;
    let after = render_view(&doc.view("ONE", art, 1).ok()?, art, None);
    let changed = |x: i32, y: i32| pixel(&before, x, y) != pixel(&after, x, y);
    let points: Vec<(i32, i32)> = (0..SIZE)
        .flat_map(|y| (0..SIZE).map(move |x| (x, y)))
        .filter(|&(x, y)| changed(x, y))
        .collect();
    let (x0, x1) = (
        points.iter().map(|p| p.0).min()?,
        points.iter().map(|p| p.0).max()?,
    );
    let (y0, y1) = (
        points.iter().map(|p| p.1).min()?,
        points.iter().map(|p| p.1).max()?,
    );
    let rgba = (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            if changed(x, y) {
                let [r, g, b] = art.palette.rgb8(pixel(&after, x, y));
                [r, g, b, 255]
            } else {
                [0; 4]
            }
        })
        .collect();
    Some(Preview {
        at: (x0 - AT * CELL, y0 - AT * CELL),
        size: ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32),
        rgba,
    })
}

/// A waypoint's label, as a picture: its size and its colours.
pub fn label_rgba(ui: &UiArt, art: &TheaterArt, label: &str) -> (u32, u32, Vec<u8>) {
    let text = green_text(&ui.grad6, Some(GREEN_BRIGHT));
    let (w, h) = (text.width(label.as_bytes()) + 6, text.line_height() + 4);
    let mut canvas = Canvas::new(w, h, (0, 0));
    canvas.rect(0, 0, w - 1, h - 1, GREEN_BRIGHT);
    print_centred(&mut canvas, &text, label, (0, 0, w, h));
    let rgba = art.palette.to_rgba(&canvas.pixels, false);
    (w as u32, h as u32, rgba)
}

/// The cells the brush would cover, for an outline around them: steps from
/// the mouse's cell to the first, and how many.
pub fn brush_cells(brush: Brush) -> ((i32, i32), (i32, i32)) {
    match brush {
        Brush::Terrain {
            template,
            icon: None,
        } => {
            let size = TemplateType::get(template)
                .map_or((1, 1), |t| (i32::from(t.width), i32::from(t.height)));
            ((0, 0), size)
        }
        Brush::Thing(kind, name) => thing_cells(kind, name),
        _ => ((0, 0), (1, 1)),
    }
}

/// The box around the cells a thing stands on.
pub fn thing_cells(kind: Kind, name: &str) -> ((i32, i32), (i32, i32)) {
    let cells = footprint(kind, name, false);
    let range = |axis: fn(&(i32, i32)) -> i32| {
        let lo = cells.iter().map(axis).min().unwrap_or(0);
        let hi = cells.iter().map(axis).max().unwrap_or(0);
        (lo, hi - lo + 1)
    };
    let ((x, w), (y, h)) = (range(|c| c.0), range(|c| c.1));
    ((x, y), (w, h))
}

/// What's at a cell, for the status lines: the kind of thing being put
/// down, if there's one, or else the ground.
fn hover_line(doc: &MapDoc, kind: Option<Kind>, x: i32, y: i32, spot: u8) -> String {
    if let Some(t) = kind.and_then(|k| doc.thing_at(k, x, y, spot)) {
        return if t.kind.is_owned() {
            format!("{x},{y}: {} {}", t.settings.house.ini_name(), t.name)
        } else if let Some(Brush::Waypoint(n)) = brush_of(&t) {
            format!("{x},{y}: waypoint {}", waypoint_name(n))
        } else {
            format!("{x},{y}: {}", t.name)
        };
    }
    let Some([ttype, icon]) = doc.ground(x, y) else {
        return String::new();
    };
    match TemplateType::get(ttype) {
        Some(t) => format!("{x},{y}: {} {icon}, {}", t.name, land_name(doc.land(x, y))),
        None => format!("{x},{y}: clear"),
    }
}

/// The trigger at a cell: a thing's there, or the cell's.
fn trigger_line(doc: &MapDoc, x: i32, y: i32, spot: u8) -> Option<String> {
    let on_thing = HOLDERS.into_iter().find_map(|k| {
        let t = doc.thing_at(k, x, y, spot)?;
        Some(format!("{}: {}", t.name, doc.trigger_on(k, &t.key)?))
    });
    on_thing.or_else(|| Some(format!("{x},{y}: {}", doc.cell_trigger(x, y)?)))
}

fn land_name(land: LandType) -> String {
    format!("{land:?}").to_lowercase()
}

/// Splits a line at its spaces into parts that fit.
pub(crate) fn wrap(line: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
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
        for group in Group::ALL {
            let mut panel = Panel::new("T".to_string());
            panel.turn_to(group);
            let all = panel.buttons();
            for (i, &(_, (x, y, w, h), ..)) in all.iter().enumerate() {
                assert!(x >= 0 && x + w <= WIDTH && y + h <= panel.list_top());
                for &(_, (x2, y2, w2, h2), ..) in &all[i + 1..] {
                    assert!(x + w <= x2 || x2 + w2 <= x || y + h <= y2 || y2 + h2 <= y);
                }
            }
        }
    }

    #[test]
    fn settings_go_around() {
        let mut panel = Panel::new("T".to_string());
        panel.turn_to(Group::Vehicles);
        for name in ["Nod", "Neutral", "Special", "GDI"] {
            assert_eq!(panel.button(Button::House, 1), Some(Action::Settings));
            assert!(panel.buttons().iter().any(|b| b.2 == name), "{name}");
        }
        panel.turn(-1);
        assert_eq!(panel.settings.dir, 224);
        panel.turn(1);
        assert_eq!(panel.settings.dir, 0);
        panel.take(Brush::Thing(Kind::Vehicle, "HARV"));
        assert_eq!(panel.settings.mission, Mission::Harvest);
        panel.take(Brush::Thing(Kind::Vehicle, "MTNK"));
        assert_eq!(panel.settings.mission, Mission::Guard);
    }

    #[test]
    fn a_box_goes_around_what_a_thing_stands_on() {
        assert_eq!(thing_cells(Kind::Building, "FACT"), ((0, 0), (3, 2)));
        // A tree stands below its top-left cell.
        assert_eq!(thing_cells(Kind::Terrain, "T01"), ((0, 1), (1, 1)));
        assert_eq!(thing_cells(Kind::Vehicle, "MTNK"), ((0, 0), (1, 1)));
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
