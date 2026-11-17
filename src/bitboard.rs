//! Bitboard helpers and attack tables.
//! Square 0 is a1, square 7 is h1, square 63 is h8.

pub const RANK_1: u64 = 0xFF;
pub const RANK_3: u64 = 0xFF << 16;
pub const RANK_6: u64 = 0xFF << 40;
pub const RANK_8: u64 = 0xFF << 56;

#[inline]
pub fn bit(sq: usize) -> u64 {
    1u64 << sq
}

#[inline]
pub fn lsb(b: u64) -> usize {
    b.trailing_zeros() as usize
}

/// Returns the lowest square and removes it from the bitboard.
#[inline]
pub fn pop_lsb(b: &mut u64) -> usize {
    let sq = lsb(*b);
    *b &= *b - 1;
    sq
}

/// For every square: all squares reached by one of the given (file, rank) steps.
const fn step_table(steps: &[(i32, i32)]) -> [u64; 64] {
    let mut table = [0u64; 64];
    let mut sq = 0;
    while sq < 64 {
        let f = (sq % 8) as i32;
        let r = (sq / 8) as i32;
        let mut i = 0;
        while i < steps.len() {
            let nf = f + steps[i].0;
            let nr = r + steps[i].1;
            if nf >= 0 && nf < 8 && nr >= 0 && nr < 8 {
                table[sq] |= 1u64 << (nr * 8 + nf);
            }
            i += 1;
        }
        sq += 1;
    }
    table
}

pub static KNIGHT_ATTACKS: [u64; 64] =
    step_table(&[(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)]);
pub static KING_ATTACKS: [u64; 64] =
    step_table(&[(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)]);
/// PAWN_ATTACKS[color][sq]: squares a pawn of this color on sq attacks.
pub static PAWN_ATTACKS: [[u64; 64]; 2] = [step_table(&[(-1, 1), (1, 1)]), step_table(&[(-1, -1), (1, -1)])];

/// Directions 0..4 go to higher squares (N, NE, E, NW), 4..8 to lower squares (S, SW, W, SE).
const DIRS: [(i32, i32); 8] = [(0, 1), (1, 1), (1, 0), (-1, 1), (0, -1), (-1, -1), (-1, 0), (1, -1)];

const fn ray_table() -> [[u64; 64]; 8] {
    let mut table = [[0u64; 64]; 8];
    let mut d = 0;
    while d < 8 {
        let mut sq = 0;
        while sq < 64 {
            let mut f = (sq % 8) as i32 + DIRS[d].0;
            let mut r = (sq / 8) as i32 + DIRS[d].1;
            while f >= 0 && f < 8 && r >= 0 && r < 8 {
                table[d][sq] |= 1u64 << (r * 8 + f);
                f += DIRS[d].0;
                r += DIRS[d].1;
            }
            sq += 1;
        }
        d += 1;
    }
    table
}

static RAYS: [[u64; 64]; 8] = ray_table();

/// Squares a slider on `sq` reaches in one direction, up to and including the first blocker.
#[inline]
fn ray_attacks(sq: usize, occ: u64, dir: usize) -> u64 {
    let ray = RAYS[dir][sq];
    let blockers = ray & occ;
    if blockers == 0 {
        return ray;
    }
    let first = if dir < 4 { lsb(blockers) } else { 63 - blockers.leading_zeros() as usize };
    ray ^ RAYS[dir][first]
}

#[inline]
pub fn rook_attacks(sq: usize, occ: u64) -> u64 {
    ray_attacks(sq, occ, 0) | ray_attacks(sq, occ, 2) | ray_attacks(sq, occ, 4) | ray_attacks(sq, occ, 6)
}

#[inline]
pub fn bishop_attacks(sq: usize, occ: u64) -> u64 {
    ray_attacks(sq, occ, 1) | ray_attacks(sq, occ, 3) | ray_attacks(sq, occ, 5) | ray_attacks(sq, occ, 7)
}

pub fn square_name(sq: usize) -> String {
    let file = (b'a' + (sq % 8) as u8) as char;
    let rank = (b'1' + (sq / 8) as u8) as char;
    format!("{file}{rank}")
}

pub fn parse_square(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
        return None;
    }
    Some(((b[1] - b'1') * 8 + (b[0] - b'a')) as usize)
}
