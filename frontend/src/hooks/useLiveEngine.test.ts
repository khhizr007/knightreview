import { describe, expect, it } from "vitest";
import { lineMoves, nullMoveFen } from "../lib/chess";
import { BRANCH_JUDGE_DEPTH, JUDGE_DEPTH, judgeDepthFor, searchPlan, threatPositions, type Step } from "./useLiveEngine";

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const afterMove = (fen: string, uci: string) => lineMoves(fen, [uci], 1)[0]!.fen;
const E4 = afterMove(START, "e2e4");
const COACH = { playedUci: "e2e4", depth: JUDGE_DEPTH, best: true };
/** The review searched the start position: its best move is d4, and e4 is (or is not) among its lines. */
const NEW_MOVE = { best: "d2d4", weighed: false };
const ITS_LINE = { best: "d2d4", weighed: true };

/** The searches made before the move can be judged (the threat searches excepted). */
const beforeVerdict = (plan: Step[]) => plan.slice(0, plan.findIndex((s) => s.kind === "threats"));

describe("searchPlan", () => {
  it("searches both positions to the judging depth, then the threats, then the shown one deeper", () => {
    expect(searchPlan(E4, START, 18, JUDGE_DEPTH, null)).toEqual([
      { kind: "position", fen: E4, depth: JUDGE_DEPTH, multipv: 3 },
      { kind: "position", fen: START, depth: JUDGE_DEPTH, multipv: 3 },
      { kind: "threats" },
      { kind: "position", fen: E4, depth: 18, multipv: 3 },
    ]);
  });

  it("does not search a branch the review searched, and searches a new move's position deeper", () => {
    expect(searchPlan(E4, START, 18, JUDGE_DEPTH, NEW_MOVE)).toEqual([
      { kind: "position", fen: E4, depth: BRANCH_JUDGE_DEPTH, multipv: 3 },
      { kind: "threats" },
      { kind: "position", fen: E4, depth: 18, multipv: 3 },
    ]);
  });

  it("searches nothing before judging one of the review's own lines", () => {
    expect(searchPlan(E4, START, 18, JUDGE_DEPTH, ITS_LINE)).toEqual([{ kind: "threats" }, { kind: "position", fen: E4, depth: 18, multipv: 3 }]);
  });

  it("never makes more searches before the verdict than before", () => {
    expect(beforeVerdict(searchPlan(E4, START, 18, JUDGE_DEPTH, null))).toHaveLength(2);
    expect(beforeVerdict(searchPlan(E4, START, 18, JUDGE_DEPTH, NEW_MOVE))).toHaveLength(1);
    expect(beforeVerdict(searchPlan(E4, START, 18, JUDGE_DEPTH, ITS_LINE))).toHaveLength(0);
  });
});

describe("judgeDepthFor", () => {
  it("is the shallow depth in a sideline, the branch depth for a new move, and none for the review's own", () => {
    expect(judgeDepthFor(null)).toBe(JUDGE_DEPTH);
    expect(judgeDepthFor(NEW_MOVE)).toBe(BRANCH_JUDGE_DEPTH);
    expect(judgeDepthFor(ITS_LINE)).toBe(0);
  });
});

describe("threatPositions", () => {
  it("follows the review's best move on a branch it searched", () => {
    expect(threatPositions(E4, START, {}, COACH, false, "d2d4")).toEqual({
      after: nullMoveFen(E4),
      before: nullMoveFen(START),
      best: nullMoveFen(afterMove(START, "d2d4")),
    });
  });

  it("makes no best-move search when the move played is the review's best", () => {
    expect(threatPositions(E4, START, {}, COACH, false, "e2e4").best).toBeUndefined();
  });

  it("waits for the live search of the position before when the review has none", () => {
    expect(threatPositions(E4, START, {}, COACH, false).best).toBeUndefined();
  });
});
