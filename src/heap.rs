//! Binary max-heap of scored moves, stored in a fixed array.
//! The search pops the best move first; moves after a cut-off are never ordered.

use crate::moves::Move;

pub struct MoveHeap {
    pub items: [(i32, Move); 256],
    pub len: usize,
}

impl MoveHeap {
    pub fn new() -> MoveHeap {
        MoveHeap { items: [(0, Move::NULL); 256], len: 0 }
    }

    /// O(log n): add at the end, move up while bigger than the parent.
    pub fn push(&mut self, score: i32, mv: Move) {
        let mut i = self.len;
        self.items[i] = (score, mv);
        self.len += 1;
        while i > 0 {
            let parent = (i - 1) / 2;
            if self.items[parent].0 >= self.items[i].0 {
                break;
            }
            self.items.swap(parent, i);
            i = parent;
        }
    }

    /// O(n): turn the first `len` items into a heap (bottom-up).
    pub fn heapify(&mut self) {
        for i in (0..self.len / 2).rev() {
            self.sift_down(i);
        }
    }

    fn sift_down(&mut self, mut i: usize) {
        loop {
            let left = 2 * i + 1;
            let right = left + 1;
            let mut big = i;
            if left < self.len && self.items[left].0 > self.items[big].0 {
                big = left;
            }
            if right < self.len && self.items[right].0 > self.items[big].0 {
                big = right;
            }
            if big == i {
                return;
            }
            self.items.swap(i, big);
            i = big;
        }
    }

    /// O(log n): take the move with the highest score.
    pub fn pop(&mut self) -> Option<Move> {
        if self.len == 0 {
            return None;
        }
        let top = self.items[0].1;
        self.len -= 1;
        self.items[0] = self.items[self.len];
        self.sift_down(0);
        Some(top)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Default for MoveHeap {
    fn default() -> Self {
        MoveHeap::new()
    }
}
