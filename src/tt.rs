//! Transposition table: a hash table in a plain array, indexed by the Zobrist key.
//! One entry per slot; a new entry replaces the old one unless the old one is
//! the same position searched deeper.

use crate::moves::Move;

pub const EXACT: u8 = 0;
pub const LOWER: u8 = 1; // score >= stored score (beta cut-off)
pub const UPPER: u8 = 2; // score <= stored score (no move raised alpha)

#[derive(Clone, Copy, Default)]
pub struct Entry {
    pub key: u64,
    pub mv: Move,
    pub score: i16,
    pub depth: i8,
    pub flag: u8,
}

pub struct TT {
    table: Vec<Entry>,
    mask: usize,
}

impl TT {
    /// Table size is the largest power of two that fits in `mb` megabytes.
    pub fn new(mb: usize) -> TT {
        let bytes = mb.max(1) * 1024 * 1024;
        let entry = std::mem::size_of::<Entry>();
        let mut n = 1;
        while n * 2 * entry <= bytes {
            n *= 2;
        }
        TT { table: vec![Entry::default(); n], mask: n - 1 }
    }

    pub fn clear(&mut self) {
        self.table.fill(Entry::default());
    }

    #[inline]
    pub fn probe(&self, key: u64) -> Option<Entry> {
        let e = self.table[key as usize & self.mask];
        if e.key == key {
            Some(e)
        } else {
            None
        }
    }

    #[inline]
    pub fn store(&mut self, key: u64, depth: i32, score: i32, flag: u8, mv: Move) {
        let slot = &mut self.table[key as usize & self.mask];
        if slot.key == key && slot.depth as i32 > depth {
            return;
        }
        let mv = if mv.is_null() && slot.key == key { slot.mv } else { mv };
        *slot = Entry { key, mv, score: score as i16, depth: depth.clamp(0, 127) as i8, flag };
    }

    /// Filled share of the first 1000 slots, in per mille (for the UCI "hashfull" field).
    pub fn hashfull(&self) -> usize {
        let n = self.table.len().min(1000);
        self.table[..n].iter().filter(|e| e.key != 0).count() * 1000 / n
    }

    pub fn len(&self) -> usize {
        self.table.len()
    }

    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }
}
