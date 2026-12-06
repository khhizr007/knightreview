import { describe, expect, it } from "vitest";
import { packFiles, pickTake } from "./samples";

describe("packFiles", () => {
  it("groups the takes of each sound, first take first", () => {
    const pack = packFiles(["move_3.mp3", "capture.mp3", "move.mp3", "move_2.mp3", "brilliant.mp3", "capture_2.mp3"]);
    expect(pack.get("move")).toEqual(["move.mp3", "move_2.mp3", "move_3.mp3"]);
    expect(pack.get("capture")).toEqual(["capture.mp3", "capture_2.mp3"]);
    expect(pack.get("brilliant")).toEqual(["brilliant.mp3"]);
    expect(pack.has("castle")).toBe(false);
  });

  it("reads sound names that have an underscore of their own", () => {
    const pack = packFiles(["result_good.mp3", "result_good_2.mp3", "result_ok.mp3"]);
    expect(pack.get("result_good")).toEqual(["result_good.mp3", "result_good_2.mp3"]);
    expect(pack.get("result_ok")).toEqual(["result_ok.mp3"]);
  });

  it("orders takes by number, not as text", () => {
    expect(packFiles(["move_10.mp3", "move_2.mp3", "move.mp3"]).get("move")).toEqual(["move.mp3", "move_2.mp3", "move_10.mp3"]);
  });

  it("leaves out files of no sound", () => {
    const pack = packFiles(["index.json", "moves.mp3", "Move.mp3", "constructor.mp3", "move.wav", "notes.md"]);
    expect(pack.size).toBe(0);
  });
});

describe("pickTake", () => {
  it("plays the only take when there is one", () => {
    expect(pickTake(1, undefined, () => 0.9)).toBe(0);
    expect(pickTake(1, 0, () => 0.9)).toBe(0);
  });

  it("can pick any take for a sound's first play", () => {
    expect([0, 0.3, 0.6, 0.99].map((r) => pickTake(4, undefined, () => r))).toEqual([0, 1, 2, 3]);
  });

  it("never picks the take played last, and can pick every other one", () => {
    for (let last = 0; last < 4; last++) {
      const picks = new Set([0, 0.34, 0.67, 0.99].map((r) => pickTake(4, last, () => r)));
      expect(picks.has(last)).toBe(false);
      expect(picks.size).toBe(3);
    }
  });

  it("alternates between two takes", () => {
    let last: number | undefined;
    const played = Array.from({ length: 6 }, () => (last = pickTake(2, last, () => 0.5)));
    expect(played).toEqual([1, 0, 1, 0, 1, 0]);
  });
});
