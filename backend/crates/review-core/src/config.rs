//! Review configuration. Defaults are the values recovered from the reference
//! engine (functional spec §5–§8); fields marked *fallback* configure
//! heuristics that stand in for behaviour that was not recovered
//! (see `docs/open-questions.md`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct ReviewConfig {
    /// Expected-points-lost upper bounds for Excellent, Good, Inaccuracy, Mistake.
    /// Recovered: `[0.02, 0.05, 0.10, 0.20]`.
    pub precision_thresholds: [f64; 4],
    /// Expected-outcome bucket boundaries. Recovered: `[0.10, 0.20, 0.35, 0.65, 0.80, 0.90]`.
    pub outcome_thresholds: [f64; 6],
    /// Rating clamp applied to `max(WhiteElo, BlackElo)`. Calibrated: 1200..=3000
    /// (see `docs/calibration/log.md`).
    pub rating_min: i32,
    pub rating_max: i32,
    /// Added to `max(WhiteElo, BlackElo)` before the clamp. Calibrated: 200
    ///.
    pub rating_offset: i32,
    /// Material (cp) a Blunder must actually lose to stay a Blunder (fallback for
    /// `is_losing_material_or_getting_mated`).
    pub blunder_material_threshold_cp: i32,
    /// The Blunder softening reads the recovered "loses material or gets mated": the move loses
    /// strictly more material than the best move (one pawn left in tension counting as
    /// nothing), or the opponent's best reply wins material at once or later in its line
    /// (PERMITS>WINS_MATERIAL, PERMITS>LEADS_TO), or it gets mated while the best move does not.
    /// Off by default: on our engine lines it changes about 20 of 42,000 labels, about as many
    /// wrongly as rightly (calibration). Off: the fallback threshold above, or getting mated.
    pub decoded_blunder_softening: bool,
    /// The Blunder softening reads the reference's `is_losing_material_or_getting_mated` (4.10.36,
    /// `0x2386824`) as decoded: its LOSES_MATERIAL event (`0x1fc7af4`: not the best move, the move
    /// loses at least 1 cp by the reference's `material_lost` and more than the best move loses by
    /// the same count), or the move gets mated while the best move does not. `material_lost` counts
    /// what the opponent gains over the move, its reply, and on while each ply stays critical or
    /// threat (a single pawn left in pawn tension counting as nothing), along the review's main line
    /// for the move: the move, then each next position's own search while the game follows it, as
    /// the reference's tree holds it (0 without a reply). Overrides `decoded_blunder_softening`.
    /// Calibration (2,171 games, alone): Blunder precision / recall 0.795 / 0.779 -> 0.893 / 0.786,
    /// 460 labels better and 132 worse, better on all four splits. Off: that rule.
    pub ref_blunder_material: bool,
    /// With `ref_blunder_material`, the fact also holds when the opponent's best reply wins material
    /// at once or later in its line (PERMITS > WINS_MATERIAL or LEADS_TO, the reference's other
    /// half of the fact), read by our coach's events. Off by default: the coach finds these far more
    /// often than the reference does (calibration: 334 labels worse, 91 better; in the emulator the
    /// reference's PERMITS half decides the fact on about 3 of 130 sampled moves). Off: not read.
    pub ref_blunder_permits: bool,
    /// Material lost (cp) that turns Excellent/Good/Inaccuracy into Mistake when
    /// losing. Recovered: 200.
    pub forgiving_material_lost_cp: i32,
    /// "Loses more material than the best move" compares what the two lines lose: the played
    /// line loses strictly more than the best move's line, a lone pawn left in tension counting
    /// as nothing (recovered). Off: the played line must end `forgiving_material_lost_cp` below
    /// the best line.
    pub compare_material_lost: bool,
    /// Enables the Tricky class. The reference client discards it; default off.
    pub allow_tricky: bool,
    pub brilliant: BrilliantConfig,
    pub great_find: GreatFindConfig,
    pub miss: MissConfig,
    /// Exclude moves made when the mover was already completely lost from the
    /// overall accuracy. Off: the reference's game accuracy keeps them. Phase accuracies
    /// always exclude them.
    pub caps_exclude_completely_lost: bool,
    /// Factor applied to both scores (pawns) before the CAPS2 bands; mate scores are not
    /// scaled. 1.0 is the recovered formula. Calibrated: 1.4, which brings our accuracy in
    /// line with the reference's on the calibration games.
    pub caps_score_scale: f64,
    /// Plies of the principal variation inspected for material changes (fallback).
    pub material_horizon_plies: u32,
    /// Book moves must form an unbroken run from the start. Off by default: a move is
    /// also marked Book when play transposes back into the book (calibration).
    pub book_requires_unbroken: bool,
    /// Node budget for the positions only Book moves read. A Book move needs no engine for its
    /// label, so those early positions are searched only for the evaluation graph and the lines
    /// shown on Book moves. Every position a non-Book move's grade, coach note or accuracy reads
    /// keeps the review's own budget (`analysis::book_search` lists what that covers), so only
    /// Book plies and the graph change. Used when the review searches a node budget above it;
    /// 0 searches every position at the review's budget.
    pub book_position_nodes: u32,
    pub coach: CoachConfig,
}

/// Brilliant detection: a Best move, or a Good one when
/// the best move does not force mate, that sacrifices a piece and leaves the mover in a playable
/// position. Newer players (below `great_find.high_rated_min`) get the more generous sacrifice test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct BrilliantConfig {
    pub enabled: bool,
    /// What the opponent must win by capturing the piece (static exchange, cp) for it to count
    /// as given up.
    pub min_threat_cp: i32,
    /// A moved pawn can be the piece given up. The reference allows it, but a pawn can never be
    /// strongly threatened (its SEE is at most 100), so this only matters below min_threat_cp 200.
    pub pawns: bool,
    /// A threatened piece left where it stands counts (`IGNORES_THREAT`). Recovered: yes.
    pub ignored_threats: bool,
    /// A piece the move leaves newly en prise counts (`INDIRECT_SACRIFICE`): a piece left behind by
    /// castling, or one the moved piece stopped guarding. Recovered: yes.
    pub left_en_prise: bool,
    /// A move graded Good or better qualifies when the best move does not force mate; otherwise
    /// only the best move does. Recovered: yes.
    pub near_best: bool,
    /// "You should not be in a bad position after a Brilliant move": the mover's EP after the
    /// move must be at least this (`is_bad_position`). Recovered: 0.47.
    pub min_ep_after: f64,
    /// In the endgame a sacrifice also needs this much material gain along the line, unless the
    /// position is critical (the Great tag's test). Recovered: 200.
    pub endgame_min_gain_cp: i32,
    /// No Brilliant for a mover already ahead by the sacrificed piece's value when the opponent's
    /// EP before the move, at rating 2000, was below this. Recovered: 0.10.
    pub opponent_lost_ep: f64,
    /// The material rule above blocks only when the mover is ahead by at least the piece's value
    /// plus this (cp). Recovered (newer reference library): 100.
    pub material_margin_cp: i32,
    /// A moved piece given up by the best move that mates within five moves skips the material
    /// rule, unless the second line mates too. Recovered (newer reference library): on.
    pub mate_skips_material_rule: bool,
    /// The endgame gain is the reference's `max_material_gain`: over the opponent's replies graded
    /// Best or Excellent, the most material the mover nets along the reply's line, counted from
    /// the position after the move (one pawn left in tension counts as nothing). Off: the highest
    /// balance along the played line, counted from before the move, so a capture that is taken
    /// back counted as a gain. Recovered (newer reference library): on.
    pub endgame_net_gain: bool,
    /// A deflection that pays off counts as a sacrifice of the moved piece (the reference's
    /// `DECOY` through an overloaded attacker): the piece lands where it is lost, strongly
    /// threatened, its single attacker (not a pawn) is overloaded, and the line wins material or
    /// mates. Recovered (newer reference library): on.
    pub ref_decoy: bool,
    /// The reference's other DECOY path, the static lure (`decoyed_piece_from_static_lure`): the
    /// moved piece lands where taking it wins more than the move captured, the move pays off, the
    /// least valuable capturer is not the king, and either taking leads to a mate through a square
    /// the capturer guarded, or the moved piece attacks a trapped enemy piece while the move
    /// threatens no mate; the moved piece threatens the mate or makes one of the most valuable
    /// new threats, and (outside the mate path) the main line does not just take the capturer
    /// back. Recovered (newer reference library): on.
    pub ref_static_lure: bool,
    /// A move that takes a minor piece and concludes a rook (or rook and pawn) for two minor
    /// pieces counts for Brilliant like a sacrifice of that minor piece (the reference's
    /// ROOK_FOR_MINORS_GOOD and ROOK_PAWN_FOR_MINORS events): over the move's capture sequence the
    /// opponent loses two minor pieces and the mover the rook (and a pawn), within a pawn, and
    /// after the move the opponent takes the rook before the mover makes an unforced move.
    /// Recovered (newer reference library). Off by default: on the calibration games it finds 3
    /// of the reference's Brilliants and adds 5 it does not give (tuning games; the holdout games
    /// do not change).
    pub ref_rook_for_minors: bool,
    /// An ignored piece's trapped and pin tests read the position before the move, as the
    /// reference does, so a king move out of the pin line does not free the piece. Off: after the
    /// move. Recovered (newer reference library): on.
    pub ref_pins_before: bool,
    /// The endgame of the endgame test is the reference's: the pieces left weigh 9 or less (a minor
    /// piece 1, a rook 2, a queen 3), counted only after a move that neither gives check, nor
    /// answers one, nor captures. Off: the app's own phase. Recovered (newer reference library): on.
    pub ref_game_phase: bool,
    /// Trapped (with `ref_trapped`) also as the reference builds it: a piece that attacks one of
    /// its threateners worth at least itself is not trapped. Recovered (newer reference library):
    /// on.
    pub ref_trapped_counter: bool,
    /// Trapped (with `ref_trapped`) also needs the reference's verification of the trapped theme:
    /// the best line takes the piece within its tactical sequence, the piece's side loses material
    /// over it, and no Best or Excellent move takes a threatener with profit. Recovered (newer
    /// reference library): on.
    pub ref_trapped_verified: bool,
    /// The lines the reference reads through the game's positions follow the review's main line
    /// (`Tree::main_line`, the primary line under the review's best-line policy): on through the
    /// game while the best move is the move played, then that position's best line. They are the
    /// trapped theme's verification line (from the position before the move), the decoy's pay-off
    /// line (after the move) and the line of the game's reply in the endgame gain. Off: the engine
    /// line of the position concerned. Recovered (newer reference library): on.
    pub ref_main_line: bool,
    /// The trapped theme's tactical sequence is anchored where the reference anchors it: at the
    /// last position along the line where the piece is still trapped (a gap of one position
    /// allowed), running back over the game's earlier plies and on along the line while each ply
    /// is critical or threat. A threatener the piece's side takes with profit on the line, while
    /// the piece is trapped, also clears it. Off: the sequence starts at the position before the
    /// move. Recovered (newer reference library): on.
    pub ref_trapped_anchor: bool,
    /// The discovered attack of the disguised-trade test follows the reference's profile: a new
    /// SEE-threatener on the line through the square the moved piece left, not counted when the
    /// target can safely take the moved piece, nor (outside check) when it can safely take the
    /// discoverer unless a bigger piece is also newly threatened. Off: any newly strong threat by
    /// an uncovered slider. Recovered (newer reference library): on.
    pub ref_discovered_profile: bool,
    /// A move that evades a mate threat gives up no piece it leaves standing, unless every other
    /// searched move gets mated (the reference's `is_mate_evasion` and
    /// `is_only_move_evading_mate`). The threat is a mate within five moves found by the null-move
    /// threat search before the move, when the best move escapes it. Recovered (newer reference
    /// library): on.
    pub ref_mate_evasion: bool,
    /// Line material in Brilliant's tests follows the reference's tactical sequences
    /// (`is_critical_or_threat`): a line runs while each ply captures, checks, answers a check,
    /// promotes, retreats a threatened piece, or leaves a piece strongly threatened. It decides the
    /// decoy's pay-off (`wins_material_board_event`), the endgame gain (`material_lost` of each
    /// reply, the reply played in the game included) and the defence by another move. Off: the
    /// material walk to the horizon. Recovered (newer reference library): on.
    pub ref_critical_sequences: bool,
    /// The tactical sequences (with `ref_critical_sequences`) follow the reference's stable
    /// sequence exactly (`StableSequenceAlgorithmTemplate`): from the anchor ply back while the
    /// current ply is critical or threat and on while it is. The first critical ply of the run
    /// counts, a quiet anchor has no sequence, and a reply's line stops at the first quiet ply from
    /// the reply on. Off: the earlier reading, one ply shorter at the start and running on from
    /// the anchor's next ply. Recovered (newer reference library): on.
    pub ref_stable_sequences: bool,
    /// Engine lines per position the reference's review reads (its analysis record type is
    /// `Depth20Multipv2`): the endgame gain looks at this many of the opponent's replies, besides
    /// the reply played in the game and the sacrifice acceptance. 0 reads every line.
    pub ref_review_lines: u32,
    /// A promotion to a knight, bishop or rook by the best move in a critical position is
    /// Brilliant (the reference's UNDERPROMOTION event, which needs its CRITICAL event and skips
    /// the material and endgame tests); a promotion is not itself a promotion threat. Recovered
    /// (newer reference library): on.
    pub ref_underpromotion: bool,
    /// A moved piece counts only when the move's own exchange loses material (`is_safe`), so a
    /// plain trade is no sacrifice at any rating.
    pub moved_net_loss: bool,
    /// Legacy (`reference_standing` off): a piece left standing does not count when the move
    /// threatens an opponent piece worth at least as much.
    pub counter_threat_excludes: bool,
    /// Legacy (`reference_standing` off): a piece left standing does not count when the move
    /// captured a piece worth at least as much.
    pub standing_trade_excludes: bool,
    /// "Had a safe square" uses the reference's safe-square rule: a move of the piece whose own
    /// exchange does not lose (an even trade is safe), over the squares it attacks. Recovered: on.
    pub reference_safe_squares: bool,
    /// Legacy (`reference_standing` off): an ignored threat counts only if the piece had a safe
    /// square. The reference has no such test.
    pub ignored_needs_safe_square: bool,
    /// Pieces left standing follow the reference's ignored-threat test (with its walk-back over
    /// earlier moves) and its indirect-sacrifice and left-standing sacrifice tests instead of the
    /// approximation above. Recovered: on.
    pub reference_standing: bool,
    /// The moved piece's tests follow the reference exactly: strong threats (SEE ≥ 200) in the
    /// mutual-threat and saved-pieces tests, and a discovered attack is a new strong threat by an
    /// uncovered slider. Recovered: on.
    pub reference_moved: bool,
    /// The left-standing sacrifice test also needs no pinned attacker.
    pub ref_pinned_attacker: bool,
    /// No overloaded attacker (`has_overloaded_attacker`).
    pub ref_overloaded: bool,
    /// The opponent keeps its safe promotion squares (`safe_promotion_squares`).
    pub ref_promotion: bool,
    /// Trapped means threatened with no safe square.
    pub ref_trapped: bool,
    /// High-rated moved piece: a non-pinned capturer and no deflection.
    pub ref_deflection: bool,
    /// Pins follow the reference's slider rules instead of the standard definition.
    pub ref_decoded_pins: bool,
    /// Trapped follows the reference's own rule instead of "threatened, no safe square".
    pub ref_decoded_trapped: bool,
    /// An ignored piece that is relatively pinned counts only if another Good-or-better move
    /// loses no material (`defensible_by_alternative`, read with the reference's tactical
    /// sequences). Recovered (newer reference library): on.
    pub ref_relative_pin_defensible: bool,
    /// A pinned attacker does not stop a sacrifice when taking the piece gets the capturer mated
    /// within five moves among the replies the review holds scored (the reference's exception in
    /// its pinned-attacker tests, for the moved piece in high-rated games and for pieces left
    /// standing). Recovered (newer reference library): on.
    pub ref_mating_capture: bool,
    /// A piece left standing is not given up when the move saves another piece from a strong
    /// threat worth at least as much; only pieces still standing where they stood count as saved
    /// (the reference's `saved_pieces` reads the mover's pieces after the move), so the moved
    /// piece never does. Off: the moved piece counts as saved too. Recovered (newer reference
    /// library): on.
    pub ref_saved_standing: bool,
    /// In the left-standing sacrifice test, the threats the move created exclude only the
    /// SEE-threateners of the sacrificed square, not every geometric attacker.
    pub ref_created_see_threats: bool,
    /// "Had a safe square" reads the reference's whole safe-square table, which also holds the
    /// square the piece stands on when no capture there wins material (it is not SEE-threatened).
    /// Off: only the squares the piece could move to count, so a piece that is safe where it
    /// stands but has nowhere safe to go counts as doomed and giving it up is no sacrifice.
    /// Recovered (the reference's table, run in its code): on.
    pub ref_safe_square_own: bool,
    /// A moved piece that was already strongly threatened is no sacrifice when the mover's king
    /// is in check: the reference's strongly-threatened set holds a king in check, at the king's
    /// value, so its "another piece worth as much was threatened too" test rejects such a move.
    /// Recovered: on.
    pub ref_threatened_king: bool,
}

/// Great detection. A Great move is a Best or Excellent move that is
/// not easy to find and is a key moment after the opponent's error (it forces mate, wins material,
/// or, in low-rated games, takes a free piece), the only good move in a critical position, or a
/// move that makes the mover winning or brings them back to equal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct GreatFindConfig {
    pub enabled: bool,
    /// High-rated game: `max(WhiteElo, BlackElo)` at least this. Not a requirement: below it
    /// Great is more generous (free captures and recaptures are not "easy", a free piece taken
    /// after the opponent's error is a key moment, recaptures and mates are not excluded).
    /// Recovered: 1000.
    pub high_rated_min: i32,
    /// Key moments need the mover's EP after the move at least this. Recovered: 0.47.
    pub key_moment_min_ep: f64,
    /// Wins-material key moment: the line gains more than this (cp). Recovered: 100.
    pub wins_material_min_gain_cp: i32,
    /// Forces-mate key moment: mate in at most this many moves, from a position where the mover's
    /// score after their own previous move was at most `forces_mate_max_previous_cp`.
    /// Recovered: 4 and 1499.
    pub forces_mate_max_moves: u32,
    pub forces_mate_max_previous_cp: i32,
    /// Critical position (the only good move): the best move's EP is at least
    /// `critical_min_best_ep`, the second line's EP is below `critical_max_alternative_ep` and
    /// loses at least `critical_min_alternative_loss`. Recovered: 0.35, 0.80, 0.10.
    pub critical_min_best_ep: f64,
    pub critical_max_alternative_ep: f64,
    pub critical_min_alternative_loss: f64,
    /// "Easy to find" proxy for the reference's position-difficulty model: a search
    /// this deep already picks the move as best. 0 turns it off (the default:
    /// on the calibration games depths 4 to 8 found nearly every Great move).
    pub easy_search_depth: u32,
    /// "Easy to find" because the piece goes to its only safe square follows the reference
    /// (`is_easy_to_find`): the move lands on the piece's only safe square. The safe-square table
    /// holds the piece's own square when it is not SEE-threatened, so only a threatened piece
    /// qualifies; pawns count and an even trade is safe. Off: a threatened piece other than a
    /// pawn whose only legal move that cannot be won back by exchange is the move.
    /// Recovered: on.
    pub ref_only_safe_square: bool,
    /// "Easy to find" (high-rated games), the free-piece key moment (lower-rated games) and the
    /// wins-material key moment's exclusion read the reference's free-piece events
    /// (`is_free_piece`): the move takes a piece the opponent cannot win back on even terms
    /// (`captures_free_piece`) or a defended piece worth more than the capturer
    /// (`captures_quasi_free_piece`), and the capture is what the move's tactical sequence wins
    /// (`is_significant_capture`) or takes the piece the opponent just left on an unsafe square
    /// (`captures_hung_piece`). Off: any capture of a piece the opponent cannot win back by
    /// exchange, other than a recapture. Recovered: on. Alone, on the calibration games, it cuts
    /// the Great mismatches from 1,689 to 1,469 (tuning games) and from 692 to 586 (holdout).
    pub ref_free_piece: bool,
    /// The key moment's recapture exclusion is the reference's `is_recapture`: an earlier capture on
    /// the same square in the move's run of captures, checks, check evasions and promotions. Off:
    /// the opponent's previous move captured on the square. Recovered: on. Alone it removes 2 wrong
    /// Greats (tuning games); the holdout games do not change.
    pub ref_recapture: bool,
    /// The obvious recapture ("easy to find" in high-rated games; no CRITICAL tag) is the
    /// reference's `OBVIOUS_RECAPTURE`: the best move takes on the square the opponent's previous
    /// move captured on and lands on a safe square (`IMMEDIATE_RECAPTURE`, `is_safe`). Off: a
    /// best-move recapture. Recovered: on. Alone: mismatches 1,689 to 1,684 (tuning) and 692 to
    /// 690 (holdout).
    pub ref_obvious_recapture: bool,
    /// The high-rated exclusions read the reference's `EQUAL_TRADE_SEQUENCE` (the move captures,
    /// the main line's next move captures, and the move's tactical sequence nets nothing): a simple
    /// recapture answers a capture that was such a trade, and taking the piece that threatened the
    /// moving piece (`removes_attacker_to_self`) is excluded when the move is such a trade. Off: a
    /// recapture after any capture, and taking an attacker when the engine line nets less than a
    /// pawn. Recovered: on. Alone: mismatches 1,689 to 1,600 (tuning) and 692 to 658 (holdout).
    pub ref_equal_trade: bool,
    /// The wins-material key moment follows the reference's `WINS_MATERIAL` event: the move's
    /// tactical sequence (`wins_material_sequence`) gains more than `wins_material_min_gain_cp`
    /// (`material_gain_in_sequence`), the piece it wins was on the board before the move, and no
    /// earlier move of the mover in that sequence had the event
    /// (`is_any_previous_move_in_sequence_wins_material`). Off: the move's engine line gains more
    /// than `wins_material_min_gain_cp`, unless the mover's previous move's line did. Recovered: on.
    /// Alone: mismatches 1,689 to 1,590 (tuning) and 692 to 675 (holdout).
    pub ref_wins_material: bool,
    /// The candidate's test of the mover's previous Great tag reads that tag without its own such
    /// test (the reference's `is_great_find_candidate_core` on the grandparent). Off: the previous
    /// move's full candidate test. Recovered: on. Alone: mismatches 1,689 to 1,675 (tuning) and
    /// 692 to 690 (holdout).
    pub ref_tag_core: bool,
    /// Great's win-chance tests (the key moment's 47% and its "not already completely winning",
    /// the forces-mate and the winning and comeback buckets, the critical position) read the
    /// reference's own rating, `elo_rating_for_expected_points`: the higher Elo, between 1000 and
    /// 2500. Off: the rating of the expected-points curve (`rating_offset`, `rating_min`,
    /// `rating_max`), as the grades. Recovered (the library's code), off by default: the
    /// reference's server feeds the library higher ratings than the games' Elo (its grades fit the
    /// curve's rating better), and on the calibration games this costs 232 Great mismatches on the
    /// tuning games and 96 on the holdout games.
    pub ref_rating: bool,
}

/// Miss-subtype detection (fallback heuristics; guards recovered).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct MissConfig {
    /// Minimum value (cp) of a piece for "free piece".
    pub free_piece_min_value_cp: i32,
    /// Minimum material gain (cp) along the best line for "tactic".
    pub tactic_min_gain_cp: i32,
    /// Opponent's previous EP loss that counts as an opportunity to punish.
    pub opportunity_min_opponent_ep_lost: f64,
    /// A missed free piece or tactic is a Miss only after the opponent's previous move lost at
    /// least this. Calibrated: 0.05. 0 turns it off.
    pub tactic_min_opponent_ep_lost: f64,
    /// "Missed brilliant": the best move is a sacrifice and its EP is at least this.
    pub brilliant_min_best_ep: f64,
    /// "Missed tactic" read from the coach's events on the best line: the best move wins
    /// material with a tactic of its own (MISSES>WINS_MATERIAL), or takes the piece the opponent
    /// just left hanging (MISSES_SAME), with no gate on the opponent's previous move. Off: the
    /// best line gains `tactic_min_gain_cp` after `tactic_min_opponent_ep_lost`.
    pub decoded_tactic: bool,
    /// "Missed free piece" read from the coach's events on the best line (FREE_PIECE under
    /// MISSES), with no gate on the opponent's previous move. Off: the best line's first capture
    /// of `free_piece_min_value_cp`, after `tactic_min_opponent_ep_lost`.
    pub decoded_free_piece: bool,
    /// "Missed opportunity": the opponent's previous move was a Mistake or worse and the best
    /// move keeps the mover at Equal or better. Off: the opponent's previous move lost
    /// `opportunity_min_opponent_ep_lost`.
    pub decoded_opportunity: bool,
    /// Guard "drops material": a loss or gain of exactly one pawn that leaves the gainer's pawn
    /// en prise to an enemy pawn (pawn tension) counts as nothing.
    pub decoded_pawn_tension: bool,
    /// Guard A as the reference decides it (4.10.36, `0x20d1cf0`): the move lets the opponent force
    /// mate (PERMITS > FORCES_MATE: the opponent's best reply mates within `great_find.
    /// forces_mate_max_moves` more of its moves, the opponent's value after its own previous move
    /// is at most `great_find.forces_mate_max_previous_cp`, as the reference's FORCES_MATE event
    /// `0x1fc8ee8` asks, and the best move does not allow the same), or it loses more by the
    /// reference's `material_lost` (as for `ref_blunder_material`, along the review's main line for
    /// the move) than the best move's tactical run wins (`material_gain_in_sequence`: the stable
    /// sequence anchored at the best move, back over the game's earlier critical plies and on along
    /// its line, never below 0). A move into a mate that does not trip it can then be a Miss, and
    /// every move can be a missed brilliant, which only guard B blocks. Calibration (2,171 games,
    /// alone): Miss precision / recall 0.819 / 0.681 -> 0.839 / 0.720, Blunder 0.795 / 0.779 ->
    /// 0.828 / 0.785, 388 labels better and 106 worse, better on all four splits. Off: the line
    /// walk of `material_horizon_plies` loses at least a pawn more than the best line gains, and a
    /// move into a forced mate is never a Miss.
    pub ref_guard_a: bool,
}

/// Engine work done for the move coach only (it never changes a classification).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct CoachConfig {
    /// Depth of the null-move threat search (MultiPV 1) on the positions before
    /// and after each move with the side to move flipped: what a move threatens,
    /// and which threat it stops. Book and forced moves are skipped. 0 turns it
    /// off.
    pub threat_search_depth: u32,
    /// Also run the threat search after the engine's best move, where the
    /// played move is not it: what the best move would have threatened.
    pub best_threat_search: bool,
    /// Leave out ideas above the player's rating (each coach tag has a
    /// minimum rating). The rating is the player's Elo from the PGN when
    /// `player_side` is known, else the rating used for expected points.
    pub rating_gates: bool,
}

impl Default for ReviewConfig {
    fn default() -> Self {
        Self {
            precision_thresholds: [0.02, 0.05, 0.10, 0.20],
            outcome_thresholds: [0.10, 0.20, 0.35, 0.65, 0.80, 0.90],
            rating_min: 1200,
            rating_max: 3000,
            rating_offset: 200,
            blunder_material_threshold_cp: 100,
            decoded_blunder_softening: false,
            ref_blunder_material: true,
            ref_blunder_permits: false,
            forgiving_material_lost_cp: 200,
            compare_material_lost: true,
            allow_tricky: false,
            brilliant: BrilliantConfig::default(),
            great_find: GreatFindConfig::default(),
            miss: MissConfig::default(),
            caps_exclude_completely_lost: false,
            caps_score_scale: 1.4,
            material_horizon_plies: 6,
            book_requires_unbroken: false,
            book_position_nodes: 50_000,
            coach: CoachConfig::default(),
        }
    }
}

impl Default for BrilliantConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_threat_cp: 200,
            pawns: false,
            ignored_threats: true,
            left_en_prise: true,
            near_best: true,
            min_ep_after: 0.47,
            endgame_min_gain_cp: 200,
            opponent_lost_ep: 0.10,
            material_margin_cp: 100,
            mate_skips_material_rule: true,
            endgame_net_gain: true,
            ref_decoy: true,
            ref_static_lure: true,
            ref_rook_for_minors: false,
            ref_pins_before: true,
            ref_game_phase: true,
            ref_trapped_counter: true,
            ref_trapped_verified: true,
            ref_main_line: true,
            ref_trapped_anchor: true,
            ref_discovered_profile: true,
            ref_mate_evasion: true,
            ref_critical_sequences: true,
            ref_stable_sequences: true,
            ref_review_lines: 2,
            ref_underpromotion: true,
            moved_net_loss: true,
            counter_threat_excludes: true,
            standing_trade_excludes: true,
            reference_safe_squares: true,
            ignored_needs_safe_square: true,
            reference_standing: true,
            reference_moved: true,
            ref_pinned_attacker: true,
            ref_overloaded: true,
            ref_promotion: true,
            ref_trapped: true,
            ref_deflection: true,
            ref_decoded_pins: true,
            ref_decoded_trapped: false,
            ref_relative_pin_defensible: true,
            ref_mating_capture: true,
            ref_saved_standing: true,
            ref_created_see_threats: true,
            ref_safe_square_own: true,
            ref_threatened_king: true,
        }
    }
}

impl Default for GreatFindConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            high_rated_min: 1000,
            key_moment_min_ep: 0.47,
            wins_material_min_gain_cp: 100,
            forces_mate_max_moves: 4,
            forces_mate_max_previous_cp: 1499,
            critical_min_best_ep: 0.35,
            critical_max_alternative_ep: 0.80,
            critical_min_alternative_loss: 0.10,
            easy_search_depth: 0,
            ref_only_safe_square: true,
            ref_free_piece: true,
            ref_recapture: true,
            ref_obvious_recapture: true,
            ref_equal_trade: true,
            ref_wins_material: true,
            ref_tag_core: true,
            ref_rating: false,
        }
    }
}

impl Default for CoachConfig {
    fn default() -> Self {
        Self {
            threat_search_depth: 10,
            best_threat_search: true,
            rating_gates: true,
        }
    }
}

impl Default for MissConfig {
    fn default() -> Self {
        Self {
            free_piece_min_value_cp: 300,
            tactic_min_gain_cp: 200,
            opportunity_min_opponent_ep_lost: 0.10,
            tactic_min_opponent_ep_lost: 0.05,
            brilliant_min_best_ep: 0.20,
            decoded_tactic: true,
            decoded_free_piece: true,
            decoded_opportunity: true,
            decoded_pawn_tension: true,
            ref_guard_a: true,
        }
    }
}
