//! Static exchange evaluation (SEE).
//!
//! `see` plays out the capture sequence on one square, each side capturing
//! with its least valuable piece and free to stop when continuing would lose
//! material (the standard swap list). Attackers are recomputed as pieces
//! leave the board, so x-ray attackers behind them join in. Pieces pinned to
//! their king only capture along the pin line, and a king never captures
//! into an attacked square. Promotions during the exchange are ignored.

use shakmaty::{Bitboard, Board, Chess, Color, Position, Role, Square, attacks};

use crate::board;

/// Exchange value of a piece (cp): the reference piece values, with the king
/// at 99999 as in the reference sacrifice gates.
pub fn value(role: Role) -> i32 {
    match role {
        Role::King => 99_999,
        other => board::role_value(other),
    }
}

/// Material (cp) that `attacker` wins by capturing first on `sq` and then
/// exchanging as long as it pays. Zero when `sq` holds no `attacker.other()`
/// piece or no piece of `attacker` can capture there. Negative when the only
/// captures lose material.
pub fn see(board: &Board, sq: Square, attacker: Color) -> i32 {
    let Some(target) = board.piece_at(sq) else {
        return 0;
    };
    if target.color == attacker {
        return 0;
    }
    let (white_pins, black_pins) = (pinned(board, Color::White), pinned(board, Color::Black));
    let may_capture = |color: Color, from: Square| {
        let pins = match color {
            Color::White => white_pins,
            Color::Black => black_pins,
        };
        !pins.contains(from)
            || board
                .king_of(color)
                .is_some_and(|king| attacks::aligned(from, sq, king))
    };
    let least_valuable = |color: Color, occupied: Bitboard| {
        let candidates = board.attacks_to(sq, color, occupied) & occupied;
        [
            Role::Pawn,
            Role::Knight,
            Role::Bishop,
            Role::Rook,
            Role::Queen,
            Role::King,
        ]
        .into_iter()
        .find_map(|role| {
            (candidates & board.by_role(role))
                .into_iter()
                .find(|&from| may_capture(color, from))
                .map(|from| (from, role))
        })
    };

    let mut occupied = board.occupied();
    let mut gain = [0i32; 32];
    let mut depth = 0;
    gain[0] = value(target.role);
    let mut side = attacker;
    let Some(mut capturer) = least_valuable(side, occupied) else {
        return 0;
    };
    loop {
        let (from, role) = capturer;
        // A king may not capture a defended piece.
        if role == Role::King && least_valuable(side.other(), occupied.without(from)).is_some() {
            break;
        }
        depth += 1;
        // Score if the other side now recaptures the piece that just captured. No
        // early cut-off: it would keep the sign but not the exact value.
        gain[depth] = value(role) - gain[depth - 1];
        if depth == gain.len() - 1 {
            break;
        }
        occupied.discard(from);
        side = side.other();
        match least_valuable(side, occupied) {
            Some(next) => capturer = next,
            None => break,
        }
    }
    // No legal first capture. Otherwise gain[depth] assumed a recapture that never
    // came, so only the entries below it are folded back.
    if depth == 0 {
        return 0;
    }
    while depth > 1 {
        depth -= 1;
        gain[depth - 1] = -(-gain[depth - 1]).max(gain[depth]);
    }
    gain[0]
}

/// Material the side to move in `pos` wins by capturing on `sq` now: the SEE
/// of the exchange if a legal capture there exists, otherwise zero.
pub fn capture_gain(pos: &Chess, sq: Square) -> i32 {
    let can_capture = pos
        .capture_moves()
        .iter()
        .any(|m| m.to() == sq && !m.is_en_passant());
    if can_capture {
        see(pos.board(), sq, pos.turn()).max(0)
    } else {
        0
    }
}

/// The reference's exchange (`Position::see_gain`), for the tests that follow the reference's
/// sacrifice and safe-square rules. Checked against the reference's own threat and safe-square
/// tables, run in its code:
/// - a capture may not uncover an attack on the capturer's own king through the square it leaves,
///   with the board as the exchange has left it: a piece pinned to its king is freed once its
///   pinner has captured on the square, and a piece that an earlier capture pins may not recapture;
/// - after a move or capture that uncovers a check on the other king through the square it left,
///   only that king may take back;
/// - a check that stood before the exchange is ignored, and a king never takes onto an attacked
///   square;
/// - a pawn that captures onto its last rank promotes to a queen.
pub mod reference {
    use shakmaty::{Bitboard, Board, Chess, Color, Move, Position, Rank, Role, Square, attacks};

    pub use super::value;

    /// Material (cp) that `attacker` wins by capturing first on `sq` and then exchanging as long
    /// as it pays (the first capture is the least valuable allowed one). Zero when `sq` holds no
    /// `attacker.other()` piece or no piece of `attacker` may capture there. Negative when the only
    /// captures lose material.
    pub fn see(board: &Board, sq: Square, attacker: Color) -> i32 {
        see_after(board, sq, attacker, None)
    }

    /// [`see`] right after the piece on `sq` arrived there from `vacated`: if that move uncovered a
    /// check on `attacker`'s king, only the king may take.
    pub fn see_after(board: &Board, sq: Square, attacker: Color, vacated: Option<Square>) -> i32 {
        let Some(target) = board.piece_at(sq) else {
            return 0;
        };
        if target.color == attacker {
            return 0;
        }
        let first = |side: Color, occupied: Bitboard, prev: Option<Square>| {
            least_valuable(board, sq, side, occupied, prev)
        };
        exchange(board, sq, attacker, target.role, vacated, first)
    }

    /// Material the side to move in `pos` wins by capturing on `sq` now: the exchange above, from
    /// the least valuable legal capture there, or zero when there is none.
    pub fn capture_gain(pos: &Chess, sq: Square) -> i32 {
        let board = pos.board();
        let Some(target) = board.piece_at(sq) else {
            return 0;
        };
        if target.color == pos.turn() {
            return 0;
        }
        let side = pos.turn();
        let legal_first = |s: Color, occupied: Bitboard, prev: Option<Square>| {
            if s != side || prev.is_some() {
                return least_valuable(board, sq, s, occupied, prev);
            }
            let candidates = board.attacks_to(sq, s, occupied) & board.by_color(s);
            ROLES.into_iter().find_map(|role| {
                (candidates & board.by_role(role))
                    .into_iter()
                    .find_map(|from| {
                        let m = Move::Normal {
                            role,
                            from,
                            capture: Some(target.role),
                            to: sq,
                            promotion: promotes(s, role, sq).then_some(Role::Queen),
                        };
                        pos.is_legal(m).then_some((from, role))
                    })
            })
        };
        exchange(board, sq, side, target.role, None, legal_first).max(0)
    }

    const ROLES: [Role; 6] = [
        Role::Pawn,
        Role::Knight,
        Role::Bishop,
        Role::Rook,
        Role::Queen,
        Role::King,
    ];

    fn promotes(side: Color, role: Role, sq: Square) -> bool {
        role == Role::Pawn
            && sq.rank()
                == match side {
                    Color::White => Rank::Eighth,
                    Color::Black => Rank::First,
                }
    }

    /// Sliders of `by` that attack `king` with `occupied` but not with `blocked` added.
    fn uncovered(
        board: &Board,
        king: Square,
        by: Bitboard,
        occupied: Bitboard,
        blocked: Square,
    ) -> Bitboard {
        let shut = occupied.with(blocked);
        let diagonal = board.bishops() | board.queens();
        let straight = board.rooks() | board.queens();
        let now = (attacks::bishop_attacks(king, occupied) & diagonal)
            | (attacks::rook_attacks(king, occupied) & straight);
        let before = (attacks::bishop_attacks(king, shut) & diagonal)
            | (attacks::rook_attacks(king, shut) & straight);
        now & !before & by
    }

    /// The least valuable piece of `side` that may capture on `sq` with `occupied` the pieces still
    /// on the board, after the capture (or move) that left `prev`.
    fn least_valuable(
        board: &Board,
        sq: Square,
        side: Color,
        occupied: Bitboard,
        prev: Option<Square>,
    ) -> Option<(Square, Role)> {
        let here = Bitboard::from_square(sq);
        // The other side's pieces still standing, other than the one on `sq` (it is taken).
        let enemies = board.by_color(side.other()) & occupied & !here;
        let king = board.king_of(side);
        // A check the last capture uncovered: only the king may answer it by taking.
        let only_king = match (prev, king) {
            (Some(p), Some(k)) => !uncovered(board, k, enemies, occupied, p).is_empty(),
            _ => false,
        };
        let candidates = board.attacks_to(sq, side, occupied) & occupied & board.by_color(side);
        ROLES.into_iter().find_map(|role| {
            if only_king && role != Role::King {
                return None;
            }
            (candidates & board.by_role(role))
                .into_iter()
                .find(|&from| {
                    let after = occupied.without(from);
                    if role == Role::King {
                        (board.attacks_to(sq, side.other(), after) & enemies).is_empty()
                    } else {
                        king.is_none_or(|k| uncovered(board, k, enemies, after, from).is_empty())
                    }
                })
                .map(|from| (from, role))
        })
    }

    /// Plays the exchange on `sq` (holding a `target`), `side` capturing first with `next`'s
    /// choice, and returns what `side` wins.
    fn exchange(
        board: &Board,
        sq: Square,
        side: Color,
        target: Role,
        vacated: Option<Square>,
        next: impl Fn(Color, Bitboard, Option<Square>) -> Option<(Square, Role)>,
    ) -> i32 {
        // What each capture of the sequence wins: the piece standing on `sq`, plus a promotion.
        let mut won = [0i32; 32];
        let mut n = 0;
        let mut standing = value(target);
        let mut occupied = board.occupied();
        let mut prev = vacated;
        let mut side = side;
        while n < won.len() {
            let Some((from, role)) = next(side, occupied, prev) else {
                break;
            };
            let promotion = promotes(side, role, sq);
            won[n] = standing
                + if promotion {
                    value(Role::Queen) - value(Role::Pawn)
                } else {
                    0
                };
            standing = if promotion {
                value(Role::Queen)
            } else {
                value(role)
            };
            n += 1;
            occupied.discard(from);
            prev = Some(from);
            side = side.other();
        }
        if n == 0 {
            return 0;
        }
        // Each side takes back only when that pays; the first capture is made.
        let mut net = won[n - 1];
        for k in (0..n - 1).rev() {
            net = won[k] - net.max(0);
        }
        net
    }
}

/// Pieces of `color` pinned to their own king by an enemy slider.
fn pinned(board: &Board, color: Color) -> Bitboard {
    let Some(king) = board.king_of(color) else {
        return Bitboard::EMPTY;
    };
    let enemy = board.by_color(color.other());
    let snipers = (attacks::rook_attacks(king, Bitboard::EMPTY) & board.rooks_and_queens())
        | (attacks::bishop_attacks(king, Bitboard::EMPTY) & board.bishops_and_queens());
    let mut pins = Bitboard::EMPTY;
    for sniper in snipers & enemy {
        let blockers = attacks::between(king, sniper) & board.occupied();
        if blockers.count() == 1 {
            pins.add(blockers & board.by_color(color));
        }
    }
    pins
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;

    fn pos(fen: &str) -> Chess {
        fen.parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap()
    }

    fn see_at(fen: &str, sq: Square) -> i32 {
        let p = pos(fen);
        see(p.board(), sq, p.turn())
    }

    #[test]
    fn undefended_piece_is_won_outright() {
        assert_eq!(see_at("4k3/8/8/3n4/8/8/8/3RK3 w - - 0 1", Square::D5), 300);
    }

    #[test]
    fn defended_pawn_costs_the_capturing_rook() {
        // Rxd5 exd5: rook for pawn, so the capture loses 400.
        assert_eq!(
            see_at("4k3/8/4p3/3p4/8/8/8/3RK3 w - - 0 1", Square::D5),
            -400
        );
    }

    #[test]
    fn piece_defended_only_by_a_pawn_is_still_won_by_a_pawn() {
        // exd5 exd5: knight for pawn.
        assert_eq!(
            see_at("4k3/8/4p3/3n4/4P3/8/8/4K3 w - - 0 1", Square::D5),
            200
        );
    }

    #[test]
    fn x_ray_attackers_join_the_exchange() {
        // Doubled rooks against one defender: Rxd5 Rxd5 Rxd5 wins the knight.
        assert_eq!(
            see_at("3rk3/8/8/3n4/8/8/3R4/3RK3 w - - 0 1", Square::D5),
            300
        );
        // Without the second rook the knight is defended: Rxd5 Rxd5 loses the exchange.
        assert_eq!(
            see_at("3rk3/8/8/3n4/8/8/8/3RK3 w - - 0 1", Square::D5),
            -200
        );
    }

    #[test]
    fn king_does_not_capture_a_defended_piece() {
        // Kxe2 is illegal because the rook on e8 defends e2.
        assert_eq!(see_at("4r1k1/8/8/8/8/8/4n3/4K3 w - - 0 1", Square::E2), 0);
        // Undefended: the king takes it.
        assert_eq!(see_at("6k1/8/8/8/8/8/4n3/4K3 w - - 0 1", Square::E2), 300);
    }

    #[test]
    fn pinned_piece_does_not_capture_off_the_pin_line() {
        // The knight on e4 is pinned by the rook on e8 and cannot take on d6... it cannot
        // move at all; a rook on d1 can.
        assert_eq!(see_at("4r1k1/8/3b4/8/4N3/8/8/4K3 w - - 0 1", Square::D6), 0);
        assert_eq!(
            see_at("4r1k1/8/3b4/8/4N3/8/8/3RK3 w - - 0 1", Square::D6),
            300
        );
    }

    #[test]
    fn capture_gain_needs_a_legal_capture() {
        // Black is in check from the bishop, so ...exd5 is not available.
        let p = pos("4k3/8/4p3/1B1N4/8/8/8/4K3 b - - 0 1");
        assert!(p.is_check());
        assert_eq!(capture_gain(&p, Square::D5), 0);
        let p = pos("4k3/8/4p3/3N4/8/8/8/4K3 b - - 0 1");
        assert_eq!(capture_gain(&p, Square::D5), 300);
    }

    fn reference_at(fen: &str, sq: Square) -> i32 {
        let p = pos(fen);
        reference::see(p.board(), sq, p.turn())
    }

    #[test]
    fn reference_exchange_keeps_the_plain_cases() {
        for (fen, sq, value) in [
            ("4k3/8/8/3n4/8/8/8/3RK3 w - - 0 1", Square::D5, 300),
            ("4k3/8/4p3/3p4/8/8/8/3RK3 w - - 0 1", Square::D5, -400),
            ("4k3/8/4p3/3n4/4P3/8/8/4K3 w - - 0 1", Square::D5, 200),
            ("3rk3/8/8/3n4/8/8/3R4/3RK3 w - - 0 1", Square::D5, 300),
            ("3rk3/8/8/3n4/8/8/8/3RK3 w - - 0 1", Square::D5, -200),
            ("4r1k1/8/8/8/8/8/4n3/4K3 w - - 0 1", Square::E2, 0),
            ("6k1/8/8/8/8/8/4n3/4K3 w - - 0 1", Square::E2, 300),
            ("4r1k1/8/3b4/8/4N3/8/8/4K3 w - - 0 1", Square::D6, 0),
            ("4r1k1/8/3b4/8/4N3/8/8/3RK3 w - - 0 1", Square::D6, 300),
        ] {
            assert_eq!(reference_at(fen, sq), value, "{fen}");
            assert_eq!(see_at(fen, sq), value, "{fen}");
        }
        let p = pos("4k3/8/4p3/1B1N4/8/8/8/4K3 b - - 0 1");
        assert_eq!(reference::capture_gain(&p, Square::D5), 0);
    }

    #[test]
    fn a_pinned_piece_takes_back_once_its_pinner_has_taken() {
        // ...Rb8: the c6 knight is pinned by the b5 queen, but Qxb8 takes the queen off the pin
        // line, so Nxb8 wins it.
        let fen = "1rb1k2r/p1p2pp1/2nqpb1p/1Q6/3P4/2P1N3/PP3PPP/R3KB1R w KQk - 1 15";
        assert_eq!(see_at(fen, Square::B8), 500);
        assert_eq!(reference_at(fen, Square::B8), -400);
    }

    #[test]
    fn a_capture_can_pin_the_piece_that_would_take_back() {
        // gxh6 opens the g-file: the g7 pawn is then pinned to its king by the g4 queen.
        let fen = "r2q1rk1/1bp1bpp1/p6p/1p1pp1P1/4P1QP/2PP4/PP1N1P2/R3K1NR w KQ - 0 16";
        assert_eq!(see_at(fen, Square::H6), 0);
        assert_eq!(reference_at(fen, Square::H6), 100);
    }

    #[test]
    fn a_capture_that_uncovers_check_cannot_be_taken_back() {
        // dxc6 uncovers the b3 bishop's check on g8, so ...bxc6 is not allowed.
        let fen = "r4rk1/pp4pp/2p5/2bPNpq1/3n4/1BNP2B1/PPP2PK1/R2Q1R2 w - - 0 17";
        assert_eq!(see_at(fen, Square::C6), 0);
        assert_eq!(reference_at(fen, Square::C6), 100);
        // The same holds for the move that put the piece there: Rb2 uncovers the a6 bishop's
        // check, so the rook on b2 cannot be taken.
        let p = pos("2k3nr/5ppp/B3p3/8/8/5PP1/1Rr4P/5R1K b - - 2 28");
        assert_eq!(
            reference::see_after(p.board(), Square::B2, Color::Black, Some(Square::B7)),
            0
        );
        assert_eq!(reference::see(p.board(), Square::B2, Color::Black), 500);
    }

    #[test]
    fn a_check_that_stood_before_the_exchange_is_ignored() {
        // White's king is in check from the e5 bishop, yet the reference lets Bxb4 take the pawn
        // that just arrived on b4.
        let fen = "r6r/4k3/p6p/B2Pb3/1p2N1b1/1B6/P1P2P1K/4RR2 w - - 2 26";
        let p = pos(fen);
        assert_eq!(
            reference::see_after(p.board(), Square::B4, Color::White, Some(Square::B5)),
            100
        );
    }

    #[test]
    fn a_pawn_that_takes_on_its_last_rank_promotes() {
        // ...Rxb8 cxb8=Q: the queen on b8 is safe.
        let fen = "rQn2k1r/2P2pb1/3p1q1p/3Pp3/4P1b1/4BN2/NKP2PP1/3R3R b - - 4 22";
        assert_eq!(see_at(fen, Square::B8), 400);
        assert_eq!(reference_at(fen, Square::B8), -400);
    }
}
