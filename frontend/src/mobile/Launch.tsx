// The launch: the system launch screen's logo tile, picked up by the page and brought to life.
//
// Android shows its launch screen (android/…/drawable/kr_splash_icon.xml) until this component has
// drawn the same 120 px tile in the same place; then it goes, and nothing visibly changes. From
// there, about a second:
//   1. the knight hops, as a knight does, and lands with a little squash; a ring ripples out;
//   2. the name rises in under the tile;
//   3. the tile flies into the game list's top bar, where the logo lives, as the screen fades in.
// With reduced motion the launch screen just fades.
import { registerPlugin } from "@capacitor/core";
import { useEffect, useRef } from "react";
import { Piece } from "../components/pieces";
import { isNative } from "../platform/native";

const KrLaunch = registerPlugin<{ ready: () => Promise<void> }>("KrLaunch");

/** The tile's size, as the native launch screen draws it (dp = CSS px in the WebView). */
export const LAUNCH_TILE = 120;

const EASE = "cubic-bezier(0.2, 1, 0.3, 1)";

export function Launch({ onDone }: { onDone: () => void }) {
  const root = useRef<HTMLDivElement>(null);
  const tile = useRef<HTMLDivElement>(null);
  const knight = useRef<HTMLSpanElement>(null);
  const ring = useRef<HTMLSpanElement>(null);
  const word = useRef<HTMLDivElement>(null);
  const done = useRef(onDone);
  useEffect(() => {
    done.current = onDone;
  });

  useEffect(() => {
    // The native launch screen goes once this frame is on screen.
    let raf = requestAnimationFrame(() => {
      raf = requestAnimationFrame(() => {
        if (isNative) void KrLaunch.ready().catch(() => undefined);
      });
    });
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    const anims: Animation[] = [];
    const play = (el: Element | null, frames: Keyframe[], options: KeyframeAnimationOptions) => {
      const a = el?.animate(frames, { fill: "both", ...options });
      if (a) anims.push(a);
      return a;
    };
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      done.current();
    };

    if (reduce || !root.current?.animate) {
      const a = play(root.current, [{ opacity: 1 }, { opacity: 0 }], { duration: 220, delay: 150 });
      if (a) a.onfinish = finish;
      else finish();
      return () => {
        cancelAnimationFrame(raf);
        anims.forEach((x) => x.cancel());
      };
    }

    // 1. The hop: up and turning, then down with a squash, and the tile dips as it lands.
    play(
      knight.current,
      [
        { transform: "translateY(0) rotate(0) scale(1, 1)", offset: 0 },
        { transform: "translateY(-18px) rotate(-12deg) scale(1, 1.04)", offset: 0.42, easing: "cubic-bezier(0.4, 0, 0.6, 1)" },
        { transform: "translateY(0) rotate(0) scale(1.08, 0.9)", offset: 0.72 },
        { transform: "translateY(0) rotate(0) scale(1, 1)", offset: 1 },
      ],
      { duration: 520, delay: 120, easing: "cubic-bezier(0.3, 0, 0.3, 1)" },
    );
    play(
      tile.current,
      [{ transform: "scale(1)" }, { transform: "scale(0.94)", offset: 0.5 }, { transform: "scale(1)" }],
      { duration: 260, delay: 480, easing: "ease-out" },
    );
    play(
      ring.current,
      [
        { opacity: 0.55, transform: "scale(1)" },
        { opacity: 0, transform: "scale(1.9)" },
      ],
      { duration: 620, delay: 500, easing: "cubic-bezier(0, 0, 0.2, 1)" },
    );
    // 2. The name.
    play(
      word.current,
      [
        { opacity: 0, transform: "translateY(10px)" },
        { opacity: 1, transform: "translateY(0)" },
      ],
      { duration: 420, delay: 380, easing: EASE },
    );

    // 3. Into the top bar: the tile lands on the logo there, the name and the backdrop go.
    const leave = window.setTimeout(() => {
      const target = document.querySelector<HTMLElement>(".m-screen.is-active .m-brand .logo-mark");
      const from = tile.current?.getBoundingClientRect();
      const to = target?.getBoundingClientRect();
      play(word.current, [{ opacity: 1 }, { opacity: 0, transform: "translateY(-4px)" }], { duration: 200, easing: "ease-in" });
      const fade = play(root.current, [{ backgroundColor: "rgba(48, 46, 43, 1)" }, { backgroundColor: "rgba(48, 46, 43, 0)" }], {
        duration: 380,
        easing: "ease-out",
      });
      if (from && to && to.width > 0) {
        target!.style.visibility = "hidden";
        const dx = to.left + to.width / 2 - (from.left + from.width / 2);
        const dy = to.top + to.height / 2 - (from.top + from.height / 2);
        const fly = play(
          tile.current,
          [{ transform: "translate(0, 0) scale(1)" }, { transform: `translate(${dx}px, ${dy}px) scale(${to.width / from.width})` }],
          { duration: 460, easing: "cubic-bezier(0.5, 0, 0.1, 1)" },
        );
        if (fly)
          fly.onfinish = () => {
            target!.style.visibility = "";
            finish();
          };
        else finish();
      } else {
        // No logo to land on (the first run's setup): the tile grows a little and fades.
        play(tile.current, [{ transform: "scale(1)", opacity: 1 }, { transform: "scale(1.12)", opacity: 0 }], { duration: 300, easing: "ease-in" });
        if (fade) fade.onfinish = finish;
        else finish();
      }
    }, 980);

    return () => {
      cancelAnimationFrame(raf);
      window.clearTimeout(leave);
      anims.forEach((a) => a.cancel());
      document.querySelector<HTMLElement>(".m-brand .logo-mark")?.style.removeProperty("visibility");
    };
  }, []);

  return (
    <div className="m-launch" ref={root} aria-hidden="true">
      <div className="m-launch__tile" ref={tile} style={{ width: LAUNCH_TILE, height: LAUNCH_TILE }}>
        <span className="m-launch__ring" ref={ring} />
        <span className="m-launch__knight" ref={knight}>
          <Piece kind="n" colour="w" />
        </span>
      </div>
      <div className="m-launch__word" ref={word}>
        Knight<span>Review</span>
      </div>
    </div>
  );
}
