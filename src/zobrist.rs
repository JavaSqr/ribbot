//! Zobrist keys: one random 64-bit number per (piece, square), castling state,
//! en passant file and side to move. Built at compile time with xorshift64*.

pub struct Keys {
    pub piece: [[u64; 64]; 12],
    pub castle: [u64; 16],
    pub ep: [u64; 8],
    pub side: u64,
}

const fn next(state: u64) -> (u64, u64) {
    let mut x = state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    (x, x.wrapping_mul(0x2545_F491_4F6C_DD1D))
}

const fn make_keys() -> Keys {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut piece = [[0u64; 64]; 12];
    let mut castle = [0u64; 16];
    let mut ep = [0u64; 8];
    let mut p = 0;
    while p < 12 {
        let mut sq = 0;
        while sq < 64 {
            let (ns, v) = next(s);
            s = ns;
            piece[p][sq] = v;
            sq += 1;
        }
        p += 1;
    }
    let mut i = 0;
    while i < 16 {
        let (ns, v) = next(s);
        s = ns;
        castle[i] = v;
        i += 1;
    }
    i = 0;
    while i < 8 {
        let (ns, v) = next(s);
        s = ns;
        ep[i] = v;
        i += 1;
    }
    let (_, side) = next(s);
    Keys { piece, castle, ep, side }
}

pub static KEYS: Keys = make_keys();
