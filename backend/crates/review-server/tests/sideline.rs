//! Judging sideline moves (docs/explore-mode.md §5.5): the same rules as the review, on lines the
//! client sends.

mod common;

use std::sync::Arc;

use common::FakeEngine;
use review_core::{Eval, ReviewConfig};
use review_server::analysis::model::ReviewResult;
use review_server::analysis::sideline::{
    JudgeError, SidelineMove, SidelineThreats, ThreatLine, judge_sideline,
};
use review_server::analysis::{ReviewRequest, run_review};
use review_server::board;
use review_server::engine::{AnalysisRequest, EngineLine, Evaluator, SearchLimit};
use review_server::pgn::parse_pgn;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Position};
use tokio_util::sync::CancellationToken;

async fn review(fixture: &str) -> ReviewResult {
    review_with(fixture, common::openings(), ReviewConfig::default()).await
}

async fn review_with(
    fixture: &str,
    openings: Arc<review_server::openings::OpeningBook>,
    config: ReviewConfig,
) -> ReviewResult {
    let game = parse_pgn(&common::fixture(fixture))
        .unwrap()
        .remove(0)
        .unwrap();
    let engine: Arc<dyn Evaluator> = Arc::new(FakeEngine::default());
    run_review(
        ReviewRequest {
            game,
            limit: SearchLimit::Depth { depth: 1 },
            multipv: 3,
            config,
            player_side: None,
        },
        engine,
        openings,
        CancellationToken::new(),
        Arc::new(|_, _| {}),
    )
    .await
    .unwrap()
}

/// The engine's full lines for a position, as the review searched it (the fake engine is deterministic).
async fn lines(r: &ReviewResult, fen: &str) -> Vec<EngineLine> {
    search(r, fen, 3, 1).await
}

async fn search(r: &ReviewResult, fen: &str, multipv: u8, depth: u32) -> Vec<EngineLine> {
    FakeEngine::default()
        .analyze(
            &AnalysisRequest {
                fen: fen.to_owned(),
                limit: SearchLimit::Depth { depth },
                multipv,
                chess960: r.game.chess960,
                searchmoves: None,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap()
        .lines
}

fn position(r: &ReviewResult, fen: &str) -> Chess {
    let mode = if r.game.chess960 {
        CastlingMode::Chess960
    } else {
        CastlingMode::Standard
    };
    fen.parse::<Fen>().unwrap().into_position(mode).unwrap()
}

/// The coach's threat search of `pos` with the other side to move, as the review makes it.
async fn threat(r: &ReviewResult, pos: Option<Chess>) -> Option<ThreatLine> {
    let null = board::null_move(&pos?)?;
    let fen = board::fen(&null);
    let depth = r.config.coach.threat_search_depth;
    let line = search(r, &fen, 1, depth).await.into_iter().next()?;
    Some(ThreatLine { fen, line })
}

/// Game move `i` asked as a one-move sideline from ply `i`, with the engine's lines around it
/// and the coach's threat searches.
async fn as_sideline(r: &ReviewResult, i: usize) -> SidelineMove<'_> {
    let ply = &r.plies[i];
    let before = lines(r, &ply.fen_before).await;
    let start = position(r, &ply.fen_before);
    let best_move = before
        .first()
        .and_then(|l| board::parse_uci(&start, &l.pv[0]));
    let after_best = best_move.filter(|_| before[0].pv[0] != ply.uci).map(|m| {
        let mut p = start.clone();
        p.play_unchecked(m);
        p
    });
    let threats = SidelineThreats {
        after: threat(r, Some(position(r, &ply.fen_after))).await,
        before: threat(r, Some(start.clone())).await,
        best: threat(r, after_best).await,
    };
    let after = match r.plies.get(i + 1) {
        Some(next) => lines(r, &next.fen_before).await.into_iter().next(),
        // The final position: searched by the review unless the game is over there.
        None => lines(r, &ply.fen_after).await.into_iter().next(),
    };
    SidelineMove {
        from_ply: i as u32,
        moves: std::slice::from_ref(&ply.uci),
        before,
        after,
        previous_ep_lost: None,
        threats,
    }
}

const FIXTURES: [&str; 9] = [
    "agreed_draw.pgn",
    "back_rank.pgn",
    "chess960.pgn",
    "missed_mate.pgn",
    "opera_game.pgn",
    "scholars_mate.pgn",
    "sparse_metadata.pgn",
    "special_moves.pgn",
    "stalemate.pgn",
];

#[tokio::test]
async fn a_game_move_asked_as_a_sideline_is_judged_as_the_review_judged_it() {
    let openings = common::openings();
    let mut judged = 0;
    let mut spoken = 0;
    for fixture in FIXTURES {
        let r = review(fixture).await;
        for (i, ply) in r.plies.iter().enumerate() {
            let j = judge_sideline(&r, &openings, &as_sideline(&r, i).await)
                .unwrap_or_else(|e| panic!("{fixture} ply {}: {e}", ply.ply));
            let at = format!("{fixture} ply {} {}", ply.ply, ply.san);
            assert_eq!(j.classification, ply.classification, "{at}");
            assert_eq!(j.miss_kind, ply.miss_kind, "{at}");
            assert_eq!(j.rule, ply.rule, "{at}");
            assert!((j.ep_lost - ply.ep_lost).abs() < 1e-12, "{at}");
            assert!((j.ep_after - ply.ep_after).abs() < 1e-12, "{at}");
            assert_eq!(j.played_is_best, ply.played_is_best, "{at}");
            assert_eq!(j.show_best_move, ply.show_best_move, "{at}");
            assert_eq!(j.best_move, ply.best_move, "{at}");
            assert_eq!(j.explanation, ply.explanation, "{at}");
            assert_eq!(j.coach, ply.coach, "{at}");
            spoken += usize::from(!ply.coach.sentences.is_empty());
            judged += 1;
        }
    }
    assert!(judged > 100, "only {judged} moves judged");
    assert!(spoken > 50, "only {spoken} coach notes compared");
}

#[tokio::test]
async fn with_a_key_book_sidelines_are_book_as_in_the_review() {
    let game = parse_pgn(&common::fixture("opera_game.pgn"))
        .unwrap()
        .remove(0)
        .unwrap();
    // Positions 0..=8 are in the key book; the one after 3...Bg4 (index 6) is notable.
    let openings = common::openings_with_keys(&game.positions, 8, &[6]);
    for strict in [false, true] {
        let config = ReviewConfig {
            book_requires_unbroken: strict,
            ..ReviewConfig::default()
        };
        let r = review_with("opera_game.pgn", openings.clone(), config).await;
        assert!(
            r.plies[7].is_book != strict,
            "4...Bxf3 transposes back into the book"
        );
        for (i, ply) in r.plies.iter().enumerate() {
            let j = judge_sideline(&r, &openings, &as_sideline(&r, i).await).unwrap();
            let at = format!("strict {strict} ply {} {}", ply.ply, ply.san);
            assert_eq!(j.classification, ply.classification, "{at}");
            assert_eq!(j.explanation, ply.explanation, "{at}");
        }

        // From 3...Bg4 (notable), the sideline 4.dxe5 Bxf3: the last move is between two book
        // positions, so it is Book unless every move from the start must be Book.
        let moves = ["d4e5".to_owned(), "g4f3".to_owned()];
        let j = judge_sideline(
            &r,
            &openings,
            &SidelineMove {
                from_ply: 6,
                moves: &moves,
                before: lines(&r, &r.plies[7].fen_before).await,
                after: lines(&r, &r.plies[8].fen_before).await.into_iter().next(),
                previous_ep_lost: Some(r.plies[6].ep_lost),
                threats: SidelineThreats::default(),
            },
        )
        .unwrap();
        assert_eq!(
            j.classification == Some(review_core::Classification::Book),
            !strict,
            "strict {strict}"
        );
    }
}

/// Lines the browser might send: one line, `pv`, scored `cp` for White.
fn browser_line(cp: i32, pv: &[&str]) -> Vec<EngineLine> {
    vec![EngineLine {
        rank: 1,
        eval: Eval::Cp { cp },
        depth: 8,
        pv: pv.iter().map(|m| (*m).to_owned()).collect(),
    }]
}

/// The review's engine lines of game position `i` (the one game move `i + 1` was played from).
fn review_lines(r: &ReviewResult, i: usize) -> Vec<EngineLine> {
    let p = &r.plies[i];
    p.lines
        .iter()
        .zip(p.line_pvs.clone().expect("the review keeps its full lines"))
        .map(|(l, pv)| EngineLine {
            rank: l.rank as u8,
            eval: l.eval,
            depth: l.depth,
            pv,
        })
        .collect()
}

#[tokio::test]
async fn a_first_sideline_move_is_judged_on_the_reviews_own_lines() {
    let openings = common::openings();
    let mut weighed = 0;
    for fixture in FIXTURES {
        let r = review(fixture).await;
        for (i, ply) in r.plies.iter().enumerate() {
            for (rank, line) in review_lines(&r, i).iter().enumerate() {
                let uci = &line.pv[0];
                if *uci == ply.uci {
                    continue;
                }
                let at = format!("{fixture} ply {} line {}", ply.ply, rank + 1);
                let moves = std::slice::from_ref(uci);
                let ask = |before: Vec<EngineLine>| SidelineMove {
                    from_ply: i as u32,
                    moves,
                    before,
                    after: None,
                    previous_ep_lost: None,
                    threats: SidelineThreats::default(),
                };
                let honest = judge_sideline(&r, &openings, &ask(review_lines(&r, i)))
                    .unwrap_or_else(|e| panic!("{at}: {e}"));
                // What the browser sends does not matter: its quick search may call another move
                // best, or send nothing at all.
                let other = r.plies[i].uci.as_str();
                for before in [browser_line(9_000, &[other]), Vec::new()] {
                    let j = judge_sideline(&r, &openings, &ask(before)).unwrap();
                    assert_eq!(j.classification, honest.classification, "{at}");
                    assert!((j.ep_lost - honest.ep_lost).abs() < 1e-12, "{at}");
                    assert_eq!(j.best_move, honest.best_move, "{at}");
                    assert_eq!(j.coach, honest.coach, "{at}");
                }
                // The review's best move is the best move, as the review shows it.
                assert_eq!(honest.best_move, ply.best_move, "{at}");
                assert_eq!(honest.played_is_best, rank == 0, "{at}");
                if rank == 0 {
                    assert_eq!(honest.ep_lost, 0.0, "{at}");
                }
                weighed += 1;
            }
        }
    }
    assert!(
        weighed > 200,
        "only {weighed} moves of the review's lines judged"
    );
}

#[tokio::test]
async fn a_game_move_asked_without_lines_is_judged_as_the_review_judged_it() {
    let openings = common::openings();
    for fixture in FIXTURES {
        let r = review(fixture).await;
        let last = r.plies.len() - 1;
        for (i, ply) in r.plies.iter().enumerate() {
            let full = as_sideline(&r, i).await;
            // Only the final move needs the position after it: the review has no move after it.
            let after = if i == last { full.after.clone() } else { None };
            let bare = SidelineMove {
                before: Vec::new(),
                after,
                ..full
            };
            let j = judge_sideline(&r, &openings, &bare)
                .unwrap_or_else(|e| panic!("{fixture} ply {}: {e}", ply.ply));
            let at = format!("{fixture} ply {} {}", ply.ply, ply.san);
            assert_eq!(j.classification, ply.classification, "{at}");
            assert_eq!(j.rule, ply.rule, "{at}");
            assert!((j.ep_lost - ply.ep_lost).abs() < 1e-12, "{at}");
            assert_eq!(j.best_move, ply.best_move, "{at}");
            assert_eq!(j.explanation, ply.explanation, "{at}");
            assert_eq!(j.coach, ply.coach, "{at}");
        }
    }
}

#[tokio::test]
async fn a_new_first_move_is_measured_against_the_reviews_best_move() {
    let openings = common::openings();
    let r = review("opera_game.pgn").await;
    // After 1. e4 e5 2. Nf3, 2... Nc6 is neither the game's move nor one of the review's lines.
    let i = 3;
    let uci = "b8c6".to_owned();
    assert!(review_lines(&r, i).iter().all(|l| l.pv[0] != uci) && r.plies[i].uci != uci);
    let start = position(&r, &r.plies[i].fen_before);
    let mut after = start.clone();
    after.play_unchecked(board::parse_uci(&start, &uci).unwrap());
    let req = SidelineMove {
        from_ply: i as u32,
        moves: std::slice::from_ref(&uci),
        // The browser's quick search calls it best; the review's lines say otherwise.
        before: browser_line(300, &["b8c6", "f1b5"]),
        after: lines(&r, &board::fen(&after)).await.into_iter().next(),
        previous_ep_lost: None,
        threats: SidelineThreats::default(),
    };
    let j = judge_sideline(&r, &openings, &req).unwrap();
    assert!(!j.played_is_best);
    assert_eq!(j.best_move, r.plies[i].best_move);
    assert!((j.ep_before - r.plies[i].ep_before).abs() < 1e-12);
}

#[tokio::test]
async fn a_review_stored_without_its_full_lines_judges_on_the_lines_it_shows() {
    let openings = common::openings();
    let mut r = review("opera_game.pgn").await;
    for p in &mut r.plies {
        p.line_pvs = None;
    }
    let i = 5;
    let best = r.plies[i].lines[0].moves[0].uci.clone();
    let j = judge_sideline(
        &r,
        &openings,
        &SidelineMove {
            from_ply: i as u32,
            moves: std::slice::from_ref(&best),
            before: Vec::new(),
            after: None,
            previous_ep_lost: None,
            threats: SidelineThreats::default(),
        },
    )
    .unwrap();
    assert!(j.played_is_best);
    assert_eq!(j.best_move, r.plies[i].best_move);
}

#[tokio::test]
async fn a_later_sideline_move_uses_the_previous_sideline_moves_loss() {
    let openings = common::openings();
    let r = review("opera_game.pgn").await;
    // 1. e4 e5 2. Nf3, then 2... Nc6 instead of 2... d6, then 3. Bb5.
    let moves = ["b8c6".to_owned(), "f1b5".to_owned()];
    let before = |eval_cp: i32, pv: &[&str]| {
        vec![EngineLine {
            rank: 1,
            eval: Eval::Cp { cp: eval_cp },
            depth: 18,
            pv: pv.iter().map(|m| (*m).to_owned()).collect(),
        }]
    };
    let start = position(&r, &r.plies[3].fen_before);
    let mut after_nc6 = start.clone();
    after_nc6.play_unchecked(board::parse_uci(&start, &moves[0]).unwrap());
    // The first move is played from a game position: judged on the review's lines there.
    let first = judge_sideline(
        &r,
        &openings,
        &SidelineMove {
            from_ply: 3,
            moves: &moves[..1],
            before: before(30, &["b8c6", "f1b5"]),
            after: lines(&r, &board::fen(&after_nc6)).await.into_iter().next(),
            previous_ep_lost: None,
            threats: SidelineThreats::default(),
        },
    )
    .unwrap();
    assert_eq!(first.best_move, r.plies[3].best_move);
    let second = judge_sideline(
        &r,
        &openings,
        &SidelineMove {
            from_ply: 3,
            moves: &moves,
            before: before(30, &["f1b5", "a7a6"]),
            after: None,
            previous_ep_lost: Some(first.ep_lost),
            threats: SidelineThreats::default(),
        },
    )
    .unwrap();
    assert!(second.played_is_best);
    assert_eq!(second.best_move.unwrap().san, "Bb5");
}

#[tokio::test]
async fn bad_sidelines_are_refused() {
    let openings = common::openings();
    let r = review("scholars_mate.pgn").await;
    let err = |req: SidelineMove<'_>| judge_sideline(&r, &openings, &req).map(|_| ()).unwrap_err();
    assert!(judge_sideline(&r, &openings, &as_sideline(&r, 2).await).is_ok());

    let illegal = ["e1e3".to_owned()];
    let req = SidelineMove {
        moves: &illegal,
        ..as_sideline(&r, 2).await
    };
    assert_eq!(err(req), JudgeError::IllegalMove("e1e3".into()));
    assert_eq!(
        err(SidelineMove {
            from_ply: 99,
            ..as_sideline(&r, 2).await
        }),
        JudgeError::BadPly(99)
    );
    assert_eq!(
        err(SidelineMove {
            moves: &[],
            ..as_sideline(&r, 2).await
        }),
        JudgeError::BadLength
    );
    // A first move needs no lines from the browser: the review's are used...
    assert!(
        judge_sideline(
            &r,
            &openings,
            &SidelineMove {
                before: Vec::new(),
                ..as_sideline(&r, 2).await
            }
        )
        .is_ok()
    );
    // ...but a later one does, and they must be the position's.
    let two = [r.plies[2].uci.clone(), r.plies[3].uci.clone()];
    let later = SidelineMove {
        moves: &two,
        ..as_sideline(&r, 3).await
    };
    let later = SidelineMove {
        from_ply: 2,
        ..later
    };
    assert!(judge_sideline(&r, &openings, &later).is_ok());
    assert_eq!(
        err(SidelineMove {
            before: Vec::new(),
            ..later
        }),
        JudgeError::BadLines
    );
    let later = SidelineMove {
        from_ply: 2,
        moves: &two,
        ..as_sideline(&r, 3).await
    };
    let mut wrong = later.before.clone();
    wrong[0].pv = vec!["a1a8".into()];
    assert_eq!(
        err(SidelineMove {
            before: wrong,
            ..later
        }),
        JudgeError::BadLines
    );

    // A move outside the lines needs the position after it.
    let other = ["g1f3".to_owned()];
    let req = SidelineMove {
        moves: &other,
        after: None,
        ..as_sideline(&r, 2).await
    };
    assert_eq!(err(req), JudgeError::MissingAfter);
}

#[tokio::test]
async fn a_threat_search_of_another_position_is_ignored() {
    let openings = common::openings();
    let r = review("opera_game.pgn").await;
    // 6...Nf6 (a mistake the coach explains), with its threat searches swapped round.
    let i = 11;
    let right = as_sideline(&r, i).await;
    let SidelineThreats {
        after,
        before,
        best,
    } = as_sideline(&r, i).await.threats;
    let swapped = SidelineMove {
        threats: SidelineThreats {
            after: before,
            before: after,
            best,
        },
        ..as_sideline(&r, i).await
    };
    let none = SidelineMove {
        threats: SidelineThreats::default(),
        ..as_sideline(&r, i).await
    };
    let with_right = judge_sideline(&r, &openings, &right).unwrap().coach;
    let with_swapped = judge_sideline(&r, &openings, &swapped).unwrap().coach;
    let with_none = judge_sideline(&r, &openings, &none).unwrap().coach;
    assert_eq!(with_right, r.plies[i].coach);
    // The swapped searches are dropped: the note is the one without them.
    assert_eq!(with_swapped, with_none);
}
