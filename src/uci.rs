//! UCI protocol: the text interface used by Cute Chess and lichess-bot.
//! The search runs in its own thread, so "stop" and "isready" are answered at once.

use std::io::{self, BufRead};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::board::Board;
use crate::book::Book;
use crate::movegen::{divide, find_move};
use crate::rng::Rng;
use crate::search::{Limits, Searcher};

pub const DEFAULT_CHAOS: u32 = 35;
const DEFAULT_HASH_MB: usize = 64;

struct Engine {
    board: Board,
    searcher: Option<Searcher>,
    job: Option<JoinHandle<Searcher>>,
    stop: Arc<AtomicBool>,
    book: Book,
    own_book: bool,
    rng: Rng,
}

impl Engine {
    fn new() -> Engine {
        let stop = Arc::new(AtomicBool::new(false));
        let mut searcher = Searcher::new(DEFAULT_HASH_MB, stop.clone());
        searcher.print_info = true;
        searcher.config.chaos = DEFAULT_CHAOS;
        Engine {
            board: Board::startpos(),
            searcher: Some(searcher),
            job: None,
            stop,
            book: Book::witty(),
            own_book: true,
            rng: Rng::from_time(),
        }
    }

    /// Waits for a running search and takes the searcher back.
    fn wait(&mut self) -> &mut Searcher {
        if let Some(job) = self.job.take() {
            self.searcher = Some(job.join().expect("search thread failed"));
        }
        self.searcher.as_mut().expect("searcher is here")
    }

    fn position(&mut self, tokens: &[&str]) {
        let moves_at = tokens.iter().position(|t| *t == "moves").unwrap_or(tokens.len());
        let board = match tokens.get(1) {
            Some(&"startpos") => Ok(Board::startpos()),
            Some(&"fen") => Board::from_fen(&tokens[2..moves_at].join(" ")),
            _ => Err("expected startpos or fen".to_string()),
        };
        let mut board = match board {
            Ok(b) => b,
            Err(e) => {
                println!("info string bad position: {e}");
                return;
            }
        };
        for text in tokens.iter().skip(moves_at + 1) {
            match find_move(&mut board, text) {
                Some(mv) => board.make_move(mv),
                None => {
                    println!("info string illegal move {text}");
                    break;
                }
            }
        }
        self.board = board;
    }

    fn go(&mut self, tokens: &[&str]) {
        self.wait();
        let mut limits = Limits::default();
        let mut i = 1;
        while i < tokens.len() {
            let value = tokens.get(i + 1).and_then(|v| v.parse::<u64>().ok());
            match tokens[i] {
                "depth" => limits.depth = value.map(|v| v as u32),
                "movetime" => limits.movetime = value,
                "wtime" => limits.wtime = value,
                "btime" => limits.btime = value,
                "winc" => limits.winc = value,
                "binc" => limits.binc = value,
                "movestogo" => limits.movestogo = value,
                "nodes" => limits.nodes = value,
                "infinite" => limits.infinite = true,
                _ => {}
            }
            i += 1;
        }

        if self.own_book && !limits.infinite {
            if let Some(mv) = self.book.pick(&self.board, &mut self.rng) {
                println!("info string book move");
                println!("bestmove {}", mv.to_uci());
                return;
            }
        }

        self.stop.store(false, AtomicOrdering::Relaxed);
        let mut searcher = self.searcher.take().expect("searcher is here");
        let mut board = self.board.clone();
        let job = thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                let result = searcher.go(&mut board, &limits);
                if result.chaos_move {
                    println!("info string chaos move");
                }
                println!("bestmove {}", result.best.to_uci());
                searcher
            })
            .expect("cannot start search thread");
        self.job = Some(job);
    }

    fn set_option(&mut self, tokens: &[&str]) {
        let name_at = tokens.iter().position(|t| *t == "name").map(|i| i + 1).unwrap_or(tokens.len());
        let value_at = tokens.iter().position(|t| *t == "value").unwrap_or(tokens.len());
        let name = tokens[name_at.min(value_at)..value_at].join(" ").to_lowercase();
        let value = tokens.get(value_at + 1).copied().unwrap_or("");
        let searcher = self.wait();
        match name.as_str() {
            "hash" => {
                if let Ok(mb) = value.parse::<usize>() {
                    searcher.tt = crate::tt::TT::new(mb.clamp(1, 1024));
                }
            }
            "chaos" => {
                if let Ok(c) = value.parse::<u32>() {
                    searcher.config.chaos = c.min(100);
                }
            }
            "ownbook" => self.own_book = value.eq_ignore_ascii_case("true"),
            _ => println!("info string unknown option {name}"),
        }
    }
}

pub fn run() {
    let mut engine = Engine::new();
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some(&command) = tokens.first() else { continue };
        match command {
            "uci" => {
                println!("id name Ribbot {}", env!("CARGO_PKG_VERSION"));
                println!("id author Javoxir Yusupov");
                println!("option name Hash type spin default {DEFAULT_HASH_MB} min 1 max 1024");
                println!("option name Chaos type spin default {DEFAULT_CHAOS} min 0 max 100");
                println!("option name OwnBook type check default true");
                println!("uciok");
            }
            "isready" => println!("readyok"),
            "ucinewgame" => engine.wait().tt.clear(),
            "position" => {
                engine.wait();
                engine.position(&tokens);
            }
            "go" => engine.go(&tokens),
            "stop" => {
                engine.stop.store(true, AtomicOrdering::Relaxed);
                engine.wait();
            }
            "setoption" => engine.set_option(&tokens),
            "d" => print!("{}", engine.board.pretty()),
            "perft" => {
                let depth = tokens.get(1).and_then(|d| d.parse().ok()).unwrap_or(1);
                let mut board = engine.board.clone();
                let mut total = 0;
                for (mv, n) in divide(&mut board, depth) {
                    println!("{}: {n}", mv.to_uci());
                    total += n;
                }
                println!("total: {total}");
            }
            "quit" => {
                engine.stop.store(true, AtomicOrdering::Relaxed);
                engine.wait();
                break;
            }
            _ => println!("info string unknown command {command}"),
        }
    }
}
