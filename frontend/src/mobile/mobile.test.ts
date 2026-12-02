import { describe, expect, it } from "vitest";
import type { MoveFlags } from "../api/generated/MoveFlags";
import type { OnlineGame } from "../lib/onlineGames";
import { hapticPattern } from "../platform/haptics";
import { dayLabel, endingText, finalFen, openingName, plyCount, speedLabel } from "./games";
import { classHaptic, moveHaptic } from "./reviewHaptics";

const PGN = `[Event "Live Chess"]
[Site "Chess.com"]
[White "khhizr"]
[Black "Bacameo_2"]
[Result "0-1"]
[ECOUrl "https://www.chess.com/openings/Bishops-Opening-Berlin-Ponziani-Gambit-3...Nxe4"]
[Termination "Bacameo_2 won by resignation"]

1. e4 {[%clk 0:09:58]} 1... e5 {[%clk 0:09:57]} 2. Bc4 (2. Nf3 Nc6) 2... Nf6 3. d4 $2 exd4 0-1`;

const game = (pgn: string): OnlineGame => ({
  site: "chesscom",
  id: "1",
  url: "https://www.chess.com/game/live/1",
  pgn,
  white: { name: "khhizr", rating: 600 },
  black: { name: "Bacameo_2", rating: 620 },
  result: "0-1",
  speed: "rapid",
  timeControl: "10+0",
  endedAt: 0,
  rated: true,
  chess960: false,
  userSide: "white",
});

const flags = (f: Partial<MoveFlags>): MoveFlags => ({
  check: false,
  checkmate: false,
  stalemate: false,
  capture: false,
  castle: false,
  promotion: false,
  en_passant: false,
  ...f,
});

describe("game list facts from the PGN", () => {
  it("counts the main line's moves, without clocks, variations or NAGs", () => {
    expect(plyCount(PGN)).toBe(6);
  });

  it("names the opening from Chess.com's link, without the moves", () => {
    expect(openingName(PGN)).toBe("Bishops Opening Berlin Ponziani Gambit");
    expect(openingName(`[Opening "Sicilian Defense"]\n\n1. e4 c5 *`)).toBe("Sicilian Defense");
    expect(openingName("1. e4 *")).toBeNull();
  });

  it("says how the game ended, with the user as You", () => {
    expect(endingText(game(PGN), "Bacameo_2")).toBe("You won by resignation");
    expect(endingText(game(PGN), "khhizr")).toBe("Bacameo_2 won by resignation");
    expect(endingText(game(`[Termination "Normal"]\n\n1. e4 *`), "khhizr")).toBeNull();
  });

  it("plays the main line to its final position", () => {
    expect(finalFen(PGN)).toBe("rnbqkb1r/pppp1ppp/5n2/8/2BpP3/8/PPP2PPP/RNBQK1NR w KQkq - 0 4");
  });

  it("groups games by day", () => {
    const now = new Date(2026, 11, 2, 20, 0);
    expect(dayLabel(new Date(2026, 11, 2, 9, 0).getTime(), now)).toBe("Today");
    expect(dayLabel(new Date(2026, 11, 1, 23, 0).getTime(), now)).toBe("Yesterday");
  });

  it("labels speeds as the sites do", () => {
    expect(speedLabel("correspondence")).toBe("Daily");
    expect(speedLabel("blitz")).toBe("Blitz");
  });
});

describe("review haptics", () => {
  it("plays each move as the reference board does", () => {
    expect(moveHaptic(flags({}), true)).toBe("movePlayer");
    expect(moveHaptic(flags({}), false)).toBe("moveOpponent");
    expect(moveHaptic(flags({ capture: true }), true)).toBe("capturePlayer");
    expect(moveHaptic(flags({ en_passant: true, capture: true }), false)).toBe("captureOpponent");
    expect(moveHaptic(flags({ castle: true }), true)).toBe("castle");
    expect(moveHaptic(flags({ check: true }), true)).toBe("check");
    // A mate plays its move; the result follows on its own.
    expect(moveHaptic(flags({ check: true, checkmate: true, capture: true }), true)).toBe("capturePlayer");
  });

  it("adds a class haptic only for the classes the reference marks", () => {
    expect(classHaptic("brilliant")).toBe("brilliant");
    expect(classHaptic("great_find")).toBe("great");
    expect(classHaptic("blunder")).toBe("blunder");
    expect(classHaptic("mistake")).toBe("mistake");
    expect(classHaptic("miss")).toBe("miss");
    for (const c of ["best", "excellent", "good", "book", "inaccuracy", "forced", "tricky", null] as const) expect(classHaptic(c)).toBeNull();
  });

  it("keeps the reference app's patterns", () => {
    // CLICK = 1, THUD = 2, SPIN = 3, QUICK_FALL = 6, TICK = 7.
    expect(hapticPattern("movePlayer")).toEqual([[1, 0.48]]);
    expect(hapticPattern("moveOpponent")[0]?.[1]).toBeCloseTo(0.64);
    expect(hapticPattern("capturePlayer")).toEqual([
      [1, 1],
      [7, 1],
      [7, 1],
    ]);
    expect(hapticPattern("check")).toEqual([[6, 1]]);
    expect(hapticPattern("brilliant")).toEqual([
      [3, 0.7],
      [3, 0.7],
    ]);
    expect(hapticPattern("great")).toHaveLength(5);
    expect(hapticPattern("blunder")).toEqual([[2, 1]]);
    expect(hapticPattern("mistake")).toEqual([[2, 0.75]]);
    expect(hapticPattern("miss")).toEqual([[2, 0.5]]);
    expect(hapticPattern("fast")).toEqual([[7, 0.75]]);
  });
});
