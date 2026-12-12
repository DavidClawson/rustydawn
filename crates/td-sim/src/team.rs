//! Team types: the scenario's recipes for groups of units, each naming the
//! house, the kinds and numbers of soldiers, vehicles and aircraft wanted,
//! and a list of missions for the group to carry out.
//!
//! A team is one such group under way: it recruits the house's soldiers
//! and vehicles of the kinds wanted, gathers them, and once at full
//! strength (or forced) leads them through the missions in turn, moving
//! together, attacking, guarding, and looping; badly beaten, it falls back
//! to regroup.
//!
//! Not ported yet: unloading transports, and aircraft members' landing
//! zones.
//!
//! port: TEAMTYPE.H, TEAMTYPE.CPP, TEAM.H, TEAM.CPP

use td_data::{AircraftType, InfantryType, UnitType, WEAPON_NONE};
use td_formats::profile::{Profile, atoi, strtok};

use crate::coord::{cell_coord, coord_cell, distance};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::{Countdown, Mission};
use crate::path::{FacingType, MoveType};
use crate::target::Target;
use crate::world::World;

/// How many teams may exist at once (C++ `TEAM_MAX`).
pub const TEAM_MAX: usize = 60;

/// How far, in cells, a member may stray from the team's centre (C++
/// `STRAY_DISTANCE`).
const STRAY_DISTANCE: i32 = 2;

/// How many team types a scenario may have (C++ `TEAMTYPE_MAX`).
pub const TEAMTYPE_MAX: usize = 60;

/// The most kinds of member a team type lists (C++ `MAX_TEAM_CLASSCOUNT`).
pub const MAX_TEAM_CLASSCOUNT: usize = 5;

/// A team's mission, in the order of the original's `TeamMissionType`.
///
/// port: TEAMTYPE.H TeamMissionType, TEAMTYPE.CPP TeamTypeClass::TMissions
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TeamMission {
    AttackBase,
    AttackUnits,
    AttackCivilians,
    Rampage,
    DefendBase,
    Move,
    MoveCell,
    Retreat,
    Guard,
    Loop,
    AttackTarCom,
    Unload,
}

impl TeamMission {
    pub const ALL: [TeamMission; 12] = [
        TeamMission::AttackBase,
        TeamMission::AttackUnits,
        TeamMission::AttackCivilians,
        TeamMission::Rampage,
        TeamMission::DefendBase,
        TeamMission::Move,
        TeamMission::MoveCell,
        TeamMission::Retreat,
        TeamMission::Guard,
        TeamMission::Loop,
        TeamMission::AttackTarCom,
        TeamMission::Unload,
    ];

    /// The name a scenario uses.
    pub fn name(self) -> &'static str {
        match self {
            TeamMission::AttackBase => "Attack Base",
            TeamMission::AttackUnits => "Attack Units",
            TeamMission::AttackCivilians => "Attack Civil.",
            TeamMission::Rampage => "Rampage",
            TeamMission::DefendBase => "Defend Base",
            TeamMission::Move => "Move",
            TeamMission::MoveCell => "Move to Cell",
            TeamMission::Retreat => "Retreat",
            TeamMission::Guard => "Guard",
            TeamMission::Loop => "Loop",
            TeamMission::AttackTarCom => "Attack Tarcom",
            TeamMission::Unload => "Unload",
        }
    }

    /// Case-insensitive; `None` for an unknown name (C++ `TMISSION_NONE`).
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::Mission_From_Name
    pub fn from_name(name: &str) -> Option<TeamMission> {
        Self::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name))
    }
}

/// A kind of team member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(into = "crate::save::SavedType", try_from = "crate::save::SavedType")]
pub enum MemberType {
    Infantry(&'static InfantryType),
    Unit(&'static UnitType),
    Aircraft(&'static AircraftType),
}

impl MemberType {
    /// The type named, looked up as soldiers, then vehicles, then aircraft,
    /// a later match winning.
    pub fn from_name(name: &str) -> Option<MemberType> {
        let mut found = InfantryType::from_name(name).map(MemberType::Infantry);
        if let Some(u) = UnitType::from_name(name) {
            found = Some(MemberType::Unit(u));
        }
        if let Some(a) = AircraftType::from_name(name) {
            found = Some(MemberType::Aircraft(a));
        }
        found
    }

    pub fn name(self) -> &'static str {
        match self {
            MemberType::Infantry(t) => t.name,
            MemberType::Unit(t) => t.name,
            MemberType::Aircraft(t) => t.name,
        }
    }
}

/// One step of a team's mission list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TeamMissionStep {
    /// `None` for a name the game doesn't know.
    pub mission: Option<TeamMission>,
    /// A waypoint, a cell, a target, a step to loop back to, or a time in
    /// tenths of a minute, depending on the mission.
    pub argument: i32,
}

/// port: TEAMTYPE.H TeamTypeClass
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TeamType {
    /// Its name, at most eight characters (C++ `IniName`).
    pub name: String,
    pub house: Option<House>,
    /// Members take a roundabout route, avoiding threats (C++ `IsRoundAbout`).
    pub is_round_about: bool,
    pub is_learning: bool,
    /// Fights on to the death, ignoring damage (C++ `IsSuicide`).
    pub is_suicide: bool,
    /// Made only when the house is alerted (C++ `IsAutocreate`).
    pub is_autocreate: bool,
    pub is_mercenary: bool,
    /// Takes members from teams of lower priority (C++ `RecruitPriority`).
    pub recruit_priority: i32,
    /// How many of these teams may exist at once (C++ `MaxAllowed`).
    pub max_allowed: u8,
    pub init_num: u8,
    pub fear: u8,
    /// The kinds of member wanted, and how many of each (C++ `Class`,
    /// `DesiredNum`).
    pub members: Vec<(MemberType, u8)>,
    pub missions: Vec<TeamMissionStep>,
    /// The computer tops the team up with recruits once under way (C++
    /// `IsReinforcable`).
    pub is_reinforcable: bool,
    pub is_prebuilt: bool,
    /// Made for one reinforcement, and deleted with its last team (C++
    /// `IsTransient`).
    pub is_transient: bool,
}

impl TeamType {
    /// The defaults a new team type starts with.
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::TeamTypeClass
    pub fn new(name: &str) -> Self {
        Self {
            name: name.chars().take(8).collect(),
            house: None,
            is_round_about: false,
            is_learning: false,
            is_suicide: false,
            is_autocreate: false,
            is_mercenary: false,
            recruit_priority: 7,
            max_allowed: 0,
            init_num: 0,
            fear: 0,
            members: Vec::new(),
            missions: Vec::new(),
            is_reinforcable: true,
            is_prebuilt: true,
            is_transient: false,
        }
    }

    /// A team type as a scenario has it: its name and its line.
    pub fn from_line(name: &str, entry: &str) -> Self {
        let mut team = Self::new(name);
        team.fill_in(entry);
        team
    }

    /// The team type's line, as the original writes it.
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::Write_INI
    pub fn to_line(&self) -> String {
        let flag = |b: bool| if b { "1" } else { "0" }.to_string();
        let mut parts = vec![
            self.house.map_or("None", House::ini_name).to_string(),
            flag(self.is_round_about),
            flag(self.is_learning),
            flag(self.is_suicide),
            flag(self.is_autocreate),
            flag(self.is_mercenary),
            self.recruit_priority.to_string(),
            self.max_allowed.to_string(),
            self.init_num.to_string(),
            self.fear.to_string(),
            self.members.len().to_string(),
        ];
        for (member, count) in &self.members {
            parts.push(format!("{}:{count}", member.name()));
        }
        parts.push(self.missions.len().to_string());
        for step in &self.missions {
            let name = step.mission.map_or("None", TeamMission::name);
            parts.push(format!("{name}:{}", step.argument));
        }
        parts.push(flag(self.is_reinforcable));
        parts.push(flag(self.is_prebuilt));
        parts.join(",")
    }

    /// Fills in a team type from its `[TeamTypes]` line:
    /// `HOUSE,roundabout,learning,suicide,autocreate,mercenary,priority,
    /// max,initnum,fear,N,TYPE:count...,M,MISSION:argument...,reinforcable,
    /// prebuilt`. The fields are separated by commas, and each pair by a
    /// colon; reading them all as one stream of tokens split at both is
    /// the same, as no other field holds a colon.
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::Fill_In
    fn fill_in(&mut self, entry: &str) {
        let mut tokens = strtok(entry, ",:");
        let int = |tokens: &mut dyn Iterator<Item = &str>| atoi(tokens.next().unwrap_or(""));
        self.house = tokens.next().and_then(House::from_name);
        self.is_round_about = int(&mut tokens) != 0;
        self.is_learning = int(&mut tokens) != 0;
        self.is_suicide = int(&mut tokens) != 0;
        self.is_autocreate = int(&mut tokens) != 0;
        self.is_mercenary = int(&mut tokens) != 0;
        self.recruit_priority = int(&mut tokens);
        self.max_allowed = int(&mut tokens) as u8;
        self.init_num = int(&mut tokens) as u8;
        self.fear = int(&mut tokens) as u8;
        let classes = int(&mut tokens);
        self.members.clear();
        for _ in 0..classes {
            let name = tokens.next();
            let count = int(&mut tokens) as u8;
            if let Some(member) = name.and_then(MemberType::from_name)
                && self.members.len() < MAX_TEAM_CLASSCOUNT
            {
                self.members.push((member, count));
            }
        }
        let missions = int(&mut tokens);
        self.missions.clear();
        for _ in 0..missions.max(0) {
            let mission = tokens.next().and_then(TeamMission::from_name);
            let argument = int(&mut tokens);
            self.missions.push(TeamMissionStep { mission, argument });
        }
        if let Some(t) = tokens.next() {
            self.is_reinforcable = atoi(t) != 0;
        }
        if let Some(t) = tokens.next() {
            self.is_prebuilt = atoi(t) != 0;
        }
    }
}

/// Reads the `[TeamTypes]` section, in file order.
///
/// Not ported: the older `[Teams]` format, read when there are no team
/// types; no shipped scenario uses it.
///
/// port: TEAMTYPE.CPP TeamTypeClass::Read_INI
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("TeamTypes") {
        let value = ini.string("TeamTypes", &key, 499).unwrap_or_default();
        let team = TeamType::from_line(&key, &value);
        if world.team_types.alloc(team).is_err() {
            break;
        }
    }
    debug_assert!(
        !world.team_types.is_empty() || ini.entries("Teams").is_empty(),
        "the old [Teams] format isn't ported"
    );
}

impl World {
    /// The team the house would make next: of its team types that may have
    /// another team (an autocreate one only once alerted), the one of
    /// highest priority, halved unless the house has any of its members'
    /// kinds about; the first of equals.
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::Suggested_New_Team, HOUSE.CPP
    /// HouseClass::Suggested_New_Team
    pub(crate) fn suggested_new_team(&self, house: House, alertcheck: bool) -> Option<usize> {
        let state = &self.houses[house as usize];
        let alerted = state.is_alerted && alertcheck;
        let (utypes, itypes) = (state.uscan, state.iscan);
        let mut best = None;
        let mut bestvalue = 0;
        for (id, ttype) in self.team_types.iter() {
            let limit = if alerted || !ttype.is_autocreate {
                ttype.max_allowed
            } else {
                0
            };
            if ttype.house != Some(house) || self.teams_of_type(id) >= usize::from(limit) {
                continue;
            }
            let (mut uneeded, mut ineeded) = (0u64, 0u64);
            for &(member, _) in &ttype.members {
                match member {
                    MemberType::Infantry(c) => ineeded |= 1 << c.id,
                    MemberType::Unit(c) => uneeded |= 1 << c.id,
                    MemberType::Aircraft(_) => {}
                }
            }
            let value = if ineeded & itypes != 0 || uneeded & utypes != 0 {
                ttype.recruit_priority
            } else {
                ttype.recruit_priority / 2
            };
            if best.is_none() || bestvalue < value {
                bestvalue = value;
                best = Some(id);
            }
        }
        best
    }

    /// How many teams of this type there are (C++ `TeamClass::Number`).
    pub(crate) fn teams_of_type(&self, team_type: usize) -> usize {
        self.teams.values().filter(|t| t.class == team_type).count()
    }

    /// The team type with this name (case-insensitive), if any.
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::As_Pointer
    pub fn team_type_named(&self, name: &str) -> Option<usize> {
        self.team_types
            .iter()
            .find(|(_, t)| t.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_type_line_is_read_field_by_field() {
        let mut t = TeamType::new("nod7");
        t.fill_in("BadGuy,1,0,0,0,0,7,1,0,0,2,E1:2,E3:1,3,Move:4,Guard:1,Loop:0,0,0");
        assert_eq!(t.house, Some(House::Bad));
        assert!(t.is_round_about);
        assert_eq!(t.recruit_priority, 7);
        assert_eq!(t.max_allowed, 1);
        assert_eq!(t.members.len(), 2);
        assert!(matches!(t.members[0], (MemberType::Infantry(c), 2) if c.name == "E1"));
        assert_eq!(t.missions.len(), 3);
        assert_eq!(t.missions[0].mission, Some(TeamMission::Move));
        assert_eq!(t.missions[0].argument, 4);
        assert_eq!(t.missions[2].mission, Some(TeamMission::Loop));
        assert!(!t.is_reinforcable);
        assert!(!t.is_prebuilt);
    }

    #[test]
    fn unknown_member_types_are_dropped_and_names_cut_to_eight() {
        let mut t = TeamType::new("averylongname");
        t.fill_in("GoodGuy,0,0,0,0,0,7,0,0,0,2,XYZ:3,TRAN:1,1,Move:0");
        assert_eq!(t.name, "averylon");
        assert_eq!(t.members.len(), 1);
        assert!(matches!(t.members[0], (MemberType::Aircraft(c), 1) if c.name == "TRAN"));
        assert!(t.is_reinforcable && t.is_prebuilt);
    }
}

/// A team under way.
///
/// port: TEAM.H TeamClass
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Team {
    /// Its team type (C++ `Class`).
    pub class: usize,
    pub house: House,
    /// Members of each of the type's kinds (C++ `Quantity`).
    pub quantity: [u8; MAX_TEAM_CLASSCOUNT],
    /// The members changed: strength needs working out again (C++
    /// `IsAltered`).
    pub is_altered: bool,
    /// Sets out at the next turn whatever its strength (C++
    /// `IsForcedActive`).
    pub is_forced_active: bool,
    pub is_full_strength: bool,
    pub is_under_strength: bool,
    /// Gathering again after a change of strength (C++ `IsReforming`).
    pub is_reforming: bool,
    /// Waiting for stragglers (C++ `IsLagging`).
    pub is_lagging: bool,
    /// Under way on its missions (C++ `IsMoving`).
    pub is_moving: bool,
    /// Has set out at some time (C++ `IsHasBeen`).
    pub is_has_been: bool,
    /// Takes up the next mission at its next turn (C++ `IsNextMission`).
    pub is_next_mission: bool,
    /// The members' middle cell, 0 for none (C++ `Center`), and the
    /// member's cell nearest the target (C++ `ObjectiveCenter`).
    pub center: CellNumber,
    pub objective_center: CellNumber,
    /// What it is going for now, and what its mission is going for (C++
    /// `Target`, `MissionTarget`).
    pub target: Option<Target>,
    pub mission_target: Option<Target>,
    /// The first member; the rest follow through [`crate::foot::Foot`]'s
    /// `member` (C++ `Member`).
    pub member: Option<ObjectRef>,
    /// How many members, and their risk summed (C++ `Total`, `Risk`).
    pub total: i32,
    pub risk: i32,
    /// The step of the mission list under way, -1 before the first (C++
    /// `CurrentMission`).
    pub current_mission: i32,
    /// When a timed mission is over (C++ `TimeOut`).
    pub time_out: Countdown,
    /// Holding back after giving up its members (C++ `Suspended`,
    /// `SuspendTimer`).
    pub suspended: bool,
    pub suspend_timer: Countdown,
}

impl World {
    /// A new team of the type, for its house, if there may be another
    /// (always while the scenario loads, or a trigger makes it).
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::Create_One_Of, TEAM.CPP
    /// TeamClass::TeamClass
    pub(crate) fn create_one_of(&mut self, team_type: usize) -> Option<usize> {
        let ttype = &self.team_types[team_type];
        if self.scenario_init == 0
            && self.teams_of_type(team_type) >= usize::from(ttype.max_allowed)
        {
            return None;
        }
        // A team type without a house has the original reach for house -1.
        let house = ttype.house?;
        self.new_team(team_type, house)
    }

    /// `new TeamClass`: a team of the type for the house, not yet with
    /// members. None if every slot is taken.
    ///
    /// port: TEAM.CPP TeamClass::TeamClass
    pub(crate) fn new_team(&mut self, team_type: usize, house: House) -> Option<usize> {
        let frame = self.frame;
        let team = Team {
            class: team_type,
            house,
            quantity: [0; MAX_TEAM_CLASSCOUNT],
            is_altered: true,
            is_forced_active: false,
            is_full_strength: false,
            is_under_strength: true,
            is_reforming: false,
            is_lagging: false,
            is_moving: false,
            is_has_been: false,
            is_next_mission: true,
            center: 0,
            objective_center: 0,
            target: None,
            mission_target: None,
            member: None,
            total: 0,
            risk: 0,
            current_mission: -1,
            time_out: Countdown::new(frame, 0),
            suspended: false,
            suspend_timer: Countdown::new(frame, 0),
        };
        self.teams.alloc(team).ok()
    }

    /// Deletes every team of the type.
    ///
    /// port: TEAMTYPE.CPP TeamTypeClass::Destroy_All_Of
    pub(crate) fn destroy_all_of(&mut self, team_type: usize) {
        let mut index = 0;
        while index < self.teams.len() {
            let id = self.teams.ids()[index];
            if self.teams[id].class == team_type {
                self.delete_team(id);
            } else {
                index += 1;
            }
        }
    }

    /// Deletes a team, letting its members go.
    ///
    /// Not ported yet: deleting a reinforcement's one-off team type with
    /// its last team.
    ///
    /// port: TEAM.CPP TeamClass::~TeamClass
    pub(crate) fn delete_team(&mut self, id: usize) {
        while let Some(member) = self.teams[id].member {
            self.team_remove(id, member, None);
        }
        let class = self.teams[id].class;
        self.teams.free(id);
        // A reinforcement's own team type goes with its last team.
        if self.team_types[class].is_transient && !self.teams.values().any(|t| t.class == class) {
            self.team_types.free(class);
        }
    }

    /// Every team's turn, in order. A team that goes during its turn has
    /// the next one skip its turn, as in the original.
    ///
    /// port: LOGIC.CPP LogicClass::AI (the teams)
    pub(crate) fn teams_ai(&mut self) {
        let mut index = 0;
        while index < self.teams.len() {
            let id = self.teams.ids()[index];
            self.team_ai(id);
            index += 1;
        }
    }

    /// A soldier, vehicle or aircraft leaves any team it is in.
    ///
    /// port: FOOT.CPP FootClass::Detach_All, FootClass::Limbo (the team)
    pub(crate) fn leave_team(&mut self, object: ObjectRef) {
        if matches!(
            object,
            ObjectRef::Infantry(_) | ObjectRef::Unit(_) | ObjectRef::Aircraft(_)
        ) && let Some(team) = self.foot(object).team
        {
            self.team_remove(team, object, None);
        }
    }

    /// The team's members, first to last.
    pub(crate) fn team_members(&self, id: usize) -> Vec<ObjectRef> {
        let mut members = Vec::new();
        let mut cursor = self.teams[id].member;
        while let Some(m) = cursor {
            members.push(m);
            cursor = self.foot(m).member;
        }
        members
    }

    /// Off the map: a soldier isn't down on it until placed.
    pub(crate) fn in_limbo(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(i) => self.units[i].is_in_limbo,
            ObjectRef::Aircraft(i) => self.aircraft[i].is_in_limbo,
            ObjectRef::Infantry(i) => !self.infantry[i].foot.is_down,
            _ => false,
        }
    }

    /// Leptons from an object to a target, or to coordinate 0 for none.
    fn distance_to_opt(&self, object: ObjectRef, target: Option<Target>) -> i32 {
        match target {
            Some(t) => self.distance_to(object, t),
            None => distance(self.center_coord_of(object), 0),
        }
    }

    /// Cells from an object's cell to `cell` (C++ `Distance(CELL)`).
    fn cell_distance_to(&self, object: ObjectRef, cell: CellNumber) -> i32 {
        crate::shroud::cell_distance(coord_cell(self.center_coord_of(object)), cell)
    }

    pub(crate) fn team_class(&self, id: usize) -> &TeamType {
        &self.team_types[self.teams[id].class]
    }

    /// A new target for the team's mission: members going for the old one
    /// stop and guard; the team goes for the new one at once unless busy
    /// with something else.
    ///
    /// port: TEAM.CPP TeamClass::Assign_Mission_Target
    fn assign_mission_target(&mut self, id: usize, new_target: Option<Target>) {
        let old = self.teams[id].mission_target;
        for unit in self.team_members(id) {
            let tar = self.tar_com_of(unit) == old;
            let nav = self.nav_com_of(unit) == old;
            if tar || nav {
                self.assign_mission(unit, Mission::Guard);
                if nav {
                    self.assign_destination(unit, None);
                }
                if tar {
                    self.assign_target(unit, None);
                }
            }
        }
        let target = self.teams[id].target;
        let retarget = target == old || !self.target_legal(target);
        let team = &mut self.teams[id];
        if retarget {
            team.target = new_target;
        }
        team.mission_target = new_target;
    }

    /// A team's turn: work out its strength after any change; falling
    /// below it while under way, fall back towards the house's least
    /// threatened unarmed building; at full strength (or forced), set out;
    /// recruit while gathering (or, for the computer's reinforcable teams,
    /// while short); take up the next mission when due, and carry on with
    /// the current one; or, not yet under way, gather.
    ///
    /// port: TEAM.CPP TeamClass::AI
    pub(crate) fn team_ai(&mut self, id: usize) {
        let frame = self.frame;
        let human = self.is_human(self.teams[id].house);
        let old_under = self.teams[id].is_under_strength;
        if self.teams[id].suspended {
            if !self.teams[id].suspend_timer.expired(frame) {
                return;
            }
            self.teams[id].suspended = false;
        }

        if self.teams[id].is_altered {
            let class = self.team_class(id);
            let desired: i32 = class.members.iter().map(|&(_, n)| i32::from(n)).sum();
            let reinforcable = class.is_reinforcable;
            let team = &mut self.teams[id];
            if team.total != 0 {
                team.is_full_strength = team.total == desired;
                team.is_under_strength = if human {
                    false
                } else if reinforcable {
                    team.total <= desired / 3
                } else {
                    !team.is_has_been
                };
                team.is_altered = false;
            } else {
                team.is_under_strength = true;
                team.is_full_strength = false;
                team.center = 0;
                if human || team.is_has_been {
                    self.delete_team(id);
                    return;
                }
            }
            let team = &mut self.teams[id];
            if old_under != team.is_under_strength {
                team.is_reforming = true;
            }
        }

        // Beaten while under way: fall back to regroup.
        if self.teams[id].is_moving && self.teams[id].is_under_strength {
            let team = &mut self.teams[id];
            team.is_moving = false;
            team.current_mission = -1;
            if team.total != 0 {
                let (center, objective) = self.calc_center(id);
                let team = &mut self.teams[id];
                (team.center, team.objective_center) = (center, objective);
                let house = team.house;
                let mut dest = center;
                let mut max = i32::MAX;
                let first = team.member.expect("a team with members has a first");
                for b in self.buildings.ids().to_vec() {
                    let building = &self.buildings[b];
                    if building.is_in_limbo
                        || building.house != house
                        || building.class().primary != WEAPON_NONE
                    {
                        continue;
                    }
                    let cell = coord_cell(self.center_coord_of(ObjectRef::Building(b)));
                    let mut dist = crate::shroud::cell_distance(cell, center)
                        * (self.cell_threat(cell, house) + 1);
                    if building.class().name == "FIX" {
                        dist >>= 1;
                    }
                    if dist < max {
                        let safe =
                            self.safety_point(first, i32::from(center), i32::from(cell), 2, 4);
                        if safe != -1 {
                            max = dist;
                            dest = safe as CellNumber;
                        }
                    }
                }
                self.teams[id].target = Some(Target::Cell(dest));
                self.coordinate_move(id);
                return;
            }
            self.teams[id].center = 0;
        }

        // At full strength, or forced: set out, the soldiers gesturing.
        let team = &self.teams[id];
        if !team.is_moving && (team.is_full_strength || team.is_forced_active) {
            let team = &mut self.teams[id];
            team.is_moving = true;
            team.is_has_been = true;
            team.is_under_strength = false;
            let initiate = team.is_reforming || team.is_forced_active;
            let doaction = if self.rand.irandom(1, 2) == 1 {
                td_data::DO_GESTURE1
            } else {
                td_data::DO_GESTURE2
            };
            for unit in self.team_members(id) {
                if let ObjectRef::Infantry(i) = unit
                    && !self.in_limbo(unit)
                {
                    self.infantry_do_action(i, doaction, false);
                }
                if initiate {
                    self.foot_mut(unit).is_initiated = true;
                }
            }
            let team = &mut self.teams[id];
            team.current_mission = -1;
            team.is_next_mission = true;
            team.is_forced_active = false;
        }

        let team = &self.teams[id];
        if team.is_reforming || team.is_moving || team.center == 0 {
            let (center, objective) = self.calc_center(id);
            let team = &mut self.teams[id];
            (team.center, team.objective_center) = (center, objective);
        }

        // Recruit while gathering, or (the computer's reinforcable teams)
        // while short.
        let team = &self.teams[id];
        let class = self.team_class(id);
        if !team.is_moving || (!team.is_full_strength && class.is_reinforcable && !human) {
            for index in 0..class.members.len() {
                let (_, desired) = self.team_class(id).members[index];
                if self.teams[id].quantity[index] < desired {
                    self.team_recruit(id, index);
                }
            }
        }

        let team = &self.teams[id];
        if team.member.is_none() && team.is_has_been {
            self.delete_team(id);
            return;
        }

        // The next mission.
        let team = &self.teams[id];
        if team.is_moving && !team.is_reforming && team.is_next_mission {
            let team = &mut self.teams[id];
            team.is_next_mission = false;
            team.current_mission += 1;
            let current = team.current_mission as usize;
            let Some(&step) = self.team_class(id).missions.get(current) else {
                self.delete_team(id);
                return;
            };
            let team = &mut self.teams[id];
            team.time_out =
                Countdown::new(frame, step.argument * crate::logic::TICKS_PER_SECOND * 6);
            team.target = None;
            let target = match step.mission {
                Some(TeamMission::MoveCell) => Some(Target::Cell(step.argument as CellNumber)),
                Some(TeamMission::Move | TeamMission::Unload) => {
                    if step.argument < crate::trigger::WAYPT_COUNT as i32 {
                        // A negative argument still counts as a waypoint,
                        // and the original reads before the start of its
                        // waypoint list. In the real game that memory holds
                        // zeros, so the team heads for cell 0 (seen with
                        // SCG07EA's `Move:-16`).
                        let cell = usize::try_from(step.argument).map_or(0, |w| self.waypoints[w]);
                        debug_assert!(cell >= 0, "a team sent to a missing waypoint isn't ported");
                        Some(Target::Cell(cell as CellNumber))
                    } else {
                        raw_target(step.argument)
                    }
                }
                Some(TeamMission::AttackTarCom) => raw_target(step.argument),
                _ => None,
            };
            self.assign_mission_target(id, target);
        }

        // The current mission.
        let team = &self.teams[id];
        if team.member.is_some() && team.is_moving && !team.is_reforming && !team.is_under_strength
        {
            if !self.target_legal(self.teams[id].target) {
                self.teams[id].target = self.teams[id].mission_target;
            }
            let current = self.teams[id].current_mission as usize;
            let step = self.team_class(id).missions[current];
            let threat = match step.mission {
                Some(TeamMission::AttackBase) => Some(crate::combat::THREAT_BUILDINGS),
                Some(TeamMission::AttackUnits) => {
                    Some(crate::combat::THREAT_VEHICLES | crate::combat::THREAT_INFANTRY)
                }
                Some(TeamMission::AttackCivilians) => Some(crate::combat::THREAT_CIVILIANS),
                Some(TeamMission::AttackTarCom | TeamMission::Rampage) => {
                    Some(crate::combat::THREAT_NORMAL)
                }
                _ => None,
            };
            if let Some(threat) = threat {
                if !self.target_legal(self.teams[id].mission_target) {
                    let first = self.teams[id].member.expect("checked above");
                    let target = self.greatest_threat(first, threat);
                    self.assign_mission_target(id, target);
                    if !self.target_legal(self.teams[id].mission_target) {
                        self.teams[id].is_next_mission = true;
                    }
                }
                self.coordinate_attack(id);
            } else {
                match step.mission {
                    Some(TeamMission::DefendBase | TeamMission::Move | TeamMission::Retreat) => {
                        self.coordinate_move(id)
                    }
                    Some(TeamMission::Unload) => self.coordinate_unload(id),
                    Some(TeamMission::Guard) => {
                        self.coordinate_regroup(id);
                    }
                    Some(TeamMission::Loop) => {
                        let team = &mut self.teams[id];
                        team.current_mission = step.argument - 1;
                        team.is_next_mission = true;
                    }
                    _ => {}
                }
            }
            // The timed missions end when their time is up.
            if matches!(
                step.mission,
                Some(
                    TeamMission::AttackBase
                        | TeamMission::AttackUnits
                        | TeamMission::AttackCivilians
                        | TeamMission::Rampage
                        | TeamMission::DefendBase
                        | TeamMission::Unload
                        | TeamMission::Retreat
                        | TeamMission::Guard
                )
            ) && self.teams[id].time_out.expired(frame)
            {
                self.teams[id].is_next_mission = true;
            }
        } else if self.teams[id].is_moving {
            let regrouped = self.coordinate_regroup(id);
            self.teams[id].is_reforming = !regrouped;
        } else {
            self.coordinate_move(id);
        }
    }

    /// Adds an object to the team, as one of the kind `typeindex` (or its
    /// own kind): not one that is dead, in limbo (but while the scenario
    /// loads), talking by radio, another house's, busy with a mission of
    /// its own, or in a team of equal or higher priority; and only while
    /// the team wants more of its kind. It leaves any other team.
    ///
    /// port: TEAM.CPP TeamClass::Add
    pub(crate) fn team_add(
        &mut self,
        id: usize,
        object: ObjectRef,
        typeindex: Option<usize>,
    ) -> bool {
        let house = self.teams[id].house;
        if self.strength_of(object) == 0
            || (self.in_limbo(object) && self.scenario_init == 0)
            || self.radio_of(object).is_some()
            || self.owner_of(object) != Some(house)
            || self.is_stuck(object)
        {
            return false;
        }
        let old = self.foot(object).team;
        if old == Some(id) {
            return true;
        }
        if matches!(
            self.missions(object).and_then(|m| m.current),
            Some(
                Mission::Sticky
                    | Mission::Sleep
                    | Mission::GuardArea
                    | Mission::Hunt
                    | Mission::Harvest
            )
        ) {
            return false;
        }
        let priority = self.team_class(id).recruit_priority;
        if let Some(old) = old
            && self.team_types[self.teams[old].class].recruit_priority >= priority
        {
            return false;
        }
        let index = typeindex.unwrap_or_else(|| self.member_type_index(id, object));
        let class = self.team_class(id);
        // An object of no wanted kind reads past the counts, as in the
        // original; no member list holds one.
        let Some(&(_, desired)) = class.members.get(index) else {
            debug_assert!(false, "adding an unwanted kind to a team isn't ported");
            return false;
        };
        if self.teams[id].quantity[index] >= desired {
            return false;
        }
        if let Some(old) = old {
            self.team_remove(old, object, None);
        }
        let risk = self.risk_of(object);
        let team = &mut self.teams[id];
        team.quantity[index] += 1;
        let first = team.member;
        team.member = Some(object);
        team.total += 1;
        team.risk += risk;
        let foot = self.foot_mut(object);
        foot.is_initiated = first.is_none();
        foot.member = first;
        foot.team = Some(id);
        if self.teams[id].center == 0 {
            let (center, objective) = self.calc_center(id);
            let team = &mut self.teams[id];
            (team.center, team.objective_center) = (center, objective);
        }
        self.teams[id].is_altered = true;
        true
    }

    /// Which of the team type's kinds an object is (the count of kinds if
    /// none).
    fn member_type_index(&self, id: usize, object: ObjectRef) -> usize {
        let class = self.team_class(id);
        class
            .members
            .iter()
            .position(|&(kind, _)| match (kind, object) {
                (MemberType::Infantry(c), ObjectRef::Infantry(i)) => c.id == self.infantry[i].itype,
                (MemberType::Unit(c), ObjectRef::Unit(i)) => c.id == self.units[i].utype,
                (MemberType::Aircraft(c), ObjectRef::Aircraft(i)) => c.id == self.aircraft[i].atype,
                _ => false,
            })
            .unwrap_or(class.members.len())
    }

    /// Takes an object out of the team. If no member left has joined up,
    /// the first counts as joined and the centre is worked out again.
    ///
    /// port: TEAM.CPP TeamClass::Remove
    pub(crate) fn team_remove(&mut self, id: usize, object: ObjectRef, typeindex: Option<usize>) {
        if self.foot(object).team != Some(id) {
            return;
        }
        let index = typeindex.unwrap_or_else(|| self.member_type_index(id, object));
        if index < self.team_class(id).members.len() {
            self.teams[id].quantity[index] -= 1;
        }
        let mut initiated = false;
        let mut prev: Option<ObjectRef> = None;
        let mut curr = self.teams[id].member;
        let mut found = false;
        while let Some(c) = curr {
            if found && initiated {
                break;
            }
            if c == object {
                let next = self.foot(c).member;
                match prev {
                    Some(p) => self.foot_mut(p).member = next,
                    None => self.teams[id].member = next,
                }
                let foot = self.foot_mut(c);
                foot.member = None;
                foot.team = None;
                curr = next;
                found = true;
                let risk = self.risk_of(object);
                let team = &mut self.teams[id];
                team.total -= 1;
                team.risk -= risk;
                continue;
            }
            initiated |= self.foot(c).is_initiated;
            prev = curr;
            curr = self.foot(c).member;
        }
        if !initiated && let Some(first) = self.teams[id].member {
            self.foot_mut(first).is_initiated = true;
            self.teams[id].center = 0;
        }
        self.teams[id].is_altered = true;
    }

    /// Looks for the house's soldiers or vehicles of the kind to join the
    /// team, until it has as many as it wants. Returns how many joined.
    ///
    /// port: TEAM.CPP TeamClass::Recruit
    fn team_recruit(&mut self, id: usize, typeindex: usize) -> i32 {
        let (kind, desired) = self.team_class(id).members[typeindex];
        let house = self.teams[id].house;
        let mut added = 0;
        if desired <= self.teams[id].quantity[typeindex] {
            return 0;
        }
        match kind {
            MemberType::Infantry(c) => {
                for i in self.infantry.ids().to_vec() {
                    let s = &self.infantry[i];
                    if s.house == house
                        && s.itype == c.id
                        && self.team_add(id, ObjectRef::Infantry(i), Some(typeindex))
                    {
                        added += 1;
                    }
                    if self.teams[id].quantity[typeindex] >= desired {
                        break;
                    }
                }
            }
            MemberType::Unit(c) => {
                for u in self.units.ids().to_vec() {
                    let unit = &self.units[u];
                    if unit.house == house
                        && unit.utype == c.id
                        && self.team_add(id, ObjectRef::Unit(u), Some(typeindex))
                    {
                        added += 1;
                        // Its passengers too (none can join: they are in
                        // limbo).
                        for passenger in self.units[u].cargo.clone() {
                            self.team_add(id, passenger, None);
                        }
                    }
                    if self.teams[id].quantity[typeindex] >= desired {
                        break;
                    }
                }
            }
            // Aircraft are never recruited.
            MemberType::Aircraft(_) => {}
        }
        added
    }

    /// An enemy's object is no longer there to go for.
    ///
    /// port: TEAM.CPP TeamClass::Detach
    pub(crate) fn team_detach(&mut self, id: usize, target: Target) {
        let team = &mut self.teams[id];
        if team.target == Some(target) {
            team.target = None;
        }
        if team.mission_target == Some(target) {
            team.mission_target = None;
        }
    }

    /// The middle of the joined members' cells, and the cell of the member
    /// nearest the team's target; 0 for none.
    ///
    /// port: TEAM.CPP TeamClass::Calc_Center
    fn calc_center(&self, id: usize) -> (CellNumber, CellNumber) {
        let target = self.teams[id].target;
        let (mut x, mut y, mut quantity) = (0i32, 0i32, 0i32);
        let mut dist = i32::MAX;
        let mut obj_center = 0;
        for unit in self.team_members(id) {
            if self.foot(unit).is_initiated && !self.in_limbo(unit) {
                let c = coord_cell(self.center_coord_of(unit));
                let d = self.distance_to_opt(unit, target);
                if d < dist {
                    dist = d;
                    obj_center = c;
                }
                x += i32::from(c) & 63;
                y += i32::from(c) >> 6;
                quantity += 1;
            }
        }
        let center = if quantity != 0 {
            ((y / quantity) * 64 + x / quantity) as CellNumber
        } else {
            0
        };
        (center, obj_center)
    }

    /// A member was hurt by an enemy: a team under way (unless suicidal)
    /// turns on the attacker, unless already going for an armed enemy that
    /// can reach the team.
    ///
    /// port: TEAM.CPP TeamClass::Took_Damage
    pub(crate) fn team_took_damage(&mut self, id: usize, source: Option<ObjectRef>) {
        if self.team_class(id).is_suicide || !self.teams[id].is_moving {
            return;
        }
        let Some(source) = source else {
            return;
        };
        let team = &self.teams[id];
        let Some(first) = team.member else {
            return;
        };
        if self.team_members(id).contains(&source) || matches!(first, ObjectRef::Aircraft(_)) {
            return;
        }
        let new = Some(Target::Object(source));
        if team.target == new {
            return;
        }
        if self.target_legal(team.target)
            && let Some(Target::Object(o)) = team.target
            && World::is_techno(o)
            && self.weapons_of(o).0 != WEAPON_NONE
            && self.in_range_coord(o, cell_coord(team.center), 0)
        {
            return;
        }
        self.teams[id].target = new;
    }

    /// Sends the joined members to attack the team's target, or moves on
    /// to the next mission without one.
    ///
    /// port: TEAM.CPP TeamClass::Coordinate_Attack
    fn coordinate_attack(&mut self, id: usize) {
        if !self.target_legal(self.teams[id].target) {
            self.teams[id].target = self.teams[id].mission_target;
        }
        let target = self.teams[id].target;
        if !self.target_legal(target) {
            self.teams[id].is_next_mission = true;
            return;
        }
        for unit in self.team_members(id) {
            self.coordinate_conscript(id, unit);
            if self.foot(unit).is_initiated && !self.in_limbo(unit) {
                let mission = self.missions(unit).and_then(|m| m.current);
                if !matches!(
                    mission,
                    Some(Mission::Attack | Mission::Enter | Mission::Capture)
                ) {
                    self.assign_mission(unit, Mission::Attack);
                    self.assign_target(unit, None);
                    self.assign_destination(unit, None);
                }
                // (Not in the original: with long guns, first things first.)
                if self.tar_com_of(unit) != target && !self.is_fighting_danger(unit) {
                    self.assign_target(unit, target);
                }
            }
        }
    }

    /// Gathers the joined members at the team's centre: strays move back,
    /// the rest guard. Returns whether all are gathered.
    ///
    /// port: TEAM.CPP TeamClass::Coordinate_Regroup
    fn coordinate_regroup(&mut self, id: usize) -> bool {
        let mut retval = true;
        for unit in self.team_members(id) {
            self.coordinate_conscript(id, unit);
            if self.foot(unit).is_initiated && !self.in_limbo(unit) {
                let center = self.teams[id].center;
                let mission = self.missions(unit).and_then(|m| m.current);
                if self.cell_distance_to(unit, center) > STRAY_DISTANCE
                    && (mission != Some(Mission::GuardArea)
                        || !self.target_legal(self.tar_com_of(unit)))
                {
                    let nav = self.nav_com_of(unit);
                    if mission != Some(Mission::Move)
                        || !self.target_legal(nav)
                        || crate::shroud::cell_distance(self.target_cell(nav), center)
                            > STRAY_DISTANCE
                    {
                        self.assign_mission(unit, Mission::Move);
                        self.assign_destination(unit, Some(Target::Cell(center)));
                    }
                    retval = false;
                } else {
                    self.foot_mut(unit).is_initiated = true;
                    if mission != Some(Mission::GuardArea) {
                        self.assign_mission(unit, Mission::Guard);
                        self.assign_destination(unit, None);
                    }
                }
            }
        }
        retval
    }

    /// Moves the team to its target: stragglers first catch up with the
    /// leader; then each joined member near the centre heads for the
    /// target, and one there with no destination goes idle. Arrived (or
    /// with no target), the next mission.
    ///
    /// port: TEAM.CPP TeamClass::Coordinate_Move
    fn coordinate_move(&mut self, id: usize) {
        let mut finished = true;
        if !self.target_legal(self.teams[id].target) {
            self.teams[id].target = self.teams[id].mission_target;
        }
        let target = self.teams[id].target;
        if self.target_legal(target) {
            if !self.lagging_units(id) {
                for unit in self.team_members(id) {
                    self.coordinate_conscript(id, unit);
                    if !self.foot(unit).is_initiated || self.in_limbo(unit) {
                        continue;
                    }
                    let aircraft = matches!(unit, ObjectRef::Aircraft(_));
                    let center = self.teams[id].center;
                    if !aircraft && self.cell_distance_to(unit, center) > STRAY_DISTANCE {
                        self.teams[id].is_lagging = true;
                        finished = false;
                    } else {
                        let next_is_move = {
                            let class = self.team_class(id);
                            let next = (self.teams[id].current_mission + 1) as usize;
                            class.missions.get(next).and_then(|m| m.mission)
                                == Some(TeamMission::Move)
                        };
                        let flying =
                            matches!(unit, ObjectRef::Aircraft(a) if self.aircraft[a].altitude > 0);
                        if self.distance_to_opt(unit, target) / 0x100 > STRAY_DISTANCE
                            || (flying && !next_is_move)
                        {
                            if self.missions(unit).and_then(|m| m.current) != Some(Mission::Move) {
                                self.assign_mission(unit, Mission::Move);
                            }
                            if self.nav_com_of(unit) != target {
                                let mut target = target;
                                // A helicopter heads for a clear landing zone.
                                if let ObjectRef::Aircraft(a) = unit
                                    && !self.aircraft[a].class().is_fixed_wing
                                    && !self.is_lz_clear(a, target)
                                {
                                    target = self.new_lz(a, target, true);
                                }
                                self.assign_destination(unit, target);
                            }
                            finished = false;
                        } else if self.missions(unit).and_then(|m| m.current) == Some(Mission::Move)
                            && !self.target_legal(self.nav_com_of(unit))
                        {
                            self.enter_idle_mode(unit);
                        }
                    }
                }
            } else {
                finished = false;
            }
        }
        if finished && self.teams[id].is_moving {
            self.teams[id].is_next_mission = true;
        }
    }

    /// While the team waits for stragglers: each far from the member
    /// nearest the target heads there, the rest guard. Returns whether any
    /// is still far.
    ///
    /// port: TEAM.CPP TeamClass::Lagging_Units
    fn lagging_units(&mut self, id: usize) -> bool {
        if !self.teams[id].is_lagging {
            return false;
        }
        let mut lag = false;
        let objective = self.teams[id].objective_center;
        for unit in self.team_members(id) {
            if self.in_limbo(unit) {
                continue;
            }
            if self.cell_distance_to(unit, objective) > STRAY_DISTANCE {
                let nav = self.nav_com_of(unit);
                if self.missions(unit).and_then(|m| m.current) != Some(Mission::Move)
                    || !self.target_legal(nav)
                    || crate::shroud::cell_distance(self.target_cell(nav), objective)
                        > STRAY_DISTANCE
                {
                    self.assign_mission(unit, Mission::Move);
                    self.assign_destination(unit, Some(Target::Cell(objective)));
                }
                lag = true;
            } else {
                self.assign_mission(unit, Mission::Guard);
                self.assign_destination(unit, None);
            }
        }
        self.teams[id].is_lagging = lag;
        lag
    }

    /// Has the transports unload at the target; done when none carries
    /// anything. A loaned transport leaves the team to unload, and (its
    /// link to the next member gone) the rest wait for the next turn.
    ///
    /// port: TEAM.CPP TeamClass::Coordinate_Unload
    fn coordinate_unload(&mut self, id: usize) {
        let mut finished = true;
        let target = self.teams[id].target;
        for unit in self.team_members(id) {
            self.coordinate_conscript(id, unit);
            if !self.foot(unit).is_initiated || self.in_limbo(unit) {
                continue;
            }
            let (carrying, loaner) = match unit {
                ObjectRef::Unit(u) => (!self.units[u].cargo.is_empty(), self.units[u].is_a_loaner),
                ObjectRef::Aircraft(a) => (
                    !self.aircraft[a].cargo.is_empty(),
                    self.aircraft[a].is_a_loaner,
                ),
                _ => (false, false),
            };
            if !carrying {
                continue;
            }
            finished = false;
            if loaner {
                self.team_remove(id, unit, None);
                self.commence(unit);
                self.assign_mission(unit, Mission::Unload);
                self.assign_destination(unit, target);
                break;
            }
            if self.missions(unit).and_then(|m| m.current) != Some(Mission::Unload) {
                self.assign_mission(unit, Mission::Unload);
                self.assign_destination(unit, target);
            }
        }
        if finished {
            self.teams[id].is_next_mission = true;
        }
    }

    /// A member that hasn't joined up yet heads for the team's centre, and
    /// joins once there.
    ///
    /// port: TEAM.CPP TeamClass::Coordinate_Conscript
    fn coordinate_conscript(&mut self, id: usize, unit: ObjectRef) {
        if self.foot(unit).is_initiated || self.in_limbo(unit) {
            return;
        }
        let center = self.teams[id].center;
        if self.cell_distance_to(unit, center) > STRAY_DISTANCE {
            if !self.target_legal(self.nav_com_of(unit)) {
                self.assign_mission(unit, Mission::Move);
                self.assign_target(unit, None);
                self.assign_destination(unit, Some(Target::Cell(center)));
            }
        } else {
            self.foot_mut(unit).is_initiated = true;
        }
    }

    /// A cell to fall back to: the first one the object could enter on
    /// widening rings beyond `dst`, on the side away from `src`; -1 if
    /// none.
    ///
    /// port: FINDPATH.CPP FootClass::Safety_Point
    fn safety_point(&self, object: ObjectRef, src: i32, dst: i32, start: i32, max: i32) -> i32 {
        use crate::path::adjacent;
        let dir: FacingType = ((crate::path::cell_facing(src, dst) ^ 4) + 7) & 7;
        let enterable = |cell: i32| self.can_enter_cell(object, cell) == MoveType::Ok;
        for dist in start..max {
            let mut next = dst;
            for _ in 0..dist {
                next = adjacent(next, dir);
            }
            if dir & 1 != 0 {
                for _ in 0..dist << 1 {
                    next = adjacent(next, (dir + 3) & 7);
                    if enterable(next) {
                        return next;
                    }
                }
            } else {
                for _ in 0..dist {
                    next = adjacent(next, (dir + 2) & 7);
                    if enterable(next) {
                        return next;
                    }
                }
                for _ in 0..dist {
                    next = adjacent(next, (dir + 4) & 7);
                    if enterable(next) {
                        return next;
                    }
                }
            }
        }
        -1
    }
}

/// A target given as the original's raw number (kind and value): only
/// cells are known to scenarios.
fn raw_target(value: i32) -> Option<Target> {
    raw_target_value(value)
}

/// A target as the original numbers it: its kind (C++ `KindType`) in the
/// top bits, and a cell or an object's heap slot in the low twelve. None
/// for `TARGET_NONE`.
///
/// port: TARGET.H Build_Target, Target_Kind, Target_Value
pub(crate) fn raw_target_value(value: i32) -> Option<Target> {
    let index = (value & 0xFFF) as usize;
    let object = match value >> 12 {
        0 => return None,
        1 => return Some(Target::Cell(index as CellNumber)),
        2 => ObjectRef::Unit(index),
        3 => ObjectRef::Infantry(index),
        4 => ObjectRef::Building(index),
        5 => ObjectRef::Terrain(index),
        6 => ObjectRef::Aircraft(index),
        8 => ObjectRef::Bullet(index),
        9 => ObjectRef::Anim(index),
        kind => {
            debug_assert!(false, "targets of kind {kind} aren't ported");
            return None;
        }
    };
    Some(Target::Object(object))
}

/// The number the original gives a target (see [`raw_target_value`]).
///
/// port: TARGET.H Build_Target, each class's As_Target
pub(crate) fn target_value(target: Option<Target>) -> i32 {
    let (kind, index) = match target {
        None => return 0,
        Some(Target::Cell(cell)) => (1, usize::from(cell)),
        Some(Target::Object(o)) => match o {
            ObjectRef::Unit(i) => (2, i),
            ObjectRef::Infantry(i) => (3, i),
            ObjectRef::Building(i) => (4, i),
            ObjectRef::Terrain(i) => (5, i),
            ObjectRef::Aircraft(i) => (6, i),
            ObjectRef::Bullet(i) => (8, i),
            ObjectRef::Anim(i) => (9, i),
        },
    };
    kind << 12 | index as i32
}
