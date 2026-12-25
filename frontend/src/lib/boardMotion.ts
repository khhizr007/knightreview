import { read } from "chessground/fen";
import type { Key, Pieces } from "chessground/types";
import { samePiece } from "chessground/util";

/** A short move should feel immediate, a long diagonal should still be possible to follow.
 * Don't slide unrelated pieces through one another on timeline jumps. */
export function glideMs(before: Pieces, fen: string, fast: boolean): number {
  const after = read(fen);
  const changed = (a: Pieces, b: Pieces) =>
    [...a].filter(([key, piece]) => {
      const other = b.get(key);
      return !other || !samePiece(piece, other);
    });
  const leaving = changed(before, after);
  const arriving = changed(after, before);
  if (leaving.length > 2 || arriving.length > 2) return 0;

  // Captures (including undo) have one travelling piece, castling has two of one colour.
  const distance = (a: Key, b: Key) => Math.hypot(a.charCodeAt(0) - b.charCodeAt(0), Number(a[1]) - Number(b[1]));
  const paths = arriving.flatMap(([to, piece]) =>
    leaving.filter(([, p]) => samePiece(p, piece)).map(([from]) => ({ colour: piece.color, length: distance(from, to) })),
  );
  if (!paths.length || paths.some((p) => p.colour !== paths[0]!.colour)) return 0;
  if (fast) return 80; // Leave a settled frame between 100 ms repeat ticks.
  return Math.min(190, Math.round(110 + 18 * Math.max(...paths.map((p) => p.length))));
}
