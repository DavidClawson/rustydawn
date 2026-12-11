//! Going on from one campaign mission to the next: which scenario files the
//! next mission can be, the money carried over, and the mission's briefing
//! text.
//!
//! After a win the original shows the score screen, then the map of the
//! world, where the player picks the next mission from one to three
//! countries (`Map_Selection`). Each choice is a direction (east or west)
//! and a variant (A to D) of the next mission's number, from a fixed table.
//! GDI's mission 15 and Nod's 13 end the campaign instead.
//!
//! Not ported yet: skipping GDI's mission 7 when the airstrip was blown up
//! in mission 6, and removing the building sabotaged in mission 6 from
//! mission 7 (the commando's demolition charge, which records it, isn't
//! ported); carrying over the nuke's pieces (nor are they).
//!
//! port: SCENARIO.CPP Do_Win, MAPSEL.CPP Map_Selection (CountryArray),
//! INI.CPP Set_Scenario_Name, Read_Scenario_Ini (the carry-over money and
//! the briefing text)

use td_formats::Profile;

use crate::fixed::fixed_to_cardinal;
use crate::house::House;
use crate::scenario::ScenarioInfo;
use crate::world::World;

/// A direction: east, west, or either at random.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dir {
    E,
    W,
    Any,
}

/// A variant: A to D, or any that exists, at random.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Var {
    A,
    B,
    C,
    Any,
}

/// One row of the map's table: after this mission, coming from the east
/// or the west, how many countries can be picked, and the direction and
/// variant of the mission each one leads to.
struct Country {
    choices: [u8; 2],
    dir: [[Dir; 3]; 2],
    var: [[Var; 3]; 2],
}

const fn country(choices: [u8; 2], dir: [[Dir; 3]; 2], var: [[Var; 3]; 2]) -> Country {
    Country { choices, dir, var }
}

use Dir::{Any as DN, E as DE, W as DW};
use Var::{A as VA, Any as VN, B as VB, C as VC};

const NONE3D: [Dir; 3] = [DN, DN, DN];
const NONE3V: [Var; 3] = [VN, VN, VN];

/// GDI's rows (0 is never used), then Nod's from its mission 1: the
/// original's 27-row table, without the screen's colours and shapes.
///
/// port: MAPSEL.CPP CountryArray (Choices, CountryDir, CountryVariant)
const COUNTRIES: [Country; 27] = [
    country([0, 0], [NONE3D, NONE3D], [NONE3V, NONE3V]),
    // GDI
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([3, 3], [[DW, DW, DE], NONE3D], [[VA, VB, VA], NONE3V]),
    country(
        [2, 2],
        [[DE, DE, DN], [DW, DW, DN]],
        [[VA, VA, VN], [VA, VB, VN]],
    ),
    country(
        [2, 2],
        [[DE, DE, DN], [DE, DE, DN]],
        [[VA, VA, VN], [VA, VA, VN]],
    ),
    country(
        [2, 2],
        [[DE, DE, DN], [DE, DE, DN]],
        [[VA, VA, VN], [VA, VA, VN]],
    ),
    country([2, 2], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([3, 1], [[DE, DE, DE], NONE3D], [[VA, VB, VC], NONE3V]),
    // Nod
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([3, 1], [[DE, DE, DE], NONE3D], [[VA, VB, VC], NONE3V]),
    country([3, 1], [[DE, DE, DE], NONE3D], [[VA, VB, VC], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([2, 1], [[DE, DE, DN], NONE3D], [[VA, VB, VN], NONE3V]),
    country([1, 1], [[DE, DN, DN], NONE3D], [[VA, VN, VN], NONE3V]),
    country([3, 1], [[DE, DE, DE], NONE3D], [[VA, VB, VC], NONE3V]),
];

/// How many countries the map offers after mission `number` of `player`'s
/// campaign, picked from the east (or west, `west`) of the last map; 0 when
/// there's no map: after the last mission, or for a map that isn't a
/// numbered GDI or Nod mission.
///
/// port: MAPSEL.CPP Map_Selection (the checks at its start)
pub fn map_choices(player: House, number: u16, west: bool) -> usize {
    let (row, last) = match player {
        House::Good => (usize::from(number), 15),
        House::Bad => (usize::from(number) + 14, 13),
        _ => return 0,
    };
    if number == 0 || number >= last {
        return 0;
    }
    usize::from(COUNTRIES[row].choices[usize::from(west)])
}

/// The scenario files the next mission can be, in the map's order: the
/// player picks one. Empty when the campaign ends here (GDI's mission 15,
/// Nod's 13), or for a map that isn't a numbered GDI or Nod mission.
///
/// `exists` says whether a scenario file is there; `pick` is the
/// original's `Random_Pick(low, high)`, for a choice left to chance (none
/// of the campaign's own can be reached that way).
///
/// port: SCENARIO.CPP Do_Win, MAPSEL.CPP Map_Selection (the choice),
/// INI.CPP Set_Scenario_Name
pub fn next_missions(
    info: &ScenarioInfo,
    exists: &dyn Fn(&str) -> bool,
    pick: &mut dyn FnMut(i32, i32) -> i32,
) -> Vec<String> {
    let number = usize::from(info.number);
    let (side, row, last) = match info.player {
        House::Good => ('G', number, 15),
        House::Bad => ('B', number + 14, 13),
        _ => return Vec::new(),
    };
    if number == 0 || number >= last {
        return Vec::new();
    }
    let from = usize::from(info.direction == b'W');
    let country = &COUNTRIES[row];
    let next = info.number + 1;
    if country.choices[from] == 0 {
        // No map: the same direction and variant again.
        let dir = if from == 1 { Dir::W } else { Dir::E };
        let var = [Var::A, Var::B, Var::C]
            .get(usize::from(info.variant))
            .copied()
            .unwrap_or(Var::Any);
        return vec![scenario_name(side, next, dir, var, exists, pick)];
    }
    (0..usize::from(country.choices[from]))
        .map(|i| {
            let (dir, var) = (country.dir[from][i], country.var[from][i]);
            scenario_name(side, next, dir, var, exists, pick)
        })
        .collect()
}

/// A mission's scenario file name, e.g. `SCG04WB`. Either direction is
/// picked at random; any variant, at random among those whose files exist
/// (`X` if none does).
///
/// port: INI.CPP Set_Scenario_Name
fn scenario_name(
    side: char,
    number: u16,
    dir: Dir,
    var: Var,
    exists: &dyn Fn(&str) -> bool,
    pick: &mut dyn FnMut(i32, i32) -> i32,
) -> String {
    let dir = match dir {
        Dir::E => 'E',
        Dir::W => 'W',
        Dir::Any => {
            if pick(0, 1) == 0 {
                'W'
            } else {
                'E'
            }
        }
    };
    let var = match var {
        Var::A => 'A',
        Var::B => 'B',
        Var::C => 'C',
        Var::Any => {
            let count = (b'A'..=b'D')
                .take_while(|&v| exists(&format!("SC{side}{number:02}{dir}{}.INI", v as char)))
                .count() as i32;
            if count == 0 {
                'X'
            } else {
                (b'A' + pick(0, count - 1) as u8) as char
            }
        }
    };
    format!("SC{side}{number:02}{dir}{var}")
}

/// A mission's movies (`[Basic]`'s keys, `x` for none), without `.VQA`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Movies {
    /// `Intro`: before the briefing.
    pub intro: String,
    /// `Brief`: the briefing.
    pub brief: String,
    /// `Action`: as the mission starts.
    pub action: String,
    /// `Win` and `Lose`: after the mission.
    pub win: String,
    pub lose: String,
    /// `Theme`: the music the action movie leads into (C++
    /// `TransitTheme`), `No Theme` if absent.
    pub theme: String,
}

impl Movies {
    /// port: INI.CPP Read_Scenario_Ini (IntroMovie, BriefMovie, WinMovie,
    /// LoseMovie, ActionMovie, TransitTheme)
    pub fn from_ini(ini: &Profile) -> Self {
        // The buffers are _MAX_FNAME + _MAX_EXT bytes.
        let movie = |key| ini.string("Basic", key, 512).unwrap_or_else(|| "x".into());
        Self {
            intro: movie("Intro"),
            brief: movie("Brief"),
            action: movie("Action"),
            win: movie("Win"),
            lose: movie("Lose"),
            theme: ini
                .string("Basic", "Theme", 512)
                .unwrap_or_else(|| "No Theme".into()),
        }
    }

    /// The movies played as mission `info` starts, in order; with
    /// `briefing` false (a replay) a campaign mission's briefing is left
    /// out. GDI's first mission has an intro too; Nod's first has the
    /// choose-sides introduction instead. `chose_side` is for a new game
    /// begun by choosing a side, which has just played GDI's first
    /// briefing: the 1995 game doesn't play it again. (The Remaster, which
    /// has no choosing, always plays it.)
    ///
    /// port: SCENARIO.CPP Start_Scenario
    pub fn at_start(&self, info: &ScenarioInfo, briefing: bool, chose_side: bool) -> Vec<String> {
        let mut out = Vec::new();
        if info.number < 20 {
            if info.number != 1 || info.player == House::Good {
                out.push(self.intro.clone());
            }
            let briefed = chose_side && info.number == 1 && info.player == House::Good;
            if briefing && !briefed {
                out.push(self.brief.clone());
            }
        } else {
            out.push(self.brief.clone());
        }
        out.push(self.action.clone());
        out.retain(|m| !m.is_empty() && !m.eq_ignore_ascii_case("x"));
        out
    }
}

/// A mission's objective, as the briefing box shows it: the lines of its
/// `[Briefing]` section, or else of its own section of `MISSION.INI`, each
/// followed by a space, in the original's 512-byte buffer.
///
/// port: INI.CPP Read_Scenario_Ini (BriefingText)
pub fn briefing_text(ini: &Profile, missions: Option<&Profile>, name: &str) -> String {
    const SIZE: usize = 512;
    let read = |profile: &Profile, section: &str| {
        let mut text = String::new();
        for index in 1.. {
            let room = SIZE - text.len() - 1;
            if room == 0 {
                break;
            }
            match profile.string(section, &index.to_string(), room) {
                Some(line) if !line.is_empty() => {
                    text.push_str(&line);
                    text.push(' ');
                }
                _ => break,
            }
        }
        text.truncate(SIZE - 1);
        text
    };
    let text = read(ini, "Briefing");
    if !text.is_empty() {
        return text;
    }
    missions
        .map(|m| read(m, &name.to_ascii_uppercase()))
        .unwrap_or_default()
}

impl World {
    /// The money the player takes on to the next mission: their credits
    /// (stored Tiberium stays behind).
    ///
    /// port: SCENARIO.CPP Do_Win (`CarryOverMoney = PlayerPtr->Credits`)
    pub fn carry_over_money(&self) -> i32 {
        self.credits[self.scenario.player as usize]
    }

    /// Adds money carried over from the last mission to the player's
    /// credits: the share this mission's `CarryOverMoney` allows (100% if
    /// it doesn't say; most missions give 0), up to its `CarryOverCap`.
    ///
    /// port: INI.CPP Read_Scenario_Ini (`carryover`)
    pub fn add_carry_over(&mut self, money: i32) {
        let info = &self.scenario;
        let share = fixed_to_cardinal(money as u32, info.carry_over_percent) as i32;
        let carry = match info.carry_over_cap {
            -1 => share,
            cap => share.min(cap),
        };
        self.credits[info.player as usize] += carry;
        self.initial_credits[info.player as usize] += carry;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str, player: &str) -> ScenarioInfo {
        let ini = Profile::new(format!("[Basic]\r\nPlayer={player}\r\n").as_bytes());
        ScenarioInfo::new(name, &ini)
    }

    fn next(name: &str, player: &str) -> Vec<String> {
        next_missions(&info(name, player), &|_| true, &mut |low, _| low)
    }

    #[test]
    fn missions_start_with_their_movies() {
        let ini =
            Profile::new(b"[Basic]\r\nIntro=GDI1\r\nBrief=GDI1B\r\nAction=LANDING\r\nWin=x\r\n");
        let movies = Movies::from_ini(&ini);
        assert_eq!(movies.win, "x");
        assert_eq!(movies.lose, "x");
        assert_eq!(
            movies.at_start(&info("SCG01EA", "GoodGuy"), true, false),
            ["GDI1", "GDI1B", "LANDING"]
        );
        // After choosing GDI, its first briefing isn't played again.
        assert_eq!(
            movies.at_start(&info("SCG01EA", "GoodGuy"), true, true),
            ["GDI1", "LANDING"]
        );
        // Nod's first mission has no intro; a replay has no briefing.
        assert_eq!(
            movies.at_start(&info("SCB01EA", "BadGuy"), true, false),
            ["GDI1B", "LANDING"]
        );
        assert_eq!(
            movies.at_start(&info("SCB01EA", "BadGuy"), true, true),
            ["GDI1B", "LANDING"]
        );
        assert_eq!(
            movies.at_start(&info("SCG02EA", "GoodGuy"), false, false),
            ["GDI1", "LANDING"]
        );
        // Past the campaign: the briefing, replay or not, and no intro.
        assert_eq!(
            movies.at_start(&info("SCG30EA", "GoodGuy"), false, false),
            ["GDI1B", "LANDING"]
        );
        assert!(
            Movies::from_ini(&Profile::new(b""))
                .at_start(&info("SCG02EA", "GoodGuy"), true, false)
                .is_empty()
        );
    }

    #[test]
    fn the_map_offers_the_tables_choices() {
        assert_eq!(map_choices(House::Good, 1, false), 1);
        assert_eq!(map_choices(House::Good, 3, false), 3);
        assert_eq!(map_choices(House::Good, 9, false), 2);
        assert_eq!(map_choices(House::Good, 9, true), 1);
        assert_eq!(map_choices(House::Good, 14, false), 3);
        assert_eq!(map_choices(House::Good, 15, false), 0);
        assert_eq!(map_choices(House::Bad, 5, false), 3);
        assert_eq!(map_choices(House::Bad, 13, false), 0);
        assert_eq!(map_choices(House::Neutral, 1, false), 0);
        assert_eq!(map_choices(House::Good, 0, false), 0);
    }

    #[test]
    fn the_map_offers_the_next_mission_s_countries() {
        assert_eq!(next("SCG01EA", "GoodGuy"), ["SCG02EA"]);
        assert_eq!(
            next("SCG03EA", "GoodGuy"),
            ["SCG04WA", "SCG04WB", "SCG04EA"]
        );
        // From the east of mission 4 both countries lead to the same file.
        assert_eq!(next("SCG04EA", "GoodGuy"), ["SCG05EA", "SCG05EA"]);
        assert_eq!(next("SCG04WB", "GoodGuy"), ["SCG05WA", "SCG05WB"]);
        assert_eq!(
            next("SCG14EA", "GoodGuy"),
            ["SCG15EA", "SCG15EB", "SCG15EC"]
        );
        assert_eq!(next("SCB01EA", "BadGuy"), ["SCB02EA", "SCB02EB"]);
        assert_eq!(next("SCB12EA", "BadGuy"), ["SCB13EA", "SCB13EB", "SCB13EC"]);
    }

    #[test]
    fn the_campaign_ends_after_gdi_15_and_nod_13() {
        assert!(next("SCG15EB", "GoodGuy").is_empty());
        assert!(next("SCB13EC", "BadGuy").is_empty());
        assert!(next("WALLS", "GoodGuy").is_empty());
    }

    #[test]
    fn a_choice_left_to_chance_picks_among_the_files_there() {
        // GDI's row 9 from the west: one country, either way, any variant.
        let there = |name: &str| ["SCG10EA.INI", "SCG10EB.INI"].contains(&name);
        let mut picks = vec![1, 1];
        let names = next_missions(&info("SCG09WA", "GoodGuy"), &there, &mut |_, _| {
            picks.pop().unwrap()
        });
        assert_eq!(names, ["SCG10EB"]);
    }

    #[test]
    fn the_mission_says_how_much_money_carries_over() {
        let load = |basic: &str| {
            let ini = Profile::new(format!("[Basic]\r\nPlayer=GoodGuy\r\n{basic}").as_bytes());
            let mut world = World::for_scenario("SCG05EA", &ini, td_data::Theater::Temperate);
            world.credits[House::Good as usize] = 1000;
            world
        };
        let mut world = load("");
        world.add_carry_over(5000);
        assert_eq!(world.credits[House::Good as usize], 6000, "all of it");
        // 20% is 51/256 in the original's fixed point.
        let mut world = load("CarryOverMoney=20\r\n");
        world.add_carry_over(5000);
        assert_eq!(world.credits[House::Good as usize], 1996);
        let mut world = load("CarryOverMoney=0\r\n");
        world.add_carry_over(5000);
        assert_eq!(world.credits[House::Good as usize], 1000);
        let mut world = load("CarryOverCap=300\r\n");
        world.add_carry_over(5000);
        assert_eq!(world.credits[House::Good as usize], 1300);
        assert_eq!(world.carry_over_money(), 1300);
    }

    #[test]
    fn the_briefing_comes_from_the_scenario_or_mission_ini() {
        let own = Profile::new(b"[Briefing]\r\n1=Hold the line.\r\n2=Then advance.\r\n");
        assert_eq!(
            briefing_text(&own, None, "SCG01EA"),
            "Hold the line. Then advance. "
        );
        let none = Profile::new(b"[Basic]\r\n");
        let missions = Profile::new(b"[SCG02EA]\r\n1=Deploy the MCV.\r\n");
        assert_eq!(
            briefing_text(&none, Some(&missions), "scg02ea"),
            "Deploy the MCV. "
        );
        assert_eq!(briefing_text(&none, None, "SCG02EA"), "");
    }
}
