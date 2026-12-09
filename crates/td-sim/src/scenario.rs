//! Which scenario is loading, for the handful of rules that only apply to one
//! mission.

use td_formats::Profile;

use crate::house::House;

/// The scenario number and variant (from its file name, `SC` + side + number +
/// direction + variant, e.g. `SCG08EB`) and the player's house (from its INI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenarioInfo {
    /// `[Basic] Player`, GoodGuy if absent or unknown. Its "act like" house is
    /// itself outside the Jurassic missions, which aren't ported.
    pub player: House,
    /// 0 when the name doesn't follow the pattern.
    pub number: u16,
    /// 0 for A, 1 for B, and so on.
    pub variant: u8,
}

impl ScenarioInfo {
    /// port: INI.CPP Read_Scenario_Ini (the `Player` key), SCENARIO.CPP
    /// Set_Scenario_Name (the name pattern)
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
        Self {
            player,
            number,
            variant,
        }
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
