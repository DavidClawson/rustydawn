//! The map editor's pages for what makes a map a mission: its triggers, its
//! teams, and the mission's own settings. Each page is rows of text in the
//! panel's list; what can be changed is bright, and a click on it opens a
//! list to choose from, or takes typing.
//!
//! What the pages change is the document (see `editor_script`); this only
//! keeps which page is open and what's being typed.

use anyhow::{Context, Result, ensure};
use td_data::{AIRCRAFT, BUILDINGS, BuildingType, INFANTRY, UNITS};
use td_formats::atoi;
use td_sim::fog::MAP_RULES;
use td_sim::house::House;
use td_sim::team::{MAX_TEAM_CLASSCOUNT, MemberType, TeamMission, TeamMissionStep, TeamType};
use td_sim::trigger::{
    Action, Event, PERSISTANT, SEMIPERSISTANT, TriggerLine, VOLATILE, WAYPT_COUNT,
};

use crate::editor::MapDoc;
use crate::editor_panel::{HOUSES, house_name, waypoint_name, wrap};
use crate::editor_script::Preset;
use crate::ui::{Canvas, GREEN_BRIGHT, Text, UiArt, green_text};

/// What a set of pages is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Triggers,
    Teams,
    Mission,
}

/// Which page is open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    /// All the triggers or teams.
    List,
    /// One of them, by name (the mission's has none).
    Open(String),
    /// The choices for something on that page.
    Choose(String, Field),
}

/// Something on a page that can be clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    /// Back to the page before.
    Back,
    Open(String),
    New,
    Delete,
    Pick(Box<Choice>),
    Name,
    Side,
    // A trigger's.
    Event,
    Data,
    Action,
    Team,
    Keep,
    // A team's: its kinds of member and its orders by their place.
    Count(usize),
    Member(usize),
    Order(usize),
    Argument(usize),
    Most,
    Priority,
    Flag(Flag),
    // The mission's.
    Title,
    Player,
    Level,
    Money(House),
    Edge(House),
    /// An option the map always has, by its word.
    Rule(&'static str),
    Briefing,
}

/// A team's yes-or-no settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flag {
    Autocreate,
    RoundAbout,
    Suicide,
    Reinforcable,
    Prebuilt,
}

impl Flag {
    const ALL: [(Flag, &'static str); 5] = [
        (Flag::Autocreate, "Waits for alarm"),
        (Flag::RoundAbout, "Avoids danger"),
        (Flag::Suicide, "To the death"),
        (Flag::Reinforcable, "Is topped up"),
        (Flag::Prebuilt, "Built in advance"),
    ];

    fn of(self, team: &mut TeamType) -> &mut bool {
        match self {
            Flag::Autocreate => &mut team.is_autocreate,
            Flag::RoundAbout => &mut team.is_round_about,
            Flag::Suicide => &mut team.is_suicide,
            Flag::Reinforcable => &mut team.is_reinforcable,
            Flag::Prebuilt => &mut team.is_prebuilt,
        }
    }
}

/// Something to choose.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    Preset(Preset),
    Event(Event),
    Action(Action),
    Side(Option<House>),
    /// A team, by its place in the list.
    Team(Option<usize>),
    Keep(i32),
    Building(i8),
    /// A kind of member; none takes it out.
    Member(Option<&'static str>),
    Order(Option<TeamMission>),
    Edge(&'static str),
}

impl Eq for Choice {}

/// The edges of the map, as the INI has them.
const EDGES: [&str; 4] = ["North", "East", "South", "West"];

/// How many orders a team has room for (C++ `MAX_TEAM_MISSIONS`).
const MOST_ORDERS: usize = 20;

/// The options a map can always have (see td-sim's `MAP_RULES`).
const RULES: [(&str, &str); 2] = [("night", "At night"), ("new-units", "New units")];

/// What fits in the original's briefing (C++ `BriefingText`), and how much
/// of it goes on a line of the INI.
const BRIEFING_SIZE: usize = 510;
const BRIEFING_LINE: usize = 70;

fn event_label(event: Event) -> &'static str {
    match event {
        Event::None => "Never",
        Event::PlayerEntered => "It's entered",
        Event::Discovered => "It's seen",
        Event::Attacked => "It's attacked",
        Event::Destroyed => "It's destroyed",
        Event::Any => "Anything happens",
        Event::HouseDiscovered => "Side is found",
        Event::UnitsDestroyed => "No units left",
        Event::BuildingsDestroyed => "No buildings left",
        Event::AllDestroyed => "Nothing left",
        Event::Credits => "Has the money",
        Event::Time => "Time passes",
        Event::NBuildingsDestroyed => "Buildings lost",
        Event::NUnitsDestroyed => "Units lost",
        Event::NoFactories => "No factories left",
        Event::EvacCivilian => "Civilian gets out",
        Event::Build => "Has built",
    }
}

fn action_label(action: Action) -> &'static str {
    match action {
        Action::None => "Nothing",
        Action::Win => "Win",
        Action::Lose => "Lose",
        Action::Production => "Start building",
        Action::CreateTeam => "Make a team",
        Action::DestroyTeam => "End the teams",
        Action::AllHunt => "Enemy all hunt",
        Action::Reinforcements => "Reinforcements",
        Action::DropZone => "Drop zone flare",
        Action::Airstrike => "Air strike",
        Action::Nuke => "Nuclear strike",
        Action::Ion => "Ion cannon",
        Action::DestroyXxxx => "End XXXX",
        Action::DestroyYyyy => "End YYYY",
        Action::DestroyZzzz => "End ZZZZ",
        Action::Autocreate => "Raise the alarm",
        Action::WinLose => "Captured: win",
        Action::AllowWin => "Win waits for it",
    }
}

/// What needs more words than fit in the list.
fn action_note(action: Action) -> &'static str {
    match action {
        Action::Autocreate => "The side sends the teams that wait for the alarm.",
        Action::Production => "The side's computer starts building.",
        Action::WinLose => "Lost if it's destroyed instead.",
        Action::AllowWin => "There's no winning until this trigger is ended.",
        Action::DestroyXxxx | Action::DestroyYyyy | Action::DestroyZzzz => {
            "Takes out the trigger of that name."
        }
        Action::DropZone => "At the Flare waypoint.",
        Action::Reinforcements => "The team comes from its side's edge, or by air or sea.",
        Action::CreateTeam => "From what its side has on the map.",
        Action::Airstrike | Action::Nuke | Action::Ion => "The game can't do that yet.",
        _ => "",
    }
}

fn keep_label(keep: i32) -> &'static str {
    match keep {
        VOLATILE => "Once",
        SEMIPERSISTANT => "Once all have",
        _ => "Every time",
    }
}

fn order_label(order: Option<TeamMission>) -> &'static str {
    match order {
        None => "Unknown",
        Some(TeamMission::AttackBase) => "Attack base",
        Some(TeamMission::AttackUnits) => "Attack units",
        Some(TeamMission::AttackCivilians) => "Attack civil.",
        Some(TeamMission::Rampage) => "Rampage",
        Some(TeamMission::DefendBase) => "Defend base",
        Some(TeamMission::Move) => "Go to",
        Some(TeamMission::MoveCell) => "Go to cell",
        Some(TeamMission::Retreat) => "Fall back",
        Some(TeamMission::Guard) => "Guard",
        Some(TeamMission::Loop) => "Repeat from",
        Some(TeamMission::AttackTarCom) => "Attack target",
        Some(TeamMission::Unload) => "Unload at",
    }
}

/// What an order's number is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Argument {
    Waypoint,
    /// An order's place in the list.
    Step,
    /// How long, in tenths of a minute.
    Time,
    Number,
}

fn argument(order: Option<TeamMission>) -> Argument {
    match order {
        Some(TeamMission::Move | TeamMission::Unload) => Argument::Waypoint,
        Some(TeamMission::Loop) => Argument::Step,
        Some(TeamMission::MoveCell | TeamMission::AttackTarCom) | None => Argument::Number,
        Some(_) => Argument::Time,
    }
}

/// Tenths of a minute, as minutes.
fn minutes(tenths: i32) -> String {
    format!("{}.{}", tenths / 10, (tenths % 10).abs())
}

/// Minutes, as typed, in tenths.
fn tenths(typed: &str) -> Option<i32> {
    let (whole, part) = typed.split_once('.').unwrap_or((typed, "0"));
    let whole: i32 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let part: i32 = part.get(..1).unwrap_or("0").parse().ok()?;
    whole.checked_mul(10)?.checked_add(part)
}

/// A type's name as the game shows it.
fn full_name(ui: &UiArt, name: &str, full: &str) -> String {
    let shown = td_data::text::type_name(full)
        .map(|n| String::from_utf8_lossy(ui.strings.get(n)).into_owned())
        .unwrap_or_default();
    if shown.is_empty() && !full.is_empty() && !full.starts_with("TXT_") {
        // A new unit's name isn't one of the game's strings.
        full.to_string()
    } else if shown.is_empty() {
        name.to_string()
    } else {
        shown
    }
}

fn member_name(ui: &UiArt, member: MemberType) -> String {
    let full = match member {
        MemberType::Infantry(t) => t.full_name,
        MemberType::Unit(t) => t.full_name,
        MemberType::Aircraft(t) => t.full_name,
    };
    full_name(ui, member.name(), full)
}

/// A piece of a row: what it says, and what it changes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    text: String,
    field: Option<Field>,
    /// How far across it starts; from the right, if negative.
    x: i32,
}

type Row = Vec<Part>;

fn note(text: impl Into<String>) -> Row {
    vec![Part {
        text: text.into(),
        field: None,
        x: 0,
    }]
}

fn button(text: impl Into<String>, field: Field) -> Row {
    vec![Part {
        text: text.into(),
        field: Some(field),
        x: 0,
    }]
}

/// Where the values start, beside their labels.
const VALUES: i32 = 50;

fn value(label: &str, text: impl Into<String>, field: Field) -> Row {
    value_at(label, text, field, VALUES)
}

fn value_at(label: &str, text: impl Into<String>, field: Field, x: i32) -> Row {
    let mut row = note(label);
    row.push(Part {
        text: text.into(),
        field: Some(field),
        x,
    });
    row
}

const ROW: i32 = 13;

/// A key pressed while typing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Enter,
    Escape,
}

/// The pages' state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    topic: Topic,
    page: Page,
    typing: Option<(Field, String)>,
    /// How far it's scrolled down, in pixels.
    scroll: i32,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            topic: Topic::Triggers,
            page: Page::List,
            typing: None,
            scroll: 0,
        }
    }
}

impl Form {
    /// Shows a topic's first page.
    pub fn turn_to(&mut self, topic: Topic) {
        *self = Self {
            topic,
            ..Self::default()
        };
        self.go(self.first());
    }

    fn first(&self) -> Page {
        match self.topic {
            Topic::Mission => Page::Open(String::new()),
            _ => Page::List,
        }
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        self.typing = None;
        self.scroll = 0;
    }

    /// The trigger or team whose page is open.
    pub fn open(&self) -> Option<&str> {
        match &self.page {
            Page::Open(name) | Page::Choose(name, _) if !name.is_empty() => Some(name),
            _ => None,
        }
    }

    /// Opens a trigger's or a team's page.
    pub fn show(&mut self, topic: Topic, name: &str) {
        self.turn_to(topic);
        self.go(Page::Open(name.to_string()));
    }

    /// The trigger whose page is open.
    pub fn trigger(&self) -> Option<&str> {
        self.open().filter(|_| self.topic == Topic::Triggers)
    }

    /// The team whose page is open.
    pub fn team(&self) -> Option<&str> {
        self.open().filter(|_| self.topic == Topic::Teams)
    }

    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    /// After an undo, say: what's open may be gone.
    pub fn look_again(&mut self, doc: &MapDoc) {
        let gone = match (self.topic, self.open()) {
            (Topic::Triggers, Some(name)) => doc.trigger(name).is_none(),
            (Topic::Teams, Some(name)) => doc.team(name).is_none(),
            _ => false,
        };
        self.typing = None;
        if gone {
            self.go(Page::List);
        }
    }

    /// The page's rows. (What's being typed goes in its place.)
    fn rows(&self, doc: &MapDoc, ui: &UiArt, fits: &dyn Fn(&str) -> bool) -> Vec<Row> {
        let mut rows = match &self.page {
            Page::List => self.list(doc),
            Page::Open(name) => match self.topic {
                Topic::Triggers => trigger_page(doc, ui, name),
                Topic::Teams => team_page(doc, ui, name),
                Topic::Mission => mission_page(doc),
            },
            Page::Choose(name, field) => {
                let mut rows = vec![button("< Back", Field::Back)];
                for (label, choice) in self.choices(doc, ui, name, field) {
                    rows.push(button(label, Field::Pick(Box::new(choice))));
                }
                rows
            }
        };
        if let Some((typing, text)) = &self.typing {
            for part in rows.iter_mut().flatten() {
                if part.field.as_ref() == Some(typing) {
                    part.text = format!("{text}_");
                }
            }
        }
        // What's too long for one row goes on in the next.
        let mut out = Vec::new();
        for row in rows {
            match &row[..] {
                [only] if !fits(&only.text) => {
                    for line in wrap(&only.text, fits) {
                        out.push(vec![Part {
                            text: line,
                            ..only.clone()
                        }]);
                    }
                }
                _ => out.push(row),
            }
        }
        out
    }

    fn list(&self, doc: &MapDoc) -> Vec<Row> {
        let mut rows = Vec::new();
        match self.topic {
            Topic::Triggers => {
                rows.push(button("New trigger", Field::New));
                for name in doc.triggers() {
                    let label = doc.trigger(&name).map_or("", |t| match t.action {
                        Action::None => event_label(t.event),
                        action => action_label(action),
                    });
                    let mut row = button(name.clone(), Field::Open(name.clone()));
                    row.push(Part {
                        text: label.to_string(),
                        field: Some(Field::Open(name)),
                        x: VALUES,
                    });
                    rows.push(row);
                }
            }
            Topic::Teams | Topic::Mission => {
                rows.push(button("New team", Field::New));
                for name in doc.teams() {
                    let house = doc.team(&name).and_then(|t| t.house);
                    let mut row = button(name.clone(), Field::Open(name.clone()));
                    row.push(Part {
                        text: house.map_or("No side", house_name).to_string(),
                        field: Some(Field::Open(name)),
                        x: 80,
                    });
                    rows.push(row);
                }
            }
        }
        rows
    }

    fn choices(
        &self,
        doc: &MapDoc,
        ui: &UiArt,
        name: &str,
        field: &Field,
    ) -> Vec<(String, Choice)> {
        let teams = || {
            let mut all = vec![("None".to_string(), Choice::Team(None))];
            all.extend(
                doc.teams()
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| (t, Choice::Team(Some(i)))),
            );
            all
        };
        let members = || {
            let mut all: Vec<(String, &'static str)> = Vec::new();
            for t in &INFANTRY {
                all.push((full_name(ui, t.name, t.full_name), t.name));
            }
            for t in &UNITS {
                all.push((full_name(ui, t.name, t.full_name), t.name));
            }
            // (A drone comes with its team.)
            for t in AIRCRAFT.iter().filter(|a| !a.is_drone()) {
                all.push((full_name(ui, t.name, t.full_name), t.name));
            }
            // Those that share a name (the civilians) go by the game's own.
            let shared: Vec<bool> = all
                .iter()
                .map(|(a, _)| all.iter().filter(|(b, _)| a == b).count() > 1)
                .collect();
            let mut choices: Vec<(String, Choice)> = all
                .into_iter()
                .zip(shared)
                .map(|((label, name), shared)| {
                    let label = if shared {
                        format!("{label} {name}")
                    } else {
                        label
                    };
                    (label, Choice::Member(Some(name)))
                })
                .collect();
            choices.insert(0, ("Nobody".to_string(), Choice::Member(None)));
            choices
        };
        match field {
            Field::New => Preset::ALL
                .iter()
                .map(|&p| (p.label().to_string(), Choice::Preset(p)))
                .collect(),
            Field::Event => Event::ALL
                .iter()
                .map(|&(e, _)| (event_label(e).to_string(), Choice::Event(e)))
                .collect(),
            Field::Action => {
                let now = doc.trigger(name).map(|t| t.action);
                Action::ALL
                    .iter()
                    .filter(|&&(a, _)| a.is_ported() || Some(a) == now)
                    .map(|&(a, _)| (action_label(a).to_string(), Choice::Action(a)))
                    .collect()
            }
            Field::Side => {
                let mut all = vec![("None".to_string(), Choice::Side(None))];
                all.extend(HOUSES.map(|(h, label)| (label.to_string(), Choice::Side(Some(h)))));
                all
            }
            Field::Player => [House::Good, House::Bad]
                .map(|h| (house_name(h).to_string(), Choice::Side(Some(h))))
                .to_vec(),
            Field::Team => teams(),
            Field::Keep => [VOLATILE, SEMIPERSISTANT, PERSISTANT]
                .map(|k| (keep_label(k).to_string(), Choice::Keep(k)))
                .to_vec(),
            Field::Data => BUILDINGS
                .iter()
                .filter(|b| !b.name.starts_with('V') && !b.is_wall)
                .map(|b| (full_name(ui, b.name, b.full_name), Choice::Building(b.id)))
                .collect(),
            Field::Member(_) => members(),
            Field::Order(_) => {
                let mut all = vec![("Take it out".to_string(), Choice::Order(None))];
                all.extend(
                    TeamMission::ALL
                        .map(|m| (order_label(Some(m)).to_string(), Choice::Order(Some(m)))),
                );
                all
            }
            Field::Edge(_) => EDGES.map(|e| (e.to_string(), Choice::Edge(e))).to_vec(),
            _ => Vec::new(),
        }
    }

    /// Scrolls the page (down, if `by` is positive), as far as it goes.
    pub fn scroll(&mut self, doc: &MapDoc, ui: &UiArt, (w, h): (i32, i32), by: i32) {
        let text = green_text(&ui.grad6, None);
        let rows = self.rows(doc, ui, &|s| text.width(s.as_bytes()) <= w - 8);
        let most = (rows.len() as i32 * ROW + 8 - h).max(0);
        self.scroll = (self.scroll + by).clamp(0, most);
    }

    pub fn draw(&self, canvas: &mut Canvas, doc: &MapDoc, ui: &UiArt) {
        let text = green_text(&ui.grad6, None);
        let bright = green_text(&ui.grad6, Some(GREEN_BRIGHT));
        let w = canvas.width;
        let rows = self.rows(doc, ui, &|s| text.width(s.as_bytes()) <= w - 8);
        for (i, row) in rows.iter().enumerate() {
            let y = 4 + i as i32 * ROW - self.scroll;
            for part in row {
                let style = if part.field.is_some() { &bright } else { &text };
                let x = left_of(part, &text, w);
                canvas.print(style, &to_font(&part.text), x, y);
            }
        }
    }

    /// A press on the page at (x, y). Returns whether the document changed.
    pub fn press(
        &mut self,
        doc: &mut MapDoc,
        ui: &UiArt,
        width: i32,
        (x, y): (i32, i32),
    ) -> Result<bool> {
        let text = green_text(&ui.grad6, None);
        let find = |form: &Self, doc: &MapDoc| {
            let rows = form.rows(doc, ui, &|s| text.width(s.as_bytes()) <= width - 8);
            let row = usize::try_from((y - 4 + form.scroll).div_euclid(ROW)).ok()?;
            // The last part that starts before the press.
            rows.get(row)?
                .iter()
                .filter(|p| p.field.is_some())
                .rfind(|p| left_of(p, &text, width) - 4 <= x)
                .and_then(|p| p.field.clone())
        };
        let field = find(self, doc);
        // What was being typed is taken first.
        let changed = match &self.typing {
            Some((typing, _)) if Some(typing) != field.as_ref() => self.finish(doc)?,
            _ => false,
        };
        match field {
            Some(field) => Ok(self.act(doc, field)? | changed),
            None => Ok(changed),
        }
    }

    fn act(&mut self, doc: &mut MapDoc, field: Field) -> Result<bool> {
        let name = self.open().unwrap_or_default().to_string();
        match field {
            Field::Back => {
                let to = match &self.page {
                    Page::Choose(name, field) if *field != Field::New => Page::Open(name.clone()),
                    _ => self.first(),
                };
                self.go(to);
            }
            Field::Open(name) => self.go(Page::Open(name)),
            Field::New if self.topic == Topic::Triggers => {
                self.go(Page::Choose(String::new(), Field::New));
            }
            Field::New => {
                doc.begin_step();
                let name = doc.add_team()?;
                self.go(Page::Open(name));
                return Ok(true);
            }
            Field::Delete => {
                doc.begin_step();
                let changed = match self.topic {
                    Topic::Triggers => doc.remove_trigger(&name),
                    Topic::Teams => doc.remove_team(&name),
                    Topic::Mission => false,
                };
                self.go(Page::List);
                return Ok(changed);
            }
            Field::Pick(choice) => {
                let Page::Choose(name, field) = self.page.clone() else {
                    return Ok(false);
                };
                doc.begin_step();
                return self.choose(doc, &name, &field, *choice);
            }
            Field::Flag(flag) => {
                let mut team = doc.team(&name).context("no such team")?;
                let on = flag.of(&mut team);
                *on = !*on;
                doc.begin_step();
                return Ok(doc.set_team(&name, &team));
            }
            Field::Rule(word) => {
                let mut words = map_rules(doc);
                match words.iter().position(|w| w == word) {
                    Some(i) => {
                        words.remove(i);
                    }
                    None => words.push(word.to_string()),
                }
                let (section, key) = MAP_RULES;
                let line = [(key.to_string(), words.join(" "))];
                let lines = if words.is_empty() { &[][..] } else { &line[..] };
                doc.begin_step();
                return Ok(doc.change_ini(|ini| ini.set_entries(section, lines)));
            }
            Field::Event
            | Field::Action
            | Field::Side
            | Field::Team
            | Field::Keep
            | Field::Member(_)
            | Field::Order(_)
            | Field::Player
            | Field::Edge(_) => self.go(Page::Choose(name, field)),
            Field::Data if doc.trigger(&name).is_some_and(|t| t.event == Event::Build) => {
                self.go(Page::Choose(name, field));
            }
            // The rest are typed. The old one goes, but for texts.
            Field::Title | Field::Briefing => {
                if self.typing.is_none() {
                    let text = match field {
                        Field::Title => doc.ini().get("Basic", "Name").unwrap_or("").to_string(),
                        _ => briefing(doc),
                    };
                    self.typing = Some((field, text));
                }
            }
            Field::Name
            | Field::Data
            | Field::Count(_)
            | Field::Argument(_)
            | Field::Most
            | Field::Priority
            | Field::Level
            | Field::Money(_) => {
                if self.typing.is_none() {
                    self.typing = Some((field, String::new()));
                }
            }
        }
        Ok(false)
    }

    /// Takes what was chosen, and goes back to the page it's for.
    fn choose(
        &mut self,
        doc: &mut MapDoc,
        name: &str,
        field: &Field,
        choice: Choice,
    ) -> Result<bool> {
        if let Choice::Preset(preset) = choice {
            let name = doc.add_trigger(preset)?;
            self.go(Page::Open(name));
            return Ok(true);
        }
        let changed = match self.topic {
            Topic::Triggers => {
                let mut t = doc.trigger(name).context("no such trigger")?;
                choose_for_trigger(doc, &mut t, choice);
                doc.set_trigger(name, &t)
            }
            Topic::Teams => {
                let mut t = doc.team(name).context("no such team")?;
                match (field, choice) {
                    (Field::Side, Choice::Side(house)) => t.house = house,
                    (&Field::Member(i), Choice::Member(member)) => set_member(&mut t, i, member),
                    (&Field::Order(i), Choice::Order(order)) => set_order(&mut t, i, order),
                    _ => {}
                }
                doc.set_team(name, &t)
            }
            Topic::Mission => match (field, choice) {
                (Field::Player, Choice::Side(Some(house))) => {
                    doc.change_ini(|ini| ini.set("Basic", "Player", house.ini_name()))
                }
                (Field::Edge(house), Choice::Edge(edge)) => {
                    doc.change_ini(|ini| ini.set(house.ini_name(), "Edge", edge))
                }
                _ => false,
            },
        };
        self.go(Page::Open(name.to_string()));
        Ok(changed)
    }

    /// A key while typing. Returns whether the document changed.
    pub fn key(&mut self, doc: &mut MapDoc, key: Key) -> Result<bool> {
        let Some((field, text)) = &mut self.typing else {
            return Ok(false);
        };
        let most = match field {
            Field::Briefing => BRIEFING_SIZE,
            Field::Title => 40,
            _ => 8,
        };
        match key {
            Key::Char(c) if (' '..='~').contains(&c) && text.len() < most => text.push(c),
            Key::Char(_) => {}
            Key::Backspace => {
                text.pop();
            }
            Key::Escape => self.typing = None,
            Key::Enter => return self.finish(doc),
        }
        Ok(false)
    }

    /// Takes what was typed; nothing typed leaves things as they were.
    pub fn finish(&mut self, doc: &mut MapDoc) -> Result<bool> {
        let Some((field, text)) = self.typing.take() else {
            return Ok(false);
        };
        let typed = text.trim();
        if typed.is_empty() && field != Field::Briefing {
            return Ok(false);
        }
        let name = self.open().unwrap_or_default().to_string();
        let number = || -> Result<i32> {
            typed
                .trim_start_matches('$')
                .parse()
                .ok()
                .context("That isn't a number.")
        };
        let small = |most: i32| -> Result<u8> {
            let n = number()?;
            ensure!((0..=most).contains(&n), "Up to {most}.");
            Ok(n as u8)
        };
        let time = || tenths(typed).context("That isn't a time in minutes.");
        doc.begin_step();
        match field {
            Field::Name => {
                let changed = match self.topic {
                    Topic::Triggers => doc.rename_trigger(&name, typed)?,
                    _ => doc.rename_team(&name, typed)?,
                };
                self.page = Page::Open(typed.to_string());
                Ok(changed)
            }
            Field::Data => {
                let mut t = doc.trigger(&name).context("no such trigger")?;
                t.data = match t.event {
                    Event::Time => time()?.max(1),
                    _ => number()?,
                };
                Ok(doc.set_trigger(&name, &t))
            }
            Field::Count(_) | Field::Argument(_) | Field::Most | Field::Priority => {
                let mut t = doc.team(&name).context("no such team")?;
                match field {
                    Field::Count(i) => {
                        if let Some(member) = t.members.get_mut(i) {
                            member.1 = small(99)?;
                        }
                    }
                    Field::Argument(i) => {
                        let steps = t.missions.len() as i32;
                        if let Some(step) = t.missions.get_mut(i) {
                            step.argument = match argument(step.mission) {
                                Argument::Waypoint => i32::from(small(WAYPT_COUNT as i32 - 1)?),
                                Argument::Step => {
                                    let n = number()?;
                                    ensure!((1..=steps).contains(&n), "1 to {steps}.");
                                    n - 1
                                }
                                Argument::Time => time()?,
                                Argument::Number => number()?,
                            };
                        }
                    }
                    Field::Most => t.max_allowed = small(99)?,
                    _ => t.recruit_priority = i32::from(small(99)?),
                }
                Ok(doc.set_team(&name, &t))
            }
            Field::Title => Ok(doc.change_ini(|ini| ini.set("Basic", "Name", typed))),
            Field::Level => {
                let n = number()?;
                Ok(doc.change_ini(|ini| ini.set("Basic", "BuildLevel", &n.to_string())))
            }
            Field::Money(house) => {
                // port: HOUSE.CPP Read_INI: in hundreds.
                let hundreds = (number()?.max(0) / 100).to_string();
                Ok(doc.change_ini(|ini| ini.set(house.ini_name(), "Credits", &hundreds)))
            }
            Field::Briefing => {
                let lines: Vec<(String, String)> = wrap(typed, |s| s.len() <= BRIEFING_LINE)
                    .into_iter()
                    .enumerate()
                    .map(|(i, line)| ((i + 1).to_string(), line))
                    .collect();
                Ok(doc.change_ini(|ini| ini.set_entries("Briefing", &lines)))
            }
            _ => Ok(false),
        }
    }
}

/// Where a part starts on the page.
fn left_of(part: &Part, text: &Text, width: i32) -> i32 {
    if part.x >= 0 {
        4 + part.x
    } else {
        width - 4 - text.width(&to_font(&part.text))
    }
}

/// The text in the font's characters.
fn to_font(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(c).unwrap_or(b'?'))
        .collect()
}

/// Takes a choice for a trigger, and what goes with it: an event about a
/// side gets one, and a number that makes sense.
fn choose_for_trigger(doc: &MapDoc, t: &mut TriggerLine, choice: Choice) {
    let player = doc.player();
    let enemy = if player == House::Bad {
        House::Good
    } else {
        House::Bad
    };
    match choice {
        Choice::Event(event) if event != t.event => {
            t.event = event;
            if event.needs_house() && t.house.is_none() {
                t.house = Some(match event {
                    Event::PlayerEntered | Event::Credits | Event::Build | Event::EvacCivilian => {
                        player
                    }
                    _ => enemy,
                });
            }
            t.data = match event {
                Event::Time => 10,
                Event::Credits => 5000,
                Event::NBuildingsDestroyed | Event::NUnitsDestroyed => 1,
                Event::Build => BuildingType::from_name("NUKE").map_or(0, |b| i32::from(b.id)),
                _ => 0,
            };
        }
        Choice::Action(action) => {
            t.action = action;
            if !action.needs_team() {
                t.team = None;
            }
            if matches!(action, Action::Production | Action::Autocreate) && t.house.is_none() {
                t.house = Some(enemy);
            }
        }
        Choice::Side(house) => t.house = house,
        Choice::Team(team) => t.team = team.and_then(|i| doc.teams().get(i).cloned()),
        Choice::Keep(keep) => t.persistence = keep,
        Choice::Building(id) => t.data = i32::from(id),
        _ => {}
    }
}

/// Changes a team's `i`th kind of member, or adds one; none takes it out.
fn set_member(team: &mut TeamType, i: usize, member: Option<&str>) {
    match (
        member.and_then(MemberType::from_name),
        i < team.members.len(),
    ) {
        (Some(new), true) => team.members[i].0 = new,
        (Some(new), false) => team.members.push((new, 1)),
        (None, true) => {
            team.members.remove(i);
        }
        (None, false) => {}
    }
}

/// Changes a team's `i`th order, or adds one; none takes it out. An order
/// with another kind of number gets a new one.
fn set_order(team: &mut TeamType, i: usize, order: Option<TeamMission>) {
    let Some(order) = order else {
        if i < team.missions.len() {
            team.missions.remove(i);
        }
        return;
    };
    let kind = argument(Some(order));
    let start = if kind == Argument::Time { 10 } else { 0 };
    match team.missions.get_mut(i) {
        Some(step) => {
            if argument(step.mission) != kind {
                step.argument = start;
            }
            step.mission = Some(order);
        }
        None => team.missions.push(TeamMissionStep {
            mission: Some(order),
            argument: start,
        }),
    }
}

fn trigger_page(doc: &MapDoc, ui: &UiArt, name: &str) -> Vec<Row> {
    let mut rows = vec![button("< All triggers", Field::Back)];
    let Some(t) = doc.trigger(name) else {
        return rows;
    };
    rows.push(value("Name", name, Field::Name));
    rows.push(value("When", event_label(t.event), Field::Event));
    if t.event.needs_data() {
        let (label, text) = match t.event {
            Event::Time => ("After", format!("{} min", minutes(t.data))),
            Event::Credits => ("Has", format!("${}", t.data)),
            Event::Build => (
                "A",
                i8::try_from(t.data)
                    .ok()
                    .and_then(|id| BUILDINGS.iter().find(|b| b.id == id))
                    .map_or("?".to_string(), |b| full_name(ui, b.name, b.full_name)),
            ),
            _ => ("At least", t.data.to_string()),
        };
        rows.push(value(label, text, Field::Data));
    }
    rows.push(value(
        "Side",
        t.house.map_or("None", house_name),
        Field::Side,
    ));
    rows.push(value("Then", action_label(t.action), Field::Action));
    if t.action.needs_team() {
        rows.push(value(
            "Team",
            t.team.clone().unwrap_or("None".to_string()),
            Field::Team,
        ));
    }
    rows.push(value("It goes", keep_label(t.persistence), Field::Keep));
    if !action_note(t.action).is_empty() {
        rows.push(note(action_note(t.action)));
    }
    if t.event.needs_object() {
        let things = doc.holders(name).len();
        let cells = doc.cells_with(name).len();
        rows.push(note(""));
        rows.push(note(format!("On {things} things, {cells} cells.")));
        rows.push(note(match t.event {
            Event::PlayerEntered => {
                "Click a building on the map (for capturing it), or paint cells."
            }
            _ => "Click things on the map to put it on them.",
        }));
    }
    rows.push(note(""));
    rows.push(button("Delete", Field::Delete));
    rows
}

fn team_page(doc: &MapDoc, ui: &UiArt, name: &str) -> Vec<Row> {
    let mut rows = vec![button("< All teams", Field::Back)];
    let Some(mut t) = doc.team(name) else {
        return rows;
    };
    rows.push(value("Name", name, Field::Name));
    rows.push(value(
        "Side",
        t.house.map_or("None", house_name),
        Field::Side,
    ));
    rows.push(note("Who:"));
    for (i, &(member, count)) in t.members.iter().enumerate() {
        let mut row = button(count.to_string(), Field::Count(i));
        row.push(Part {
            text: member_name(ui, member),
            field: Some(Field::Member(i)),
            x: 20,
        });
        rows.push(row);
    }
    if t.members.len() < MAX_TEAM_CLASSCOUNT {
        rows.push(button("Add some", Field::Member(t.members.len())));
    }
    rows.push(note("Orders:"));
    for (i, step) in t.missions.iter().enumerate() {
        let number = match argument(step.mission) {
            Argument::Waypoint => match u8::try_from(step.argument) {
                Ok(n) if usize::from(n) < WAYPT_COUNT => waypoint_name(n),
                _ => step.argument.to_string(),
            },
            Argument::Step => (step.argument + 1).to_string(),
            Argument::Time => format!("{}m", minutes(step.argument)),
            Argument::Number => step.argument.to_string(),
        };
        let mut row = note((i + 1).to_string());
        row.push(Part {
            text: order_label(step.mission).to_string(),
            field: Some(Field::Order(i)),
            x: 18,
        });
        row.push(Part {
            text: number,
            field: Some(Field::Argument(i)),
            x: -1,
        });
        rows.push(row);
    }
    if t.missions.len() < MOST_ORDERS {
        rows.push(button("Add an order", Field::Order(t.missions.len())));
        rows.push(note("Or click on the map, to go there."));
    }
    const ANSWERS: i32 = 112;
    rows.push(value_at(
        "Teams at once",
        t.max_allowed.to_string(),
        Field::Most,
        ANSWERS,
    ));
    rows.push(value_at(
        "Priority",
        t.recruit_priority.to_string(),
        Field::Priority,
        ANSWERS,
    ));
    for (flag, label) in Flag::ALL {
        let yes = if *flag.of(&mut t) { "Yes" } else { "No" };
        rows.push(value_at(label, yes, Field::Flag(flag), ANSWERS));
    }
    rows.push(note(""));
    rows.push(button("Delete", Field::Delete));
    rows
}

/// The briefing in the map's own section.
fn briefing(doc: &MapDoc) -> String {
    let lines: Vec<&str> = (1..)
        .map_while(|i: i32| doc.ini().get("Briefing", &i.to_string()))
        .collect();
    lines.join(" ")
}

/// The words for the options the map always has.
fn map_rules(doc: &MapDoc) -> Vec<String> {
    let line = doc.ini().get(MAP_RULES.0, MAP_RULES.1).unwrap_or("");
    line.split([' ', ','])
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn mission_page(doc: &MapDoc) -> Vec<Row> {
    let basic = |key: &str, other: &str| doc.ini().get("Basic", key).unwrap_or(other).to_string();
    let mut rows = vec![
        note("Name:"),
        button(basic("Name", "None"), Field::Title),
        value_at("You are", house_name(doc.player()), Field::Player, 76),
        value_at("Build level", basic("BuildLevel", "98"), Field::Level, 76),
    ];
    for house in [House::Good, House::Bad] {
        let of = |key: &str| doc.ini().get(house.ini_name(), key);
        let money = of("Credits").map_or(0, atoi) * 100;
        let edge = of("Edge").unwrap_or("North").to_string();
        let name = house_name(house);
        rows.push(value_at(
            &format!("{name} has"),
            format!("${money}"),
            Field::Money(house),
            76,
        ));
        rows.push(value_at(
            &format!("{name} comes"),
            edge,
            Field::Edge(house),
            76,
        ));
    }
    let on = map_rules(doc);
    for (word, label) in RULES {
        let yes = if on.iter().any(|w| w == word) {
            "Yes"
        } else {
            "No"
        };
        rows.push(value_at(label, yes, Field::Rule(word), 76));
    }
    let text = briefing(doc);
    rows.push(note("Briefing:"));
    rows.push(button(
        if text.is_empty() {
            "None yet".to_string()
        } else {
            text
        },
        Field::Briefing,
    ));
    let problems = doc.problems();
    rows.push(note(""));
    rows.push(note(if problems.is_empty() {
        "Nothing's missing."
    } else {
        "Still to do:"
    }));
    rows.extend(problems.into_iter().map(note));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_data::Theater;
    use td_sim::map::MapBounds;

    fn doc() -> MapDoc {
        MapDoc::new(
            Theater::Temperate,
            MapBounds {
                x: 1,
                y: 1,
                width: 62,
                height: 62,
            },
        )
    }

    fn typed(form: &mut Form, doc: &mut MapDoc, text: &str) -> Result<bool> {
        for c in text.chars() {
            form.key(doc, Key::Char(c))?;
        }
        form.key(doc, Key::Enter)
    }

    #[test]
    fn times_are_in_minutes() {
        assert_eq!(minutes(35), "3.5");
        assert_eq!(tenths("3.5"), Some(35));
        assert_eq!(tenths("2"), Some(20));
        assert_eq!(tenths(".5"), Some(5));
        assert_eq!(tenths("soon"), None);
    }

    #[test]
    fn a_trigger_is_made_and_changed() {
        let mut doc = doc();
        let mut form = Form::default();
        form.turn_to(Topic::Triggers);
        form.act(&mut doc, Field::New).unwrap();
        let production = Field::Pick(Box::new(Choice::Preset(Preset::Production)));
        assert!(form.act(&mut doc, production).unwrap());
        assert_eq!(form.trigger(), Some("prod"));
        let t = doc.trigger("prod").unwrap();
        assert_eq!((t.event, t.action), (Event::Time, Action::Production));
        assert_eq!(t.house, Some(House::Bad));

        form.act(&mut doc, Field::Data).unwrap();
        assert!(form.is_typing());
        assert!(typed(&mut form, &mut doc, "2.5").unwrap());
        assert_eq!(doc.trigger("prod").unwrap().data, 25);

        // A name that's too long is refused, and the old one stays.
        form.act(&mut doc, Field::Name).unwrap();
        assert!(typed(&mut form, &mut doc, "factory").is_err());
        form.act(&mut doc, Field::Name).unwrap();
        assert!(typed(&mut form, &mut doc, "make").unwrap());
        assert_eq!(form.trigger(), Some("make"));

        form.act(&mut doc, Field::Event).unwrap();
        let enters = Field::Pick(Box::new(Choice::Event(Event::PlayerEntered)));
        form.act(&mut doc, enters).unwrap();
        assert_eq!(doc.trigger("make").unwrap().event, Event::PlayerEntered);

        // Undone back to before it was made, its page closes.
        while doc.undo() {}
        form.look_again(&doc);
        assert_eq!(form.trigger(), None);
    }

    #[test]
    fn a_team_gets_members_and_orders() {
        let mut doc = doc();
        let mut form = Form::default();
        form.turn_to(Topic::Teams);
        assert!(form.act(&mut doc, Field::New).unwrap());
        let pick = |form: &mut Form, doc: &mut MapDoc, field, choice| {
            form.act(doc, field).unwrap();
            form.act(doc, Field::Pick(Box::new(choice))).unwrap()
        };
        let tank = Choice::Member(Some("LTNK"));
        assert!(pick(&mut form, &mut doc, Field::Member(0), tank));
        form.act(&mut doc, Field::Count(0)).unwrap();
        assert!(typed(&mut form, &mut doc, "3").unwrap());
        for (i, order) in [TeamMission::Move, TeamMission::Guard, TeamMission::Loop]
            .into_iter()
            .enumerate()
        {
            let order = Choice::Order(Some(order));
            assert!(pick(&mut form, &mut doc, Field::Order(i), order));
        }
        form.act(&mut doc, Field::Argument(2)).unwrap();
        assert!(typed(&mut form, &mut doc, "9").is_err(), "no such order");
        form.act(&mut doc, Field::Argument(2)).unwrap();
        assert!(typed(&mut form, &mut doc, "2").unwrap());
        assert!(form.act(&mut doc, Field::Flag(Flag::Autocreate)).unwrap());

        assert_eq!(
            doc.ini().get("TeamTypes", "team1"),
            Some("BadGuy,0,0,0,1,0,7,1,0,0,1,LTNK:3,3,Move:0,Guard:10,Loop:1,0,0")
        );
        // One taken out again.
        assert!(pick(
            &mut form,
            &mut doc,
            Field::Order(1),
            Choice::Order(None)
        ));
        assert_eq!(doc.team("team1").unwrap().missions.len(), 2);
    }

    #[test]
    fn a_briefing_is_read_back_as_typed() {
        let mut doc = doc();
        let mut form = Form::default();
        form.turn_to(Topic::Mission);
        let text = "Nod has taken the village. Drive them out, and keep the church \
                    standing; the farmers won't forgive us otherwise.";
        form.act(&mut doc, Field::Briefing).unwrap();
        assert!(typed(&mut form, &mut doc, text).unwrap());
        assert!(doc.ini().get("Briefing", "2").is_some());
        assert_eq!(briefing(&doc), text);
        form.act(&mut doc, Field::Money(House::Good)).unwrap();
        assert!(typed(&mut form, &mut doc, "4000").unwrap());
        assert_eq!(doc.ini().get("GoodGuy", "Credits"), Some("40"));
        let rules = |doc: &MapDoc| doc.ini().get("Rustydawn", "Rules").map(str::to_string);
        form.act(&mut doc, Field::Rule("night")).unwrap();
        form.act(&mut doc, Field::Rule("new-units")).unwrap();
        assert_eq!(rules(&doc).as_deref(), Some("night new-units"));
        form.act(&mut doc, Field::Rule("night")).unwrap();
        assert_eq!(rules(&doc).as_deref(), Some("new-units"));
        form.act(&mut doc, Field::Rule("new-units")).unwrap();
        assert_eq!(rules(&doc), None);
    }
}
