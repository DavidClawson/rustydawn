//! Which scenario is loading, for the handful of rules that only apply to one
//! mission.

use td_formats::Profile;

use crate::house::House;

/// The scenario number and variant (from its file name, `SC` + side + number +
/// direction + variant, e.g. `SCG08EB`) and the player's house (from its INI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScenarioInfo {
    /// `[Basic] Player`, GoodGuy if absent or unknown. Its "act like" house is
    /// itself outside the Jurassic missions, which aren't ported.
    pub player: House,
    /// 0 when the name doesn't follow the pattern.
    pub number: u16,
    /// 0 for A, 1 for B, and so on.
    pub variant: u8,
    /// `E` or `W`, the side of the world map it was picked from (C++
    /// `ScenDir`); 0 when the name doesn't follow the pattern.
    pub direction: u8,
    /// The share of the last mission's money the player starts with
    /// (`[Basic] CarryOverMoney`, a percentage, 100 if absent), as a
    /// fraction of 256 (C++ `CarryOverPercent`).
    pub carry_over_percent: u32,
    /// The most money carried over, or -1 for no limit (`[Basic]
    /// CarryOverCap`).
    pub carry_over_cap: i32,
    /// How far up the build tree the scenario reaches: its number, up to
    /// 15; past that `[Basic] BuildLevel`; for a custom map (loaded from a
    /// file) `[Basic] BuildLevel`, or 98 (C++ `BuildLevel`).
    pub build_level: u32,
    /// The scenario's file name, up to eight characters, for the
    /// Remaster's fixes to single scenarios (C++ `ScenarioName`).
    name: [u8; 8],
    /// Not in the original: the options the map is always played with.
    #[serde(default)]
    pub rules: crate::fog::Rules,
}

impl ScenarioInfo {
    /// A custom map's: the same, but its build level is `[Basic]
    /// BuildLevel`, or 98 without one.
    ///
    /// port: INI.CPP Read_Scenario_Ini_File (`BuildLevel`)
    pub fn new_custom(name: &str, ini: &Profile) -> Self {
        let mut info = Self::new(name, ini);
        info.build_level = ini.int("Basic", "BuildLevel", 98) as u32;
        info
    }

    /// port: INI.CPP Read_Scenario_Ini (the `Player`, `CarryOverMoney` and
    /// `CarryOverCap` keys, `BuildLevel`), SCENARIO.CPP Set_Scenario_Name
    /// (the name pattern)
    pub fn new(name: &str, ini: &Profile) -> Self {
        let player = ini
            .string("Basic", "Player", 127)
            .and_then(|p| House::from_name(&p))
            .unwrap_or(House::Good);
        let bytes = name.as_bytes();
        let number = name
            .get(3..5)
            .and_then(|n| n.parse().ok())
            .unwrap_or_default();
        let variant = bytes
            .get(6)
            .map(|v| v.to_ascii_uppercase().saturating_sub(b'A'))
            .unwrap_or_default();
        let direction = bytes.get(5).map(u8::to_ascii_uppercase).unwrap_or_default();
        let percent = ini.int("Basic", "CarryOverMoney", 100);
        let mut stored = [0; 8];
        for (to, from) in stored.iter_mut().zip(bytes) {
            *to = *from;
        }
        let mut info = Self {
            player,
            number,
            variant,
            direction,
            carry_over_percent: crate::fixed::cardinal_to_fixed(100, percent as u32),
            carry_over_cap: ini.int("Basic", "CarryOverCap", -1),
            build_level: 0,
            name: stored,
            rules: crate::fog::Rules::of_map(ini),
        };
        // Three later missions need level 15 whatever their INI says.
        info.build_level = if number <= 15 {
            u32::from(number)
        } else if ["scg30ea", "scg90ea", "scb22ea"]
            .iter()
            .any(|n| info.is_named(n))
        {
            15
        } else {
            ini.int("Basic", "BuildLevel", i32::from(number)) as u32
        };
        info
    }

    /// Whether the scenario's file name is `name`, ignoring case (C++
    /// `_stricmp(ScenarioName, name) == 0`).
    pub fn is_named(&self, name: &str) -> bool {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(8);
        self.name[..len].eq_ignore_ascii_case(name.as_bytes())
    }

    /// A GDI single-player mission with this number and variant.
    pub fn is_gdi(&self, number: u16, variant: u8) -> bool {
        self.player == House::Good && self.number == number && self.variant == variant
    }

    /// A Nod single-player mission with this number and variant.
    pub fn is_nod(&self, number: u16, variant: u8) -> bool {
        self.player == House::Bad && self.number == number && self.variant == variant
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_number_variant_and_player() {
        let ini = Profile::new(b"[Basic]\r\nPlayer=BadGuy\r\n");
        let info = ScenarioInfo::new("SCB10EA", &ini);
        assert_eq!(info.player, House::Bad);
        assert_eq!((info.number, info.variant), (10, 0));
        assert!(info.is_nod(10, 0));
        assert!(!info.is_gdi(10, 0));

        let info = ScenarioInfo::new("SCG08EB", &Profile::new(b""));
        assert_eq!(info.player, House::Good);
        assert!(info.is_gdi(8, 1));
    }
}
