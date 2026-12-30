// The review screen's state and behaviour, shared by the desktop layout (ReviewScreen) and the
// mobile one (mobile/MobileReview): the shown position, navigation, sidelines, retries, coach lines,
// sounds, and the board decorations and coach panel content they produce.
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { ArrowKind } from "../api/generated/ArrowKind";
import type { Classification } from "../api/generated/Classification";
import type { Eval } from "../api/generated/Eval";
import type { MoveRef } from "../api/generated/MoveRef";
import type { ReviewResult } from "../api/generated/ReviewResult";
import type { Sentence } from "../api/generated/Sentence";
import type { Side } from "../api/generated/Side";
import { useLiveEngine } from "./useLiveEngine";
import { branchLines, useSidelineJudge } from "./useSidelineJudge";
import { canPlay, ending, legalTargets, lineMoves, needsPromotion, playMove, type Ending, type PlayedMove, type PromotionPiece } from "../lib/chess";
import { clocksAt } from "../lib/clock";
import { LEARNABLE, coachMessage, coachMood, moveArrows, playerName } from "../lib/coach";
import { back, inSideline, listedBranch, nextMoves, play, sidelineOf, type BoardState, type Explored } from "../lib/explore";
import { kingSquare, kingSquareToMove, uciSquares } from "../lib/fen";
import { CLASSIFICATIONS, formatEvalPill, moveNumberLabel } from "../lib/format";
import { reviewHash } from "../lib/hash";
import { materialFromFen } from "../lib/material";
import { attemptVerdict, bestMoveExplanation, expectedPointsFor, hintLadder, hintStep, judgeRetry, type RetryAnswer } from "../lib/retry";
import { fenAt, nextPlyAt, plyAt, stepFiltered, type MoveFilter } from "../lib/review";
import { moveSound, navigationSounds, playSounds, retrySound, sanFlags, sidelineSounds } from "../lib/sound";
import type { Arrow, BoardBadge, BoardEndMark, BoardMoves, BoardPromotion } from "../components/BoardView";
import { ClassificationIcon } from "../components/ClassificationIcon";
import {
  CoachBubble,
  CoachSentence,
  EvalPill,
  MoveVerdict,
  ShowLineMoves,
  type CoachAction,
  type FragmentMarking,
  type FragmentRef,
  type LinePreview,
} from "../components/Coach";
import { Icons } from "../components/icons";
import { San } from "../components/PieceIcon";

export interface ReviewControllerOptions {
  review: ReviewResult;
  /** The review's id on the server (sideline moves are judged against it). */
  reviewId: string;
  /** The move to open the review at (from the URL after a reload); null opens the report. */
  initialPly?: number | null;
  /** Keep the shown move in the URL hash, so a reload returns to it (the desktop page). */
  syncUrl?: boolean;
}

/** What the coach panel shows, which also decides the buttons offered under it. */
export type CoachKind = "start" | "move" | "retry" | "line" | "sideline" | "preview";

/** The coach panel's content: the speech bubble, and the actions offered with it. */
export interface CoachView {
  kind: CoachKind;
  bubble: ReactNode;
  actions: CoachAction[];
}

type Mode = "report" | "review";

interface Retry {
  /** Ply whose position is being retried. */
  ply: number;
  status: "trying" | "wrong" | "correct" | "revealed";
  /** SAN of the last wrong attempt when the engine lines know it. */
  attempt: string | null;
  /** How the last wrong attempt compares: the game's own move, a near miss, or not it. */
  verdict: "played" | "close" | "wrong" | null;
  /** Wrong attempts so far (each one restarts the board's shake). */
  tries: number;
  /** Rungs of the hint ladder shown so far. */
  hint: number;
  /** The accepted move once solved: the best move, or one close enough to it. */
  answer: RetryAnswer | null;
}

/** A marked sentence fragment, tied to the move whose sentence it is. */
type Mark = FragmentRef & { ply: number };

const BEST_ARROW = "rgba(129, 182, 76, 0.9)";
const SUGGEST_ARROW = "rgba(92, 139, 176, 0.85)";
const PREVIEW_TINT = "rgba(255, 196, 64, 0.5)";
const HINT_SQUARE: CSSProperties = { boxShadow: "inset 0 0 0 4px rgba(255, 196, 64, 0.95)", background: "rgba(255, 196, 64, 0.25)" };
/** The retry's last hint: the piece to move, in white so it shows on either square colour. */
const PIECE_SQUARE: CSSProperties = { boxShadow: "inset 0 0 0 4px rgba(255, 255, 255, 0.95)", background: "rgba(255, 196, 64, 0.45)" };
const MARK_SQUARE: CSSProperties = { boxShadow: "inset 0 0 0 4px rgba(250, 65, 45, 0.8)", background: "rgba(250, 65, 45, 0.2)" };
const NO_SENTENCES: Sentence[] = [];
/**
 * Moves whose badge plays the lit-square entrance: the square lights up in the
 * class colour, the icon grows in its middle with the class name over it, then flies to the corner.
 */
const ANIMATED_BADGES = new Set<Classification>(["brilliant", "great_find", "tricky"]);
const ENDINGS: Record<Ending, string> = {
  checkmate: "Checkmate.",
  stalemate: "Stalemate: a draw.",
  insufficient_material: "Neither side can mate: a draw.",
  fifty_moves: "Fifty moves without a capture or pawn move: either side can claim a draw.",
};
/** Pause between moves when a coach line plays itself. */
const LINE_STEP_MS = 1400;
const COACH_ARROW: Record<ArrowKind, string> = {
  move: "rgba(255, 164, 89, 0.9)",
  attack: "rgba(250, 65, 45, 0.85)",
  defence: SUGGEST_ARROW,
  best: BEST_ARROW,
};

/** Input types that take no text, so the board keys still apply while one has focus. */
const KEYLESS_INPUTS = new Set(["checkbox", "radio", "button", "submit", "reset"]);

/**
 * Whether a key press belongs to a text field rather than the board. A focused switch or menu (after a
 * click on "Engine arrow" or "Step through") must not swallow ← →, or the arrows stop working.
 */
function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable || target.tagName === "TEXTAREA") return true;
  return target instanceof HTMLInputElement && !KEYLESS_INPUTS.has(target.type);
}

function loadFlag(key: string, fallback: boolean): boolean {
  try {
    const v = localStorage.getItem(key);
    return v == null ? fallback : v === "1";
  } catch {
    return fallback;
  }
}

function saveFlag(key: string, value: boolean) {
  try {
    localStorage.setItem(key, value ? "1" : "0");
  } catch {
    // Storage may be unavailable (private mode); the setting just won't persist.
  }
}

/** The kings of a final position: the winner's crown. */
function crownMark(fen: string, winner: Side): BoardEndMark[] {
  const square = kingSquare(fen, winner);
  return square ? [{ square, mark: "winner" }] : [];
}

/** The kings of a checkmate: the mated king (the side to move) and the winner's crown. */
function mateMarks(fen: string): BoardEndMark[] {
  const mated: Side = fen.split(" ")[1] === "b" ? "black" : "white";
  const square = kingSquare(fen, mated);
  return [...(square ? [{ square, mark: "checkmate" as const }] : []), ...crownMark(fen, mated === "white" ? "black" : "white")];
}

function tint(color: string, pct: number): CSSProperties {
  return { background: `color-mix(in srgb, ${color} ${pct}%, transparent)` };
}

export function useReviewController({ review, reviewId, initialPly = null, syncUrl = true }: ReviewControllerOptions) {
  const total = review.plies.length;
  // The side that won, when the game was decided (a crown on its king at the end).
  const winner: Side | null = review.game.result === "1-0" ? "white" : review.game.result === "0-1" ? "black" : null;
  const [mode, setMode] = useState<Mode>(initialPly === null ? "report" : "review");
  const [ply, setPly] = useState(() => Math.max(0, Math.min(total, initialPly ?? 0)));
  // The reader's own side is at the bottom (White when no side was chosen); the
  // flip button turns the board from there.
  const home: Side = review.settings.player_side ?? "white";
  const [flipped, setFlipped] = useState(false);
  const bottom: Side = flipped === (home === "white") ? "black" : "white";
  const boardFlipped = bottom === "black";
  const [filter, setFilter] = useState<MoveFilter>("all");
  const [preview, setPreview] = useState<LinePreview | null>(null);
  const [retry, setRetry] = useState<Retry | null>(null);
  // On by default.
  const [showSuggestion, setShowSuggestion] = useState(() => loadFlag("review.engineArrow", true));
  // The live engine's lines while exploring. They are off until the reader asks for them.
  const [engineLines, setEngineLines] = useState(() => loadFlag("review.engineLines", false));
  const [soundOn, setSoundOn] = useState(() => loadFlag("review.sound", true));
  const [playing, setPlaying] = useState(false);
  const [linePlaying, setLinePlaying] = useState(false);
  const [hovered, setHovered] = useState<Mark | null>(null);
  const [pinned, setPinned] = useState<Mark | null>(null);
  /** Every line the reader explored, kept for the session (docs/explore-mode.md §5.2). */
  const [explored, setExplored] = useState<Explored>({});
  /** The explored move shown, as a path down `explored[ply]`; empty on a game position. */
  const [path, setPath] = useState<number[]>([]);
  /** The variation picker, open on this continuation of the shown move. */
  const [choice, setChoice] = useState<number | null>(null);
  /** A pawn move waiting for its promotion piece. */
  const [promotion, setPromotion] = useState<{ from: string; to: string } | null>(null);
  /** The game ply last sounded (docs/sound.md). */
  const lastPly = useRef(ply);

  // Every game navigation leaves the sideline; the lines explored stay listed.
  const go = useCallback(
    (target: number) => {
      setPreview(null);
      setLinePlaying(false);
      setRetry(null);
      setPinned(null);
      setHovered(null);
      setPath([]);
      setChoice(null);
      setPromotion(null);
      setPly(Math.max(0, Math.min(total, target)));
    },
    [total],
  );

  const board: BoardState = useMemo(() => ({ ply, path, explored }), [ply, path, explored]);
  const sideline = useMemo(() => sidelineOf(board), [board]);
  // The game ply whose explored lines the move list shows, and the moves → can go to in a sideline.
  const listed = listedBranch(board);
  const choices = nextMoves(board);

  const current = plyAt(review, ply);
  const next = nextPlyAt(review, ply);
  // The sideline move shown, when the board is inside the sideline rather than at its branch.
  const shownMove = sideline && sideline.cursor > 0 ? sideline.moves[sideline.cursor - 1] : undefined;
  const shownEnd = shownMove ? ending(shownMove.fen) : null;
  // A finished game needs no engine; a claimable fifty-move draw is still played on.
  const shownOver = !!shownEnd && shownEnd !== "fifty_moves";
  // The position the shown sideline move was played from: the branch (a game position) or the
  // sideline move before it.
  const shownFrom =
    sideline && shownMove
      ? sideline.cursor > 1
        ? sideline.moves[sideline.cursor - 2]!.fen
        : fenAt(review, sideline.fromPly)
      : null;
  // The browser engine searches sideline positions only, and the position each sideline move was
  // played from, so the move can be judged on one engine's lines (docs/explore-mode.md §5.4–5.5).
  // The coach's threat searches, as the review made them (its config), let the move be explained too.
  const coachSearches = useMemo(
    () =>
      shownMove
        ? {
            playedUci: shownMove.uci,
            depth: review.config.coach.threat_search_depth,
            best: review.config.coach.best_threat_search,
          }
        : null,
    [shownMove, review.config.coach.threat_search_depth, review.config.coach.best_threat_search],
  );
  // A sideline's first move is judged on the review's lines of the game position it is played
  // from, so the browser does not search that position, and the coach's best move is the review's.
  const branch = sideline && sideline.cursor === 1 ? branchLines(review, sideline.fromPly) : null;
  const known =
    branch && shownMove ? { best: branch[0]!.pv[0]!, weighed: branch.some((l) => l.pv[0] === shownMove.uci) } : null;
  const live = useLiveEngine(
    shownMove && !shownOver ? shownMove.fen : null,
    shownFrom,
    review,
    review.game.chess960,
    coachSearches,
    known,
  );
  const liveLines = live.analysis?.lines ?? [];
  const { judgedOf, unavailable: judgeUnavailable } = useSidelineJudge(reviewId, review, sideline, live, shownOver);
  const shownJudged = sideline && shownMove ? judgedOf(sideline.fromPly, sideline.moves.slice(0, sideline.cursor)) : undefined;
  const shownClass = shownJudged?.judgement.classification ?? null;
  const shownMover: Side = shownFrom?.split(" ")[1] === "b" ? "black" : "white";
  // The coach's note for the shown sideline move (docs/explore-mode.md §5.5).
  const shownSentences = shownJudged?.judgement.coach.sentences ?? NO_SENTENCES;
  const liveBest = liveLines[0]?.moves[0];

  // The coach's lines for the move shown: the explored move's, from its judgement, or the game move's.
  const coachLines = shownMove ? shownJudged?.judgement.coach.show_lines : current?.coach?.show_lines;
  const showLine = preview?.source === "coach" ? coachLines?.[preview.line] : undefined;
  const previewLine: MoveRef[] | undefined = useMemo(() => {
    if (!preview) return undefined;
    if (preview.source === "coach") return showLine?.moves;
    return (preview.source === "alternatives" ? current?.lines : next?.lines)?.[preview.line]?.moves;
  }, [preview, showLine, current, next]);
  const previewMove = preview && preview.move >= 0 ? previewLine?.[preview.move] : undefined;
  const previewing = !!preview && !!previewLine && (!!previewMove || !!showLine);

  const openShowLine = (index: number) => {
    setPlaying(false);
    setRetry(null);
    setPreview({ source: "coach", line: index, move: -1 });
    setLinePlaying(true);
  };
  const closePreview = () => {
    setPreview(null);
    setLinePlaying(false);
  };

  // Sentence fragments marked on the board (only those of the move shown).
  const ofCurrent = (m: Mark | null): FragmentRef | null => (m && current && m.ply === current.ply ? m : null);
  const marking: FragmentMarking | undefined = current
    ? {
        active: ofCurrent(hovered) ?? ofCurrent(pinned),
        pinned: ofCurrent(pinned),
        onHover: (ref) => setHovered(ref ? { ...ref, ply: current.ply } : null),
        onToggle: (ref) =>
          setPinned((p) => (p && p.ply === current.ply && p.sentence === ref.sentence && p.fragment === ref.fragment ? null : { ...ref, ply: current.ply })),
      }
    : undefined;
  const markedFragment = marking?.active
    ? current?.coach?.sentences[marking.active.sentence]?.fragments[marking.active.fragment]
    : undefined;

  const step = useCallback(
    (dir: 1 | -1) => {
      if (filter === "all") return go(ply + dir);
      const target = stepFiltered(review, ply, dir, filter);
      if (target !== null) go(target);
    },
    [filter, go, ply, review],
  );

  /**
   * Shows explored move `to` (a path down the lines branching at game ply `fromPly`; empty for that
   * game position), with the sideline's sound: one step back plays the move taken back, anything
   * else the move arrived at (docs/sound.md).
   */
  const showPath = useCallback(
    (fromPly: number, to: number[]) => {
      setChoice(null);
      setPromotion(null);
      setPreview(null);
      setLinePlaying(false);
      const here = fromPly === ply;
      if (here && to.join() === path.join()) return;
      const stepBack = here && to.length === path.length - 1 && to.every((i, k) => i === path[k]);
      const moves = sidelineOf({ ply: fromPly, path: stepBack ? path : to, explored })?.moves ?? [];
      if (soundOn) playSounds(sidelineSounds(moves, stepBack ? path.length : 0, to.length));
      if (!here) {
        // From the game move the lines replace: the game steps back to their branch without its sound.
        lastPly.current = fromPly;
        go(fromPly);
      }
      setPath(to);
    },
    [ply, path, explored, soundOn, go],
  );
  const closeChoice = useCallback(() => setChoice(null), []);

  /**
   * ← / → and the nav buttons. On a game position they step through the
   * game, even where lines were explored. In a sideline they walk it: back from its first move is
   * its branch (a game position), forward follows the shown move's line and stops at its end. Where
   * variations were played after the shown move, → (`choose`) opens the picker instead.
   */
  const stepBoard = useCallback(
    (dir: 1 | -1, choose = false) => {
      setChoice(null);
      if (dir === -1) {
        const prev = back(board);
        return prev ? showPath(ply, prev.path) : step(-1);
      }
      const options = nextMoves(board);
      if (!options) return step(1);
      if (options.length > 1 && choose) setChoice(0);
      else if (options.length) showPath(ply, [...path, 0]);
    },
    [board, ply, path, showPath, step],
  );

  const advance = useCallback(() => {
    if (ply >= total) {
      setMode("report");
      return;
    }
    step(1);
  }, [ply, total, step]);

  // Autoplay through the game.
  useEffect(() => {
    if (!playing) return;
    if (ply >= total) {
      setPlaying(false);
      return;
    }
    const t = setTimeout(() => go(ply + 1), 1000);
    return () => clearTimeout(t);
  }, [playing, ply, total, go]);

  const stepPreview = useCallback(
    (dir: 1 | -1) => {
      if (!preview || !previewLine) return;
      const m = preview.move + dir;
      // A coach line starts at its start position (-1) and stays open until hidden.
      const first = preview.source === "coach" ? -1 : 0;
      if (m < first) {
        if (preview.source !== "coach") setPreview(null);
      } else if (m < previewLine.length) setPreview({ ...preview, move: m });
    },
    [preview, previewLine],
  );

  // A coach line plays itself move by move until paused or finished.
  const lineMove = preview?.source === "coach" ? preview.move : null;
  const lineLength = showLine?.moves.length ?? 0;
  useEffect(() => {
    if (!linePlaying || lineMove === null) return;
    if (lineMove + 1 >= lineLength) {
      setLinePlaying(false);
      return;
    }
    const t = setTimeout(() => setPreview((p) => (p && p.source === "coach" ? { ...p, move: p.move + 1 } : p)), lineMove < 0 ? 700 : LINE_STEP_MS);
    return () => clearTimeout(t);
  }, [linePlaying, lineMove, lineLength]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (isTyping(e.target) || e.altKey || e.ctrlKey || e.metaKey) return;
      // A focused menu keeps ↑ ↓ for its options.
      if ((e.key === "ArrowUp" || e.key === "ArrowDown") && e.target instanceof HTMLSelectElement) return;
      // The variation picker takes ↑ ↓ → and Enter; any other key closes it and acts as usual.
      if (choice !== null) {
        const options = nextMoves(board) ?? [];
        if (e.key === "ArrowUp" || e.key === "ArrowDown") {
          const i = choice + (e.key === "ArrowUp" ? -1 : 1);
          if (options[i]) setChoice(i);
          e.preventDefault();
          return;
        }
        if (e.key === "ArrowRight" || e.key === "Enter") {
          if (options[choice]) showPath(ply, [...path, choice]);
          e.preventDefault();
          return;
        }
        setChoice(null);
        if (e.key === "Escape") {
          e.preventDefault();
          return;
        }
      }
      if (preview && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
        setLinePlaying(false);
        stepPreview(e.key === "ArrowRight" ? 1 : -1);
      } else if (e.key === "ArrowLeft") {
        setMode("review");
        stepBoard(-1);
      } else if (e.key === "ArrowRight") {
        setMode("review");
        stepBoard(1, true);
      } else if (e.key === "Home" || e.key === "End" || e.key === "ArrowUp" || e.key === "ArrowDown") {
        // ↑ and ↓ go to the start and the end; Home and End too.
        setMode("review");
        go(e.key === "Home" || e.key === "ArrowUp" ? 0 : total);
      } else if (e.key === "f") setFlipped((f) => !f);
      else if (e.key === "Escape") {
        // A promotion choice is taken back first, then a line being replayed is hidden, then the
        // sideline is left for its branch position.
        if (promotion) setPromotion(null);
        else if (sideline && !preview) go(sideline.fromPly);
        else {
          setPreview(null);
          setLinePlaying(false);
          setRetry(null);
          setPinned(null);
        }
      } else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [go, stepBoard, stepPreview, showPath, preview, promotion, sideline, total, choice, board, ply, path]);

  // The move shown is kept in the URL, so a reload returns to it.
  useEffect(() => {
    if (syncUrl) window.history.replaceState(null, "", reviewHash(reviewId, mode === "review" ? ply : null));
  }, [syncUrl, reviewId, mode, ply]);

  // Board sounds when the game moves (rules in docs/sound.md).
  useEffect(() => {
    const from = lastPly.current;
    lastPly.current = ply;
    // Older servers leave player_side out when no side was chosen.
    if (soundOn) playSounds(navigationSounds(review.plies, from, ply, review.settings.player_side ?? null));
  }, [ply, review, soundOn]);

  const lastPreview = useRef(previewMove);
  useEffect(() => {
    const before = lastPreview.current;
    lastPreview.current = previewMove;
    if (soundOn && previewMove && previewMove !== before) playSounds([moveSound(sanFlags(previewMove.san))]);
  }, [previewMove, soundOn]);

  const canRetry = !!current?.best_move && current.show_best_move && !current.played_is_best;
  const activeRetry = retry && current && retry.ply === current.ply && current.best_move ? retry : null;
  const bestMove = current?.best_move ?? null;
  const retrySolved = activeRetry && (activeRetry.status === "correct" || activeRetry.status === "revealed");

  const showBest = () => {
    if (!current) return;
    const i = current.lines.findIndex((l) => l.moves[0]?.uci === current.best_move?.uci);
    setRetry(null);
    setPreview(i >= 0 ? { source: "alternatives", line: i, move: 0 } : null);
  };

  const ladder = useMemo(() => (current ? hintLadder(current) : []), [current]);

  const onRetryDrop = (from: string, to: string): boolean => {
    if (!current?.best_move || !activeRetry) return false;
    const answer = judgeRetry(current, review.rating_used, from, to);
    if (answer) {
      if (soundOn) playSounds([moveSound(sanFlags(answer.move.san)), retrySound(answer.best ? "best" : "excellent")]);
      setRetry({ ...activeRetry, status: "correct", attempt: null, answer });
      return true;
    }
    // Not observed in the reference client, which sounds only the finished retry.
    if (soundOn) playSounds(["incorrect"]);
    const uci = `${from}${to}`;
    const known = current.lines.find((l) => l.moves[0]?.uci.startsWith(uci))?.moves[0]?.san ?? null;
    setRetry({
      ...activeRetry,
      status: "wrong",
      attempt: known ?? (current.uci.startsWith(uci) ? current.san : null),
      verdict: attemptVerdict(current, review.rating_used, from, to),
      tries: activeRetry.tries + 1,
    });
    return false;
  };

  /* ---------------------------------------------------------------- board */

  // The move a solved retry shows: the one found, or the best move when revealed.
  const solvedMove = retrySolved ? (activeRetry?.answer?.move ?? bestMove) : null;

  const displayFen = activeRetry
    ? (solvedMove?.fen ?? current?.fen_before ?? fenAt(review, ply))
    : showLine && previewing
      ? (previewMove?.fen ?? showLine.start_fen)
      : (shownMove?.fen ?? previewMove?.fen ?? fenAt(review, ply));
  const toMove: Side = displayFen.split(" ")[1] === "b" ? "black" : "white";

  /**
   * Plays moves from the shown position (or `from`), one after another: the game's own move follows
   * the game, any other one explores. The last move played sounds.
   */
  const playMoves = (moves: PlayedMove[], from: BoardState = board) => {
    const last = moves.at(-1);
    if (!last) return;
    setPlaying(false);
    setMode("review");
    const after = moves.reduce<BoardState>((s, m) => play(s, review.plies, m), from);
    setExplored(after.explored);
    // The game's own move follows the game, with the game's sound.
    if (after.ply !== ply) go(after.ply);
    if (!inSideline(after)) return;
    setPinned(null);
    setHovered(null);
    setChoice(null);
    closePreview();
    setPath(after.path);
    if (soundOn) playSounds([moveSound(last.flags)]);
  };

  /**
   * The ★ on an explored move: the best move from the position the shown move was played
   * from, added beside it as a variation ("2... e5 (2... d5)"), and shown.
   */
  const playBest = (best: MoveRef) => {
    const before = back(board);
    const move = before && shownFrom ? lineMoves(shownFrom, [best.uci], 1, review.game.chess960)[0] : undefined;
    if (before && move) playMoves([move], before);
  };

  /** Plays a dragged move from the shown position; false leaves the piece where it was. */
  const exploreMove = (from: string, to: string, piece?: PromotionPiece): boolean => {
    const move = playMove(displayFen, from, to, piece, review.game.chess960);
    if (move) playMoves([move]);
    return !!move;
  };

  const onExploreDrop = (from: string, to: string): boolean => {
    if (needsPromotion(displayFen, from, to)) {
      setPromotion({ from, to });
      return false;
    }
    return exploreMove(from, to);
  };

  const { arrows, squareStyles, badge, endMarks, checkSquare } = useMemo(() => {
    const arrows: Arrow[] = [];
    const styles: Record<string, CSSProperties> = {};
    let badge: BoardBadge | null = null;
    let endMarks: BoardEndMark[] = [];
    let checkSquare: string | null = null;
    const out = () => ({ arrows, squareStyles: styles, badge, endMarks, checkSquare });
    const check = (fen: string) => {
      checkSquare = kingSquareToMove(fen);
    };

    if (activeRetry) {
      const sq = solvedMove ? uciSquares(solvedMove.uci) : null;
      if (sq) {
        const best = solvedMove?.uci === bestMove?.uci;
        const color = CLASSIFICATIONS[best ? "best" : "excellent"].color;
        styles[sq.from] = tint(color, 45);
        styles[sq.to] = tint(color, 60);
        badge = { square: sq.to, classification: best ? "best" : "excellent" };
      } else {
        // Hint ladder: the squares of every hint shown so far; the piece to move stands out.
        for (const rung of ladder.slice(0, activeRetry.hint)) {
          for (const s of rung.squares) styles[s] = rung.kind === "piece" ? PIECE_SQUARE : HINT_SQUARE;
        }
      }
      return out();
    }

    if (shownMove && !showLine) {
      // Coloured by its classification once judged, as game moves are.
      const color = shownClass ? CLASSIFICATIONS[shownClass].color : PREVIEW_TINT;
      styles[shownMove.from] = tint(color, shownClass ? 42 : 45);
      styles[shownMove.to] = tint(color, shownClass ? 58 : 65);
      if (shownClass) badge = { square: shownMove.to, classification: shownClass, animated: ANIMATED_BADGES.has(shownClass) };
      if (shownMove.flags.check) check(shownMove.fen);
      if (shownEnd === "checkmate") endMarks = mateMarks(shownMove.fen);
      // The engine arrow shows the live engine's top move.
      if (showSuggestion && liveBest) arrows.push({ startSquare: liveBest.from, endSquare: liveBest.to, color: SUGGEST_ARROW });
      // What the coach's main sentence is about, by the game moves' rules.
      const judged = shownJudged?.judgement;
      for (const a of judged ? moveArrows({ ...judged, uci: shownMove.uci }, false) : []) {
        if (!arrows.some((b) => b.startSquare === a.from && b.endSquare === a.to)) {
          arrows.push({ startSquare: a.from, endSquare: a.to, color: COACH_ARROW[a.kind] });
        }
      }
      return out();
    }

    if (showLine && !previewMove) return out();

    if (previewMove) {
      const sq = uciSquares(previewMove.uci);
      if (sq) {
        const isBest = preview?.source === "alternatives" && preview.move === 0 && previewMove.uci === current?.best_move?.uci;
        const color = isBest ? CLASSIFICATIONS.best.color : PREVIEW_TINT;
        styles[sq.from] = tint(color, 45);
        styles[sq.to] = tint(color, 65);
        if (isBest) badge = { square: sq.to, classification: "best" };
      }
      if (/[+#]$/.test(previewMove.san)) check(previewMove.fen);
      return out();
    }

    if (current) {
      const color = current.classification ? CLASSIFICATIONS[current.classification].color : "var(--c-best)";
      if (current.from) styles[current.from] = tint(color, 42);
      styles[current.to] = tint(color, 58);
      if (current.classification) {
        badge = { square: current.to, classification: current.classification, animated: ANIMATED_BADGES.has(current.classification) };
      }
      if (current.flags.check) check(current.fen_after);
      // The final position marks the kings: the mated one, and the winner's.
      if (current.ply === total) {
        if (current.flags.checkmate) endMarks = mateMarks(current.fen_after);
        else if (winner) endMarks = crownMark(current.fen_after, winner);
      }
      if (markedFragment) {
        // A fragment the reader is pointing at replaces the default arrows with its own.
        for (const a of markedFragment.arrows) {
          if (!arrows.some((b) => b.startSquare === a.from && b.endSquare === a.to)) {
            arrows.push({ startSquare: a.from, endSquare: a.to, color: COACH_ARROW[a.kind] });
          }
        }
        for (const s of markedFragment.squares) styles[s] = { ...styles[s], ...MARK_SQUARE };
        return out();
      }
      // The best move when it was missed, and what the coach's main sentence is about.
      for (const a of moveArrows(current)) {
        arrows.push({ startSquare: a.from, endSquare: a.to, color: COACH_ARROW[a.kind] });
      }
    }
    if (showSuggestion && next?.lines[0]?.moves[0]) {
      const sq = uciSquares(next.lines[0].moves[0].uci);
      if (sq && !arrows.some((a) => a.startSquare === sq.from && a.endSquare === sq.to)) {
        arrows.push({ startSquare: sq.from, endSquare: sq.to, color: SUGGEST_ARROW });
      }
    }
    return out();
  }, [activeRetry, solvedMove, bestMove, ladder, shownMove, shownClass, shownJudged, shownEnd, liveBest, showLine, previewMove, preview, current, total, winner, markedFragment, next, showSuggestion]);

  // Retry answers with the mover's legal moves; otherwise any legal move explores, except while a
  // line plays. Any piece can be picked up; the board refuses illegal moves itself (BoardView).
  // The move hints show every legal move of the position, in a retry too (they give nothing away).
  const targets = (square: string) => legalTargets(displayFen, square, review.game.chess960);
  const legal = (from: string, to: string) => canPlay(displayFen, from, to, review.game.chess960);
  const boardMoves: BoardMoves | null = activeRetry
    ? current && !retrySolved
      ? { legal, onDrop: onRetryDrop, targets }
      : null
    : preview
      ? null
      : { legal, onDrop: onExploreDrop, targets };
  const boardPromotion: BoardPromotion | null = promotion
    ? {
        square: promotion.to,
        side: toMove,
        onPick: (piece) => {
          setPromotion(null);
          if (piece) exploreMove(promotion.from, promotion.to, piece);
        },
      }
    : null;

  /** The bar in a sideline: the game's result when it is over, else the live engine's top line. */
  const sidelineBar: { eval: Eval; ep: number } | null = !shownMove
    ? null
    : shownOver
      ? shownEnd === "checkmate"
        ? { eval: { kind: "mate", winner: toMove === "white" ? "black" : "white", moves: 0 }, ep: toMove === "white" ? 0 : 1 }
        : { eval: { kind: "cp", cp: 0 }, ep: 0.5 }
      : liveLines[0]
        ? { eval: liveLines[0].eval, ep: expectedPointsFor(liveLines[0].eval, "white", review.rating_used) }
        : null;
  // An engine line shown on the board (Best among them) moves the bar to the line's evaluation.
  // The coach's lines carry no evaluation, so the bar stays on the game for them.
  const previewEval =
    preview && preview.source !== "coach" && previewMove
      ? (preview.source === "alternatives" ? current?.lines : next?.lines)?.[preview.line]?.eval
      : undefined;
  const bar: { eval: Eval; ep: number } | null = shownMove
    ? sidelineBar
    : previewEval
      ? { eval: previewEval, ep: expectedPointsFor(previewEval, "white", review.rating_used) }
      : null;

  const material = materialFromFen(displayFen);
  const top: Side = bottom === "white" ? "black" : "white";
  const point = review.graph[ply];
  const clocks = clocksAt(review, ply);

  /* ---------------------------------------------------------------- coach */

  const msg = current ? coachMessage(review, current, next) : null;
  const learnable = !!current?.classification && LEARNABLE.has(current.classification);

  const coach = ((): CoachView | null => {
    // Retry: find the best move yourself.
    if (activeRetry && current && bestMove) {
      const name = playerName(review, current.mover);
      const answer = activeRetry.status === "correct" ? activeRetry.answer : null;
      // An accepted alternative is judged by its own engine line.
      const solvedEval =
        answer && !answer.best ? (current.lines.find((l) => l.moves[0]?.uci === answer.move.uci)?.eval ?? null) : current.eval_best;
      const step = hintStep(activeRetry.hint, ladder);
      const reveal = () => setRetry({ ...activeRetry, status: "revealed" });
      // Once solved: the coach's sentence on the best move's idea, and its line to watch.
      const why = retrySolved && (!answer || answer.best) ? bestMoveExplanation(current) : { sentence: null, line: null };
      const whySentence = why.sentence !== null ? current.coach?.sentences[why.sentence] : undefined;
      const whyLine = why.line !== null ? current.coach?.show_lines[why.line] : undefined;
      const actions: CoachAction[] = retrySolved
        ? [
            { label: "Back", icon: Icons.back, onClick: () => setRetry(null) },
            ...(whyLine && why.line !== null
              ? [{ label: "Why", icon: Icons.bulb, onClick: () => openShowLine(why.line!), hint: whyLine.label }]
              : []),
            { label: "Next", icon: Icons.next, onClick: advance, primary: true },
          ]
        : [
            {
              label: step.label,
              icon: step.reveal ? Icons.eye : Icons.bulb,
              onClick: step.reveal ? reveal : () => setRetry({ ...activeRetry, hint: activeRetry.hint + 1 }),
              pressed: activeRetry.hint > 0 && !step.reveal,
              hint: step.reveal ? "Show the answer" : `Get a hint without giving the move away (${step.left} left)`,
            },
            ...(step.reveal ? [] : [{ label: "Show", icon: Icons.eye, onClick: reveal, hint: "Show the answer" }]),
            { label: "Cancel", onClick: () => setRetry(null) },
          ];
      const mood = activeRetry.status === "correct" ? "happy" : activeRetry.status === "wrong" ? "concerned" : "neutral";
      return {
        kind: "retry",
        actions,
        bubble: (
          <CoachBubble mood={mood}>
            <div className="coach__head">
              {retrySolved ? (
                <ClassificationIcon value={answer && !answer.best ? "excellent" : "best"} size={26} />
              ) : (
                <span className="coach__glyph">{Icons.target}</span>
              )}
              <h2 className="coach__title">
                {answer && !answer.best ? (
                  <>
                    Good! <San san={answer.move.san} side={current.mover} /> works too
                  </>
                ) : answer ? (
                  <>
                    Correct! <San san={bestMove.san} side={current.mover} /> is best
                  </>
                ) : activeRetry.status === "revealed" ? (
                  <>
                    The best move was <San san={bestMove.san} side={current.mover} />
                  </>
                ) : (
                  <>Find the best move for {name}</>
                )}
              </h2>
              {retrySolved && solvedEval && <EvalPill value={solvedEval} />}
            </div>
            <div className="coach__body">
              {activeRetry.status === "trying" && activeRetry.hint === 0 && (
                <p>
                  Instead of {moveNumberLabel(current.move_number, current.mover)} {current.san}, drag a{" "}
                  {current.mover === "white" ? "white" : "black"} piece to play the move you think is best.
                </p>
              )}
              {activeRetry.status === "wrong" && (
                <p className="retry-wrong" key={`wrong-${activeRetry.tries}`}>
                  {activeRetry.verdict === "played"
                    ? "That's the move you played. Look for something better."
                    : activeRetry.verdict === "close" && activeRetry.attempt
                      ? `Close! ${activeRetry.attempt} is a good move, but there's a better one.`
                      : activeRetry.attempt
                        ? `${activeRetry.attempt} isn't the best move here.`
                        : "That's not the best move."}{" "}
                  {activeRetry.hint < ladder.length ? (activeRetry.hint > 0 ? "Try again, or take another hint." : "Try again, or ask for a hint.") : "Try again."}
                </p>
              )}
              {!retrySolved && activeRetry.hint > 0 && (
                <ol className="retry-hints">
                  {ladder.slice(0, activeRetry.hint).map((rung, i) => (
                    <li key={rung.kind} className={`retry-hint retry-hint--${rung.kind} ${i === activeRetry.hint - 1 ? "is-new" : ""}`}>
                      {Icons.bulb}
                      <span>
                        <span className="retry-hint__n">
                          Hint {i + 1} of {ladder.length}
                        </span>
                        {rung.text}
                      </span>
                    </li>
                  ))}
                </ol>
              )}
              {answer && !answer.best && (
                <p>
                  It is close enough to the engine's top move, <San san={bestMove.san} side={current.mover} />.
                </p>
              )}
              {whySentence && <CoachSentence index={why.sentence!} sentence={whySentence} />}
              {retrySolved && solvedEval && (
                <p>
                  It keeps the evaluation at {formatEvalPill(solvedEval)} instead of {formatEvalPill(current.eval_after)}.
                </p>
              )}
            </div>
          </CoachBubble>
        ),
      };
    }

    // Replaying one of the coach's lines, with its narration: a game move's, or an explored move's.
    if (preview?.source === "coach" && showLine && previewing) {
      const atStart = preview.move < 0;
      const last = preview.move + 1 >= showLine.moves.length;
      const title = showLine.label.replace(/^Show /, "");
      const actions: CoachAction[] = [
        { label: "Prev", icon: Icons.prev, onClick: () => (setLinePlaying(false), stepPreview(-1)), hint: "Previous move (←)" },
        linePlaying
          ? { label: "Pause", icon: Icons.pause, onClick: () => setLinePlaying(false) }
          : {
              label: last ? "Replay" : "Play",
              icon: last ? Icons.retry : Icons.play,
              onClick: () => {
                if (last) setPreview({ ...preview, move: -1 });
                setLinePlaying(true);
              },
            },
        { label: "Next", icon: Icons.forward, onClick: () => (setLinePlaying(false), stepPreview(1)), hint: "Next move (→)" },
        { label: "Got it", icon: Icons.close, onClick: closePreview, primary: true, hint: shownMove ? "Back to your move (Esc)" : "Back to the game (Esc)" },
      ];
      return {
        kind: "line",
        actions,
        bubble: (
          <CoachBubble>
            <div className="coach__head">
              <span className="coach__glyph">{Icons.eye}</span>
              <h2 className="coach__title">{title.charAt(0).toUpperCase() + title.slice(1)}</h2>
              <span className="show-line__count">
                {preview.move + 1}/{showLine.moves.length}
              </span>
            </div>
            <div className="coach__body">
              <p className="show-line__narration" aria-live="polite">
                {atStart ? "Here is the position. Watch the line, or step through it with ← →." : showLine.narration[preview.move]}
              </p>
              <ShowLineMoves
                line={showLine}
                move={preview.move}
                onSelect={(m) => {
                  setLinePlaying(false);
                  setPreview({ ...preview, move: m });
                }}
              />
            </div>
          </CoachBubble>
        ),
      };
    }

    // Exploring a sideline the reader played on the board. The bubble is the same as for a
    // game move (icon, verdict, eval, the coach's note). Under it, "Resume" alone when there is
    // nothing to show, else icon buttons: ★ for a better move, 💡 for the coach's line, then ▶
    // (docs/explore-mode.md §5.2, "What the panel shows").
    if (sideline && shownMove) {
      const best = shownJudged?.judgement.show_best_move ? shownJudged.judgement.best_move : null;
      const resume: CoachAction = { label: "Resume", icon: Icons.play, onClick: () => go(sideline.fromPly), hint: "Back to the game (Esc)" };
      const extra: CoachAction[] = [];
      if (best && !shownJudged?.judgement.played_is_best) {
        extra.push({ label: "Best", icon: Icons.star, iconOnly: true, onClick: () => playBest(best), hint: `Play the best move, ${best.san}` });
      }
      const explanation = coachLines?.[0];
      if (explanation) extra.push({ label: "Explain", icon: Icons.bulb, iconOnly: true, onClick: () => openShowLine(0), hint: explanation.label });
      return {
        kind: "sideline",
        actions: extra.length ? [...extra, { ...resume, primary: true, iconOnly: true }] : [resume],
        bubble: (
          <CoachBubble mood={coachMood(shownClass)} flash={shownClass} key={`line-${path.join(".")}-${shownClass ?? ""}`}>
            <div className="coach__head">
              {shownClass && <ClassificationIcon value={shownClass} size={26} />}
              <h2 className="coach__title">
                <San san={shownMove.san} side={shownMover} />
                {shownClass && ` is ${CLASSIFICATIONS[shownClass].phrase}`}
              </h2>
              {sidelineBar && <EvalPill value={sidelineBar.eval} />}
            </div>
            <div className="coach__body">
              {!shownJudged && !shownOver && live.status !== "error" && (
                <p className="coach__note">
                  {judgeUnavailable ? "This move can't be graded right now. The engine's lines still work." : "Judging the move…"}
                </p>
              )}
              {live.status === "error" && (
                <p className="coach__note">The engine could not start in this browser{live.error ? ` (${live.error})` : ""}.</p>
              )}
              {shownSentences.map((s, i) => (
                <CoachSentence key={i} index={i} sentence={s} />
              ))}
              {/* The coach's sentences name the better move themselves, as for game moves. */}
              {shownSentences.length === 0 && best && (
                <p>
                  <San san={best.san} side={shownMover} /> was best.
                </p>
              )}
              {shownEnd && (
                <p className="coach__end">
                  {shownEnd === "checkmate" ? `Checkmate. ${toMove === "white" ? "Black" : "White"} wins.` : ENDINGS[shownEnd]}
                </p>
              )}
            </div>
          </CoachBubble>
        ),
      };
    }

    // Previewing an engine line.
    if (preview && preview.source !== "coach" && previewLine && previewMove && current) {
      const line = current.lines[preview.line];
      const fromBest = preview.source === "alternatives" && previewLine[0]?.uci === current.best_move?.uci;
      return {
        kind: "preview",
        actions: [
          { label: "Back to game", icon: Icons.back, onClick: () => setPreview(null) },
          ...(preview.move + 1 < previewLine.length
            ? [{ label: "Continue line", icon: Icons.next, onClick: () => stepPreview(1), primary: true }]
            : [{ label: "Next move", icon: Icons.next, onClick: advance, primary: true }]),
        ],
        bubble: (
          <CoachBubble>
            <div className="coach__head">
              {fromBest ? <ClassificationIcon value="best" size={26} /> : <span className="coach__glyph">{Icons.eye}</span>}
              <h2 className="coach__title">
                {fromBest ? (
                  <>
                    <San san={previewLine[0]!.san} side={current.mover} /> is the best move
                  </>
                ) : (
                  "Engine line"
                )}
              </h2>
              {line && <EvalPill value={line.eval} />}
            </div>
            <div className="coach__body">
              <p>
                Showing move {preview.move + 1} of {previewLine.length} in the engine's line. Use ← → to step through it.
              </p>
            </div>
          </CoachBubble>
        ),
      };
    }

    // Starting position.
    if (!current) {
      return {
        kind: "start",
        actions: [{ label: "Start", icon: Icons.next, onClick: advance, primary: true }],
        bubble: (
          <CoachBubble>
            <div className="coach__head">
              <h2 className="coach__title">Let's go through the game</h2>
            </div>
            <div className="coach__body">
              <p>Press Next or → to step through every move. I'll mark the moves worth learning from.</p>
              {review.game.opening && <p>Opening: {review.game.opening.name}.</p>}
            </div>
          </CoachBubble>
        ),
      };
    }

    // The played move.
    if (!msg) return null;
    const atEnd = ply >= total;
    // Explain plays the coach's line on the board; it is offered only when there is one.
    const explanation = current.coach?.show_lines?.[0];
    const actions: CoachAction[] = explanation
      ? [{ label: "Explain", icon: Icons.bulb, onClick: () => openShowLine(0), hint: explanation.label }]
      : [];
    if (canRetry) {
      actions.push({ label: "Best", icon: Icons.star, onClick: showBest, hint: "Show the best move" });
      // Retry is offered where there is something to learn, not for near-best moves.
      if (learnable) {
        actions.push({
          label: "Retry",
          icon: Icons.retry,
          onClick: () => {
            closePreview();
            setRetry({ ply: current.ply, status: "trying", attempt: null, verdict: null, tries: 0, hint: 0, answer: null });
          },
          hint: "Try to find the best move yourself",
        });
      }
    }
    actions.push(
      atEnd
        ? { label: "Report", icon: Icons.report, onClick: () => setMode("report"), primary: true }
        : { label: "Next", icon: Icons.next, onClick: advance, primary: true },
    );
    return {
      kind: "move",
      actions,
      bubble: (
        <CoachBubble mood={coachMood(current.classification)} flash={current.classification} key={`ply-${current.ply}`}>
          <MoveVerdict ply={current} message={msg} marking={marking} onShowLine={openShowLine} skipLines={explanation ? 1 : 0} />
          {atEnd && (
            <div className="coach__body">
              <p className="coach__end">
                End of the game{review.game.result && review.game.result !== "*" ? ` (${review.game.result})` : ""}.
                {review.game.termination ? ` ${review.game.termination}.` : ""}
              </p>
            </div>
          )}
        </CoachBubble>
      ),
    };
  })();

  const toggleEngineLines = () => setEngineLines((v) => (saveFlag("review.engineLines", !v), !v));
  const toggleSound = () => setSoundOn((v) => (saveFlag("review.sound", !v), !v));
  const setEngineArrow = (on: boolean) => {
    setShowSuggestion(on);
    saveFlag("review.engineArrow", on);
  };

  return {
    review,
    reviewId,
    total,
    winner,
    // where the review is
    mode,
    setMode,
    ply,
    go,
    step,
    stepBoard,
    advance,
    filter,
    setFilter,
    playing,
    setPlaying,
    // the board
    bottom,
    top,
    flipped,
    setFlipped,
    boardFlipped,
    displayFen,
    toMove,
    material,
    clocks,
    point,
    bar,
    arrows,
    squareStyles,
    badge,
    endMarks,
    checkSquare,
    boardMoves,
    boardPromotion,
    // the move shown and what is being looked at
    current,
    next,
    sideline,
    shownMove,
    shownClass,
    shownOver,
    shownJudged,
    preview,
    previewMove,
    showLine,
    linePlaying,
    stepPreview,
    closePreview,
    retry: activeRetry,
    canRetry,
    learnable,
    // explored lines and the move list
    board,
    explored,
    path,
    listed,
    choice,
    choices,
    setChoice,
    closeChoice,
    showPath,
    judgedOf,
    playMoves,
    // the browser engine
    live,
    liveLines,
    engineLines,
    toggleEngineLines,
    // settings
    soundOn,
    toggleSound,
    showSuggestion,
    setEngineArrow,
    // the coach panel
    coach,
  };
}

export type ReviewController = ReturnType<typeof useReviewController>;
