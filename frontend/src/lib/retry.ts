import type { CoachEvent } from "../api/generated/CoachEvent";
import type { Eval } from "../api/generated/Eval";
import type { GeometryView } from "../api/generated/GeometryView";
import type { MoveRef } from "../api/generated/MoveRef";
import type { PlyReview } from "../api/generated/PlyReview";
import type { Side } from "../api/generated/Side";
import type { Tag } from "../api/generated/Tag";
import { kingSquare, uciSquares } from "./fen";
import { tagWords } from "./tags";

/* ------------------------------------------------------------------ accepting a move */

/** Retry accepts moves this close to the best in expected points, as lichess does. */
export const RETRY_TOLERANCE = 0.04;

/** The backend's expected-points curve (`cp_to_expected_points`), from White's view. */
export function cpToExpectedPoints(cp: number, rating: number): number {
  const slope = 0.004 * ((rating * 0.0685 - 12) / 100);
  return 1 / (1 + Math.exp(-slope * cp));
}

/** Expected points of `side` for an evaluation (White's view). */
export function expectedPointsFor(ev: Eval, side: Side, rating: number): number {
  const white = ev.kind === "mate" ? (ev.winner === "white" ? 1 : 0) : cpToExpectedPoints(ev.cp, rating);
  return side === "white" ? white : 1 - white;
}

export interface RetryAnswer {
  move: MoveRef;
  /** The engine's top move, rather than one close enough to it. */
  best: boolean;
}

/**
 * Judges a retry attempt (a dragged piece, `from` → `to`). Accepts the best move, or an
 * engine line's first move that keeps the mover within RETRY_TOLERANCE of the best.
 * Moves outside the engine lines cannot be judged and are rejected.
 */
export function judgeRetry(ply: PlyReview, rating: number, from: string, to: string): RetryAnswer | null {
  const best = ply.best_move;
  if (!best) return null;
  const uci = `${from}${to}`;
  if (best.uci.startsWith(uci)) return { move: best, best: true };
  const line = ply.lines.find((l) => l.moves[0]?.uci.startsWith(uci));
  const move = line?.moves[0];
  if (!line || !move) return null;
  const bestLine = ply.lines.find((l) => l.moves[0]?.uci === best.uci);
  const bestEp = bestLine ? expectedPointsFor(bestLine.eval, ply.mover, rating) : ply.ep_best;
  const ep = expectedPointsFor(line.eval, ply.mover, rating);
  return bestEp - ep <= RETRY_TOLERANCE ? { move, best: false } : null;
}

/* ------------------------------------------------------------------ hint ladder
 *
 * A retry asks for the move the player missed. The hints go from the idea to the place to the
 * piece, so each one leaves less to find, and none names the move:
 *   1. the goal: what the position offers or demands ("You can win material here.");
 *   2. where: the motif and the squares it is about ("Look for a fork. The highlighted pieces are
 *      its targets.");
 *   3. which piece: the best move's piece is highlighted.
 * The goal is read from the coach's events, by what matters most: a mate, then winning material,
 * then a threat to meet, then a tactic, a trade, and last a quieter improvement.
 */

/** One step of the retry hint ladder; after the last one, the move itself is revealed. */
export interface HintRung {
  kind: "goal" | "area" | "piece";
  text: string;
  /** Squares lit on the board while the hint shows (none for the goal). */
  squares: string[];
}

/** What the best move is about, as the hints tell it. */
export type HintStory = "mate" | "win" | "defend" | "tactic" | "sacrifice" | "trade" | "improve" | "avoid" | "none";

const MATE_TAGS: ReadonlySet<Tag> = new Set(["back_rank_mate", "checkmate", "forced_mate"]);
/** Tags that win material by themselves. */
const WINNING_TAGS: ReadonlySet<Tag> = new Set(["free_piece", "wins_trade", "trapped_piece", "material_gain"]);
const TACTIC_TAGS: ReadonlySet<Tag> = new Set([
  "double_check",
  "royal_fork",
  "fork",
  "discovered_check",
  "discovered_attack",
  "skewer",
  "exploits_pin",
  "pin",
  "removes_defender",
  "overloaded",
  "attraction",
  "promotion",
]);
const SACRIFICE_TAGS: ReadonlySet<Tag> = new Set(["sacrifice", "offers_piece"]);
const DEFENCE_TAGS: ReadonlySet<Tag> = new Set(["defends_piece", "escapes_threat", "counter_threat"]);
const CHECK_TAGS: ReadonlySet<Tag> = new Set(["blocks_check", "evades_check"]);
const TRADE_TAGS: ReadonlySet<Tag> = new Set(["equal_trade", "offers_trade", "recapture"]);
/** The played move's own errors that describe the position before it (a threat it ignored). */
const THREAT_ERRORS: ReadonlySet<Tag> = new Set(["ignores_threat", "did_not_recapture", "moves_pinned_piece"]);

const SQUARE = /^[a-h][1-8]$/;

/** Squares an event is about: what is attacked, pinned or defended, not where the move goes. */
export function geometryTargets(g: GeometryView): string[] {
  switch (g.kind) {
    case "fan":
      return g.targets;
    case "converging":
      return [g.target];
    case "x_ray":
      return [g.front, g.behind];
    case "triangle":
      return [g.defended, g.defender];
    case "relation":
      return [g.to];
    case "squares":
      return g.squares;
    default:
      return [];
  }
}

const isMisses = (e: CoachEvent) => e.chain[0] === "misses" || e.chain[0] === "misses_same";
const winsMaterial = (e: CoachEvent) => e.chain.includes("wins_material") || (e.gain_cp ?? 0) > 0 || WINNING_TAGS.has(e.tag);

/** Tactics a player knows by name, said as such in a threat ("a fork"); others say what they win. */
const NAMED_TACTICS: ReadonlySet<Tag> = new Set([
  "double_check",
  "royal_fork",
  "fork",
  "discovered_check",
  "discovered_attack",
  "skewer",
  "exploits_pin",
  "pin",
]);

/** The opponent's idea, as "they're threatening …" says it. */
function threatWords(e: CoachEvent): string {
  if (NAMED_TACTICS.has(e.tag)) return tagWords(e.tag).one;
  if (winsMaterial(e) || TRADE_TAGS.has(e.tag) || TACTIC_TAGS.has(e.tag)) return "to win material";
  return tagWords(e.tag).one;
}

/**
 * The event the hints are built from, and what it makes the best move about. The best move's own
 * ideas (MISSES events) come first, by importance; then what the played move did wrong.
 */
export function hintStory(ply: PlyReview): { story: HintStory; event: CoachEvent | null } {
  const events = ply.coach?.events ?? [];
  const ours = events.filter((e) => isMisses(e) && e.actor === ply.mover && !e.chain.includes("prevents"));
  // The best move stopping the opponent's idea: the event is theirs.
  const stops = events.filter((e) => isMisses(e) && e.chain.includes("prevents"));
  const pick = (story: HintStory, test: (e: CoachEvent) => boolean, from = ours) => {
    const e = from.find(test);
    return e ? { story, event: e } : null;
  };
  return (
    pick("mate", (e) => MATE_TAGS.has(e.tag)) ??
    pick("defend", (e) => MATE_TAGS.has(e.tag), stops) ??
    pick("win", (e) => winsMaterial(e) && !SACRIFICE_TAGS.has(e.tag) && !TRADE_TAGS.has(e.tag)) ??
    pick("defend", () => true, stops) ??
    pick("defend", (e) => CHECK_TAGS.has(e.tag) || DEFENCE_TAGS.has(e.tag)) ??
    pick("defend", (e) => e.chain[0] === "base" && e.actor === ply.mover && THREAT_ERRORS.has(e.tag), events) ??
    pick("sacrifice", (e) => SACRIFICE_TAGS.has(e.tag)) ??
    pick("tactic", (e) => TACTIC_TAGS.has(e.tag)) ??
    pick("trade", (e) => TRADE_TAGS.has(e.tag)) ??
    pick("improve", (e) => e.tag !== "only_move" && e.tag !== "slide") ??
    pick("avoid", (e) => e.chain[0] === "permits" && e.actor !== ply.mover, events) ?? { story: "none", event: null }
  );
}

/** The event the hints are built from (see `hintStory`). */
export function hintEvent(ply: PlyReview): CoachEvent | null {
  return hintStory(ply).event;
}

/** "Start by looking at captures." from the best move's SAN, which says what kind of move it is. */
function firstLook(san: string): string {
  if (san.includes("+") || san.includes("#")) return " Start by looking at checks.";
  if (san.includes("x")) return " Start by looking at captures.";
  return "";
}

function winText(e: CoachEvent): string {
  const gain = e.gain_cp ?? 0;
  if (gain >= 50 && gain < 150) return "You can win a pawn here.";
  if (gain >= 150 && gain < 250) return "You can win two pawns here.";
  if (e.tag === "free_piece") return "Something is there for the taking.";
  if (e.tag === "trapped_piece") return "One of their pieces is trapped.";
  return "You can win material here.";
}

/** A quieter best move's goal, by its idea. */
function improveText(tag: Tag): string {
  if (tag.startsWith("castles_") || tag.startsWith("prepares_to_castle")) return "Your king would be safer castled.";
  if (tag === "creates_luft") return "Give your king a square to escape to.";
  if (tag.startsWith("develops") || tag === "connects_rooks" || tag === "fianchetto" || tag === "prepares_bishop_development")
    return "Bring another piece into the game.";
  if (["puts_pawn_in_center", "strikes_at_center", "central_break", "prepares_central_push", "attacks_pawn_chain"].includes(tag))
    return "Fight for the centre.";
  if (tag.includes("passed_pawn")) return "Your passed pawn wants to move.";
  if (tag === "king_activity") return "Bring your king into the game.";
  if (tag === "gains_tempo" || tag === "kicks") return "Attack something, and gain time while it moves.";
  if (tag === "forces_doubled_pawns" || tag === "forces_isolated_pawn") return "You can damage their pawns.";
  return "No tactic needed: find a better square for one of your pieces.";
}

function goal(story: HintStory, e: CoachEvent | null, ply: PlyReview, played: string): string {
  const best = ply.best_move?.san ?? "";
  switch (story) {
    case "mate":
      return `${e?.mate_in ? `There's a forced mate in ${e.mate_in}.` : "There's a checkmate here."}${firstLook(best)}`;
    case "win":
      return `${winText(e!)}${firstLook(best)}`;
    case "defend":
      if (e && CHECK_TAGS.has(e.tag)) return "You're in check. Find the best way out.";
      if (e && e.chain.includes("prevents")) {
        if (MATE_TAGS.has(e.tag)) return "They're threatening mate. Stop it.";
        return `They're threatening ${threatWords(e)}. Stop it.`;
      }
      if (e?.tag === "did_not_recapture") return "Material is out of balance. Can you win it back?";
      if (e?.tag === "moves_pinned_piece") return "One of your pieces is pinned. Mind what it shields.";
      return "One of your pieces is under attack.";
    case "sacrifice":
      return "There's a strong move here, even though it gives up material.";
    case "tactic":
      return `There's a tactic here.${firstLook(best)}`;
    case "trade":
      return "A trade is the best way forward here.";
    case "improve":
      return improveText(e!.tag);
    case "avoid":
      if (MATE_TAGS.has(e!.tag)) return `After ${played}, they have a mate. Find a move that stops it.`;
      if (NAMED_TACTICS.has(e!.tag)) return `After ${played}, they have ${tagWords(e!.tag).one}. Find a move that doesn't allow it.`;
      return `After ${played}, they can win material. Find a move that keeps it safe.`;
    case "none":
      return best.includes("+") ? "Look for a check." : best.includes("x") ? "Look for a capture." : "There's a better move here. Look at every piece.";
  }
}

/** The second hint: the motif, and the squares it is about. Null when the squares would say nothing. */
function area(story: HintStory, e: CoachEvent | null, ply: PlyReview): HintRung | null {
  if (!e) return null;
  const them = ply.mover === "white" ? "black" : "white";
  const targets = [...new Set(geometryTargets(e.geometry))].filter((s) => SQUARE.test(s));
  const w = tagWords(e.tag);
  const these = (n: number) => (n > 1 ? "The highlighted pieces are" : "The highlighted piece is");
  switch (story) {
    case "mate": {
      const king = kingSquare(ply.fen_before, them);
      if (!king) return null;
      return { kind: "area", squares: [king], text: e.tag === "back_rank_mate" ? "Their king is stuck on the back rank." : "Go after the highlighted king." };
    }
    case "win":
    case "tactic":
      if (targets.length === 0) return null;
      if (WINNING_TAGS.has(e.tag)) return { kind: "area", squares: targets, text: `${these(targets.length)} yours to win.` };
      return { kind: "area", squares: targets, text: `Look for ${w.one}. ${targets.length > 1 ? "The highlighted pieces are its targets." : "The highlighted piece is its target."}` };
    case "sacrifice": {
      const square = e.square && SQUARE.test(e.square) ? e.square : null;
      return square ? { kind: "area", squares: [square], text: "The sacrifice is on the highlighted square." } : null;
    }
    case "defend":
      if (CHECK_TAGS.has(e.tag)) return null;
      if (MATE_TAGS.has(e.tag)) {
        const king = kingSquare(ply.fen_before, ply.mover);
        return king ? { kind: "area", squares: [king], text: "Your king is the target. Cover it." } : null;
      }
      if (targets.length === 0) return null;
      if (e.chain.includes("prevents"))
        return { kind: "area", squares: targets, text: `${these(targets.length)} what they're after.` };
      return { kind: "area", squares: targets, text: `${these(targets.length)} in danger.` };
    case "trade":
      return targets.length ? { kind: "area", squares: targets, text: `${these(targets.length)} worth trading.` } : null;
    case "avoid":
      if (targets.length === 0) return null;
      return { kind: "area", squares: targets, text: `${these(targets.length)} what they would ${NAMED_TACTICS.has(e.tag) ? "hit" : "win"}.` };
    default:
      return null;
  }
}

/**
 * Hints for finding the best move, gentlest first (see above). `played` is the move the player
 * chose instead, as it is written ("Nf3").
 */
export function hintLadder(ply: PlyReview): HintRung[] {
  const { story, event } = hintStory(ply);
  const rungs: HintRung[] = [{ kind: "goal", text: goal(story, event, ply, ply.san), squares: [] }];
  const where = area(story, event, ply);
  if (where) rungs.push(where);
  const from = ply.best_move ? uciSquares(ply.best_move.uci)?.from : undefined;
  if (from && !(where && where.squares.length === 1 && where.squares[0] === from)) {
    rungs.push({ kind: "piece", squares: [from], text: "The highlighted piece is the one to move." });
  }
  return ply.best_move ? rungs : [];
}

/** What the hint button does next, after `shown` rungs: give another hint or reveal the move. */
export function hintStep(shown: number, ladder: HintRung[]): { label: string; reveal: boolean; left: number } {
  const left = Math.max(0, ladder.length - shown);
  return left > 0 ? { label: "Hint", reveal: false, left } : { label: "Show", reveal: true, left: 0 };
}

/** How close a wrong retry attempt was: the move played in the game, a near miss, or simply not it. */
export function attemptVerdict(ply: PlyReview, rating: number, from: string, to: string): "played" | "close" | "wrong" {
  const uci = `${from}${to}`;
  if (ply.uci.startsWith(uci)) return "played";
  const line = ply.lines.find((l) => l.moves[0]?.uci.startsWith(uci));
  if (!line) return "wrong";
  const best = ply.lines.find((l) => l.moves[0]?.uci === ply.best_move?.uci);
  const bestEp = best ? expectedPointsFor(best.eval, ply.mover, rating) : ply.ep_best;
  return bestEp - expectedPointsFor(line.eval, ply.mover, rating) <= 0.1 ? "close" : "wrong";
}

/**
 * Where the coach explains the best move: its sentence about the best move's idea, and the line
 * that shows it, when the note has them. Shown once the retry is solved.
 */
export function bestMoveExplanation(ply: PlyReview): { sentence: number | null; line: number | null } {
  const note = ply.coach;
  if (!note) return { sentence: null, line: null };
  const event = hintEvent(ply);
  const about = (i: number | null) => {
    const e = i == null ? undefined : note.events[i];
    return !!e && isMisses(e);
  };
  // The hints' own event first, else any sentence the coach says about the best move.
  const own = event && isMisses(event) ? note.events.indexOf(event) : -1;
  const pick = <T extends { event: number | null }>(items: T[]) => {
    const i = own >= 0 ? items.findIndex((s) => s.event === own) : -1;
    const j = i >= 0 ? i : items.findIndex((s) => about(s.event));
    return j >= 0 ? j : null;
  };
  return { sentence: pick(note.sentences), line: pick(note.show_lines) };
}
