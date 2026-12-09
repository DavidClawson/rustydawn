//! Team types: the scenario's recipes for groups of units, each naming the
//! house, the kinds and numbers of soldiers, vehicles and aircraft wanted,
//! and a list of missions for the group to carry out.
//!
//! Not ported yet: the teams themselves (TEAM.CPP), which recruit members
//! and lead them through the missions, and the house making them.
//!
//! port: TEAMTYPE.H, TEAMTYPE.CPP

use td_data::{AircraftType, InfantryType, UnitType};
use td_formats::profile::{Profile, atoi, strtok};

use crate::house::House;
use crate::world::World;

/// How many team types a scenario may have (C++ `TEAMTYPE_MAX`).
pub const TEAMTYPE_MAX: usize = 60;

/// The most kinds of member a team type lists (C++ `MAX_TEAM_CLASSCOUNT`).
const MAX_TEAM_CLASSCOUNT: usize = 5;

/// A team's mission, in the order of the original's `TeamMissionType`.
///
/// port: TEAMTYPE.H TeamMissionType, TEAMTYPE.CPP TeamTypeClass::TMissions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    const ALL: [TeamMission; 12] = [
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberType {
    Infantry(&'static InfantryType),
    Unit(&'static UnitType),
    Aircraft(&'static AircraftType),
}

impl MemberType {
    /// The type named, looked up as soldiers, then vehicles, then aircraft,
    /// a later match winning.
    fn from_name(name: &str) -> Option<MemberType> {
        let mut found = InfantryType::from_name(name).map(MemberType::Infantry);
        if let Some(u) = UnitType::from_name(name) {
            found = Some(MemberType::Unit(u));
        }
        if let Some(a) = AircraftType::from_name(name) {
            found = Some(MemberType::Aircraft(a));
        }
        found
    }
}

/// One step of a team's mission list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamMissionStep {
    /// `None` for a name the game doesn't know.
    pub mission: Option<TeamMission>,
    /// A waypoint, a cell, a target, a step to loop back to, or a time in
    /// tenths of a minute, depending on the mission.
    pub argument: i32,
}

/// port: TEAMTYPE.H TeamTypeClass
#[derive(Debug, Clone, PartialEq, Eq)]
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
        let mut team = TeamType::new(&key);
        team.fill_in(&value);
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
    /// None yet: teams aren't ported.
    pub(crate) fn teams_of_type(&self, _team_type: usize) -> usize {
        0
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
