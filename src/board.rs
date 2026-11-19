//! The position: twelve bitboards (one per piece type and colour) plus game state.
//! Moves are made and undone with a stack of undo records.

use crate::bitboard::*;
use crate::moves::*;
use crate::zobrist::KEYS;

pub const WHITE: usize = 0;
pub const BLACK: usize = 1;

pub const PAWN: usize = 0;
pub const KNIGHT: usize = 1;
pub const BISHOP: usize = 2;
pub const ROOK: usize = 3;
pub const QUEEN: usize = 4;
pub const KING: usize = 5;
pub const NO_PIECE: usize = 6;

/// Mailbox value for an empty square. Pieces are coded colour * 6 + type.
pub const EMPTY: u8 = 12;
pub const NO_SQ: u8 = 64;

pub const WK: u8 = 1;
pub const WQ: u8 = 2;
pub const BK: u8 = 4;
pub const BQ: u8 = 8;

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const PIECE_CHARS: &[u8; 12] = b"PNBRQKpnbrqk";

/// Castling rights that survive a move from or to each square.
const fn castle_mask() -> [u8; 64] {
    let mut m = [15u8; 64];
    m[0] = 15 & !WQ;
    m[4] = 15 & !(WK | WQ);
    m[7] = 15 & !WK;
    m[56] = 15 & !BQ;
    m[60] = 15 & !(BK | BQ);
    m[63] = 15 & !BK;
    m
}
static CASTLE_MASK: [u8; 64] = castle_mask();

/// What is needed to undo one move (pushed on the stack by make_move).
#[derive(Clone, Copy)]
struct Undo {
    mv: Move,
    captured: u8,
    castling: u8,
    ep: u8,
    halfmove: u16,
    hash: u64,
}

#[derive(Clone)]
pub struct Board {
    /// pieces[colour][type]: the twelve bitboards.
    pub pieces: [[u64; 6]; 2],
    pub occ: [u64; 2],
    /// Helper array for O(1) "which piece is on this square". Bitboards stay the main structure.
    pub mailbox: [u8; 64],
    pub side: usize,
    pub castling: u8,
    pub ep: u8,
    pub halfmove: u16,
    pub fullmove: u16,
    pub hash: u64,
    /// Stack of undo records (LIFO).
    stack: Vec<Undo>,
    /// Hash keys of earlier positions, used to find repetitions.
    keys: Vec<u64>,
}

impl Board {
    fn empty() -> Board {
        Board {
            pieces: [[0; 6]; 2],
            occ: [0; 2],
            mailbox: [EMPTY; 64],
            side: WHITE,
            castling: 0,
            ep: NO_SQ,
            halfmove: 0,
            fullmove: 1,
            hash: 0,
            stack: Vec::with_capacity(512),
            keys: Vec::with_capacity(512),
        }
    }

    pub fn startpos() -> Board {
        Board::from_fen(START_FEN).expect("start FEN is valid")
    }

    pub fn from_fen(fen: &str) -> Result<Board, String> {
        let parts: Vec<&str> = fen.split_whitespace().collect();
        if parts.len() < 4 {
            return Err("FEN needs at least 4 fields".into());
        }
        let mut b = Board::empty();

        let rows: Vec<&str> = parts[0].split('/').collect();
        if rows.len() != 8 {
            return Err("FEN board needs 8 ranks".into());
        }
        for (i, row) in rows.iter().enumerate() {
            let rank = 7 - i;
            let mut file = 0usize;
            for c in row.chars() {
                if let Some(d) = c.to_digit(10) {
                    if d == 0 || d > 8 {
                        return Err(format!("bad digit '{c}'"));
                    }
                    file += d as usize;
                } else {
                    let idx = PIECE_CHARS
                        .iter()
                        .position(|&p| p as char == c)
                        .ok_or(format!("bad piece '{c}'"))?;
                    if file >= 8 {
                        return Err("rank too long".into());
                    }
                    b.add_piece(idx / 6, idx % 6, rank * 8 + file);
                    file += 1;
                }
                if file > 8 {
                    return Err("rank too long".into());
                }
            }
            if file != 8 {
                return Err("rank too short".into());
            }
        }

        b.side = match parts[1] {
            "w" => WHITE,
            "b" => BLACK,
            _ => return Err("side must be w or b".into()),
        };

        if parts[2] != "-" {
            for c in parts[2].chars() {
                b.castling |= match c {
                    'K' => WK,
                    'Q' => WQ,
                    'k' => BK,
                    'q' => BQ,
                    _ => return Err(format!("bad castling '{c}'")),
                };
            }
        }
        // Drop rights that do not match the king and rook squares.
        let wk = (WHITE * 6 + KING) as u8;
        let wr = (WHITE * 6 + ROOK) as u8;
        let bk = (BLACK * 6 + KING) as u8;
        let br = (BLACK * 6 + ROOK) as u8;
        if b.mailbox[4] != wk || b.mailbox[7] != wr {
            b.castling &= !WK;
        }
        if b.mailbox[4] != wk || b.mailbox[0] != wr {
            b.castling &= !WQ;
        }
        if b.mailbox[60] != bk || b.mailbox[63] != br {
            b.castling &= !BK;
        }
        if b.mailbox[60] != bk || b.mailbox[56] != br {
            b.castling &= !BQ;
        }

        if parts[3] != "-" {
            let sq = parse_square(parts[3]).ok_or("bad en passant square")?;
            if sq / 8 != 2 && sq / 8 != 5 {
                return Err("en passant square must be on rank 3 or 6".into());
            }
            b.ep = sq as u8;
        }

        b.halfmove = match parts.get(4) {
            Some(s) => s.parse().map_err(|_| "bad halfmove clock")?,
            None => 0,
        };
        b.fullmove = match parts.get(5) {
            Some(s) => s.parse().map_err(|_| "bad fullmove number")?,
            None => 1,
        };

        if b.pieces[WHITE][KING].count_ones() != 1 || b.pieces[BLACK][KING].count_ones() != 1 {
            return Err("each side needs exactly one king".into());
        }
        if (b.pieces[WHITE][PAWN] | b.pieces[BLACK][PAWN]) & (RANK_1 | RANK_8) != 0 {
            return Err("pawns cannot stand on rank 1 or 8".into());
        }
        if b.in_check(b.side ^ 1) {
            return Err("the side not to move is in check".into());
        }
        b.hash = b.compute_hash();
        Ok(b)
    }

    pub fn to_fen(&self) -> String {
        let mut s = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                let p = self.mailbox[rank * 8 + file];
                if p == EMPTY {
                    empty += 1;
                } else {
                    if empty > 0 {
                        s.push_str(&empty.to_string());
                        empty = 0;
                    }
                    s.push(PIECE_CHARS[p as usize] as char);
                }
            }
            if empty > 0 {
                s.push_str(&empty.to_string());
            }
            if rank > 0 {
                s.push('/');
            }
        }
        s.push_str(if self.side == WHITE { " w " } else { " b " });
        if self.castling == 0 {
            s.push('-');
        }
        for (flag, c) in [(WK, 'K'), (WQ, 'Q'), (BK, 'k'), (BQ, 'q')] {
            if self.castling & flag != 0 {
                s.push(c);
            }
        }
        s.push(' ');
        if self.ep == NO_SQ {
            s.push('-');
        } else {
            s.push_str(&square_name(self.ep as usize));
        }
        s.push_str(&format!(" {} {}", self.halfmove, self.fullmove));
        s
    }

    /// Full hash computed from scratch (used for FEN and for tests).
    pub fn compute_hash(&self) -> u64 {
        let mut h = 0;
        for sq in 0..64 {
            let p = self.mailbox[sq];
            if p != EMPTY {
                h ^= KEYS.piece[p as usize][sq];
            }
        }
        h ^= KEYS.castle[self.castling as usize];
        if self.ep != NO_SQ {
            h ^= KEYS.ep[(self.ep % 8) as usize];
        }
        if self.side == BLACK {
            h ^= KEYS.side;
        }
        h
    }

    #[inline]
    pub fn all(&self) -> u64 {
        self.occ[0] | self.occ[1]
    }

    #[inline]
    pub fn king_sq(&self, color: usize) -> usize {
        lsb(self.pieces[color][KING])
    }

    /// Piece type on a square, or NO_PIECE.
    #[inline]
    pub fn piece_type_at(&self, sq: usize) -> usize {
        let p = self.mailbox[sq];
        if p == EMPTY {
            NO_PIECE
        } else {
            p as usize % 6
        }
    }

    /// Number of moves made since the start of the game or the FEN.
    pub fn ply_count(&self) -> usize {
        self.stack.len()
    }

    #[inline]
    fn add_piece(&mut self, color: usize, kind: usize, sq: usize) {
        self.pieces[color][kind] |= bit(sq);
        self.occ[color] |= bit(sq);
        self.mailbox[sq] = (color * 6 + kind) as u8;
        self.hash ^= KEYS.piece[color * 6 + kind][sq];
    }

    #[inline]
    fn remove_piece(&mut self, color: usize, kind: usize, sq: usize) {
        self.pieces[color][kind] &= !bit(sq);
        self.occ[color] &= !bit(sq);
        self.mailbox[sq] = EMPTY;
        self.hash ^= KEYS.piece[color * 6 + kind][sq];
    }

    #[inline]
    fn move_piece(&mut self, color: usize, kind: usize, from: usize, to: usize) {
        let both = bit(from) | bit(to);
        self.pieces[color][kind] ^= both;
        self.occ[color] ^= both;
        self.mailbox[from] = EMPTY;
        self.mailbox[to] = (color * 6 + kind) as u8;
        self.hash ^= KEYS.piece[color * 6 + kind][from] ^ KEYS.piece[color * 6 + kind][to];
    }

    /// Is `sq` attacked by any piece of colour `by`?
    pub fn is_attacked(&self, sq: usize, by: usize) -> bool {
        let p = &self.pieces[by];
        if PAWN_ATTACKS[by ^ 1][sq] & p[PAWN] != 0
            || KNIGHT_ATTACKS[sq] & p[KNIGHT] != 0
            || KING_ATTACKS[sq] & p[KING] != 0
        {
            return true;
        }
        let all = self.all();
        bishop_attacks(sq, all) & (p[BISHOP] | p[QUEEN]) != 0 || rook_attacks(sq, all) & (p[ROOK] | p[QUEEN]) != 0
    }

    #[inline]
    pub fn in_check(&self, color: usize) -> bool {
        self.is_attacked(self.king_sq(color), color ^ 1)
    }

    /// Plays a pseudo-legal move. The caller checks that the own king is not left in check.
    pub fn make_move(&mut self, mv: Move) {
        let us = self.side;
        let them = us ^ 1;
        let (from, to, flag) = (mv.from(), mv.to(), mv.flag());
        let piece = self.mailbox[from] as usize % 6;
        let old = Undo { mv, captured: EMPTY, castling: self.castling, ep: self.ep, halfmove: self.halfmove, hash: self.hash };
        self.keys.push(self.hash);

        if self.ep != NO_SQ {
            self.hash ^= KEYS.ep[(self.ep % 8) as usize];
            self.ep = NO_SQ;
        }
        self.halfmove += 1;

        let mut captured = EMPTY;
        if flag == EP_CAPTURE {
            let cap = if us == WHITE { to - 8 } else { to + 8 };
            self.remove_piece(them, PAWN, cap);
            captured = (them * 6 + PAWN) as u8;
        } else if mv.is_capture() {
            captured = self.mailbox[to];
            self.remove_piece(them, captured as usize % 6, to);
        }

        self.move_piece(us, piece, from, to);
        if mv.is_promo() {
            self.remove_piece(us, PAWN, to);
            self.add_piece(us, mv.promo_piece(), to);
        }
        match flag {
            KING_CASTLE => self.move_piece(us, ROOK, from + 3, from + 1),
            QUEEN_CASTLE => self.move_piece(us, ROOK, from - 4, from - 1),
            DOUBLE_PUSH => {
                self.ep = ((from + to) / 2) as u8;
                self.hash ^= KEYS.ep[from % 8];
            }
            _ => {}
        }
        if piece == PAWN || captured != EMPTY {
            self.halfmove = 0;
        }

        self.hash ^= KEYS.castle[self.castling as usize];
        self.castling &= CASTLE_MASK[from] & CASTLE_MASK[to];
        self.hash ^= KEYS.castle[self.castling as usize];

        self.side = them;
        self.hash ^= KEYS.side;
        if us == BLACK {
            self.fullmove += 1;
        }
        self.stack.push(Undo { captured, ..old });
    }

    /// Takes back the last move (LIFO).
    pub fn unmake_move(&mut self) {
        let u = self.stack.pop().expect("no move to undo");
        self.keys.pop();
        let them = self.side;
        let us = them ^ 1;
        self.side = us;
        let (from, to, flag) = (u.mv.from(), u.mv.to(), u.mv.flag());

        if u.mv.is_promo() {
            self.remove_piece(us, u.mv.promo_piece(), to);
            self.add_piece(us, PAWN, to);
        }
        let piece = self.mailbox[to] as usize % 6;
        self.move_piece(us, piece, to, from);
        match flag {
            KING_CASTLE => self.move_piece(us, ROOK, from + 1, from + 3),
            QUEEN_CASTLE => self.move_piece(us, ROOK, from - 1, from - 4),
            _ => {}
        }
        if u.captured != EMPTY {
            let sq = if flag == EP_CAPTURE {
                if us == WHITE { to - 8 } else { to + 8 }
            } else {
                to
            };
            self.add_piece(them, u.captured as usize % 6, sq);
        }

        self.castling = u.castling;
        self.ep = u.ep;
        self.halfmove = u.halfmove;
        self.hash = u.hash;
        if us == BLACK {
            self.fullmove -= 1;
        }
    }

    /// How many times the current position appeared before (same side to move).
    /// Only positions since the last capture or pawn move can repeat.
    pub fn repetition_count(&self) -> usize {
        let n = self.keys.len();
        let limit = (self.halfmove as usize).min(n);
        let mut count = 0;
        let mut i = 2;
        while i <= limit {
            if self.keys[n - i] == self.hash {
                count += 1;
            }
            i += 2;
        }
        count
    }

    /// Inside the search one repetition is already treated as a draw.
    #[inline]
    pub fn is_repetition(&self) -> bool {
        let n = self.keys.len();
        let limit = (self.halfmove as usize).min(n);
        let mut i = 4;
        while i <= limit {
            if self.keys[n - i] == self.hash {
                return true;
            }
            i += 2;
        }
        false
    }

    /// King vs king, or king and one minor piece vs king.
    pub fn insufficient_material(&self) -> bool {
        let w = &self.pieces[WHITE];
        let b = &self.pieces[BLACK];
        if w[PAWN] | b[PAWN] | w[ROOK] | b[ROOK] | w[QUEEN] | b[QUEEN] != 0 {
            return false;
        }
        (w[KNIGHT] | w[BISHOP] | b[KNIGHT] | b[BISHOP]).count_ones() <= 1
    }

    /// Text picture of the board for the "d" command.
    pub fn pretty(&self) -> String {
        let mut s = String::new();
        for rank in (0..8).rev() {
            s.push_str(&format!("{} ", rank + 1));
            for file in 0..8 {
                let p = self.mailbox[rank * 8 + file];
                s.push(if p == EMPTY { '.' } else { PIECE_CHARS[p as usize] as char });
                s.push(' ');
            }
            s.push('\n');
        }
        s.push_str("  a b c d e f g h\n");
        s.push_str(&format!("FEN: {}\nKey: {:016x}\n", self.to_fen(), self.hash));
        s
    }
}
