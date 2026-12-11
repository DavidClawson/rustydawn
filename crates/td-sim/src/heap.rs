//! Fixed-size object heaps: where every unit, soldier, building and tree lives.
//!
//! An object's heap slot is its identity. The original encodes it into a TARGET
//! (`As_Target`), reports it to the GlyphX client as the object's ID, and reuses a
//! slot as soon as its object is deleted. Iteration (`Units.Ptr(i)` for `i` in
//! `0..Count()`) is in the order objects were allocated, not slot order, and that
//! order decides which object acts first each tick. Both are reproduced here.
//!
//! port: HEAP.CPP FixedHeapClass, FixedIHeapClass; HEAP.H TFixedIHeapClass

use std::ops::{Index, IndexMut};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Heap<T> {
    /// Every slot, used or not (C++ `Buffer` with `FreeFlag`).
    slots: Vec<Option<T>>,
    /// Slots freed with [`retire`](Self::retire): free, but their last object
    /// can still be read by indexing.
    retired: Vec<bool>,
    /// The used slots in allocation order (C++ `ActivePointers`).
    active: Vec<usize>,
}

impl<T> Heap<T> {
    /// A heap of `capacity` slots (C++ `Set_Heap`, with the `*_MAX` constants).
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: std::iter::repeat_with(|| None).take(capacity).collect(),
            retired: vec![false; capacity],
            active: Vec::new(),
        }
    }

    /// Stores `value` in the lowest free slot and returns that slot, or gives the
    /// value back if every slot is taken (the C++ `new` then returns NULL).
    ///
    /// port: HEAP.CPP FixedHeapClass::Allocate (`FreeFlag.First_False()`),
    /// FixedIHeapClass::Allocate (`ActivePointers.Add`)
    pub fn alloc(&mut self, value: T) -> Result<usize, T> {
        match (0..self.slots.len()).find(|&id| self.slots[id].is_none() || self.retired[id]) {
            Some(id) => {
                self.slots[id] = Some(value);
                self.retired[id] = false;
                self.active.push(id);
                Ok(id)
            }
            None => Err(value),
        }
    }

    /// Empties slot `id` and returns its object. The others keep their relative
    /// order in the active list.
    ///
    /// port: HEAP.CPP FixedIHeapClass::Free (`ActivePointers.Delete`)
    pub fn free(&mut self, id: usize) -> Option<T> {
        if *self.retired.get(id)? {
            return None;
        }
        let value = self.slots.get_mut(id)?.take()?;
        if let Some(at) = self.active.iter().position(|&a| a == id) {
            self.active.remove(at);
        }
        Some(value)
    }

    /// Frees slot `id` but leaves its object readable by indexing until the
    /// slot is reused, as a freed C++ object stays in memory. Something that
    /// still points at it (an aircraft left in a cell's list) reads what it
    /// last was.
    ///
    /// port: HEAP.CPP FixedIHeapClass::Free (the memory is left as it was)
    pub fn retire(&mut self, id: usize) {
        if self.get(id).is_none() {
            return;
        }
        self.retired[id] = true;
        if let Some(at) = self.active.iter().position(|&a| a == id) {
            self.active.remove(at);
        }
    }

    pub fn get(&self, id: usize) -> Option<&T> {
        if *self.retired.get(id)? {
            return None;
        }
        self.slots.get(id)?.as_ref()
    }

    pub fn get_mut(&mut self, id: usize) -> Option<&mut T> {
        if *self.retired.get(id)? {
            return None;
        }
        self.slots.get_mut(id)?.as_mut()
    }

    /// How many objects there are (C++ `Count()`).
    pub fn len(&self) -> usize {
        self.active.len()
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// The slots in use, in allocation order (C++ `Ptr(0..Count())`).
    pub fn ids(&self) -> &[usize] {
        &self.active
    }

    /// `(slot, object)` in allocation order.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &T)> {
        self.active.iter().map(|&id| (id, &self[id]))
    }

    /// The objects in allocation order.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.iter().map(|(_, value)| value)
    }
}

impl<T> Index<usize> for Heap<T> {
    type Output = T;

    /// The object in slot `id` (or a retired slot's last object); panics if
    /// the slot is empty.
    fn index(&self, id: usize) -> &T {
        self.slots[id]
            .as_ref()
            .unwrap_or_else(|| panic!("heap slot {id} is empty"))
    }
}

impl<T> IndexMut<usize> for Heap<T> {
    fn index_mut(&mut self, id: usize) -> &mut T {
        self.slots[id]
            .as_mut()
            .unwrap_or_else(|| panic!("heap slot {id} is empty"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_the_lowest_free_slot_and_keeps_allocation_order() {
        let mut heap = Heap::new(4);
        assert_eq!(heap.alloc('a'), Ok(0));
        assert_eq!(heap.alloc('b'), Ok(1));
        assert_eq!(heap.alloc('c'), Ok(2));
        assert_eq!(heap.free(0), Some('a'));
        assert_eq!(heap.free(0), None);
        // Slot 0 is reused, but 'd' acts after 'b' and 'c': it was allocated last.
        assert_eq!(heap.alloc('d'), Ok(0));
        assert_eq!(heap.ids(), &[1, 2, 0]);
        assert_eq!(heap.values().collect::<String>(), "bcd");
        assert_eq!(heap.len(), 3);
    }

    #[test]
    fn a_retired_slot_is_free_but_still_readable() {
        let mut heap = Heap::new(2);
        assert_eq!(heap.alloc('a'), Ok(0));
        assert_eq!(heap.alloc('b'), Ok(1));
        heap.retire(0);
        assert_eq!(heap.get(0), None);
        assert_eq!(heap[0], 'a');
        assert_eq!(heap.ids(), &[1]);
        assert_eq!(heap.free(0), None);
        assert_eq!(heap.alloc('c'), Ok(0));
        assert_eq!(heap.get(0), Some(&'c'));
        assert_eq!(heap.ids(), &[1, 0]);
    }

    #[test]
    fn a_full_heap_refuses() {
        let mut heap = Heap::new(1);
        assert_eq!(heap.alloc(1), Ok(0));
        assert_eq!(heap.alloc(2), Err(2));
        assert_eq!(heap[0], 1);
    }
}
