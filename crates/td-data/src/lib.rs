//! Static data tables ported from the original C++: terrain templates now; units,
//! infantry, buildings and weapons (`UDATA.CPP`, `IDATA.CPP`, `BDATA.CPP`, ...) in Phase 2.
//!
//! Large tables are generated from the C++ by scripts in `tools/`, so each row can be
//! traced back to its source and regenerated.

#[rustfmt::skip] // generated; see tools/gen_templates.py
mod templates;

pub use templates::TEMPLATES;

/// What a patch of ground is, for movement and building purposes.
///
/// port: DEFINES.H LandType
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LandType {
    Clear,
    Road,
    Water,
    /// Impassable rock.
    Rock,
    Wall,
    Tiberium,
    Beach,
}

/// A theater of operations: which art set a map uses.
///
/// port: DEFINES.H TheaterType, CONST.CPP Theaters[]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Theater {
    Desert,
    Jungle,
    Temperate,
    Winter,
}

impl Theater {
    pub const ALL: [Theater; 4] = [
        Theater::Desert,
        Theater::Jungle,
        Theater::Temperate,
        Theater::Winter,
    ];

    /// The name scenarios use, e.g. `TEMPERATE`.
    pub fn name(self) -> &'static str {
        ["DESERT", "JUNGLE", "TEMPERATE", "WINTER"][self as usize]
    }

    /// The archive and palette root, e.g. `TEMPERAT` (TEMPERAT.MIX, TEMPERAT.PAL).
    pub fn root(self) -> &'static str {
        ["DESERT", "JUNGLE", "TEMPERAT", "WINTER"][self as usize]
    }

    /// The file extension for this theater's art, e.g. `TEM`.
    pub fn suffix(self) -> &'static str {
        ["DES", "JUN", "TEM", "WIN"][self as usize]
    }

    /// Case-insensitive lookup by name; `None` if nothing matches.
    ///
    /// port: CONQUER.CPP Theater_From_Name
    pub fn from_name(name: &str) -> Option<Theater> {
        Theater::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }

    pub fn flag(self) -> Theaters {
        Theaters(1 << self as u8)
    }
}

/// A set of theaters, as a bit mask (`THEATERF_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Theaters(pub u8);

impl Theaters {
    pub const DESERT: Theaters = Theaters(1 << Theater::Desert as u8);
    pub const JUNGLE: Theaters = Theaters(1 << Theater::Jungle as u8);
    pub const TEMPERATE: Theaters = Theaters(1 << Theater::Temperate as u8);
    pub const WINTER: Theaters = Theaters(1 << Theater::Winter as u8);

    pub fn contains(self, theater: Theater) -> bool {
        self.0 & theater.flag().0 != 0
    }
}

/// A terrain template: a rectangle of map cells drawn from one art file
/// (`<name>.<theater suffix>`), e.g. a stretch of shoreline or a cliff.
///
/// port: CDATA.CPP TemplateTypeClass (the static data; the graphics are loaded separately)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateType {
    /// The template number stored in .BIN maps.
    pub id: u8,
    /// The INI name, which is also the art file's name.
    pub name: &'static str,
    pub theaters: Theaters,
    /// Size in cells.
    pub width: u8,
    pub height: u8,
    /// The ground type of most of its cells...
    pub land: LandType,
    /// ...and of the cells listed in `alt_icons`.
    pub alt_land: LandType,
    pub alt_icons: &'static [u8],
}

/// Clear ground. Cells whose template is [`TEMPLATE_NONE`] are drawn with it.
pub const TEMPLATE_CLEAR1: u8 = 0;
/// No template: the cell is clear ground.
pub const TEMPLATE_NONE: u8 = 255;

impl TemplateType {
    /// Looks up a template by number. `None` for [`TEMPLATE_NONE`] or an unknown number.
    pub fn get(id: u8) -> Option<&'static TemplateType> {
        TEMPLATES.get(usize::from(id))
    }

    /// Case-insensitive lookup by INI name.
    ///
    /// port: CDATA.CPP TemplateTypeClass::From_Name
    pub fn from_name(name: &str) -> Option<&'static TemplateType> {
        TEMPLATES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// The art file for this template in `theater`, if it exists there.
    pub fn file_name(&self, theater: Theater) -> Option<String> {
        self.theaters
            .contains(theater)
            .then(|| format!("{}.{}", self.name, theater.suffix()))
    }

    /// The number of cells it covers.
    pub fn cells(&self) -> usize {
        usize::from(self.width) * usize::from(self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_indexed_by_template_number() {
        for (i, t) in TEMPLATES.iter().enumerate() {
            assert_eq!(usize::from(t.id), i, "{}", t.name);
            assert!(
                t.alt_icons
                    .iter()
                    .all(|&icon| usize::from(icon) < t.cells()),
                "{}",
                t.name
            );
        }
        assert_eq!(TEMPLATES.len(), 216);
        assert_eq!(TemplateType::get(TEMPLATE_CLEAR1).unwrap().name, "CLEAR1");
        assert!(TemplateType::get(TEMPLATE_NONE).is_none());
    }

    #[test]
    fn theaters_and_file_names() {
        assert_eq!(Theater::from_name("temperate"), Some(Theater::Temperate));
        assert_eq!(Theater::from_name("TEMPERAT"), None);
        let w1 = TemplateType::from_name("w1").unwrap();
        assert_eq!(w1.file_name(Theater::Temperate).as_deref(), Some("W1.TEM"));
        assert_eq!(w1.file_name(Theater::Jungle), None);
    }
}
