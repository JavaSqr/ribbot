//! Opening book: own hash table (open addressing, linear probing) from Zobrist key
//! to a list of (move, weight). The repertoire is a set of sharp gambits in the
//! style of Witty Alien, with the Alien Gambit as the favourite line.

use crate::board::*;
use crate::movegen::{find_move, legal_moves};
use crate::moves::Move;
use crate::rng::Rng;

/// (side that uses the line, weight, moves from the start position).
/// Moves of the other side are only there to reach the position.
#[rustfmt::skip]
pub const WITTY_LINES: &[(usize, u32, &str)] = &[
    // White against the Caro-Kann: the Alien Gambit, 5.Ng5 and 6.Nxf7!?
    (WHITE, 10, "e2e4 c7c6 d2d4 d7d5 b1c3 d5e4 c3e4 g8f6 e4g5 h7h6 g5f7 e8f7 f1c4"),
    (WHITE, 3,  "e2e4 c7c6 d2d4 d7d5 b1c3 d5e4 c3e4 b8d7 e4g5 g8f6 f1d3"),
    (WHITE, 2,  "e2e4 c7c6 d2d4 d7d5 b1c3 d5e4 c3e4 c8f5 e4g3 f5g6 h2h4"),
    // White against 1...e5: King's Gambit and Danish Gambit.
    (WHITE, 4,  "e2e4 e7e5 f2f4 e5f4 g1f3"),
    (WHITE, 2,  "e2e4 e7e5 d2d4 e5d4 c2c3"),
    (WHITE, 1,  "e2e4 e7e5 g1f3 b8c6 f1c4"),
    // White against the Sicilian: Smith-Morra Gambit.
    (WHITE, 4,  "e2e4 c7c5 d2d4 c5d4 c2c3 d4c3 b1c3"),
    (WHITE, 1,  "e2e4 c7c5 g1f3"),
    // White against other defences.
    (WHITE, 2,  "e2e4 e7e6 d2d4 d7d5 b1c3"),
    (WHITE, 2,  "e2e4 d7d5 e4d5 d8d5 b1c3"),
    (WHITE, 1,  "e2e4 d7d5 e4d5 g8f6 d2d4"),
    (WHITE, 1,  "e2e4 d7d6 d2d4"),
    (WHITE, 1,  "e2e4 g7g6 d2d4"),
    (WHITE, 1,  "e2e4 g8f6 e4e5 f6d5 d2d4"),
    // Black against 1.e4: Latvian Gambit and the Traxler.
    (BLACK, 3,  "e2e4 e7e5 g1f3 f7f5 f3e5 d8f6"),
    (BLACK, 3,  "e2e4 e7e5 g1f3 f7f5 e4f5 e5e4"),
    (BLACK, 3,  "e2e4 e7e5 g1f3 f7f5 f1c4 f5e4"),
    (BLACK, 3,  "e2e4 e7e5 g1f3 b8c6 f1c4 g8f6 f3g5 f8c5"),
    (BLACK, 1,  "e2e4 e7e5 g1f3 b8c6 f1b5 g8f6"),
    (BLACK, 1,  "e2e4 e7e5 b1c3 g8f6"),
    (BLACK, 1,  "e2e4 e7e5 f1c4 g8f6"),
    (BLACK, 1,  "e2e4 e7e5 d2d4 e5d4"),
    (BLACK, 1,  "e2e4 e7e5 f2f4 e5f4"),
    // Black against 1.d4: Englund Gambit with the Qb4+ / Bb4 trap.
    (BLACK, 3,  "d2d4 e7e5 d4e5 b8c6 g1f3 d8e7 c1f4 e7b4 f4d2 b4b2 d2c3 f8b4"),
    (BLACK, 1,  "d2d4 d7d5"),
    (BLACK, 1,  "c2c4 e7e5"),
    (BLACK, 1,  "g1f3 d7d5"),
];

#[derive(Clone)]
struct Slot {
    key: u64,
    moves: Vec<(Move, u32)>,
}

pub struct Book {
    slots: Vec<Option<Slot>>,
    mask: usize,
    count: usize,
}

impl Book {
    /// Capacity is rounded up to a power of two.
    pub fn new(capacity: usize) -> Book {
        let n = capacity.next_power_of_two().max(16);
        Book { slots: vec![None; n], mask: n - 1, count: 0 }
    }

    /// Index of the slot for this key: the slot that holds it, or the first empty one.
    fn find_slot(&self, key: u64) -> usize {
        let mut i = key as usize & self.mask;
        loop {
            match &self.slots[i] {
                None => return i,
                Some(s) if s.key == key => return i,
                _ => i = (i + 1) & self.mask,
            }
        }
    }

    fn grow(&mut self) {
        let old = std::mem::take(&mut self.slots);
        self.slots = vec![None; old.len() * 2];
        self.mask = self.slots.len() - 1;
        for slot in old.into_iter().flatten() {
            let i = self.find_slot(slot.key);
            self.slots[i] = Some(slot);
        }
    }

    /// Adds a move for a position. The same move again adds to its weight.
    pub fn insert(&mut self, key: u64, mv: Move, weight: u32) {
        if (self.count + 1) * 10 > self.slots.len() * 7 {
            self.grow(); // keep the load factor under 0.7
        }
        let i = self.find_slot(key);
        match &mut self.slots[i] {
            Some(slot) => match slot.moves.iter_mut().find(|(m, _)| *m == mv) {
                Some(entry) => entry.1 += weight,
                None => slot.moves.push((mv, weight)),
            },
            None => {
                self.slots[i] = Some(Slot { key, moves: vec![(mv, weight)] });
                self.count += 1;
            }
        }
    }

    /// O(1) on average.
    pub fn get(&self, key: u64) -> Option<&[(Move, u32)]> {
        match &self.slots[self.find_slot(key)] {
            Some(slot) => Some(&slot.moves),
            None => None,
        }
    }

    /// Plays a line from the start position and stores the moves of `side`.
    pub fn add_line(&mut self, side: usize, weight: u32, line: &str) -> Result<(), String> {
        let mut b = Board::startpos();
        for text in line.split_whitespace() {
            let mv = find_move(&mut b, text).ok_or(format!("illegal book move {text} in \"{line}\""))?;
            if b.side == side {
                self.insert(b.hash, mv, weight);
            }
            b.make_move(mv);
        }
        Ok(())
    }

    pub fn witty() -> Book {
        let mut book = Book::new(256);
        for &(side, weight, line) in WITTY_LINES {
            book.add_line(side, weight, line).expect("book lines are legal");
        }
        book
    }

    /// Weighted random book move for this position, if there is one.
    pub fn pick(&self, b: &Board, rng: &mut Rng) -> Option<Move> {
        let entries = self.get(b.hash)?;
        let mut copy = b.clone();
        let legal = legal_moves(&mut copy);
        let ok: Vec<(Move, u32)> = entries.iter().copied().filter(|(m, _)| legal.as_slice().contains(m)).collect();
        if ok.is_empty() {
            return None;
        }
        let weights: Vec<f64> = ok.iter().map(|&(_, w)| w as f64).collect();
        Some(ok[rng.weighted(&weights)].0)
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}
