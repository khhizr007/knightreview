// Press and hold to repeat, for the move buttons.
import { useEffect, useRef, type PointerEvent as ReactPointerEvent } from "react";

/**
 * The buttons act on pointer up, not on click. A touch is followed by the browser's own click a
 * moment later, at the same spot, on whatever the action has put there: the Report button opened
 * the report, and the report's Start Review button, under the finger, took that click and went
 * straight back to the review. So after a touch acts, its click is dropped.
 */
let swallowUntil = 0;
function swallowNextClick() {
  swallowUntil = performance.now() + 600;
}
if (typeof document !== "undefined") {
  document.addEventListener(
    "click",
    (e) => {
      if (performance.now() > swallowUntil || e.detail === 0) return;
      swallowUntil = 0;
      e.preventDefault();
      e.stopPropagation();
    },
    true,
  );
}

/**
 * Tap to step once; hold to keep stepping, as in the reference app: after the system's long-press
 * delay the step repeats every 100 ms until released. `onHold(true)` marks the fast run (it plays a
 * light tick per move instead of each move's own haptic), `onHold(false)` its end. `tap`, when
 * given, is what a short tap does instead of one step (the Next button's own action).
 */
export function useHoldRepeat(step: () => void, onHold: (holding: boolean) => void, enabled = true, tap?: () => void) {
  const timer = useRef<number | null>(null);
  const pressed = useRef(false);
  const repeating = useRef(false);
  const latest = useRef({ step, onHold, tap });
  useEffect(() => {
    latest.current = { step, onHold, tap };
  });

  const stop = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    pressed.current = false;
    if (repeating.current) {
      repeating.current = false;
      latest.current.onHold(false);
    }
  };
  useEffect(() => stop, []);

  const onPointerDown = (e: ReactPointerEvent) => {
    if (e.button !== 0) return;
    stop();
    pressed.current = true;
    if (!enabled) return;
    timer.current = window.setTimeout(function tick() {
      if (!repeating.current) {
        repeating.current = true;
        latest.current.onHold(true);
      }
      latest.current.step();
      timer.current = window.setTimeout(tick, 100);
    }, 420);
  };
  const end = (fire: boolean, e?: { pointerType?: string }) => {
    const tapped = pressed.current && !repeating.current;
    stop();
    if (fire && tapped) {
      if (e?.pointerType === "touch") swallowNextClick();
      (latest.current.tap ?? latest.current.step)();
    }
  };
  return {
    onPointerDown,
    onPointerUp: (e: ReactPointerEvent) => end(true, e),
    onPointerCancel: () => end(false),
    onPointerLeave: () => end(false),
    // Keyboard and screen readers click without pointer events.
    onClick: (e: { detail: number }) => {
      if (e.detail === 0) (latest.current.tap ?? latest.current.step)();
    },
    onContextMenu: (e: { preventDefault: () => void }) => e.preventDefault(),
  };
}
