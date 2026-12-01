use std::env;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use ribbot::board::{Board, START_FEN, WHITE};
use ribbot::book::Book;
use ribbot::movegen::{legal_moves, perft};
use ribbot::rng::Rng;
use ribbot::search::{score_text, Limits, Searcher};

/// Engine against itself with the book and chaos on. Returns the moves and the result.
fn self_play(movetime: u64, chaos: u32) -> (Vec<String>, &'static str) {
    let mut searcher = Searcher::new(64, Arc::new(AtomicBool::new(false)));
    searcher.config.chaos = chaos;
    let book = Book::witty();
    let mut rng = Rng::from_time();
    let mut board = Board::startpos();
    let mut moves = Vec::new();
    loop {
        if legal_moves(&mut board).len == 0 {
            let result = if !board.in_check(board.side) {
                "1/2-1/2 (stalemate)"
            } else if board.side == WHITE {
                "0-1 (checkmate)"
            } else {
                "1-0 (checkmate)"
            };
            return (moves, result);
        }
        if board.halfmove >= 100 {
            return (moves, "1/2-1/2 (50-move rule)");
        }
        if board.repetition_count() >= 2 {
            return (moves, "1/2-1/2 (threefold repetition)");
        }
        if board.insufficient_material() {
            return (moves, "1/2-1/2 (insufficient material)");
        }
        if moves.len() >= 300 {
            return (moves, "* (move limit)");
        }
        let mv = match book.pick(&board, &mut rng) {
            Some(mv) => mv,
            None => searcher.go(&mut board, &Limits { movetime: Some(movetime), ..Limits::default() }).best,
        };
        moves.push(mv.to_uci());
        board.make_move(mv);
    }
}

/// Positions for the speed check: start, Kiwipete, and two middlegames.
const BENCH: &[&str] = &[
    START_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP1B1PPP/R2QKB1R w KQ - 0 8",
];

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        // ribbot perft <depth> [fen]
        Some("perft") => {
            let depth: u32 = args.get(2).and_then(|d| d.parse().ok()).unwrap_or(5);
            let fen = if args.len() > 3 { args[3..].join(" ") } else { START_FEN.to_string() };
            let mut board = match Board::from_fen(&fen) {
                Ok(b) => b,
                Err(e) => return eprintln!("bad FEN: {e}"),
            };
            let t = Instant::now();
            let nodes = perft(&mut board, depth);
            let ms = t.elapsed().as_millis().max(1) as u64;
            println!("perft {depth}: {nodes} nodes, {ms} ms, {} nodes/s", nodes * 1000 / ms);
        }
        // ribbot bench [depth]: fixed-depth search, prints nodes and speed
        Some("bench") => {
            let depth: u32 = args.get(2).and_then(|d| d.parse().ok()).unwrap_or(7);
            let mut searcher = Searcher::new(64, Arc::new(AtomicBool::new(false)));
            let (mut nodes, mut ms) = (0, 0);
            for fen in BENCH {
                let mut board = Board::from_fen(fen).expect("bench FEN");
                searcher.tt.clear();
                let r = searcher.go(&mut board, &Limits { depth: Some(depth), ..Limits::default() });
                println!("{:<6} {:>10} nodes {:>6} ms  {}  {fen}", r.best.to_uci(), r.nodes, r.time_ms, score_text(r.score));
                nodes += r.nodes;
                ms += r.time_ms;
            }
            println!("total {nodes} nodes, {ms} ms, {} nodes/s", nodes * 1000 / ms.max(1));
        }
        // ribbot selfplay [games] [movetime ms] [chaos]
        Some("selfplay") => {
            let arg = |i: usize, default: u64| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(default);
            let (games, movetime, chaos) = (arg(2, 1), arg(3, 100), arg(4, ribbot::uci::DEFAULT_CHAOS as u64) as u32);
            for g in 1..=games {
                let (moves, result) = self_play(movetime, chaos);
                println!("game {g}: {result}, {} plies\n{}\n", moves.len(), moves.join(" "));
            }
        }
        _ => ribbot::uci::run(),
    }
}
