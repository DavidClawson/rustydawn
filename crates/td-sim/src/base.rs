//! The computer's base plan: the buildings, and where, that its
//! construction yard puts back once they are gone.
//!
//! The scenario lists them in `[Base]`: `Count`, then `000=TYPE,coord` and
//! so on, the coordinate being where the building's upper-left corner goes.
//! Any computer house's construction yard works through the same list.
//!
//! port: BASE.H, BASE.CPP BaseClass

use td_data::BuildingType;
use td_formats::{Profile, atoi, strtok};

use crate::coord::Coordinate;
use crate::world::World;

/// One building of the plan.
///
/// port: BASE.H BaseNodeClass
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BaseNode {
    #[serde(with = "crate::save::table")]
    pub class: &'static BuildingType,
    pub coord: Coordinate,
}

/// Reads `[Base]`.
///
/// A missing entry is skipped (the original reuses whatever the last read
/// left in its buffer), and so is an unknown type (which the original
/// would crash on when it came to build it).
///
/// port: BASE.CPP BaseClass::Read_INI
pub fn read_ini(ini: &Profile) -> Vec<BaseNode> {
    let count = ini.int("Base", "Count", 0);
    let mut nodes = Vec::new();
    for i in 0..count {
        let key = format!("{i:03}");
        let Some(value) = ini.string("Base", &key, 127) else {
            debug_assert!(false, "[Base] has no {key}");
            continue;
        };
        let mut tokens = strtok(&value, ",");
        let Some(class) = tokens.next().and_then(BuildingType::from_name) else {
            debug_assert!(false, "[Base] {key} names no building: {value}");
            continue;
        };
        let coord = atoi(tokens.next().unwrap_or_default()) as Coordinate;
        nodes.push(BaseNode { class, coord });
    }
    nodes
}

impl World {
    /// The building standing where the plan has one, if it is the right
    /// kind: one whose corner is the node's, in the node's cell or
    /// overlapping it.
    ///
    /// Not ported: a cell keeps only three overlapping objects, so the
    /// original can miss a building when more overlap the corner cell.
    ///
    /// port: BASE.CPP BaseClass::Get_Building, BaseClass::Is_Built
    fn base_building(&self, node: &BaseNode) -> Option<usize> {
        self.buildings.iter().find_map(|(id, b)| {
            let covers = b.class().occupy.contains(&0) || b.class().overlap.contains(&0);
            (!b.is_in_limbo && b.coord == node.coord && b.btype == node.class.id && covers)
                .then_some(id)
        })
    }

    /// The first building of the plan that isn't standing (of the given
    /// kind, if one is given).
    ///
    /// port: BASE.CPP BaseClass::Next_Buildable
    pub(crate) fn next_buildable(&self, class: Option<&BuildingType>) -> Option<BaseNode> {
        self.base
            .iter()
            .filter(|n| class.is_none_or(|c| c.id == n.class.id))
            .find(|n| self.base_building(n).is_none())
            .copied()
    }
}
