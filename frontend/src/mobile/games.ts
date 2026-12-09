// What the game list shows about a game, read from its PGN on the phone (no server call).
import { makeFen } from "chessops/fen";
import { parsePgn, startingPosition } from "chessops/pgn";
import { parseSan } from "chessops/san";
import type { OnlineGame } from "../lib/onlineGames";

/** A PGN header's value, or null. */
export function pgnHeader(pgn: string, name: string): string | null {
  const m = new RegExp(`^\\[${name} "([^"]*)"\\]`, "m").exec(pgn);
  return m?.[1]?.trim() || null;
}

/** Number of moves (plies) in the PGN's main line. */
export function plyCount(pgn: string): number {
  const body = pgn
    .replace(/^\[.*\]\s*$/gm, "")
    .replace(/\{[^}]*\}/g, " ")
    .replace(/;[^\n]*/g, " ");
  // Drop variations, innermost first.
  let text = body;
  for (let i = 0; i < 8 && /\([^()]*\)/.test(text); i++) text = text.replace(/\([^()]*\)/g, " ");
  return text
    .replace(/\$\d+/g, " ")
    .replace(/\d+\.(\.\.)?/g, " ")
    .replace(/(1-0|0-1|1\/2-1\/2|\*)\s*$/, " ")
    .split(/\s+/)
    .filter((t) => /^[a-hKQRBNO]/.test(t)).length;
}

/** The opening's name, from the PGN's Opening header or Chess.com's opening link. */
export function openingName(pgn: string): string | null {
  const named = pgnHeader(pgn, "Opening");
  if (named && named !== "?") return named;
  const url = pgnHeader(pgn, "ECOUrl");
  const slug = url?.split("/openings/")[1];
  if (!slug) return null;
  // "Italian-Game-Two-Knights-Defense-4.d3-Nf6" → "Italian Game Two Knights Defense"
  const name = slug.replace(/-\d+\..*$/, "").replace(/-/g, " ").trim();
  return name || null;
}

/** How the game ended, in the user's words where the PGN names them ("You won by resignation"). */
export function endingText(game: OnlineGame, username: string | null): string | null {
  const t = pgnHeader(game.pgn, "Termination");
  if (!t || !/\b(won|drawn|draw|abandoned|timeout|time)\b/i.test(t)) return null;
  if (!username) return t;
  const you = t.replace(new RegExp(`^${username.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "i"), "You");
  return you.charAt(0).toUpperCase() + you.slice(1);
}

/** The position at the end of the PGN's main line, or null when the PGN cannot be read. */
export function finalFen(pgn: string): string | null {
  const game = parsePgn(pgn)[0];
  if (!game) return null;
  const start = startingPosition(game.headers);
  if (start.isErr) return null;
  const pos = start.value;
  for (const node of game.moves.mainline()) {
    const move = parseSan(pos, node.san);
    if (!move) break;
    pos.play(move);
  }
  return makeFen(pos.toSetup());
}

/** "3 min ago", "2 h ago", or the time of day for older games. */
export function agoText(ms: number, now = Date.now()): string {
  const min = Math.round((now - ms) / 60000);
  if (min < 1) return "just now";
  if (min < 60) return `${min} min ago`;
  const h = Math.round(min / 60);
  if (h < 12) return `${h} h ago`;
  return new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

/** The list section a game falls in: "Today", "Yesterday", a weekday this week, or a date. */
export function dayLabel(ms: number, now = new Date()): string {
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(now) - day(new Date(ms))) / 86400000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  const date = new Date(ms);
  if (days < 7) return date.toLocaleDateString(undefined, { weekday: "long" });
  const sameYear = date.getFullYear() === now.getFullYear();
  return date.toLocaleDateString(undefined, { month: "long", day: "numeric", ...(sameYear ? {} : { year: "numeric" }) });
}

/** Speed words as the sites use them, capitalised for the list. */
export function speedLabel(speed: string): string {
  if (!speed) return "";
  if (speed === "correspondence") return "Daily";
  return speed.charAt(0).toUpperCase() + speed.slice(1);
}
