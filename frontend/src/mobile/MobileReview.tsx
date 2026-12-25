// The move-by-move review on a phone. From the top: the board at the full width of the phone with
// the players and a thin evaluation strip, then the coach, then the moves and the buttons in thumb
// reach. The coach sits under the board so a finger tapping a phrase in it ("the knight on f3")
// never covers the arrows that phrase draws on the board.
import { useEffect, useRef, useState, type MutableRefObject, type RefObject, type TouchEvent as ReactTouchEvent } from "react";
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

export function MobileReview({ c, onBack }: Props) {
  const { review } = c;
  const [menu, setMenu] = useState(false);
  const [haptics, setHaptics] = useState(hapticsEnabled);
  const scrubbing = useRef(false);
  const [fast, setFast] = useState(false);
  const onHold = (holding: boolean) => {
    scrubbing.current = holding;
    setFast(holding);
  };
  useReviewHaptics(c, scrubbing);

  const coach = c.coach;
  // Where the plain move buttons apply: a game move, the start, or a move explored on the board.
  const navMode = !coach || coach.kind === "move" || coach.kind === "start" || coach.kind === "sideline";
  const actions = coach?.actions ?? [];
  const primary = actions.find((a) => a.primary) ?? (actions.length > 0 && !navMode ? actions[actions.length - 1]! : null);
  const secondary = actions.filter((a) => a !== primary);
  const canScrubForward = navMode && (coach?.kind === "move" || coach?.kind === "start" || coach?.kind === "sideline");

  const holdPrev = useHoldRepeat(() => c.stepBoard(-1), onHold);
  const holdNext = useHoldRepeat(
    () => c.stepBoard(1),
    onHold,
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
  // Which way the last step went, so the coach's note slides in from that side (set while
  // rendering, React's pattern for state that follows a prop, so the note mounts with it).
  const [prevPly, setPrevPly] = useState(c.ply);
  const [back, setBack] = useState(false);
  if (c.ply !== prevPly) {
    setPrevPly(c.ply);
    setBack(c.ply < prevPly);
  }
  const boardBox = useRef<HTMLDivElement>(null);
  const coachZone = useRef<HTMLElement>(null);
  useRetryMotion(c, boardBox, coachZone);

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
        <div className="m-boardbox" ref={boardBox}>
          <BoardView
            motion={fast ? "fast" : "mobile"}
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
        ref={coachZone}
        className={`m-review__coach m-coachzone--${coach?.kind ?? "none"} ${back ? "m-review__coach--back" : ""}`}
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
          fast={fast}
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

const reduceMotion = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;

/**
 * The retry's motion, as a puzzle app does it: the board shakes a little on a wrong move and
 * glows green when the move is found, and each new hint is scrolled into view.
 */
function useRetryMotion(c: ReviewController, board: RefObject<HTMLDivElement | null>, coach: RefObject<HTMLElement | null>) {
  const retry = c.retry;
  const tries = retry?.tries ?? 0;
  const status = retry?.status ?? null;
  const hint = retry?.hint ?? 0;

  useEffect(() => {
    if (status !== "wrong" || tries === 0 || reduceMotion()) return;
    const a = board.current?.animate(
      [
        { transform: "translateX(0)" },
        { transform: "translateX(-7px)" },
        { transform: "translateX(6px)" },
        { transform: "translateX(-4px)" },
        { transform: "translateX(2px)" },
        { transform: "translateX(0)" },
      ],
      { duration: 340, easing: "ease-out" },
    );
    return () => a?.cancel();
  }, [tries, status, board]);

  useEffect(() => {
    if (status !== "correct" || reduceMotion()) return;
    const a = board.current?.animate(
      [
        { boxShadow: "0 0 0 0 rgba(129, 182, 76, 0)", filter: "brightness(1)" },
        { boxShadow: "0 0 0 6px rgba(129, 182, 76, 0.85)", filter: "brightness(1.08)", offset: 0.3 },
        { boxShadow: "0 0 0 0 rgba(129, 182, 76, 0)", filter: "brightness(1)" },
      ],
      { duration: 700, easing: "ease-out" },
    );
    return () => a?.cancel();
  }, [status, board]);

  useEffect(() => {
    if (hint === 0) return;
    const t = window.setTimeout(() => {
      coach.current?.querySelector(".retry-hint.is-new")?.scrollIntoView({ block: "nearest", behavior: reduceMotion() ? "auto" : "smooth" });
    }, 40);
    return () => window.clearTimeout(t);
  }, [hint, coach]);
}
