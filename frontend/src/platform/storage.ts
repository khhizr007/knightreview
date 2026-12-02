// What the app keeps on the phone: the user's usernames, the last game list, and finished reviews
// (the server forgets a review after a day, the phone keeps it). Small things live in localStorage,
// reviews in IndexedDB. Nothing here leaves the phone.
import type { ReviewResult } from "../api/generated/ReviewResult";
import type { Side } from "../api/generated/Side";
import type { OnlineGame, Site } from "../lib/onlineGames";

/* ------------------------------------------------------------------ small values */

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw == null ? fallback : (JSON.parse(raw) as T);
  } catch {
    return fallback;
  }
}

function writeJson(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Storage full or unavailable: the value just won't persist.
  }
}

/** The user's accounts; at least one is set once setup is done. */
export interface Profile {
  chesscom: string | null;
  lichess: string | null;
}

const PROFILE = "kr.profile";

export function loadProfile(): Profile | null {
  const p = readJson<Profile | null>(PROFILE, null);
  return p && (p.chesscom || p.lichess) ? p : null;
}

export function saveProfile(p: Profile) {
  writeJson(PROFILE, p);
}

export function profileSites(p: Profile): { site: Site; username: string }[] {
  const out: { site: Site; username: string }[] = [];
  if (p.chesscom) out.push({ site: "chesscom", username: p.chesscom });
  if (p.lichess) out.push({ site: "lichess", username: p.lichess });
  return out;
}

/** The last game list, shown at once while a fresh one loads. */
interface GameCache {
  /** The profile the list was loaded for, so a changed account does not show old games. */
  for: string;
  fetchedAt: number;
  games: OnlineGame[];
}

const GAMES = "kr.games";

const profileKey = (p: Profile) => `${p.chesscom ?? ""}|${p.lichess ?? ""}`.toLowerCase();

export function loadGames(p: Profile): GameCache | null {
  const c = readJson<GameCache | null>(GAMES, null);
  return c && c.for === profileKey(p) ? c : null;
}

export function saveGames(p: Profile, games: OnlineGame[]) {
  writeJson(GAMES, { for: profileKey(p), fetchedAt: Date.now(), games } satisfies GameCache);
}

/* ------------------------------------------------------------------ reviews */

/** A game's key across sites. */
export const gameKey = (g: Pick<OnlineGame, "site" | "id">) => `${g.site}:${g.id}`;

/** What the game list needs to know about a saved review, without loading it. */
export interface ReviewSummary {
  /** The review's id on the server (exploring sidelines needs it, while the server still has it). */
  id: string;
  savedAt: number;
  side: Side | null;
  accuracy: { white: number | null; black: number | null };
}

const INDEX = "kr.reviews";
/** Reviews kept on the phone; the oldest go first (a 40-move game is about 0.25 MB). */
const KEEP = 60;
/** The server keeps a finished review for a day; a little less, to be safe. */
export const SERVER_KEEPS_MS = 20 * 60 * 60 * 1000;

export function reviewIndex(): Record<string, ReviewSummary> {
  return readJson<Record<string, ReviewSummary>>(INDEX, {});
}

const DB = "knightreview";
const STORE = "reviews";

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

function tx<T>(mode: IDBTransactionMode, run: (s: IDBObjectStore) => IDBRequest<T> | void): Promise<T | undefined> {
  return openDb().then(
    (db) =>
      new Promise<T | undefined>((resolve, reject) => {
        const t = db.transaction(STORE, mode);
        const req = run(t.objectStore(STORE));
        t.oncomplete = () => resolve(req ? req.result : undefined);
        t.onerror = () => reject(t.error);
        t.onabort = () => reject(t.error);
      }),
  );
}

/** Saves a finished review for a game, and forgets the oldest beyond `KEEP`. */
export async function saveReview(key: string, id: string, side: Side | null, result: ReviewResult) {
  const index = reviewIndex();
  index[key] = {
    id,
    savedAt: Date.now(),
    side,
    accuracy: { white: result.white.accuracy.overall, black: result.black.accuracy.overall },
  };
  const old = Object.entries(index)
    .sort((a, b) => b[1].savedAt - a[1].savedAt)
    .slice(KEEP)
    .map(([k]) => k);
  for (const k of old) delete index[k];
  writeJson(INDEX, index);
  try {
    await tx("readwrite", (s) => {
      s.put(result, key);
      for (const k of old) s.delete(k);
    });
  } catch {
    // Without IndexedDB the review is simply not kept.
  }
}

export async function loadReview(key: string): Promise<ReviewResult | null> {
  try {
    return ((await tx<ReviewResult>("readonly", (s) => s.get(key))) as ReviewResult | undefined) ?? null;
  } catch {
    return null;
  }
}
