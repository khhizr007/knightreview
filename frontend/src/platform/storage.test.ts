import { afterEach, describe, expect, it, vi } from "vitest";
import type { ReviewResult } from "../api/generated/ReviewResult";
import { packReview, reviewStorage, unpackReview } from "./storage";

const REVIEW = { plies: [{ ply: 1, san: "e4" }], white: { accuracy: { overall: 90 } }, black: { accuracy: { overall: 80 } } } as unknown as ReviewResult;

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe("saved reviews", () => {
  it("keeps a review as it is where the WebView cannot gzip", async () => {
    vi.stubGlobal("CompressionStream", undefined);
    const { value, bytes } = await packReview(REVIEW);
    expect(value).toBe(REVIEW);
    expect(bytes).toBe(JSON.stringify(REVIEW).length);
  });

  it("reads reviews saved before they were gzipped", async () => {
    expect(await unpackReview(REVIEW)).toBe(REVIEW);
    expect(await unpackReview(undefined)).toBeNull();
  });

  it("adds up what the saved reviews take", () => {
    localStorage.setItem(
      "kr.reviews",
      JSON.stringify({ a: { id: "1", savedAt: 1, side: null, accuracy: {}, bytes: 40_000 }, b: { id: "2", savedAt: 2, side: null, accuracy: {} } }),
    );
    expect(reviewStorage()).toEqual({ count: 2, bytes: 40_000 });
  });
});
