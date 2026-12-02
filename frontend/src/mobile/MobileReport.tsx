// The game report on a phone: the coach's verdict, both players' accuracy, the evaluation graph, the
// move counts by class, the phases and the takeaways, with Start Review in thumb reach.
import { useMemo, useState } from "react";
import type { Classification } from "../api/generated/Classification";
import type { Phase } from "../api/generated/Phase";
import type { Side } from "../api/generated/Side";
import { ClassificationIcon } from "../components/ClassificationIcon";
import { CoachBubble } from "../components/Coach";
import { EvalGraph } from "../components/EvalGraph";
import { PieceIcon, San } from "../components/PieceIcon";
import type { ReviewController } from "../hooks/useReviewController";
import { playerName, reportHeadline } from "../lib/coach";
import { CLASSIFICATIONS, PHASES, REPORT_ORDER, foldedReportRows, formatAccuracy, moveNumberLabel } from "../lib/format";
import { firstPlyOf } from "../lib/review";
import { gameTakeaways } from "../lib/takeaways";
import { MIcons } from "./icons";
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

export function MobileReport({ c, onBack, onStart, onReviewAt }: { c: ReviewController; onBack: () => void; onStart: () => void; onReviewAt: (ply: number) => void }) {
  const { review } = c;
  const takeaways = useMemo(() => gameTakeaways(review), [review]);
  const [all, setAll] = useState(false);
  // The user's side on the left, as the board puts it at the bottom.
  const you: Side = review.settings.player_side ?? "white";
  const sides: Side[] = you === "white" ? ["white", "black"] : ["black", "white"];
  const stats = (side: Side) => (side === "white" ? review.white : review.black);
  const count = (side: Side, cls: Classification) => stats(side).tally.find((t) => t.classification === cls)?.count ?? 0;
  const folded = foldedReportRows((cls) => count("white", cls) + count("black", cls));
  const rows = REPORT_ORDER.filter((cls) => all || !folded.has(cls));

  return (
    <div className="m-screen-body m-report">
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
                <span className={`m-player__acc m-player__acc--${side}`}>{formatAccuracy(s.accuracy.overall)}</span>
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
          {rows.map((cls) => (
            <div key={cls} className="m-tally__row">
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
          {folded.size > 0 && (
            <button type="button" className="m-tally__more" aria-expanded={all} onClick={() => setAll((a) => !a)}>
              {all ? "Show fewer" : "Show every class"}
              <span className={all ? "is-up" : ""}>{MIcons.chevronDown}</span>
            </button>
          )}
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
