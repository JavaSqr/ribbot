//! Move generation with bit operations, legality check and perft.

use crate::bitboard::*;
use crate::board::*;
use crate::moves::*;

fn add_promotions(list: &mut MoveList, from: usize, to: usize, capture: bool, only_queen: bool) {
    let base = if capture { PROMO_CAPTURE } else { PROMO };
    if only_queen {
        list.push(Move::new(from, to, base | 3));
    } else {
        for k in 0..4 {
            list.push(Move::new(from, to, base | k));
        }
    }
}

/// Pseudo-legal moves (the own king may be left in check).
/// With `captures_only` it gives captures and queen promotions (for quiescence search).
pub fn generate(b: &Board, list: &mut MoveList, captures_only: bool) {
    let us = b.side;
    let them = us ^ 1;
    let own = b.occ[us];
    let enemy = b.occ[them];
    let all = own | enemy;
    let empty = !all;

    // Pawns: all pushes at once with a shift of the whole bitboard.
    let pawns = b.pieces[us][PAWN];
    let (single, double, back): (u64, u64, i32) = if us == WHITE {
        let s = (pawns << 8) & empty;
        (s, ((s & RANK_3) << 8) & empty, 8)
    } else {
        let s = (pawns >> 8) & empty;
        (s, ((s & RANK_6) >> 8) & empty, -8)
    };
    let promo_rank = if us == WHITE { RANK_8 } else { RANK_1 };

    let mut bb = single & promo_rank;
    while bb != 0 {
        let to = pop_lsb(&mut bb);
        add_promotions(list, (to as i32 - back) as usize, to, false, captures_only);
    }
    if !captures_only {
        let mut bb = single & !promo_rank;
        while bb != 0 {
            let to = pop_lsb(&mut bb);
            list.push(Move::new((to as i32 - back) as usize, to, QUIET));
        }
        let mut bb = double;
        while bb != 0 {
            let to = pop_lsb(&mut bb);
            list.push(Move::new((to as i32 - 2 * back) as usize, to, DOUBLE_PUSH));
        }
    }
    let mut bb = pawns;
    while bb != 0 {
        let from = pop_lsb(&mut bb);
        let mut targets = PAWN_ATTACKS[us][from] & enemy;
        while targets != 0 {
            let to = pop_lsb(&mut targets);
            if bit(to) & promo_rank != 0 {
                add_promotions(list, from, to, true, false);
            } else {
                list.push(Move::new(from, to, CAPTURE));
            }
        }
    }
    if b.ep != NO_SQ {
        let ep = b.ep as usize;
        let mut attackers = PAWN_ATTACKS[them][ep] & pawns;
        while attackers != 0 {
            list.push(Move::new(pop_lsb(&mut attackers), ep, EP_CAPTURE));
        }
    }

    // Knights, bishops, rooks, queens, king.
    let allowed = if captures_only { enemy } else { !own };
    for kind in KNIGHT..=KING {
        let mut bb = b.pieces[us][kind];
        while bb != 0 {
            let from = pop_lsb(&mut bb);
            let attacks = match kind {
                KNIGHT => KNIGHT_ATTACKS[from],
                BISHOP => bishop_attacks(from, all),
                ROOK => rook_attacks(from, all),
                QUEEN => bishop_attacks(from, all) | rook_attacks(from, all),
                _ => KING_ATTACKS[from],
            };
            let mut targets = attacks & allowed;
            while targets != 0 {
                let to = pop_lsb(&mut targets);
                let flag = if enemy & bit(to) != 0 { CAPTURE } else { QUIET };
                list.push(Move::new(from, to, flag));
            }
        }
    }

    // Castling: squares between king and rook empty, king does not pass an attacked square.
    if !captures_only && b.castling != 0 {
        let (k, ks, qs) = if us == WHITE { (4, WK, WQ) } else { (60, BK, BQ) };
        if b.castling & ks != 0
            && all & (bit(k + 1) | bit(k + 2)) == 0
            && !b.is_attacked(k, them)
            && !b.is_attacked(k + 1, them)
            && !b.is_attacked(k + 2, them)
        {
            list.push(Move::new(k, k + 2, KING_CASTLE));
        }
        if b.castling & qs != 0
            && all & (bit(k - 1) | bit(k - 2) | bit(k - 3)) == 0
            && !b.is_attacked(k, them)
            && !b.is_attacked(k - 1, them)
            && !b.is_attacked(k - 2, them)
        {
            list.push(Move::new(k, k - 2, QUEEN_CASTLE));
        }
    }
}

/// Fully legal moves: play each pseudo-legal move and drop it if the own king is in check.
pub fn legal_moves(b: &mut Board) -> MoveList {
    let mut pseudo = MoveList::new();
    generate(b, &mut pseudo, false);
    let mut legal = MoveList::new();
    let us = b.side;
    for &mv in pseudo.as_slice() {
        b.make_move(mv);
        if !b.in_check(us) {
            legal.push(mv);
        }
        b.unmake_move();
    }
    legal
}

/// Finds the legal move with this UCI text ("e2e4", "e7e8q").
pub fn find_move(b: &mut Board, uci: &str) -> Option<Move> {
    legal_moves(b).as_slice().iter().copied().find(|m| m.to_uci() == uci)
}

/// Counts all positions reachable in `depth` moves.
pub fn perft(b: &mut Board, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut list = MoveList::new();
    generate(b, &mut list, false);
    let us = b.side;
    let mut nodes = 0;
    for &mv in list.as_slice() {
        b.make_move(mv);
        if !b.in_check(us) {
            nodes += if depth == 1 { 1 } else { perft(b, depth - 1) };
        }
        b.unmake_move();
    }
    nodes
}

/// Perft split by the first move (for finding bugs).
pub fn divide(b: &mut Board, depth: u32) -> Vec<(Move, u64)> {
    let moves = legal_moves(b);
    let mut out = Vec::new();
    for &mv in moves.as_slice() {
        b.make_move(mv);
        out.push((mv, perft(b, depth.saturating_sub(1))));
        b.unmake_move();
    }
    out
}
