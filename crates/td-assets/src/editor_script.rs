//! What makes a map a mission, for the editor: its triggers and teams, what
//! on the map sets the triggers off, and what's missing for it to work.
//!
//! The lines are read and written by the game's own code (td-sim's
//! `TriggerLine` and `TeamType`), so the editor and the game see the same.
//! A line is only written when something in it is changed.
//!
//! port: EA's map editor has the same in dialogs (CnCTDRAMapEditor
//! TriggersDialog.cs, TeamTypesDialog.cs, CellTriggersTool.cs)

use anyhow::{Context, Result, ensure};
use td_formats::atoi;
use td_sim::house::House;
use td_sim::team::{TEAMTYPE_MAX, TeamMission, TeamMissionStep, TeamType};
use td_sim::trigger::{Action, Event, TRIGGER_MAX, TriggerLine, VOLATILE, WAYPT_COUNT};

use crate::editor::MapDoc;
use crate::editor_objects::{Kind, Settings, Thing};

const TRIGGERS: &str = "Triggers";
const TEAMS: &str = "TeamTypes";
const CELLS: &str = "CellTriggers";

/// The longest names the game keeps.
pub const TRIGGER_NAME: usize = 4;
pub const TEAM_NAME: usize = 8;

/// The waypoint the drop zone's flare goes to.
const FLARE: usize = 25;

/// Ready-made triggers, to start from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// The player wins once the enemy has nothing left.
    Win,
    /// The player loses once they have nothing left.
    Lose,
    /// The enemy starts building after a while.
    Production,
    /// The enemy starts sending teams after a while.
    Attacks,
    /// One that does nothing yet.
    Blank,
}

impl Preset {
    pub const ALL: [Preset; 5] = [
        Preset::Win,
        Preset::Lose,
        Preset::Production,
        Preset::Attacks,
        Preset::Blank,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Win => "Win: enemy is gone",
            Preset::Lose => "Lose: all is lost",
            Preset::Production => "Enemy starts to build",
            Preset::Attacks => "Enemy sends teams",
            Preset::Blank => "Something else",
        }
    }
}

/// Where in a kind's line its trigger is.
fn trigger_field(kind: Kind) -> Option<usize> {
    match kind {
        Kind::Building => Some(5),
        Kind::Vehicle => Some(6),
        Kind::Soldier => Some(7),
        Kind::Terrain => Some(1),
        Kind::Overlay | Kind::Smudge | Kind::Waypoint => None,
    }
}

/// The kinds of thing that can hold a trigger.
pub const HOLDERS: [Kind; 4] = [Kind::Soldier, Kind::Vehicle, Kind::Building, Kind::Terrain];

fn is_none(name: &str) -> bool {
    name.is_empty() || name.eq_ignore_ascii_case("None")
}

/// Whether a name can be a key in the INI, and a field in a line.
fn check_name(name: &str, most: usize) -> Result<()> {
    ensure!(!is_none(name), "It needs a name.");
    ensure!(
        name.len() <= most,
        "The game keeps {most} letters of the name."
    );
    ensure!(
        name.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)),
        "Letters and digits only."
    );
    Ok(())
}

/// The other side, for GDI and Nod.
fn enemy(house: House) -> House {
    if house == House::Bad {
        House::Good
    } else {
        House::Bad
    }
}

impl MapDoc {
    /// Whom the player plays.
    pub fn player(&self) -> House {
        self.ini()
            .get("Basic", "Player")
            .and_then(House::from_name)
            .unwrap_or(House::Good)
    }

    /// The triggers' names, in the file's order.
    pub fn triggers(&self) -> Vec<String> {
        self.names(TRIGGERS)
    }

    /// The teams' names, in the file's order.
    pub fn teams(&self) -> Vec<String> {
        self.names(TEAMS)
    }

    fn names(&self, section: &str) -> Vec<String> {
        self.ini()
            .entries(section)
            .into_iter()
            .map(|(k, _)| k.to_string())
            .collect()
    }

    pub fn trigger(&self, name: &str) -> Option<TriggerLine> {
        self.ini().get(TRIGGERS, name).map(TriggerLine::parse)
    }

    pub fn team(&self, name: &str) -> Option<TeamType> {
        let line = self.ini().get(TEAMS, name)?;
        Some(TeamType::from_line(name, line))
    }

    /// Changes a trigger. Returns whether anything changed.
    pub fn set_trigger(&mut self, name: &str, new: &TriggerLine) -> bool {
        self.trigger(name).is_some_and(|old| old != *new)
            && self.change_ini(|ini| ini.set(TRIGGERS, name, &new.to_line()))
    }

    /// Changes a team. Returns whether anything changed.
    pub fn set_team(&mut self, name: &str, new: &TeamType) -> bool {
        self.team(name).is_some_and(|old| old != *new)
            && self.change_ini(|ini| ini.set(TEAMS, name, &new.to_line()))
    }

    /// A name that isn't taken: `base`, or it with a number, cut to fit.
    fn free_name(&self, section: &str, base: &str, most: usize) -> String {
        let taken = |name: &str| self.ini().get(section, name).is_some();
        if !taken(base) {
            return base.to_string();
        }
        (2..)
            .map(|n: u32| {
                let n = n.to_string();
                let kept = base.len().min(most - n.len());
                format!("{}{n}", &base[..kept])
            })
            .find(|name| !taken(name))
            .expect("there are more names than the game has room for")
    }

    /// Adds a trigger, and returns its name.
    pub fn add_trigger(&mut self, preset: Preset) -> Result<String> {
        ensure!(
            self.triggers().len() < TRIGGER_MAX,
            "The game has no room for more than {TRIGGER_MAX}."
        );
        let player = self.player();
        let other = enemy(player);
        let (base, event, action, data, house) = match preset {
            Preset::Win => ("win", Event::AllDestroyed, Action::Win, 0, Some(other)),
            Preset::Lose => ("lose", Event::AllDestroyed, Action::Lose, 0, Some(player)),
            Preset::Production => ("prod", Event::Time, Action::Production, 1, Some(other)),
            Preset::Attacks => ("auto", Event::Time, Action::Autocreate, 30, Some(other)),
            Preset::Blank => ("trig", Event::None, Action::None, 0, None),
        };
        let name = self.free_name(TRIGGERS, base, TRIGGER_NAME);
        let line = TriggerLine {
            event,
            action,
            data,
            house,
            team: None,
            persistence: VOLATILE,
        };
        self.change_ini(|ini| ini.set(TRIGGERS, &name, &line.to_line()));
        Ok(name)
    }

    /// Adds a team of the computer's, and returns its name.
    pub fn add_team(&mut self) -> Result<String> {
        ensure!(
            self.teams().len() < TEAMTYPE_MAX,
            "The game has no room for more than {TEAMTYPE_MAX}."
        );
        let house = enemy(self.player());
        let name = self.free_name(TEAMS, "team1", TEAM_NAME);
        let mut team = TeamType::new(&name);
        team.house = Some(house);
        team.max_allowed = 1;
        // As in most of the original's, the team isn't topped up.
        team.is_reinforcable = false;
        team.is_prebuilt = false;
        self.change_ini(|ini| ini.set(TEAMS, &name, &team.to_line()));
        Ok(name)
    }

    /// Gives a trigger another name, everywhere it's used.
    pub fn rename_trigger(&mut self, old: &str, new: &str) -> Result<bool> {
        check_name(new, TRIGGER_NAME)?;
        self.check_free(TRIGGERS, old, new)?;
        let holders = self.holders(old);
        let cells = self.cells_of(old);
        let mut changed = self.change_ini(|ini| {
            ini.rename(TRIGGERS, old, new);
            for cell in cells {
                ini.set(CELLS, &cell.to_string(), new);
            }
        });
        for (kind, key) in holders {
            changed |= self.attach(kind, &key, Some(new));
        }
        Ok(changed)
    }

    /// Gives a team another name, everywhere it's used.
    pub fn rename_team(&mut self, old: &str, new: &str) -> Result<bool> {
        check_name(new, TEAM_NAME)?;
        self.check_free(TEAMS, old, new)?;
        let mut changed = self.change_ini(|ini| {
            ini.rename(TEAMS, old, new);
        });
        changed |= self.change_team_of_triggers(old, Some(new));
        Ok(changed)
    }

    fn check_free(&self, section: &str, old: &str, new: &str) -> Result<()> {
        ensure!(
            new.eq_ignore_ascii_case(old) || self.ini().get(section, new).is_none(),
            "{new} is taken."
        );
        Ok(())
    }

    fn change_team_of_triggers(&mut self, old: &str, new: Option<&str>) -> bool {
        let mut changed = false;
        for name in self.triggers() {
            if let Some(mut line) = self.trigger(&name)
                && line
                    .team
                    .as_ref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(old))
            {
                line.team = new.map(str::to_string);
                changed |= self.set_trigger(&name, &line);
            }
        }
        changed
    }

    /// Takes a trigger out, and off all that holds it.
    pub fn remove_trigger(&mut self, name: &str) -> bool {
        for (kind, key) in self.holders(name) {
            self.attach(kind, &key, None);
        }
        let cells = self.cells_of(name);
        self.change_ini(|ini| {
            for cell in cells {
                ini.remove(CELLS, &cell.to_string());
            }
            ini.remove(TRIGGERS, name);
        })
    }

    /// Takes a team out, and out of the triggers that use it.
    pub fn remove_team(&mut self, name: &str) -> bool {
        self.change_team_of_triggers(name, None);
        self.change_ini(|ini| {
            ini.remove(TEAMS, name);
        })
    }

    /// The trigger a thing holds.
    pub fn trigger_on(&self, kind: Kind, key: &str) -> Option<String> {
        let line = self.ini().get(kind.section(), key)?;
        let name = line.split(',').nth(trigger_field(kind)?)?.trim();
        (!is_none(name)).then(|| name.to_string())
    }

    /// Gives a thing a trigger to hold, or takes it away.
    pub fn attach(&mut self, kind: Kind, key: &str, trigger: Option<&str>) -> bool {
        let Some(field) = trigger_field(kind) else {
            return false;
        };
        if self.trigger_on(kind, key).as_deref() == trigger {
            return false;
        }
        self.set_fields(kind, key, &[(field, trigger.unwrap_or("None").to_string())]);
        true
    }

    /// The things that hold a trigger.
    pub fn holders(&self, trigger: &str) -> Vec<(Kind, String)> {
        HOLDERS
            .into_iter()
            .flat_map(|kind| self.things(kind))
            .filter(|t| {
                self.trigger_on(t.kind, &t.key)
                    .is_some_and(|n| n.eq_ignore_ascii_case(trigger))
            })
            .map(|t| (t.kind, t.key))
            .collect()
    }

    /// The cells with triggers on them, and the triggers.
    pub fn cell_triggers(&self) -> Vec<(i32, i32, String)> {
        let across = self.size().0;
        self.ini()
            .entries(CELLS)
            .into_iter()
            .map(|(cell, name)| {
                let cell = atoi(cell);
                (cell % across, cell / across, name.to_string())
            })
            .collect()
    }

    /// The cells a trigger is on.
    pub fn cells_with(&self, trigger: &str) -> Vec<(i32, i32)> {
        self.cell_triggers()
            .into_iter()
            .filter(|(.., name)| name.eq_ignore_ascii_case(trigger))
            .map(|(x, y, _)| (x, y))
            .collect()
    }

    fn cells_of(&self, trigger: &str) -> Vec<i32> {
        self.cells_with(trigger)
            .into_iter()
            .map(|(x, y)| self.cell_of(x, y))
            .collect()
    }

    /// What at a place on the map could hold a trigger, with the mouse
    /// there. Only a building can be entered (by capturing it): for that,
    /// the rest are only on the way.
    fn holder_at(&self, event: Event, (x, y): (i32, i32), spot: u8) -> Option<Thing> {
        HOLDERS
            .into_iter()
            .filter(|&k| event != Event::PlayerEntered || k == Kind::Building)
            .find_map(|k| self.thing_at(k, x, y, spot))
    }

    /// Puts a trigger on what's at a place on the map (a thing, or the cell
    /// itself), or takes it off if it's there already. `stroke` is what the
    /// press did, for a drag that goes on with it over more cells. Returns
    /// whether anything changed.
    pub fn link(
        &mut self,
        trigger: &str,
        at: (i32, i32),
        spot: u8,
        stroke: &mut Option<bool>,
    ) -> Result<bool> {
        let event = self.trigger(trigger).context("no such trigger")?.event;
        ensure!(
            event.needs_object(),
            "Nothing on the map sets this one off."
        );
        if stroke.is_none()
            && let Some(thing) = self.holder_at(event, at, spot)
        {
            let has = self
                .trigger_on(thing.kind, &thing.key)
                .is_some_and(|t| t.eq_ignore_ascii_case(trigger));
            return Ok(self.attach(thing.kind, &thing.key, (!has).then_some(trigger)));
        }
        ensure!(
            event == Event::PlayerEntered,
            "There's nothing there to put it on."
        );
        let has = self
            .cell_trigger(at.0, at.1)
            .is_some_and(|t| t.eq_ignore_ascii_case(trigger));
        let on = *stroke.get_or_insert(!has);
        if on == has {
            return Ok(false);
        }
        self.set_cell_trigger(at, on.then_some(trigger))
    }

    /// Sends a team on to a place on the map: to the waypoint there, or a
    /// new one. It goes last, but before an order to start again.
    pub fn add_stop(&mut self, team: &str, (x, y): (i32, i32)) -> Result<bool> {
        let mut line = self.team(team).context("no such team")?;
        ensure!(line.missions.len() < 20, "It has no room for more orders.");
        let waypoints = self.things(Kind::Waypoint);
        let there = waypoints
            .iter()
            .filter(|w| (w.x, w.y) == (x, y))
            .find_map(|w| w.name.parse::<usize>().ok().filter(|&n| n < FLARE));
        let number = match there {
            Some(n) => n,
            None => {
                let n = (0..FLARE)
                    .find(|n| waypoints.iter().all(|w| w.name != n.to_string()))
                    .context("All 25 waypoints are used.")?;
                let settings = Settings::default();
                self.place(Kind::Waypoint, &n.to_string(), (x, y), 0, &settings)?;
                n
            }
        };
        let step = TeamMissionStep {
            mission: Some(TeamMission::Move),
            argument: number as i32,
        };
        let at = match line.missions.last() {
            Some(last) if last.mission == Some(TeamMission::Loop) => line.missions.len() - 1,
            _ => line.missions.len(),
        };
        line.missions.insert(at, step);
        self.set_team(team, &line);
        Ok(true)
    }

    /// Where a team's orders send it, in turn.
    pub fn route(&self, team: &str) -> Vec<(i32, i32)> {
        let waypoints = self.things(Kind::Waypoint);
        let Some(team) = self.team(team) else {
            return Vec::new();
        };
        team.missions
            .iter()
            .filter(|s| matches!(s.mission, Some(TeamMission::Move | TeamMission::Unload)))
            .filter_map(|s| {
                let w = waypoints
                    .iter()
                    .find(|w| w.name == s.argument.to_string())?;
                Some((w.x, w.y))
            })
            .collect()
    }

    pub fn cell_trigger(&self, x: i32, y: i32) -> Option<String> {
        let name = self.ini().get(CELLS, &self.cell_of(x, y).to_string())?;
        Some(name.to_string())
    }

    /// Puts a trigger on a cell, or takes it off.
    pub fn set_cell_trigger(&mut self, (x, y): (i32, i32), trigger: Option<&str>) -> Result<bool> {
        let cell = self.cell_of(x, y);
        // port: DISPLAY.CPP Read_INI: cell 0 is skipped.
        ensure!(self.on_map(x, y) && cell > 0, "That's off the map.");
        Ok(self.change_ini(|ini| match trigger {
            Some(name) => ini.set(CELLS, &cell.to_string(), name),
            None => {
                ini.remove(CELLS, &cell.to_string());
            }
        }))
    }

    /// What would keep the mission from working: triggers that can't be set
    /// off, teams with nobody in them, waypoints that aren't there, and no
    /// way to win or lose. The game says nothing about any of it.
    pub fn problems(&self) -> Vec<String> {
        let mut found = Vec::new();
        let waypoint = |n: i32| {
            usize::try_from(n).is_ok_and(|n| n < WAYPT_COUNT)
                && self
                    .ini()
                    .get("Waypoints", &n.to_string())
                    .is_some_and(|cell| atoi(cell) > 0)
        };
        let triggers: Vec<(String, TriggerLine)> = self
            .triggers()
            .into_iter()
            .filter_map(|name| self.trigger(&name).map(|t| (name, t)))
            .collect();
        let does = |actions: &[Action]| triggers.iter().any(|(_, t)| actions.contains(&t.action));
        if !does(&[Action::Win, Action::WinLose]) {
            found.push("There's no way to win.".to_string());
        }
        if !does(&[Action::Lose, Action::WinLose]) {
            found.push("There's no way to lose.".to_string());
        }
        let player = self.player();
        let has_any = [Kind::Building, Kind::Vehicle, Kind::Soldier]
            .into_iter()
            .flat_map(|k| self.things(k))
            .any(|t| t.settings.house == player);
        // Or it comes later.
        let comes = triggers.iter().any(|(_, t)| {
            t.action == Action::Reinforcements
                && t.team
                    .as_ref()
                    .and_then(|team| self.team(team))
                    .is_some_and(|team| team.house == Some(player))
        });
        if !has_any && !comes {
            found.push("You have nothing on the map.".to_string());
        }
        for (name, t) in &triggers {
            let mut say = |what: &str| found.push(format!("{name}: {what}"));
            if t.event == Event::None {
                say("nothing sets it off.");
            }
            if t.action == Action::None {
                say("it does nothing.");
            }
            if !t.action.is_ported() {
                say("the game can't do that yet.");
            }
            // (Entering is the player's, if it doesn't say whose.)
            if t.event.needs_house() && t.event != Event::PlayerEntered && t.house.is_none() {
                say("it needs a side.");
            }
            if t.event.needs_object() {
                let on_things = !self.holders(name).is_empty();
                let on_cells = !self.cells_of(name).is_empty();
                if !on_things && !on_cells {
                    say("it's on nothing on the map.");
                } else if !on_things && t.event != Event::PlayerEntered {
                    say("cells only notice who enters.");
                }
            }
            if t.action.needs_team() {
                match &t.team {
                    None => say("it needs a team."),
                    Some(team) if self.team(team).is_none() => say(&format!("no team {team}.")),
                    Some(_) => {}
                }
            }
            if t.action == Action::DropZone && !waypoint(FLARE as i32) {
                say("the Flare waypoint isn't set.");
            }
        }
        for name in self.teams() {
            let Some(team) = self.team(&name) else {
                continue;
            };
            let mut say = |what: &str| found.push(format!("{name}: {what}"));
            if team.house.is_none() {
                say("it needs a side.");
            }
            if team.members.iter().all(|&(_, n)| n == 0) {
                say("there's nobody in it.");
            }
            for step in &team.missions {
                match step.mission {
                    None => say("a step the game doesn't know."),
                    Some(TeamMission::Move | TeamMission::Unload)
                        if (0..WAYPT_COUNT as i32).contains(&step.argument)
                            && !waypoint(step.argument) =>
                    {
                        say(&format!("waypoint {} isn't set.", step.argument));
                    }
                    Some(TeamMission::Loop)
                        if !(0..team.missions.len() as i32).contains(&step.argument) =>
                    {
                        say("it loops to a step it hasn't got.");
                    }
                    Some(_) => {}
                }
            }
        }
        found
    }

    /// The trigger named, if there is one, for a script.
    pub(crate) fn existing_trigger(&self, name: &str) -> Result<()> {
        self.trigger(name)
            .map(|_| ())
            .with_context(|| format!("no trigger {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Edit;
    use td_data::Theater;
    use td_sim::map::{MapBounds, TemplateArt};

    struct Art;
    impl TemplateArt for Art {
        fn icon_map_entry(&self, _: u8, icon: u8) -> Option<u8> {
            Some(icon)
        }
    }

    fn new(script: &str) -> MapDoc {
        let bounds = MapBounds {
            x: 1,
            y: 1,
            width: 62,
            height: 62,
        };
        let mut doc = MapDoc::new(Theater::Temperate, bounds);
        for edit in Edit::parse_script(script).unwrap() {
            doc.apply(&Art, &edit).unwrap();
        }
        doc
    }

    #[test]
    fn presets_make_a_mission_that_works() {
        let mut doc = new("vehicle GoodGuy MTNK 10 10\nvehicle BadGuy LTNK 30 30");
        assert_eq!(
            doc.problems(),
            ["There's no way to win.", "There's no way to lose."]
        );
        assert_eq!(doc.add_trigger(Preset::Win).unwrap(), "win");
        assert_eq!(doc.add_trigger(Preset::Lose).unwrap(), "lose");
        assert_eq!(doc.add_trigger(Preset::Lose).unwrap(), "los2");
        assert!(doc.problems().is_empty());
        let world = doc.world("T", &Art, 1).unwrap();
        let win = &world.triggers[world.trigger_named("win").unwrap()];
        assert_eq!((win.event, win.action), (Event::AllDestroyed, Action::Win));
        assert_eq!(win.house, Some(House::Bad));
    }

    #[test]
    fn triggers_go_on_things_and_cells_and_come_off() {
        let mut doc = new("vehicle GoodGuy MTNK 10 10\n\
             building BadGuy HAND 20 20\n\
             set Triggers kill Destroyed,Win,0,None,None,0\n\
             set Triggers come Player Enters,Lose,0,GoodGuy,None,0\n\
             attach kill building 20 20\n\
             celltrigger come 30 30 3 2");
        assert_eq!(doc.holders("kill"), [(Kind::Building, "000".to_string())]);
        assert_eq!(doc.cells_with("come").len(), 6);

        // Only who enters is noticed by cells, and a tank can't be entered.
        let mut stroke = None;
        assert!(doc.link("kill", (40, 40), 0, &mut stroke).is_err());
        assert!(doc.link("kill", (10, 10), 0, &mut stroke).unwrap());
        assert_eq!(doc.holders("kill").len(), 2);
        assert!(doc.link("come", (10, 10), 0, &mut stroke).unwrap());
        assert_eq!(doc.cell_trigger(10, 10).as_deref(), Some("come"));

        // A stroke that began by taking it off goes on taking it off.
        let mut stroke = None;
        assert!(doc.link("come", (30, 30), 0, &mut stroke).unwrap());
        assert!(doc.link("come", (31, 30), 0, &mut stroke).unwrap());
        assert!(!doc.link("come", (40, 30), 0, &mut stroke).unwrap());
        assert_eq!(doc.cells_with("come").len(), 5);

        // Renamed, it's renamed everywhere; removed, it's gone everywhere.
        assert!(doc.rename_trigger("come", "kill").is_err());
        assert!(doc.rename_trigger("kill", "boom").unwrap());
        assert_eq!(doc.holders("boom").len(), 2);
        assert_eq!(doc.triggers(), ["boom", "come"]);
        assert!(doc.remove_trigger("boom"));
        assert!(doc.remove_trigger("come"));
        assert!(doc.cell_triggers().is_empty());
        assert_eq!(doc.trigger_on(Kind::Vehicle, "000"), None);
    }

    #[test]
    fn a_team_is_sent_places() {
        let mut doc = new("waypoint 0 5 5\nwaypoint 26 2 2");
        let name = doc.add_team().unwrap();
        let mut team = doc.team(&name).unwrap();
        team.missions.push(TeamMissionStep {
            mission: Some(TeamMission::Loop),
            argument: 0,
        });
        doc.set_team(&name, &team);
        // To a waypoint that's there, then to a new one; then again.
        doc.add_stop(&name, (5, 5)).unwrap();
        doc.add_stop(&name, (20, 8)).unwrap();
        assert_eq!(doc.route(&name), [(5, 5), (20, 8)]);
        let team = doc.team(&name).unwrap();
        assert_eq!(team.missions[1].argument, 1);
        assert_eq!(team.missions[2].mission, Some(TeamMission::Loop));

        // The trigger that makes it keeps up with its name.
        let trigger = doc.add_trigger(Preset::Blank).unwrap();
        let mut line = doc.trigger(&trigger).unwrap();
        line.action = Action::CreateTeam;
        line.team = Some(name.clone());
        doc.set_trigger(&trigger, &line);
        doc.rename_team(&name, "raiders").unwrap();
        let team = |doc: &MapDoc| doc.trigger(&trigger).unwrap().team;
        assert_eq!(team(&doc).as_deref(), Some("raiders"));
        doc.remove_team("raiders");
        assert_eq!(team(&doc), None);
        assert!(
            doc.problems()
                .contains(&"trig: it needs a team.".to_string())
        );
    }
}
