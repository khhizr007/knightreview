import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, api } from "../api/client";
import type { JudgeLine } from "../api/generated/JudgeLine";
import type { JudgeMoveRequest } from "../api/generated/JudgeMoveRequest";
import type { JudgeThreats } from "../api/generated/JudgeThreats";
import type { PlyReview } from "../api/generated/PlyReview";
import type { ReviewResult } from "../api/generated/ReviewResult";
import type { SidelineJudgement } from "../api/generated/SidelineJudgement";
import type { PlayedMove } from "../lib/chess";
import type { LiveLine } from "../lib/engine/controller";
import type { Sideline } from "../lib/explore";
import type { LiveEngine, Threats } from "./useLiveEngine";

export interface Judged {
  judgement: SidelineJudgement;
}

function judgeLine(line: LiveLine): JudgeLine {
  return { eval: line.eval, depth: line.depth, pv: line.pv };
}

/** The finished threat searches, as the judge endpoint takes them. */
function judgeThreats(threats: Threats): JudgeThreats {
  const out: JudgeThreats = {};
  for (const kind of ["after", "before", "best"] as const) {
    const t = threats[kind];
    const line = t?.analysis?.done ? t.analysis.lines[0] : undefined;
    if (t && line) out[kind] = { fen: t.fen, line: judgeLine(line) };
  }
  return out;
}

/** A stored ply, with the full engine lines the server keeps behind `lines` (not in the API type). */
type StoredPly = PlyReview & { line_pvs?: unknown };

/** A ply without its notes and engine lines. */
function bare(p: StoredPly): PlyReview {
  const ply: StoredPly = { ...p, lines: [], explanation: [], coach: { sentences: [], show_lines: [], events: [] } };
  delete ply.line_pvs;
  return ply;
}

/**
 * The review as the judge needs it, to send along: the game up to the branch, without the engine
 * lines and notes of its moves (a 35-move review drops from about 350 kB to some 20 kB), and the
 * review's lines of the branch position, which a sideline's first move is judged on.
 */
export function reviewForJudge(review: ReviewResult, fromPly: number): ReviewResult {
  const branch = review.plies[fromPly] as StoredPly | undefined;
  return {
    ...review,
    plies: [
      ...review.plies.slice(0, fromPly).map(bare),
      ...(branch ? [{ ...bare(branch), lines: branch.lines, line_pvs: branch.line_pvs } as PlyReview] : []),
    ],
    graph: [],
    biggest_swings: [],
  };
}

/**
 * The review's engine lines of game position `fromPly`, as the judge takes them, when it searched
 * that position: a sideline's first move from there is judged on them, not on a browser search.
 * The server replaces them with the full lines it kept; these carry the moves the review shows.
 */
export function branchLines(review: ReviewResult, fromPly: number): JudgeLine[] | null {
  const lines = review.plies[fromPly]?.lines ?? [];
  const out = lines.filter((l) => l.moves?.length).map((l) => ({ eval: l.eval, depth: l.depth, pv: l.moves.map((m) => m.uci) }));
  return out.length && out.length === lines.length ? out : null;
}

/** Key of an explored move: the review, the branch ply and the moves from there up to it. */
function keyOf(reviewId: string, fromPly: number, moves: readonly PlayedMove[]): string {
  return `${reviewId}|${fromPly}|${moves.map((m) => m.uci).join(" ")}`;
}

/** The judgement of the last of `moves`, explored from game ply `fromPly`, if it is known. */
export type JudgedOf = (fromPly: number, moves: readonly PlayedMove[]) => Judged | undefined;

/**
 * Whether an error means the review's server cannot judge against it: it no longer has the review
 * (it keeps one for a day), or it cannot be reached (then the phone, when it can, judges the move
 * with the review sent along).
 */
const gone = (e: unknown) => e instanceof ApiError && (e.status === 404 || e.status === 0);

/**
 * Classifies the shown sideline move with the review's rules on the server (or on the copy of it
 * in the phone app), and gets the coach's note for it (docs/explore-mode.md §5.5), from the lines
 * of the positions before and after it and its threat searches, once, as soon as they reach the
 * live engine's `judgeDepth`. The lines before a sideline's first move are the review's
 * (`branchLines`), so a move the review weighed gets the grade it implies; the rest come from the
 * browser engine. Returns a lookup of every explored move judged so far, in any line.
 *
 * The server keeps a review for a day. Past that (a review kept on the phone), the review is sent
 * along with each move instead. `unavailable` is set when neither works (no connection, or a
 * server without the second endpoint): explored moves then show the engine's lines only.
 */
export function useSidelineJudge(
  reviewId: string,
  review: ReviewResult,
  line: Sideline | null,
  live: LiveEngine,
  /** The game is over after the shown move, so its position is not searched. */
  over: boolean,
): { judgedOf: JudgedOf; unavailable: boolean } {
  const [judged, setJudged] = useState<Record<string, Judged>>({});
  const [failed, setFailed] = useState<string | null>(null);
  // Once the server has said it no longer has the review, every move sends it along.
  const sendReview = useRef(false);
  const cursor = line?.cursor ?? 0;
  const key = line && cursor > 0 ? keyOf(reviewId, line.fromPly, line.moves.slice(0, cursor)) : null;

  // A sideline's first move is judged on the review's lines of its branch, a game position, which
  // the browser does not search (`useLiveEngine`'s `known`). A move among those lines needs nothing
  // more: the review weighed it. Any other move needs the position after it, and a later sideline
  // move the browser's search of the position before it too.
  const branch = line && cursor === 1 ? branchLines(review, line.fromPly) : null;
  const shownUci = line && cursor > 0 ? line.moves[cursor - 1]?.uci : undefined;
  const weighed = !!branch && branch.some((l) => l.pv[0] === shownUci);
  const before = branch ? null : live.prior;
  const after = over || weighed ? null : live.analysis;
  const needsAfter = !over && !weighed;
  const beforeReady = !!branch || (!!before && before.lines.length > 0);
  const ready = beforeReady && (!needsAfter || (!!after && after.lines.length > 0)) && live.threatsReady;
  const depth = ready ? Math.min(before?.depth ?? Infinity, needsAfter ? after!.depth : Infinity) : 0;
  const due = ready && depth >= live.judgeDepth;

  // The latest lines, read when a stage is reached (they change with every engine update).
  const latest = useRef({ branch, before, after, threats: live.threats, line, judged, review });
  useEffect(() => {
    latest.current = { branch, before, after, threats: live.threats, line, judged, review };
  });

  useEffect(() => {
    if (!key || !due) return;
    const { branch, before, after, threats, line, judged, review } = latest.current;
    if ((!branch && !before) || !line || judged[key]) return;
    const k = line.cursor;
    const req: JudgeMoveRequest = {
      from_ply: line.fromPly,
      moves: line.moves.slice(0, k).map((m) => m.uci),
      before: branch ?? before!.lines.map(judgeLine),
      after: after?.lines[0] ? judgeLine(after.lines[0]) : undefined,
      previous_ep_lost: k > 1 ? judged[keyOf(reviewId, line.fromPly, line.moves.slice(0, k - 1))]?.judgement.ep_lost : undefined,
      threats: judgeThreats(threats),
    };
    const controller = new AbortController();
    const withReview = () => api.judgeWithReview({ ...req, review: reviewForJudge(review, line.fromPly) }, controller.signal);
    const ask = sendReview.current
      ? withReview()
      : api.judgeMove(reviewId, req, controller.signal).catch((e: unknown) => {
          if (!gone(e)) throw e;
          sendReview.current = true;
          return withReview();
        });
    ask
      .then((judgement) => {
        setJudged((s) => ({ ...s, [key]: { judgement } }));
        setFailed(null);
      })
      // The move stays unmarked; a cancelled request is not a failure.
      .catch((e: unknown) => {
        if (!(e instanceof DOMException && e.name === "AbortError")) setFailed(key);
      });
    return () => controller.abort();
  }, [key, due, reviewId]);

  const judgedOf = useCallback<JudgedOf>((fromPly, moves) => judged[keyOf(reviewId, fromPly, moves)], [judged, reviewId]);
  return { judgedOf, unavailable: failed !== null && failed === key };
}
