//! Review pipeline on a deterministic fake engine.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use common::FakeEngine;
use review_core::{Classification, Eval, ReviewConfig, Side};
use review_server::analysis::model::ReviewResult;
use review_server::analysis::{ReviewError, ReviewRequest, run_review};
use review_server::engine::{
    AnalysisRequest, EngineError, Evaluator, PositionAnalysis, SearchLimit,
};
use review_server::pgn::parse_pgn;
use tokio_util::sync::CancellationToken;

fn request(fixture: &str) -> ReviewRequest {
    let game = parse_pgn(&common::fixture(fixture))
        .unwrap()
        .remove(0)
        .unwrap();
    ReviewRequest {
        game,
        limit: SearchLimit::Depth { depth: 1 },
        multipv: 3,
        config: ReviewConfig::default(),
        player_side: None,
    }
}

async fn review(fixture: &str) -> ReviewResult {
    let engine: Arc<dyn Evaluator> = Arc::new(FakeEngine::default());
    run_review(
        request(fixture),
        engine,
        common::openings(),
        CancellationToken::new(),
        Arc::new(|_, _| {}),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn scholars_mate_review() {
    let r = review("scholars_mate.pgn").await;
    assert_eq!(r.plies.len(), 7);
    assert_eq!(r.graph.len(), 8, "one graph point per position");
    assert_eq!(
        r.rating_used, 1400,
        "max(WhiteElo, BlackElo) + offset 200, clamped"
    );

    // Opening moves are in the public opening list.
    assert_eq!(r.plies[0].classification, Some(Classification::Book));
    assert!(r.plies[0].is_book);

    // 3...Nf6 walks into mate: a blunder that shows the best move.
    let nf6 = &r.plies[5];
    assert_eq!(nf6.san, "Nf6");
    assert_eq!(nf6.mover, Side::Black);
    assert_eq!(nf6.classification, Some(Classification::Blunder));
    assert!(nf6.show_best_move && nf6.best_move.is_some());
    assert!(nf6.is_critical);
    assert_eq!(
        nf6.eval_after,
        Eval::Mate {
            winner: Side::White,
            moves: 1
        }
    );

    // 4.Qxf7# is the engine's best move and ends the game.
    let mate = &r.plies[6];
    assert_eq!(mate.san, "Qxf7#");
    assert!(mate.played_is_best && mate.flags.checkmate);
    assert_eq!(mate.classification, Some(Classification::Best));
    assert_eq!(mate.accuracy, Some(100.0));
    assert_eq!(
        mate.eval_after,
        Eval::Mate {
            winner: Side::White,
            moves: 0
        }
    );

    // Summary is consistent with the per-move data.
    assert_eq!(r.black.blunders, 1);
    assert!(r.white.accuracy.overall.unwrap() > r.black.accuracy.overall.unwrap());
    assert!(r.critical_moments.contains(&6));
    assert_eq!(r.biggest_swings.first(), Some(&6));
    assert!(r.graph.last().unwrap().white_expected_points > 0.999);
}

#[tokio::test]
async fn a_key_book_decides_book_moves_by_the_positions_before_and_after() {
    // Positions 0..=8 (start to 4...Bxf3) are in the key book; 3...Bg4's position is notable.
    let positions = request("opera_game.pgn").game.positions;
    let openings = common::openings_with_keys(&positions, 8, &[6]);
    let run = |config: ReviewConfig| {
        let mut req = request("opera_game.pgn");
        req.config = config;
        let engine: Arc<dyn Evaluator> = Arc::new(FakeEngine::default());
        run_review(
            req,
            engine,
            openings.clone(),
            CancellationToken::new(),
            Arc::new(|_, _| {}),
        )
    };
    let r = run(ReviewConfig::default()).await.unwrap();
    let book: Vec<bool> = r.plies.iter().map(|p| p.is_book).collect();
    let mut expected = vec![true, true, true, true, true, false, false, true];
    expected.resize(r.plies.len(), false);
    assert_eq!(
        book, expected,
        "into and out of the notable position are not Book"
    );
    for p in &r.plies {
        assert_eq!(
            p.classification == Some(Classification::Book),
            p.is_book,
            "ply {} {}",
            p.ply,
            p.san
        );
    }
    assert!(
        r.notes
            .iter()
            .any(|n| n == "Book moves come from the configured opening book.")
    );

    // The strict option stops at the first move that is not Book.
    let strict = run(ReviewConfig {
        book_requires_unbroken: true,
        ..ReviewConfig::default()
    })
    .await
    .unwrap();
    let book: Vec<bool> = strict.plies.iter().map(|p| p.is_book).collect();
    let mut expected = vec![true; 5];
    expected.resize(strict.plies.len(), false);
    assert_eq!(book, expected);
}

#[tokio::test]
async fn missed_mate_in_one_is_a_miss() {
    let r = review("missed_mate.pgn").await;
    let qf3 = &r.plies[6];
    assert_eq!(qf3.san, "Qf3");
    assert_eq!(qf3.classification, Some(Classification::Miss));
    assert_eq!(qf3.miss_kind, Some(review_core::MissKind::Mate));
    assert_eq!(
        qf3.best_move.as_ref().map(|m| m.san.as_str()),
        Some("Qxf7#")
    );
    assert!(
        qf3.explanation
            .iter()
            .any(|s| s.contains("Qxf7# forces mate in 1 move")),
        "{:?}",
        qf3.explanation
    );
}

#[tokio::test]
async fn stalemate_final_position_is_not_searched() {
    let engine = Arc::new(FakeEngine::default());
    let evaluator: Arc<dyn Evaluator> = engine.clone();
    let mut req = request("stalemate.pgn");
    // Count only the main searches, not the shallow Great Find ones.
    req.config.great_find.easy_search_depth = 0;
    req.config.coach.threat_search_depth = 0;
    let positions = req.game.positions.len() as u32;
    let r = run_review(
        req,
        evaluator,
        common::openings(),
        CancellationToken::new(),
        Arc::new(|_, _| {}),
    )
    .await
    .unwrap();
    assert_eq!(engine.calls.load(Ordering::SeqCst), positions - 1);
    let last = r.plies.last().unwrap();
    assert!(last.flags.stalemate);
    assert_eq!(last.eval_after, Eval::DRAW);
    assert_eq!(r.graph.last().unwrap().white_expected_points, 0.5);
}

#[tokio::test]
async fn forced_moves_and_special_moves() {
    let r = review("special_moves.pgn").await;
    let ep = r.plies.iter().find(|p| p.flags.en_passant).unwrap();
    assert_eq!(ep.san, "exf6");
    let promo = r.plies.iter().find(|p| p.flags.promotion).unwrap();
    assert_eq!(promo.san, "gxh8=Q");
    let castle = r.plies.iter().find(|p| p.flags.castle).unwrap();
    assert_eq!(
        (castle.from.as_deref(), castle.to.as_str()),
        (Some("e1"), "g1")
    );
}

#[tokio::test]
async fn chess960_game_is_reviewed() {
    let r = review("chess960.pgn").await;
    assert!(r.game.chess960);
    assert_eq!(r.plies.len(), 4);
    assert!(r.plies.iter().all(|p| p.classification.is_some()));
}

#[tokio::test]
async fn unrated_game_uses_the_lowest_rating_and_notes_it() {
    let r = review("sparse_metadata.pgn").await;
    assert_eq!(r.rating_used, ReviewConfig::default().rating_min);
    assert!(r.notes.iter().any(|n| n.contains("no ratings")));
}

#[tokio::test]
async fn progress_is_reported_and_cancellation_stops_the_review() {
    let engine = Arc::new(FakeEngine {
        delay: Some(Duration::from_millis(30)),
        ..Default::default()
    });
    let evaluator: Arc<dyn Evaluator> = engine.clone();
    let last_done = Arc::new(AtomicU32::new(0));
    let seen = Arc::clone(&last_done);
    let cancel = CancellationToken::new();
    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        canceller.cancel();
    });
    let result = run_review(
        request("opera_game.pgn"),
        evaluator,
        common::openings(),
        cancel,
        Arc::new(move |done, _total| seen.store(done, Ordering::SeqCst)),
    )
    .await;
    assert_eq!(result.unwrap_err(), ReviewError::Cancelled);
    let done = last_done.load(Ordering::SeqCst);
    assert!(done > 0 && done < 34, "partial progress, got {done}");
}

/// [`FakeEngine`] that records each search's limit. Searches at `cheap` come back with their
/// lines reversed and 150 cp lower, as a cheaper search may see a position differently, so
/// anything that reads them shows it.
struct BudgetSpy {
    inner: FakeEngine,
    cheap: SearchLimit,
    limits: std::sync::Mutex<Vec<SearchLimit>>,
}

#[async_trait::async_trait]
impl Evaluator for BudgetSpy {
    async fn analyze(
        &self,
        request: &AnalysisRequest,
        cancel: &CancellationToken,
    ) -> Result<PositionAnalysis, EngineError> {
        self.limits.lock().unwrap().push(request.limit);
        let mut analysis = self.inner.analyze(request, cancel).await?;
        if request.limit == self.cheap {
            analysis.lines.reverse();
            for (k, line) in analysis.lines.iter_mut().enumerate() {
                line.rank = k as u8 + 1;
                if let Eval::Cp { cp } = line.eval {
                    line.eval = Eval::Cp { cp: cp - 150 };
                }
            }
        }
        Ok(analysis)
    }

    fn name(&self) -> String {
        "BudgetSpy".to_owned()
    }

    fn parallelism(&self) -> usize {
        2
    }
}

#[tokio::test]
async fn positions_only_book_moves_read_get_the_book_budget_and_change_nothing_else() {
    let cheap = SearchLimit::Nodes { nodes: 50_000 };
    let full = SearchLimit::Nodes { nodes: 300_000 };
    // Positions 0..=14 are in the key book: 1.e4 to 7...Qe7 are Book, 8.Nc3 is not.
    let positions = request("opera_game.pgn").game.positions;
    let openings = common::openings_with_keys(&positions, 14, &[]);
    let run = |limit: SearchLimit, book_position_nodes: u32| {
        let openings = openings.clone();
        async move {
            let engine = Arc::new(BudgetSpy {
                inner: FakeEngine::default(),
                cheap,
                limits: Default::default(),
            });
            let mut req = request("opera_game.pgn");
            req.limit = limit;
            req.config.book_position_nodes = book_position_nodes;
            let evaluator: Arc<dyn Evaluator> = engine.clone();
            let review = run_review(
                req,
                evaluator,
                openings,
                CancellationToken::new(),
                Arc::new(|_, _| {}),
            )
            .await
            .unwrap();
            let limits = engine.limits.lock().unwrap().clone();
            (review, limits)
        }
    };
    let (on, on_limits) = run(full, 50_000).await;
    let (off, off_limits) = run(full, 0).await;

    assert_eq!(on.plies.iter().filter(|p| p.is_book).count(), 14);
    // 8.Nc3 and the moves after it read positions 12 and later; no earlier Book move carries a
    // fact they read (no capture chain, no piece left threatened, no material lead).
    assert_eq!(on_limits.iter().filter(|l| **l == cheap).count(), 12);
    assert!(off_limits.iter().all(|l| *l != cheap));
    assert_eq!(
        on_limits.len(),
        off_limits.len(),
        "the same searches, some cheaper"
    );

    // Every non-Book ply, both sides' summaries and the move lists are unchanged.
    for (a, b) in on.plies.iter().zip(&off.plies).filter(|(a, _)| !a.is_book) {
        assert_eq!(json(a), json(b), "ply {} {}", a.ply, a.san);
    }
    assert_eq!(json(&on.white), json(&off.white));
    assert_eq!(json(&on.black), json(&off.black));
    assert_eq!(on.key_moments, off.key_moments);
    assert_eq!(on.critical_moments, off.critical_moments);
    // The Book plies do come from the cheaper searches, and the review says so.
    assert_ne!(json(&on.plies[0].lines), json(&off.plies[0].lines));
    assert!(
        on.notes.iter().any(|n| n
            .starts_with("The 12 positions only Book moves read were searched with 50000 nodes")),
        "{:?}",
        on.notes
    );
    assert!(!off.notes.iter().any(|n| n.contains("only Book moves read")));

    // A depth limit has no node budget to undercut: every position is searched alike.
    let (_, depth_limits) = run(SearchLimit::Depth { depth: 1 }, 50_000).await;
    assert!(depth_limits.iter().all(|l| *l != cheap));
}

/// A review part as JSON, for whole-value comparisons.
fn json<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}
