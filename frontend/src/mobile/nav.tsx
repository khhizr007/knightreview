// The app's screens as a stack: push a screen, go back. Android's back button and the in-app back
// arrows both call `back()`; a screen can take a back press itself first (review → report, an open
// sheet), with `useBackHandler`.
import { createContext, useContext, useEffect, useRef } from "react";
import type { OnlineGame } from "../lib/onlineGames";

export type Route =
  | { name: "setup" }
  | { name: "home" }
  /** A game's review: the saved one when there is one, unless `fresh` asks for a new run. */
  | { name: "game"; game: OnlineGame; fresh?: boolean }
  | { name: "settings" };

export interface Nav {
  push: (r: Route) => void;
  /** Replaces the whole stack (after setup, the game list is the only screen). */
  reset: (r: Route) => void;
  back: () => void;
  /** Registers a back handler; it returns true when it took the press. */
  addBackHandler: (h: () => boolean) => () => void;
}

export const NavContext = createContext<Nav | null>(null);

export function useNav(): Nav {
  const nav = useContext(NavContext);
  if (!nav) throw new Error("useNav outside MobileApp");
  return nav;
}

/** While `active`, a back press goes to `handler` first; it returns true when it took the press. */
export function useBackHandler(handler: () => boolean, active = true) {
  const nav = useNav();
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    if (!active) return;
    return nav.addBackHandler(() => latest.current());
  }, [nav, active]);
}
