//! The facts about one move and its classification, from the engine's view of the positions around
//! it. Shared by the review (`build_review`) and by sideline moves the reader plays
//! (`sideline::judge`, docs/explore-mode.md §5.5), so the two cannot drift.

use review_core::classification::{
    self, ClassificationOutcome, MaterialFacts, MissedChances, MoveEvents, MoveFacts,
};
use review_core::expected_points::{ExpectedOutcome, expected_outcome, node_expected_points};
use review_core::{Eval, MissKind, Phase, Precision, ReviewConfig, Side, Value};
use shakmaty::{Chess, Color, Move, Position, Role, Square};

use super::detectors::{
    EarlierOwnMove, LineFacts, LineMaterial, LureFacts, Sacrifice, SacrificeKind,
    captures_free_piece, captures_promotion_threat, is_only_safe_square, is_passed_pawn_push,
    is_recapture, is_safe_promotion, lands_safely, line_end, material_gate, pawn_tension_adjusted,
    reference_decoy, reference_drops_material, reference_ignored_threat, reference_loses_material,
    reference_only_safe_square, reference_rook_for_minors, reference_static_lure,
    reference_wins_material, removes_attacker, sacrifice, sacrifice_in_context, see_threateners,
    sequence_material_gain, takes_free_piece, threatens_promotion, walk_line,
};
use super::great;
use super::see;
use super::{eval_after_first_move, line_input};
use crate::board::{self, side};
use crate::coach::{self, CoachNote};
use crate::engine::EngineLine;

/// One move to classify, with the engine's view of the positions around it.
pub(crate) struct MoveInput<'a> {
    pub before: &'a Chess,
    pub after: &'a Chess,
    pub mv: Move,
    pub uci: &'a str,
    /// The move before it (a recapture test), if any.
    pub previous: Option<Move>,
    /// Engine lines of `before`, best first (at least one).
    pub lines: &'a [EngineLine],
    /// Evaluation of `before`, and whether `before` is drawn.
    pub eval_before: Eval,
    pub before_is_draw: bool,
    /// Evaluation of `after`, its best line if it was searched, and whether `after` is drawn.
    pub eval_after: Eval,
    pub after_line: Option<&'a EngineLine>,
    /// Every engine line of `after` (the opponent's replies), best first; empty if unsearched.
    pub after_lines: &'a [EngineLine],
    /// The reply played in the game, if known (UCI).
    pub next_uci: Option<&'a str>,
    /// The evaluation of the position after that reply, and its best line, if searched.
    pub next_eval: Option<Eval>,
    pub next_pv: &'a [String],
    /// The null-move threat search of `before` (the opponent to move), if it was made.
    pub threat_before: Option<&'a EngineLine>,
    /// The game's plies before this move, oldest first (position before and move).
    pub earlier: &'a [(Chess, Move)],
    /// The reference's main line from `before` (`Tree::main_line`: on through the game while the
    /// best move is the move played, then that position's best line); empty outside a game.
    pub main_line: &'a [String],
    /// The same from `after` (the line the reference reads after the move), and from the position
    /// after the game's reply; empty when unknown.
    pub main_line_after: &'a [String],
    pub main_line_next: &'a [String],
    pub after_is_draw: bool,
    pub is_book: bool,
    pub phase_after: Phase,
    /// The reference's endgame after the move (`board::reference_endgame`), for Brilliant.
    pub endgame_after: bool,
    /// The move is not the game's first (Great Find needs a position that was not chosen).
    pub has_previous_move: bool,
    /// Best move of a shallow search of `before`, where one was made.
    pub shallow_best: Option<&'a str>,
    /// Expected points the opponent lost on their previous move, if known.
    pub opponent_previous_ep_lost: Option<f64>,
    /// The two moves before this one, as Great needs them.
    pub previous_moves: PreviousMoves,
    /// Rating for the expected-points curve, and the higher of the two players' Elo (0 if unknown).
    pub rating: i32,
    pub highest_elo: u32,
    /// The same side's earlier moves, nearest first (`ignored_threats`' walk-back).
    pub own_history: &'a [EarlierOwnMove],
    /// Per game ply before this one, whether the reference's `WINS_MATERIAL` event fired on it
    /// (`great::GreatFacts::wins_material`, on its own primary line); empty where unknown.
    pub wins_material_events: &'a [bool],
}

/// What the two moves before this one did: Great's key moments answer the opponent's error, and its
/// winning and comeback tags compare the mover's outcome with the one after their own previous
/// move (docs/calibration/great-blunder-analysis.md §2.1).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PreviousMoves {
    /// The opponent's previous move was graded Mistake or Blunder, missed a mate, or could not be
    /// graded (the reference's `precision(parent) >= 8`). False when there was no such move.
    pub opponent_erred: bool,
    /// The mover's value after their own previous move (the position before the opponent's move).
    pub own_value: Option<Value>,
    /// The opponent's value before the mover's own previous move (after the opponent's move
    /// before that).
    pub opponent_earlier_value: Option<Value>,
    /// The mover's own previous move carried a Great tag.
    pub own_great_tag: bool,
    /// The mover's own previous move already won material along its line (the reference's
    /// `is_any_previous_move_in_sequence_wins_material`): taking it now is no new key moment.
    pub own_wins_material: bool,
    /// The threatened piece the mover's own previous move left standing, if any: leaving it again
    /// is not a new sacrifice.
    pub own_ignored_threat: Option<Square>,
}

impl PreviousMoves {
    /// Whether a move's grade is an error a key moment answers (`precision >= 8`): Mistake or
    /// Blunder, a missed mate, or no grade at all.
    pub fn is_error(precision: Option<Precision>, miss_kind: Option<MissKind>) -> bool {
        matches!(
            precision,
            None | Some(Precision::Mistake | Precision::Blunder)
        ) || matches!(miss_kind, Some(MissKind::Mate | MissKind::FasterMate))
    }
}

/// The facts found for a move, its classification, and the values the review goes on to use.
pub(crate) struct MoveJudgement {
    pub mover: Side,
    pub played_rank: Option<usize>,
    pub played_is_best: bool,
    pub best_eval: Eval,
    pub best_value: Value,
    pub played_value: Value,
    pub mover_value_before: Value,
    pub opponent_value_before: Value,
    pub ep_before: f64,
    pub ep_played: f64,
    pub ep_best: f64,
    pub best_move: Option<Move>,
    /// The played move's line: its engine line, or the move and the reply search.
    pub played_pv: Vec<String>,
    pub played_walk: LineMaterial,
    pub material_lost: i32,
    pub best_gain: i32,
    /// The piece the move gives up, when the move is good enough for a Brilliant.
    pub sacrifice: Option<Sacrifice>,
    /// The square of a threatened piece the move leaves standing (an ignored threat, whatever the
    /// move's grade): the mover's next move does not ignore it again.
    pub ignored_threat: Option<Square>,
    /// `max(WhiteElo, BlackElo)` reaches `great_find.high_rated_min` (a high-rated game).
    pub high_rated: bool,
    pub good_grade: bool,
    /// The move carried a Great tag (before Brilliant takes precedence), and its line wins
    /// material: the next move by the same side reads both.
    pub great_tag: bool,
    pub line_wins_material: bool,
    /// The reference's `WINS_MATERIAL` event on the move (computed only while one of the
    /// `great_find.ref_*` tests is on): later moves of the same sequence read it.
    pub wins_material_event: bool,
    pub recapture: bool,
    pub mover_completely_winning_before: bool,
    pub facts: MoveFacts,
    pub outcome: ClassificationOutcome,
}

/// Builds the facts about a move and classifies it with the recovered rules.
pub(crate) fn judge_move(input: &MoveInput<'_>, cfg: &ReviewConfig) -> MoveJudgement {
    let MoveInput {
        before,
        after,
        mv: m,
        uci,
        lines,
        rating,
        ..
    } = *input;
    let mover_color = before.turn();
    let mover = side(mover_color);
    let opponent = mover.opponent();
    let horizon = cfg.material_horizon_plies;
    let best_line = &lines[0];

    // Scores of the position after the played move and after the best move.
    let played_rank = lines
        .iter()
        .position(|l| l.pv.first().map(String::as_str) == Some(uci));
    let played_is_best = played_rank == Some(0);
    let best_eval = eval_after_first_move(best_line, mover);
    let played_eval = match played_rank {
        Some(0) => best_eval,
        Some(k) => eval_after_first_move(&lines[k], mover),
        None => input.eval_after,
    };
    let best_value = Value::after_move(best_eval, mover);
    let played_value = Value::after_move(played_eval, mover);
    let played_is_draw = input.after_is_draw && !after.is_checkmate();
    let best_move = board::parse_uci(before, &best_line.pv[0]);
    let best_is_draw = best_move.is_some_and(|bm| {
        let mut p = before.clone();
        p.play_unchecked(bm);
        board::is_board_draw(&p)
    });

    let ep_played = node_expected_points(played_value, played_is_draw, rating);
    let ep_best = node_expected_points(best_value, best_is_draw, rating);
    let mover_value_before = Value::after_move(input.eval_before, mover);
    let ep_before = node_expected_points(mover_value_before, input.before_is_draw, rating);
    let opponent_value_before = Value::after_move(input.eval_before, opponent);

    let is_forced = before.legal_moves().len() == 1;
    let is_book = input.is_book;

    // Material along the engine lines.
    let played_pv: Vec<String> = match played_rank {
        Some(k) => lines[k].pv.clone(),
        None => std::iter::once(uci.to_owned())
            .chain(input.after_line.map(|l| l.pv.clone()).unwrap_or_default())
            .collect(),
    };
    let played_walk = walk_line(before, mover_color, &played_pv, horizon);
    let best_walk = walk_line(before, mover_color, &best_line.pv, horizon);
    let material_lost = played_walk.lost();
    let best_gain = best_walk.net();
    // The ends of both lines, for the one-pawn tension rule.
    let tension =
        cfg.miss.decoded_pawn_tension || cfg.compare_material_lost || cfg.decoded_blunder_softening;
    let (played_end, best_end) = if tension {
        (
            Some(line_end(before, &played_pv, played_walk.plies)),
            Some(line_end(before, &best_line.pv, best_walk.plies)),
        )
    } else {
        (None, None)
    };
    let adjusted = |cp: i32, end: &Option<Chess>, gainer| match end {
        Some(end) => pawn_tension_adjusted(cp, end, gainer),
        None => cp,
    };
    // Guard A's loss and the best line's gain.
    let (guard_lost, guard_gain) = if cfg.miss.decoded_pawn_tension {
        (
            adjusted(material_lost, &played_end, mover_color.other()),
            adjusted(best_gain.max(0), &best_end, mover_color),
        )
    } else {
        (material_lost, best_gain.max(0))
    };
    // The played line loses strictly more than the best move's line (one pawn left in
    // tension counting as nothing).
    let loses_more_than_best_line = !played_is_best
        && adjusted(material_lost, &played_end, mover_color.other())
            > adjusted(best_walk.lost(), &best_end, mover_color.other());
    // "Loses more material than the best move".
    let loses_more_material_than_best = if cfg.compare_material_lost {
        loses_more_than_best_line
    } else {
        // A margin keeps PV noise in lost positions (where every line sheds
        // material) from flipping this fact.
        played_walk.end <= best_walk.end - cfg.forgiving_material_lost_cp
    };
    // Getting mated counts unless the best move is mated too (recovered).
    let mated = played_value.mate_moves().is_some_and(|n| n < 0)
        && !best_value.mate_moves().is_some_and(|n| n < 0);

    let mut facts = MoveFacts {
        played: played_value,
        best: best_value,
        played_is_draw,
        best_is_draw,
        played_is_best_move: played_is_best,
        rating,
        is_book,
        is_forced,
        scored: true,
        has_siblings: lines.len() > 1,
        events: MoveEvents::default(),
        material: MaterialFacts {
            loses_material_or_mated: material_lost >= cfg.blunder_material_threshold_cp || mated,
            loses_more_material_than_best,
            // In forced-mate lines material is meaningless; the mate rules decide.
            material_lost_cp: (!played_value.is_mate()).then_some(material_lost),
            drops_material: !played_is_best && guard_lost >= 100 && guard_lost > guard_gain,
        },
        opponent_previous_ep_lost: input.opponent_previous_ep_lost,
        missed: MissedChances::default(),
    };
    let grade = classification::precision(&facts, cfg);
    // The reference's material facts, read only where they can change a label: the softening reads
    // a Blunder grade, guard A a Mistake or Blunder grade.
    let reference_material = cfg.ref_blunder_material || cfg.miss.ref_guard_a;
    if reference_material && grade >= Some(Precision::Mistake) {
        let line = reference_played_line(
            uci,
            input.main_line_after,
            input.after_line.map(|l| &l.pv[..]),
            &played_pv,
        );
        if cfg.miss.ref_guard_a {
            let permits_forces_mate = !played_is_best
                && permits_forces_mate(
                    played_value,
                    input.after_line.map(|l| Value::after_move(l.eval, mover)),
                    best_value,
                    opponent_value_before,
                    &cfg.great_find,
                );
            facts.material.drops_material = permits_forces_mate
                || reference_drops_material(
                    input.earlier,
                    before,
                    &line,
                    &best_line.pv,
                    played_is_best,
                );
        }
        if cfg.ref_blunder_material {
            let permits = cfg.ref_blunder_permits
                && grade == Some(Precision::Blunder)
                && input
                    .after_line
                    .is_some_and(|r| coach::permits_material(after, line_input(r), m, horizon));
            facts.material.loses_material_or_mated =
                reference_loses_material(before, &line, &best_line.pv, played_is_best)
                    || permits
                    || mated;
        }
    }
    // Recovered "loses material or gets mated" (read only to soften a Blunder): the move loses
    // more material than the best move, or the opponent's best reply wins material at once or
    // later in its line, or the move gets mated while the best move does not.
    if cfg.decoded_blunder_softening && !cfg.ref_blunder_material {
        let permits = grade == Some(Precision::Blunder)
            && input
                .after_line
                .is_some_and(|r| coach::permits_material(after, line_input(r), m, horizon));
        facts.material.loses_material_or_mated = loses_more_than_best_line || permits || mated;
    }
    let good_grade = matches!(grade, Some(Precision::Best | Precision::Excellent));
    let endgame_after = if cfg.brilliant.ref_game_phase {
        input.endgame_after
    } else {
        input.phase_after == Phase::Endgame
    };
    let endgame_gain_ok = |walk: &LineMaterial, min: i32| {
        !endgame_after
            || if cfg.brilliant.endgame_net_gain {
                max_material_gain(
                    m,
                    after,
                    &Replies {
                        lines: input.after_lines,
                        next_uci: input.next_uci,
                        next_eval: input.next_eval,
                        next_pv: input.next_pv,
                        next_main_line: input.main_line_next,
                    },
                    rating,
                    horizon,
                    cfg,
                )
                .is_some_and(|gain| gain >= min)
            } else {
                walk.max - walk.start >= min
            }
    };
    let recapture = is_recapture(input.previous, m);
    let oc = |v: Value| expected_outcome(v, rating, cfg);
    let mover_completely_winning_before =
        oc(mover_value_before) == ExpectedOutcome::CompletelyWinning;

    let gf = &cfg.great_find;
    let prev = &input.previous_moves;
    // High-rated game: below it Brilliant and Great take their more generous branches.
    let high_rated = input.highest_elo as i32 >= gf.high_rated_min;
    let is_best = grade == Some(Precision::Best);
    let played_mate = played_value.mate_moves();
    // The position is critical (base tag 210, shared by Brilliant and Great): the best move keeps a
    // playable position and the second line loses at least a tenth of a point without staying
    // clearly better, in win chances at rating `r`.
    let critical_at = |r: i32| {
        let ep_best = node_expected_points(best_value, best_is_draw, r);
        is_best
            && lines.get(1).is_some_and(|alt| {
                let alt_value = Value::after_move(eval_after_first_move(alt, mover), mover);
                let alt_ep = node_expected_points(alt_value, false, r);
                // Interposing a piece that is lost there does not count as an alternative.
                let unsafe_block = before.is_check()
                    && board::parse_uci(before, &alt.pv[0]).is_some_and(|a| {
                        a.role() != Role::King && !a.is_capture() && !lands_safely(before, a)
                    });
                !unsafe_block
                    && ep_best >= gf.critical_min_best_ep
                    && alt_ep < gf.critical_max_alternative_ep
                    && ep_best - alt_ep >= gf.critical_min_alternative_loss
            })
    };
    let position_critical = critical_at(rating);

    let bc = &cfg.brilliant;
    let best_forces_mate = best_value.mate_moves().is_some_and(|n| n >= 0);
    let qualifies = is_best
        || (bc.near_best
            && matches!(grade, Some(Precision::Excellent | Precision::Good))
            && !best_forces_mate);
    let answers_check_ok = !before.is_check()
        || lines.get(1).is_some_and(|l| {
            !Value::after_move(eval_after_first_move(l, mover), mover)
                .mate_moves()
                .is_some_and(|n| n < 0)
        });
    // The other moves the reference's tree holds scored at the parent: its first lines
    // (`ref_review_lines`), the played move left out.
    let read = match bc.ref_review_lines {
        0 => usize::MAX,
        k => k as usize,
    };
    let siblings = || {
        lines
            .iter()
            .take(read)
            .filter(|l| l.pv.first().map(String::as_str) != Some(uci))
    };
    // Defence by another move: another candidate move, graded Good
    // or better, loses no material along its line. Read only by the relative-pin rule.
    let alt_defends = bc.ref_relative_pin_defensible
        && siblings().any(|l| {
            let alt_value = Value::after_move(eval_after_first_move(l, mover), mover);
            let alt_ep = node_expected_points(alt_value, false, rating);
            ep_best - alt_ep <= cfg.precision_thresholds[1]
                && if bc.ref_critical_sequences {
                    // `material_lost` of the other move: what the opponent gains along its line.
                    sequence_material_gain(
                        before,
                        mover_color.other(),
                        &l.pv,
                        bc.ref_stable_sequences,
                    ) < 1
                } else {
                    walk_line(before, mover_color, &l.pv, 64).lost() < 1
                }
        });
    // The move evades a mate threat (the reference's `is_mate_evasion`): passing would get the
    // mover mated within five moves (the null-move threat search) while its best move does not,
    // and the move itself does not get mated. Then the pieces it leaves standing are not given
    // up, unless every other searched move gets mated (`is_only_move_evading_mate`).
    let mated = |v: Value| v.mate_moves().is_some_and(|n| n < 0);
    let mate_threat = input.threat_before.is_some_and(
        |t| matches!(t.eval, Eval::Mate { winner, moves } if winner == opponent && moves <= 5),
    ) && !mated(best_value);
    let only_mate_evasion =
        siblings().all(|l| mated(Value::after_move(eval_after_first_move(l, mover), mover)));
    let mate_evasion =
        bc.ref_mate_evasion && mate_threat && !mated(played_value) && !only_mate_evasion;
    // The moves graded Best or Excellent here (`excellent_moves`), for the trapped theme.
    let excellent: Vec<Move> = lines
        .iter()
        .take(read)
        .filter(|l| {
            let v = Value::after_move(eval_after_first_move(l, mover), mover);
            ep_best - node_expected_points(v, false, rating) <= cfg.precision_thresholds[0]
        })
        .filter_map(|l| l.pv.first().and_then(|u| board::parse_uci(before, u)))
        .collect();
    // The trapped theme reads the review's main line (`Tree::main_line`) through the node before
    // the move.
    let main_line = if bc.ref_main_line && !input.main_line.is_empty() {
        input.main_line
    } else {
        &best_line.pv[..]
    };
    // Captures of the mover's pieces after which the mover mates within five moves, among the
    // replies the review holds scored (its lines and the reply played): the reference's exception
    // to its pinned-attacker tests (`0x238cf80`).
    let mating_captures = if bc.ref_mating_capture {
        let mates_soon =
            |e: Eval| matches!(e, Eval::Mate { winner, moves } if winner == mover && moves <= 5);
        input
            .after_lines
            .iter()
            .take(read)
            .map(|l| (l.pv.first().map(String::as_str), l.eval))
            .chain(
                input
                    .next_uci
                    .zip(input.next_eval)
                    .map(|(u, e)| (Some(u), e)),
            )
            .filter(|&(_, e)| mates_soon(e))
            .filter_map(|(first, _)| first.and_then(|u| board::parse_uci(after, u)))
            .filter(|r| r.is_capture())
            .map(board::captured_square)
            .fold(shakmaty::Bitboard::EMPTY, |mut acc, s| {
                acc.add(s);
                acc
            })
    } else {
        shakmaty::Bitboard::EMPTY
    };
    let line_facts = LineFacts {
        alt_defends,
        mate_evasion,
        main_line: Some(main_line),
        earlier: input.earlier,
        excellent: &excellent,
        mating_captures,
    };
    let any_sacrifice = sacrifice_in_context(
        before,
        m,
        bc,
        high_rated,
        prev.own_ignored_threat,
        input.own_history,
        &line_facts,
    );
    // The reference's DECOY pays off (`0x239e000`): the move wins material
    // (`wins_material_board_event`) or mates, and the mover does not get mated.
    let pays_cell = std::cell::OnceCell::new();
    let pays = || {
        *pays_cell.get_or_init(|| {
            let mating =
                played_mate.is_some_and(|n| n >= 0) && oc(played_value) >= ExpectedOutcome::Winning;
            let mated = played_mate.is_some_and(|n| n < 0);
            let wins = || {
                if bc.ref_critical_sequences {
                    // The line after the move: the review's main line from the position after it
                    // (`primary_line_sequence` on the move's node).
                    let pv_after = if bc.ref_main_line && !input.main_line_after.is_empty() {
                        input.main_line_after
                    } else {
                        played_pv.get(1..).unwrap_or(&[])
                    };
                    reference_wins_material(
                        input.earlier,
                        before,
                        m,
                        pv_after,
                        bc.ref_stable_sequences,
                    )
                } else {
                    played_walk.net() > cfg.great_find.wins_material_min_gain_cp
                }
            };
            !mated && (mating || wins())
        })
    };
    // The static lure's mate path: the bait's capture by the least valuable capturer is scored as
    // a mate by the mover (among the replies the review holds), and the capturer guarded the square
    // of the mover's next move on that line.
    let capture_mates = sacrifice_acceptance(m, after).is_some_and(|cap| {
        let Some(take) = board::parse_uci(after, &cap) else {
            return false;
        };
        let scored = input
            .after_lines
            .iter()
            .take(read)
            .find(|l| l.pv.first() == Some(&cap))
            .map(|l| (l.eval, l.pv.get(1).cloned()))
            .or_else(|| {
                (input.next_uci == Some(cap.as_str()))
                    .then(|| {
                        input
                            .next_eval
                            .map(|e| (e, input.main_line_next.first().cloned()))
                    })
                    .flatten()
            });
        let Some((Eval::Mate { winner, .. }, Some(next))) = scored else {
            return false;
        };
        let guard = take
            .from()
            .map_or(shakmaty::Bitboard::EMPTY, |f| after.board().attacks_from(f));
        let mut taken = after.clone();
        taken.play_unchecked(take);
        winner == mover && board::parse_uci(&taken, &next).is_some_and(|n| guard.contains(n.to()))
    });
    let lure = LureFacts {
        capture_mates,
        main_line_after: input.main_line_after,
    };
    let decoy = bc
        .ref_decoy
        .then(|| {
            reference_decoy(before, m, pays).or_else(|| {
                bc.ref_static_lure
                    .then(|| reference_static_lure(before, m, bc, &lure, pays))
                    .flatten()
            })
        })
        .flatten();
    let opponent_lost = node_expected_points(opponent_value_before, input.before_is_draw, 2000)
        < bc.opponent_lost_ep;
    let balance_after = board::balance(after.board(), mover_color);
    // A moved piece given up by the best move that mates within five moves skips the material
    // rule, unless the second line mates too (the reference's mating direct sacrifices).
    let mating_sacrifice = |s: &Sacrifice| {
        bc.mate_skips_material_rule
            && s.kind == SacrificeKind::Moved
            && is_best
            && played_mate.is_some_and(|n| (1..=5).contains(&n))
            && !lines.get(1).is_some_and(|alt| {
                Value::after_move(eval_after_first_move(alt, mover), mover)
                    .mate_moves()
                    .is_some_and(|n| n >= 0)
            })
    };
    // Each piece given up is its own event; one that passes the material rule is enough.
    let passes_material_rule = |s: &Sacrifice| {
        mating_sacrifice(s)
            || material_gate(balance_after, see::value(s.role) + bc.material_margin_cp)
            || !opponent_lost
    };
    // The reference's rook-for-minors trades (ROOK_FOR_MINORS_GOOD, ROOK_PAWN_FOR_MINORS): the
    // move takes a minor piece and concludes a rook (and pawn) for two minors.
    let trade = bc
        .ref_rook_for_minors
        .then(|| {
            let pv_after = if bc.ref_main_line && !input.main_line_after.is_empty() {
                input.main_line_after
            } else {
                played_pv.get(1..).unwrap_or(&[])
            };
            reference_rook_for_minors(input.earlier, before, m, pv_after)
        })
        .flatten();
    let given_up = [any_sacrifice, decoy, trade]
        .into_iter()
        .flatten()
        .filter(|_| qualifies)
        .find(passes_material_rule)
        .or(any_sacrifice.or(decoy).or(trade).filter(|_| qualifies));
    // The reference's UNDERPROMOTION Brilliant: the best move promotes to a knight, bishop or rook
    // in a critical position (its CRITICAL event); no piece need be given up, and neither the
    // material rule nor the endgame test applies.
    let underpromotion = bc.ref_underpromotion
        && position_critical
        && m.promotion().is_some_and(|r| r != Role::Queen);
    facts.events.brilliant = bc.enabled
        && qualifies
        && answers_check_ok
        && !threatens_promotion(before, m, !bc.ref_underpromotion)
        && !captures_promotion_threat(before, m)
        && ep_played >= bc.min_ep_after
        && (underpromotion
            || (given_up.as_ref().is_some_and(passes_material_rule)
                && (position_critical || endgame_gain_ok(&played_walk, bc.endgame_min_gain_cp))));

    // Great: a
    // Best or Excellent move that is not easy to find and is a key moment after the opponent's
    // error, the only good move in a critical position, or a move that makes the mover winning or
    // brings them back to equal. Low-rated games (`!high_rated`) get the more generous branch.
    // Our line's reply to the move, if it captures.
    let reply_captures = played_pv
        .get(1)
        .and_then(|reply| board::parse_uci(after, reply))
        .is_some_and(|r| r.is_capture());
    // The reference's own tests (`great.rs`, `great_find.ref_*`), read on the review's primary line
    // through the move: the game's plies, the move, then the main line after it (the move's engine
    // line where there is none).
    let reference = gf.ref_free_piece
        || gf.ref_recapture
        || gf.ref_obvious_recapture
        || gf.ref_equal_trade
        || gf.ref_wins_material;
    let line_after: &[String] = if input.main_line_after.is_empty() {
        played_pv.get(1..).unwrap_or(&[])
    } else {
        input.main_line_after
    };
    let rf = if reference {
        let line = great::PrimaryLine::new(input.earlier, before, m, line_after);
        let parent = input.earlier.last().map(|(p, mv)| (p, *mv));
        great::great_facts(&line, parent)
    } else {
        great::GreatFacts::default()
    };
    // An obvious recapture: the best move takes back where the opponent just captured. The
    // reference (`OBVIOUS_RECAPTURE`) also asks the recapturing piece to land on one of its safe
    // squares.
    let obvious_recapture = is_best
        && if gf.ref_obvious_recapture {
            rf.safe_immediate_recapture
        } else {
            recapture
        };
    let free_piece = if gf.ref_free_piece {
        rf.free_piece
    } else {
        !recapture && captures_free_piece(before, m, 100)
    };
    let only_safe_square = if gf.ref_only_safe_square {
        reference_only_safe_square(before, m)
    } else {
        is_only_safe_square(before, m)
    };
    let easy_to_find = !m.is_castle()
        && (is_safe_promotion(before, m)
            || only_safe_square
            || (high_rated && (obvious_recapture || free_piece))
            || input.shallow_best == Some(uci));
    // Exclusions for high-rated games only: taking back after an even trade, mating, and taking
    // the attacker in an even exchange.
    let theirs_not_worth_more = input
        .previous
        .and_then(|p| p.capture())
        .zip(m.capture())
        .is_some_and(|(theirs, ours)| see::value(theirs) <= see::value(ours));
    let (simple_recapture, takes_attacker_in_trade) = if gf.ref_equal_trade {
        // The opponent's capture was an even trade on its own line, the main line from the
        // position after it; the move then lands where it is not SEE-threatened and the main line
        // does not take back.
        let parent_trade = input.earlier.split_last().is_some_and(|((pb, pm), rest)| {
            let parent_after: &[String] = if input.main_line.is_empty() {
                &best_line.pv
            } else {
                input.main_line
            };
            great::equal_trade_sequence(&great::PrimaryLine::new(rest, pb, *pm, parent_after))
        });
        let main_reply_captures = line_after
            .first()
            .and_then(|r| board::parse_uci(after, r))
            .is_some_and(|r| r.is_capture());
        (
            m.is_capture()
                && parent_trade
                && theirs_not_worth_more
                && see_threateners(after.board(), m.to()).is_empty()
                && !main_reply_captures,
            rf.removes_attacker && rf.equal_trade,
        )
    } else {
        let even_trade = reply_captures && played_walk.net().abs() < 100;
        (
            m.is_capture() && theirs_not_worth_more && lands_safely(before, m) && !reply_captures,
            removes_attacker(before, m) && even_trade,
        )
    };
    let high_rated_excluded = simple_recapture || after.is_checkmate() || takes_attacker_in_trade;
    // The candidate test without the mover's previous Great tag (`is_great_find_candidate_core`).
    let core = good_grade && !easy_to_find && !(high_rated && high_rated_excluded);
    let candidate =
        core && !(prev.own_great_tag && (m.is_capture() || is_passed_pawn_push(before, m)));

    // Key moments answer the opponent's error, from a position the mover was not already winning
    // completely after their own previous move.
    let key_moment_recapture = if gf.ref_recapture {
        rf.recapture
    } else {
        recapture
    };
    // Great's win-chance tests read the reference's own rating with `ref_rating`
    // (`elo_rating_for_expected_points`: the higher Elo, between 1000 and 2500).
    let great_rating = if gf.ref_rating {
        i32::try_from(input.highest_elo)
            .unwrap_or(i32::MAX)
            .clamp(1000, 2500)
    } else {
        rating
    };
    let goc = |v: Value| expected_outcome(v, great_rating, cfg);
    let great_ep_played = node_expected_points(played_value, played_is_draw, great_rating);
    let key_moment = input.has_previous_move
        && prev.opponent_erred
        && great_ep_played >= gf.key_moment_min_ep
        && !prev
            .own_value
            .is_some_and(|v| goc(v) == ExpectedOutcome::CompletelyWinning)
        && !key_moment_recapture;
    let forces_mate = played_mate
        .is_some_and(|n| (0..=gf.forces_mate_max_moves as i32).contains(&n))
        && goc(played_value) >= ExpectedOutcome::Winning
        && prev
            .own_value
            .is_some_and(|v| v.0 <= gf.forces_mate_max_previous_cp);
    let line_wins_material = played_walk.net() > gf.wins_material_min_gain_cp;
    let wins_material = if gf.ref_wins_material {
        // An earlier move of the mover inside the same sequence already had the event.
        let n = input.earlier.len();
        let won_before = (rf.sequence_first_ply.saturating_sub(1)..n)
            .filter(|k| (n - k).is_multiple_of(2))
            .any(|k| input.wins_material_events.get(k) == Some(&true));
        rf.wins_material
            && !won_before
            && !free_piece
            && rf.sequence_gain > gf.wins_material_min_gain_cp
    } else {
        !free_piece && line_wins_material && !prev.own_wins_material
    };
    let key_tag = key_moment && (forces_mate || wins_material || (!high_rated && free_piece));
    // The only good move, unless it is an obvious recapture.
    let great_critical = if gf.ref_rating {
        critical_at(great_rating)
    } else {
        position_critical
    };
    let critical = great_critical && !obvious_recapture;
    // The outcome changed since before the mover's own previous move: from the opponent's equal or
    // better to the mover's winning, or from the opponent's winning back to the mover's equal.
    let earlier = prev.opponent_earlier_value.map(goc);
    let now = goc(played_value);
    let winning =
        earlier.is_some_and(|b| b >= ExpectedOutcome::Equal) && now >= ExpectedOutcome::Winning;
    let comeback = earlier.is_some_and(|b| b >= ExpectedOutcome::Winning)
        && now >= ExpectedOutcome::Equal
        && now < ExpectedOutcome::Winning;
    let tags = key_tag || critical || winning || comeback;
    let great_find = candidate && tags;
    facts.events.great_find = gf.enabled && !facts.events.brilliant && great_find;
    // The tag the mover's next move reads.
    let great_tag = if gf.ref_tag_core {
        core && tags
    } else {
        great_find
    };

    // What the best line would have achieved (used only for Mistake/Blunder).
    let after_opponent_error = cfg.miss.tactic_min_opponent_ep_lost <= 0.0
        || input
            .opponent_previous_ep_lost
            .is_some_and(|l| l >= cfg.miss.tactic_min_opponent_ep_lost);
    let line_events = cfg.miss.decoded_tactic || cfg.miss.decoded_free_piece;
    let on_best = if line_events && grade >= Some(Precision::Mistake) {
        coach::missed_on_best_line(
            before,
            line_input(best_line),
            input.previous,
            horizon,
            input.phase_after,
        )
    } else {
        coach::MissedOnBestLine::default()
    };
    facts.missed = MissedChances {
        free_piece: if cfg.miss.decoded_free_piece {
            on_best.free_piece
        } else {
            after_opponent_error && takes_free_piece(&best_walk, cfg.miss.free_piece_min_value_cp)
        },
        tactic: if cfg.miss.decoded_tactic {
            on_best.wins_material
        } else {
            after_opponent_error && best_gain >= cfg.miss.tactic_min_gain_cp
        },
        win: oc(best_value) >= ExpectedOutcome::Winning
            && oc(played_value) <= ExpectedOutcome::Equal,
        comeback: oc(mover_value_before) <= ExpectedOutcome::Worse
            && oc(best_value) >= ExpectedOutcome::Equal
            && oc(played_value) <= ExpectedOutcome::Worse,
        brilliant: best_move.is_some_and(|bm| {
            sacrifice(
                before,
                bm,
                bc,
                high_rated,
                prev.own_ignored_threat,
                input.own_history,
                false,
            )
            .is_some()
        }) && ep_best >= cfg.miss.brilliant_min_best_ep,
        opportunity: if cfg.miss.decoded_opportunity {
            input.previous_moves.opponent_erred && oc(best_value) >= ExpectedOutcome::Equal
        } else {
            input
                .opponent_previous_ep_lost
                .is_some_and(|l| l >= cfg.miss.opportunity_min_opponent_ep_lost)
        },
    };

    let outcome = classification::classify(&facts, cfg);
    MoveJudgement {
        mover,
        played_rank,
        played_is_best,
        best_eval,
        best_value,
        played_value,
        mover_value_before,
        opponent_value_before,
        ep_before,
        ep_played,
        ep_best,
        best_move,
        played_pv,
        played_walk,
        material_lost,
        best_gain,
        sacrifice: given_up,
        // The reference's IGNORES_THREAT base event, whatever the move's grade: the walk-back of
        // the same side's later moves reads it.
        ignored_threat: if bc.reference_standing {
            (!after.is_check() && !before.is_check() && !m.is_promotion() && !mate_evasion)
                .then(|| {
                    reference_ignored_threat(before, after, m, input.own_history, bc, &line_facts)
                })
                .flatten()
        } else {
            any_sacrifice
                .filter(|s| s.kind == SacrificeKind::IgnoredThreat)
                .map(|s| s.square)
        },
        high_rated,
        good_grade,
        great_tag,
        line_wins_material,
        wins_material_event: rf.wins_material,
        recapture,
        mover_completely_winning_before,
        facts,
        outcome,
    }
}

/// The reference's PERMITS > FORCES_MATE for a move (`compute_board_event<Circumstance 4>`,
/// `0x2036580`, on the FORCES_MATE event `compute_base_event<Tag 38>`, `0x1fc8ee8`): the opponent's
/// best reply forces mate within `forces_mate_max_moves` more of its own moves, the opponent's value
/// after its own previous move (`opponent_before`, the position before this move) is at most
/// `forces_mate_max_previous_cp`, and the best move does not allow the same mate (the reference then
/// builds no PERMITS event; it also compares the event's piece, which is not modelled). The reply is
/// the better one for the opponent of the move's own line (`played`) and the search of the position
/// after it (`after`), as the reference's tree holds both and follows its best child: the faster of
/// the two mates (where both lines start with the same reply, the tree keeps one score for it, the
/// later search's; not modelled). Values are the mover's, after the move. Fed our engine's lines,
/// the reference's own answer on 82 sampled moves into mate agreed with this 70 times, and it never
/// fired with the mate 6 or 7 moves away (22 moves). Six of the 12 disagreements are mates in one
/// the game itself played, where it did not fire. Chess.com labels such moves Blunders, though:
/// leaving them out turned 12 moves Chess.com calls Blunders into Misses on the calibration games
/// and fixed none, so they count here.
fn permits_forces_mate(
    played: Value,
    after: Option<Value>,
    best: Value,
    opponent_before: Value,
    gf: &review_core::config::GreatFindConfig,
) -> bool {
    // Moves the opponent needs to mate, its reply included.
    let mated_in = |v: Value| v.mate_moves().filter(|&n| n < 0).map(|n| -n);
    let soon = |k: i32| k <= gf.forces_mate_max_moves as i32 + 1;
    let reply_mate = std::iter::once(played)
        .chain(after)
        .filter_map(mated_in)
        .min();
    reply_mate.is_some_and(soon)
        && opponent_before.0 <= gf.forces_mate_max_previous_cp
        && !mated_in(best).is_some_and(soon)
}

/// The played move's line as the reference's tree holds it (`Tree::main_line` through the move): the
/// move, then the review's main line from the position after it (each next position's own search
/// while the game follows it). Outside a game (a sideline) that main line is the best line of the
/// search after the move (`after_pv`), as for a game position whose best move is not the one
/// played. Where it runs out before the move's own engine line `played_pv` while agreeing with it,
/// or neither is known, the own line. Fed our lines, the reference's code read its material facts
/// from this line (94 of 100 sampled moves), not from the move's own line (84 of 100).
fn reference_played_line(
    uci: &str,
    main_line_after: &[String],
    after_pv: Option<&[String]>,
    played_pv: &[String],
) -> Vec<String> {
    let after = match after_pv {
        _ if !main_line_after.is_empty() => main_line_after,
        Some(pv) if !pv.is_empty() => pv,
        _ => return played_pv.to_vec(),
    };
    let line: Vec<String> = std::iter::once(uci.to_owned())
        .chain(after.iter().cloned())
        .collect();
    if played_pv.len() > line.len() && played_pv.starts_with(&line) {
        played_pv.to_vec()
    } else {
        line
    }
}

/// The opponent's replies to a move that the reference's tree holds scored: its engine lines (the
/// reference's review reads two per position), the reply played in the game with the search after
/// it, and the capture of a piece the move gives up by exchange (`sacrifice_acceptance`, which the
/// reference searches on purpose; here only when it is one of the engine lines).
struct Replies<'a> {
    lines: &'a [EngineLine],
    next_uci: Option<&'a str>,
    next_eval: Option<Eval>,
    next_pv: &'a [String],
    /// The review's main line after the reply played (`Tree::main_line` from that game position):
    /// with `ref_main_line`, the line of that reply wherever it appears.
    next_main_line: &'a [String],
}

/// The reference's `max_material_gain`, read by Brilliant's endgame test: over the replies graded
/// Best or Excellent (`moves_better_than(n, 6)`), the most material the mover gains along the
/// reply's line from the position after the move, so the move's own capture is left out
/// (`material_lost` of the reply). With `ref_critical_sequences` the line is the reply, the
/// mover's answer, and each next ply while it is critical or threat; otherwise the material walk.
/// `None` when no reply was searched.
fn max_material_gain(
    m: Move,
    after: &Chess,
    replies: &Replies<'_>,
    rating: i32,
    horizon: u32,
    cfg: &ReviewConfig,
) -> Option<i32> {
    let replier = side(after.turn());
    let gainer = after.turn().other();
    let bc = &cfg.brilliant;
    let value = |l: &EngineLine| Value::after_move(eval_after_first_move(l, replier), replier);
    let best = value(replies.lines.first()?);
    let acceptance = sacrifice_acceptance(m, after);
    let read = if bc.ref_review_lines == 0 {
        usize::MAX
    } else {
        bc.ref_review_lines as usize
    };
    // The line of the reply played in the game: the review's main line through it.
    let next_line = |next: &str| -> Vec<String> {
        let rest = if bc.ref_main_line {
            replies.next_main_line
        } else {
            replies.next_pv
        };
        std::iter::once(next.to_owned())
            .chain(rest.iter().cloned())
            .collect()
    };
    // (line, value for the replier, is the best reply)
    let mut candidates: Vec<(Vec<String>, Value, bool)> = replies
        .lines
        .iter()
        .enumerate()
        .filter(|&(k, l)| {
            let first = l.pv.first().map(String::as_str);
            k < read
                || (first.is_some()
                    && (first == replies.next_uci || first == acceptance.as_deref()))
        })
        .map(|(k, l)| {
            let first = l.pv.first().map(String::as_str);
            let pv = match replies.next_uci {
                Some(next) if bc.ref_main_line && first == Some(next) => next_line(next),
                _ => l.pv.clone(),
            };
            (pv, value(l), k == 0)
        })
        .collect();
    if bc.ref_critical_sequences
        && let (Some(next), Some(eval)) = (replies.next_uci, replies.next_eval)
        && !candidates
            .iter()
            .any(|(pv, ..)| pv.first().map(String::as_str) == Some(next))
    {
        candidates.push((next_line(next), Value::after_move(eval, replier), false));
    }
    candidates
        .into_iter()
        .filter(|(_, v, is_best)| {
            let graded = MoveFacts {
                played: *v,
                best,
                played_is_draw: false,
                best_is_draw: false,
                played_is_best_move: *is_best,
                rating,
                is_book: false,
                is_forced: false,
                scored: true,
                has_siblings: replies.lines.len() > 1,
                events: MoveEvents::default(),
                material: MaterialFacts::default(),
                opponent_previous_ep_lost: None,
                missed: MissedChances::default(),
            };
            matches!(
                classification::precision(&graded, cfg),
                Some(Precision::Best | Precision::Excellent)
            )
        })
        .map(|(pv, ..)| {
            if bc.ref_critical_sequences {
                sequence_material_gain(after, gainer, &pv, bc.ref_stable_sequences)
            } else {
                let (gain, end) = line_material_gain(after, gainer, &pv, horizon);
                pawn_tension_adjusted(gain, &end, gainer)
            }
        })
        .max()
}

/// The reference's `sacrifice_acceptance`: when the move loses material by its own exchange and
/// captured less than the moved piece is worth, the opponent's capture of the moved piece with its
/// least valuable piece (the lowest square on a tie, a queen promotion first), as UCI.
fn sacrifice_acceptance(m: Move, after: &Chess) -> Option<String> {
    if m.is_castle() || after.legal_moves().is_empty() {
        return None;
    }
    let to = m.to();
    let moved = see::value(after.board().role_at(to)?);
    let captured = m.capture().map_or(0, see::value);
    if captured >= moved || see::reference::capture_gain(after, to) <= captured {
        return None;
    }
    after
        .legal_moves()
        .into_iter()
        .filter(|r| r.to() == to && r.is_capture())
        .min_by_key(|r| {
            (
                see::value(r.role()),
                r.from().map_or(64, u32::from),
                u8::from(r.promotion() != Some(Role::Queen)),
            )
        })
        .map(|r| r.to_uci(shakmaty::CastlingMode::Standard).to_string())
}

/// Material `gainer` gains along `pv` from `start` (the reference's `hist_line_lib::material_gain`):
/// the value of the pieces it captures less the value of its pieces captured, less what the other
/// side's promotions gain. Its own promotions gain nothing, and a piece promoted on the line is
/// worth a pawn when it is captured. The line is walked as far as [`walk_line`] walks it. Returns
/// the gain and the position at the end.
fn line_material_gain(start: &Chess, gainer: Color, pv: &[String], horizon: u32) -> (i32, Chess) {
    let walk = walk_line(start, gainer, pv, horizon);
    let mut pos = start.clone();
    let mut promoted = shakmaty::Bitboard::EMPTY;
    let mut gain = 0;
    for text in pv.iter().take(walk.plies as usize) {
        let Some(mv) = board::parse_uci(&pos, text) else {
            break;
        };
        let by_gainer = pos.turn() == gainer;
        if let Some(role) = mv.capture() {
            let at = board::captured_square(mv);
            let worth = if promoted.contains(at) {
                promoted.discard(at);
                see::value(Role::Pawn)
            } else {
                see::value(role)
            };
            gain += if by_gainer { worth } else { -worth };
        }
        if let Some(from) = mv.from().filter(|f| promoted.contains(*f)) {
            promoted.discard(from);
            promoted.add(mv.to());
        }
        if let Some(role) = mv.promotion() {
            promoted.add(mv.to());
            if !by_gainer {
                gain -= see::value(role) - see::value(Role::Pawn);
            }
        }
        pos.play_unchecked(mv);
    }
    (gain, pos)
}

/// What the coach needs besides the move's judgement: the null-move threat searches around the
/// move, and who is being spoken to.
pub(crate) struct CoachContext<'a> {
    /// The threat search after the move (its mover to move again).
    pub threat: Option<&'a EngineLine>,
    /// The threat search before the move (the opponent to move).
    pub prev_threat: Option<&'a EngineLine>,
    /// The threat search after the engine's best move, when it is not the played move.
    pub best_threat: Option<&'a EngineLine>,
    /// Rating for the coach's rating gates (`None` says every tag).
    pub rating: Option<i32>,
    pub difficulty: Option<coach::Difficulty>,
    /// The side the reader played, if known (the coach's voice).
    pub player_side: Option<Side>,
    /// Picks among wordings (the ply index keeps it stable).
    pub seed: u32,
}

/// The coach's note for a judged move (docs/coach-analysis.md), shared by the review and sidelines.
pub(crate) fn coach_note(
    input: &MoveInput<'_>,
    judged: &MoveJudgement,
    ctx: &CoachContext<'_>,
    cfg: &ReviewConfig,
) -> CoachNote {
    let lines = input.lines;
    let mover = judged.mover;
    let rating = input.rating;
    let oc = |v: Value| expected_outcome(v, rating, cfg);
    // The played line from `before`: a mate the mover gives after the reply
    // search is one move longer from here.
    let played_line_eval = match judged.played_rank {
        Some(k) => lines[k].eval,
        None => match input.eval_after {
            Eval::Mate { winner, moves } if winner == mover => Eval::Mate {
                winner,
                moves: moves + 1,
            },
            other => other,
        },
    };
    // The coach's "only good move": every other engine line loses more
    // than a Good move may.
    let only_move = lines.get(1).is_some_and(|l| {
        let v = Value::after_move(eval_after_first_move(l, mover), mover);
        judged.ep_best - node_expected_points(v, false, rating) > cfg.precision_thresholds[1]
    });
    let line = line_input;
    coach::coach_move(&coach::CoachInput {
        before: input.before,
        played: input.mv,
        previous: input.previous,
        reply: input.after_line.map(line),
        best: Some(line(&lines[0])),
        played_line: Some(coach::LineInput {
            pv: &judged.played_pv,
            eval: played_line_eval,
        }),
        threat: ctx.threat.map(line),
        prev_threat: ctx.prev_threat.map(line),
        best_threat: ctx.best_threat.map(line),
        only_move,
        sacrifice: judged.sacrifice.map(|s| s.square),
        best_sacrifice: judged
            .best_move
            .filter(|_| !judged.played_is_best)
            .and_then(|bm| {
                sacrifice(
                    input.before,
                    bm,
                    &cfg.brilliant,
                    judged.high_rated,
                    None,
                    &[],
                    false,
                )
            })
            .map(|s| s.square),
        swing: Some((oc(judged.mover_value_before), oc(judged.played_value))),
        classification: judged.outcome.classification,
        phase: input.phase_after,
        rating: ctx.rating,
        difficulty: ctx.difficulty,
        style: coach::Style::for_player(ctx.player_side, mover),
        horizon: cfg.material_horizon_plies,
        seed: ctx.seed,
    })
}

#[cfg(test)]
mod tests {
    use super::{permits_forces_mate, reference_played_line};
    use review_core::config::GreatFindConfig;
    use review_core::{Eval, Side, Value};

    fn line(moves: &[&str]) -> Vec<String> {
        moves.iter().map(|m| (*m).to_owned()).collect()
    }

    /// The mover's value after a move that lets the opponent mate in `k` of its moves.
    fn mated(k: u32) -> Value {
        Value::after_move(
            Eval::Mate {
                winner: Side::Black,
                moves: k,
            },
            Side::White,
        )
    }

    #[test]
    fn a_move_permits_a_forced_mate_within_five_of_the_opponents_moves() {
        let gf = GreatFindConfig::default();
        let even = Value(30);
        let level = Value(0);
        // Mate in 1 to 5 counting the reply (the reply then mates within 4 more) trips it.
        for k in 1..=5 {
            assert!(
                permits_forces_mate(mated(k), None, even, level, &gf),
                "k = {k}"
            );
        }
        assert!(!permits_forces_mate(mated(6), None, even, level, &gf));
        assert!(!permits_forces_mate(mated(7), None, even, level, &gf));
        // No mate, no guard.
        assert!(!permits_forces_mate(Value(-700), None, even, level, &gf));
        // The search after the move can find the faster mate the reference's tree follows.
        assert!(permits_forces_mate(
            mated(7),
            Some(mated(5)),
            even,
            level,
            &gf
        ));
        assert!(permits_forces_mate(
            Value(-900),
            Some(mated(3)),
            even,
            level,
            &gf
        ));
        // Not when the opponent was already crushing before the move...
        assert!(!permits_forces_mate(mated(3), None, even, Value(1500), &gf));
        assert!(permits_forces_mate(mated(3), None, even, Value(1499), &gf));
        // ...nor when the best move lets it mate soon too.
        assert!(!permits_forces_mate(mated(3), None, mated(4), level, &gf));
        assert!(!permits_forces_mate(mated(3), None, mated(1), level, &gf));
        assert!(permits_forces_mate(mated(3), None, mated(9), level, &gf));
    }

    #[test]
    fn the_reference_reads_the_main_line_through_the_move() {
        let after = line(&["c7c5", "b1c3"]);
        // The next positions' own searches decide the line after the move...
        assert_eq!(
            reference_played_line(
                "e2e4",
                &line(&["e7e5", "g1f3"]),
                Some(&after),
                &line(&["e2e4", "c7c5", "g1f3"])
            ),
            line(&["e2e4", "e7e5", "g1f3"])
        );
        // ...until they run out where the move's own line goes on the same way.
        assert_eq!(
            reference_played_line(
                "e2e4",
                &line(&["e7e5"]),
                Some(&after),
                &line(&["e2e4", "e7e5", "g1f3"])
            ),
            line(&["e2e4", "e7e5", "g1f3"])
        );
        // A shorter own line that leaves the main line does not take over.
        assert_eq!(
            reference_played_line(
                "e2e4",
                &line(&["e7e5"]),
                Some(&after),
                &line(&["e2e4", "c7c5", "g1f3"])
            ),
            line(&["e2e4", "e7e5"])
        );
        // Outside a game the main line after the move is the best line of the search after it...
        assert_eq!(
            reference_played_line("e2e4", &[], Some(&after), &line(&["e2e4", "e7e5"])),
            line(&["e2e4", "c7c5", "b1c3"])
        );
        // ...and without that search, the own line.
        assert_eq!(
            reference_played_line("e2e4", &[], None, &line(&["e2e4", "e7e5"])),
            line(&["e2e4", "e7e5"])
        );
    }
}
