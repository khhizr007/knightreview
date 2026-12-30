// What the app keeps on the phone: the user's usernames, the last game list, and finished reviews,
// kept for good (the server forgets a review after a day). Small things live in localStorage,
// reviews in IndexedDB, gzipped. Nothing here leaves the phone.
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
  /** The review's id on the server, which keeps it for a day (explored moves are judged against it; later, the phone sends the review along). */
  id: string;
  savedAt: number;
  side: Side | null;
  accuracy: { white: number | null; black: number | null };
  /** Bytes it takes on the phone (unknown for reviews saved before sizes were kept). */
  bytes?: number;
}

const INDEX = "kr.reviews";

export function reviewIndex(): Record<string, ReviewSummary> {
  return readJson<Record<string, ReviewSummary>>(INDEX, {});
}

/** How many reviews the phone keeps, and the space they take (reviews saved before sizes were kept count as 0). */
export function reviewStorage(): { count: number; bytes: number } {
  const all = Object.values(reviewIndex());
  return { count: all.length, bytes: all.reduce((n, s) => n + (s.bytes ?? 0), 0) };
}

/* A review is kept gzipped: a 35-move game's review is about 370 kB of JSON and about 45 kB
 * gzipped (with the full engine lines kept for explored moves), so a thousand reviews take some
 * 45 MB. Reviews are kept until the app is removed. */

/** A gzipped review as stored. Plain objects are reviews saved before compression. */
interface Packed {
  kr: "gzip-json";
  data: ArrayBuffer;
}

function isPacked(v: unknown): v is Packed {
  return typeof v === "object" && v !== null && (v as Packed).kr === "gzip-json" && (v as Packed).data instanceof ArrayBuffer;
}

/** The review gzipped, where the WebView can (CompressionStream, Chrome 80+); else as it is. */
export async function packReview(result: ReviewResult): Promise<{ value: Packed | ReviewResult; bytes: number }> {
  const json = JSON.stringify(result);
  if (typeof CompressionStream === "undefined") return { value: result, bytes: json.length };
  const stream = new Blob([json]).stream().pipeThrough(new CompressionStream("gzip"));
  const data = await new Response(stream).arrayBuffer();
  return { value: { kr: "gzip-json", data }, bytes: data.byteLength };
}

export async function unpackReview(value: unknown): Promise<ReviewResult | null> {
  if (!isPacked(value)) return (value as ReviewResult | undefined) ?? null;
  const stream = new Blob([value.data]).stream().pipeThrough(new DecompressionStream("gzip"));
  return JSON.parse(await new Response(stream).text()) as ReviewResult;
}

/**
 * Asks the WebView to keep the app's storage under disk pressure (it may otherwise clear "best
 * effort" storage). Once is enough; the answer is remembered by the WebView.
 */
function persistStorage() {
  try {
    void navigator.storage?.persist?.().catch(() => false);
  } catch {
    // Not available: storage stays best effort, which an installed app rarely loses.
  }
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

/** Saves a finished review for a game. If the phone is out of space, the oldest reviews make room. */
export async function saveReview(key: string, id: string, side: Side | null, result: ReviewResult) {
  persistStorage();
  let value: Packed | ReviewResult = result;
  let bytes = 0;
  try {
    ({ value, bytes } = await packReview(result));
  } catch {
    // Kept uncompressed.
  }
  const index = reviewIndex();
  index[key] = {
    id,
    savedAt: Date.now(),
    side,
    accuracy: { white: result.white.accuracy.overall, black: result.black.accuracy.overall },
    bytes,
  };
  for (let attempt = 0; attempt < 3; attempt++) {
    // After a failed write, the oldest tenth of the other reviews go, then the write is tried again.
    const drop =
      attempt === 0
        ? []
        : Object.entries(index)
            .filter(([k]) => k !== key)
            .sort((a, b) => a[1].savedAt - b[1].savedAt)
            .slice(0, Math.max(1, Math.ceil(Object.keys(index).length / 10)))
            .map(([k]) => k);
    for (const k of drop) delete index[k];
    try {
      await tx("readwrite", (s) => {
        s.put(value, key);
        for (const k of drop) s.delete(k);
      });
      writeJson(INDEX, index);
      return;
    } catch (e) {
      if (!(e instanceof DOMException && e.name === "QuotaExceededError")) break;
    }
  }
  // Without IndexedDB the review is simply not kept.
}

export async function loadReview(key: string): Promise<ReviewResult | null> {
  try {
    return await unpackReview(await tx<unknown>("readonly", (s) => s.get(key)));
  } catch {
    return null;
  }
}

/** Deletes every saved review. */
export async function clearReviews() {
  writeJson(INDEX, {});
  try {
    await tx("readwrite", (s) => s.clear());
  } catch {
    // Nothing kept.
  }
}
