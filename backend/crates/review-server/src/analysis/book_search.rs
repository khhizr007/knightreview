//! Which positions a review searches at its own budget, and which only Book moves read.
//!
//! A Book move's label needs no engine, but its position is still searched for the evaluation
//! graph and the lines shown on the move. Those searches can be cheaper
//! (`ReviewConfig::book_position_nodes`) as long as nothing that a non-Book move's grade, coach
//! note or accuracy uses comes from them. Besides the positions before and after it, a move reads
//! (`build_review`, `facts::judge_move`):
//!
//! - the two positions before those: the mover's value after their own previous move and the
//!   opponent's earlier value;
//! - the grade and the expected points lost of the opponent's previous move, which come from the
//!   positions around that move;
//! - the line material of the mover's own previous move, and that move's Great tag when this move
//!   is a capture or a passed-pawn push (the tag is read only then). A Great tag reads the
//!   positions around its own move and, under the same condition, the tag before it, so the chain
//!   is followed back;
//! - the threats that the mover's earlier moves left standing (the ignored-threat walk-back). A
//!   move's engine lines can decide such a threat only when a piece of its side stays threatened
//!   through the move, so those Book moves keep their position's full search;
//! - for the phase accuracies, whether the mover was completely lost before the move, which reads
//!   the score only when the opponent leads by `COMPLETELY_LOST_LEAD_CP` in material.
//!
//! The rest of a Book ply (its lines, scores, explanation and coach note), the graph, the initial
//! evaluation and the biggest swings among Book moves may come from the cheaper search.

use shakmaty::{Chess, Move, Position, Role};

use super::detectors::{STRONG_THREAT_CP, is_passed_pawn_push};
// The same exchange as the ignored-threat test this mirrors.
use super::see::reference as see;
use crate::board;

/// The material lead (cp) the opponent needs before the "completely lost" test of a move reads
/// the engine's score (`build_review`).
pub(crate) const COMPLETELY_LOST_LEAD_CP: i32 = 300;

/// Per position (one more than `moves`): whether its search keeps the review's own budget.
/// `false` only for positions that just Book moves and the evaluation graph read. `book` holds
/// one flag per move.
pub(crate) fn full_budget_positions(
    positions: &[Chess],
    moves: &[Move],
    book: &[bool],
) -> Vec<bool> {
    let n = moves.len();
    assert_eq!(positions.len(), n + 1, "one position more than moves");
    assert_eq!(book.len(), n, "one Book flag per move");
    let mut full = vec![false; n + 1];
    // A move reads the same side's previous Great tag only when it is a capture or a
    // passed-pawn push (`facts::judge_move`, the Great candidate test).
    let reads_previous_tag = |i: usize| {
        i >= 2 && (moves[i].is_capture() || is_passed_pawn_push(&positions[i], moves[i]))
    };

    // Book moves whose Great tag a later move reads.
    let mut tag_read = vec![false; n];
    for i in (0..n).filter(|&i| !book[i]) {
        mark_around(&mut full, i);
        if reads_previous_tag(i) {
            tag_read[i - 2] = true;
        }
    }
    // Follow the chain of tags back, latest first. A non-Book move in it is marked above already.
    for j in (0..n).rev() {
        if tag_read[j] && book[j] {
            mark_around(&mut full, j);
            if reads_previous_tag(j) {
                tag_read[j - 2] = true;
            }
        }
    }
    for j in (0..n).filter(|&j| book[j]) {
        let (before, after) = (&positions[j], &positions[j + 1]);
        let opponent = before.turn().other();
        if keeps_a_threatened_piece(before, after)
            || board::balance(before.board(), opponent) >= COMPLETELY_LOST_LEAD_CP
        {
            full[j] = true;
        }
    }
    full
}

/// Marks what move `i` reads directly: the positions before and after it and the two before
/// those.
fn mark_around(full: &mut [bool], i: usize) {
    for flag in &mut full[i.saturating_sub(2)..=i + 1] {
        *flag = true;
    }
}

/// The mover has a piece other than the king that stands on the same square before and after
/// the move and that the opponent can win by exchange both times (`STRONG_THREAT_CP`): the
/// first condition of the ignored-threat test (`detectors::reference_ignored_threat`). Without
/// such a piece a move ignores no threat, whatever its engine lines.
fn keeps_a_threatened_piece(before: &Chess, after: &Chess) -> bool {
    let mover = before.turn();
    let opponent = mover.other();
    after.board().by_color(mover).into_iter().any(|sq| {
        after.board().role_at(sq).is_some_and(|r| r != Role::King)
            && before.board().piece_at(sq) == after.board().piece_at(sq)
            && see::see(before.board(), sq, opponent) >= STRONG_THREAT_CP
            && see::see(after.board(), sq, opponent) >= STRONG_THREAT_CP
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;
    use shakmaty::san::San;

    /// The positions and moves of a line of SAN moves from `fen` (the start position if `None`).
    fn line(fen: Option<&str>, sans: &str) -> (Vec<Chess>, Vec<Move>) {
        let mut pos: Chess = match fen {
            Some(f) => f
                .parse::<Fen>()
                .unwrap()
                .into_position(CastlingMode::Standard)
                .unwrap(),
            None => Chess::default(),
        };
        let mut positions = vec![pos.clone()];
        let mut moves = Vec::new();
        for san in sans.split_whitespace() {
            let m = san.parse::<San>().unwrap().to_move(&pos).unwrap();
            pos.play_unchecked(m);
            moves.push(m);
            positions.push(pos.clone());
        }
        (positions, moves)
    }

    /// Book flags: the first `n` moves of `total`.
    fn book(n: usize, total: usize) -> Vec<bool> {
        (0..total).map(|i| i < n).collect()
    }

    /// The positions marked `false`.
    fn cheap(full: &[bool]) -> Vec<usize> {
        (0..full.len()).filter(|&p| !full[p]).collect()
    }

    // Knight moves only: no capture, no pawn push, no threatened piece, equal material.
    const SHUFFLE: &str = "Nf3 Nf6 Ng1 Ng8 Nf3 Nf6 Ng1 Ng8 Nc3 Nc6 Nb1 Nb8";

    #[test]
    fn without_book_moves_every_position_keeps_the_full_search() {
        let (positions, moves) = line(None, SHUFFLE);
        let full = full_budget_positions(&positions, &moves, &book(0, moves.len()));
        assert!(full.iter().all(|f| *f));
    }

    #[test]
    fn a_non_book_move_keeps_its_two_positions_and_the_two_before() {
        let (positions, moves) = line(None, SHUFFLE);
        // Moves 0..=7 are Book; move 8 (Nc3) is the first that is not.
        let full = full_budget_positions(&positions, &moves, &book(8, moves.len()));
        assert_eq!(cheap(&full), vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_game_that_ends_in_book_needs_no_full_search() {
        let (positions, moves) = line(None, SHUFFLE);
        let full = full_budget_positions(&positions, &moves, &book(moves.len(), moves.len()));
        assert_eq!(cheap(&full).len(), positions.len());
    }

    #[test]
    fn a_book_run_inside_the_game_keeps_what_its_neighbours_read() {
        let (positions, moves) = line(None, SHUFFLE);
        // Moves 2..=7 are Book again (a transposition), moves 0, 1 and 8.. are not.
        let flags: Vec<bool> = (0..moves.len()).map(|i| (2..=7).contains(&i)).collect();
        let full = full_budget_positions(&positions, &moves, &flags);
        // Move 1 reads positions 0..=2, move 8 reads 6..=9.
        assert_eq!(cheap(&full), vec![3, 4, 5]);
    }

    #[test]
    fn captures_follow_the_great_tag_chain_back() {
        // 2.exd5 and 3.dxc6 are captures by White; 3...Nxc6 by Black.
        let (positions, moves) = line(None, "e4 d5 exd5 c6 dxc6 Nxc6 Nf3 Nf6");
        // Moves 0..=3 Book. Move 4 (dxc6, a capture) reads the tag of move 2 (exd5, a capture),
        // which reads the tag of move 0: everything keeps the full search.
        let full = full_budget_positions(&positions, &moves, &book(4, moves.len()));
        assert_eq!(cheap(&full), Vec::<usize>::new());

        // The same opening with quiet non-Book moves: only their windows are kept.
        let (positions, moves) = line(None, "e4 d5 exd5 c6 Nf3 Nf6 Nc3 Bg4");
        let full = full_budget_positions(&positions, &moves, &book(4, moves.len()));
        assert_eq!(cheap(&full), vec![0, 1]);
    }

    #[test]
    fn a_book_move_that_leaves_a_threatened_piece_keeps_its_position() {
        // After 2.e5 the knight on f6 is attacked by a pawn; 2...d6 and 3...Bg4 leave it there.
        let (positions, moves) = line(None, "e4 Nf6 e5 d6 Nf3 Bg4 d4 e6 Be2 Be7");
        assert!(keeps_a_threatened_piece(&positions[3], &positions[4]));
        assert!(keeps_a_threatened_piece(&positions[5], &positions[6]));
        assert!(!keeps_a_threatened_piece(&positions[0], &positions[1]));
        assert!(
            !keeps_a_threatened_piece(&positions[2], &positions[3]),
            "2.e5 moves the pawn"
        );
        // Moves 0..=7 Book: move 8 keeps positions 6.., the two ignoring moves keep 3 and 5.
        let full = full_budget_positions(&positions, &moves, &book(8, moves.len()));
        assert_eq!(cheap(&full), vec![0, 1, 2, 4]);
    }

    #[test]
    fn a_material_lead_keeps_the_completely_lost_test_exact() {
        // White starts without the b1 knight: before each White move Black leads by 300.
        let (positions, moves) = line(
            Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/R1BQKBNR w KQkq - 0 1"),
            "Nf3 Nf6 Ng1 Ng8 Nf3 Nf6",
        );
        let full = full_budget_positions(&positions, &moves, &book(moves.len(), moves.len()));
        assert_eq!(cheap(&full), vec![1, 3, 5, 6]);
    }
}
