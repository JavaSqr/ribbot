# Ribbot

A chess engine in Rust with a Lichess bot that likes gambits.
Data Structures and Algorithm Analysis, Fall 2026. Javoxir Yusupov, 250122.

## The problem

Chess players who want to practise against a computer have two bad choices.
Strong engines like Stockfish are far too strong, and they always play the
"correct" move, so every game looks the same. Weak bots make random blunders
that no human would make. Neither of them plays like a real online opponent.

Online, at blitz and bullet, people often meet sharp gambits: the Alien Gambit,
the King's Gambit, the Smith-Morra, the Englund. These openings are risky,
but in fast games they win a lot, because the defender has little time to find
the right moves. Engines almost never play them, so there is no easy way to
practise against them.

Ribbot is a sparring partner for this. It plays sound chess, but it likes
risk. Its opening book is full of gambits (the Alien Gambit is its favourite
line against the Caro-Kann), and its **chaos** setting (0 to 100) lets it play
a check or a sacrifice that is a little worse than the best move, so its games
are not always the same. With chaos 0 it is a normal, deterministic engine.

Behind this there is the classic computer science problem: a position has about
35 legal moves, so six moves ahead there are more than a hundred million
positions. To choose a move in a few seconds, the engine needs fast data
structures (bitboards, hash tables, a heap) and search algorithms that skip
useless branches (alpha-beta pruning). The main goal of the project is to
measure how much each of these improvements speeds up the search.

## Data structures and algorithms

| Part | File |
|---|---|
| Bitboards (twelve 64-bit numbers) | `src/board.rs`, `src/bitboard.rs` |
| Undo stack (make / undo move, repetitions) | `src/board.rs` |
| Zobrist hashing | `src/zobrist.rs` |
| Transposition table (hash table in an array) | `src/tt.rs` |
| Binary heap for move ordering (MVV-LVA) | `src/heap.rs`, `src/search.rs` |
| Opening book (hash table, open addressing) | `src/book.rs` |
| Move generation, perft | `src/movegen.rs` |
| Negamax, alpha-beta, quiescence, iterative deepening | `src/search.rs` |
| Chaos mode | `src/search.rs` (`choose`, `spice`) |
| UCI protocol | `src/uci.rs` |

### How chaos works

1. At the root, every move is searched with a window widened by a margin
   (1.5 x chaos centipawns), so all moves close to the best one get an exact score.
2. Sharp moves (checks, pieces put en prise) may be up to the full margin worse
   than the best move; quiet moves only a third of it. King walks are never picked.
3. One move is drawn at random, with weight `exp((score - best + spice) / (10 + chaos))`.
4. If there is a forced mate on the board, the engine always plays the best move.

Default chaos is 35 (up to about half a pawn for a sharp move).

## Usage

```bash
cargo build --release
cargo test --release
```

```bash
./target/release/ribbot                      # UCI mode (for Cute Chess, lichess-bot)
./target/release/ribbot perft 6              # move generator check
./target/release/ribbot bench 8              # fixed-depth search, nodes per second
./target/release/ribbot selfplay 4 100 35    # games against itself: count, ms per move, chaos
```

UCI options: `Hash` (MB), `Chaos` (0-100), `OwnBook` (true/false).

## Current results

- Perft matches the published numbers for all six standard positions
  (start position to depth 6: 119,060,324 positions, about 31 million per second).
- Search speed: about 4.6 million positions per second; depth 8 in 0.3 to 10 seconds.

## Lichess bot

Ribbot plays on Lichess through [lichess-bot](https://github.com/lichess-bot-devs/lichess-bot).
The server setup lives in `deploy/`:

| File | What it does |
|---|---|
| `setup.sh` | One-time setup on an Ubuntu server: Rust, lichess-bot, the token, systemd services |
| `update.sh` | Every 5 minutes: pulls new commits, builds, runs the tests, restarts the bot |
| `lichess-config.yml` | lichess-bot config (Chaos 35, own book, no pondering) |
| `ribbot-*.service`, `ribbot-update.timer` | systemd units |

```bash
git clone https://github.com/JavaSqr/ribbot.git ~/ribbot
bash ~/ribbot/deploy/setup.sh
```

The token is asked once and kept in `/etc/ribbot/bot.env`, never in the repository.
A new version reaches the server only if its tests pass, and the bot restarts
after the current game ends.
