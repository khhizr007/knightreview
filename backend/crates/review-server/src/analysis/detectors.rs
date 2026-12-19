//! Board-event detectors (fallback heuristics; see `docs/implementation-notes.md`).
//!
//! The reference engine derives Brilliant / Great Find / Miss facts from about
//! 250 tactical tags and machine-learned models that were not recovered. These
//! detectors use material changes along engine principal variations instead.
//! Their outputs feed the recovered decision tree in `review-core`.

use review_core::config::BrilliantConfig;
use shakmaty::{Chess, Color, Move, Position, Role, Square};

// Every exchange in these tests follows the reference's rules (`see::reference`): pins and checks
// that the exchange itself opens or closes count, a promotion on the square counts.
use super::see::reference as see;
use crate::board;

/// Material profile of a line from the mover's point of view (cp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineMaterial {
    /// Balance before the first move of the line.
    pub start: i32,
    /// Balance after the last inspected ply.
    pub end: i32,
    /// Lowest / highest balance after any inspected ply.
    pub min: i32,
    pub max: i32,
    /// Value captured by the first move of the line, if it is a capture.
    pub first_capture_value: Option<i32>,
    pub plies: u32,
    /// When the line ends up ahead (`end > start`): the ply (0-based) whose
    /// move wins that material. Only settled points count (a ply whose next
    /// move is not a capture, so an exchange in progress is not mistaken for
    /// a gain or a loss): it is the first settled ply from which the balance
    /// stays at or above `end`. The tactic behind the gain is at or before it.
    pub gain_ply: Option<u32>,
}

impl LineMaterial {
    pub fn net(&self) -> i32 {
        self.end - self.start
    }

    pub fn lost(&self) -> i32 {
        (self.start - self.end).max(0)
    }
}

/// Extra plies allowed past the horizon to finish an exchange or check sequence.
const QUIESCENCE_EXTENSION: u32 = 6;

/// Plays `pv` (UCI, starting with the mover's move) from `start` for
/// `horizon` plies, extended while captures, promotions or checks continue,
/// and records the material balance for `mover`.
pub fn walk_line(start: &Chess, mover: Color, pv: &[String], horizon: u32) -> LineMaterial {
    let mut pos = start.clone();
    let initial = board::balance(pos.board(), mover);
    let mut walk = LineMaterial {
        start: initial,
        end: initial,
        min: initial,
        max: initial,
        first_capture_value: None,
        plies: 0,
        gain_ply: None,
    };
    // (balance after the ply, whether the ply's move captured)
    let mut balances: Vec<(i32, bool)> = Vec::new();
    let mut last_was_forcing = false;
    for (i, text) in pv.iter().enumerate() {
        // Stop at the horizon, but only at a quiet point (not mid-exchange or in check).
        let past_horizon = i >= horizon as usize;
        if (past_horizon && !last_was_forcing) || i >= (horizon + QUIESCENCE_EXTENSION) as usize {
            break;
        }
        let Some(m) = board::parse_uci(&pos, text) else {
            break;
        };
        last_was_forcing = m.is_capture() || m.is_promotion();
        if i == 0 {
            walk.first_capture_value = m.capture().map(board::role_value);
        }
        let captures = m.is_capture();
        pos.play_unchecked(m);
        last_was_forcing = last_was_forcing || pos.is_check();
        let b = board::balance(pos.board(), mover);
        walk.end = b;
        walk.min = walk.min.min(b);
        walk.max = walk.max.max(b);
        walk.plies += 1;
        balances.push((b, captures));
    }
    if walk.end > walk.start {
        let end = walk.end;
        let settled: Vec<(usize, i32)> = (0..balances.len())
            .filter(|&k| {
                balances
                    .get(k + 1)
                    .is_none_or(|(_, next_captures)| !next_captures)
            })
            .map(|k| (k, balances[k].0))
            .collect();
        let first_kept = settled
            .iter()
            .rposition(|(_, b)| *b < end)
            .map_or(0, |last_below| last_below + 1);
        walk.gain_ply = settled.get(first_kept).map(|(k, _)| *k as u32);
    }
    walk
}

/// The position after the first `plies` moves of `pv` from `start` (the end of a walked line).
pub fn line_end(start: &Chess, pv: &[String], plies: u32) -> Chess {
    let mut pos = start.clone();
    for text in pv.iter().take(plies as usize) {
        let Some(m) = board::parse_uci(&pos, text) else {
            break;
        };
        pos.play_unchecked(m);
    }
    pos
}

/// At the end of a line a pawn of `color` can be won by exchange (SEE) and an enemy pawn attacks
/// it, so a pawn `color` just won is not settled.
pub fn leaves_pawn_tension(end: &Chess, color: Color) -> bool {
    let b = end.board();
    let enemy_pawns = b.pawns() & b.by_color(color.other());
    (b.pawns() & b.by_color(color)).into_iter().any(|sq| {
        (shakmaty::attacks::pawn_attacks(color, sq) & enemy_pawns).any()
            && see::see(b, sq, color.other()) > 0
    })
}

/// A gain of exactly one pawn that leaves pawn tension for the gainer counts as no gain.
pub fn pawn_tension_adjusted(gain: i32, end: &Chess, gainer: Color) -> i32 {
    if gain == 100 && leaves_pawn_tension(end, gainer) {
        0
    } else {
        gain
    }
}

/// The reference's `is_critical_or_threat` for one ply of a line (`before`, `m`, `after`): the move
/// captures, gives check, answers a check or promotes; or after it a piece of either side is
/// strongly threatened (SEE ≥ 200); or it is a retreat (`after_retreat`: a piece other than the
/// king, SEE-threatened where it stood, moves without capturing to a square where it is not,
/// castling aside). Tactical sequences run while their plies pass this test.
pub fn critical_or_threat(before: &Chess, m: Move, after: &Chess) -> bool {
    if m.is_capture() || m.is_promotion() || after.is_check() || before.is_check() {
        return true;
    }
    let ab = after.board();
    has_strong_threat(after)
        || (!m.is_castle()
            && m.role() != Role::King
            && m.from()
                .is_some_and(|f| !see_threateners(before.board(), f).is_empty())
            && see_threateners(ab, m.to()).is_empty())
}

/// The plies of `pv` from `start`, as (position before, move, position after), up to the first move
/// that does not parse.
pub(crate) fn line_plies(start: &Chess, pv: &[String]) -> Vec<(Chess, Move, Chess)> {
    let mut pos = start.clone();
    let mut out = Vec::new();
    for text in pv {
        let Some(m) = board::parse_uci(&pos, text) else {
            break;
        };
        let mut next = pos.clone();
        next.play_unchecked(m);
        out.push((pos, m, next.clone()));
        pos = next;
    }
    out
}

/// The reference's `hist_line_lib::material_gain` over plies: the value of the pieces `gainer`
/// captures less the value of its pieces captured, less what the other side's promotions gain. Its
/// own promotions gain nothing, and a piece promoted on the line is worth a pawn when it is
/// captured.
fn plies_material_gain<'a>(
    plies: impl IntoIterator<Item = &'a (Chess, Move, Chess)>,
    gainer: Color,
) -> i32 {
    let mut promoted = shakmaty::Bitboard::EMPTY;
    let mut gain = 0;
    for (pos, mv, _) in plies {
        let by_gainer = pos.turn() == gainer;
        if let Some(role) = mv.capture() {
            let at = board::captured_square(*mv);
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
    }
    gain
}

/// The reference's stable tactical sequence (`StableSequenceAlgorithmTemplate<is_critical_or_threat>`)
/// around item `anchor` of a line with items `0..=last_item`: item 0 is its first position
/// (critical when `first_critical`: a piece stands strongly threatened there) and item `k` the
/// position after ply `k - 1`, critical when `critical(k - 1)` holds. The sequence runs back from
/// the anchor while the current item is critical or threat, and on from it while the current item
/// is, so it ends at the first quiet item on each side (or the line's ends). Returns its first and
/// last item: the plies it counts are `first..last` (the moves into items `first + 1..=last`).
pub(crate) fn stable_sequence(
    anchor: usize,
    last_item: usize,
    first_critical: bool,
    critical: impl Fn(usize) -> bool,
) -> (usize, usize) {
    let item_critical = |t: usize| {
        if t == 0 {
            first_critical
        } else {
            critical(t - 1)
        }
    };
    let mut first = anchor;
    while first > 0 && item_critical(first) {
        first -= 1;
    }
    let mut last = anchor;
    while last < last_item && item_critical(last) {
        last += 1;
    }
    (first, last)
}

/// A piece of either side (not a king) stands strongly threatened (SEE ≥ 200) in `pos`: the
/// threat half of `is_critical_or_threat`, for a line's first position.
pub(crate) fn has_strong_threat(pos: &Chess) -> bool {
    let b = pos.board();
    (b.occupied() & !b.kings()).into_iter().any(|sq| {
        b.color_at(sq)
            .is_some_and(|c| see::see(b, sq, c.other()) >= STRONG_THREAT_CP)
    })
}

/// The reference's `material_lost` of a move, read for `gainer`: the material `gainer` gains from
/// `start` along the move's line `pv` (`loses_material_sequence`: the move, its reply, then on while
/// each ply from the reply on is critical or threat), a gain of exactly one pawn left in pawn
/// tension counting as nothing. With `stable` the sequence ends as the reference's stable sequence
/// does, at the first quiet ply from the reply on (that ply included); without it, from the ply
/// after the reply on.
pub fn sequence_material_gain(start: &Chess, gainer: Color, pv: &[String], stable: bool) -> i32 {
    let plies = line_plies(start, pv);
    let end = if stable {
        stable_sequence(
            plies.len().min(2),
            plies.len(),
            has_strong_threat(start),
            |j| {
                let (b, m, a) = &plies[j];
                critical_or_threat(b, *m, a)
            },
        )
        .1
    } else {
        plies
            .iter()
            .enumerate()
            .skip(2)
            .find(|(_, (b, m, a))| !critical_or_threat(b, *m, a))
            .map_or(plies.len(), |(k, _)| k)
    };
    let gain = plies_material_gain(&plies[..end], gainer);
    let last = plies[..end].last().map_or(start, |(_, _, a)| a);
    pawn_tension_adjusted(gain, last, gainer)
}

/// The reference's WINS_MATERIAL event for a move (`wins_material_board_event` on
/// `wins_material_sequence`): the mover gains material along the move's tactical sequence, one pawn
/// left in pawn tension counting as nothing. The sequence runs back over the game's earlier plies
/// (`earlier`, oldest first, as position before and move) and on along the move's line `pv_after`
/// (the plies after the move). With `stable` it is the reference's stable sequence anchored at the
/// move: back while each ply from the move down is critical or threat, on while each from the move
/// up is, so a quiet move has none and the first critical ply of the run counts. Without it the
/// earlier reading: material counted from the position before the run's first critical ply, and on
/// along the line while each ply is critical. Not modelled: the extension to the end of a fork or
/// skewer the move starts, and the test that the piece won was on the board before the move.
pub fn reference_wins_material(
    earlier: &[(Chess, Move)],
    before: &Chess,
    m: Move,
    pv_after: &[String],
    stable: bool,
) -> bool {
    if stable {
        return stable_sequence_gain(earlier, before, m, pv_after) >= 1;
    }
    let mover = before.turn();
    let mut after = before.clone();
    after.play_unchecked(m);
    let n = earlier.len();
    // Game plies from `first` on count (`earlier.len()` stands for the move itself).
    let position_after = |k: usize| {
        if k + 1 == n {
            before
        } else {
            &earlier[k + 1].0
        }
    };
    let mut first = n + 1;
    while first >= 2 {
        let k = first - 2;
        if critical_or_threat(&earlier[k].0, earlier[k].1, position_after(k)) {
            first -= 1;
        } else {
            break;
        }
    }
    let mut counted: Vec<(Chess, Move, Chess)> = (first..=n)
        .map(|k| {
            if k == n {
                (before.clone(), m, after.clone())
            } else {
                (
                    earlier[k].0.clone(),
                    earlier[k].1,
                    position_after(k).clone(),
                )
            }
        })
        .collect();
    counted.extend(
        line_plies(&after, pv_after)
            .into_iter()
            .take_while(|(b, mv, a)| critical_or_threat(b, *mv, a)),
    );
    let gain = plies_material_gain(&counted, mover);
    let last = counted.last().map_or(&after, |(_, _, a)| a);
    pawn_tension_adjusted(gain, last, mover) >= 1
}

/// The mover's material gain along the move's `wins_material_sequence`: the reference's stable
/// sequence anchored at the move, back over the game's earlier plies (`earlier`, oldest first) while
/// each is critical or threat and on along the move's line `pv_after` while each ply is, a gain of
/// exactly one pawn left in pawn tension counting as nothing. Negative when the run loses material.
fn stable_sequence_gain(
    earlier: &[(Chess, Move)],
    before: &Chess,
    m: Move,
    pv_after: &[String],
) -> i32 {
    let mover = before.turn();
    let mut after = before.clone();
    after.play_unchecked(m);
    let n = earlier.len();
    // Ply j: the game's plies, then the move (ply n), then its line.
    let mut tail = vec![(before.clone(), m, after.clone())];
    tail.extend(line_plies(&after, pv_after));
    let last_item = n + tail.len();
    let first_pos = earlier.first().map_or(before, |(p, _)| p);
    let (first, last) = stable_sequence(n + 1, last_item, has_strong_threat(first_pos), |j| {
        let (b, mv, a) = history_ply(earlier, before, &tail, j);
        critical_or_threat(b, mv, a)
    });
    let counted: Vec<(Chess, Move, Chess)> = (first..last)
        .map(|j| {
            let (b, mv, a) = history_ply(earlier, before, &tail, j);
            (b.clone(), mv, a.clone())
        })
        .collect();
    let gain = plies_material_gain(&counted, mover);
    let end = counted.last().map_or(&after, |(_, _, a)| a);
    pawn_tension_adjusted(gain, end, mover)
}

/// The reference's `material_gain_in_sequence` of a move (4.10.36, `0x237ce64`): what the mover gains
/// along the move's `wins_material_sequence` (as [`reference_wins_material`] with `stable` walks it),
/// never below 0. Guard A of the Miss classes reads it for the best move.
pub fn reference_material_gain_in_sequence(
    earlier: &[(Chess, Move)],
    before: &Chess,
    m: Move,
    pv_after: &[String],
) -> i32 {
    // On the calibration positions the reference's own code never returned a loss here (9 of 9
    // runs that lose material read 0).
    stable_sequence_gain(earlier, before, m, pv_after).max(0)
}

/// The reference's `material_lost` of a move (`0x237bf6c`): what the opponent gains from `before`
/// along the move's line `line` (the move first) over `loses_material_sequence`, the stable
/// sequence from the reply on ([`sequence_material_gain`]). 0 without a reply: for a node with no
/// primary continuation the reference returns a value of 0 (`cbz x0, 0x237c154`, which stores 0
/// with the value flag set), not an empty one.
pub fn reference_material_lost(before: &Chess, line: &[String]) -> i32 {
    if line.len() < 2 {
        return 0;
    }
    sequence_material_gain(before, before.turn().other(), line, true)
}

/// The reference's LOSES_MATERIAL base event (4.10.36, `compute_base_event<Tag 262>`, `0x1fc7af4`):
/// the move is not the best move, it loses at least 1 cp by [`reference_material_lost`] along its
/// line, and more than the best move loses along the best line by the same count (0 when the best
/// line has no reply, as when the best move mates). A move that ends the game has no reply and loses
/// nothing (the reference checks `is_gameover` first). It is the first part of the reference's
/// "loses material or gets mated", which keeps a Blunder a Blunder. Not modelled: the event is
/// dropped when the mover gets mated and the piece won is given up into the mate.
pub fn reference_loses_material(
    before: &Chess,
    played_line: &[String],
    best_line: &[String],
    played_is_best: bool,
) -> bool {
    if played_is_best {
        return false;
    }
    let lost = reference_material_lost(before, played_line);
    lost >= 1 && lost > reference_material_lost(before, best_line)
}

/// The material half of the reference's guard A for the Miss classes (`0x20d1cf0`): the move is not
/// the best move and loses more by [`reference_material_lost`] along its line than the best move
/// gains along its own tactical run ([`reference_material_gain_in_sequence`], the game's earlier
/// plies `earlier` included). The other half, a move that permits a forced mate (PERMITS >
/// FORCES_MATE), is the caller's.
pub fn reference_drops_material(
    earlier: &[(Chess, Move)],
    before: &Chess,
    played_line: &[String],
    best_line: &[String],
    played_is_best: bool,
) -> bool {
    if played_is_best {
        return false;
    }
    let lost = reference_material_lost(before, played_line);
    let gain = best_line
        .first()
        .and_then(|u| board::parse_uci(before, u))
        .map_or(0, |bm| {
            reference_material_gain_in_sequence(earlier, before, bm, &best_line[1..])
        });
    lost > gain
}

/// How a move gives a piece up (the reference's base tags).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SacrificeKind {
    /// The moved piece goes where it can be won (`DIRECT_SACRIFICE_*`, `is_sacrifice`).
    Moved,
    /// A threatened piece is left where it stands (`IGNORES_THREAT`).
    IgnoredThreat,
    /// The move leaves another piece newly en prise (`INDIRECT_SACRIFICE`), such as a piece
    /// left behind by castling or uncovered by the moved piece.
    LeftEnPrise,
    /// The moved piece deflects an overloaded attacker, or lures a defender away (static lure),
    /// and the move pays off (`DECOY`).
    Decoy,
    /// The move concludes a rook (or rook and pawn) for two minor pieces
    /// (`ROOK_FOR_MINORS_GOOD`, `ROOK_PAWN_FOR_MINORS`); the piece is the minor it takes.
    Trade,
}

/// A piece the mover gives up with a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sacrifice {
    pub square: Square,
    pub role: Role,
    /// Material the opponent wins by capturing it (static exchange, cp).
    pub see_gain: i32,
    pub kind: SacrificeKind,
}

/// The sacrifice behind a Brilliant move (functional spec §5.5). The most valuable piece given up
/// is returned.
///
/// A piece is given up when the opponent wins at least `min_threat_cp` by capturing it (static
/// exchange). Pawns count only with `pawns` (moved pawns; a pawn left standing never does).
/// - **Moved piece:** it was not doomed: it was safe where it stood or had a safe square to go to
///   (`ref_safe_square_own`; without it only the squares it could go to count). If it was already
///   threatened, no other piece of at least its value (the mover's, its king in check included
///   with `ref_threatened_king`, or the opponent's) was threatened, and the move does not save more
///   than one other piece worth as much.
/// - **Ignored threat** (`ignored_threats`): a piece threatened before the move, which had a safe
///   square to go to, is still threatened after it, and the mover's previous move did not already
///   ignore it (`ignored_before`).
/// - **Left en prise** (`left_en_prise`): a piece threatened after the move and not before.
///
/// The last two need a move that neither gives check, nor answers one, nor promotes, and a piece
/// that is not pinned to its king. In high-rated games (`high_rated`) the piece must also be worth
/// more than what the move captured plus the most valuable piece it newly attacks by discovery
/// (no disguised trade); for newer players there is no such test. Castling and promotions never
/// sacrifice the moved piece.
pub fn sacrifice(
    before: &Chess,
    m: Move,
    cfg: &BrilliantConfig,
    high_rated: bool,
    ignored_before: Option<Square>,
    history: &[EarlierOwnMove],
    alt_defends: bool,
) -> Option<Sacrifice> {
    sacrifice_in_context(
        before,
        m,
        cfg,
        high_rated,
        ignored_before,
        history,
        &LineFacts {
            alt_defends,
            ..LineFacts::default()
        },
    )
}

/// What the engine lines of the position before a move say, for the reference's tests of the pieces
/// the move leaves standing.
#[derive(Debug, Clone, Copy, Default)]
pub struct LineFacts<'a> {
    /// Another Good-or-better move loses no material (`defensible_by_alternative`).
    pub alt_defends: bool,
    /// The move evades a mate threat that another move evades too (`is_mate_evasion` without
    /// `is_only_move_evading_mate`): no piece left standing is given up.
    pub mate_evasion: bool,
    /// The review's main line from the position before the move (its first move is the best move
    /// or, while that is the move played, the game's moves), for the trapped theme's verification.
    /// `None` skips the verification.
    pub main_line: Option<&'a [String]>,
    /// The game's plies before the move, oldest first (position before and move): the trapped
    /// theme's tactical sequence can start among them.
    pub earlier: &'a [(Chess, Move)],
    /// The moves graded Best or Excellent in the position before the move (`excellent_moves`).
    pub excellent: &'a [Move],
    /// Squares of the mover's pieces whose capture, among the replies the review holds scored,
    /// gets the capturer mated within five moves (the reference's exception to its pinned
    /// attacker tests).
    pub mating_captures: shakmaty::Bitboard,
}

/// [`sacrifice`], with what the engine lines say about the pieces left standing (`facts`).
pub fn sacrifice_in_context(
    before: &Chess,
    m: Move,
    cfg: &BrilliantConfig,
    high_rated: bool,
    ignored_before: Option<Square>,
    history: &[EarlierOwnMove],
    facts: &LineFacts<'_>,
) -> Option<Sacrifice> {
    let mate_evasion = facts.mate_evasion;
    let mover = before.turn();
    let opponent = mover.other();
    let mut after = before.clone();
    after.play_unchecked(m);
    if after.legal_moves().is_empty() {
        return None;
    }
    let captured = m.capture().map_or(0, see::value);
    let discovered = if cfg.reference_moved && cfg.ref_discovered_profile {
        decoded_discovered_attack_value(before, &after, m)
    } else if cfg.reference_moved {
        reference_discovered_attack_value(before, &after, m)
    } else {
        discovered_attack_value(before, &after, m)
    };
    // A disguised trade: the piece is worth no more than what the move wins at once.
    let worth_giving = |role: Role| !high_rated || captured + discovered < see::value(role);
    let threatened_before =
        |sq: Square| see::see(before.board(), sq, opponent) >= cfg.min_threat_cp;
    let threat_after = |sq: Square| see::capture_gain(&after, sq);
    let given_up = |sq: Square, role: Role, kind: SacrificeKind| {
        let gain = threat_after(sq);
        (gain >= cfg.min_threat_cp).then_some(Sacrifice {
            square: sq,
            role,
            see_gain: gain,
            kind,
        })
    };
    let mut found: Vec<Sacrifice> = Vec::new();

    // The moved piece.
    if let Some(from) = m.from().filter(|_| !m.is_castle() && !m.is_promotion()) {
        let role = m.role();
        let moved = (role != Role::King && (role != Role::Pawn || cfg.pawns))
            .then(|| given_up(m.to(), role, SacrificeKind::Moved))
            .flatten()
            .filter(|s| {
                // `is_safe(n)`: the move's own exchange must lose material, so a trade is none.
                (!cfg.moved_net_loss || s.see_gain > captured)
                    && if cfg.reference_safe_squares {
                        if cfg.ref_safe_square_own {
                            !reference_safe_squares(before, from).is_empty()
                        } else {
                            has_reference_safe_square(before, from)
                        }
                    } else {
                        !safe_squares(before, from).is_empty()
                    }
                    && (!threatened_before(from)
                        || !mutual_or_bigger_threat(
                            before,
                            from,
                            role,
                            if cfg.reference_moved {
                                STRONG_THREAT_CP
                            } else {
                                1
                            },
                            cfg.ref_threatened_king,
                        ))
                    && if cfg.reference_moved {
                        reference_saved_pieces(before, &after, from, s.see_gain) <= 1
                    } else {
                        saved_pieces(before, &after, from, s.see_gain) <= 1
                    }
                    && worth_giving(role)
                    // High-rated only: a capturer that is not relatively pinned exists (or taking
                    // the piece gets the capturer mated within five), and the move is no
                    // deflection.
                    && (!high_rated
                        || !cfg.ref_deflection
                        || ((cfg.ref_mating_capture && facts.mating_captures.contains(m.to())
                            || !(see_threateners(after.board(), m.to())
                                & !pinned_attackers(
                                    after.board(),
                                    m.to(),
                                    true,
                                    cfg.ref_decoded_pins,
                                ))
                            .is_empty())
                            && !has_overloaded_attacker(after.board(), m.to(), captured)))
            });
        found.extend(moved);
    }

    // Pieces the move leaves standing.
    let quiet_context =
        !after.is_check() && !before.is_check() && !m.is_promotion() && !mate_evasion;
    if quiet_context && cfg.reference_standing {
        let ab = after.board();
        let standing = |sq: Square, kind: SacrificeKind| {
            ab.role_at(sq).map(|role| Sacrifice {
                square: sq,
                role,
                see_gain: see::see(ab, sq, opponent).max(0),
                kind,
            })
        };
        if cfg.ignored_threats {
            found.extend(
                reference_ignored_threat(before, &after, m, history, cfg, facts)
                    .and_then(|sq| standing(sq, SacrificeKind::IgnoredThreat)),
            );
        }
        if cfg.left_en_prise {
            found.extend(
                reference_indirect_sacrifice(before, &after, m, cfg, facts)
                    .and_then(|sq| standing(sq, SacrificeKind::LeftEnPrise)),
            );
        }
    } else if quiet_context && (cfg.ignored_threats || cfg.left_en_prise) {
        let moved_to = (!m.is_castle()).then(|| m.to());
        for sq in after.board().by_color(mover) {
            let Some(role) = after.board().role_at(sq) else {
                continue;
            };
            if Some(sq) == moved_to || matches!(role, Role::King | Role::Pawn) {
                continue;
            }
            // Castling moves the rook and king; any other piece stands where it stood.
            let stood = before.board().piece_at(sq) == after.board().piece_at(sq);
            let kind = if stood && threatened_before(sq) {
                // Ignoring a threat gives the piece up only if it could have been saved.
                if !cfg.ignored_threats
                    || ignored_before == Some(sq)
                    || (cfg.ignored_needs_safe_square && safe_squares(before, sq).is_empty())
                {
                    continue;
                }
                SacrificeKind::IgnoredThreat
            } else if cfg.left_en_prise {
                SacrificeKind::LeftEnPrise
            } else {
                continue;
            };
            let pinned = crate::coach::facts::is_absolutely_pinned(after.board(), sq);
            // The move hits back at a piece worth as much: an exchange of threats, not a sacrifice.
            let counter = cfg.counter_threat_excludes && counter_threat(&after, see::value(role));
            // Leaving a piece for one at least as big that the move just took is a trade.
            let trade = cfg.standing_trade_excludes && captured >= see::value(role);
            found.extend(
                given_up(sq, role, kind)
                    .filter(|_| !pinned && !counter && !trade && worth_giving(role)),
            );
        }
    }
    found.into_iter().max_by_key(|s| see::value(s.role))
}

/// For a moved piece that was already threatened: another piece of at least its value (the
/// mover's or the opponent's) was threatened too, so moving it is no sacrifice. With `king`, the
/// mover's king counts when it is in check (the reference's strongly-threatened set holds it, at
/// the king's value), so a threatened piece moved to answer a check is no sacrifice.
fn mutual_or_bigger_threat(
    before: &Chess,
    from: Square,
    role: Role,
    min_threat: i32,
    king: bool,
) -> bool {
    let mover = before.turn();
    let opponent = mover.other();
    let board = before.board();
    let value = see::value(role);
    let threatened = |sq: Square, by: Color| {
        board.role_at(sq).is_some_and(|r| {
            (r != Role::King || (king && by == opponent)) && see::value(r) >= value
        }) && see::see(board, sq, by) >= min_threat
    };
    board
        .by_color(mover)
        .without(from)
        .into_iter()
        .any(|sq| threatened(sq, opponent))
        || board
            .by_color(opponent)
            .into_iter()
            .any(|sq| threatened(sq, mover))
}

/// After the move, the mover (now not to move in `after`) threatens to win an opponent piece (not
/// the king) worth at least `value` by exchange.
fn counter_threat(after: &Chess, value: i32) -> bool {
    let mover = after.turn().other();
    let board = after.board();
    board.by_color(mover.other()).into_iter().any(|sq| {
        board
            .role_at(sq)
            .is_some_and(|r| r != Role::King && see::value(r) >= value)
            && see::see(board, sq, mover) > 0
    })
}

/// Other pieces of the mover that the move saves: threatened by at least `loss` before it and
/// no longer threatened after it (`saved_pieces`).
fn saved_pieces(before: &Chess, after: &Chess, from: Square, loss: i32) -> usize {
    let mover = before.turn();
    let opponent = mover.other();
    before
        .board()
        .by_color(mover)
        .without(from)
        .into_iter()
        .filter(|&sq| {
            see::see(before.board(), sq, opponent) >= loss
                && after.board().piece_at(sq) == before.board().piece_at(sq)
                && see::capture_gain(after, sq) <= 0
        })
        .count()
}

/// The most valuable opponent piece (not the king) that one of the mover's other pieces attacks
/// after the move and did not attack before it: the move uncovered the attack.
fn discovered_attack_value(before: &Chess, after: &Chess, m: Move) -> i32 {
    let mover = before.turn();
    let theirs = after.board().by_color(mover.other());
    after
        .board()
        .by_color(mover)
        .without(m.to())
        .into_iter()
        .filter(|&sq| before.board().piece_at(sq) == after.board().piece_at(sq))
        .flat_map(|sq| {
            let newly = after.board().attacks_from(sq) & !before.board().attacks_from(sq) & theirs;
            newly.into_iter().collect::<Vec<_>>()
        })
        .filter_map(|target| after.board().role_at(target).filter(|r| *r != Role::King))
        .map(see::value)
        .max()
        .unwrap_or(0)
}

/// Legal destinations of the piece on `from` where the opponent cannot win it
/// by exchange.
fn safe_squares(before: &Chess, from: Square) -> Vec<Square> {
    before
        .legal_moves()
        .iter()
        .filter(|mv| mv.from() == Some(from))
        .filter(|mv| {
            let mut p = before.clone();
            p.play_unchecked(**mv);
            see::capture_gain(&p, mv.to()) <= 0
        })
        .map(|mv| mv.to())
        .collect()
}

/// The reference's safe-square set is non-empty. It is built from the
/// piece's attacked squares, not its legal moves: a destination not held by its own side, along the
/// pin line if the piece is pinned to its king, whose own exchange does not lose (SEE ≥ 0). Check is
/// ignored, and an even trade counts as safe, unlike [`safe_squares`]. Pawns and kings never reach
/// this test.
fn has_reference_safe_square(before: &Chess, from: Square) -> bool {
    let board = before.board();
    let Some(piece) = board.piece_at(from) else {
        return false;
    };
    let mover = piece.color;
    let opponent = mover.other();
    let pinned = crate::coach::facts::is_absolutely_pinned(board, from);
    let king = board.king_of(mover);
    let targets = board.attacks_from(from) & !board.by_color(mover);
    targets.into_iter().any(|to| {
        if pinned && !king.is_some_and(|k| shakmaty::attacks::aligned(from, to, k)) {
            return false;
        }
        let captured = board.role_at(to).map_or(0, see::value);
        let mut b = board.clone();
        b.discard_piece_at(from);
        b.set_piece_at(to, piece);
        // What the opponent then wins by capturing on `to` (never negative: it need not capture).
        let lost = see::see_after(&b, to, opponent, Some(from)).max(0);
        captured - lost >= 0
    })
}

/// The reference's safe squares of the piece on `from` (`Piece::safe_squares`, the table
/// `collect_eval_terms` fills). A destination is safe when the move's own exchange does not lose
/// (SEE ≥ 0, so an even trade is safe). The destinations are the squares the piece attacks that
/// its side does not hold, only along the pin line when it is pinned to its king; a pawn has its
/// captures (en passant included) and its single push instead, and a king the squares the other
/// side does not attack. Check is ignored. The square the piece stands on is safe when no capture
/// there wins material (it is not SEE-threatened), so a piece that is safe where it stands always
/// has a safe square. The reference's `is_safe` (the move lands safely) is membership in this set.
pub(crate) fn reference_safe_squares(pos: &Chess, from: Square) -> shakmaty::Bitboard {
    let board = pos.board();
    let Some(piece) = board.piece_at(from) else {
        return shakmaty::Bitboard::EMPTY;
    };
    let opponent = piece.color.other();
    let pinned = crate::coach::facts::is_absolutely_pinned(board, from);
    let king = board.king_of(piece.color);
    let ep = pos.ep_square(shakmaty::EnPassantMode::Always).filter(|ep| {
        piece.role == Role::Pawn
            && pos.turn() == piece.color
            && shakmaty::attacks::pawn_attacks(piece.color, from).contains(*ep)
    });
    let mut safe = shakmaty::Bitboard::EMPTY;
    let destinations = pseudo_destinations(board, from)
        | ep.map_or(shakmaty::Bitboard::EMPTY, shakmaty::Bitboard::from_square);
    for to in destinations {
        if pinned && !king.is_some_and(|k| shakmaty::attacks::aligned(from, to, k)) {
            continue;
        }
        let mut b = board.clone();
        b.discard_piece_at(from);
        let captured = if Some(to) == ep {
            // The pawn taken en passant stands beside `to`, on the rank the capturer left.
            let taken = Square::from_coords(to.file(), from.rank());
            b.discard_piece_at(taken);
            see::value(Role::Pawn)
        } else {
            board.role_at(to).map_or(0, see::value)
        };
        if piece.role == Role::King {
            // A king may not go where the other side attacks (its king included).
            b.set_piece_at(to, piece);
            if (b.attacks_to(to, opponent, b.occupied()) & b.by_color(opponent)).is_empty() {
                safe.add(to);
            }
            continue;
        }
        b.set_piece_at(to, piece);
        if captured - see::see_after(&b, to, opponent, Some(from)).max(0) >= 0 {
            safe.add(to);
        }
    }
    if see_threateners(board, from).is_empty() {
        safe.add(from);
    }
    safe
}

/// A move the same side played earlier, nearest first (for the ignored-threat walk-back): the board
/// after it and the threatened piece it ignored, if any.
#[derive(Debug, Clone)]
pub struct EarlierOwnMove {
    pub board_after: shakmaty::Board,
    pub ignored: Option<Square>,
}

/// The reference's SEE thresholds: a capture that wins at least this much
/// SEE-threatens the piece, and at least [`STRONG_THREAT_CP`] strongly threatens it.
pub(crate) const THREAT_CP: i32 = 100;
pub(crate) const STRONG_THREAT_CP: i32 = 200;

/// The square of the piece the move moved (the rook when castling).
fn moved_square(before: &Chess, m: Move) -> Square {
    if m.is_castle() {
        let king = m.from().unwrap_or(m.to());
        let rook = m.to();
        let back = king.rank();
        let file = if rook.file() > king.file() {
            shakmaty::File::F
        } else {
            shakmaty::File::D
        };
        let _ = before;
        Square::from_coords(file, back)
    } else {
        m.to()
    }
}

/// The squares in `squares` holding the most valuable pieces (all of them, on a tie).
fn most_valuable(board: &shakmaty::Board, squares: impl Iterator<Item = Square>) -> Vec<Square> {
    let with_value: Vec<(Square, i32)> = squares
        .filter_map(|sq| board.role_at(sq).map(|r| (sq, see::value(r))))
        .collect();
    let Some(top) = with_value.iter().map(|(_, v)| *v).max() else {
        return Vec::new();
    };
    with_value
        .into_iter()
        .filter(|(_, v)| *v == top)
        .map(|(sq, _)| sq)
        .collect()
}

/// The reference's ignored-threat test: the single most valuable piece of the mover
/// strongly threatened both before and after the move, not already ignored by an earlier move of the
/// same side while it stayed threatened, and given up (`sacrifice_of_not_moved`). The caller has
/// excluded checks, check evasions and promotions. `book_search` relies on its first condition
/// (no such piece, no ignored threat, whatever the engine lines).
pub fn reference_ignored_threat(
    before: &Chess,
    after: &Chess,
    m: Move,
    history: &[EarlierOwnMove],
    cfg: &BrilliantConfig,
    facts: &LineFacts<'_>,
) -> Option<Square> {
    let mover = before.turn();
    let opponent = mover.other();
    let candidates = after.board().by_color(mover).into_iter().filter(|&sq| {
        after.board().role_at(sq).is_some_and(|r| r != Role::King)
            && before.board().piece_at(sq) == after.board().piece_at(sq)
            && see::see(before.board(), sq, opponent) >= STRONG_THREAT_CP
            && see::see(after.board(), sq, opponent) >= STRONG_THREAT_CP
    });
    let top = most_valuable(after.board(), candidates);
    let [sq] = top[..] else {
        return None;
    };
    for earlier in history {
        if earlier.board_after.piece_at(sq) != after.board().piece_at(sq)
            || see::see(&earlier.board_after, sq, opponent) < THREAT_CP
        {
            break;
        }
        if earlier.ignored == Some(sq) {
            return None;
        }
    }
    sacrifice_of_not_moved(before, after, m, sq, true, cfg, facts).then_some(sq)
}

/// The reference's indirect-sacrifice test: of the mover's pieces strongly threatened after the
/// move and not threatened before it, the most valuable one that is given up
/// (`sacrifice_of_not_moved`). Of `facts` it reads only the mating captures.
pub fn reference_indirect_sacrifice(
    before: &Chess,
    after: &Chess,
    m: Move,
    cfg: &BrilliantConfig,
    facts: &LineFacts<'_>,
) -> Option<Square> {
    let mover = before.turn();
    let opponent = mover.other();
    let candidates = after.board().by_color(mover).into_iter().filter(|&sq| {
        after.board().role_at(sq).is_some_and(|r| r != Role::King)
            && see::see(after.board(), sq, opponent) >= STRONG_THREAT_CP
            && !(before.board().piece_at(sq) == after.board().piece_at(sq)
                && see::see(before.board(), sq, opponent) >= THREAT_CP)
    });
    let facts = LineFacts {
        mating_captures: facts.mating_captures,
        ..LineFacts::default()
    };
    most_valuable(after.board(), candidates)
        .into_iter()
        .find(|&sq| sacrifice_of_not_moved(before, after, m, sq, false, cfg, &facts))
}

/// The reference's test that a piece left standing (not the moved one) is given up. Parts not
/// modelled: the verification of the pins its pinned-attacker test reads (a static pin stands
/// for a verified one) and the overloaded attacker's full profile.
fn sacrifice_of_not_moved(
    before: &Chess,
    after: &Chess,
    m: Move,
    sq: Square,
    from_ignored: bool,
    cfg: &BrilliantConfig,
    facts: &LineFacts<'_>,
) -> bool {
    let alt_defends = facts.alt_defends;
    let mover = before.turn();
    let opponent = mover.other();
    let ab = after.board();
    let moved_to = moved_square(before, m);
    if sq == moved_to {
        return false;
    }
    let Some(role) = ab.role_at(sq) else {
        return false;
    };
    let value = see::value(role);
    let cap_val = m.capture().map_or(0, see::value);
    let occupied = ab.occupied();
    let attackers_of_sq = if cfg.ref_created_see_threats {
        see_threateners(ab, sq)
    } else {
        ab.attacks_to(sq, opponent, occupied) & ab.by_color(opponent)
    };
    // The most valuable opponent piece the move newly strongly threatens, other than the king and
    // the pieces attacking `sq`, and what taking it wins.
    let created = ab.by_color(opponent).into_iter().filter(|&s| {
        !attackers_of_sq.contains(s)
            && ab.role_at(s).is_some_and(|r| r != Role::King)
            && see::see(ab, s, mover) >= STRONG_THREAT_CP
            && !(before.board().piece_at(s) == ab.piece_at(s)
                && see::see(before.board(), s, mover) >= STRONG_THREAT_CP)
    });
    let v1 = most_valuable(ab, created)
        .first()
        .map_or(0, |&s| see::see(ab, s, mover).max(0));
    let v_sq = see::see(ab, sq, opponent).max(0);
    // Saved pieces: the move took a piece out of a strong threat worth at least as much. With
    // `ref_saved_standing` only pieces still standing where they stood count (the reference's
    // `saved_pieces` reads the position after the move), so the moved piece is no saved piece.
    let saved = before.board().by_color(mover).into_iter().any(|s| {
        let threat = see::see(before.board(), s, opponent);
        let standing = ab.piece_at(s) == before.board().piece_at(s);
        threat >= STRONG_THREAT_CP
            && threat >= v_sq
            && (standing || !cfg.ref_saved_standing)
            && !(standing && see::see(ab, s, opponent) >= STRONG_THREAT_CP)
    });
    if saved {
        return false;
    }
    if from_ignored {
        // The reference reads the piece as it stood before the move (`PieceView` on the parent):
        // a piece the move unpins, a king stepping out of the pin line, still counts as pinned.
        let (pos, pb) = if cfg.ref_pins_before {
            (before, before.board())
        } else {
            (after, ab)
        };
        let trapped = if cfg.ref_decoded_trapped {
            decoded_trapped(pb, sq)
        } else if cfg.ref_trapped {
            is_trapped_piece(pos, sq, cfg.ref_trapped_counter)
                && (!cfg.ref_trapped_verified
                    || facts.main_line.is_none_or(|line| {
                        let earlier = if cfg.ref_trapped_anchor {
                            facts.earlier
                        } else {
                            &[]
                        };
                        trapped_theme_holds(
                            earlier,
                            before,
                            sq,
                            line,
                            facts.excellent,
                            cfg.ref_trapped_anchor.then_some(cfg.ref_trapped_counter),
                        )
                    }))
        } else {
            !has_reference_safe_square(pos, sq)
        };
        if trapped || crate::coach::facts::is_absolutely_pinned(pb, sq) {
            return false;
        }
        // A relatively pinned piece counts only if another move could have defended it.
        if cfg.ref_relative_pin_defensible && decoded_pin(pb, sq, opponent, None).0 && !alt_defends
        {
            return false;
        }
    }
    let moved_from = if m.is_castle() {
        // The rook stood on the castling square's corner.
        m.to()
    } else {
        m.from().unwrap_or(m.to())
    };
    let moved_value = ab.role_at(moved_to).map_or(0, see::value);
    if see::see(before.board(), moved_from, opponent) >= STRONG_THREAT_CP && value <= moved_value {
        return false;
    }
    if see::see(ab, moved_to, opponent) >= STRONG_THREAT_CP && value < moved_value {
        return false;
    }
    if v_sq <= cap_val + v1 {
        return false;
    }
    // The piece's attacker is pinned, or busy guarding something else. A pinned attacker does not
    // count when taking the piece gets the capturer mated within five.
    if cfg.ref_pinned_attacker
        && !pinned_attackers(ab, sq, false, cfg.ref_decoded_pins).is_empty()
        && !(cfg.ref_mating_capture && facts.mating_captures.contains(sq))
    {
        return false;
    }
    if cfg.ref_overloaded && has_overloaded_attacker(ab, sq, cap_val) {
        return false;
    }
    // The move took away a square where the opponent could promote safely.
    if cfg.ref_promotion
        && !(safe_promotion_squares(before.board(), opponent)
            & !safe_promotion_squares(ab, opponent))
        .is_empty()
    {
        return false;
    }
    // The moved piece's own threats: hitting something at least as valuable is a counter-attack,
    // unless that piece is the one attacking `sq`.
    let targets = (ab.attacks_from(moved_to) & ab.by_color(opponent))
        .into_iter()
        .filter(|&s| {
            ab.role_at(s).is_some_and(|r| r != Role::King) && see::see(ab, s, mover) >= THREAT_CP
        });
    let Some(&target) = most_valuable(ab, targets).first() else {
        return true;
    };
    let target_value = ab.role_at(target).map_or(0, see::value);
    target_value < value || ab.attacks_from(target).contains(sq)
}

/// The value of the greatest discovered attack: the most valuable opponent
/// piece (not the king) that one of the mover's sliders, uncovered by the move, now strongly
/// threatens (SEE ≥ 200) and did not before.
fn reference_discovered_attack_value(before: &Chess, after: &Chess, m: Move) -> i32 {
    let mover = before.turn();
    let ab = after.board();
    let bb = before.board();
    let moved_to = moved_square(before, m);
    let sliders = ab.by_color(mover) & (ab.bishops() | ab.rooks() | ab.queens());
    let mut best = 0;
    for from in sliders {
        if from == moved_to || bb.piece_at(from) != ab.piece_at(from) {
            continue;
        }
        let newly = ab.attacks_from(from) & !bb.attacks_from(from) & ab.by_color(mover.other());
        for target in newly {
            let Some(role) = ab.role_at(target).filter(|r| *r != Role::King) else {
                continue;
            };
            let strong_now = see::see(ab, target, mover) >= STRONG_THREAT_CP;
            let strong_before = bb.piece_at(target) == ab.piece_at(target)
                && see::see(bb, target, mover) >= STRONG_THREAT_CP;
            if strong_now && !strong_before {
                best = best.max(see::value(role));
            }
        }
    }
    best
}

/// The reference's greatest discovered attack (`piece_value_of_greatest_discovered_attack`, from
/// `discovered_attack_profile(n, strong)`): the value of the most valuable opponent piece (not the
/// king) the move newly strongly threatens through a discovery. A discoverer is a new SEE-threatener
/// of the target, other than the moved piece, on the line through the square the moved piece left,
/// with that square between the two. The target does not count when it can safely take the moved
/// piece (the moved piece stands on one of its safe squares). A discoverer the target can safely
/// take counts only after a discovered check, or when taking it would not check the mover's king
/// and the discoverer is worth less than the most valuable other piece the move newly strongly
/// threatens. Castling discovers nothing.
fn decoded_discovered_attack_value(before: &Chess, after: &Chess, m: Move) -> i32 {
    let (Some(from), false) = (m.from(), m.is_castle()) else {
        return 0;
    };
    let to = m.to();
    let mover = before.turn();
    let (bb, ab) = (before.board(), after.board());
    let opponent_king = ab.king_of(mover.other());
    let mover_king = ab.king_of(mover);
    // The opponent's pieces the move newly strongly threatens.
    let created: Vec<(Square, i32)> = ab
        .by_color(mover.other())
        .into_iter()
        .filter(|&s| {
            Some(s) != opponent_king
                && see::see(ab, s, mover) >= STRONG_THREAT_CP
                && !(bb.piece_at(s) == ab.piece_at(s) && see::see(bb, s, mover) >= STRONG_THREAT_CP)
        })
        .filter_map(|s| ab.role_at(s).map(|r| (s, see::value(r))))
        .collect();
    let mut best = 0;
    for &(t, value) in &created {
        if value <= best {
            continue;
        }
        let line = shakmaty::attacks::ray(t, from);
        let discoverers = see_threateners(ab, t)
            & !see_threateners(bb, t)
            & line
            & !shakmaty::Bitboard::from_square(to);
        if discoverers.is_empty() {
            continue;
        }
        let safe = reference_safe_squares(after, t);
        if safe.contains(to) {
            continue;
        }
        let other = created
            .iter()
            .filter(|(s, _)| *s != t)
            .map(|(_, v)| *v)
            .max()
            .unwrap_or(0);
        let Some(target) = ab.piece_at(t) else {
            continue;
        };
        let counts = discoverers.into_iter().any(|d| {
            if !shakmaty::attacks::between(t, d).contains(from) {
                return false;
            }
            if !safe.contains(d) || after.is_check() {
                return true;
            }
            let checks = mover_king
                .is_some_and(|k| shakmaty::attacks::attacks(d, target, ab.occupied()).contains(k));
            let worth = ab.role_at(d).map_or(0, see::value);
            !checks && worth < other
        });
        if counts {
            best = value;
        }
    }
    best
}

/// The reference's saved-pieces count for the moved piece: the mover's pieces other than
/// the moved one that were strongly threatened before the move by at least `loss`, and no longer
/// are.
fn reference_saved_pieces(before: &Chess, after: &Chess, from: Square, loss: i32) -> usize {
    let opponent = before.turn().other();
    let (bb, ab) = (before.board(), after.board());
    bb.by_color(before.turn())
        .without(from)
        .into_iter()
        .filter(|&s| {
            let threat = see::see(bb, s, opponent);
            threat >= STRONG_THREAT_CP
                && threat >= loss
                && !(ab.piece_at(s) == bb.piece_at(s)
                    && see::see(ab, s, opponent) >= STRONG_THREAT_CP)
        })
        .count()
}

/// SEE of the move `from`→`to` (the reference's `see_gain` / `see_greater_equal`): what the moving
/// piece captures there, minus what the other side then wins by exchange on `to`.
fn move_see(board: &shakmaty::Board, from: Square, to: Square) -> i32 {
    let Some(mover) = board.piece_at(from) else {
        return 0;
    };
    let captured = board.role_at(to).map_or(0, see::value);
    let mut b = board.clone();
    b.discard_piece_at(from);
    b.set_piece_at(to, mover);
    captured - see::see_after(&b, to, mover.color.other(), Some(from)).max(0)
}

/// The slider on `p` and the piece on `a` stand on one of the slider's lines with nothing between.
fn slider_line_to(board: &shakmaty::Board, p: Square, a: Square) -> bool {
    use shakmaty::attacks;
    if attacks::ray(p, a).is_empty() || !(attacks::between(p, a) & board.occupied()).is_empty() {
        return false;
    }
    let orthogonal = p.file() == a.file() || p.rank() == a.rank();
    match board.role_at(p) {
        Some(Role::Queen) => true,
        Some(Role::Rook) => orthogonal,
        Some(Role::Bishop) => !orthogonal,
        _ => false,
    }
}

/// The first piece behind `a` on the line from `p` through `a`.
fn first_behind(board: &shakmaty::Board, p: Square, a: Square) -> Option<Square> {
    use shakmaty::attacks;
    let occupied = board.occupied();
    (attacks::ray(p, a) & occupied).into_iter().find(|&b| {
        b != a
            && attacks::between(p, b).contains(a)
            && (attacks::between(a, b) & occupied).is_empty()
    })
}

/// Pseudo-legal destinations of the piece on `a` (its attacks on squares not held by its side, plus
/// pawn pushes).
fn pseudo_destinations(board: &shakmaty::Board, a: Square) -> shakmaty::Bitboard {
    let Some(piece) = board.piece_at(a) else {
        return shakmaty::Bitboard::EMPTY;
    };
    let own = board.by_color(piece.color);
    if piece.role == Role::Pawn {
        let theirs = board.by_color(piece.color.other());
        let mut out = shakmaty::attacks::pawn_attacks(piece.color, a) & theirs;
        let step = if piece.color == Color::White { 8 } else { -8 };
        if let Some(push) = a.offset(step).filter(|p| !board.occupied().contains(*p)) {
            out.add(push);
        }
        out
    } else {
        board.attacks_from(a) & !own
    }
}

/// Whether the piece on `a` is pinned by a slider of colour `by` other than the one on `exclude`
/// (the reference's rule for sliders):
/// - **absolute**: `a` is the only piece between the slider and its own king;
/// - **relative**: the first piece behind `a` is of the same side, not a pawn and not the
///   king; with `a` removed the slider's capture there wins at least 100 (SEE); `a` cannot capture
///   the slider losing at most 100; `a` has a pseudo-legal move off the line; and `a` is worth no
///   more than the piece behind it.
///
/// Returns (relative, absolute).
fn decoded_pin(
    board: &shakmaty::Board,
    a: Square,
    by: Color,
    exclude: Option<Square>,
) -> (bool, bool) {
    use shakmaty::attacks;
    let (mut relative, mut absolute) = (false, false);
    let Some(front) = board.piece_at(a).filter(|p| p.color != by) else {
        return (false, false);
    };
    for p in board.by_color(by) & (board.bishops() | board.rooks() | board.queens()) {
        if Some(p) == exclude || !slider_line_to(board, p, a) {
            continue;
        }
        let Some(b) = first_behind(board, p, a) else {
            continue;
        };
        let Some(back) = board.piece_at(b).filter(|x| x.color == front.color) else {
            continue;
        };
        if back.role == Role::King {
            absolute = true;
            continue;
        }
        if back.role == Role::Pawn {
            continue;
        }
        let mut without = board.clone();
        without.discard_piece_at(a);
        let wins = move_see(&without, p, b) >= 100;
        let can_take_pinner = board.attacks_from(a).contains(p) && move_see(board, a, p) >= -100;
        let off_line = !(pseudo_destinations(board, a) & !attacks::between(p, b)).is_empty();
        if wins && !can_take_pinner && off_line && see::value(front.role) <= see::value(back.role) {
            relative = true;
        }
    }
    (relative, absolute)
}

/// `Piece::is_trapped` (theme 31, `collect_pieces_profiles`, read from the code): the piece is
/// SEE-threatened; it has no escape (unpinned: no square it attacks where its own exchange does not
/// lose; pinned to its king: none losing at most 100); no piece threatening it is itself
/// SEE-threatened; and the most valuable threatener it attacks back, if any, is worth less than 500.
fn decoded_trapped(board: &shakmaty::Board, sq: Square) -> bool {
    let Some(piece) = board.piece_at(sq) else {
        return false;
    };
    let threateners = see_threateners(board, sq);
    if threateners.is_empty() {
        return false;
    }
    let escapes = board.attacks_from(sq) & !board.by_color(piece.color);
    let floor = if crate::coach::facts::is_absolutely_pinned(board, sq) {
        -100
    } else {
        0
    };
    if escapes.into_iter().any(|e| move_see(board, sq, e) >= floor) {
        return false;
    }
    if threateners
        .into_iter()
        .any(|t| !see_threateners(board, t).is_empty())
    {
        return false;
    }
    let hit_back = threateners & board.attacks_from(sq);
    most_valuable(board, hit_back.into_iter())
        .first()
        .is_none_or(|&t| board.role_at(t).map_or(0, see::value) < 500)
}

/// Material `by` wins when the piece on `from` captures first on `sq` and the exchange is then played
/// out (the reference's per-capture `see_gain`).
fn capture_see(board: &shakmaty::Board, from: Square, sq: Square) -> i32 {
    let (Some(mover), Some(target)) = (board.piece_at(from), board.piece_at(sq)) else {
        return 0;
    };
    // The reference skips a capture that would break a pin on the capturer's own king: such a
    // piece threatens nothing off its pin line.
    if mover.role != Role::King
        && crate::coach::facts::is_absolutely_pinned(board, from)
        && !board
            .king_of(mover.color)
            .is_some_and(|k| shakmaty::attacks::aligned(from, sq, k))
    {
        return i32::MIN / 2;
    }
    let mut b = board.clone();
    b.discard_piece_at(from);
    b.set_piece_at(sq, mover);
    see::value(target.role) - see::see_after(&b, sq, mover.color.other(), Some(from)).max(0)
}

/// SEE-threateners of `sq`: pieces of the other side whose own capture on `sq` wins at least
/// [`THREAT_CP`].
pub(crate) fn see_threateners(board: &shakmaty::Board, sq: Square) -> shakmaty::Bitboard {
    let Some(target) = board.piece_at(sq) else {
        return shakmaty::Bitboard::EMPTY;
    };
    let by = target.color.other();
    (board.attacks_to(sq, by, board.occupied()) & board.by_color(by))
        .into_iter()
        .filter(|&from| capture_see(board, from, sq) >= THREAT_CP)
        .collect()
}

/// The piece the pin on `s` holds in place: an enemy slider attacks `s` along a line, and the first
/// piece behind `s` on that line belongs to the same side. Inferred (the reference reads its pin
/// themes 8 and 9, whose builders were not decoded): the standard definition.
fn pinned_behind(board: &shakmaty::Board, s: Square) -> Vec<(Square, Square)> {
    use shakmaty::attacks;
    let Some(piece) = board.piece_at(s) else {
        return Vec::new();
    };
    let enemy = board.by_color(piece.color.other());
    let occupied = board.occupied();
    let mut behind = Vec::new();
    for pinner in enemy & (board.bishops() | board.rooks() | board.queens()) {
        let line = attacks::ray(pinner, s);
        if line.is_empty() || !(attacks::between(pinner, s) & occupied).is_empty() {
            continue;
        }
        let orthogonal = pinner.file() == s.file() || pinner.rank() == s.rank();
        let fits = match board.role_at(pinner) {
            Some(Role::Queen) => true,
            Some(Role::Rook) => orthogonal,
            Some(Role::Bishop) => !orthogonal,
            _ => false,
        };
        if !fits {
            continue;
        }
        // The first piece behind `s`, seen from the pinner.
        let back = (line & occupied).into_iter().find(|&b| {
            b != s
                && attacks::between(pinner, b).contains(s)
                && (attacks::between(s, b) & occupied).is_empty()
        });
        // A pin holds only if moving `s` would lose: the piece behind is the king, is worth more
        // than the pinner, or is undefended (inferred: the usual meaning of a pin).
        let pinner_value = board.role_at(pinner).map_or(0, see::value);
        if let Some(b) = back.filter(|&b| board.color_at(b) == Some(piece.color)) {
            let back_role = board.role_at(b);
            let mut without = board.clone();
            without.discard_piece_at(s);
            let defended = !(without.attacks_to(b, piece.color, without.occupied())
                & without.by_color(piece.color))
            .is_empty();
            if back_role == Some(Role::King)
                || back_role.is_some_and(|r| see::value(r) > pinner_value)
                || !defended
            {
                behind.push((pinner, b));
            }
        }
    }
    behind
}

/// Pinned attackers: attackers of
/// the piece on `sq` that are pinned to a more valuable piece other than their king (relative,
/// SEE-threateners only) or to their king (absolute, any attacker), not to `sq` itself.
fn pinned_attackers(
    board: &shakmaty::Board,
    sq: Square,
    relative_only: bool,
    decoded: bool,
) -> shakmaty::Bitboard {
    let Some(target) = board.piece_at(sq) else {
        return shakmaty::Bitboard::EMPTY;
    };
    let by = target.color.other();
    let threateners = see_threateners(board, sq);
    let all = board.attacks_to(sq, by, board.occupied()) & board.by_color(by);
    let mut out = shakmaty::Bitboard::EMPTY;
    if decoded {
        // Pins by the target's own side, other than by the target itself.
        for a in all {
            let (relative, absolute) = decoded_pin(board, a, target.color, Some(sq));
            if (relative && threateners.contains(a)) || (!relative_only && absolute) {
                out.add(a);
            }
        }
        return out;
    }
    for a in all {
        let value = board.role_at(a).map_or(0, see::value);
        for (pinner, b) in pinned_behind(board, a) {
            // A pin by the threatened piece itself does not stop the capture.
            if pinner == sq || b == sq {
                continue;
            }
            let back_role = board.role_at(b);
            let relative = threateners.contains(a)
                && back_role.is_some_and(|r| r != Role::King && see::value(r) > value);
            let absolute = back_role == Some(Role::King);
            if relative || (!relative_only && absolute) {
                out.add(a);
            }
        }
    }
    out
}

/// Overloaded attacker (the reference requires exactly one
/// SEE-threatener and compares with the threatened piece's value). The single attacker of the piece
/// on `sq` also guards one of its own pieces that it would stop guarding after capturing on `sq`,
/// and winning that piece then pays back the threatened piece's value up to `v`.
fn has_overloaded_attacker(board: &shakmaty::Board, sq: Square, v: i32) -> bool {
    overloaded_attacker(board, sq, v).is_some()
}

/// The square of the overloaded attacker of the piece on `sq` (`overloaded_attacker_profile`), if
/// there is one: see [`has_overloaded_attacker`].
fn overloaded_attacker(board: &shakmaty::Board, sq: Square, v: i32) -> Option<Square> {
    let threateners = see_threateners(board, sq);
    let mut it = threateners.into_iter();
    let (Some(a), None) = (it.next(), it.next()) else {
        return None;
    };
    let (Some(target), Some(attacker)) = (board.piece_at(sq), board.piece_at(a)) else {
        return None;
    };
    let their = target.color.other();
    let occupied = board.occupied();
    // What the attacker would attack from `sq` after capturing there.
    let from_sq = shakmaty::attacks::attacks(sq, attacker, occupied.without(a));
    let guards_now = shakmaty::attacks::attacks(a, attacker, occupied);
    let king = board.king_of(their);
    let duties =
        board.by_color(their) & guards_now & !from_sq & !shakmaty::Bitboard::from_square(sq);
    let value = see::value(target.role);
    duties
        .into_iter()
        .filter(|&d| Some(d) != king)
        .any(|d| {
            let mut b = board.clone();
            b.discard_piece_at(sq);
            b.discard_piece_at(a);
            let best = see::see(&b, d, target.color);
            value - best <= v
        })
        .then_some(a)
}

/// The reference's decoy by an overloaded attacker (`DECOY` through
/// `decoyed_piece_from_overloaded_attacker`): the move is a deflection (`is_deflection`: no castling,
/// the game goes on, the piece does not land on one of its safe squares, it is strongly threatened
/// there and its single attacker is overloaded), that attacker is not a pawn, and the move pays off
/// (`pays`: its line wins material or it mates). The piece given up is the moved one. Unlike the
/// moved-piece test it asks nothing about where the piece came from, so a deflection the moved-piece
/// test leaves out (in high-rated games) or a piece that was already threatened can count.
pub fn reference_decoy(before: &Chess, m: Move, pays: impl FnOnce() -> bool) -> Option<Sacrifice> {
    if m.is_castle() {
        return None;
    }
    let from = m.from()?;
    let mut after = before.clone();
    after.play_unchecked(m);
    if after.legal_moves().is_empty() {
        return None;
    }
    let to = m.to();
    if reference_safe_squares(before, from).contains(to) {
        return None;
    }
    let ab = after.board();
    let gain = see::see(ab, to, before.turn().other());
    if gain < STRONG_THREAT_CP {
        return None;
    }
    let captured = m.capture().map_or(0, see::value);
    let attacker = overloaded_attacker(ab, to, captured)?;
    if ab.role_at(attacker) == Some(Role::Pawn) || !pays() {
        return None;
    }
    Some(Sacrifice {
        square: to,
        role: ab.role_at(to)?,
        see_gain: gain,
        kind: SacrificeKind::Decoy,
    })
}

/// The reference's rook-for-minors trades, concluded by a move that takes a minor piece
/// (`is_rook_for_minors_trade` and `is_rook_pawn_for_minors_trade`, the base tags
/// ROOK_FOR_MINORS_GOOD and ROOK_PAWN_FOR_MINORS). The trade is the move's capture sequence: the
/// stable sequence of captures, checks, check evasions and promotions (`is_critical`) around the
/// move, over the game's plies `earlier` (oldest first) and on along the review's main line after
/// the move (`pv_after`). The part of it before the move nets the opponent nothing; from the
/// position before the move on, the opponent loses two minor pieces and the mover a rook (or a
/// rook and a pawn) once equal losses cancel (`netted_captures`), the material within a pawn
/// either way; and after the move the opponent takes the rook before the mover makes a move that
/// is not forced (`0x23a4510`; a forced move answers a check). The event's piece is the minor
/// piece the move takes, whose value Brilliant's material rule reads. Not modelled: a move
/// answering a mate threat also counts as forced in the reference.
pub fn reference_rook_for_minors(
    earlier: &[(Chess, Move)],
    before: &Chess,
    m: Move,
    pv_after: &[String],
) -> Option<Sacrifice> {
    if !matches!(m.capture(), Some(Role::Knight | Role::Bishop)) {
        return None;
    }
    let mover = before.turn();
    let opponent = mover.other();
    let mut after = before.clone();
    after.play_unchecked(m);
    let n = earlier.len();
    let mut tail = vec![(before.clone(), m, after.clone())];
    tail.extend(line_plies(&after, pv_after));
    let last_item = n + tail.len();
    let (first, last) = stable_sequence(n + 1, last_item, false, |j| {
        let (b, mv, a) = history_ply(earlier, before, &tail, j);
        mv.is_capture() || mv.is_promotion() || a.is_check() || b.is_check()
    });
    let cloned = |range: std::ops::Range<usize>| -> Vec<(Chess, Move, Chess)> {
        range
            .map(|j| {
                let (b, mv, a) = history_ply(earlier, before, &tail, j);
                (b.clone(), mv, a.clone())
            })
            .collect()
    };
    if plies_material_gain(&cloned(first..n), opponent) != 0 {
        return None;
    }
    let trade = cloned(n..last);
    // Pieces each side loses over the trade, by role (pawn, knight, bishop, rook, queen), with
    // equal losses cancelled.
    let mut lost = [[0i32; 5], [0i32; 5]];
    let index = |r: Role| match r {
        Role::Pawn => Some(0),
        Role::Knight => Some(1),
        Role::Bishop => Some(2),
        Role::Rook => Some(3),
        Role::Queen => Some(4),
        Role::King => None,
    };
    for (b, mv, _) in &trade {
        if let Some(k) = mv.capture().and_then(index) {
            // The side to move captures: the other side loses the piece.
            lost[usize::from(b.turn() == mover)][k] += 1;
        }
    }
    // lost[0]: the mover's pieces; lost[1]: the opponent's.
    let [mut mine, mut theirs] = lost;
    for (a, b) in mine.iter_mut().zip(theirs.iter_mut()) {
        let common = (*a).min(*b);
        *a -= common;
        *b -= common;
    }
    let two_minors = theirs == [0, theirs[1], theirs[2], 0, 0] && theirs[1] + theirs[2] == 2;
    let rook = mine == [0, 0, 0, 1, 0] || mine == [1, 0, 0, 1, 0];
    if !two_minors || !rook || plies_material_gain(&trade, opponent).abs() > 100 {
        return None;
    }
    // After the move, the opponent takes the rook before the mover makes an unforced move.
    for j in n + 1..last {
        let (b, mv, _) = history_ply(earlier, before, &tail, j);
        if b.turn() == opponent {
            if mv.capture() == Some(Role::Rook) {
                // The event's piece is the minor piece the move takes; Brilliant's material rule
                // reads its value.
                let minor = m.capture()?;
                return Some(Sacrifice {
                    square: m.to(),
                    role: minor,
                    see_gain: see::value(minor),
                    kind: SacrificeKind::Trade,
                });
            }
        } else if !b.is_check() {
            return None;
        }
    }
    None
}

/// What the review holds about the bait's capture, for the reference's static lure.
#[derive(Debug, Clone, Copy, Default)]
pub struct LureFacts<'a> {
    /// The bait's capture by the least valuable capturer is scored as a mate by the mover, and the
    /// capturer guarded the square of the mover's next move on that line (`0x239e7f8`'s mate path).
    pub capture_mates: bool,
    /// The review's main line after the move (its first ply is the opponent's reply).
    pub main_line_after: &'a [String],
}

/// The reference's decoy by a static lure (`DECOY` through `decoyed_piece_from_static_lure`): the
/// move (not a castling or a promotion) puts the moved piece where taking it wins more than the
/// move captured (`!is_safe`) and pays off (`pays`); the least valuable piece that can take it is
/// not the king; either taking it leads to a mate through a square the capturer guarded
/// (`facts.capture_mates`), or the moved piece attacks an enemy piece the move leaves newly
/// trapped (the builder's initial trapped profile, not the capturer) while the move threatens no
/// mate; the moved piece threatens the mating move, or makes one of the most valuable new
/// threats; and, outside the mate path, the main line's move after the reply does not simply take
/// the capturer. The piece given up is the moved one. Not modelled: mate threats deeper than one
/// move (the reference reads its null-move threat search).
pub fn reference_static_lure(
    before: &Chess,
    m: Move,
    cfg: &BrilliantConfig,
    facts: &LureFacts<'_>,
    pays: impl FnOnce() -> bool,
) -> Option<Sacrifice> {
    if m.is_castle() || m.is_promotion() {
        return None;
    }
    let mover = before.turn();
    let opponent = mover.other();
    let mut after = before.clone();
    after.play_unchecked(m);
    if after.legal_moves().is_empty() {
        return None;
    }
    let to = m.to();
    let ab = after.board();
    let captured = m.capture().map_or(0, see::value);
    let gain = see::see(ab, to, opponent);
    if gain <= captured {
        return None;
    }
    // The bait's capture (`0x23a3864`): the least valuable legal capturer.
    let take = after
        .legal_moves()
        .into_iter()
        .filter(|r| r.to() == to && r.is_capture())
        .min_by_key(|r| {
            (
                see::value(r.role()),
                r.from().map_or(64, u32::from),
                u8::from(r.promotion() != Some(Role::Queen)),
            )
        })?;
    let capturer = take.from()?;
    if take.role() == Role::King {
        return None;
    }
    // Enemy pieces the moved piece attacks that the move leaves newly trapped (the reference's
    // initial trapped profiles), and a mate the mover would threaten if the opponent passed (one
    // move deep).
    let trapped_seen: Vec<Square> = (ab.attacks_from(to) & ab.by_color(opponent))
        .into_iter()
        .filter(|&s| {
            builder_trapped(&after, s, cfg.ref_trapped_counter)
                && !(before.board().piece_at(s) == ab.piece_at(s)
                    && builder_trapped(before, s, cfg.ref_trapped_counter))
        })
        .collect();
    let mating_move = board::null_move(&after).and_then(|p| {
        p.legal_moves().into_iter().find(|t| {
            let mut q = p.clone();
            q.play_unchecked(*t);
            q.is_checkmate()
        })
    });
    if !(facts.capture_mates || (!trapped_seen.is_empty() && mating_move.is_none())) {
        return None;
    }
    let threat_ok = mating_move.is_some_and(|t| t.from() == Some(to)) || {
        // The most valuable enemy pieces the move newly strongly threatens; the moved piece must
        // be among the pieces threatening one of them.
        let created: Vec<Square> = ab
            .by_color(opponent)
            .into_iter()
            .filter(|&s| {
                ab.role_at(s).is_some_and(|r| r != Role::King)
                    && see::see(ab, s, mover) >= STRONG_THREAT_CP
                    && !(before.board().piece_at(s) == ab.piece_at(s)
                        && see::see(before.board(), s, mover) >= STRONG_THREAT_CP)
            })
            .collect();
        most_valuable(ab, created.into_iter())
            .into_iter()
            .any(|s| see_threateners(ab, s).contains(to))
    };
    if !threat_ok {
        return None;
    }
    if !facts.capture_mates {
        // The main line's move after the reply must not take the capturer, wherever it stands.
        let mut p = after.clone();
        let reply = facts
            .main_line_after
            .first()
            .and_then(|u| board::parse_uci(&p, u));
        let at = if reply == Some(take) { to } else { capturer };
        if let Some(r) = reply {
            p.play_unchecked(r);
            if facts
                .main_line_after
                .get(1)
                .and_then(|u| board::parse_uci(&p, u))
                .is_some_and(|n| n.is_capture() && board::captured_square(n) == at)
            {
                return None;
            }
        }
    }
    // The trapped piece the move attacks is the capturer: that is an attraction, not a decoy.
    if trapped_seen.contains(&capturer) || !pays() {
        return None;
    }
    Some(Sacrifice {
        square: to,
        role: ab.role_at(to)?,
        see_gain: gain,
        kind: SacrificeKind::Decoy,
    })
}

/// `PieceView::is_trapped` (theme 31, built in `collect_pieces_profiles` for knights, bishops, rooks
/// and queens): the piece is SEE-threatened and has no flight square (a square it attacks, not held
/// by its own side, where its own exchange does not lose). With `counter`, also as the reference
/// builds it: a piece that attacks one of its threateners worth at least itself is not trapped.
fn is_trapped_piece(pos: &Chess, sq: Square, counter: bool) -> bool {
    let board = pos.board();
    let threateners = see_threateners(board, sq);
    if threateners.is_empty() || has_reference_safe_square(pos, sq) {
        return false;
    }
    let own = board.role_at(sq).map_or(0, see::value);
    !counter
        || (threateners & board.attacks_from(sq))
            .into_iter()
            .filter_map(|a| board.role_at(a))
            .map(see::value)
            .max()
            .is_none_or(|v| v < own)
}

/// A trapped-piece profile as the reference's builder makes it (`collect_pieces_profiles`, before
/// any verification): a knight, bishop, rook or queen, not pinned to its king, that is trapped
/// ([`is_trapped_piece`]).
fn builder_trapped(pos: &Chess, sq: Square, counter: bool) -> bool {
    let board = pos.board();
    board
        .role_at(sq)
        .is_some_and(|r| !matches!(r, Role::Pawn | Role::King))
        && !crate::coach::facts::is_absolutely_pinned(board, sq)
        && is_trapped_piece(pos, sq, counter)
}

/// The reference's verification of a trapped piece (`ThemeImpl<31>::verify`, through
/// `verify_profile` on the review's main line `line` from `pos`):
/// - no move graded Best or Excellent at `pos` (`excellent`) takes one of the piece's threateners
///   with another piece and wins at least a pawn by it (`attacker_is_worth_taking`);
/// - the line captures the piece, no later than the end of the tactical sequence;
/// - the piece's side loses material over that sequence (`hist_line_lib::material_gain`).
///
/// With `anchor` (`Some(counter)`, the counter rule of the trapped test), the sequence is the one
/// the reference builds: around the last position along the line where the piece is still trapped
/// (`profiles_for_history`, which allows a gap of one position), back over the game's plies
/// `earlier` (oldest first, ending at `pos`) while each ply is critical or threat, and on along
/// the line while each is. At each position of that run where the piece's side is to move, the
/// line's move must not take a threatener with profit either. Not modelled: the run's positions
/// before `pos`. Without `anchor` the sequence starts at `pos` and runs while its plies are
/// critical or threat.
fn trapped_theme_holds(
    earlier: &[(Chess, Move)],
    pos: &Chess,
    sq: Square,
    line: &[String],
    excellent: &[Move],
    anchor: Option<bool>,
) -> bool {
    let Some(piece) = pos.board().piece_at(sq) else {
        return false;
    };
    let worth_taking = |b: &shakmaty::Board, at: Square, e: &Move| {
        e.is_capture()
            && e.from() != Some(at)
            && see_threateners(b, at).contains(e.to())
            && e.from()
                .is_some_and(|f| capture_see(b, f, e.to()) >= THREAT_CP)
    };
    if excellent.iter().any(|e| worth_taking(pos.board(), sq, e)) {
        return false;
    }
    let plies = line_plies(pos, line);
    // Where the piece stands after each ply, up to the ply that captures it.
    let mut at = sq;
    let mut squares = Vec::new();
    let mut captured_at = None;
    for (k, (b, m, _)) in plies.iter().enumerate() {
        if b.turn() != piece.color && m.is_capture() && board::captured_square(*m) == at {
            captured_at = Some(k);
            break;
        }
        if m.from() == Some(at) {
            at = m.to();
        }
        squares.push(at);
    }
    let Some(captured_at) = captured_at else {
        return false;
    };
    let Some(counter) = anchor else {
        let end = plies
            .iter()
            .position(|(b, m, a)| !critical_or_threat(b, *m, a))
            .unwrap_or(plies.len());
        return captured_at < end && plies_material_gain(&plies[..end], piece.color) < 0;
    };
    // The run of positions along the line where the piece stays trapped; `last` indexes the
    // positions after `pos` (0 is `pos` itself).
    let mut last = 0;
    for (k, &at) in squares.iter().enumerate() {
        let t = k + 1;
        let here = &plies[k].2;
        if is_trapped_piece(here, at, counter) {
            last = t;
            if here.turn() == piece.color
                && plies
                    .get(t)
                    .is_some_and(|(_, m, _)| worth_taking(here.board(), at, m))
            {
                return false;
            }
        } else if t - last >= 2 {
            break;
        }
    }
    // Plies over the game's history and the line: ply `j` leads from position `j` to `j + 1`,
    // and position `n` is `pos`. Positions are the sequence's items.
    let n = earlier.len();
    let total = n + plies.len();
    let first_pos = earlier.first().map_or(pos, |(p, _)| p);
    let (start, end) = stable_sequence(n + last, total, has_strong_threat(first_pos), |j| {
        let (b, m, a) = history_ply(earlier, pos, &plies, j);
        critical_or_threat(b, m, a)
    });
    if n + captured_at + 1 > end {
        return false;
    }
    let counted: Vec<(Chess, Move, Chess)> = (start..end)
        .map(|j| {
            let (b, m, a) = history_ply(earlier, pos, &plies, j);
            (b.clone(), m, a.clone())
        })
        .collect();
    plies_material_gain(&counted, piece.color) < 0
}

/// Ply `j` of the game's plies `earlier` (oldest first, ending at `pos`) followed by the line
/// `plies` from `pos`, as (position before, move, position after).
pub(crate) fn history_ply<'a>(
    earlier: &'a [(Chess, Move)],
    pos: &'a Chess,
    plies: &'a [(Chess, Move, Chess)],
    j: usize,
) -> (&'a Chess, Move, &'a Chess) {
    let n = earlier.len();
    if j < n {
        let after = earlier.get(j + 1).map_or(pos, |(p, _)| p);
        (&earlier[j].0, earlier[j].1, after)
    } else {
        let (b, m, a) = &plies[j - n];
        (b, *m, a)
    }
}

/// Safe promotion squares of `c`: last-rank squares a pawn of `c` can
/// push to (empty) or capture onto (not the king), where the other side cannot win the new piece.
fn safe_promotion_squares(board: &shakmaty::Board, c: Color) -> shakmaty::Bitboard {
    let pawns = board.by_color(c) & board.pawns();
    let last = match c {
        Color::White => shakmaty::Bitboard::from(shakmaty::Rank::Eighth),
        Color::Black => shakmaty::Bitboard::from(shakmaty::Rank::First),
    };
    let mut out = shakmaty::Bitboard::EMPTY;
    for p in pawns {
        let Some(push) = p.offset(if c == Color::White { 8 } else { -8 }) else {
            continue;
        };
        let mut targets = shakmaty::Bitboard::EMPTY;
        if !board.occupied().contains(push) {
            targets.add(push);
        }
        let king = board.king_of(c.other());
        targets |= shakmaty::attacks::pawn_attacks(c, p)
            & board.by_color(c.other())
            & !king.map_or(shakmaty::Bitboard::EMPTY, shakmaty::Bitboard::from_square);
        for t in targets & last {
            let mut b = board.clone();
            b.discard_piece_at(p);
            b.set_piece_at(
                t,
                shakmaty::Piece {
                    color: c,
                    role: Role::Queen,
                },
            );
            if see::see_after(&b, t, c.other(), Some(p)) <= 0 {
                out.add(t);
            }
        }
    }
    out
}

/// Great exclusion (`is_easy_to_find`): a threatened piece (not a pawn) goes to the only square
/// where the opponent cannot win it by exchange. The reference does not say "threatened", but on
/// the calibration games the rule without it (or with pawns) removed more Great moves than wrong
/// ones.
pub fn is_only_safe_square(before: &Chess, m: Move) -> bool {
    match m.from() {
        Some(from) if !m.is_castle() && m.role() != Role::Pawn => {
            see::see(before.board(), from, before.turn().other()) > 0
                && safe_squares(before, from) == [m.to()]
        }
        _ => false,
    }
}

/// Great exclusion (`is_easy_to_find`), the reference's own test: the move lands safely (`is_safe`,
/// its destination is among the moved piece's safe squares) and the piece has no other safe square
/// ([`reference_safe_squares`]). A piece that is not SEE-threatened counts its own square, so only a
/// threatened piece that goes to its only safe square qualifies. Castling never does.
pub fn reference_only_safe_square(before: &Chess, m: Move) -> bool {
    match m.from() {
        Some(from) if !m.is_castle() => {
            reference_safe_squares(before, from) == shakmaty::Bitboard::from_square(m.to())
        }
        _ => false,
    }
}

/// The moved piece cannot be won by exchange on its new square (`is_safe`).
pub fn lands_safely(before: &Chess, m: Move) -> bool {
    if m.is_castle() {
        return true;
    }
    let mut after = before.clone();
    after.play_unchecked(m);
    see::capture_gain(&after, m.to()) <= 0
}

/// The move captures the piece that was attacking the capturing piece (`removes_attacker_to_self`).
pub fn removes_attacker(before: &Chess, m: Move) -> bool {
    match m.from() {
        Some(from) if m.is_capture() && !m.is_castle() && !m.is_en_passant() => {
            before.board().attacks_from(m.to()).contains(from)
        }
        _ => false,
    }
}

/// The move captures a piece worth at least `min_value` that the opponent
/// cannot win back by exchange.
pub fn captures_free_piece(before: &Chess, m: Move, min_value: i32) -> bool {
    let Some(captured) = m.capture().map(board::role_value) else {
        return false;
    };
    let mut after = before.clone();
    after.play_unchecked(m);
    captured >= min_value && see::capture_gain(&after, m.to()) <= 0
}

/// Brilliant exclusion (`threatens_to_promote`): a pawn move that reaches the seventh rank, so the
/// moved pawn threatens to promote. With `promotions`, a promotion counts too (the old rule; the
/// reference reads the piece after the move, which a promotion has made a piece, not a pawn).
pub fn threatens_promotion(before: &Chess, m: Move, promotions: bool) -> bool {
    let seventh = match before.turn() {
        Color::White => shakmaty::Rank::Seventh,
        Color::Black => shakmaty::Rank::Second,
    };
    m.role() == Role::Pawn && ((promotions && m.is_promotion()) || m.to().rank() == seventh)
}

/// Brilliant exclusion (`captures_promotion_threat`): the move takes a pawn one step from
/// promoting.
pub fn captures_promotion_threat(before: &Chess, m: Move) -> bool {
    let their_seventh = match before.turn() {
        Color::White => shakmaty::Rank::Second,
        Color::Black => shakmaty::Rank::Seventh,
    };
    m.capture() == Some(Role::Pawn) && m.to().rank() == their_seventh
}

/// Great exclusion (`is_easy_to_find`): a promotion the opponent cannot win back by exchange.
pub fn is_safe_promotion(before: &Chess, m: Move) -> bool {
    m.is_promotion() && lands_safely(before, m)
}

/// Recovered gate for Brilliant/Great Find: the mover is not already ahead in
/// material by at least the value of the piece involved.
pub fn material_gate(balance_after_move: i32, piece_value: i32) -> bool {
    balance_after_move < piece_value
}

/// The first move captures a piece that is not won back within the horizon.
pub fn takes_free_piece(line: &LineMaterial, min_value: i32) -> bool {
    match line.first_capture_value {
        Some(value) if value >= min_value => line.net() >= value - 100,
        _ => false,
    }
}

/// A quiet move of a passed pawn (`is_pushes_passed_pawn`): no opposing pawn ahead of it on its own
/// or a neighbouring file. Passed on its old square, it is passed on the new one too.
pub fn is_passed_pawn_push(before: &Chess, m: Move) -> bool {
    let Some(from) = m
        .from()
        .filter(|_| m.role() == Role::Pawn && !m.is_capture())
    else {
        return false;
    };
    let mover = before.turn();
    let theirs = before.board().pawns() & before.board().by_color(mover.other());
    !theirs.into_iter().any(|sq| {
        sq.file().distance(from.file()) <= 1
            && match mover {
                Color::White => sq.rank() > from.rank(),
                Color::Black => sq.rank() < from.rank(),
            }
    })
}

/// `played` recaptures on the square where the opponent just captured.
pub fn is_recapture(previous: Option<Move>, played: Move) -> bool {
    match previous {
        Some(prev) => prev.is_capture() && played.is_capture() && prev.to() == played.to(),
        None => false,
    }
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

    fn line(moves: &[&str]) -> Vec<String> {
        moves.iter().map(|m| (*m).to_owned()).collect()
    }

    fn sac(fen: &str, uci: &str, cfg: &BrilliantConfig) -> Option<Sacrifice> {
        let p = pos(fen);
        let m = board::parse_uci(&p, uci).expect("legal move");
        sacrifice(&p, m, cfg, true, None, &[], false)
    }

    #[test]
    fn deflecting_an_overloaded_attacker_is_a_decoy_when_it_pays() {
        // ...Bxf2+: the queen on f4 is the bishop's only attacker and also guards the knight on
        // a4, which ...Bxa4 wins once the queen takes on f2.
        let p = pos("2r1k2r/pp3ppp/1qb1pn2/2b5/N4Q2/6P1/PP2PPBP/R1BR2K1 b k - 6 14");
        let m = board::parse_uci(&p, "c5f2").unwrap();
        assert_eq!(
            reference_decoy(&p, m, || true),
            Some(Sacrifice {
                square: Square::F2,
                role: Role::Bishop,
                see_gain: 300,
                kind: SacrificeKind::Decoy,
            })
        );
        // No pay-off (the line wins nothing and mates nobody): no decoy.
        assert_eq!(reference_decoy(&p, m, || false), None);
        // A move to a safe square deflects nothing.
        let quiet = board::parse_uci(&p, "c5e7").unwrap();
        assert_eq!(reference_decoy(&p, quiet, || true), None);
    }

    #[test]
    fn tactical_sequences_run_while_plies_are_critical() {
        // A capture is critical; a quiet king move that leaves no piece strongly threatened (the
        // e4 pawn is attacked, but winning it gains only a pawn) is not.
        let p = pos("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1");
        let ply = |uci: &str| {
            let m = board::parse_uci(&p, uci).unwrap();
            let mut after = p.clone();
            after.play_unchecked(m);
            critical_or_threat(&p, m, &after)
        };
        assert!(ply("e4d5"));
        assert!(!ply("e1d2"));
    }

    #[test]
    fn material_lost_reads_the_move_its_reply_and_the_tactical_plies() {
        // The other move Nxe5 dxe5 trades a knight for a pawn: the opponent gains two pawns.
        let p = pos("rnbqkb1r/ppp2ppp/3p1n2/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 4");
        for stable in [false, true] {
            let nxe5 = line(&["f3e5", "d6e5", "b1c3"]);
            assert_eq!(sequence_material_gain(&p, Color::Black, &nxe5, stable), 200);
            // A quiet move and quiet reply lose nothing.
            let quiet = line(&["b1c3", "b8c6", "f1b5"]);
            assert_eq!(sequence_material_gain(&p, Color::Black, &quiet, stable), 0);
        }
        // After a quiet reply the stable sequence stops: a later exchange does not count.
        let late = line(&["b1c3", "b8c6", "f3e5", "d6e5"]);
        assert_eq!(sequence_material_gain(&p, Color::Black, &late, true), 0);
        assert_eq!(sequence_material_gain(&p, Color::Black, &late, false), 200);
    }

    #[test]
    fn wins_material_runs_back_over_the_critical_plies_before_the_move() {
        // Ne4 Nxe4 Bxe7 Nxf2, then Bxh7+ Kh8 Bxd8 Nxd1 Rxd1 Kxh7: from the quiet Ne4 on, White wins
        // nothing (Nxe4 is the first critical ply and counts). The earlier reading started the
        // count after Nxe4 and saw a knight won.
        let mut at = pos("r1bq1rk1/p2nbppp/2p1pn2/1p4B1/3P4/2NBPN2/PP3PPP/R2QK2R w KQ - 2 10");
        let mut earlier = Vec::new();
        for uci in ["c3e4", "f6e4", "g5e7", "e4f2"] {
            let m = board::parse_uci(&at, uci).expect("legal");
            earlier.push((at.clone(), m));
            at.play_unchecked(m);
        }
        let bxh7 = board::parse_uci(&at, "d3h7").expect("legal");
        let after = line(&[
            "g8h8", "e7d8", "f2d1", "a1d1", "h8h7", "d8e7", "f8e8", "e7d6",
        ]);
        assert!(!reference_wins_material(&earlier, &at, bxh7, &after, true));
        assert!(reference_wins_material(&earlier, &at, bxh7, &after, false));
    }

    #[test]
    fn the_best_moves_gain_runs_back_over_the_game_and_is_never_below_zero() {
        // Black's knight has just taken the bishop on d5; Qxd5 takes the knight.
        let p0 = pos("4k3/8/8/3B4/8/2n5/8/3QK3 b - - 0 1");
        let nxd5 = board::parse_uci(&p0, "c3d5").expect("legal");
        let mut at = p0.clone();
        at.play_unchecked(nxd5);
        let qxd5 = board::parse_uci(&at, "d1d5").expect("legal");
        let rest = line(&["e8e7"]);
        // On its own Qxd5 wins the knight...
        assert_eq!(
            reference_material_gain_in_sequence(&[], &at, qxd5, &rest),
            300
        );
        // ...but the run goes back over Nxd5, so the trade wins nothing.
        let earlier = vec![(p0.clone(), nxd5)];
        assert_eq!(
            reference_material_gain_in_sequence(&earlier, &at, qxd5, &rest),
            0
        );
        // A run that loses material (Nxe5 dxe5) reads 0.
        let p = pos("rnbqkb1r/ppp2ppp/3p1n2/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 4");
        let nxe5 = board::parse_uci(&p, "f3e5").expect("legal");
        assert_eq!(
            reference_material_gain_in_sequence(&[], &p, nxe5, &line(&["d6e5", "b1c3"])),
            0
        );
    }

    #[test]
    fn the_reference_loses_material_event() {
        let p = pos("rnbqkb1r/ppp2ppp/3p1n2/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 4");
        let nxe5 = line(&["f3e5", "d6e5", "b1c3"]);
        let quiet = line(&["b1c3", "b8c6", "f1b5"]);
        let late = line(&["b1c3", "b8c6", "f3e5", "d6e5"]);
        assert_eq!(reference_material_lost(&p, &nxe5), 200);
        // Nxe5 loses two pawns where the best move loses nothing.
        assert!(reference_loses_material(&p, &nxe5, &quiet, false));
        // Not when the best move loses as much, nor for the best move itself.
        assert!(!reference_loses_material(&p, &nxe5, &nxe5, false));
        assert!(!reference_loses_material(&p, &nxe5, &quiet, true));
        // A loss after a quiet reply comes after the tactical line ends.
        assert!(!reference_loses_material(&p, &late, &quiet, false));
        // Without a reply the reference counts 0: the move loses nothing...
        assert_eq!(reference_material_lost(&p, &line(&["f3e5"])), 0);
        assert!(!reference_loses_material(
            &p,
            &line(&["f3e5"]),
            &quiet,
            false
        ));
        // ...and a best line without a reply loses nothing either.
        assert!(reference_loses_material(&p, &nxe5, &line(&["b1c3"]), false));
    }

    #[test]
    fn guard_a_weighs_the_loss_against_the_best_moves_run() {
        // After ...Nxd5, Ke2 walks into Nc3+ and Nxd1+, losing the queen; Qxd5 wins the knight back.
        let at = pos("4k3/8/8/3n4/8/8/8/3QK3 w - - 0 2");
        let ke2 = line(&["e1e2", "d5c3", "e2e3", "c3d1"]);
        let qxd5 = line(&["d1d5", "e8e7"]);
        assert_eq!(reference_material_lost(&at, &ke2), 900);
        assert!(reference_drops_material(&[], &at, &ke2, &qxd5, false));
        // A quiet king move loses nothing, which is not more than the knight Qxd5 wins.
        let kf2 = line(&["e1f2", "e8e7"]);
        assert!(!reference_drops_material(&[], &at, &kf2, &qxd5, false));
        // The best move itself drops nothing.
        assert!(!reference_drops_material(&[], &at, &ke2, &qxd5, true));
        // Nor does a move without a reply: it loses 0.
        assert!(!reference_drops_material(
            &[],
            &at,
            &line(&["e1e2"]),
            &qxd5,
            false
        ));
    }

    #[test]
    fn a_trapped_piece_counts_only_when_the_best_line_wins_it() {
        // The bishop on d6 is attacked by the c5 pawn and has nowhere to go: the best line
        // ...Nxd5 cxd6 takes it, and Black loses material over the sequence.
        let p = pos("5rr1/pkpqn3/1p1b4/2PPp1p1/1P2N2p/P6P/4QPP1/R3R1K1 b - - 0 27");
        assert!(is_trapped_piece(&p, Square::D6, true));
        let best = line(&["e7d5", "c5d6", "g5g4", "d6c7", "g4h3"]);
        assert!(trapped_theme_holds(&[], &p, Square::D6, &best, &[], None));
        // Anchored where the bishop is last trapped (after ...Nxd5), the sequence is cxd6 alone.
        assert!(trapped_theme_holds(
            &[],
            &p,
            Square::D6,
            &best,
            &[],
            Some(true)
        ));
        // A line where the bishop is never taken does not verify the theme.
        let quiet = line(&["b7a8"]);
        assert!(!trapped_theme_holds(&[], &p, Square::D6, &quiet, &[], None));
        assert!(!trapped_theme_holds(
            &[],
            &p,
            Square::D6,
            &quiet,
            &[],
            Some(true)
        ));
        // A Best move that takes the threatener with the trapped piece itself (...Bxc5) does not
        // clear it.
        let excellent = [board::parse_uci(&p, "d6c5").expect("legal")];
        assert!(trapped_theme_holds(
            &[],
            &p,
            Square::D6,
            &best,
            &excellent,
            None
        ));
    }

    #[test]
    fn bishop_sacrifice_on_f7_is_detected() {
        // Italian-style position: Bxf7+ Kxf7 gives a bishop for a pawn.
        let fen = "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5";
        let walk = walk_line(&pos(fen), Color::White, &line(&["c4f7", "e8f7"]), 6);
        assert_eq!(walk.net(), -200);
        assert_eq!(
            sac(fen, "c4f7", &BrilliantConfig::default()),
            Some(Sacrifice {
                square: Square::F7,
                role: Role::Bishop,
                see_gain: 300,
                kind: SacrificeKind::Moved,
            })
        );
    }

    #[test]
    fn quiet_moves_are_never_sacrifices() {
        let cfg = BrilliantConfig::default();
        // Be2, castling, and a king move.
        let fen = "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 2";
        assert_eq!(sac(fen, "f1e2", &cfg), None);
        let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
        assert_eq!(sac(fen, "e1g1", &cfg), None);
        assert_eq!(sac("8/8/4k3/8/8/8/5P1P/6K1 w - - 0 1", "g1g2", &cfg), None);
    }

    #[test]
    fn pawn_grab_and_later_trades_are_not_sacrifices() {
        // Nxe5 leaves nothing en prise, whatever the engine line does later
        // (Nxe5 d6 Nf3 Nxe4 dips nowhere; ...Bxc3 bxc3 lines trade evenly).
        let fen = "rnbqkb1r/pppp1ppp/5n2/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
        let walk = walk_line(
            &pos(fen),
            Color::White,
            &line(&["f3e5", "d7d6", "e5f3", "f6e4"]),
            6,
        );
        assert_eq!(walk.net(), 0);
        assert_eq!(sac(fen, "f3e5", &BrilliantConfig::default()), None);
        // a3 attacks the bishop; the line a3 Bxc3+ bxc3 gives up nothing.
        let fen = "r1bqk2r/pppp1ppp/2n2n2/4p3/1b2P3/2N2N2/PPPP1PPP/R1BQKB1R w KQkq - 4 4";
        assert_eq!(sac(fen, "a2a3", &BrilliantConfig::default()), None);
    }

    #[test]
    fn legal_trap_gives_up_the_queen() {
        let fen = "rn1qkbnr/ppp2p1p/3p2p1/4p3/2B1P1b1/2N2N2/PPPP1PPP/R1BQK2R w KQkq - 0 5";
        assert_eq!(
            sac(fen, "f3e5", &BrilliantConfig::default()),
            Some(Sacrifice {
                square: Square::D1,
                role: Role::Queen,
                see_gain: 600,
                kind: SacrificeKind::LeftEnPrise,
            })
        );
        // Counting only the moved piece: the knight is given up for a pawn. In a high-rated game the
        // discovered attack Qxg4 does not make it a disguised trade under the reference's profile,
        // since the bishop can take the queen first; the earlier discovered-attack rule said it did.
        let cfg = BrilliantConfig {
            left_en_prise: false,
            ignored_threats: false,
            ..Default::default()
        };
        let (p, m) = mv(fen, "f3e5");
        for high_rated in [false, true] {
            assert_eq!(
                sacrifice(&p, m, &cfg, high_rated, None, &[], false).map(|s| s.role),
                Some(Role::Knight)
            );
        }
        let earlier_rule = BrilliantConfig {
            ref_discovered_profile: false,
            ..cfg
        };
        assert_eq!(
            sacrifice(&p, m, &earlier_rule, true, None, &[], false),
            None
        );
    }

    #[test]
    fn traxler_knight_sacrifice_with_a_discovered_attack() {
        let fen = "r1b1k2r/pppp1Npp/2n5/4p3/2B1n2q/6P1/PPPP3P/RNBQK2R b kq - 0 8";
        let (p, m) = mv(fen, "e4g3");
        assert_eq!(
            sacrifice(&p, m, &BrilliantConfig::default(), false, None, &[], false),
            Some(Sacrifice {
                square: Square::G3,
                role: Role::Knight,
                see_gain: 200,
                kind: SacrificeKind::Moved,
            })
        );
        assert_eq!(
            sacrifice(&p, m, &BrilliantConfig::default(), true, None, &[], false),
            None
        );
    }

    #[test]
    fn ignored_threat_walks_back_over_earlier_moves() {
        let fen = "r1b1k2r/pppp1Npp/8/4p3/2Bn3q/8/PPPP2K1/RNBQ4 b kq - 7 15";
        let (p, m) = mv(fen, "d7d5");
        let cfg = BrilliantConfig::default();
        let ignored_rook = Some(Sacrifice {
            square: Square::H8,
            role: Role::Rook,
            see_gain: 500,
            kind: SacrificeKind::IgnoredThreat,
        });
        assert_eq!(
            sacrifice(&p, m, &cfg, false, None, &[], false),
            ignored_rook
        );
        // Had Black's previous move already ignored the rook while it stood threatened, this one
        // would not.
        let earlier = EarlierOwnMove {
            board_after: p.board().clone(),
            ignored: Some(Square::H8),
        };
        assert_eq!(
            sacrifice(
                &p,
                m,
                &cfg,
                false,
                None,
                std::slice::from_ref(&earlier),
                false
            ),
            None
        );
        // An earlier move that ignored something else does not stop it.
        let other = EarlierOwnMove {
            ignored: Some(Square::A8),
            ..earlier
        };
        assert_eq!(
            sacrifice(&p, m, &cfg, false, None, &[other], false),
            ignored_rook
        );
    }

    #[test]
    fn pinned_attacker_of_a_threatened_piece() {
        // The black knight on d6 attacks the rook on e4 but is pinned by the bishop on b4 to the
        // queen on f8, worth more than the bishop.
        let p = pos("5qk1/8/3n4/8/1B2R3/8/8/6K1 w - - 0 1");
        assert!(pinned_attackers(p.board(), Square::E4, false, true).contains(Square::D6));
        // Without the bishop nothing pins it.
        let p = pos("5qk1/8/3n4/8/4R3/8/8/6K1 w - - 0 1");
        assert!(pinned_attackers(p.board(), Square::E4, false, true).is_empty());
    }

    #[test]
    fn safe_promotion_squares_of_a_pawn() {
        let p = pos("7k/1P6/8/8/8/8/8/K7 w - - 0 1");
        assert!(safe_promotion_squares(p.board(), Color::White).contains(Square::B8));
        // A rook on a8 guards b8, but taking it promotes safely.
        let p = pos("r6k/1P6/8/8/8/8/8/K7 w - - 0 1");
        let safe = safe_promotion_squares(p.board(), Color::White);
        assert!(safe.contains(Square::A8) && !safe.contains(Square::B8));
    }

    #[test]
    fn castling_can_leave_a_piece_behind() {
        let fen = "r3k2r/p2b1pp1/8/1pp4p/2p5/Q1P1q1PP/PP1NB1P1/R3KR2 w Qkq - 0 19";
        assert_eq!(
            sac(fen, "e1c1", &BrilliantConfig::default()).map(|s| (s.square, s.role)),
            Some((Square::E2, Role::Bishop))
        );
    }

    #[test]
    fn promotions_are_not_sacrifices() {
        // g8=Q+ Kxg8: the new queen is captured, but nothing was given up.
        let fen = "8/6Pk/8/4Q3/8/2P5/PP6/2K1R3 w - - 1 51";
        assert_eq!(sac(fen, "g7g8q", &BrilliantConfig::default()), None);
    }

    fn mv(fen: &str, uci: &str) -> (Chess, Move) {
        let p = pos(fen);
        let m = board::parse_uci(&p, uci).expect("legal move");
        (p, m)
    }

    #[test]
    fn only_safe_square() {
        // The bishop on a2 is attacked by the pawn; b1 is its only safe square
        // (Bxb3 runs into the rook).
        let fen = "1r2k3/8/8/8/8/1p6/B7/4K3 w - - 0 1";
        let (p, m) = mv(fen, "a2b1");
        assert!(is_only_safe_square(&p, m));
        let (p, m) = mv(fen, "a2b3");
        assert!(!is_only_safe_square(&p, m), "not the safe square");
        assert!(!lands_safely(&p, m));
        // Without the rook, Bxb3 is safe too: two ways out.
        let (p, m) = mv("4k3/8/8/8/8/1p6/B7/4K3 w - - 0 1", "a2b1");
        assert!(!is_only_safe_square(&p, m));
    }

    #[test]
    fn capturing_the_attacker() {
        // The knight on b3 attacks c1, so Nxb3 removes the piece attacking the knight.
        let (p, m) = mv("4k3/8/8/8/8/1n6/8/2N1K3 w - - 0 1", "c1b3");
        assert!(removes_attacker(&p, m));
        // It does not attack d1, so Bxb3 only captures.
        let (p, m) = mv("4k3/8/8/8/8/1n6/8/3BK3 w - - 0 1", "d1b3");
        assert!(!removes_attacker(&p, m));
    }

    #[test]
    fn free_piece_by_exchange() {
        let (p, m) = mv("4k3/8/8/3n4/8/8/8/3RK3 w - - 0 1", "d1d5");
        assert!(captures_free_piece(&p, m, 300));
        let (p, m) = mv("4k3/8/4p3/3n4/8/8/8/3RK3 w - - 0 1", "d1d5");
        assert!(
            !captures_free_piece(&p, m, 300),
            "the pawn wins the rook back"
        );
    }

    #[test]
    fn safe_promotions() {
        let (p, m) = mv("4k3/2P5/8/8/8/8/8/4K3 w - - 0 1", "c7c8q");
        assert!(is_safe_promotion(&p, m));
        let (p, m) = mv("1r2k3/2P5/8/8/8/8/8/4K3 w - - 0 1", "c7c8q");
        assert!(!is_safe_promotion(&p, m), "the rook takes the new queen");
        let (p, m) = mv("4k3/8/2P5/8/8/8/8/4K3 w - - 0 1", "c6c7");
        assert!(!is_safe_promotion(&p, m), "not a promotion");
    }

    #[test]
    fn passed_pawn_pushes() {
        let (p, m) = mv("4k3/8/8/8/3P4/8/8/4K3 w - - 0 1", "d4d5");
        assert!(is_passed_pawn_push(&p, m));
        let (p, m) = mv("4k3/2p5/8/8/3P4/8/8/4K3 w - - 0 1", "d4d5");
        assert!(!is_passed_pawn_push(&p, m), "the c-pawn guards d6");
        // Passed only after the move: the e5 pawn stood ahead of d4 on the next file.
        let (p, m) = mv("4k3/8/8/4p3/3P4/8/8/4K3 w - - 0 1", "d4d5");
        assert!(!is_passed_pawn_push(&p, m));
        let (p, m) = mv("4k3/8/8/8/8/3p4/8/4K3 b - - 0 1", "d3d2");
        assert!(is_passed_pawn_push(&p, m));
    }

    #[test]
    fn doomed_piece_is_not_a_sacrifice() {
        // The bishop on a7 is lost wherever it goes, so Bxb6 gives nothing up.
        let fen = "r3k3/B1p5/1p6/8/8/8/8/4K3 w - - 0 1";
        assert_eq!(sac(fen, "a7b6", &BrilliantConfig::default()), None);
    }

    #[test]
    fn opera_game_sacrifices() {
        let pgn = include_str!("../../tests/fixtures/opera_game.pgn");
        let game = crate::pgn::parse_pgn(pgn).unwrap().remove(0).unwrap();
        let cfg = BrilliantConfig::default();
        let at = |ply: usize| {
            let parsed = &game.moves[ply - 1];
            (
                parsed.san.as_str(),
                sacrifice(
                    &game.positions[ply - 1],
                    parsed.mv,
                    &cfg,
                    true,
                    None,
                    &[],
                    false,
                )
                .map(|s| s.role),
            )
        };
        assert_eq!(at(19), ("Nxb5", Some(Role::Knight)));
        assert_eq!(at(21), ("Bxb5+", None));
        assert_eq!(at(25), ("Rxd7", Some(Role::Rook)));
        assert_eq!(at(29), ("Bxd7+", None), "rook for bishop is a trade");
        assert_eq!(at(31), ("Qb8+", Some(Role::Queen)));
    }

    #[test]
    fn walk_finishes_exchanges_past_the_horizon() {
        let p = pos("rnbqkb1r/pppp1ppp/5n2/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3");
        // Horizon 1 would stop right after Nxe5 (+1); the capture extends the walk to d6.
        let walk = walk_line(&p, Color::White, &line(&["f3e5", "d7d6", "e5f3"]), 1);
        assert_eq!(walk.plies, 2);
        assert_eq!(walk.net(), 100);
        assert_eq!(walk.gain_ply, Some(0), "the pawn is won by the first move");
    }

    #[test]
    fn gain_ply_is_where_the_material_is_won() {
        // 1.Nc7+ Kd8 2.Nxa8: the fork comes first, the rook falls on ply 2.
        let p = pos("r3k3/8/8/1N6/8/8/8/4K3 w - - 0 1");
        let walk = walk_line(&p, Color::White, &line(&["b5c7", "e8d8", "c7a8"]), 6);
        assert_eq!(walk.net(), 500);
        assert_eq!(walk.gain_ply, Some(2));
        // Rxd5 exd5 gives the exchange: no gain, no gain ply.
        let p = pos("4k3/8/4p3/3n4/8/8/8/3RK3 w - - 0 1");
        let walk = walk_line(&p, Color::White, &line(&["d1d5", "e6d5"]), 6);
        assert_eq!(walk.gain_ply, None);
    }

    #[test]
    fn free_piece_capture() {
        // Undefended queen on d4.
        let p = pos("4k3/8/8/8/3q4/8/8/3RK3 w - - 0 1");
        let walk = walk_line(&p, Color::White, &line(&["d1d4", "e8e7"]), 6);
        assert_eq!(walk.plies, 2);
        assert!(takes_free_piece(&walk, 300));

        // Defended by a pawn: Rxd4 exd4 wins material but the queen was not free.
        let p = pos("4k3/8/8/4p3/3q4/8/8/3RK3 w - - 0 1");
        let walk = walk_line(&p, Color::White, &line(&["d1d4", "e5d4"]), 6);
        assert_eq!(walk.net(), 400);
        assert!(!takes_free_piece(&walk, 300));
    }

    #[test]
    fn pawn_tension_cancels_a_one_pawn_gain() {
        // White's d5 pawn stands en prise to the e6 pawn: a pawn White just won is not settled.
        let p = pos("4k3/8/4p3/3P4/8/8/8/4K3 w - - 0 1");
        assert!(leaves_pawn_tension(&p, Color::White));
        assert_eq!(pawn_tension_adjusted(100, &p, Color::White), 0);
        // More than a pawn is kept whatever the tension.
        assert_eq!(pawn_tension_adjusted(300, &p, Color::White), 300);
        // c4 defends d5: exd5 cxd5 wins nothing, so there is no tension.
        let p = pos("4k3/8/4p3/3P4/2P5/8/8/4K3 w - - 0 1");
        assert!(!leaves_pawn_tension(&p, Color::White));
        assert_eq!(pawn_tension_adjusted(100, &p, Color::White), 100);
        // line_end plays the given plies only.
        let start = pos("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1");
        let end = line_end(&start, &line(&["e2e4", "e8d7", "e4e5"]), 2);
        assert_eq!(
            end.board().piece_at(shakmaty::Square::E4),
            Some(shakmaty::Piece {
                color: Color::White,
                role: Role::Pawn
            })
        );
    }

    fn squares(list: &[Square]) -> shakmaty::Bitboard {
        list.iter().copied().collect()
    }

    /// 18...Re8 left the queen on b4 behind the bishop on b3: 19.Bxf7+ uncovers Rb1's attack on it.
    const DISCOVERED_BXF7: &str = "r1b1r1k1/1p3ppp/1p3n2/5P2/1q2pQ2/1B2B3/P1P3PP/1R3RK1 w - - 2 19";

    #[test]
    fn a_piece_safe_where_it_stands_is_not_doomed() {
        // Every square the bishop can go to loses it (a4/c4 to the queen, d5 to the knight, e6 to
        // the f7 pawn, f7 to the king), but it is safe on b3: the reference's safe squares hold b3.
        let p = pos(DISCOVERED_BXF7);
        assert_eq!(
            reference_safe_squares(&p, Square::B3),
            squares(&[Square::B3])
        );
        assert!(!has_reference_safe_square(&p, Square::B3));
        let (p, m) = mv(DISCOVERED_BXF7, "b3f7");
        let moved_only = |own: bool| BrilliantConfig {
            ignored_threats: false,
            left_en_prise: false,
            ref_safe_square_own: own,
            ..Default::default()
        };
        let bishop = Some(Sacrifice {
            square: Square::F7,
            role: Role::Bishop,
            see_gain: 300,
            kind: SacrificeKind::Moved,
        });
        assert_eq!(
            sacrifice(&p, m, &moved_only(true), false, None, &[], false),
            bishop
        );
        // Counting only the squares it could go to, the bishop looked doomed: no sacrifice.
        assert_eq!(
            sacrifice(&p, m, &moved_only(false), false, None, &[], false),
            None
        );
        // In a high-rated game the discovered attack on the queen makes it a disguised trade.
        assert_eq!(
            sacrifice(&p, m, &moved_only(true), true, None, &[], false),
            None
        );
    }

    #[test]
    fn reference_safe_squares_match_the_reference_table() {
        // Values read from the reference's own table for these positions.
        let p = pos(DISCOVERED_BXF7);
        use Square::*;
        assert_eq!(
            reference_safe_squares(&p, B1),
            squares(&[A1, B1, C1, D1, E1, B2])
        );
        assert_eq!(reference_safe_squares(&p, E3), squares(&[C1, D2, F2, E3]));
        assert_eq!(
            reference_safe_squares(&p, F4),
            squares(&[F2, G3, F4, H4, G5, C7])
        );
        // A pawn has its single push, not its double one.
        assert_eq!(reference_safe_squares(&p, G2), squares(&[G2, G3]));
        let after = pos("r1b1r1k1/1p3Bpp/1p3n2/5P2/1q2pQ2/4B3/P1P3PP/1R3RK1 b - - 0 19");
        // The queen is attacked by the rook: its own square is not safe.
        assert_eq!(
            reference_safe_squares(&after, B4),
            squares(&[A3, C3, A4, A5, E7, F8])
        );
        assert_eq!(reference_safe_squares(&after, E8), squares(&[E7, D8, F8]));
        // A king in check: only the squares the other side does not attack.
        assert_eq!(reference_safe_squares(&after, G8), squares(&[F7, F8, H8]));
        // En passant counts for the side to move.
        let ep = pos("r1b1kb1r/4qp2/p2p3p/BppP2p1/3Np1P1/1BP4P/P1P1QP2/RN3RK1 w kq c6 0 15");
        assert_eq!(reference_safe_squares(&ep, D5), squares(&[D5, C6]));
        // A king may not step next to the other king.
        let kings = pos("8/p4ppk/7p/5K2/1p6/8/8/3q4 b - - 1 44");
        assert_eq!(reference_safe_squares(&kings, H7), squares(&[H7, G8, H8]));
    }

    #[test]
    fn only_safe_square_follows_the_reference_table() {
        // The e5 pawn is attacked; e4 is its only safe square (pawns count).
        let (p, m) = mv(
            "r1bq1rk1/1ppp1pb1/p1n2np1/4p3/2P5/1P2PN2/PB1PBPP1/RN1QK2R b KQ - 1 9",
            "e5e4",
        );
        assert!(reference_only_safe_square(&p, m));
        assert!(!is_only_safe_square(&p, m), "the legacy rule skips pawns");
        // The h8 bishop is attacked by the queen; taking it on e5 is its only safe square, an even
        // trade at worst (dxe5 wins the bishop back for the queen).
        let (p, m) = mv(
            "r4k1B/ppp5/3p2p1/2bPqb2/2P5/5R2/P5PP/R6K w - - 1 23",
            "h8e5",
        );
        assert!(reference_only_safe_square(&p, m));
        assert!(
            !is_only_safe_square(&p, m),
            "the legacy rule calls a trade unsafe"
        );
        // A piece that is safe where it stands has a second safe square: its own.
        let (p, m) = mv("1r2k3/8/8/8/8/8/B7/4K3 w - - 0 1", "a2b1");
        assert!(!reference_only_safe_square(&p, m));
        // Still the only safe square once it is attacked.
        let (p, m) = mv("1r2k3/8/8/8/8/1p6/B7/4K3 w - - 0 1", "a2b1");
        assert!(reference_only_safe_square(&p, m));
    }

    #[test]
    fn a_threatened_piece_moved_out_of_check_is_no_sacrifice() {
        // White is in check from the g4 bishop and takes it with the queen the bishop attacked; the
        // queen then stands en prise on g4. The king in check counts among the threatened pieces.
        let fen = "r4rk1/ppp2pp1/7p/2N1p2Q/4N1bP/8/PP2KPq1/n7 w - - 2 19";
        let (p, m) = mv(fen, "h5g4");
        let cfg = |king: bool| BrilliantConfig {
            ignored_threats: false,
            left_en_prise: false,
            ref_threatened_king: king,
            ..Default::default()
        };
        assert_eq!(sacrifice(&p, m, &cfg(true), false, None, &[], false), None);
        assert_eq!(
            sacrifice(&p, m, &cfg(false), false, None, &[], false).map(|s| s.role),
            Some(Role::Queen)
        );
    }
}
