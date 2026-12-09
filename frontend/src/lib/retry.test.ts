import { describe, expect, it } from "vitest";
import type { CoachEvent } from "../api/generated/CoachEvent";
import type { Line } from "../api/generated/Line";
import type { PlyReview } from "../api/generated/PlyReview";
import { attemptVerdict, bestMoveExplanation, cpToExpectedPoints, geometryTargets, hintEvent, hintLadder, hintStep, hintStory, judgeRetry } from "./retry";

const cp = (n: number) => ({ kind: "cp" as const, cp: n });
const line = (uci: string, san: string, white: number): Line => ({ rank: 1, eval: cp(white), depth: 18, moves: [{ uci, san, fen: `fen-${san}` }] });

function ply(overrides: Partial<PlyReview> = {}): PlyReview {
  return {
    ply: 26,
    mover: "black",
    san: "Rxd7",
    uci: "d8d7",
    ep_best: 0.02,
    best_move: { san: "Nxd7", uci: "f6d7", fen: "fen-Nxd7" },
    lines: [line("f6d7", "Nxd7", 540), line("e7d7", "Qxd7", 612), line("e8d7", "Kxd7", 900)],
    coach: { sentences: [], show_lines: [], events: [] },
    ...overrides,
  } as PlyReview;
}

// 6...Nf6 in the sample game: the reply Qb3 forks b7 and f7.
const fork: CoachEvent = {
  chain: ["permits", "wins_material"],
  tag: "fork",
  piece: "queen",
  square: "b3",
  actor: "white",
  geometry: { kind: "fan", source: "b3", targets: ["b7", "f7"] },
  line: ["f3b3"],
  ply: 0,
  gain_cp: 100,
  mate_in: null,
};

// 13...Rxd7: Nxd7 would have taken White's rook for free.
const freeRook: CoachEvent = {
  chain: ["misses_same"],
  tag: "free_piece",
  piece: "rook",
  square: "d7",
  actor: "black",
  geometry: { kind: "relation", from: "f6", to: "d7" },
  line: ["f6d7"],
  ply: 0,
  gain_cp: null,
  mate_in: null,
};

const said = (event: number) => ({ fragments: [{ text: "x", arrows: [], squares: [] }], event });

describe("judgeRetry", () => {
  it("uses the backend's expected-points curve", () => {
    expect(cpToExpectedPoints(0, 2800)).toBeCloseTo(0.5);
    expect(cpToExpectedPoints(116, 2800)).toBeCloseTo(0.697, 3);
  });

  it("accepts the best move, promotions included", () => {
    expect(judgeRetry(ply(), 2800, "f6", "d7")).toEqual({ move: ply().best_move, best: true });
    const promo = ply({ best_move: { san: "e8=Q", uci: "e7e8q", fen: "x" } });
    expect(judgeRetry(promo, 2800, "e7", "e8")?.best).toBe(true);
  });

  it("accepts an engine line within 0.04 expected points of the best", () => {
    // In a lost position Qxd7 costs Black under 1% more.
    expect(judgeRetry(ply(), 2800, "e7", "d7")).toEqual({ move: { uci: "e7d7", san: "Qxd7", fen: "fen-Qxd7" }, best: false });
    // From a level position, a move that drops a pawn is too far off.
    const level = ply({ lines: [line("f6d7", "Nxd7", 0), line("e7d7", "Qxd7", 100)] });
    expect(judgeRetry(level, 2800, "e7", "d7")).toBeNull();
  });

  it("rejects close-call alternatives just outside the tolerance, and moves the engine did not look at", () => {
    // 6...Nf6: Qf6 (+1.16) best, Qd7 (+1.47) costs Black about 0.045.
    const nf6 = ply({
      best_move: { san: "Qf6", uci: "d8f6", fen: "x" },
      lines: [line("d8f6", "Qf6", 116), line("d8d7", "Qd7", 147)],
    });
    expect(judgeRetry(nf6, 2800, "d8", "d7")).toBeNull();
    expect(judgeRetry(nf6, 2800, "a7", "a6")).toBeNull();
  });
});

// White to move after 13...Rxd7 in the sample game, the kings on g1 and g8.
const FEN = "6k1/8/8/8/8/8/8/6K1 w - - 0 1";
const ev = (e: Partial<CoachEvent>): CoachEvent => ({ ...freeRook, ...e });

describe("hint ladder", () => {
  const texts = (p: PlyReview) => hintLadder(p).map((r) => r.text);

  it("goes from the goal to the squares to the piece, and never names the move", () => {
    const p = ply({ fen_before: FEN, coach: { sentences: [said(0), said(1)], show_lines: [], events: [fork, freeRook] } });
    expect(hintEvent(p)).toBe(freeRook);
    expect(hintLadder(p)).toEqual([
      { kind: "goal", squares: [], text: "Something is there for the taking. Start by looking at captures." },
      { kind: "area", squares: ["d7"], text: "The highlighted piece is yours to win." },
      { kind: "piece", squares: ["f6"], text: "The highlighted piece is the one to move." },
    ]);
    expect(JSON.stringify(hintLadder(p))).not.toContain("Nxd7");
  });

  it("puts a mate first, and points at the king", () => {
    const mate = ev({ chain: ["misses"], tag: "forced_mate", actor: "white", mate_in: 3, geometry: { kind: "squares", squares: ["h7"] } });
    const p = ply({ mover: "white", fen_before: FEN, best_move: { san: "Qh7+", uci: "d3h7", fen: "x" }, coach: { sentences: [], show_lines: [], events: [freeRook, mate] } });
    expect(hintStory(p).story).toBe("mate");
    expect(hintLadder(p).slice(0, 2)).toEqual([
      { kind: "goal", squares: [], text: "There's a forced mate in 3. Start by looking at checks." },
      { kind: "area", squares: ["g8"], text: "Go after the highlighted king." },
    ]);
  });

  it("names the opponent's threat when the best move stops it, whoever's event it is", () => {
    const stops = ev({ chain: ["misses", "prevents", "wins_material"], tag: "fork", actor: "white", geometry: { kind: "fan", source: "b5", targets: ["a6", "c6"] } });
    const p = ply({ fen_before: FEN, coach: { sentences: [], show_lines: [], events: [fork, stops] } });
    expect(texts(p).slice(0, 2)).toEqual(["They're threatening a fork. Stop it.", "The highlighted pieces are what they're after."]);
    const material = ev({ chain: ["misses", "prevents", "wins_material"], tag: "removes_defender", actor: "white", geometry: { kind: "triangle", defended: "e5", defender: "c6", attacker: "d5" } });
    expect(texts(ply({ fen_before: FEN, coach: { sentences: [], show_lines: [], events: [material] } }))[0]).toBe("They're threatening to win material. Stop it.");
  });

  it("does not promise material for quiet best moves", () => {
    const castle = ev({ chain: ["misses"], tag: "castles_kingside", actor: "white", piece: "king", geometry: { kind: "relation", from: "e1", to: "g1" } });
    const p = ply({ mover: "white", fen_before: FEN, best_move: { san: "O-O", uci: "e1g1", fen: "x" }, coach: { sentences: [], show_lines: [], events: [castle] } });
    expect(hintLadder(p)).toEqual([
      { kind: "goal", squares: [], text: "Your king would be safer castled." },
      { kind: "piece", squares: ["e1"], text: "The highlighted piece is the one to move." },
    ]);
    expect(texts(p).join(" ")).not.toContain("win");
  });

  it("says a check is to be met, and a piece under attack to be saved", () => {
    const check = ev({ chain: ["misses"], tag: "evades_check", geometry: { kind: "relation", from: "g1", to: "g2" } });
    expect(texts(ply({ fen_before: FEN, coach: { sentences: [], show_lines: [], events: [check] } }))[0]).toBe("You're in check. Find the best way out.");
    // The attacked piece is the one to move, so the piece hint is not repeated.
    const escape = ev({ chain: ["misses"], tag: "escapes_threat", geometry: { kind: "relation", from: "e6", to: "f6" } });
    expect(hintLadder(ply({ fen_before: FEN, coach: { sentences: [], show_lines: [], events: [escape] } }))).toEqual([
      { kind: "goal", squares: [], text: "One of your pieces is under attack." },
      { kind: "area", squares: ["f6"], text: "The highlighted piece is in danger." },
    ]);
  });

  it("falls back to what the played move allowed, then to the kind of move", () => {
    const p = ply({ mover: "black", fen_before: FEN, coach: { sentences: [said(0)], show_lines: [], events: [fork] } });
    expect(texts(p).slice(0, 2)).toEqual(["After Rxd7, they have a fork. Find a move that doesn't allow it.", "The highlighted pieces are what they would hit."]);
    const bare = ply({ fen_before: FEN, coach: undefined as unknown as PlyReview["coach"] });
    expect(hintLadder(bare)).toEqual([
      { kind: "goal", squares: [], text: "Look for a capture." },
      { kind: "piece", squares: ["f6"], text: "The highlighted piece is the one to move." },
    ]);
    expect(hintLadder(ply({ best_move: null }))).toEqual([]);
  });

  it("offers a hint while one is left, then the answer", () => {
    const ladder = hintLadder(ply({ fen_before: FEN, coach: { sentences: [said(0)], show_lines: [], events: [freeRook] } }));
    expect([0, 1, 2, 3].map((n) => hintStep(n, ladder))).toEqual([
      { label: "Hint", reveal: false, left: 3 },
      { label: "Hint", reveal: false, left: 2 },
      { label: "Hint", reveal: false, left: 1 },
      { label: "Show", reveal: true, left: 0 },
    ]);
    expect(hintStep(0, [])).toEqual({ label: "Show", reveal: true, left: 0 });
  });

  it("reads target squares from every geometry", () => {
    expect(geometryTargets({ kind: "converging", target: "e5", sources: ["d4", "f4"] })).toEqual(["e5"]);
    expect(geometryTargets({ kind: "x_ray", attacker: "b5", front: "d7", behind: "e8" })).toEqual(["d7", "e8"]);
    expect(geometryTargets({ kind: "triangle", defended: "d8", defender: "e7", attacker: "g5" })).toEqual(["d8", "e7"]);
    expect(geometryTargets({ kind: "squares", squares: ["e8"] })).toEqual(["e8"]);
  });
});

describe("retry attempts and the answer's explanation", () => {
  it("tells the game's own move and near misses from wrong moves", () => {
    expect(attemptVerdict(ply(), 2800, "d8", "d7")).toBe("played");
    // In a lost position Kxd7 costs Black under 0.1 expected points.
    expect(attemptVerdict(ply(), 2800, "e8", "d7")).toBe("close");
    const level = ply({ lines: [line("f6d7", "Nxd7", 0), line("e7d7", "Qxd7", 300)] });
    expect(attemptVerdict(level, 2800, "e7", "d7")).toBe("wrong");
    expect(attemptVerdict(ply(), 2800, "a7", "a6")).toBe("wrong");
  });

  it("finds the coach's sentence and line on the best move's idea", () => {
    const note = {
      sentences: [said(0), said(1)],
      show_lines: [{ label: "Show the free rook", start_fen: "x", moves: [], narration: [], event: 1 }],
      events: [fork, freeRook],
    };
    expect(bestMoveExplanation(ply({ coach: note }))).toEqual({ sentence: 1, line: 0 });
    // A note about what the played move allowed explains nothing about the best move.
    expect(bestMoveExplanation(ply({ mover: "black", coach: { sentences: [said(0)], show_lines: [], events: [fork] } }))).toEqual({ sentence: null, line: null });
  });
});
