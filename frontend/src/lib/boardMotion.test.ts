import { read } from "chessground/fen";
import { describe, expect, it } from "vitest";
import { glideMs } from "./boardMotion";

describe("phone board timing", () => {
  const pawn = "8/8/8/8/8/8/4P3/8";
  const e4 = "8/8/8/8/4P3/8/8/8";

  it("gives longer moves more time, with a ceiling", () => {
    expect(glideMs(read(pawn), "8/8/8/8/8/4P3/8/8", false)).toBe(128);
    expect(glideMs(read(pawn), e4, false)).toBe(146);
    expect(glideMs(read("8/8/8/8/8/8/8/B7"), "7B/8/8/8/8/8/8/8", false)).toBe(190);
  });

  it("leaves room between repeat ticks", () => {
    expect(glideMs(read(pawn), e4, true)).toBe(80);
  });

  it("uses the moving piece in both directions of a capture", () => {
    const before = "8/8/8/3p4/4P3/8/8/8";
    const after = "8/8/8/3P4/8/8/8/8";
    expect(glideMs(read(before), after, false)).toBe(135);
    expect(glideMs(read(after), before, false)).toBe(135);
  });

  it("keeps king and rook together when castling", () => {
    expect(glideMs(read("8/8/8/8/8/8/8/4K2R"), "8/8/8/8/8/8/8/5RK1", false)).toBe(146);
  });

  it("skips settled positions and jumps involving both sides", () => {
    expect(glideMs(read(e4), e4, false)).toBe(0);
    expect(glideMs(read("8/4p3/8/8/8/8/4P3/8"), "8/8/8/4p3/4P3/8/8/8", false)).toBe(0);
  });
});
