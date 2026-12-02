// The move-by-move review on a phone. From the top: the board at the full width of the phone with
// the players and a thin evaluation strip, then the coach, then the moves and the buttons in thumb
// reach. The coach sits under the board so a finger tapping a phrase in it ("the knight on f3")
// never covers the arrows that phrase draws on the board.
import { useEffect, useRef, useState, type MutableRefObject, type TouchEvent as ReactTouchEvent } from "react";
import type { Side } from "../api/generated/Side";
import { BoardView } from "../components/BoardView";
import { LiveLines, type CoachAction } from "../components/Coach";
import { Icons } from "../components/icons";
import { PlayerStrip } from "../components/PlayerStrip";
import type { ReviewController } from "../hooks/useReviewController";
import { playerName } from "../lib/coach";
import { FILTERS } from "../lib/review";
import { sanFlags } from "../lib/sound";
import { haptic, hapticLater, hapticSupport, hapticsEnabled, setHapticsEnabled } from "../platform/haptics";
import { MIcons } from "./icons";
import { EvalStrip, MoveRibbon } from "./ReviewParts";
import { classHaptic, moveHaptic } from "./reviewHaptics";
import { useHoldRepeat } from "./hold";
import { IconButton, Sheet, SwitchRow, TopBar } from "./ui";

interface Props {
  c: ReviewController;
  onBack: () => void;
  /** The server no longer has this review, so explored moves cannot be judged. */
  stale: boolean;
  onRerun: () => void;
}

/** Primary actions that move on, drawn with the forward chevron. */
const FORWARD = new Set(["Next", "Start", "Next move", "Continue line"]);
const TIP = "kr.tip.phrases";
/** Moves the phrase tip shows on before it stops, if no phrase is tapped first. */
const TIP_TIMES = 3;

function tipCount(): number {
  try {
    return Number(localStorage.getItem(TIP) ?? 0) || 0;
  } catch {
    return TIP_TIMES;
  }
}

function setTipCount(n: number) {
  try {
    localStorage.setItem(TIP, String(n));
  } catch {
    // Shown again next time.
  }
}

/**
 * The phrase tip: a short note over the coach, the first few times a move's note has phrases that
 * draw on the board. It fades after a few seconds, and never shows again once a phrase is tapped.
 */
function usePhraseTip(ply: number, hasPhrases: boolean): [boolean, () => void] {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!hasPhrases || tipCount() >= TIP_TIMES) return;
    setTipCount(tipCount() + 1);
    setShown(true);
    const t = setTimeout(() => setShown(false), 5000);
    return () => {
      clearTimeout(t);
      setShown(false);
    };
  }, [ply, hasPhrases]);
  const done = () => {
    setShown(false);
    setTipCount(TIP_TIMES);
  };
  return [shown, done];
}

export function MobileReview({ c, onBack, stale, onRerun }: Props) {
  const { review } = c;
  const [menu, setMenu] = useState(false);
  const [haptics, setHaptics] = useState(hapticsEnabled);
  const scrubbing = useRef(false);
  useReviewHaptics(c, scrubbing);

  const coach = c.coach;
  // Where the plain move buttons apply: a game move, the start, or a move explored on the board.
  const navMode = !coach || coach.kind === "move" || coach.kind === "start" || coach.kind === "sideline";
  const actions = coach?.actions ?? [];
  const primary = actions.find((a) => a.primary) ?? (actions.length > 0 && !navMode ? actions[actions.length - 1]! : null);
  const secondary = actions.filter((a) => a !== primary);
  const canScrubForward = navMode && (coach?.kind === "move" || coach?.kind === "start" || coach?.kind === "sideline");

  const holdPrev = useHoldRepeat(
    () => c.stepBoard(-1),
    (h) => (scrubbing.current = h),
  );
  const holdNext = useHoldRepeat(
    () => c.stepBoard(1),
    (h) => (scrubbing.current = h),
    canScrubForward,
    () => primary?.onClick(),
  );

  const swipe = useSwipe(
    () => (navMode ? c.advance() : undefined),
    () => (navMode ? c.stepBoard(-1) : undefined),
  );

  const strip = (side: Side) => (
    <PlayerStrip
      side={side}
      name={playerName(review, side)}
      elo={side === "white" ? review.white.elo : review.black.elo}
      material={c.material[side]}
      toMove={c.toMove === side}
      clock={c.clocks?.[side] ?? null}
    />
  );
  const evalShown = c.shownMove || c.bar ? c.bar : c.point ? { ep: c.point.white_expected_points, eval: c.point.eval } : null;
  const filterLabel = FILTERS.find((f) => f.id === c.filter)?.label;
  // The tip shows under a game move whose note has phrases that draw on the board.
  const hasPhrases =
    coach?.kind === "move" && !!c.current?.coach?.sentences.some((s) => s.fragments.some((f) => f.arrows.length > 0 || f.squares.length > 0));
  const [tip, tipDone] = usePhraseTip(c.ply, hasPhrases);

  return (
    <div className="m-screen-body m-review">
      <TopBar
        title="Game Review"
        onBack={onBack}
        end={
          <>
            <IconButton label="Flip board" onClick={() => c.setFlipped((f) => !f)} pressed={c.flipped}>
              {MIcons.flip}
            </IconButton>
            <IconButton label="Review options" onClick={() => setMenu(true)}>
              {MIcons.more}
            </IconButton>
          </>
        }
      />

      <section className="m-review__board" aria-label="Board">
        {strip(c.top)}
        <EvalStrip whiteExpectedPoints={evalShown?.ep ?? null} evaluation={evalShown?.eval ?? null} />
        <div className="m-boardbox">
          <BoardView
            fen={c.displayFen}
            flipped={c.boardFlipped}
            arrows={c.arrows}
            squareStyles={c.squareStyles}
            badge={c.badge}
            endMarks={c.endMarks}
            check={c.checkSquare}
            moves={c.boardMoves}
            promotion={c.boardPromotion}
          />
        </div>
        {strip(c.bottom)}
      </section>

      <section
        className={`m-review__coach m-coachzone--${coach?.kind ?? "none"}`}
        aria-live="polite"
        aria-label="Coach"
        {...swipe}
        onClickCapture={(e) => {
          if (e.target instanceof Element && e.target.closest(".coach__ref--live")) tipDone();
        }}
      >
        {c.filter !== "all" && (
          <button type="button" className="m-filterpill" onClick={() => c.setFilter("all")}>
            Stepping through: {filterLabel}
            {Icons.close}
          </button>
        )}
        {stale && coach?.kind === "sideline" && !c.shownJudged && (
          <div className="m-stale">
            <p>Exploring needs a fresh review: the server keeps a review for a day.</p>
            <button type="button" className="m-btn m-btn--small m-btn--primary" onClick={onRerun}>
              Review again
            </button>
          </div>
        )}
        {coach?.bubble}
        {c.engineLines && c.shownMove && !c.shownOver && (
          <LiveLines fen={c.shownMove.fen} engine={c.live} onPlay={(line, move) => c.playMoves(c.liveLines[line]?.moves.slice(0, move + 1) ?? [])} />
        )}
      </section>
      {tip && hasPhrases && (
        <p className="m-tip" role="status">
          Tap an underlined phrase to see it on the board
        </p>
      )}

      <footer className="m-review__dock">
        <MoveRibbon
          plies={review.plies}
          ply={c.ply}
          onSelect={(p) => c.go(p)}
          result={review.game.result && review.game.result !== "*" ? review.game.result : null}
        />
        <div className="m-dock">
          <div className="m-dock__tools">
            {secondary.map((a) => (
              <DockTool key={a.label} action={a} />
            ))}
          </div>
          {navMode && (
            <button type="button" className="m-dock__prev" aria-label="Previous move" {...holdPrev}>
              {MIcons.prev}
            </button>
          )}
          {primary && (
            <button
              type="button"
              className={`m-dock__primary ${primary.primary ? "" : "m-dock__primary--quiet"}`}
              aria-label={primary.label}
              {...holdNext}
            >
              <span>{primary.label}</span>
              {FORWARD.has(primary.label) ? MIcons.next : primary.label === "Report" ? primary.icon : null}
            </button>
          )}
        </div>
      </footer>

      <Sheet open={menu} onClose={() => setMenu(false)} title="Review options">
        <div className="m-sheet__group">
          <h3 className="m-sheet__label">Step through</h3>
          <div className="m-segs">
            {FILTERS.map((f) => (
              <button
                key={f.id}
                type="button"
                className="m-seg"
                aria-pressed={c.filter === f.id}
                onClick={() => {
                  c.setFilter(f.id);
                  setMenu(false);
                }}
              >
                {f.label}
              </button>
            ))}
          </div>
        </div>
        <div className="m-sheet__group">
          <SwitchRow label="Engine arrow" hint="The engine's best move from the position shown" checked={c.showSuggestion} onChange={c.setEngineArrow} />
          {c.shownMove && !c.shownOver && <SwitchRow label="Engine lines" hint="While you explore your own moves" checked={c.engineLines} onChange={() => c.toggleEngineLines()} />}
          <SwitchRow label="Sounds" checked={c.soundOn} onChange={() => c.toggleSound()} />
          {hapticSupport() !== "none" && (
            <SwitchRow
              label="Haptics"
              checked={haptics}
              onChange={(on) => {
                setHapticsEnabled(on);
                setHaptics(on);
                if (on) haptic("success");
              }}
            />
          )}
        </div>
        <button
          type="button"
          className="m-btn m-btn--quiet m-btn--block"
          onClick={() => {
            setMenu(false);
            if (c.ply >= c.total) c.go(0);
            c.setPlaying(true);
          }}
        >
          {Icons.play} Play through the game
        </button>
      </Sheet>
    </div>
  );
}

function DockTool({ action }: { action: CoachAction }) {
  return (
    <button
      type="button"
      className={`m-tool ${action.pressed ? "is-pressed" : ""} ${action.label === "Retry" ? "m-tool--retry" : ""}`}
      onClick={action.onClick}
      aria-pressed={action.pressed}
      title={action.hint}
    >
      <span className="m-tool__icon">{action.icon ?? Icons.close}</span>
      <span className="m-tool__label">{action.label}</span>
    </button>
  );
}

/** A horizontal swipe on the coach: left for the next move, right for the previous one. */
function useSwipe(onLeft: () => void, onRight: () => void) {
  const start = useRef<{ x: number; y: number; t: number } | null>(null);
  return {
    onTouchStart: (e: ReactTouchEvent) => {
      const t = e.touches[0];
      start.current = t ? { x: t.clientX, y: t.clientY, t: Date.now() } : null;
    },
    onTouchEnd: (e: ReactTouchEvent) => {
      const s = start.current;
      const t = e.changedTouches[0];
      start.current = null;
      if (!s || !t) return;
      const dx = t.clientX - s.x;
      const dy = t.clientY - s.y;
      if (Math.abs(dx) < 56 || Math.abs(dx) < Math.abs(dy) * 1.6 || Date.now() - s.t > 600) return;
      if (dx < 0) onLeft();
      else onRight();
    },
  };
}

/**
 * The review's haptics, by the reference app's rules: each move as the board plays it (yours
 * lighter than your opponent's), its class 150 ms later for Brilliant, Great, Miss, Mistake and
 * Blunder, the result after a mate, a light tick per move while a button is held, and the retry's
 * found or not-yet.
 */
function useReviewHaptics(c: ReviewController, scrubbing: MutableRefObject<boolean>) {
  const { review, ply, total, shownMove, shownClass, retry, previewMove } = c;
  const side = review.settings.player_side ?? null;

  const lastPly = useRef(ply);
  useEffect(() => {
    const from = lastPly.current;
    lastPly.current = ply;
    if (from === ply) return;
    const back = ply === from - 1;
    const move = back ? review.plies[from - 1] : review.plies[ply - 1];
    if (!move) return;
    if (scrubbing.current) return haptic("fast");
    haptic(moveHaptic(move.flags, side === null || move.mover === side));
    if (back) return;
    const later: (() => void)[] = [];
    const cls = classHaptic(move.classification);
    if (cls) later.push(hapticLater(cls, 150));
    if (ply === total && move.flags.checkmate) later.push(hapticLater(side === null || move.mover === side ? "win" : "lose", cls ? 500 : 250));
    return () => later.forEach((cancel) => cancel());
  }, [ply, review, total, side, scrubbing]);

  // A move explored on the board: yours.
  const lastShown = useRef(shownMove);
  useEffect(() => {
    const before = lastShown.current;
    lastShown.current = shownMove;
    if (!shownMove || shownMove === before) return;
    haptic(scrubbing.current ? "fast" : moveHaptic(shownMove.flags, true));
  }, [shownMove, scrubbing]);

  // Its class, once the server has judged it.
  useEffect(() => {
    const cls = classHaptic(shownClass);
    if (cls && shownMove) return hapticLater(cls, 150);
  }, [shownClass, shownMove]);

  // A coach or engine line stepping on the board.
  const lastPreview = useRef(previewMove);
  useEffect(() => {
    const before = lastPreview.current;
    lastPreview.current = previewMove;
    if (previewMove && previewMove !== before) haptic(moveHaptic(sanFlags(previewMove.san), true));
  }, [previewMove]);

  // Retry: not the best move yet, or found.
  const lastRetry = useRef(retry);
  useEffect(() => {
    const before = lastRetry.current;
    lastRetry.current = retry;
    if (!retry || retry === before) return;
    if (retry.status === "wrong") haptic("incorrect");
    else if (retry.status === "correct" && before?.status !== "correct") haptic("correct");
  }, [retry]);
}
