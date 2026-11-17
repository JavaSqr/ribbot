//! A move packed into 16 bits: from (6 bits), to (6 bits), flag (4 bits).

use crate::bitboard::square_name;

pub const QUIET: u16 = 0;
pub const DOUBLE_PUSH: u16 = 1;
pub const KING_CASTLE: u16 = 2;
pub const QUEEN_CASTLE: u16 = 3;
pub const CAPTURE: u16 = 4;
pub const EP_CAPTURE: u16 = 5;
/// Promotion flags: PROMO + 0..3 for knight, bishop, rook, queen.
pub const PROMO: u16 = 8;
pub const PROMO_CAPTURE: u16 = 12;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Move(pub u16);

impl Move {
    pub const NULL: Move = Move(0);

    #[inline]
    pub fn new(from: usize, to: usize, flag: u16) -> Move {
        Move(from as u16 | (to as u16) << 6 | flag << 12)
    }
    #[inline]
    pub fn from(self) -> usize {
        (self.0 & 63) as usize
    }
    #[inline]
    pub fn to(self) -> usize {
        ((self.0 >> 6) & 63) as usize
    }
    #[inline]
    pub fn flag(self) -> u16 {
        self.0 >> 12
    }
    #[inline]
    pub fn is_capture(self) -> bool {
        self.flag() & 4 != 0
    }
    #[inline]
    pub fn is_promo(self) -> bool {
        self.flag() & 8 != 0
    }
    /// Piece type of the promotion (1 = knight ... 4 = queen).
    #[inline]
    pub fn promo_piece(self) -> usize {
        (self.flag() & 3) as usize + 1
    }
    pub fn is_null(self) -> bool {
        self.0 == 0
    }

    /// Long algebraic notation used by UCI, e.g. "e2e4" or "e7e8q".
    pub fn to_uci(self) -> String {
        if self.is_null() {
            return "0000".to_string();
        }
        let mut s = square_name(self.from()) + &square_name(self.to());
        if self.is_promo() {
            s.push(b"nbrq"[self.promo_piece() - 1] as char);
        }
        s
    }
}

/// Fixed-size move list on the stack (no heap allocation inside the search).
pub struct MoveList {
    pub moves: [Move; 256],
    pub len: usize,
}

impl MoveList {
    pub fn new() -> MoveList {
        MoveList { moves: [Move::NULL; 256], len: 0 }
    }
    #[inline]
    pub fn push(&mut self, mv: Move) {
        self.moves[self.len] = mv;
        self.len += 1;
    }
    pub fn as_slice(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

impl Default for MoveList {
    fn default() -> Self {
        MoveList::new()
    }
}
