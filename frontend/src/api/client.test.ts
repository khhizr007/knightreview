import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, api, reviewBackend, setPhoneBackend, type PhoneBackend } from "./client";
import type { JudgeWithReviewRequest } from "./generated/JudgeWithReviewRequest";

const REQ = { pgn: "1. e4 e5", game_index: 0, strength: "standard" } as const;

/** A phone backend that answers every request with `reply` and records them. */
function fakePhone(opts: { forReviews: boolean; ready: boolean; reply?: (method: string, path: string) => { status: number; text: string } }) {
  const calls: { method: string; path: string; body: string | undefined }[] = [];
  const backend: PhoneBackend = {
    send: vi.fn(async (method: string, path: string, body: string | undefined) => {
      calls.push({ method, path, body });
      return opts.reply ? opts.reply(method, path) : { status: 200, text: JSON.stringify({ id: "phone-1", state: "queued" }) };
    }),
    forReviews: async () => opts.forReviews,
    ready: async () => opts.ready,
  };
  return { backend, calls };
}

let fetched: string[];

beforeEach(() => {
  fetched = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      fetched.push(url);
      return new Response(JSON.stringify({ id: "server-1", state: "queued" }), { status: 200 });
    }),
  );
});

afterEach(() => {
  setPhoneBackend(null);
  vi.unstubAllGlobals();
});

describe("where requests go", () => {
  it("goes to the server when the app has no phone backend (the website)", async () => {
    const status = await api.createReview(REQ);
    expect(status.id).toBe("server-1");
    await api.reviewStatus("server-1");
    await api.parseGames("1. e4");
    expect(fetched).toEqual(["/api/reviews", "/api/reviews/server-1", "/api/games/parse"]);
    expect(reviewBackend("server-1")).toBe("server");
  });

  it("runs a review on the phone, and follows it there", async () => {
    const phone = fakePhone({ forReviews: true, ready: true });
    setPhoneBackend(phone.backend);
    const status = await api.createReview(REQ);
    expect(status.id).toBe("phone-1");
    expect(reviewBackend("phone-1")).toBe("phone");
    await api.reviewStatus("phone-1");
    await api.reviewResult("phone-1");
    await api.cancelReview("phone-1");
    expect(phone.calls.map((c) => `${c.method} ${c.path}`)).toEqual([
      "POST /api/reviews",
      "GET /api/reviews/phone-1",
      "GET /api/reviews/phone-1/result",
      "DELETE /api/reviews/phone-1",
    ]);
    expect(JSON.parse(phone.calls[0]?.body ?? "")).toEqual(REQ);
    expect(fetched).toEqual([]);
  });

  it("sends reviews to the server when the user chose it, but still reads and judges on the phone", async () => {
    const phone = fakePhone({ forReviews: false, ready: true });
    setPhoneBackend(phone.backend);
    const status = await api.createReview(REQ);
    expect(status.id).toBe("server-1");
    await api.reviewStatus("server-1");
    await api.parseGames("1. e4");
    await api.judgeWithReview({} as JudgeWithReviewRequest);
    expect(fetched).toEqual(["/api/reviews", "/api/reviews/server-1"]);
    expect(phone.calls.map((c) => c.path)).toEqual(["/api/games/parse", "/api/judge"]);
  });

  it("can force a review onto the server (after it failed on the phone)", async () => {
    const phone = fakePhone({ forReviews: true, ready: true });
    setPhoneBackend(phone.backend);
    const status = await api.createReview(REQ, "server");
    expect(status.id).toBe("server-1");
    expect(reviewBackend("server-1")).toBe("server");
    expect(phone.calls).toEqual([]);
  });

  it("uses the server for everything when the phone cannot run reviews", async () => {
    const phone = fakePhone({ forReviews: false, ready: false });
    setPhoneBackend(phone.backend);
    await api.createReview(REQ);
    await api.parseGames("1. e4");
    await api.judgeWithReview({} as JudgeWithReviewRequest);
    expect(fetched).toEqual(["/api/reviews", "/api/games/parse", "/api/judge"]);
    expect(phone.calls).toEqual([]);
  });
});

describe("the phone's answers", () => {
  it("turns the phone's error envelope into the same ApiError as the server's", async () => {
    const phone = fakePhone({
      forReviews: true,
      ready: true,
      reply: () => ({ status: 404, text: JSON.stringify({ error: { code: "not_found", message: "review not found", details: null } }) }),
    });
    setPhoneBackend(phone.backend);
    const err = await api.reviewStatus("gone").catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect((err as ApiError).status).toBe(404);
    expect((err as ApiError).code).toBe("not_found");
  });

  it("reports a phone that cannot answer as an unavailable engine", async () => {
    const backend: PhoneBackend = {
      send: async () => {
        throw new Error("The engine's files are missing from this build.");
      },
      forReviews: async () => true,
      ready: async () => true,
    };
    setPhoneBackend(backend);
    const err = await api.createReview(REQ).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect((err as ApiError).status).toBe(0);
    expect((err as ApiError).code).toBe("engine_unavailable");
    expect((err as ApiError).message).toBe("The engine's files are missing from this build.");
  });

  it("drops the answer of an aborted request, as fetch does", async () => {
    const phone = fakePhone({ forReviews: true, ready: true });
    setPhoneBackend(phone.backend);
    await api.createReview(REQ);
    const controller = new AbortController();
    controller.abort();
    const err = await api.reviewStatus("phone-1", controller.signal).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(DOMException);
    expect((err as DOMException).name).toBe("AbortError");
  });
});
