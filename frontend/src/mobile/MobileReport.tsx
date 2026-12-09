// The game report on a phone: the coach's verdict, both players' accuracy, the evaluation graph, the
// move counts by class, the phases and the takeaways, with Start Review in thumb reach.
import { useEffect, useMemo, useState, type CSSProperties } from "react";
import type { Classification } from "../api/generated/Classification";
import type { Phase } from "../api/generated/Phase";
import type { Side } from "../api/generated/Side";
import { ClassificationIcon } from "../components/ClassificationIcon";
import { CoachBubble } from "../components/Coach";
import { EvalGraph } from "../components/EvalGraph";
import { PieceIcon, San } from "../components/PieceIcon";
import type { ReviewController } from "../hooks/useReviewController";
import { playerName, reportHeadline } from "../lib/coach";
import { CLASSIFICATIONS, PHASES, REPORT_ORDER, formatAccuracy, moveNumberLabel } from "../lib/format";
import { firstPlyOf } from "../lib/review";
import { gameTakeaways } from "../lib/takeaways";
import { TopBar } from "./ui";

/** Phase accuracy shown as the class it would earn, as on the desktop report. */
function phaseGrade(acc: number): Classification {
  if (acc >= 90) return "best";
  if (acc >= 80) return "excellent";
  if (acc >= 70) return "good";
  if (acc >= 60) return "inaccuracy";
  if (acc >= 50) return "mistake";
  return "blunder";
}

const PHASE_KEYS: Phase[] = ["opening", "middlegame", "endgame"];

/** The report has played its entrance for this review: going back to it shows it as it is. */
const shown = new WeakSet<object>();

/**
 * An accuracy that counts up to its value when the report first opens, as the reference app's
 * report does (0.9 s, slowing at the end). Shown at once with reduced motion, or the second time.
 */
function CountUp({ value, from = 0, animate = true }: { value: number | null; from?: number; animate?: boolean }) {
  const [shownValue, setShown] = useState(() => (animate && value != null ? from : value));
  useEffect(() => {
    if (!animate || value == null || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) {
      setShown(value);
      return;
    }
    const start = performance.now() + 250;
    let raf = 0;
    const tick = (now: number) => {
      const t = Math.min(1, Math.max(0, (now - start) / 900));
      const eased = 1 - (1 - t) ** 3;
      setShown(from + (value - from) * eased);
      if (t < 1) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [value, from, animate]);
  return <>{formatAccuracy(shownValue)}</>;
}

export function MobileReport({ c, onBack, onStart, onReviewAt }: { c: ReviewController; onBack: () => void; onStart: () => void; onReviewAt: (ply: number) => void }) {
  const { review } = c;
  const takeaways = useMemo(() => gameTakeaways(review), [review]);
  // The entrance plays the first time the report opens, not when coming back from the review.
  const [intro] = useState(() => !shown.has(review));
  useEffect(() => {
    shown.add(review);
  }, [review]);
  // The user's side on the left, as the board puts it at the bottom.
  const you: Side = review.settings.player_side ?? "white";
  const sides: Side[] = you === "white" ? ["white", "black"] : ["black", "white"];
  const stats = (side: Side) => (side === "white" ? review.white : review.black);
  const count = (side: Side, cls: Classification) => stats(side).tally.find((t) => t.classification === cls)?.count ?? 0;
  // Every class, zeros included, as the reference app's report lists them.
  const rows = REPORT_ORDER;

  return (
    <div className={`m-screen-body m-report ${intro ? "m-report--intro" : ""}`}>
      <TopBar title="Game Report" onBack={onBack} />
      <div className="m-report__scroll">
        <div className="m-report__coach">
          <CoachBubble>
            <p className="coach__line">{reportHeadline(review)}</p>
          </CoachBubble>
        </div>

        <section className="m-players" aria-label="Accuracy">
          {sides.map((side) => {
            const s = stats(side);
            return (
              <div key={side} className={`m-player ${side === you ? "is-you" : ""}`}>
                <span className={`avatar avatar--${side} m-player__avatar`} aria-hidden="true">
                  <PieceIcon kind="p" side={side} size={40} />
                </span>
                <span className="m-player__name">{playerName(review, side)}</span>
                <span className="m-player__elo">{s.elo ?? " "}</span>
                <span className={`m-player__acc m-player__acc--${side}`}>
                  <CountUp value={s.accuracy.overall} animate={intro} />
                </span>
                <span className="m-player__caption">Accuracy</span>
              </div>
            );
          })}
        </section>

        <section className="m-card m-report__graph" aria-label="Evaluation graph">
          <EvalGraph points={review.graph} plies={review.plies} current={c.ply} phaseStarts={review.phase_starts} onSelect={onReviewAt} height={92} />
          <p className="m-card__hint">Tap the graph to open that move.</p>
        </section>

        <section className="m-card m-tally" aria-label="Moves by class">
          {rows.map((cls, row) => (
            <div key={cls} className="m-tally__row" style={{ "--i": row } as CSSProperties}>
              {sides.map((side, i) => {
                const n = count(side, cls);
                const ply = n > 0 ? firstPlyOf(review, side, cls) : null;
                const cell = (
                  <span className="m-tally__n" style={{ color: n > 0 ? CLASSIFICATIONS[cls].color : undefined }}>
                    {n}
                  </span>
                );
                const button = ply ? (
                  <button
                    key={side}
                    type="button"
                    className="m-tally__count"
                    onClick={() => onReviewAt(ply)}
                    aria-label={`${playerName(review, side)}: ${n} ${CLASSIFICATIONS[cls].label}, open the first`}
                  >
                    {cell}
                  </button>
                ) : (
                  <span key={side} className="m-tally__count">
                    {cell}
                  </span>
                );
                return i === 0 ? (
                  <span key={side} className="m-tally__left">
                    {button}
                  </span>
                ) : (
                  <span key={side} className="m-tally__right">
                    {button}
                  </span>
                );
              })}
              <span className="m-tally__class">
                <ClassificationIcon value={cls} size={22} />
                {CLASSIFICATIONS[cls].label}
              </span>
            </div>
          ))}
        </section>

        <section className="m-card m-phases" aria-label="Phases">
          {PHASE_KEYS.map((phase) => (
            <div key={phase} className="m-phases__row">
              {sides.map((side, i) => {
                const acc = stats(side).accuracy[phase];
                const cell =
                  acc == null ? (
                    <span className="m-phases__none">–</span>
                  ) : (
                    <span className="m-phases__grade" title={`${formatAccuracy(acc)} accuracy`}>
                      <ClassificationIcon value={phaseGrade(acc)} size={20} />
                      {acc.toFixed(0)}
                    </span>
                  );
                return (
                  <span key={side} className={i === 0 ? "m-phases__left" : "m-phases__right"}>
                    {cell}
                  </span>
                );
              })}
              <span className="m-phases__name">{PHASES[phase]}</span>
            </div>
          ))}
        </section>

        {takeaways.length > 0 && (
          <section className="m-takeaways" aria-label="Takeaways">
            <h2 className="m-section">Takeaways</h2>
            {takeaways.map((t) => (
              <div key={`${t.side}-${t.text}`} className={`m-takeaway m-takeaway--${t.kind}`}>
                <span className={`avatar avatar--${t.side} m-takeaway__side`} aria-hidden="true">
                  <PieceIcon kind="p" side={t.side} size={20} />
                </span>
                <div className="m-takeaway__body">
                  <p>{t.text}</p>
                  <div className="m-takeaway__moves">
                    {t.plies.map((p) => {
                      const m = review.plies[p - 1];
                      if (!m) return null;
                      return (
                        <button key={p} type="button" className="m-chip m-chip--move" onClick={() => onReviewAt(p)}>
                          <span className="m-move__num">{moveNumberLabel(m.move_number, m.mover)}</span>
                          <San san={m.san} side={m.mover} />
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            ))}
          </section>
        )}
        <p className="m-report__about">
          {review.engine}
          {review.game.opening ? ` · ${review.game.opening.name}` : ""}
        </p>
      </div>

      <footer className="m-report__dock">
        <button type="button" className="m-btn m-btn--primary m-btn--block m-btn--big" onClick={onStart}>
          Start Review
        </button>
      </footer>
    </div>
  );
}
