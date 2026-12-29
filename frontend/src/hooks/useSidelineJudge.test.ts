import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ReviewResult } from "../api/generated/ReviewResult";
import type { SidelineJudgement } from "../api/generated/SidelineJudgement";
import type { Analysis } from "../lib/engine/controller";
import type { Sideline } from "../lib/explore";
import { BRANCH_JUDGE_DEPTH, JUDGE_DEPTH, type LiveEngine, type Threats } from "./useLiveEngine";
import { branchLines, reviewForJudge, useSidelineJudge } from "./useSidelineJudge";

const judgeMove = vi.fn();
const judgeWithReview = vi.fn();
vi.mock("../api/client", () => {
  class ApiError extends Error {
    constructor(
      readonly status: number,
      readonly code: string,
    ) {
      super(code);
    }
  }
  return {
    ApiError,
    api: {
      judgeMove: (...args: unknown[]) => judgeMove(...args),
      judgeWithReview: (...args: unknown[]) => judgeWithReview(...args),
    },
  };
});
const { ApiError } = await import("../api/client");

afterEach(() => {
  judgeMove.mockReset();
  judgeWithReview.mockReset();
});

const ply = (n: number) => ({ ply: n, uci: "e2e4", lines: [{ rank: 1 }], explanation: ["x"], coach: { sentences: [1], show_lines: [], events: [] } });
const REVIEW = { plies: [1, 2, 3, 4, 5, 6].map(ply), graph: [1, 2], biggest_swings: [3], game: { start_fen: "s" } } as unknown as ReviewResult;

const NONE = { check: false, checkmate: false, stalemate: false, capture: false, castle: false, promotion: false, en_passant: false };
const mv = (uci: string) => ({ san: uci, uci, fen: `fen-${uci}`, from: "a1", to: "a2", flags: NONE });
const analysis = (fen: string, depth: number, multipv = 3, done = false): Analysis => ({
  fen,
  multipv,
  depth,
  nps: 1,
  done,
  lines: [{ rank: 1, eval: { kind: "cp", cp: 20 }, depth, moves: [], pv: ["e2e4", "e7e5"] }],
});
const THREATS: Threats = {
  after: { fen: "after-null", analysis: analysis("after-null", JUDGE_DEPTH, 1, true) },
  before: { fen: "before-null", analysis: analysis("before-null", JUDGE_DEPTH, 1, true) },
};
const engine = (prior: number, shown: number, threatsReady = true): LiveEngine => ({
  status: "ready",
  error: null,
  analysis: analysis("after", shown),
  prior: analysis("before", prior),
  threats: THREATS,
  threatsReady,
  judgeDepth: JUDGE_DEPTH,
  target: 18,
  finished: false,
  deeper: null,
});
/** The live engine for a sideline's first move: the position before it is the review's, not searched. */
const branchEngine = (shown: number): LiveEngine => ({ ...engine(0, shown), prior: null, judgeDepth: BRANCH_JUDGE_DEPTH });
/** ...and for one of the review's own lines there: nothing is searched before it is judged. */
const weighedEngine = (): LiveEngine => ({ ...engine(0, 0), prior: null, analysis: null, judgeDepth: 0 });

// A review whose position at ply 4 (where the sideline branches) has the review's own lines.
const ref = (uci: string) => ({ san: uci, uci, fen: `fen-${uci}` });
const BRANCH_LINES = [
  { rank: 1, eval: { kind: "cp", cp: -35 }, depth: 17, moves: [ref("c7c5"), ref("g1f3")] },
  { rank: 2, eval: { kind: "cp", cp: -10 }, depth: 17, moves: [ref("e7e5"), ref("g1f3")] },
];
const WITH_LINES = {
  ...REVIEW,
  plies: REVIEW.plies.map((p, i) => (i === 4 ? { ...p, lines: BRANCH_LINES, line_pvs: [["c7c5", "g1f3", "b8c6"], ["e7e5"]] } : p)),
} as unknown as ReviewResult;
const judgement = (classification: SidelineJudgement["classification"], ep_lost: number): SidelineJudgement => ({
  classification,
  miss_kind: null,
  rule: "precision",
  ep_lost,
  ep_before: 0.5,
  ep_after: 0.5,
  played_is_best: false,
  show_best_move: false,
  best_move: null,
  explanation: [],
  coach: { sentences: [], show_lines: [], events: [] },
});
const LINE = { eval: { kind: "cp", cp: 20 }, pv: ["e2e4", "e7e5"] };

describe("useSidelineJudge", () => {
  const line: Sideline = { fromPly: 4, moves: [mv("c7c5"), mv("g1f3")], cursor: 1 };

  it("judges once, as soon as both positions reach the shallow judging depth", async () => {
    judgeMove.mockResolvedValueOnce(judgement("good", 0.03));
    const { result, rerender } = renderHook(({ live }) => useSidelineJudge("r1", REVIEW, line, live, false), {
      initialProps: { live: engine(JUDGE_DEPTH - 1, JUDGE_DEPTH + 2) },
    });
    expect(judgeMove).not.toHaveBeenCalled();

    rerender({ live: engine(JUDGE_DEPTH, JUDGE_DEPTH + 2) });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5")])?.judgement.classification).toBe("good"));
    expect(judgeMove).toHaveBeenCalledWith(
      "r1",
      {
        from_ply: 4,
        moves: ["c7c5"],
        before: [{ ...LINE, depth: JUDGE_DEPTH }],
        after: { ...LINE, depth: JUDGE_DEPTH + 2 },
        previous_ep_lost: undefined,
        // The coach's threat searches, each with the position it searched.
        threats: {
          after: { fen: "after-null", line: { ...LINE, depth: JUDGE_DEPTH } },
          before: { fen: "before-null", line: { ...LINE, depth: JUDGE_DEPTH } },
        },
      },
      expect.any(AbortSignal),
    );

    // The live search deepening afterwards does not ask again.
    rerender({ live: engine(JUDGE_DEPTH + 4, 18) });
    await new Promise((r) => setTimeout(r, 20));
    expect(judgeMove).toHaveBeenCalledTimes(1);
  });

  it("waits for the threat searches the coach needs", async () => {
    judgeMove.mockResolvedValue(judgement("good", 0.03));
    const { rerender } = renderHook(({ live }) => useSidelineJudge("r1", REVIEW, line, live, false), {
      initialProps: { live: engine(JUDGE_DEPTH, JUDGE_DEPTH, false) },
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(judgeMove).not.toHaveBeenCalled();
    rerender({ live: engine(JUDGE_DEPTH, JUDGE_DEPTH, true) });
    await waitFor(() => expect(judgeMove).toHaveBeenCalledTimes(1));
  });

  it("sends the previous sideline move's loss with the next move", async () => {
    judgeMove.mockResolvedValueOnce(judgement("mistake", 0.15)).mockResolvedValueOnce(judgement("best", 0));
    const { result, rerender } = renderHook(({ l }) => useSidelineJudge("r1", REVIEW, l, engine(18, 18), false), {
      initialProps: { l: line },
    });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5")])?.judgement.ep_lost).toBe(0.15));
    rerender({ l: { ...line, cursor: 2 } });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5"), mv("g1f3")])?.judgement.classification).toBe("best"));
    expect(judgeMove.mock.calls[1]![1]).toMatchObject({ moves: ["c7c5", "g1f3"], previous_ep_lost: 0.15 });
  });

  it("judges a move that ends the game without the position after it", async () => {
    judgeMove.mockResolvedValueOnce(judgement("best", 0));
    const live = { ...engine(JUDGE_DEPTH, 0), analysis: null };
    renderHook(() => useSidelineJudge("r1", REVIEW, line, live, true));
    await waitFor(() => expect(judgeMove).toHaveBeenCalledTimes(1));
    expect(judgeMove.mock.calls[0]![1].after).toBeUndefined();
  });

  it("sends the review along once the server no longer has it, and keeps doing so", async () => {
    judgeMove.mockRejectedValueOnce(new ApiError(404, "not_found", "gone"));
    judgeWithReview.mockResolvedValueOnce(judgement("mistake", 0.15)).mockResolvedValueOnce(judgement("best", 0));
    const { result, rerender } = renderHook(({ l }) => useSidelineJudge("r1", REVIEW, l, engine(18, 18), false), {
      initialProps: { l: line },
    });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5")])?.judgement.classification).toBe("mistake"));
    const sent = judgeWithReview.mock.calls[0]![0];
    expect(sent).toMatchObject({ from_ply: 4, moves: ["c7c5"] });
    expect(sent.review).toEqual(reviewForJudge(REVIEW, 4));
    rerender({ l: { ...line, cursor: 2 } });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5"), mv("g1f3")])?.judgement.classification).toBe("best"));
    expect(judgeMove).toHaveBeenCalledTimes(1);
    expect(result.current.unavailable).toBe(false);
  });

  it("sends the review along when its server cannot be reached (the phone judges it offline)", async () => {
    judgeMove.mockRejectedValueOnce(new ApiError(0, "network_error", "offline"));
    judgeWithReview.mockResolvedValueOnce(judgement("good", 0.03));
    const { result } = renderHook(() => useSidelineJudge("r1", REVIEW, line, engine(18, 18), false));
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5")])?.judgement.classification).toBe("good"));
    expect(judgeWithReview.mock.calls[0]![0].review).toEqual(reviewForJudge(REVIEW, 4));
  });

  it("says when a move cannot be judged at all", async () => {
    judgeMove.mockRejectedValueOnce(new ApiError(404, "not_found", "gone"));
    judgeWithReview.mockRejectedValueOnce(new ApiError(405, "http_error", "no route"));
    const { result } = renderHook(() => useSidelineJudge("r1", REVIEW, line, engine(18, 18), false));
    await waitFor(() => expect(result.current.unavailable).toBe(true));
  });

  it("sends the game up to the branch without the moves' lines and notes, and the branch's lines", () => {
    const cut = reviewForJudge(WITH_LINES, 4);
    expect(cut.plies).toHaveLength(5);
    for (const p of cut.plies.slice(0, 4)) {
      expect(p).toMatchObject({ uci: "e2e4", lines: [], explanation: [], coach: { sentences: [], show_lines: [], events: [] } });
    }
    // The branch's lines (and the full lines kept behind them) are what a first move is judged on.
    expect(cut.plies[4]).toMatchObject({ lines: BRANCH_LINES, explanation: [], coach: { sentences: [], show_lines: [], events: [] } });
    expect((cut.plies[4] as unknown as { line_pvs: unknown }).line_pvs).toEqual([["c7c5", "g1f3", "b8c6"], ["e7e5"]]);
    expect(cut.game).toBe(REVIEW.game);
    expect(WITH_LINES.plies[0]!.lines).toHaveLength(1);
    // A branch at the end of the game has no move after it.
    expect(reviewForJudge(REVIEW, 6).plies).toHaveLength(6);
  });

  it("reads the review's lines of a branch only when the review has them", () => {
    expect(branchLines(WITH_LINES, 4)).toEqual([
      { eval: { kind: "cp", cp: -35 }, depth: 17, pv: ["c7c5", "g1f3"] },
      { eval: { kind: "cp", cp: -10 }, depth: 17, pv: ["e7e5", "g1f3"] },
    ]);
    // Lines without moves, and the final position, have none to judge on.
    expect(branchLines(REVIEW, 4)).toBeNull();
    expect(branchLines(WITH_LINES, 6)).toBeNull();
  });

  it("judges the review's own move from a branch at once, on the review's lines", async () => {
    // 4... c7c5 is the review's best move there: the review weighed it, so no search is waited for.
    judgeMove.mockResolvedValueOnce(judgement("best", 0));
    const { result } = renderHook(() => useSidelineJudge("r1", WITH_LINES, line, weighedEngine(), false));
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5")])?.judgement.classification).toBe("best"));
    const sent = judgeMove.mock.calls[0]![1];
    expect(sent).toMatchObject({ from_ply: 4, moves: ["c7c5"], before: branchLines(WITH_LINES, 4) });
    expect(sent.after).toBeUndefined();
  });

  it("judges a new first move against the review's lines once the position after it is searched", async () => {
    judgeMove.mockResolvedValueOnce(judgement("inaccuracy", 0.07));
    const free: Sideline = { fromPly: 4, moves: [mv("d7d5")], cursor: 1 };
    const { result, rerender } = renderHook(({ live }) => useSidelineJudge("r1", WITH_LINES, free, live, false), {
      initialProps: { live: branchEngine(BRANCH_JUDGE_DEPTH - 1) },
    });
    // The position after the move must reach the branch judging depth first.
    await new Promise((r) => setTimeout(r, 20));
    expect(judgeMove).not.toHaveBeenCalled();

    rerender({ live: branchEngine(BRANCH_JUDGE_DEPTH) });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("d7d5")])?.judgement.classification).toBe("inaccuracy"));
    expect(judgeMove).toHaveBeenCalledWith(
      "r1",
      expect.objectContaining({
        from_ply: 4,
        moves: ["d7d5"],
        before: branchLines(WITH_LINES, 4),
        after: { ...LINE, depth: BRANCH_JUDGE_DEPTH },
      }),
      expect.any(AbortSignal),
    );
  });

  it("judges a later sideline move on the live search of the position before it", async () => {
    judgeMove.mockResolvedValueOnce(judgement("best", 0)).mockResolvedValueOnce(judgement("good", 0.03));
    const { result, rerender } = renderHook(({ l, live }) => useSidelineJudge("r1", WITH_LINES, l, live, false), {
      initialProps: { l: line, live: weighedEngine() },
    });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5")])).toBeDefined());
    rerender({ l: { ...line, cursor: 2 }, live: engine(JUDGE_DEPTH, JUDGE_DEPTH) });
    await waitFor(() => expect(result.current.judgedOf(4, [mv("c7c5"), mv("g1f3")])?.judgement.classification).toBe("good"));
    expect(judgeMove.mock.calls[1]![1]).toMatchObject({ moves: ["c7c5", "g1f3"], before: [{ ...LINE, depth: JUDGE_DEPTH }] });
  });
});
