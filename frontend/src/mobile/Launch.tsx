import { useLayoutEffect, useRef } from "react";
import { Piece } from "../components/pieces";

// One SVG from first paint to the header. Android supplies only the matching charcoal backdrop.
export function Launch({ onDone }: { onDone: () => void }) {
  const root = useRef<HTMLDivElement>(null);
  const tile = useRef<HTMLDivElement>(null);
  const done = useRef(onDone);
  useLayoutEffect(() => {
    done.current = onDone;
  });

  useLayoutEffect(() => {
    const overlay = root.current!;
    const mark = tile.current!;
    if (!mark.animate || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) {
      done.current();
      return;
    }

    // Measure after the screen entrance settles. The destination is larger on first-run setup.
    let target: HTMLElement | null = null;
    let flight: Animation | undefined;
    const depart = () => {
      target = document.querySelector<HTMLElement>(".m-screen.is-active :is(.m-brand, .m-setup__brand) .logo-mark");
      const from = mark.getBoundingClientRect();
      const to = target?.getBoundingClientRect();
      overlay.classList.add("is-leaving");
      if (!target || !to?.width || !from.width) {
        flight = mark.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 240, fill: "forwards" });
      } else {
        const dx = to.left + (to.width - from.width) / 2 - from.left;
        const dy = to.top + (to.height - from.height) / 2 - from.top;
        target.style.visibility = "hidden";
        flight = mark.animate(
          [{ transform: "none" }, { transform: "translate(" + dx + "px," + dy + "px) scale(" + to.width / from.width + ")" }],
          { duration: 330, easing: "cubic-bezier(.45,0,.16,1)", fill: "forwards" },
        );
      }
      flight.onfinish = () => done.current();
    };
    const timer = window.setTimeout(depart, 600);
    return () => {
      window.clearTimeout(timer);
      flight?.cancel();
      target?.style.removeProperty("visibility");
    };
  }, []);

  return (
    <div className="m-launch" ref={root} aria-hidden="true">
      <div className="m-launch__tile" ref={tile}>
        <span className="m-launch__ring" />
        <span className="m-launch__knight">
          <Piece kind="n" colour="w" />
        </span>
      </div>
      <div className="m-launch__word">
        Knight<span>Review</span>
      </div>
    </div>
  );
}
