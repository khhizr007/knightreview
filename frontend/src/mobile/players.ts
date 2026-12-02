// Looks a username up on Chess.com or Lichess (public APIs, no key), to confirm it during setup.
import type { Site } from "../lib/onlineGames";

export interface FoundPlayer {
  /** The name as the site spells it. */
  name: string;
  avatar: string | null;
  /** The rating the player uses most, with its speed ("Rapid 1450"). */
  rating: string | null;
}

const USERNAME = /^[A-Za-z0-9_-]{2,30}$/;

export function validUsername(name: string): boolean {
  return USERNAME.test(name.trim());
}

/** The player, or null when the site has no such username. Throws when the site cannot be reached. */
export async function findPlayer(site: Site, username: string, signal?: AbortSignal): Promise<FoundPlayer | null> {
  const name = username.trim();
  if (!validUsername(name)) return null;
  return site === "chesscom" ? chessCom(name, signal) : lichess(name, signal);
}

async function get(url: string, signal?: AbortSignal): Promise<Response | null> {
  const res = await fetch(url, { signal, headers: { Accept: "application/json" } });
  if (res.status === 404 || res.status === 410) return null;
  if (!res.ok) throw new Error(`The site answered ${res.status}`);
  return res;
}

const SPEEDS = ["rapid", "blitz", "bullet", "daily"] as const;

async function chessCom(name: string, signal?: AbortSignal): Promise<FoundPlayer | null> {
  const base = `https://api.chess.com/pub/player/${encodeURIComponent(name.toLowerCase())}`;
  const [profile, stats] = await Promise.all([get(base, signal), get(`${base}/stats`, signal).catch(() => null)]);
  if (!profile) return null;
  const p = (await profile.json()) as { username?: string; avatar?: string };
  let rating: string | null = null;
  if (stats) {
    const s = (await stats.json()) as Record<string, { last?: { rating?: number }; record?: { win?: number; loss?: number; draw?: number } } | undefined>;
    // The speed with the most games.
    let best = -1;
    for (const speed of SPEEDS) {
      const k = s[`chess_${speed}`];
      const games = (k?.record?.win ?? 0) + (k?.record?.loss ?? 0) + (k?.record?.draw ?? 0);
      if (k?.last?.rating && games > best) {
        best = games;
        rating = `${speed.charAt(0).toUpperCase()}${speed.slice(1)} ${k.last.rating}`;
      }
    }
  }
  return { name: p.username ?? name, avatar: p.avatar ?? null, rating };
}

async function lichess(name: string, signal?: AbortSignal): Promise<FoundPlayer | null> {
  const res = await get(`https://lichess.org/api/user/${encodeURIComponent(name)}`, signal);
  if (!res) return null;
  const u = (await res.json()) as { username?: string; disabled?: boolean; perfs?: Record<string, { rating?: number; games?: number }> };
  if (u.disabled) return null;
  let rating: string | null = null;
  let best = -1;
  for (const speed of ["rapid", "blitz", "bullet", "classical", "correspondence"]) {
    const p = u.perfs?.[speed];
    if (p?.rating && (p.games ?? 0) > best) {
      best = p.games ?? 0;
      rating = `${speed === "correspondence" ? "Daily" : speed.charAt(0).toUpperCase() + speed.slice(1)} ${p.rating}`;
    }
  }
  return { name: u.username ?? name, avatar: null, rating };
}
