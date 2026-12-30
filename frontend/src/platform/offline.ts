// Reviews on the phone: the review server built into the Android app (KrOfflineReview plugin,
// android/.../offline/OfflineReviewPlugin.java), which runs the server's own code and Stockfish 18
// with the server's settings, so a review made here is the review the server makes.
//
// The API client (src/api/client.ts) sends a new review here when the phone can run it and the
// user has not chosen the server; requests that need no engine (reading a PGN, grading an
// explored move) come here whenever the phone can answer, so they work offline too.
import { registerPlugin } from "@capacitor/core";
import { setPhoneBackend, type PhoneBackend } from "../api/client";
import { isNative } from "./native";

export interface OfflineStatus {
  /** The phone has the engine and enough memory to run it. */
  available: boolean;
  /** Why not, when it is not. */
  reason?: string;
  /** Engines that search at once (more on phones with more memory). */
  engines: number;
  memoryMb: number;
}

interface KrOfflineReview {
  status(): Promise<OfflineStatus>;
  request(options: { method: string; path: string; body?: string }): Promise<{ status: number; body: string }>;
  info(): Promise<{ engine?: string; variant?: string; engines: number; idle_engines?: number }>;
  keepAwake(options: { on: boolean }): Promise<void>;
}

const plugin = isNative ? registerPlugin<KrOfflineReview>("KrOfflineReview") : null;

const UNAVAILABLE: OfflineStatus = { available: false, reason: "Reviews on the phone need the Android app.", engines: 0, memoryMb: 0 };

let status: Promise<OfflineStatus> | null = null;
/** Set once the phone failed to answer: the rest of the session uses the server. */
let failure: string | null = null;

/** Whether reviews can run on this phone. Asked once; it starts nothing. */
export function offlineStatus(): Promise<OfflineStatus> {
  status ??= plugin
    ? plugin.status().catch(() => ({ ...UNAVAILABLE, reason: "The review engine is not in this build." }))
    : Promise.resolve(UNAVAILABLE);
  return status.then((s) => (failure ? { ...s, available: false, reason: failure } : s));
}

const PLACE = "kr.reviewOnPhone";

/** The user's choice: review on the phone (the default) or on the server. */
export function reviewOnPhonePreferred(): boolean {
  try {
    return localStorage.getItem(PLACE) !== "0";
  } catch {
    return true;
  }
}

export function setReviewOnPhonePreferred(on: boolean) {
  try {
    localStorage.setItem(PLACE, on ? "1" : "0");
  } catch {
    // Not kept: the default (the phone) applies next time.
  }
}

/** Keeps the screen on while a review runs on the phone (a sleeping phone pauses it). */
export function keepAwake(on: boolean) {
  void plugin?.keepAwake({ on }).catch(() => {});
}

/** What the phone's engine runs, once it has started (Settings shows it). */
export async function engineInfo(): Promise<{ engine?: string; variant?: string; engines: number } | null> {
  if (!plugin || !(await offlineStatus()).available) return null;
  return plugin.info().catch(() => null);
}

const backend: PhoneBackend = {
  async send(method, path, body) {
    if (!plugin) throw new Error(UNAVAILABLE.reason);
    try {
      const reply = await plugin.request({ method, path, ...(body === undefined ? {} : { body }) });
      return { status: reply.status, text: reply.body };
    } catch (e) {
      // The phone's server could not start (the library or the engine's files are missing): say
      // why, and use the KnightReview server from now on rather than failing every request.
      if ((e as { code?: string }).code === "unavailable") failure = e instanceof Error ? e.message : String(e);
      throw e;
    }
  },
  async forReviews() {
    return reviewOnPhonePreferred() && (await offlineStatus()).available;
  },
  async ready() {
    return (await offlineStatus()).available;
  },
};

let connected = false;

/** Connects the API client to the phone's server (once; the app calls it at start). */
export function initOfflineReviews() {
  if (!plugin || connected) return;
  connected = true;
  setPhoneBackend(backend);
}
