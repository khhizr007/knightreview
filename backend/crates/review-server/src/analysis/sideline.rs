//! Classifying a move the reader plays in a sideline (docs/explore-mode.md §5.5). The review's own
//! rules (`facts::judge_move`) run on engine lines: for a sideline's first move, the review's own
//! search of the game position it is played from, else the lines the browser sends. The game's
//! context (rating, repetitions, phase, book, the previous move's loss) comes from the stored
//! review. No engine search is made here.

use std::collections::HashMap;

use review_core::{Classification, Eval, MissKind, Phase, Rule, Side, Value};
use serde::Serialize;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Move, Position};
use thiserror::Error;
use ts_rs::TS;

use super::facts::{CoachContext, MoveInput, PreviousMoves, coach_note, judge_move};
use super::model::{MoveRef, ReviewResult};
use super::{eval_after_first_move, explain, to_san_line};
use crate::board::{self, side};
use crate::coach::CoachNote;
use crate::engine::EngineLine;
use crate::openings::OpeningBook;

/// Longest sideline accepted (plies), a bound on the work one request can ask for.
pub const MAX_SIDELINE_PLIES: usize = 400;

/// A sideline move to judge, with the engine lines of the positions around it.
pub struct SidelineMove<'a> {
    /// Game ply the sideline branches from: its first move replaces game move `from_ply + 1`.
    pub from_ply: u32,
    /// The sideline's moves (UCI) up to and including the move judged.
    pub moves: &'a [String],
    /// Engine lines of the position before the judged move, best first. For a first sideline
    /// move the review's own lines of that game position take their place (it may be empty then).
    pub before: Vec<EngineLine>,
    /// Best line of the position after it (needed unless the move is one of `before`'s lines, or
    /// the game is over after it). For a first sideline move the review searched (the game move,
    /// or one of its lines), the review's continuation takes its place.
    pub after: Option<EngineLine>,
    /// Expected points the opponent lost on the previous sideline move; for the first sideline
    /// move the game's previous move is used.
    pub previous_ep_lost: Option<f64>,
    /// The browser engine's null-move threat searches for the coach.
    pub threats: SidelineThreats,
}

/// A threat search: the position searched (a null-move position) and its best line.
pub struct ThreatLine {
    pub fen: String,
    pub line: EngineLine,
}

/// The coach's three null-move threat searches (`coach::CoachInput`). Each is used only when
/// its position is the one the server expects and its line starts with a legal move there.
#[derive(Default)]
pub struct SidelineThreats {
    /// After the move, its mover to move again.
    pub after: Option<ThreatLine>,
    /// Before the move, the opponent to move.
    pub before: Option<ThreatLine>,
    /// After the engine's best move (`before`'s first line), its mover to move again.
    pub best: Option<ThreatLine>,
}

/// How a sideline move is classified, as a game move would be.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SidelineJudgement {
    pub classification: Option<Classification>,
    pub miss_kind: Option<MissKind>,
    pub rule: Rule,
    /// Expected points the move lost against the best move (≥ 0); the next move's `previous_ep_lost`.
    pub ep_lost: f64,
    pub ep_before: f64,
    pub ep_after: f64,
    pub played_is_best: bool,
    pub show_best_move: bool,
    /// The engine's best move from the position before.
    pub best_move: Option<MoveRef>,
    /// Factual sentences, as for game moves.
    pub explanation: Vec<String>,
    /// The coach's note, as for game moves (empty without the threat searches it needs).
    pub coach: CoachNote,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum JudgeError {
    #[error("ply {0} is past the end of the game")]
    BadPly(u32),
    #[error("a sideline of 1 to {MAX_SIDELINE_PLIES} moves is needed")]
    BadLength,
    #[error("{0} is not a legal move in the sideline")]
    IllegalMove(String),
    #[error("the engine lines are missing or do not start with a legal move")]
    BadLines,
    #[error("the engine line of the position after the move is needed")]
    MissingAfter,
    #[error("the review's game could not be replayed")]
    Replay,
}

/// The review's engine lines of game position `ply` (the one game move `ply + 1` was played from),
/// best first: the full lines where the review kept them, else their displayed moves. None when
/// the review has no lines there or one does not start with a legal move of `pos`.
fn review_lines(review: &ReviewResult, ply: usize, pos: &Chess) -> Option<Vec<EngineLine>> {
    let p = review.plies.get(ply)?;
    let full = p.line_pvs.as_ref().filter(|pvs| pvs.len() == p.lines.len());
    let lines: Vec<EngineLine> = p
        .lines
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let shown: Vec<String> = l.moves.iter().map(|m| m.uci.clone()).collect();
            let pv = full
                .and_then(|pvs| pvs.get(k))
                .filter(|pv| pv.first() == shown.first())
                .cloned()
                .unwrap_or(shown);
            EngineLine {
                rank: u8::try_from(l.rank).unwrap_or(u8::MAX),
                eval: l.eval,
                depth: l.depth,
                pv,
            }
        })
        .collect();
    let legal = |l: &EngineLine| {
        l.pv.first()
            .is_some_and(|m| board::parse_uci(pos, m).is_some())
    };
    (!lines.is_empty() && lines.iter().all(legal)).then_some(lines)
}

/// The rest of `line` after its first move, as a search of the position that move reaches would
/// report it (a mate the mover gives is one move shorter from there). None for a one-move line.
fn rest_of_line(line: &EngineLine, mover: Side) -> Option<EngineLine> {
    (line.pv.len() > 1).then(|| EngineLine {
        rank: 1,
        eval: eval_after_first_move(line, mover),
        depth: line.depth,
        pv: line.pv[1..].to_vec(),
    })
}

/// Classifies the last move of a sideline with the review's rules.
pub fn judge_sideline(
    review: &ReviewResult,
    openings: &OpeningBook,
    request: &SidelineMove<'_>,
) -> Result<SidelineJudgement, JudgeError> {
    let from = request.from_ply as usize;
    if from > review.plies.len() {
        return Err(JudgeError::BadPly(request.from_ply));
    }
    if request.moves.is_empty() || request.moves.len() > MAX_SIDELINE_PLIES {
        return Err(JudgeError::BadLength);
    }
    let cfg = &review.config;

    // The game up to the branch, then the sideline.
    let mode = if review.game.chess960 {
        CastlingMode::Chess960
    } else {
        CastlingMode::Standard
    };
    let start: Chess = review
        .game
        .start_fen
        .parse::<Fen>()
        .ok()
        .and_then(|f| f.into_position(mode).ok())
        .ok_or(JudgeError::Replay)?;
    let mut positions = vec![start];
    let mut played: Vec<Move> = Vec::new();
    let game_moves = review.plies[..from]
        .iter()
        .map(|p| (&p.uci, JudgeError::Replay));
    let sideline_moves = request
        .moves
        .iter()
        .map(|u| (u, JudgeError::IllegalMove(u.clone())));
    for (uci, error) in game_moves.chain(sideline_moves) {
        let pos = positions.last().expect("the start position");
        let m = board::parse_uci(pos, uci).ok_or(error)?;
        let mut next = pos.clone();
        next.play_unchecked(m);
        played.push(m);
        positions.push(next);
    }
    let i = played.len() - 1;
    let before = &positions[i];
    let after = &positions[i + 1];

    // Repetitions and the phase are tracked along the whole line, as in the review.
    let mut seen: HashMap<String, u32> = HashMap::new();
    let draws: Vec<bool> = positions
        .iter()
        .map(|pos| {
            let count = seen.entry(board::epd(pos)).or_insert(0);
            *count += 1;
            *count >= 3 || board::is_board_draw(pos)
        })
        .collect();
    let mut phase_after = Phase::Opening;
    for (ply, pos) in positions.iter().enumerate() {
        phase_after = phase_after.max(board::raw_phase(pos.board(), ply as u32));
    }

    let uci = &request.moves[request.moves.len() - 1];
    let mover = side(before.turn());
    // A first sideline move is played from a game position the review searched in full. Its
    // lines there are the review's: a move the review already weighed gets the review's grade, and
    // any other is measured against the move the review calls best. The browser's quicker search
    // is used only where the review has none (later sideline moves).
    let review_before = (i == from)
        .then(|| review_lines(review, from, before))
        .flatten();
    let lines = review_before
        .as_deref()
        .unwrap_or(request.before.as_slice());
    // The lines must be the position's: each starts with a legal move.
    if lines.is_empty()
        || lines.iter().any(|l| {
            l.pv.first()
                .is_none_or(|m| board::parse_uci(before, m).is_none())
        })
    {
        return Err(JudgeError::BadLines);
    }
    let in_lines = lines.iter().any(|l| l.pv.first() == Some(uci));
    // What follows the move, from the review's search where it made one: after the game's own
    // move, its search of the next position; after another of its lines, the rest of that line.
    // Otherwise the browser's search of the position after the move.
    let review_after: Vec<EngineLine> = match &review_before {
        Some(_) if review.plies.get(from).is_some_and(|p| p.uci == *uci) => {
            review_lines(review, from + 1, after).unwrap_or_default()
        }
        Some(own) => own
            .iter()
            .find(|l| l.pv.first() == Some(uci))
            .and_then(|l| rest_of_line(l, mover))
            .into_iter()
            .collect(),
        None => Vec::new(),
    };
    let after_lines = if review_after.is_empty() {
        request.after.as_slice()
    } else {
        review_after.as_slice()
    };
    let after_line = after_lines.first();
    let eval_after = if after.legal_moves().is_empty() {
        if after.is_checkmate() {
            Eval::Mate {
                winner: side(after.turn().other()),
                moves: 0,
            }
        } else {
            Eval::DRAW
        }
    } else if let Some(line) = after_line {
        line.eval
    } else if in_lines {
        // Unused: the move's own line from `before` scores it.
        lines[0].eval
    } else {
        return Err(JudgeError::MissingAfter);
    };

    let book_move = |k: usize| openings.is_book_move(&positions[k], &positions[k + 1]);
    let is_book = if cfg.book_requires_unbroken {
        (from == 0 || review.plies[from - 1].is_book) && (from..=i).all(book_move)
    } else {
        book_move(i)
    };
    let opponent_previous_ep_lost = request
        .previous_ep_lost
        .or_else(|| (i == from && from > 0).then(|| review.plies[from - 1].ep_lost));
    let highest_elo = review
        .game
        .white_elo
        .unwrap_or(0)
        .max(review.game.black_elo.unwrap_or(0));
    // Game moves are known from the review. Earlier sideline moves are not: the opponent's is graded
    // from its loss alone, and the positions before it have no score here.
    let game_ply = |k: usize| (k < from).then(|| &review.plies[k]);
    let previous_moves = PreviousMoves {
        opponent_erred: match i.checked_sub(1) {
            Some(k) if k < from => {
                PreviousMoves::is_error(review.plies[k].precision, review.plies[k].miss_kind)
            }
            // Mistake or worse, or not graded.
            Some(_) => {
                opponent_previous_ep_lost.is_none_or(|lost| lost > cfg.precision_thresholds[2])
            }
            None => false,
        },
        own_value: i
            .checked_sub(2)
            .and_then(game_ply)
            .map(|p| Value::after_move(p.eval_after, mover)),
        opponent_earlier_value: i
            .checked_sub(3)
            .and_then(game_ply)
            .map(|p| Value::after_move(p.eval_after, mover.opponent())),
        own_great_tag: i.checked_sub(2).and_then(game_ply).is_some_and(|p| {
            p.great_tag
                .unwrap_or(p.classification == Some(Classification::GreatFind))
        }),
        // Not kept in the review: only the old wins-material key moment and the ignored-threat
        // sacrifice read these.
        own_wins_material: false,
        own_ignored_threat: None,
    };
    // The reference's WINS_MATERIAL event on each earlier game move, as the review found it; the
    // sideline's own earlier moves are not known here.
    let wins_material_events: Vec<bool> = (0..i)
        .map(|k| {
            game_ply(k)
                .and_then(|p| p.wins_material_event)
                .unwrap_or(false)
        })
        .collect();

    // The threat searches the browser made, where they are of the positions the coach expects.
    let threat_depth_on = cfg.coach.threat_search_depth > 0;
    let usable = |expected: Option<Chess>, given: &Option<ThreatLine>| -> Option<EngineLine> {
        let (expected, given) = (expected?, given.as_ref()?);
        let pos: Chess = given.fen.parse::<Fen>().ok()?.into_position(mode).ok()?;
        let first = given.line.pv.first()?;
        (board::epd(&pos) == board::epd(&expected) && board::parse_uci(&expected, first).is_some())
            .then(|| given.line.clone())
    };
    let prev_threat = usable(
        board::null_move(before).filter(|_| threat_depth_on),
        &request.threats.before,
    );
    let earlier: Vec<(Chess, Move)> = positions[..i]
        .iter()
        .cloned()
        .zip(played[..i].iter().copied())
        .collect();

    let input = MoveInput {
        before,
        after,
        mv: played[i],
        uci,
        previous: i.checked_sub(1).map(|p| played[p]),
        lines,
        eval_before: lines[0].eval,
        before_is_draw: draws[i],
        eval_after,
        after_line,
        after_lines,
        next_uci: None,
        next_eval: None,
        next_pv: &[],
        threat_before: prev_threat.as_ref(),
        earlier: &earlier,
        // No game goes on after a sideline move: the best line stands for the main line.
        main_line: &[],
        main_line_after: &[],
        main_line_next: &[],
        after_is_draw: draws[i + 1],
        is_book,
        phase_after,
        endgame_after: board::reference_endgame(&positions, &played)
            .get(i + 1)
            .copied()
            .unwrap_or(phase_after == Phase::Endgame),
        has_previous_move: i > 0,
        // The "easy to find" search is not made for sidelines (it is off by default).
        shallow_best: None,
        opponent_previous_ep_lost,
        previous_moves,
        rating: review.rating_used,
        highest_elo,
        own_history: &[],
        wins_material_events: &wins_material_events,
    };
    let judged = judge_move(&input, cfg);

    let after_best = judged
        .best_move
        .filter(|_| !judged.played_is_best)
        .map(|bm| {
            let mut p = before.clone();
            p.play_unchecked(bm);
            p
        });
    // As in the review, a position whose side to move has no legal move is not searched, so it
    // has no threat search either.
    let threat = usable(
        board::null_move(after).filter(|_| threat_depth_on && !after.legal_moves().is_empty()),
        &request.threats.after,
    );
    let best_threat = usable(
        after_best
            .as_ref()
            .and_then(board::null_move)
            .filter(|_| threat_depth_on && cfg.coach.best_threat_search),
        &request.threats.best,
    );
    let coach_rating = cfg.coach.rating_gates.then(|| {
        let elo = match review.settings.player_side {
            Some(Side::White) => review.game.white_elo,
            Some(Side::Black) => review.game.black_elo,
            None => None,
        };
        elo.map_or(review.rating_used, |e| e as i32)
    });
    let coach = coach_note(
        &input,
        &judged,
        &CoachContext {
            threat: threat.as_ref(),
            prev_threat: prev_threat.as_ref(),
            best_threat: best_threat.as_ref(),
            rating: coach_rating,
            // No human-move model for sidelines: the coach words difficulty without it.
            difficulty: None,
            player_side: review.settings.player_side,
            seed: i as u32,
        },
        cfg,
    );

    let outcome = judged.outcome;
    let best_move = to_san_line(before, &lines[0].pv, 1).into_iter().next();
    let explanation = explain::describe(&explain::MoveContext {
        mover: judged.mover,
        classification: outcome.classification,
        miss_kind: outcome.miss_kind,
        played_is_best: judged.played_is_best,
        best_san: best_move.as_ref().map(|r| r.san.as_str()),
        played: judged.played_value,
        best: judged.best_value,
        ep_before: judged.ep_before,
        ep_after: judged.ep_played,
        material_lost_cp: judged.material_lost,
        best_gain_cp: judged.best_gain,
        opening: if is_book { openings.name(after) } else { None },
    });
    Ok(SidelineJudgement {
        classification: outcome.classification,
        miss_kind: outcome.miss_kind,
        rule: outcome.rule,
        ep_lost: outcome.ep_lost,
        ep_before: judged.ep_before,
        ep_after: judged.ep_played,
        played_is_best: judged.played_is_best,
        show_best_move: outcome
            .classification
            .is_some_and(Classification::shows_best_move)
            && !judged.played_is_best,
        best_move,
        explanation,
        coach,
    })
}
