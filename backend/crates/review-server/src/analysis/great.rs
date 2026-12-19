//! The reference's Great Find tests (libcee 4.10.36 `node_lib`), read on the review's primary line
//! through a move: the game's plies up to it, the move, then the review's main line after it.
//!
//! - The free-piece events (`FREE_PIECE`, `QUASI_FREE_PIECE`, `is_free_piece`): the move takes a
//!   piece the opponent cannot win back on even terms, or a defended piece worth more than the
//!   capturer, and the capture is significant (it is what the tactical sequence wins) or takes the
//!   piece the opponent just left on an unsafe square.
//! - The recapture tests: `is_recapture` (an earlier capture on the same square in the move's
//!   critical sequence), `IMMEDIATE_RECAPTURE` and `EQUAL_TRADE_SEQUENCE`.
//! - `removes_attacker_to_self`: the move takes a piece that threatened the moving piece.
//! - The wins-material sequence and its event (`wins_material_sequence`, `WINS_MATERIAL`,
//!   `material_gain_in_sequence`, `won_piece`).
//!
//! Checked against the reference's own code (libcee 4.10.36 run in an emulator on 240 calibration
//! games, 19,451 moves, on the reference's own lines): every fact here matches on every move,
//! except where the reference extends the move's sequence to the end of a fork, skewer,
//! multi-attack or trapped-piece attack the move starts (25 moves). That extension is not
//! modelled: its builders (`TargetFanProfile`, `sequence_end`) were not decoded. Nor is
//! `is_tactic`, which only decides a capture of a hung piece that is not significant: it was false
//! on all 119 such moves.

use shakmaty::{Bitboard, Chess, Color, Move, Position, Role, Square};

use super::detectors::{
    THREAT_CP, critical_or_threat, has_strong_threat, history_ply, line_plies,
    reference_safe_squares, see_threateners, stable_sequence,
};
use super::see::reference as see;
use crate::board;

/// The review's primary line through a move: the game's plies before it (`earlier`, oldest first,
/// as position before and move), the move, then the main line after it.
pub struct PrimaryLine<'a> {
    earlier: &'a [(Chess, Move)],
    before: &'a Chess,
    /// The move (with the positions around it), then the plies of the main line after it.
    tail: Vec<(Chess, Move, Chess)>,
}

/// A ply of a line: the position before it, its move and the position after it.
type PlyRef<'b> = (&'b Chess, Move, &'b Chess);

impl<'a> PrimaryLine<'a> {
    /// The line through `m` played from `before`, after the game's plies `earlier`, followed by
    /// `after_line` (UCI, from the position after the move; it stops at the first move that does
    /// not parse).
    pub fn new(
        earlier: &'a [(Chess, Move)],
        before: &'a Chess,
        m: Move,
        after_line: &[String],
    ) -> Self {
        let mut after = before.clone();
        after.play_unchecked(m);
        let mut tail = vec![(before.clone(), m, after.clone())];
        tail.extend(line_plies(&after, after_line));
        Self {
            earlier,
            before,
            tail,
        }
    }

    /// Number of plies on the line.
    fn len(&self) -> usize {
        self.earlier.len() + self.tail.len()
    }

    /// The index of the move among the plies.
    fn at(&self) -> usize {
        self.earlier.len()
    }

    /// Ply `j` of the line.
    fn ply(&self, j: usize) -> PlyRef<'_> {
        history_ply(self.earlier, self.before, &self.tail, j)
    }

    fn mv(&self) -> Move {
        self.tail[0].1
    }

    fn after(&self) -> &Chess {
        &self.tail[0].2
    }

    /// The position at item `t` (before ply `t`, so after ply `t - 1`).
    fn position(&self, t: usize) -> &Chess {
        if t < self.len() {
            self.ply(t).0
        } else {
            self.ply(t - 1).2
        }
    }

    /// The move's stable sequence with `critical` deciding each ply: its first and last item (the
    /// plies it holds are `first..last`). Item 0 counts as critical when `first_critical`.
    fn sequence(
        &self,
        first_critical: bool,
        critical: impl Fn(PlyRef<'_>) -> bool,
    ) -> (usize, usize) {
        stable_sequence(self.at() + 1, self.len(), first_critical, |j| {
            critical(self.ply(j))
        })
    }

    /// `primary_line_sequence<StableSequence<is_critical>>`: the run of captures, checks, check
    /// evasions and promotions around the move.
    fn critical_sequence(&self) -> (usize, usize) {
        self.sequence(false, |(b, m, a)| is_critical(b, m, a))
    }

    /// `wins_material_sequence`: the stable sequence of critical or threat plies around the move
    /// (without the extension to the end of a fork or skewer the move starts).
    fn wins_material_sequence(&self) -> (usize, usize) {
        let first = has_strong_threat(self.position(0));
        self.sequence(first, |(b, m, a)| is_critical_or_threat(b, m, a))
    }

    /// The captures of plies `first..last`, each piece known by where it stood at item `first`.
    fn captures(&self, first: usize, last: usize) -> Vec<Taken> {
        self.line_material(first, last).0
    }

    /// The captures (as [`Self::captures`]) and the promotions (key, colour, new role) of plies
    /// `first..last`.
    fn line_material(&self, first: usize, last: usize) -> (Vec<Taken>, Vec<(Square, Color, Role)>) {
        // Where each piece standing at item `first` is now, by its key (its square then).
        let mut at: [Option<Square>; 64] = [None; 64];
        for sq in self.position(first).board().occupied() {
            at[sq as usize] = Some(sq);
        }
        let mut promoted: [Option<(usize, Role)>; 64] = [None; 64];
        let start = self.position(first).board().clone();
        let mut out = Vec::new();
        let mut promotions = Vec::new();
        for j in first..last {
            let (b, m, _) = self.ply(j);
            let mover = b.turn();
            if m.is_capture() {
                let cap = board::captured_square(m);
                if let Some(key) = at[cap as usize].take() {
                    out.push(Taken {
                        key,
                        color: mover.other(),
                        role_at_start: start.role_at(key).unwrap_or(Role::Pawn),
                        ply: j,
                        promoted: promoted[key as usize],
                    });
                }
            }
            match m {
                Move::Castle { king, rook } => {
                    let back = king.rank();
                    let (k_to, r_to) = if rook.file() > king.file() {
                        (shakmaty::File::G, shakmaty::File::F)
                    } else {
                        (shakmaty::File::C, shakmaty::File::D)
                    };
                    let (kk, rk) = (at[king as usize].take(), at[rook as usize].take());
                    at[Square::from_coords(k_to, back) as usize] = kk;
                    at[Square::from_coords(r_to, back) as usize] = rk;
                }
                _ => {
                    if let Some(from) = m.from() {
                        let key = at[from as usize].take();
                        if let (Some(k), Some(role)) = (key, m.promotion()) {
                            promoted[k as usize] = Some((j, role));
                            promotions.push((k, mover, role));
                        }
                        at[m.to() as usize] = key;
                    }
                }
            }
        }
        (out, promotions)
    }

    /// `hist_line_lib::material_gain` of plies `first..last` for `gainer` (raw): what it takes less
    /// what it loses (a piece promoted on the line is worth a pawn when taken), less the value of
    /// each piece the other side promoted to that is still on the board at the end
    /// (`promotion_gain`).
    fn material_gain(&self, first: usize, last: usize, gainer: Color) -> i32 {
        let (taken, promotions) = self.line_material(first, last);
        let mut gain = 0;
        for t in &taken {
            let worth = see::value(t.role_at_start);
            gain += if t.color == gainer { -worth } else { worth };
        }
        for (key, color, role) in promotions {
            if color != gainer && !taken.iter().any(|t| t.key == key) {
                gain -= see::value(role);
            }
        }
        gain
    }

    /// `material_gain_pawn_tension_adjusted` of plies `first..last`: below a pawn counts as
    /// nothing, and so does exactly one pawn left in pawn tension at the end.
    fn material_gain_adjusted(&self, first: usize, last: usize, gainer: Color) -> i32 {
        let gain = self.material_gain(first, last, gainer);
        if gain < see::value(Role::Pawn)
            || (gain == see::value(Role::Pawn) && leaves_pawn_tension(self.position(last), gainer))
        {
            0
        } else {
            gain
        }
    }

    /// `hist_line_lib::won_piece` of plies `first..last` for `mover`.
    fn won_piece(&self, first: usize, last: usize, mover: Color) -> Option<Taken> {
        won_piece(&netted_captures(&self.captures(first, last), last), mover)
    }

    /// The role of piece `t` at item `item`.
    fn role_at(t: &Taken, item: usize) -> Role {
        match t.promoted {
            Some((p, role)) if p < item => role,
            _ => t.role_at_start,
        }
    }
}

/// `hist_line_lib::leaves_pawn_tension`: at the end of a line, a pawn of `color` stands
/// SEE-threatened with an enemy pawn among its threateners (a pawn pinned to its king off the line
/// of the capture threatens nothing).
fn leaves_pawn_tension(end: &Chess, color: Color) -> bool {
    let b = end.board();
    (b.pawns() & b.by_color(color))
        .into_iter()
        .any(|sq| (see_threateners(b, sq) & b.pawns()).any())
}

/// A piece taken on a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Taken {
    /// Where it stood at the line's first item (its identity).
    key: Square,
    color: Color,
    /// Its role at the line's first item.
    role_at_start: Role,
    /// The ply that took it.
    ply: usize,
    /// It promoted on the line: the ply and the new role.
    promoted: Option<(usize, Role)>,
}

/// `hist_line_lib::netted_captures` (all squares): the pieces taken of each colour (index 0 White,
/// 1 Black), trades taken out. A minor piece taken right after another minor piece is a trade and
/// both are left out, unless the next capture takes a piece of the second one's type. Then each
/// Black piece cancels the first White piece of its type, then the first of its value. Each list is
/// sorted by value (stably), so the last is the most valuable. `last` is the line's last item: a
/// capture's followers count only up to it.
fn netted_captures(taken: &[Taken], last: usize) -> [Vec<Taken>; 2] {
    let at_ply = |j: usize| taken.iter().find(|t| t.ply == j);
    let mut lists: [Vec<Taken>; 2] = [Vec::new(), Vec::new()];
    let mut skip_until = 0;
    for t in taken {
        if t.ply < skip_until {
            continue;
        }
        // The ply's item is `t.ply + 1`; the next two plies exist while their items are <= last.
        let next = (t.ply + 2 <= last).then(|| at_ply(t.ply + 1)).flatten();
        let after_next = (t.ply + 3 <= last).then(|| at_ply(t.ply + 2)).flatten();
        if let Some(n1) = next
            && see::value(t.role_at_start) == 300
            && see::value(n1.role_at_start) == 300
            && after_next.is_none_or(|n2| n2.role_at_start != n1.role_at_start)
        {
            skip_until = t.ply + 2;
            continue;
        }
        lists[color_index(t.color)].push(*t);
    }
    let [mut white, mut black] = lists;
    net_pieces(&mut black, &mut white, |t| t.role_at_start as i32);
    net_pieces(&mut black, &mut white, |t| see::value(t.role_at_start));
    white.sort_by_key(|t| see::value(t.role_at_start));
    black.sort_by_key(|t| see::value(t.role_at_start));
    [white, black]
}

fn color_index(c: Color) -> usize {
    match c {
        Color::White => 0,
        Color::Black => 1,
    }
}

/// `hist_line_lib::net_pieces`: each piece of `a`, in order, cancels the first piece of `b` with the
/// same `key`.
fn net_pieces(a: &mut Vec<Taken>, b: &mut Vec<Taken>, key: impl Fn(&Taken) -> i32) {
    let mut i = 0;
    while i < a.len() {
        match b.iter().position(|x| key(x) == key(&a[i])) {
            Some(j) => {
                a.remove(i);
                b.remove(j);
            }
            None => i += 1,
        }
    }
}

/// `hist_line_lib::won_piece`: the most valuable piece `mover` won, after the trades are taken out.
/// None when it won nothing, when the trade was a minor piece for a rook (or two minors for a rook,
/// two rooks for a queen), or when `mover` gave up two or more pieces, not all pawns, unless they
/// were two minor pieces for a queen.
fn won_piece(netted: &[Vec<Taken>; 2], mover: Color) -> Option<Taken> {
    let ours = &netted[color_index(mover)];
    let theirs = &netted[color_index(mover.other())];
    let won = *theirs.last()?;
    let minors = |l: &[Taken]| {
        l.iter()
            .filter(|t| matches!(t.role_at_start, Role::Knight | Role::Bishop))
            .count()
    };
    let rooks = theirs
        .iter()
        .filter(|t| t.role_at_start == Role::Rook)
        .count();
    let our_top = ours.last().map(|t| t.role_at_start);
    let exchange = minors(ours) == 1 && won.role_at_start == Role::Rook;
    let minors_for_rook = minors(theirs) == 2 && our_top == Some(Role::Rook);
    let rooks_for_queen = rooks == 2 && our_top == Some(Role::Queen);
    let minors_for_queen = minors(ours) == 2 && won.role_at_start == Role::Queen;
    if exchange || minors_for_rook || rooks_for_queen {
        return None;
    }
    (minors_for_queen || our_top == Some(Role::Pawn) || ours.len() <= 1).then_some(won)
}

/// The reference's `is_critical` for one ply: it captures, gives check, answers a check or
/// promotes.
pub fn is_critical(before: &Chess, m: Move, after: &Chess) -> bool {
    m.is_capture() || m.is_promotion() || after.is_check() || before.is_check()
}

/// The reference's `is_critical_or_threat` for one ply ([`critical_or_threat`]), with its threat
/// table's en passant capture: a pawn that has just moved two squares, where an enemy pawn may take
/// it en passant, stands threatened, so its move is no retreat (`after_retreat`).
fn is_critical_or_threat(before: &Chess, m: Move, after: &Chess) -> bool {
    if !critical_or_threat(before, m, after) {
        return false;
    }
    if is_critical(before, m, after) || has_strong_threat(after) {
        return true;
    }
    // Only the retreat holds.
    !(m.role() == Role::Pawn
        && m.from().is_some_and(|f| f.distance(m.to()) == 2)
        && after.ep_square(shakmaty::EnPassantMode::Legal).is_some())
}

/// What the reference's Great Find reads about a move on its primary line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GreatFacts {
    /// `is_free_piece`: a `FREE_PIECE` or `QUASI_FREE_PIECE` event.
    pub free_piece: bool,
    /// `is_recapture`: an earlier capture on the same square in the move's critical sequence.
    pub recapture: bool,
    /// `IMMEDIATE_RECAPTURE` on a safe square (`OBVIOUS_RECAPTURE` without its best-move test).
    pub safe_immediate_recapture: bool,
    /// `EQUAL_TRADE_SEQUENCE` on the move.
    pub equal_trade: bool,
    /// `removes_attacker_to_self`.
    pub removes_attacker: bool,
    /// `WINS_MATERIAL`: the move's sequence gains material, and the piece it wins (if one) was on
    /// the board before the move.
    pub wins_material: bool,
    /// `material_gain_in_sequence`.
    pub sequence_gain: i32,
    /// The ply where the wins-material sequence starts (`wins_material_sequence`'s first item):
    /// the same side's moves from there on are the ones `is_any_previous_move_in_sequence_wins_material`
    /// reads.
    pub sequence_first_ply: usize,
}

/// The opponent's previous move as the hung-piece test reads it: the position before it and the
/// move.
pub type ParentMove<'b> = Option<(&'b Chess, Move)>;

/// The reference's Great facts of the move on `line`. `parent` is the opponent's previous move.
pub fn great_facts(line: &PrimaryLine<'_>, parent: ParentMove<'_>) -> GreatFacts {
    let m = line.mv();
    let mover = line.before.turn();
    let n = line.at();
    let (wf, wl) = line.wins_material_sequence();
    let sequence_gain = line.material_gain_adjusted(wf, wl, mover);
    let won = line.won_piece(wf, wl, mover);
    let recapture = is_recapture(line);
    let free_piece = {
        let free = captures_free_piece(line.before, m, line.after());
        let quasi = !free && captures_quasi_free_piece(line.before, m);
        (free || quasi)
            && (is_significant_capture(line, recapture, wl, sequence_gain, won)
                || captures_hung_piece(parent, m))
    };
    GreatFacts {
        free_piece,
        recapture,
        safe_immediate_recapture: parent
            .is_some_and(|(_, p)| p.is_capture() && m.is_capture() && m.to() == p.to())
            && is_safe(line.before, m),
        equal_trade: equal_trade_in(line, (wf, wl)),
        removes_attacker: removes_attacker_to_self(line.before, m),
        wins_material: sequence_gain >= 1 && won.is_none_or(|w| w.ply >= n),
        sequence_gain,
        sequence_first_ply: wf,
    }
}

/// `EQUAL_TRADE_SEQUENCE` on the move of `line`: it captures, the main line's next move captures
/// too, and the move's wins-material sequence nets nothing.
pub fn equal_trade_sequence(line: &PrimaryLine<'_>) -> bool {
    equal_trade_in(line, line.wins_material_sequence())
}

fn equal_trade_in(line: &PrimaryLine<'_>, (wf, wl): (usize, usize)) -> bool {
    // `is_on_recapture_line` holds for every capture: the move is in its own critical sequence.
    line.mv().is_capture()
        && next_move_captures(line)
        && line.material_gain(wf, wl, line.before.turn()) == 0
}

/// The main line's next move after the move of `line` captures (`primary_continuation(n, 1)`).
pub fn next_move_captures(line: &PrimaryLine<'_>) -> bool {
    line.tail.get(1).is_some_and(|(_, r, _)| r.is_capture())
}

/// `node_lib::is_recapture`: the move captures, and its critical sequence holds an earlier capture
/// on the same square (`State::cap_square`: where the capturing piece lands, en passant too).
fn is_recapture(line: &PrimaryLine<'_>) -> bool {
    let m = line.mv();
    if !m.is_capture() {
        return false;
    }
    let (first, _) = line.critical_sequence();
    (first..line.at()).any(|j| {
        let (_, p, _) = line.ply(j);
        p.is_capture() && p.to() == m.to()
    })
}

/// `node_lib::is_safe`: the moved piece lands on one of its safe squares. Castling never does: the
/// reference writes it as the king taking its rook, a square that is not among the king's.
pub fn is_safe(before: &Chess, m: Move) -> bool {
    match m {
        Move::Castle { .. } => false,
        _ => m
            .from()
            .is_some_and(|from| reference_safe_squares(before, from).contains(m.to())),
    }
}

/// The value the reference gives the piece that stands on `to` after the move (a promotion is its
/// new piece).
fn moved_value(m: Move) -> i32 {
    see::value(m.promotion().unwrap_or(m.role()))
}

/// `node_lib::captures_free_piece`: the move captures; its piece is not SEE-threatened where it
/// lands; if the opponent has an attacker there that is not pinned to its king, their least
/// valuable attacker is worth more than the moved piece; and in the position before, the moving
/// piece SEE-threatened the piece it takes.
pub fn captures_free_piece(before: &Chess, m: Move, after: &Chess) -> bool {
    let Some(from) = m.from().filter(|_| m.is_capture()) else {
        return false;
    };
    let to = m.to();
    let ab = after.board();
    if !see_threateners(ab, to).is_empty() {
        return false;
    }
    let them = before.turn().other();
    let attackers = ab.attacks_to(to, them, ab.occupied()) & ab.by_color(them);
    let unpinned = attackers
        .into_iter()
        .filter(|&a| !crate::coach::facts::is_absolutely_pinned(ab, a))
        .count();
    if unpinned > 0 {
        let least = attackers
            .into_iter()
            .filter_map(|a| ab.role_at(a))
            .map(see::value)
            .min()
            .unwrap_or(i32::MAX);
        if moved_value(m) >= least {
            return false;
        }
    }
    threatens_taken(before, m, from)
}

/// The moving piece SEE-threatened the piece it takes, in the position before (`see_threats_from`).
/// The reference's threat table counts a capture en passant, read on the square the pawn lands on.
fn threatens_taken(before: &Chess, m: Move, from: Square) -> bool {
    if m.is_en_passant() {
        return en_passant_gain(before, m) >= THREAT_CP;
    }
    see_threateners(before.board(), board::captured_square(m)).contains(from)
}

/// What the capture en passant `m` wins: the pawn it takes, less what the other side then wins by
/// exchange on the square the capturing pawn lands on.
fn en_passant_gain(before: &Chess, m: Move) -> i32 {
    let (Some(from), to) = (m.from(), m.to()) else {
        return 0;
    };
    let b = before.board();
    let Some(pawn) = b.piece_at(from) else {
        return 0;
    };
    let mut nb = b.clone();
    nb.discard_piece_at(from);
    nb.discard_piece_at(Square::from_coords(to.file(), from.rank()));
    nb.set_piece_at(to, pawn);
    see::value(Role::Pawn) - see::see_after(&nb, to, pawn.color.other(), Some(from)).max(0)
}

/// The pieces of `color` that defend `sq` (attack it and may move there: a piece pinned to its king
/// only along the pin line).
fn defenders(b: &shakmaty::Board, sq: Square, color: Color) -> Bitboard {
    let king = b.king_of(color);
    (b.attacks_to(sq, color, b.occupied()) & b.by_color(color))
        .into_iter()
        .filter(|&d| {
            !crate::coach::facts::is_absolutely_pinned(b, d)
                || king.is_some_and(|k| shakmaty::attacks::aligned(d, sq, k))
        })
        .collect()
}

/// `node_lib::captures_underprotected_piece`: the move takes a piece that stood SEE-threatened and
/// defended (by a piece free to take back), and the moving piece was one of its SEE-threateners. A
/// piece whose only attacker of its side is its king (`is_defended_by_king_only`) does not count;
/// that test reads every attacker, a pinned one too.
fn captures_underprotected_piece(before: &Chess, m: Move) -> bool {
    let Some(from) = m.from().filter(|_| m.is_capture()) else {
        return false;
    };
    let b = before.board();
    let sq = board::captured_square(m);
    let Some(target) = b.piece_at(sq) else {
        return false;
    };
    let attackers = b.attacks_to(sq, target.color, b.occupied()) & b.by_color(target.color);
    let king_only = attackers
        == b.king_of(target.color)
            .map_or(Bitboard::EMPTY, Bitboard::from_square);
    !defenders(b, sq, target.color).is_empty() && !king_only && threatens_taken(before, m, from)
}

/// `node_lib::captures_quasi_free_piece`: an underprotected piece worth more than the moved piece.
pub fn captures_quasi_free_piece(before: &Chess, m: Move) -> bool {
    captures_underprotected_piece(before, m)
        && m.capture().is_some_and(|c| see::value(c) > moved_value(m))
}

/// `node_lib::captures_hung_piece`: the move takes the piece the opponent just moved (the rook,
/// after castling) where it does not stand safely.
fn captures_hung_piece(parent: ParentMove<'_>, m: Move) -> bool {
    let Some((grand, p)) = parent else {
        return false;
    };
    if !m.is_capture() || m.is_castle() {
        return false;
    }
    let landed = match p {
        Move::Castle { king, rook } => {
            let file = if rook.file() > king.file() {
                shakmaty::File::F
            } else {
                shakmaty::File::D
            };
            Square::from_coords(file, king.rank())
        }
        other => other.to(),
    };
    m.to() == landed && !is_safe(grand, p)
}

/// `node_lib::is_significant_capture`: the move captures and does not recapture, its capture is
/// what the move's sequence wins (the piece taken is worth at least half of what the sequence
/// gains, unless the sequence wins a piece taken by the move itself or one gone by then, or one
/// worth no more), and the piece won from the move on (if one) is worth the same as the piece
/// taken.
fn is_significant_capture(
    line: &PrimaryLine<'_>,
    recapture: bool,
    wl: usize,
    gain: i32,
    won: Option<Taken>,
) -> bool {
    let m = line.mv();
    let Some(taken) = m.capture().map(see::value) else {
        return false;
    };
    if recapture {
        return false;
    }
    let n = line.at();
    // Whether the half-value test applies: nothing won, or a piece still on the board after the
    // move and worth more than the one taken.
    let half_test = match won {
        None => true,
        Some(w) => w.ply > n && taken < see::value(PrimaryLine::role_at(&w, n + 1)),
    };
    if half_test && taken * 2 < gain {
        return false;
    }
    match line.won_piece(n, wl, line.before.turn()) {
        None => true,
        Some(w) => see::value(PrimaryLine::role_at(&w, n)) == taken,
    }
}

/// `node_lib::removes_attacker_to_self`: the move takes a piece that SEE-threatened the moving
/// piece where it stood.
pub fn removes_attacker_to_self(before: &Chess, m: Move) -> bool {
    match m.from() {
        Some(from) if m.is_capture() && !m.is_castle() => {
            see_threateners(before.board(), from).contains(board::captured_square(m))
        }
        _ => false,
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

    fn mv(p: &Chess, uci: &str) -> Move {
        board::parse_uci(p, uci).unwrap()
    }

    fn line(moves: &[&str]) -> Vec<String> {
        moves.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The game plies of `moves` from `fen`, and the position after them.
    fn plies(fen: &str, moves: &[&str]) -> (Vec<(Chess, Move)>, Chess) {
        let mut p = pos(fen);
        let mut out = Vec::new();
        for u in moves {
            let m = mv(&p, u);
            out.push((p.clone(), m));
            p.play_unchecked(m);
        }
        (out, p)
    }

    #[test]
    fn taking_en_passant_takes_a_free_pawn() {
        // ...d7-d5 beside the e5 pawn: exd6 takes it, and nothing attacks d6.
        let p = pos("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 2");
        let m = mv(&p, "e5d6");
        let mut a = p.clone();
        a.play_unchecked(m);
        assert!(m.is_en_passant());
        assert!(captures_free_piece(&p, m, &a));
    }

    #[test]
    fn a_defender_pinned_to_its_king_does_not_defend() {
        // Nxe5: the c6 knight defends e5 but is pinned by the b5 bishop, so the pawn is simply
        // undefended, not underprotected.
        let p = pos("r1bqk2r/ppp2ppp/2n2n2/1B1pp3/4P3/P1P2N2/2PP1PPP/R1BQK2R w KQkq - 0 7");
        let m = mv(&p, "f3e5");
        assert!(!captures_underprotected_piece(&p, m));
        let e5 = Square::E5;
        assert!(defenders(p.board(), e5, Color::Black).is_empty());
        // Without the bishop the knight defends it.
        let p = pos("r1bqk2r/ppp2ppp/2n2n2/3pp3/4P3/P1P2N2/2PP1PPP/R1BQK2R w KQkq - 0 7");
        assert!(defenders(p.board(), e5, Color::Black).contains(Square::C6));
    }

    #[test]
    fn a_pinned_pawn_leaves_no_pawn_tension() {
        // The c6 pawn could take on d5, but the c2 queen pins it to the c7 king.
        assert!(!leaves_pawn_tension(
            &pos("8/2k5/2p5/3P4/8/8/2Q5/4K3 w - - 0 1"),
            Color::White
        ));
        assert!(leaves_pawn_tension(
            &pos("8/2k5/2p5/3P4/8/8/8/4K3 w - - 0 1"),
            Color::White
        ));
    }

    #[test]
    fn a_promoted_piece_taken_back_gains_nothing() {
        // Kg2 b1=Q Rxb1: the new queen is taken, so Black's promotion counts for nothing, and the
        // queen taken is worth the pawn it was.
        let p = pos("7k/8/8/8/8/8/1p6/R6K w - - 0 1");
        let m = mv(&p, "h1g2");
        let l = PrimaryLine::new(&[], &p, m, &line(&["b2b1q", "a1b1"]));
        assert_eq!(l.material_gain(0, 3, Color::White), 100);
        // Without the capture the queen stays: Black gains its whole value.
        let l = PrimaryLine::new(&[], &p, m, &line(&["b2b1q", "g2f2"]));
        assert_eq!(l.material_gain(0, 3, Color::White), -900);
    }

    #[test]
    fn taking_back_where_an_en_passant_capture_landed_is_a_recapture() {
        // ...d5 exd6 (en passant) cxd6: the c7 pawn takes back on d6.
        let (earlier, p) = plies("4k3/2pp4/8/4P3/8/8/8/4K3 b - - 0 1", &["d7d5", "e5d6"]);
        let m = mv(&p, "c7d6");
        let l = PrimaryLine::new(&earlier, &p, m, &line(&["e1e2"]));
        assert!(is_recapture(&l));
    }

    #[test]
    fn a_two_square_push_that_can_be_taken_en_passant_is_no_retreat() {
        // The c8 rook threatens the c2 pawn; c2-c4 puts it beside the b4 pawn, which can take it
        // en passant, so the pawn has not escaped.
        let p = pos("2r2rk1/6p1/b4p1p/p2Pp3/Pp6/1P4P1/nBP2PBP/3RR1K1 w - - 1 25");
        let m = mv(&p, "c2c4");
        let mut a = p.clone();
        a.play_unchecked(m);
        assert!(critical_or_threat(&p, m, &a));
        assert!(!is_critical_or_threat(&p, m, &a));
    }

    #[test]
    fn an_undefended_piece_is_free_and_a_defended_one_is_not() {
        // Rxd5: the knight is undefended.
        let p = pos("4k3/8/8/3n4/8/8/8/3RK3 w - - 0 1");
        let m = mv(&p, "d1d5");
        let mut a = p.clone();
        a.play_unchecked(m);
        assert!(captures_free_piece(&p, m, &a));
        // Defended by the e6 pawn: the rook would be lost.
        let p = pos("4k3/8/4p3/3n4/8/8/8/3RK3 w - - 0 1");
        let m = mv(&p, "d1d5");
        let mut a = p.clone();
        a.play_unchecked(m);
        assert!(!captures_free_piece(&p, m, &a));
    }

    #[test]
    fn a_defended_rook_taken_by_a_knight_is_quasi_free() {
        // Nxd5: the rook is defended by the e6 pawn, but worth more than the knight.
        let p = pos("4k3/8/4p3/3r4/8/4N3/8/4K3 w - - 0 1");
        let m = mv(&p, "e3d5");
        assert!(captures_quasi_free_piece(&p, m));
        // A pawn defended by a pawn is worth less than the knight.
        let p = pos("4k3/8/4p3/3p4/8/4N3/8/4K3 w - - 0 1");
        assert!(!captures_quasi_free_piece(&p, mv(&p, "e3d5")));
    }

    #[test]
    fn taking_back_on_the_same_square_is_a_recapture() {
        // 1.e4 d5 2.exd5 Qxd5: the queen takes back on d5.
        let start = Chess::default();
        let mut earlier = Vec::new();
        let mut p = start.clone();
        for u in ["e2e4", "d7d5", "e4d5"] {
            let m = mv(&p, u);
            earlier.push((p.clone(), m));
            p.play_unchecked(m);
        }
        let m = mv(&p, "d8d5");
        let l = PrimaryLine::new(&earlier, &p, m, &line(&["b1c3"]));
        assert!(is_recapture(&l));
        // 2.exd5 itself is the first capture there.
        let p2 = earlier[2].0.clone();
        let l = PrimaryLine::new(&earlier[..2], &p2, earlier[2].1, &line(&["d8d5"]));
        assert!(!is_recapture(&l));
    }

    #[test]
    fn won_piece_is_the_most_valuable_piece_won_net() {
        let t = |ply, color, role| Taken {
            key: Square::A1,
            color,
            role_at_start: role,
            ply,
            promoted: None,
        };
        // White wins a knight for nothing.
        let n = netted_captures(&[t(0, Color::Black, Role::Knight)], 2);
        assert_eq!(
            won_piece(&n, Color::White).map(|w| w.role_at_start),
            Some(Role::Knight)
        );
        // A rook for a bishop is the exchange, not a piece.
        let n = netted_captures(
            &[
                t(0, Color::Black, Role::Rook),
                t(1, Color::White, Role::Bishop),
            ],
            3,
        );
        assert_eq!(won_piece(&n, Color::White), None);
        // A knight for a bishop is a trade: nothing is won.
        let n = netted_captures(
            &[
                t(0, Color::Black, Role::Knight),
                t(1, Color::White, Role::Bishop),
            ],
            3,
        );
        assert!(n[0].is_empty() && n[1].is_empty());
    }

    #[test]
    fn a_free_knight_wins_material_in_its_sequence() {
        // 1.Rxd5 wins the undefended knight; the line goes on quietly.
        let p = pos("4k3/8/8/3n4/8/8/8/3RK3 w - - 0 1");
        let m = mv(&p, "d1d5");
        let l = PrimaryLine::new(&[], &p, m, &line(&["e8e7", "e1e2"]));
        let f = great_facts(&l, None);
        assert!(f.wins_material);
        assert_eq!(f.sequence_gain, 300);
        assert!(f.free_piece);
        assert!(!f.recapture);
    }

    #[test]
    fn taking_the_attacker_removes_it() {
        // The b4 bishop threatens the c3 knight, not the a3 pawn (the b2 pawn defends it): axb4
        // takes no attacker of the pawn.
        let p = pos("4k3/8/8/8/1b6/P1N5/1P6/4K3 w - - 0 1");
        assert!(!removes_attacker_to_self(&p, mv(&p, "a3b4")));
        // The d5 knight threatens the undefended c3 knight, which takes it.
        let p = pos("4k3/8/8/3n4/8/2N5/8/4K3 w - - 0 1");
        assert!(removes_attacker_to_self(&p, mv(&p, "c3d5")));
    }

    #[test]
    fn an_even_trade_on_the_line_is_an_equal_trade_sequence() {
        // Nxd5 exd5: knight for knight, the line takes back at once.
        let p = pos("4k3/8/4p3/3n4/8/2N5/8/4K3 w - - 0 1");
        let m = mv(&p, "c3d5");
        let l = PrimaryLine::new(&[], &p, m, &line(&["e6d5", "e1e2"]));
        assert!(equal_trade_sequence(&l));
        assert!(next_move_captures(&l));
        // With a quiet reply it is not.
        let l = PrimaryLine::new(&[], &p, m, &line(&["e8d7", "e1e2"]));
        assert!(!equal_trade_sequence(&l));
    }
}
