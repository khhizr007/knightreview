// Pull to refresh, for the game list (Home.tsx).
//
// The list follows the finger with a soft resistance, ticks once when it has been pulled far
// enough, and on release eases to a held position while the games load, then eases back. The
// motion never goes through React: each frame writes two transforms (the list and the indicator),
// which the compositor moves without layout, so a long list stays smooth under the finger. React
// re-renders only when the spinner shows and hides.
import { useEffect, useRef, useState, type RefObject } from "react";

export const PULL = {
  /** The farthest the list moves, in px; the pull stiffens towards it. */
  max: 112,
  /** Finger travel (px) over which the pull stiffens: about 1.6 px of finger per px of list at first. */
  scale: 170,
  /** How far (px of list) the pull must go to refresh. */
  threshold: 64,
  /** Where the list rests while the games load. */
  hold: 56,
  /** The spinner shows at least this long, so a quick load does not flash. */
  minHoldMs: 600,
  /** Finger travel before the gesture is read as a pull (down) or something else (up, sideways). */
  lockPx: 8,
  /** Length of the ease to the held place and back (mobile.css .is-settling). */
  settleMs: 380,
} as const;

/** How far the list moves for a finger pulled `dy` px down: with the finger at first, then less, up to `PULL.max`. */
export function pullDistance(dy: number): number {
  if (dy <= 0) return 0;
  return PULL.max * (1 - Math.exp(-dy / PULL.scale));
}

/** What the indicator shows for a list pulled `distance` px. */
export function indicatorLook(distance: number): { y: number; opacity: number; rotate: number; scale: number } {
  const progress = Math.min(1, distance / PULL.threshold);
  return {
    // Centred in the gap above the list.
    y: (distance - PULL.hold) / 2,
    // Appears once the gap can hold it.
    opacity: Math.max(0, Math.min(1, (distance - 12) / (PULL.hold - 12))),
    // The arrow winds up as the pull nears the threshold.
    rotate: progress * 270,
    scale: 0.7 + 0.3 * progress,
  };
}

/**
 * One finger on the list: whether it is a pull, how far, and whether it has gone far enough. It
 * starts only with the list at its top, and gives up when the finger goes up or sideways first, or
 * when the list scrolls.
 */
export class PullGesture {
  private origin: { x: number; y: number } | null = null;
  private lock: "pull" | "other" | null = null;
  distance = 0;
  armed = false;

  begin(x: number, y: number, atTop: boolean): void {
    this.origin = atTop ? { x, y } : null;
    this.lock = null;
    this.distance = 0;
    this.armed = false;
  }

  get pulling(): boolean {
    return this.lock === "pull";
  }

  /** The finger moved. Returns whether the pull's look changed, and whether it just became armed. */
  move(x: number, y: number, atTop: boolean): { changed: boolean; armedNow: boolean } {
    const none = { changed: false, armedNow: false };
    if (!this.origin || this.lock === "other") return none;
    const dx = x - this.origin.x;
    const dy = y - this.origin.y;
    if (this.lock === null) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < PULL.lockPx) return none;
      this.lock = dy > Math.abs(dx) && atTop ? "pull" : "other";
      if (this.lock === "other") return none;
    }
    if (!atTop) {
      // The list scrolled under the finger: this is a scroll now, not a pull.
      this.lock = "other";
      const changed = this.distance !== 0;
      this.distance = 0;
      this.armed = false;
      return { changed, armedNow: false };
    }
    const distance = pullDistance(dy);
    const armed = distance >= PULL.threshold;
    const armedNow = armed && !this.armed;
    const changed = distance !== this.distance || armed !== this.armed;
    this.distance = distance;
    this.armed = armed;
    return { changed, armedNow };
  }

  /** The finger lifted: "refresh" when the pull went far enough, "cancel" when not, null when it was no pull. */
  end(): "refresh" | "cancel" | null {
    const outcome = this.lock === "pull" ? (this.armed ? "refresh" : "cancel") : null;
    this.origin = null;
    this.lock = null;
    this.armed = false;
    return outcome;
  }
}

export interface PullRefs {
  /** The scrolling list. */
  scroller: RefObject<HTMLDivElement | null>;
  /** Everything that moves down with the pull. */
  content: RefObject<HTMLDivElement | null>;
  /** The indicator above the list; its first child is the icon. */
  indicator: RefObject<HTMLDivElement | null>;
  /** The games are loading after a pull: the indicator shows the spinner. */
  holding: boolean;
}

/**
 * Pull to refresh on `scroller`. `onRefresh` starts loading and `busy` says when it is done; a
 * pull while a load already runs waits for that load instead of starting another.
 */
export function usePullToRefresh(onRefresh: () => void, busy: boolean, onArmed: () => void): PullRefs {
  const scroller = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const indicator = useRef<HTMLDivElement>(null);
  const [holding, setHolding] = useState(false);
  const latest = useRef({ onRefresh, busy, onArmed });
  useEffect(() => {
    latest.current = { onRefresh, busy, onArmed };
  });
  const settleWhenDone = useRef<() => void>(() => {});

  useEffect(() => {
    const el = scroller.current;
    const list = content.current;
    const mark = indicator.current;
    if (!el || !list || !mark) return;
    const gesture = new PullGesture();
    let frame = 0;
    let since = 0;
    let held = false;
    let settling = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let holdTimer: ReturnType<typeof setTimeout> | undefined;
    // Kept from scroll events, so a finger's move never reads layout right after a frame's write.
    let atTop = el.scrollTop <= 0;
    const onScroll = () => {
      atTop = el.scrollTop <= 0;
    };

    const paint = (distance: number, armed: boolean, spinner: boolean) => {
      const look = indicatorLook(distance);
      list.style.transform = distance > 0 ? `translate3d(0, ${distance}px, 0)` : "";
      mark.style.transform = `translate3d(0, ${look.y}px, 0)`;
      mark.style.opacity = String(look.opacity);
      mark.classList.toggle("is-armed", armed);
      const icon = mark.firstElementChild as HTMLElement | null;
      if (icon) icon.style.transform = spinner ? "" : `rotate(${look.rotate}deg) scale(${look.scale})`;
    };

    /** Eases to `distance`; `then` runs once it is there. */
    const easeTo = (distance: number, armed: boolean, then?: () => void) => {
      clearTimeout(timer);
      settling = true;
      el.classList.add("is-settling");
      paint(distance, armed, held);
      timer = setTimeout(() => {
        el.classList.remove("is-settling");
        settling = false;
        if (distance === 0) el.classList.remove("is-pulling");
        then?.();
      }, PULL.settleMs + 40);
    };

    const settle = () => {
      if (!held || latest.current.busy || performance.now() - since < PULL.minHoldMs) return;
      easeTo(0, false, () => {
        held = false;
        setHolding(false);
      });
    };
    settleWhenDone.current = settle;

    const onStart = (e: TouchEvent) => {
      // A second finger during a pull does not restart it.
      if (gesture.pulling) return;
      const t = e.touches[0];
      const free = e.touches.length === 1 && !held && !settling;
      atTop = el.scrollTop <= 0;
      if (t) gesture.begin(t.clientX, t.clientY, free && atTop);
    };
    const onMove = (e: TouchEvent) => {
      const t = e.touches[0];
      if (!t) return;
      const wasPulling = gesture.pulling;
      const { changed, armedNow } = gesture.move(t.clientX, t.clientY, atTop);
      if (gesture.pulling && !wasPulling) el.classList.add("is-pulling");
      if (armedNow) latest.current.onArmed();
      if (changed && !frame) {
        frame = requestAnimationFrame(() => {
          frame = 0;
          paint(gesture.distance, gesture.armed, false);
        });
      }
    };
    const onEnd = (e: TouchEvent) => {
      const outcome = gesture.end();
      if (outcome === null) return;
      cancelAnimationFrame(frame);
      frame = 0;
      if (outcome === "refresh" && e.type === "touchend") {
        held = true;
        since = performance.now();
        setHolding(true);
        easeTo(PULL.hold, false);
        // Back up once the spinner has shown its minimum time, if the load is done by then (else
        // when it ends: the `busy` effect below).
        clearTimeout(holdTimer);
        holdTimer = setTimeout(settle, PULL.minHoldMs);
        if (!latest.current.busy) latest.current.onRefresh();
      } else {
        easeTo(0, false);
      }
    };

    el.addEventListener("scroll", onScroll, { passive: true });
    el.addEventListener("touchstart", onStart, { passive: true });
    el.addEventListener("touchmove", onMove, { passive: true });
    el.addEventListener("touchend", onEnd, { passive: true });
    el.addEventListener("touchcancel", onEnd, { passive: true });
    return () => {
      el.removeEventListener("scroll", onScroll);
      el.removeEventListener("touchstart", onStart);
      el.removeEventListener("touchmove", onMove);
      el.removeEventListener("touchend", onEnd);
      el.removeEventListener("touchcancel", onEnd);
      cancelAnimationFrame(frame);
      clearTimeout(timer);
      clearTimeout(holdTimer);
      settleWhenDone.current = () => {};
    };
  }, []);

  // The load ended: ease back once the spinner has shown long enough.
  useEffect(() => {
    if (!busy) settleWhenDone.current();
  }, [busy]);

  return { scroller, content, indicator, holding };
}
