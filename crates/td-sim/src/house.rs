//! Houses (the sides) and their colour remap tables.
//!
//! The art is drawn in GDI's gold; remapping swaps the 16 colours from 176 to 191
//! for another side's.
//!
//! port: HDATA.CPP, HOUSE.CPP HouseClass::Remap_Table, CONST.CPP Remap*

/// port: DEFINES.H HousesType
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum House {
    Good,
    Bad,
    Neutral,
    /// "Special": the dinosaurs' side.
    Jp,
    Multi1,
    Multi2,
    Multi3,
    Multi4,
    Multi5,
    Multi6,
}

impl House {
    /// The house's bit in per-house masks: `1 << HousesType`.
    pub fn bit(self) -> u16 {
        1 << self as u16
    }

    /// The chance out of 256 that a new object of this house is a "lemon". It is 0
    /// for every house.
    ///
    /// port: HDATA.CPP HouseTypeClass (the `LEMON` field)
    pub fn lemon(self) -> i32 {
        0
    }

    pub const ALL: [House; 10] = [
        House::Good,
        House::Bad,
        House::Neutral,
        House::Jp,
        House::Multi1,
        House::Multi2,
        House::Multi3,
        House::Multi4,
        House::Multi5,
        House::Multi6,
    ];

    /// The name scenario files use.
    pub fn ini_name(self) -> &'static str {
        match self {
            House::Good => "GoodGuy",
            House::Bad => "BadGuy",
            House::Neutral => "Neutral",
            House::Jp => "Special",
            House::Multi1 => "Multi1",
            House::Multi2 => "Multi2",
            House::Multi3 => "Multi3",
            House::Multi4 => "Multi4",
            House::Multi5 => "Multi5",
            House::Multi6 => "Multi6",
        }
    }

    /// Case-insensitive, like the original's `stricmp`.
    ///
    /// port: HDATA.CPP HouseTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<House> {
        House::ALL
            .into_iter()
            .find(|h| h.ini_name().eq_ignore_ascii_case(name))
    }

    /// The remap table for this house's objects in a single-player game. `unit`
    /// is true for vehicles (other than the MCV and harvester) and infantry, false
    /// for buildings: Nod's vehicles are blue-grey but its buildings red.
    ///
    /// Not ported yet: "blushing" (the flash when a unit is hit) and the Jurassic
    /// missions' blue-grey Multi4.
    ///
    /// port: HOUSE.CPP HouseClass::Remap_Table (GameToPlay == GAME_NORMAL)
    pub fn remap(self, unit: bool) -> &'static Remap {
        if !unit && self == House::Bad {
            return &REMAP_RED;
        }
        match self {
            House::Good | House::Multi5 => &REMAP_GOLD,
            House::Bad | House::Multi1 => &REMAP_LTBLUE,
            House::Neutral | House::Jp => &REMAP_NONE,
            House::Multi2 => &REMAP_ORANGE,
            House::Multi3 => &REMAP_GREEN,
            House::Multi4 => &REMAP_BLUE,
            House::Multi6 => &REMAP_RED,
        }
    }
}

/// A 256-entry colour remap. The original's tables only differ in entries 176 to
/// 191, so they're stored as that run and expanded on lookup.
#[derive(Debug, PartialEq, Eq)]
pub struct Remap {
    pub name: &'static str,
    run: Option<[u8; 16]>,
}

impl Remap {
    pub fn get(&self, colour: u8) -> u8 {
        match self.run {
            Some(run) if (176..192).contains(&colour) => run[usize::from(colour - 176)],
            _ => colour,
        }
    }

    pub fn is_identity(&self) -> bool {
        self.run.is_none()
    }
}

/// GDI's gold: the art's own colours. RemapGold and RemapNone are both identity.
pub static REMAP_GOLD: Remap = Remap {
    name: "gold",
    run: None,
};
pub static REMAP_NONE: Remap = Remap {
    name: "none",
    run: None,
};
pub static REMAP_RED: Remap = Remap {
    name: "red",
    run: Some([
        127, 126, 125, 124, 122, 46, 120, 47, 125, 124, 123, 122, 42, 121, 120, 120,
    ]),
};
pub static REMAP_BLUE: Remap = Remap {
    name: "blue",
    run: Some([
        2, 119, 118, 135, 136, 138, 112, 12, 118, 135, 136, 137, 138, 139, 114, 112,
    ]),
};
pub static REMAP_ORANGE: Remap = Remap {
    name: "orange",
    run: Some([
        24, 25, 26, 27, 29, 31, 46, 47, 26, 27, 28, 29, 30, 31, 43, 47,
    ]),
};
pub static REMAP_GREEN: Remap = Remap {
    name: "green",
    run: Some([
        5, 165, 166, 167, 159, 142, 140, 199, 166, 167, 157, 3, 159, 143, 142, 141,
    ]),
};
pub static REMAP_LTBLUE: Remap = Remap {
    name: "ltblue",
    run: Some([
        161, 200, 201, 202, 204, 205, 206, 12, 201, 202, 203, 204, 205, 115, 198, 114,
    ]),
};

/// Each house's allies, one bit per house: itself, the houses its `Allies=`
/// line names, and for GDI with no such line, the neutral house.
///
/// port: HOUSE.CPP HouseClass::HouseClass (Make_Ally(house)),
/// HouseClass::Read_INI (Allies)
pub fn read_allies(ini: &td_formats::Profile) -> [u16; House::ALL.len()] {
    House::ALL.map(|house| {
        let mut allies = house.bit();
        let list = ini
            .string(house.ini_name(), "Allies", 127)
            .unwrap_or_default();
        if list.is_empty() {
            if house == House::Good {
                allies |= House::Neutral.bit();
            }
        } else {
            for name in td_formats::strtok(&list, ", \t") {
                if let Some(other) = House::from_name(name) {
                    allies |= other.bit();
                }
            }
        }
        allies
    })
}

/// Each house's starting money: `Credits` in its section, in hundreds.
///
/// port: HOUSE.CPP HouseClass::Read_INI (Credits)
pub fn read_credits(ini: &td_formats::Profile) -> [i32; House::ALL.len()] {
    House::ALL.map(|house| ini.int(house.ini_name(), "Credits", 0) * 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_case_insensitively() {
        for h in House::ALL {
            assert_eq!(House::from_name(h.ini_name()), Some(h));
        }
        assert_eq!(House::from_name("goodguy"), Some(House::Good));
        assert_eq!(House::from_name("Nod"), None);
    }

    #[test]
    fn nod_buildings_are_red_and_its_units_blue_grey() {
        assert_eq!(House::Bad.remap(false).name, "red");
        assert_eq!(House::Bad.remap(true).name, "ltblue");
        assert!(House::Good.remap(false).is_identity());
        assert!(House::Neutral.remap(true).is_identity());
    }

    #[test]
    fn remaps_only_touch_the_house_colour_run() {
        assert_eq!(REMAP_RED.get(175), 175);
        assert_eq!(REMAP_RED.get(176), 127);
        assert_eq!(REMAP_RED.get(191), 120);
        assert_eq!(REMAP_RED.get(192), 192);
        assert_eq!(REMAP_GOLD.get(180), 180);
    }
}
