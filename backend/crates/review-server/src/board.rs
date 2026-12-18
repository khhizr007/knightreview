//! Board helpers on top of `shakmaty`: material, perspective, FEN, phases.

use review_core::{Phase, Side};
use shakmaty::fen::{Epd, Fen};
use shakmaty::uci::UciMove;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{
    Board, CastlingMode, Chess, Color, EnPassantMode, Move, Position, Rank, Role, Square,
};

pub fn side(color: Color) -> Side {
    match color {
        Color::White => Side::White,
        Color::Black => Side::Black,
    }
}

/// Material values used by the reference engine's sacrifice gates (cp).
pub fn role_value(role: Role) -> i32 {
    match role {
        Role::Pawn => 100,
        Role::Knight | Role::Bishop => 300,
        Role::Rook => 500,
        Role::Queen => 900,
        Role::King => 0,
    }
}

pub fn material(board: &Board, color: Color) -> i32 {
    let m = board.material_side(color);
    i32::from(m.pawn) * 100
        + i32::from(m.knight) * 300
        + i32::from(m.bishop) * 300
        + i32::from(m.rook) * 500
        + i32::from(m.queen) * 900
}

/// Material balance from `color`'s point of view (cp).
pub fn balance(board: &Board, color: Color) -> i32 {
    material(board, color) - material(board, color.other())
}

pub fn fen(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Position key without move counters (used for book lookup and repetition).
pub fn epd(pos: &Chess) -> String {
    Epd::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Polyglot key of the position (64-bit Zobrist hash, Polyglot book format; en passant
/// counted only when a legal capture exists).
pub fn polyglot_key(pos: &Chess) -> u64 {
    pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
}

pub fn uci(m: Move, mode: CastlingMode) -> String {
    UciMove::from_move(m, mode).to_string()
}

pub fn parse_uci(pos: &Chess, text: &str) -> Option<Move> {
    let uci: UciMove = text.parse().ok()?;
    uci.to_move(pos).ok()
}

/// Draw by rule visible on the board alone (repetition is tracked by the caller).
pub fn is_board_draw(pos: &Chess) -> bool {
    pos.is_stalemate() || pos.is_insufficient_material() || pos.halfmoves() >= 100
}

/// The position with the other side to move and no en passant square (a null
/// move). `None` when the side to move is in check, when the result is not a
/// legal position, or when the new side to move has no legal move.
pub fn null_move(pos: &Chess) -> Option<Chess> {
    if pos.is_check() {
        return None;
    }
    pos.clone()
        .swap_turn()
        .ok()
        .filter(|p| !p.legal_moves().is_empty())
}

/// Non-pawn, non-king pieces on the board (both colours).
fn piece_count(board: &Board) -> u32 {
    (board.knights() | board.bishops() | board.rooks() | board.queens()).count() as u32
}

fn back_rank_sparse(board: &Board, color: Color) -> bool {
    let rank = if color == Color::White {
        Rank::First
    } else {
        Rank::Eighth
    };
    let own_on_rank = (board.by_color(color) & shakmaty::Bitboard::from_rank(rank)).count();
    own_on_rank < 4
}

/// Fallback phase heuristic (functional spec §9, open question 9). Callers
/// make it monotonic over the game.
pub fn raw_phase(board: &Board, ply: u32) -> Phase {
    let pieces = piece_count(board);
    if pieces <= 6 {
        Phase::Endgame
    } else if pieces <= 10
        || back_rank_sparse(board, Color::White)
        || back_rank_sparse(board, Color::Black)
        || ply >= 40
    {
        Phase::Middlegame
    } else {
        Phase::Opening
    }
}

/// The reference's endgame (phase 2 of its game-phase registry, `GamePhaseV2`) for each position of a
/// game (`positions[k + 1]` follows `moves[k]`). The pieces left on both sides weigh 9 or less (a
/// minor piece 1, a rook 2, a queen 3), counted at a position unless the game's next move gives
/// check, answers one or captures (the last position always counts); the first position counts as
/// it stands. Once reached it lasts. Not modelled: in the opening phase the reference reads the
/// position's own move instead, and waits out development moves.
pub fn reference_endgame(positions: &[Chess], moves: &[Move]) -> Vec<bool> {
    let light = |b: &Board| {
        (b.knights() | b.bishops()).count() + 2 * b.rooks().count() + 3 * b.queens().count() <= 9
    };
    let mut endgame = positions.first().is_some_and(|p| light(p.board()));
    let mut out = vec![endgame];
    for k in 0..moves.len() {
        let Some(node) = positions.get(k + 1) else {
            break;
        };
        let settled = match moves.get(k + 1) {
            None => true,
            Some(next) => {
                !node.is_check()
                    && !next.is_capture()
                    && !positions.get(k + 2).is_some_and(Position::is_check)
            }
        };
        endgame = endgame || (settled && light(node.board()));
        out.push(endgame);
    }
    out
}

/// Squares of a move for board highlighting (castling uses king → destination).
pub fn move_squares(m: Move) -> (Option<Square>, Square) {
    match m {
        Move::Castle { king, rook } => {
            let to = Square::from_coords(
                if rook.file() > king.file() {
                    shakmaty::File::G
                } else {
                    shakmaty::File::C
                },
                king.rank(),
            );
            (Some(king), to)
        }
        other => (other.from(), other.to()),
    }
}

/// The square of the piece a capture takes (behind the destination for en
/// passant).
pub fn captured_square(m: Move) -> Square {
    match m {
        Move::EnPassant { from, to } => Square::from_coords(to.file(), from.rank()),
        other => other.to(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_position_is_opening_with_equal_material() {
        let pos = Chess::default();
        assert_eq!(balance(pos.board(), Color::White), 0);
        assert_eq!(material(pos.board(), Color::White), 3900);
        assert_eq!(raw_phase(pos.board(), 0), Phase::Opening);
    }

    #[test]
    fn reference_endgame_waits_for_a_quiet_next_move() {
        // A queen trade leaves a rook and a bishop each: the position after the first capture
        // (weight 9) does not count while the next move is a capture, and the endgame starts at the
        // position the next quiet move leaves.
        let start: Chess = "r3k3/1b6/8/3q4/3Q4/8/8/R1B1K3 w - - 0 1"
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        let mut positions = vec![start];
        let mut moves = Vec::new();
        for uci in ["d4d5", "b7d5", "a1a2"] {
            let pos = positions.last().unwrap().clone();
            let m = parse_uci(&pos, uci).expect("legal");
            let mut next = pos.clone();
            next.play_unchecked(m);
            moves.push(m);
            positions.push(next);
        }
        assert_eq!(
            reference_endgame(&positions, &moves),
            vec![false, false, true, true]
        );
    }

    #[test]
    fn reference_endgame_counts_the_last_position() {
        let start: Chess = "r3k3/8/8/8/8/8/8/R3K3 w - - 0 1"
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        assert_eq!(reference_endgame(&[start], &[]), vec![true]);
    }

    #[test]
    fn polyglot_keys_match_the_published_values() {
        // Reference keys from the Polyglot book format description.
        let start = Chess::default();
        assert_eq!(polyglot_key(&start), 0x463b_9618_1691_fc9c);
        let mut pos = start;
        for (san, key) in [
            ("e4", 0x823c_9b50_fd11_4196),
            ("d5", 0x0756_b944_61c5_0fb0),
            ("e5", 0x662f_afb9_65db_29d4),
            ("f5", 0x22a4_8b5a_8e47_ff78), // en passant square f6 is capturable
            ("Ke2", 0x652a_607c_a3f2_42c1),
            ("Kf7", 0x00fd_d303_c946_bdd9),
        ] {
            let m = san
                .parse::<shakmaty::san::San>()
                .unwrap()
                .to_move(&pos)
                .unwrap();
            pos.play_unchecked(m);
            assert_eq!(polyglot_key(&pos), key, "after {san}");
        }
    }

    #[test]
    fn bare_kings_and_pawns_is_endgame() {
        let pos: Chess = "8/5k2/8/3p4/3P4/8/5K2/8 w - - 0 1"
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        assert_eq!(raw_phase(pos.board(), 60), Phase::Endgame);
    }
}
