import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PULL, PullGesture, indicatorLook, pullDistance, usePullToRefresh } from "./pull";

describe("pullDistance", () => {
  it("follows the finger at first, then stiffens, and never passes the maximum", () => {
    expect(pullDistance(-40)).toBe(0);
    expect(pullDistance(0)).toBe(0);
    // About 0.66 px of list per px of finger at the start.
    expect(pullDistance(10)).toBeCloseTo(6.4, 1);
    // Each further 20 px of finger moves the list less.
    let last = 0;
    let step = Infinity;
    for (let dy = 20; dy <= 600; dy += 20) {
      const d = pullDistance(dy);
      expect(d).toBeGreaterThan(last);
      expect(d - last).toBeLessThan(step);
      step = d - last;
      last = d;
    }
    expect(pullDistance(5000)).toBeLessThanOrEqual(PULL.max);
  });

  it("reaches the refresh threshold at a comfortable reach", () => {
    expect(pullDistance(130)).toBeLessThan(PULL.threshold);
    expect(pullDistance(160)).toBeGreaterThanOrEqual(PULL.threshold);
  });

  it("shows the indicator only once the gap can hold it", () => {
    expect(indicatorLook(0).opacity).toBe(0);
    expect(indicatorLook(PULL.hold).opacity).toBe(1);
    expect(indicatorLook(PULL.threshold).rotate).toBe(270);
    // Centred in the gap above the list.
    expect(indicatorLook(PULL.hold).y).toBe(0);
  });
});

describe("PullGesture", () => {
  it("pulls when the finger goes down from the top, and refreshes past the threshold", () => {
    const g = new PullGesture();
    g.begin(100, 100, true);
    expect(g.move(100, 104, true).changed).toBe(false); // not read yet
    expect(g.move(102, 140, true).changed).toBe(true);
    expect(g.pulling).toBe(true);
    expect(g.armed).toBe(false);
    expect(g.move(102, 300, true).armedNow).toBe(true);
    expect(g.move(102, 320, true).armedNow).toBe(false); // ticks once
    expect(g.end()).toBe("refresh");
  });

  it("cancels a short pull", () => {
    const g = new PullGesture();
    g.begin(0, 0, true);
    g.move(0, 60, true);
    expect(g.end()).toBe("cancel");
  });

  it("is no pull when the list is not at its top, or the finger goes up or sideways first", () => {
    const below = new PullGesture();
    below.begin(0, 0, false);
    expect(below.move(0, 200, true).changed).toBe(false);
    expect(below.end()).toBeNull();

    const sideways = new PullGesture();
    sideways.begin(0, 0, true);
    sideways.move(30, 10, true);
    expect(sideways.move(30, 200, true).changed).toBe(false);
    expect(sideways.end()).toBeNull();

    const up = new PullGesture();
    up.begin(0, 100, true);
    up.move(0, 80, true);
    expect(up.move(0, 300, true).changed).toBe(false);
    expect(up.end()).toBeNull();
  });

  it("gives up when the list scrolls under the finger", () => {
    const g = new PullGesture();
    g.begin(0, 0, true);
    g.move(0, 100, true);
    expect(g.distance).toBeGreaterThan(0);
    expect(g.move(0, 120, false)).toEqual({ changed: true, armedNow: false });
    expect(g.distance).toBe(0);
    expect(g.move(0, 300, true).changed).toBe(false);
    expect(g.end()).toBeNull();
  });
});

function Harness({ busy, onRefresh, onArmed }: { busy: boolean; onRefresh: () => void; onArmed: () => void }) {
  const pull = usePullToRefresh(onRefresh, busy, onArmed);
  return (
    <div data-testid="scroller" ref={pull.scroller}>
      <div data-testid="indicator" ref={pull.indicator}>
        <span>{pull.holding ? "spinner" : "arrow"}</span>
      </div>
      <div data-testid="content" ref={pull.content} />
    </div>
  );
}

function touch(el: Element, type: "touchstart" | "touchmove" | "touchend" | "touchcancel", y = 0, x = 50) {
  const e = new Event(type, { bubbles: true });
  Object.defineProperty(e, "touches", { value: type === "touchend" || type === "touchcancel" ? [] : [{ clientX: x, clientY: y }] });
  act(() => {
    el.dispatchEvent(e);
  });
}

/** Lets `ms` pass: animation frames, the settle and the hold timers. */
function wait(ms: number) {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
}

describe("usePullToRefresh", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame", "performance", "Date"] });
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  /** Drags from y=100 down by `dy` px in steps, as a finger does. */
  function drag(scroller: Element, dy: number) {
    touch(scroller, "touchstart", 100);
    for (let y = 100; y <= 100 + dy; y += 20) {
      touch(scroller, "touchmove", y);
      wait(16);
    }
  }

  it("moves the list with the finger, holds it while the games load, then eases back", () => {
    const onRefresh = vi.fn();
    const onArmed = vi.fn();
    const { rerender } = render(<Harness busy={false} onRefresh={onRefresh} onArmed={onArmed} />);
    const scroller = screen.getByTestId("scroller");
    const content = screen.getByTestId("content");

    drag(scroller, 240);
    // Under the finger: a transform, no transition (it follows the finger exactly).
    expect(content.style.transform).toBe(`translate3d(0, ${pullDistance(240)}px, 0)`);
    expect(scroller.classList.contains("is-settling")).toBe(false);
    expect(scroller.classList.contains("is-pulling")).toBe(true);
    expect(onArmed).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("indicator").classList.contains("is-armed")).toBe(true);

    touch(scroller, "touchend");
    // Released past the threshold: it eases to the held place, refreshes once, shows the spinner.
    expect(scroller.classList.contains("is-settling")).toBe(true);
    expect(content.style.transform).toBe(`translate3d(0, ${PULL.hold}px, 0)`);
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(screen.getByText("spinner")).toBeTruthy();

    // The load runs and ends quickly; the spinner still shows its minimum time.
    rerender(<Harness busy={true} onRefresh={onRefresh} onArmed={onArmed} />);
    wait(150);
    rerender(<Harness busy={false} onRefresh={onRefresh} onArmed={onArmed} />);
    expect(content.style.transform).toBe(`translate3d(0, ${PULL.hold}px, 0)`);
    wait(PULL.minHoldMs);
    // Easing back...
    expect(scroller.classList.contains("is-settling")).toBe(true);
    expect(content.style.transform).toBe("");
    wait(PULL.settleMs + 60);
    // ...and at rest: no transform, no layer, the arrow back for next time.
    expect(scroller.classList.contains("is-settling")).toBe(false);
    expect(scroller.classList.contains("is-pulling")).toBe(false);
    expect(screen.getByText("arrow")).toBeTruthy();
    expect(onRefresh).toHaveBeenCalledTimes(1);
  });

  it("keeps the spinner until a slow load ends", () => {
    const onRefresh = vi.fn();
    const { rerender } = render(<Harness busy={false} onRefresh={onRefresh} onArmed={() => {}} />);
    const scroller = screen.getByTestId("scroller");
    drag(scroller, 240);
    touch(scroller, "touchend");
    rerender(<Harness busy={true} onRefresh={onRefresh} onArmed={() => {}} />);
    wait(3000);
    expect(screen.getByText("spinner")).toBeTruthy();
    expect(screen.getByTestId("content").style.transform).toBe(`translate3d(0, ${PULL.hold}px, 0)`);
    rerender(<Harness busy={false} onRefresh={onRefresh} onArmed={() => {}} />);
    wait(PULL.settleMs + 60);
    expect(screen.getByText("arrow")).toBeTruthy();
    expect(screen.getByTestId("content").style.transform).toBe("");
  });

  it("eases back without refreshing after a short pull or a cancelled touch", () => {
    const onRefresh = vi.fn();
    render(<Harness busy={false} onRefresh={onRefresh} onArmed={() => {}} />);
    const scroller = screen.getByTestId("scroller");
    const content = screen.getByTestId("content");

    drag(scroller, 60);
    touch(scroller, "touchend");
    expect(scroller.classList.contains("is-settling")).toBe(true);
    expect(content.style.transform).toBe("");
    wait(PULL.settleMs + 60);

    drag(scroller, 240);
    touch(scroller, "touchcancel");
    expect(content.style.transform).toBe("");
    expect(onRefresh).not.toHaveBeenCalled();
  });

  it("joins a load that is already running instead of starting another", () => {
    const onRefresh = vi.fn();
    const { rerender } = render(<Harness busy={true} onRefresh={onRefresh} onArmed={() => {}} />);
    const scroller = screen.getByTestId("scroller");
    drag(scroller, 240);
    touch(scroller, "touchend");
    expect(onRefresh).not.toHaveBeenCalled();
    expect(screen.getByText("spinner")).toBeTruthy();
    rerender(<Harness busy={false} onRefresh={onRefresh} onArmed={() => {}} />);
    wait(PULL.minHoldMs + PULL.settleMs + 60);
    expect(screen.getByText("arrow")).toBeTruthy();
  });

  it("does nothing while the list is scrolled down", () => {
    const onRefresh = vi.fn();
    render(<Harness busy={false} onRefresh={onRefresh} onArmed={() => {}} />);
    const scroller = screen.getByTestId("scroller");
    scroller.scrollTop = 200;
    drag(scroller, 240);
    touch(scroller, "touchend");
    expect(screen.getByTestId("content").style.transform).toBe("");
    expect(onRefresh).not.toHaveBeenCalled();
  });
});
