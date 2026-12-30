// Typed client for the review API (see docs/api.md). Types are generated
// from the Rust backend by ts-rs into ./generated.
import type { ApiErrorEnvelope } from "./generated/ApiErrorEnvelope";
import type { CreateReviewRequest } from "./generated/CreateReviewRequest";
import type { Defaults } from "./generated/Defaults";
import type { Health } from "./generated/Health";
import type { JudgeMoveRequest } from "./generated/JudgeMoveRequest";
import type { JudgeWithReviewRequest } from "./generated/JudgeWithReviewRequest";
import type { ParseResponse } from "./generated/ParseResponse";
import type { PositionAnalysisResponse } from "./generated/PositionAnalysisResponse";
import type { ReviewResult } from "./generated/ReviewResult";
import type { ReviewStatus } from "./generated/ReviewStatus";
import type { SidelineJudgement } from "./generated/SidelineJudgement";

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: unknown;

  constructor(status: number, code: string, message: string, details?: unknown) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

/**
 * Where the API lives. Empty on the website, where it is served from the same origin; the Android
 * app (an app build, `--mode app`) calls the public server by its full address.
 */
const API_BASE = (import.meta.env.VITE_API_BASE ?? "").replace(/\/$/, "");

/** Who answers a request: the KnightReview server, or the copy of it built into the phone app. */
export type Backend = "server" | "phone";

/**
 * The server built into the phone app (src/platform/offline.ts): the same API, answered on the
 * phone. Registered by the app with `setPhoneBackend`; the website has none.
 */
export interface PhoneBackend {
  /** Sends one request, as to the server. Rejects when the phone cannot answer at all. */
  send(method: string, path: string, body: string | undefined): Promise<{ status: number; text: string }>;
  /** Whether new reviews run on the phone: it can, and the user has not chosen the server. */
  forReviews(): Promise<boolean>;
  /** Whether the phone can answer at all (it has the engine and it started). */
  ready(): Promise<boolean>;
}

let phone: PhoneBackend | null = null;

/** Lets requests go to the phone's own server (null: everything goes to the KnightReview server). */
export function setPhoneBackend(backend: PhoneBackend | null) {
  phone = backend;
  reviewBackends.clear();
}

/** Which backend runs each review started since the app opened (status, result and cancel follow it). */
const reviewBackends = new Map<string, Backend>();

/** The backend of a request that needs no engine (parsing a PGN, judging a move): the phone when it can. */
async function lightBackend(): Promise<Backend> {
  return phone && (await phone.ready()) ? "phone" : "server";
}

function abortError(): DOMException {
  return new DOMException("The request was aborted.", "AbortError");
}

async function sendToServer(method: string, path: string, body: string | undefined, signal?: AbortSignal) {
  let response: Response;
  try {
    response = await fetch(API_BASE + path, {
      method,
      headers: body === undefined ? undefined : { "Content-Type": "application/json" },
      body,
      signal,
    });
  } catch (cause) {
    if (cause instanceof DOMException && cause.name === "AbortError") throw cause;
    throw new ApiError(0, "network_error", "Servers unavailable. Check your connection and try again.");
  }
  return { status: response.status, text: await response.text() };
}

async function sendToPhone(method: string, path: string, body: string | undefined, signal?: AbortSignal) {
  if (!phone) throw new ApiError(0, "engine_unavailable", "Reviews on this phone are not available.");
  if (signal?.aborted) throw abortError();
  let reply: { status: number; text: string };
  try {
    reply = await phone.send(method, path, body);
  } catch (cause) {
    throw new ApiError(0, "engine_unavailable", cause instanceof Error ? cause.message : String(cause));
  }
  // The phone answers in moments; an aborted request's answer is dropped, as fetch would.
  if (signal?.aborted) throw abortError();
  return reply;
}

async function request<T>(method: string, path: string, body?: unknown, signal?: AbortSignal, backend: Backend = "server"): Promise<T> {
  const json = body === undefined ? undefined : JSON.stringify(body);
  const { status, text } = backend === "phone" ? await sendToPhone(method, path, json, signal) : await sendToServer(method, path, json, signal);
  const data: unknown = text ? safeJson(text) : null;
  if (status < 200 || status >= 300) {
    const envelope = data as Partial<ApiErrorEnvelope> | null;
    const err = envelope?.error;
    throw new ApiError(status, err?.code ?? "http_error", err?.message ?? `Request failed with status ${status}`, err?.details);
  }
  return data as T;
}

/** The backend running review `id`: the one that started it, else the phone when it can answer. */
async function backendOf(id: string): Promise<Backend> {
  return reviewBackends.get(id) ?? (await lightBackend());
}

/**
 * Starts a review on the phone when the user wants it there and the phone can, else on the server;
 * `on` forces one (a review that failed on the phone can run on the server instead).
 */
async function createReview(req: CreateReviewRequest, on?: Backend): Promise<ReviewStatus> {
  const backend: Backend = on ?? (phone && (await phone.forReviews()) ? "phone" : "server");
  const status = await request<ReviewStatus>("POST", "/api/reviews", req, undefined, backend);
  reviewBackends.set(status.id, backend);
  return status;
}

/** Where review `id` runs, once it has started (the progress screen says so). */
export function reviewBackend(id: string): Backend | undefined {
  return reviewBackends.get(id);
}

function safeJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export const api = {
  health: (signal?: AbortSignal) => request<Health>("GET", "/api/health", undefined, signal),
  defaults: () => request<Defaults>("GET", "/api/config/defaults"),
  parseGames: async (pgn: string) => request<ParseResponse>("POST", "/api/games/parse", { pgn }, undefined, await lightBackend()),
  createReview,
  reviewStatus: async (id: string, signal?: AbortSignal) =>
    request<ReviewStatus>("GET", `/api/reviews/${encodeURIComponent(id)}`, undefined, signal, await backendOf(id)),
  reviewResult: async (id: string, signal?: AbortSignal) =>
    request<ReviewResult>("GET", `/api/reviews/${encodeURIComponent(id)}/result`, undefined, signal, await backendOf(id)),
  cancelReview: async (id: string) =>
    request<ReviewStatus>("DELETE", `/api/reviews/${encodeURIComponent(id)}`, undefined, undefined, await backendOf(id)),
  analyzePosition: (fen: string, multipv = 3) =>
    request<PositionAnalysisResponse>("POST", "/api/positions/analyze", { fen, multipv }),
  /** Classifies a sideline move with the review's rules, from the browser engine's lines. */
  judgeMove: async (id: string, req: JudgeMoveRequest, signal?: AbortSignal) =>
    request<SidelineJudgement>("POST", `/api/reviews/${encodeURIComponent(id)}/judge`, req, signal, await backendOf(id)),
  /**
   * As `judgeMove`, sending the review along: for a review its server no longer keeps. The phone
   * answers it when it can (no engine search is needed), so explored moves are graded offline too.
   */
  judgeWithReview: async (req: JudgeWithReviewRequest, signal?: AbortSignal) =>
    request<SidelineJudgement>("POST", "/api/judge", req, signal, await lightBackend()),
};
