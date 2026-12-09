//! The ground layer: every object on the ground, in the order it's drawn.
//!
//! port: LAYER.CPP LayerClass

use crate::coord::Coordinate;

/// Which object a layer entry refers to: an index into the matching list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectRef {
    Terrain(usize),
    Unit(usize),
    Infantry(usize),
    Building(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerEntry {
    /// The object's sort coordinate when it was added. Objects don't move while a
    /// scenario loads, so it doesn't go stale yet.
    pub sort_y: Coordinate,
    pub object: ObjectRef,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layer {
    entries: Vec<LayerEntry>,
}

impl Layer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts `object` before the first entry that sorts strictly after it, so
    /// entries with equal keys stay in the order they were added. Coordinates
    /// compare as unsigned 32-bit numbers: by y (the high word), then x.
    ///
    /// port: LAYER.CPP LayerClass::Sorted_Add
    pub fn sorted_add(&mut self, sort_y: Coordinate, object: ObjectRef) {
        let at = self
            .entries
            .iter()
            .position(|e| e.sort_y > sort_y)
            .unwrap_or(self.entries.len());
        self.entries.insert(at, LayerEntry { sort_y, object });
    }

    pub fn iter(&self) -> impl Iterator<Item = &LayerEntry> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_by_y_then_x_and_keeps_ties_in_order() {
        let mut layer = Layer::new();
        layer.sorted_add(0x0200_0100, ObjectRef::Unit(0));
        layer.sorted_add(0x0100_0900, ObjectRef::Unit(1));
        layer.sorted_add(0x0200_0100, ObjectRef::Building(0));
        layer.sorted_add(0x0200_0080, ObjectRef::Terrain(0));
        let order: Vec<_> = layer.iter().map(|e| e.object).collect();
        assert_eq!(
            order,
            [
                ObjectRef::Unit(1),
                ObjectRef::Terrain(0),
                ObjectRef::Unit(0),
                ObjectRef::Building(0),
            ]
        );
    }
}
