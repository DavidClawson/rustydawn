//! The ground layer: every object on the ground, in the order it's drawn.
//!
//! port: LAYER.CPP LayerClass

use crate::coord::Coordinate;

/// Which object a layer entry refers to: its slot in the matching heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ObjectRef {
    Terrain(usize),
    Unit(usize),
    Infantry(usize),
    Building(usize),
    Aircraft(usize),
    Anim(usize),
    Bullet(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LayerEntry {
    /// The object's sort coordinate when it was added or last sorted.
    pub sort_y: Coordinate,
    pub object: ObjectRef,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

    /// [`Layer::sorted_add`], comparing with each entry's sort coordinate as
    /// it is now (`live`), as the original does, rather than as it was at
    /// the last sort.
    pub fn sorted_add_live(
        &mut self,
        sort_y: Coordinate,
        object: ObjectRef,
        live: impl Fn(ObjectRef) -> Coordinate,
    ) {
        let at = self
            .entries
            .iter()
            .position(|e| live(e.object) > sort_y)
            .unwrap_or(self.entries.len());
        self.entries.insert(at, LayerEntry { sort_y, object });
    }

    /// One bubble-sort pass with each object's current sort coordinate: an object
    /// that moved moves at most one place per call towards where it belongs,
    /// except that a single item can be carried along to the end. The game calls
    /// this once per tick, so the draw order lags behind movement, as in the
    /// original.
    ///
    /// port: LAYER.CPP LayerClass::Sort
    pub fn sort_pass(&mut self, sort_y: impl Fn(ObjectRef) -> Coordinate) {
        for entry in &mut self.entries {
            entry.sort_y = sort_y(entry.object);
        }
        for i in 0..self.entries.len().saturating_sub(1) {
            if self.entries[i + 1].sort_y < self.entries[i].sort_y {
                self.entries.swap(i, i + 1);
            }
        }
    }

    /// Takes an object out of the layer, keeping the others' order.
    ///
    /// port: LAYER.CPP LayerClass::Delete (through MapClass::Remove)
    pub fn remove(&mut self, object: ObjectRef) {
        if let Some(at) = self.entries.iter().position(|e| e.object == object) {
            self.entries.remove(at);
        }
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
    fn a_sort_pass_is_a_single_bubble_pass() {
        let mut layer = Layer::new();
        for (i, y) in [3u32, 1, 2, 0].into_iter().enumerate() {
            layer.entries.push(LayerEntry {
                sort_y: y,
                object: ObjectRef::Unit(i),
            });
        }
        let key = |o: ObjectRef| match o {
            ObjectRef::Unit(i) => [3, 1, 2, 0][i],
            _ => unreachable!(),
        };
        layer.sort_pass(key);
        let order: Vec<_> = layer.iter().map(|e| e.sort_y).collect();
        // The 3 is carried to the end; the 0 moves only one place.
        assert_eq!(order, [1, 2, 0, 3]);
        layer.sort_pass(key);
        assert_eq!(
            layer.iter().map(|e| e.sort_y).collect::<Vec<_>>(),
            [1, 0, 2, 3]
        );
    }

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
