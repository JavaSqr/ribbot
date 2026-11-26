//! Search: plain negamax (for the comparison), alpha-beta with a transposition
//! table and heap move ordering, quiescence search, iterative deepening and
//! the chaos mode that picks a playable but spicy move instead of the best one.

use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::Arc;
use std::time::Instant;

use crate::board::*;
use crate::eval::{evaluate, VALUE};
use crate::heap::MoveHeap;
use crate::movegen::{generate, legal_moves};
use crate::moves::*;
use crate::rng::Rng;
use crate::tt::{EXACT, LOWER, TT, UPPER};

pub const INF: i32 = 32000;
pub const MATE: i32 = 30000;
pub const MATE_BOUND: i32 = MATE - 1000;
pub const MAX_PLY: usize = 100;

/// How moves are ordered before they are searched.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ordering {
    /// In the order the generator gives them.
    None,
    /// Binary heap: pop the best move only when it is needed.
    Heap,
    /// Sort the whole list first, O(n log n).
    Sort,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub alphabeta: bool,
    pub use_tt: bool,
    pub ordering: Ordering,
    pub quiescence: bool,
    pub check_extension: bool,
    /// 0 = always the best move. 100 = wild: accepts moves up to 1.5 pawns worse.
    pub chaos: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config { alphabeta: true, use_tt: true, ordering: Ordering::Heap, quiescence: true, check_extension: true, chaos: 0 }
    }
}

impl Config {
    /// Settings for the timing experiments: only the parts named in the proposal.
    pub fn plain(alphabeta: bool, ordering: Ordering, use_tt: bool) -> Config {
        Config { alphabeta, use_tt, ordering, quiescence: false, check_extension: false, chaos: 0 }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Limits {
    pub depth: Option<u32>,
    pub movetime: Option<u64>,
    pub wtime: Option<u64>,
    pub btime: Option<u64>,
    pub winc: Option<u64>,
    pub binc: Option<u64>,
    pub movestogo: Option<u64>,
    pub nodes: Option<u64>,
    pub infinite: bool,
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub best: Move,
    pub score: i32,
    pub depth: u32,
    pub nodes: u64,
    pub time_ms: u64,
    /// True when the chaos mode played something other than the best move.
    pub chaos_move: bool,
}

/// Moves of one node, ordered by the chosen method.
struct Picker {
    heap: MoveHeap,
    idx: usize,
    mode: Ordering,
}

impl Picker {
    fn next(&mut self) -> Option<Move> {
        if self.mode == Ordering::Heap {
            return self.heap.pop();
        }
        if self.idx < self.heap.len {
            self.idx += 1;
            Some(self.heap.items[self.idx - 1].1)
        } else {
            None
        }
    }
}

pub struct Searcher {
    pub tt: TT,
    pub config: Config,
    pub stop: Arc<AtomicBool>,
    pub print_info: bool,
    nodes: u64,
    start: Instant,
    soft_ms: u64,
    hard_ms: u64,
    max_nodes: u64,
    stopped: bool,
    killers: [[Move; 2]; MAX_PLY + 2],
    rng: Rng,
}

fn score_to_tt(score: i32, ply: usize) -> i32 {
    if score > MATE_BOUND {
        score + ply as i32
    } else if score < -MATE_BOUND {
        score - ply as i32
    } else {
        score
    }
}

fn score_from_tt(score: i32, ply: usize) -> i32 {
    if score > MATE_BOUND {
        score - ply as i32
    } else if score < -MATE_BOUND {
        score + ply as i32
    } else {
        score
    }
}

/// UCI score text: "cp 35" or "mate 3".
pub fn score_text(score: i32) -> String {
    if score > MATE_BOUND {
        format!("mate {}", (MATE - score + 1) / 2)
    } else if score < -MATE_BOUND {
        format!("mate -{}", (MATE + score) / 2)
    } else {
        format!("cp {score}")
    }
}

impl Searcher {
    pub fn new(hash_mb: usize, stop: Arc<AtomicBool>) -> Searcher {
        Searcher {
            tt: TT::new(hash_mb),
            config: Config::default(),
            stop,
            print_info: false,
            nodes: 0,
            start: Instant::now(),
            soft_ms: 0,
            hard_ms: 0,
            max_nodes: 0,
            stopped: false,
            killers: [[Move::NULL; 2]; MAX_PLY + 2],
            rng: Rng::from_time(),
        }
    }

    /// Fixed seed, so tests and experiments can be repeated.
    pub fn set_seed(&mut self, seed: u64) {
        self.rng = Rng::new(seed);
    }

    fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn set_time(&mut self, limits: &Limits, side: usize) {
        self.soft_ms = 0;
        self.hard_ms = 0;
        if limits.infinite {
            return;
        }
        if let Some(mt) = limits.movetime {
            self.hard_ms = mt.saturating_sub(20).max(1);
            self.soft_ms = self.hard_ms;
            return;
        }
        let (time, inc) = if side == WHITE { (limits.wtime, limits.winc) } else { (limits.btime, limits.binc) };
        if let Some(time) = time {
            let inc = inc.unwrap_or(0);
            let moves_left = limits.movestogo.unwrap_or(40).clamp(1, 50);
            let base = time / moves_left + inc * 3 / 4;
            let cap = (time.saturating_sub(50) / 3).max(5);
            self.soft_ms = base.min(cap).max(5);
            self.hard_ms = (base * 2).min(cap).max(self.soft_ms);
        }
    }

    #[inline]
    fn check_limits(&mut self) {
        if self.stop.load(AtomicOrdering::Relaxed)
            || (self.hard_ms > 0 && self.elapsed_ms() >= self.hard_ms)
            || (self.max_nodes > 0 && self.nodes >= self.max_nodes)
        {
            self.stopped = true;
        }
    }

    /// Iterative deepening: depth 1, 2, 3 ... until the limit. Keeps the result of the last full depth.
    pub fn go(&mut self, b: &mut Board, limits: &Limits) -> SearchResult {
        self.start = Instant::now();
        self.nodes = 0;
        self.stopped = false;
        self.killers = [[Move::NULL; 2]; MAX_PLY + 2];
        self.max_nodes = limits.nodes.unwrap_or(0);
        self.set_time(limits, b.side);

        let legal = legal_moves(b);
        if legal.len == 0 {
            let score = if b.in_check(b.side) { -MATE } else { 0 };
            return SearchResult { best: Move::NULL, score, depth: 0, nodes: 0, time_ms: 0, chaos_move: false };
        }

        let mut root: Vec<(Move, i32)> = legal.as_slice().iter().map(|&m| (m, 0)).collect();
        if let Some(e) = self.tt.probe(b.hash) {
            if let Some(pos) = root.iter().position(|r| r.0 == e.mv) {
                root[..=pos].rotate_right(1);
            }
        }

        let mut max_depth = limits.depth.unwrap_or(MAX_PLY as u32 - 1).clamp(1, MAX_PLY as u32 - 1);
        if root.len() == 1 && self.hard_ms > 0 {
            max_depth = 1; // forced move: do not waste the clock
        }

        let mut best_root = root.clone();
        let mut done_depth = 0;
        for depth in 1..=max_depth {
            self.search_root(b, &mut root, depth as i32);
            if self.stopped && done_depth > 0 {
                break;
            }
            best_root = root.clone();
            done_depth = depth;
            if self.print_info {
                self.print_line(b, depth, best_root[0]);
            }
            // The next depth takes several times longer, so start it only in the first half of the budget.
            if self.stopped || (self.soft_ms > 0 && self.elapsed_ms() >= self.soft_ms / 2) {
                break;
            }
            // A forced mate is found: deeper search will not change the move.
            let score = best_root[0].1;
            if score.abs() > MATE_BOUND && (depth as i32) > MATE - score.abs() + 1 && !limits.infinite {
                break;
            }
        }

        let (best, chaos_move) = self.choose(b, &best_root);
        SearchResult {
            best,
            score: best_root[0].1,
            depth: done_depth,
            nodes: self.nodes,
            time_ms: self.elapsed_ms(),
            chaos_move,
        }
    }

    /// Accepted loss for the chaos mode, in centipawns.
    fn chaos_margin(&self) -> i32 {
        self.config.chaos as i32 * 3 / 2
    }

    /// Searches every root move. With chaos > 0 the window is widened by the margin,
    /// so every move inside the margin gets an exact score, not only the best one.
    fn search_root(&mut self, b: &mut Board, root: &mut [(Move, i32)], depth: i32) {
        let margin = self.chaos_margin();
        let mut best = -INF;
        self.nodes += 1;
        for i in 0..root.len() {
            let mv = root[i].0;
            b.make_move(mv);
            let score = if self.config.alphabeta {
                let alpha = if best == -INF { -INF } else { best - margin };
                -self.alphabeta(b, depth - 1, -INF, -alpha, 1)
            } else {
                -self.negamax(b, depth - 1, 1)
            };
            b.unmake_move();
            if self.stopped {
                return;
            }
            root[i].1 = score;
            best = best.max(score);
        }
        root.sort_by(|a, c| c.1.cmp(&a.1)); // stable: on equal scores the earlier move stays first
        if self.config.use_tt {
            self.tt.store(b.hash, depth, score_to_tt(best, 0), EXACT, root[0].0);
        }
    }

    #[inline]
    fn is_draw(&self, b: &Board) -> bool {
        b.halfmove >= 100 || b.is_repetition() || b.insufficient_material()
    }

    #[inline]
    fn leaf(&mut self, b: &mut Board, alpha: i32, beta: i32, ply: usize) -> i32 {
        if self.config.quiescence {
            self.quiesce(b, alpha, beta, ply)
        } else {
            evaluate(b)
        }
    }

    /// Plain negamax, no pruning: visits the whole tree, O(b^d).
    fn negamax(&mut self, b: &mut Board, depth: i32, ply: usize) -> i32 {
        self.nodes += 1;
        if self.nodes & 2047 == 0 {
            self.check_limits();
        }
        if self.stopped {
            return 0;
        }
        if self.is_draw(b) {
            return 0;
        }
        if depth <= 0 || ply >= MAX_PLY {
            return self.leaf(b, -INF, INF, ply);
        }
        let us = b.side;
        let mut list = MoveList::new();
        generate(b, &mut list, false);
        let mut best = -INF;
        let mut legal = 0;
        for &mv in list.as_slice() {
            b.make_move(mv);
            if b.in_check(us) {
                b.unmake_move();
                continue;
            }
            legal += 1;
            let score = -self.negamax(b, depth - 1, ply + 1);
            b.unmake_move();
            if self.stopped {
                return 0;
            }
            best = best.max(score);
        }
        if legal == 0 {
            return if b.in_check(us) { -MATE + ply as i32 } else { 0 };
        }
        best
    }

    /// Negamax with alpha-beta pruning (fail-soft), transposition table and move ordering.
    fn alphabeta(&mut self, b: &mut Board, mut depth: i32, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        self.nodes += 1;
        if self.nodes & 2047 == 0 {
            self.check_limits();
        }
        if self.stopped {
            return 0;
        }
        if self.is_draw(b) {
            return 0;
        }
        if ply >= MAX_PLY {
            return evaluate(b);
        }
        let us = b.side;
        let in_check = b.in_check(us);
        if in_check && self.config.check_extension {
            depth += 1;
        }
        if depth <= 0 {
            return self.leaf(b, alpha, beta, ply);
        }

        let alpha_orig = alpha;
        let mut tt_move = Move::NULL;
        if self.config.use_tt {
            if let Some(e) = self.tt.probe(b.hash) {
                tt_move = e.mv;
                if e.depth as i32 >= depth {
                    let s = score_from_tt(e.score as i32, ply);
                    match e.flag {
                        EXACT => return s,
                        LOWER if s >= beta => return s,
                        UPPER if s <= alpha => return s,
                        _ => {}
                    }
                }
            }
        }

        let mut picker = self.picker(b, false, tt_move, ply);
        let mut best = -INF;
        let mut best_move = Move::NULL;
        let mut legal = 0;
        while let Some(mv) = picker.next() {
            b.make_move(mv);
            if b.in_check(us) {
                b.unmake_move();
                continue;
            }
            legal += 1;
            let score = -self.alphabeta(b, depth - 1, -beta, -alpha, ply + 1);
            b.unmake_move();
            if self.stopped {
                return 0;
            }
            if score > best {
                best = score;
                best_move = mv;
                if score > alpha {
                    alpha = score;
                    if alpha >= beta {
                        if !mv.is_capture() && !mv.is_promo() {
                            self.store_killer(ply, mv);
                        }
                        break; // cut-off: the rest of the moves is never searched
                    }
                }
            }
        }

        if legal == 0 {
            return if in_check { -MATE + ply as i32 } else { 0 };
        }
        if self.config.use_tt {
            let flag = if best <= alpha_orig {
                UPPER
            } else if best >= beta {
                LOWER
            } else {
                EXACT
            };
            self.tt.store(b.hash, depth, score_to_tt(best, ply), flag, best_move);
        }
        best
    }

    /// Quiescence search: only captures, until the position is quiet.
    /// Stops the "horizon effect" (taking a pawn and not seeing the recapture).
    fn quiesce(&mut self, b: &mut Board, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        self.nodes += 1;
        if self.nodes & 2047 == 0 {
            self.check_limits();
        }
        if self.stopped {
            return 0;
        }
        if ply >= MAX_PLY {
            return evaluate(b);
        }
        let us = b.side;
        let in_check = b.in_check(us);
        let mut best = -INF;
        if !in_check {
            let stand_pat = evaluate(b);
            if stand_pat >= beta {
                return stand_pat;
            }
            alpha = alpha.max(stand_pat);
            best = stand_pat;
        }
        // In check every move is tried (to see mates); otherwise only captures.
        let mut picker = self.picker(b, !in_check, Move::NULL, ply);
        let mut legal = 0;
        while let Some(mv) = picker.next() {
            b.make_move(mv);
            if b.in_check(us) {
                b.unmake_move();
                continue;
            }
            legal += 1;
            let score = -self.quiesce(b, -beta, -alpha, ply + 1);
            b.unmake_move();
            if self.stopped {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }
        if in_check && legal == 0 {
            return -MATE + ply as i32;
        }
        best
    }

    fn store_killer(&mut self, ply: usize, mv: Move) {
        if self.killers[ply][0] != mv {
            self.killers[ply][1] = self.killers[ply][0];
            self.killers[ply][0] = mv;
        }
    }

    /// Ordering score: TT move, then captures by MVV-LVA (big victim, small attacker),
    /// then promotions, then killer moves, then the rest.
    fn score_move(&self, b: &Board, mv: Move, tt_move: Move, ply: usize) -> i32 {
        if mv == tt_move {
            return 10_000_000;
        }
        if mv.is_capture() {
            let victim = if mv.flag() == EP_CAPTURE { PAWN } else { b.piece_type_at(mv.to()) };
            let attacker = b.piece_type_at(mv.from());
            return 1_000_000 + VALUE[victim] * 10 - attacker as i32;
        }
        if mv.is_promo() {
            return 900_000 + mv.promo_piece() as i32;
        }
        if mv == self.killers[ply][0] {
            return 800_000;
        }
        if mv == self.killers[ply][1] {
            return 700_000;
        }
        0
    }

    fn picker(&self, b: &Board, captures_only: bool, tt_move: Move, ply: usize) -> Picker {
        let mut list = MoveList::new();
        generate(b, &mut list, captures_only);
        let mode = self.config.ordering;
        let mut heap = MoveHeap::new();
        for (i, &mv) in list.as_slice().iter().enumerate() {
            let score = if mode == Ordering::None { 0 } else { self.score_move(b, mv, tt_move, ply) };
            heap.items[i] = (score, mv);
        }
        heap.len = list.len;
        match mode {
            Ordering::Heap => heap.heapify(),
            Ordering::Sort => heap.items[..heap.len].sort_unstable_by(|a, c| c.0.cmp(&a.0)),
            Ordering::None => {}
        }
        Picker { heap, idx: 0, mode }
    }

    /// Picks the move to play. Chaos 0: the best one. Otherwise a weighted random choice:
    /// sharp moves (checks, sacrifices) may lose up to the full margin, quiet moves only a
    /// third of it, and plain king walks are never chosen instead of the best move.
    fn choose(&mut self, b: &mut Board, root: &[(Move, i32)]) -> (Move, bool) {
        let (best_move, best) = root[0];
        let chaos = self.config.chaos;
        if chaos == 0 || root.len() == 1 || best.abs() > MATE_BOUND {
            return (best_move, false); // never gamble with a mate on the board
        }
        let margin = self.chaos_margin();
        let temperature = 10.0 + chaos as f64;
        let mut moves = Vec::new();
        let mut weights = Vec::new();
        for &(mv, score) in root {
            let spice = self.spice(b, mv);
            if mv != best_move {
                let king_walk = b.piece_type_at(mv.from()) == KING && mv.flag() != KING_CASTLE && mv.flag() != QUEEN_CASTLE;
                let allowed = if spice > 0 { margin } else { margin / 3 };
                if king_walk || score <= best - allowed || score < -MATE_BOUND {
                    continue;
                }
            }
            moves.push(mv);
            weights.push(((score - best + spice) as f64 / temperature).exp());
        }
        let mv = moves[self.rng.weighted(&weights)];
        (mv, mv != best_move)
    }

    /// Extra weight for the Witty style: checks and pieces put en prise.
    fn spice(&self, b: &mut Board, mv: Move) -> i32 {
        let chaos = self.config.chaos as i32;
        let mover = b.piece_type_at(mv.from());
        let victim = if mv.flag() == EP_CAPTURE {
            PAWN
        } else if mv.is_capture() {
            b.piece_type_at(mv.to())
        } else {
            NO_PIECE
        };
        b.make_move(mv);
        let mut spice = 0;
        if b.in_check(b.side) {
            spice += chaos / 2;
        }
        let gives_away = VALUE[mover] - VALUE[victim];
        if mover != PAWN && mover != KING && gives_away > 0 && b.is_attacked(mv.to(), b.side) {
            spice += chaos;
        }
        b.unmake_move();
        spice
    }

    /// Principal variation read back from the transposition table.
    fn pv(&self, b: &mut Board, first: Move, max_len: usize) -> Vec<Move> {
        let mut pv = Vec::new();
        let mut mv = first;
        while pv.len() < max_len && !mv.is_null() && legal_moves(b).as_slice().contains(&mv) {
            pv.push(mv);
            b.make_move(mv);
            if b.is_repetition() {
                break;
            }
            mv = match self.tt.probe(b.hash) {
                Some(e) => e.mv,
                None => Move::NULL,
            };
        }
        for _ in 0..pv.len() {
            b.unmake_move();
        }
        pv
    }

    fn print_line(&self, b: &mut Board, depth: u32, best: (Move, i32)) {
        let ms = self.elapsed_ms();
        let nps = self.nodes * 1000 / ms.max(1);
        let pv: Vec<String> = self.pv(b, best.0, depth as usize).iter().map(|m| m.to_uci()).collect();
        println!(
            "info depth {depth} score {} nodes {} nps {nps} time {ms} hashfull {} pv {}",
            score_text(best.1),
            self.nodes,
            self.tt.hashfull(),
            pv.join(" ")
        );
    }
}
