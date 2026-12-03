//! Edge cases, hashing, search, opening book and chaos mode.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use ribbot::board::*;
use ribbot::book::Book;
use ribbot::heap::MoveHeap;
use ribbot::movegen::{find_move, legal_moves};
use ribbot::moves::Move;
use ribbot::rng::Rng;
use ribbot::search::{Config, Limits, Ordering, Searcher, MATE_BOUND};

fn searcher() -> Searcher {
    let mut s = Searcher::new(16, Arc::new(AtomicBool::new(false)));
    s.set_seed(7);
    s
}

fn depth(d: u32) -> Limits {
    Limits { depth: Some(d), ..Limits::default() }
}

fn play(b: &mut Board, moves: &str) {
    for m in moves.split_whitespace() {
        let mv = find_move(b, m).unwrap_or_else(|| panic!("illegal {m}"));
        b.make_move(mv);
    }
}

#[test]
fn bad_fens_are_rejected() {
    for fen in [
        "",
        "8/8/8/8/8/8/8/8 w - - 0 1",                                  // no kings
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP w KQkq - 0 1",            // 7 ranks
        "rnbqkbnr/pppppppp/9/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",   // bad digit
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x KQkq - 0 1",   // bad side
        "rnbqkbnx/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",   // bad piece
        "4k3/8/8/8/8/8/8/4K2R w K e4 0 1",                            // bad en passant square
        "4k3/4Q3/8/8/8/8/8/4K3 w - - 0 1",                            // side not to move in check
        "P3k3/8/8/8/8/8/8/4K3 w - - 0 1",                             // pawn on rank 8
    ] {
        assert!(Board::from_fen(fen).is_err(), "should fail: {fen:?}");
    }
}

#[test]
fn fen_round_trip() {
    let fen = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
    assert_eq!(Board::from_fen(fen).unwrap().to_fen(), fen);
}

#[test]
fn incremental_hash_matches_full_hash() {
    let mut b = Board::startpos();
    play(&mut b, "e2e4 d7d5 e4d5 c7c5 d5c6 b8c6 g1f3 c8g4 f1e2 d8d7 e1g1 e8c8");
    assert_eq!(b.hash, b.compute_hash());
    // Same position by another move order gives the same key.
    let mut a = Board::startpos();
    play(&mut a, "g1f3 g8f6 b1c3 b8c6");
    let mut c = Board::startpos();
    play(&mut c, "b1c3 b8c6 g1f3 g8f6");
    assert_eq!(a.hash, c.hash);
}

#[test]
fn checkmate_and_stalemate() {
    let mut mate = Board::startpos();
    play(&mut mate, "f2f3 e7e5 g2g4 d8h4");
    assert_eq!(legal_moves(&mut mate).len, 0);
    assert!(mate.in_check(mate.side));

    let mut stale = Board::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    assert_eq!(legal_moves(&mut stale).len, 0);
    assert!(!stale.in_check(stale.side));
    assert_eq!(searcher().go(&mut stale, &depth(3)).score, 0);
}

#[test]
fn threefold_repetition_and_material() {
    let mut b = Board::startpos();
    play(&mut b, "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1 f6g8");
    assert_eq!(b.repetition_count(), 2); // third time on the board
    assert!(Board::from_fen("4k3/8/8/8/8/8/8/4KN2 w - - 0 1").unwrap().insufficient_material());
    assert!(!Board::from_fen("4k3/8/8/8/8/8/8/3RK3 w - - 0 1").unwrap().insufficient_material());
}

#[test]
fn heap_pops_in_order() {
    let mut h = MoveHeap::new();
    for (i, s) in [5, 1, 9, 3, 7, 9, 0].iter().enumerate() {
        h.push(*s, Move(i as u16 + 1));
    }
    let mut last = i32::MAX;
    let scores = [5, 1, 9, 3, 7, 9, 0];
    while let Some(m) = h.pop() {
        let s = scores[m.0 as usize - 1];
        assert!(s <= last);
        last = s;
    }
}

#[test]
fn finds_mate_in_one() {
    let mut b = Board::from_fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap();
    let r = searcher().go(&mut b, &depth(4));
    assert_eq!(r.best.to_uci(), "a1a8");
    assert!(r.score > MATE_BOUND);
}

#[test]
fn takes_the_free_queen() {
    let mut b = Board::from_fen("4k3/8/8/3q4/8/8/3R4/4K3 w - - 0 1").unwrap();
    assert_eq!(searcher().go(&mut b, &depth(3)).best.to_uci(), "d2d5");
}

#[test]
fn all_search_settings_agree_on_the_score() {
    // Alpha-beta and move ordering change the speed, never the result.
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
    let mut scores = Vec::new();
    let mut nodes = Vec::new();
    for (ab, ord) in [(false, Ordering::None), (true, Ordering::None), (true, Ordering::Sort), (true, Ordering::Heap)] {
        let mut s = searcher();
        s.config = Config::plain(ab, ord, false);
        let mut b = Board::from_fen(fen).unwrap();
        let r = s.go(&mut b, &depth(4));
        scores.push(r.score);
        nodes.push(r.nodes);
    }
    assert!(scores.windows(2).all(|w| w[0] == w[1]), "scores {scores:?}");
    assert!(nodes[1] < nodes[0] && nodes[3] < nodes[1], "nodes {nodes:?}");
}

#[test]
fn book_lines_are_legal_and_alien_gambit_is_there() {
    let book = Book::witty();
    assert!(!book.is_empty());
    let mut b = Board::startpos();
    play(&mut b, "e2e4 c7c6 d2d4 d7d5 b1c3 d5e4 c3e4 g8f6");
    let mut rng = Rng::new(1);
    assert_eq!(book.pick(&b, &mut rng).unwrap().to_uci(), "e4g5");
    play(&mut b, "e4g5 h7h6");
    assert_eq!(book.pick(&b, &mut rng).unwrap().to_uci(), "g5f7");
    // As White the book always opens 1.e4, so the Alien Gambit is possible.
    assert_eq!(book.pick(&Board::startpos(), &mut rng).unwrap().to_uci(), "e2e4");
    // As Black after 1.e4 it never plays 1...c6 (that is White's line).
    let mut black = Board::startpos();
    play(&mut black, "e2e4");
    for _ in 0..50 {
        assert_eq!(book.pick(&black, &mut rng).unwrap().to_uci(), "e7e5");
    }
}

#[test]
fn chaos_zero_is_deterministic_and_chaos_stays_sound() {
    let fen = "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
    let mut best = Vec::new();
    for seed in 0..3 {
        let mut s = searcher();
        s.set_seed(seed);
        let mut b = Board::from_fen(fen).unwrap();
        best.push(s.go(&mut b, &depth(5)).best);
    }
    assert!(best.iter().all(|m| *m == best[0]));

    // With chaos the moves vary, but a mate in one is never thrown away.
    let mut s = searcher();
    s.config.chaos = 100;
    let mut seen = std::collections::HashSet::new();
    for seed in 0..20 {
        s.set_seed(seed);
        let mut b = Board::from_fen(fen).unwrap();
        seen.insert(s.go(&mut b, &depth(5)).best);
    }
    assert!(seen.len() > 1, "chaos should vary the moves");
    let mut mate = Board::from_fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap();
    assert_eq!(s.go(&mut mate, &depth(4)).best.to_uci(), "a1a8");
}
