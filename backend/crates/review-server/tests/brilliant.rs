//! Brilliant detection end to end, on scripted engine lines.

mod common;

use std::sync::Arc;

use common::ScriptedEngine;
use review_core::{Classification, ReviewConfig};
use review_server::analysis::model::ReviewResult;
use review_server::analysis::{ReviewRequest, run_review};
use review_server::engine::{Evaluator, SearchLimit};
use review_server::pgn::parse_pgn;
use tokio_util::sync::CancellationToken;

/// Castled black king, white bishop on d3 aiming at h7 (Greek gift).
const GREEK_GIFT: &str = "r1bq1rk1/pppn1ppp/4p3/3pP3/1b1P4/2NB1N2/PPP2PPP/R1BQK2R w KQ - 0 8";

async fn review(movetext: &str, engine: ScriptedEngine) -> ReviewResult {
    let pgn = format!(
        "[White \"W\"]\n[Black \"B\"]\n[WhiteElo \"2000\"]\n[BlackElo \"2000\"]\n\
         [SetUp \"1\"]\n[FEN \"{GREEK_GIFT}\"]\n\n{movetext} *\n"
    );
    let game = parse_pgn(&pgn).unwrap().remove(0).unwrap();
    let evaluator: Arc<dyn Evaluator> = Arc::new(engine);
    run_review(
        ReviewRequest {
            game,
            limit: SearchLimit::Depth { depth: 1 },
            multipv: 3,
            config: ReviewConfig::default(),
            player_side: None,
        },
        evaluator,
        common::openings(),
        CancellationToken::new(),
        Arc::new(|_, _| {}),
    )
    .await
    .unwrap()
}

fn first_move(r: &ReviewResult) -> Option<Classification> {
    r.plies[0].classification
}

#[tokio::test]
async fn hanging_piece_sacrifice_rated_best_is_brilliant() {
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[
            (150, &["d3h7", "g8h7", "f3g5"]),
            (-30, &["c1d2"]),
            (-40, &["e1g1"]),
        ],
    );
    let r = review("8. Bxh7+ Kxh7", engine).await;
    assert_eq!(first_move(&r), Some(Classification::Brilliant));
}

#[tokio::test]
async fn near_best_sacrifice_is_brilliant() {
    // A move graded Good or better qualifies when the best move does not force
    // mate, so the sacrifice need not be the engine's first choice.
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[(150, &["c1d2"]), (140, &["d3h7", "g8h7"]), (-40, &["e1g1"])],
    );
    let r = review("8. Bxh7+ Kxh7", engine).await;
    assert_eq!(first_move(&r), Some(Classification::Brilliant));
}

#[tokio::test]
async fn sacrifice_when_completely_winning_anyway_is_not_brilliant() {
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[
            (900, &["d3h7", "g8h7", "f3g5"]),
            (700, &["c1d2"]),
            (650, &["e1g1"]),
        ],
    );
    let r = review("8. Bxh7+ Kxh7", engine).await;
    assert_eq!(first_move(&r), Some(Classification::Best));
}

#[tokio::test]
async fn sacrifice_with_a_safe_alternative_is_still_brilliant() {
    // Most Brilliants in the calibration games have a second-best move almost as good; a
    // sacrifice that is the only good move is not required.
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[(150, &["d3h7", "g8h7"]), (140, &["c1d2"]), (130, &["e1g1"])],
    );
    let r = review("8. Bxh7+ Kxh7", engine).await;
    assert_eq!(first_move(&r), Some(Classification::Brilliant));
}

#[tokio::test]
async fn sacrifice_that_leaves_a_bad_position_is_not_brilliant() {
    // "You should not be in a bad position after a Brilliant move."
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[
            (-150, &["d3h7", "g8h7"]),
            (-300, &["c1d2"]),
            (-320, &["e1g1"]),
        ],
    );
    let r = review("8. Bxh7+ Kxh7", engine).await;
    assert!(r.plies[0].ep_after < 0.50);
    assert_ne!(first_move(&r), Some(Classification::Brilliant));
}

#[tokio::test]
async fn trade_the_opponent_starts_later_is_not_brilliant() {
    // a3 Bxc3+ bxc3: the line drops a piece for one ply, but nothing is given up.
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[
            (60, &["a2a3", "b4c3", "b2c3"]),
            (40, &["c1d2"]),
            (30, &["e1g1"]),
        ],
    );
    let r = review("8. a3 Bxc3+ 9. bxc3", engine).await;
    assert_eq!(first_move(&r), Some(Classification::Best));
}

#[tokio::test]
async fn quiet_best_move_is_never_brilliant() {
    let engine = ScriptedEngine::default().script(
        GREEK_GIFT,
        &[(60, &["e1g1"]), (-100, &["c1d2"]), (-120, &["a2a3"])],
    );
    let r = review("8. O-O", engine).await;
    assert_ne!(first_move(&r), Some(Classification::Brilliant));
}

/// 18...Re8 left the queen on b4 behind the b3 bishop (a reported game, both players under 1000).
const DISCOVERED_BXF7: &str = "r1b1r1k1/1p3ppp/1p3n2/5P2/1q2pQ2/1B2B3/P1P3PP/1R3RK1 w - - 2 19";

async fn review_bxf7(elo: u32, config: ReviewConfig) -> ReviewResult {
    let pgn = format!(
        "[White \"W\"]\n[Black \"B\"]\n[WhiteElo \"{elo}\"]\n[BlackElo \"{elo}\"]\n\
         [SetUp \"1\"]\n[FEN \"{DISCOVERED_BXF7}\"]\n\n19. Bxf7+ Kxf7 *\n"
    );
    let game = parse_pgn(&pgn).unwrap().remove(0).unwrap();
    let engine = ScriptedEngine::default().script(
        DISCOVERED_BXF7,
        &[
            (850, &["b3f7", "g8f7", "b1b4"]),
            (100, &["e3d4"]),
            (50, &["g1h1"]),
        ],
    );
    let evaluator: Arc<dyn Evaluator> = Arc::new(engine);
    run_review(
        ReviewRequest {
            game,
            limit: SearchLimit::Depth { depth: 1 },
            multipv: 3,
            config,
            player_side: None,
        },
        evaluator,
        common::openings(),
        CancellationToken::new(),
        Arc::new(|_, _| {}),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn sacrifice_of_a_piece_safe_where_it_stands_is_brilliant() {
    // 19.Bxf7+ gives the bishop and uncovers Rb1's attack on the queen. Every square the bishop
    // could go to loses it, but it stood safe on b3, so it is not a doomed piece.
    let r = review_bxf7(986, ReviewConfig::default()).await;
    assert_eq!(first_move(&r), Some(Classification::Brilliant));
    // Counting only the squares the bishop could go to made it look doomed: no Brilliant.
    let mut legacy = ReviewConfig::default();
    legacy.brilliant.ref_safe_square_own = false;
    let r = review_bxf7(986, legacy).await;
    assert_ne!(first_move(&r), Some(Classification::Brilliant));
}

#[tokio::test]
async fn sacrifice_that_wins_more_by_discovery_is_no_brilliant_in_high_rated_games() {
    // From 1000 up, a bishop given for a pawn while the move uncovers an attack on the queen is a
    // disguised trade, not a sacrifice.
    let r = review_bxf7(1500, ReviewConfig::default()).await;
    assert_ne!(first_move(&r), Some(Classification::Brilliant));
}
