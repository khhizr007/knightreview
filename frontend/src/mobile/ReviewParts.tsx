// Pieces of the mobile review screen: the evaluation strip over the board and the move ribbon.
import { useEffect, useRef, type CSSProperties } from "react";
import type { Eval } from "../api/generated/Eval";
import type { PlyReview } from "../api/generated/PlyReview";
import { ClassificationIcon } from "../components/ClassificationIcon";
import { San } from "../components/PieceIcon";
import { CLASSIFICATIONS, favouredSide, formatEval, formatEvalShort, percent } from "../lib/format";
import { lastBookPly, showsListIcon } from "../lib/review";

/**
 * The evaluation as a thin bar across the top of the board (the reference app's "top" bar
 * placement), so the board can take the full width of the phone. White's share fills from the left.
 */
export function EvalStrip({ whiteExpectedPoints, evaluation }: { whiteExpectedPoints: number | null; evaluation: Eval | null }) {
  const idle = whiteExpectedPoints === null || evaluation === null;
  const white = idle ? 0.5 : Math.min(1, Math.max(0, whiteExpectedPoints));
  const favoured = idle ? null : favouredSide(evaluation);
  return (
    <div
      className={`m-eval ${idle ? "is-idle" : ""}`}
      role="meter"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(white * 100)}
      aria-label={idle ? "No evaluation for this position" : `Evaluation ${formatEval(evaluation)}, White expected score ${percent(white)}`}
    >
      <span className="m-eval__white" style={{ width: `${white * 100}%` }} />
      {!idle && (
        <span className={`m-eval__label m-eval__label--${favoured === "black" ? "black" : "white"}`}>{formatEvalShort(evaluation)}</span>
      )}
    </div>
  );
}

/**
 * Every move of the game in one scrolling row, the current one centred. Notable moves carry their
 * class icon, as in the desktop move list; tap a move to go to it.
 */
export function MoveRibbon({ plies, ply, onSelect, result, fast }: {
  plies: PlyReview[];
  ply: number;
  onSelect: (ply: number) => void;
  result: string | null;
  fast: boolean;
}) {
  const row = useRef<HTMLDivElement>(null);
  const lastBook = lastBookPly(plies);
  useEffect(() => {
    const el = row.current;
    const cur = el?.querySelector<HTMLElement>('[aria-current="true"]');
    if (!el || !cur) return;
    // Centre the current move without scrolling the page.
    const left = cur.offsetLeft - (el.clientWidth - cur.offsetWidth) / 2;
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    el.scrollTo({ left, behavior: reduce || fast ? "auto" : "smooth" });
  }, [ply, fast]);
  return (
    <div className="m-ribbon" ref={row} aria-label="Moves">
      <button type="button" className="m-move m-move--start" aria-current={ply === 0} onClick={() => onSelect(0)}>
        Start
      </button>
      {plies.map((p) => {
        const icon = showsListIcon(p, lastBook) ? p.classification : null;
        const color = p.classification ? CLASSIFICATIONS[p.classification].color : undefined;
        return (
          <button
            key={p.ply}
            type="button"
            className={`m-move ${p.mover === "white" ? "m-move--white" : "m-move--black"}`}
            aria-current={p.ply === ply}
            style={color ? ({ "--cls": color } as CSSProperties) : undefined}
            onClick={() => onSelect(p.ply)}
          >
            {p.mover === "white" && <span className="m-move__num">{p.move_number}.</span>}
            {icon && <ClassificationIcon value={icon} size={16} />}
            <San san={p.san} side={p.mover} />
          </button>
        );
      })}
      {result && <span className="m-move m-move--result">{result}</span>}
    </div>
  );
}
