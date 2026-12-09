// Checks a username on its site as the user types (setup and settings).
import { useEffect, useState } from "react";
import type { Site } from "../lib/onlineGames";
import { haptic } from "../platform/haptics";
import { findPlayer, validUsername, type FoundPlayer } from "./players";

export type Lookup = { state: "idle" } | { state: "checking" } | { state: "found"; player: FoundPlayer } | { state: "missing" } | { state: "offline" };

/** Checks a username on its site 450 ms after the last keystroke. */
export function useLookup(site: Site, username: string, active: boolean): Lookup {
  const [lookup, setLookup] = useState<Lookup>({ state: "idle" });
  useEffect(() => {
    const name = username.trim();
    if (!active || !name) {
      setLookup({ state: "idle" });
      return;
    }
    if (!validUsername(name)) {
      setLookup({ state: "missing" });
      return;
    }
    setLookup({ state: "checking" });
    const controller = new AbortController();
    const timer = setTimeout(() => {
      findPlayer(site, name, controller.signal)
        .then((player) => {
          if (controller.signal.aborted) return;
          setLookup(player ? { state: "found", player } : { state: "missing" });
          // Only a find is felt: a name that is not there yet is often still being typed.
          if (player) haptic("success");
        })
        .catch(() => !controller.signal.aborted && setLookup({ state: "offline" }));
    }, 450);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [site, username, active]);
  return lookup;
}
