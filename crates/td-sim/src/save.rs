//! What a saved game needs that serde can't derive: references into the
//! static tables, saved as their place in the table, and arrays longer
//! than serde's 32, saved as lists.

use td_data::{
    AIRCRAFT, AircraftType, BUILDINGS, BuildingType, INFANTRY, InfantryType, UNITS, UnitType,
};

/// A type from one of the static tables, saved as its place in the table.
pub(crate) trait InTable: Sized + 'static {
    const WHAT: &'static str;
    fn table() -> &'static [Self];

    fn index(&'static self) -> u16 {
        Self::table()
            .iter()
            .position(|t| std::ptr::eq(t, self))
            .expect("a type from its table") as u16
    }

    fn at(index: u16) -> Result<&'static Self, String> {
        Self::table()
            .get(usize::from(index))
            .ok_or_else(|| format!("no {} {index}", Self::WHAT))
    }
}

impl InTable for BuildingType {
    const WHAT: &'static str = "building type";
    fn table() -> &'static [Self] {
        &BUILDINGS
    }
}

impl InTable for UnitType {
    const WHAT: &'static str = "vehicle type";
    fn table() -> &'static [Self] {
        &UNITS
    }
}

impl InTable for InfantryType {
    const WHAT: &'static str = "infantry type";
    fn table() -> &'static [Self] {
        &INFANTRY
    }
}

impl InTable for AircraftType {
    const WHAT: &'static str = "aircraft type";
    fn table() -> &'static [Self] {
        &AIRCRAFT
    }
}

/// A `&'static` type from a table, saved as its place in the table.
pub(crate) mod table {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use super::InTable;

    pub fn serialize<S: Serializer, T: InTable>(
        class: &&'static T,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.serialize_u16(class.index())
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: InTable>(
        d: D,
    ) -> Result<&'static T, D::Error> {
        T::at(u16::deserialize(d)?).map_err(D::Error::custom)
    }
}

/// A [`crate::factory::Product`] or [`crate::team::MemberType`] as saved:
/// its kind and its place in that kind's table.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) enum SavedType {
    Infantry(u16),
    Unit(u16),
    Building(u16),
    Aircraft(u16),
}

impl From<crate::factory::Product> for SavedType {
    fn from(p: crate::factory::Product) -> Self {
        use crate::factory::Product;
        match p {
            Product::Infantry(t) => Self::Infantry(t.index()),
            Product::Unit(t) => Self::Unit(t.index()),
            Product::Building(t) => Self::Building(t.index()),
            Product::Aircraft(t) => Self::Aircraft(t.index()),
        }
    }
}

impl TryFrom<SavedType> for crate::factory::Product {
    type Error = String;
    fn try_from(s: SavedType) -> Result<Self, String> {
        Ok(match s {
            SavedType::Infantry(i) => Self::Infantry(InTable::at(i)?),
            SavedType::Unit(i) => Self::Unit(InTable::at(i)?),
            SavedType::Building(i) => Self::Building(InTable::at(i)?),
            SavedType::Aircraft(i) => Self::Aircraft(InTable::at(i)?),
        })
    }
}

impl From<crate::team::MemberType> for SavedType {
    fn from(m: crate::team::MemberType) -> Self {
        use crate::team::MemberType;
        match m {
            MemberType::Infantry(t) => Self::Infantry(t.index()),
            MemberType::Unit(t) => Self::Unit(t.index()),
            MemberType::Aircraft(t) => Self::Aircraft(t.index()),
        }
    }
}

impl TryFrom<SavedType> for crate::team::MemberType {
    type Error = String;
    fn try_from(s: SavedType) -> Result<Self, String> {
        Ok(match s {
            SavedType::Infantry(i) => Self::Infantry(InTable::at(i)?),
            SavedType::Unit(i) => Self::Unit(InTable::at(i)?),
            SavedType::Aircraft(i) => Self::Aircraft(InTable::at(i)?),
            SavedType::Building(i) => return Err(format!("a building ({i}) in a team")),
        })
    }
}

/// A boxed array of any length, saved as a list.
pub(crate) mod boxed_array {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub fn serialize<S: Serializer, T: Serialize, const N: usize>(
        array: &[T; N],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.collect_seq(array.iter())
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
        d: D,
    ) -> Result<Box<[T; N]>, D::Error> {
        let list = Vec::<T>::deserialize(d)?.into_boxed_slice();
        let len = list.len();
        list.try_into()
            .map_err(|_| D::Error::custom(format!("{len} entries, not {N}")))
    }
}

/// A list of arrays of any length, each saved as a list.
pub(crate) mod arrays {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub fn serialize<S: Serializer, T: Serialize, const N: usize>(
        arrays: &[[T; N]],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.collect_seq(arrays.iter().map(|a| a.as_slice()))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
        d: D,
    ) -> Result<Vec<[T; N]>, D::Error> {
        Vec::<Vec<T>>::deserialize(d)?
            .into_iter()
            .map(|list| {
                let len = list.len();
                list.try_into()
                    .map_err(|_| D::Error::custom(format!("{len} entries, not {N}")))
            })
            .collect()
    }
}
