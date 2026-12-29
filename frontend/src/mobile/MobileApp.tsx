// The phone app: setup on first run, then the game list, a game's report and review, and settings.
// Screens stack: the ones under the top stay mounted (hidden), so the game list keeps its place.
import { App as NativeApp } from "@capacitor/app";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ClassificationIconDefs } from "../components/ClassificationIcon";
import { PieceDefs } from "../components/pieces";
import { initHaptics } from "../platform/haptics";
import { isNative } from "../platform/native";
import { initOfflineReviews } from "../platform/offline";
import { loadProfile, type Profile } from "../platform/storage";
import { GameFlow } from "./GameFlow";
import { Home } from "./Home";
import { Launch } from "./Launch";
import { NavContext, type Nav, type Route } from "./nav";
import { Settings } from "./Settings";
import { TopBar } from "./ui";
import { Setup } from "./Setup";
import "./mobile.css";

interface Entry {
  route: Route;
  /** Remounts a screen that is pushed again. */
  id: number;
}

let nextId = 1;
/** The launch plays once per start of the app, not when the app's screens remount. */
let launched = false;

// Reviews run on the phone when it can (before any screen sends a request).
initOfflineReviews();

export function MobileApp() {
  const [launching, setLaunching] = useState(() => !launched);
  useEffect(() => {
    launched = true;
  }, []);
  const [profile, setProfile] = useState<Profile | null>(loadProfile);
  const [stack, setStack] = useState<Entry[]>(() => [{ route: loadProfile() ? { name: "home" } : { name: "setup" }, id: nextId++ }]);
  const [direction, setDirection] = useState<"push" | "pop">("push");
  const handlers = useRef<(() => boolean)[]>([]);
  const stackRef = useRef(stack);
  useEffect(() => {
    stackRef.current = stack;
  });

  useEffect(() => {
    void initHaptics();
  }, []);

  const back = useCallback(() => {
    for (let i = handlers.current.length - 1; i >= 0; i--) {
      if (handlers.current[i]?.()) return;
    }
    if (stackRef.current.length > 1) {
      setDirection("pop");
      setStack((s) => s.slice(0, -1));
    } else if (isNative) void NativeApp.minimizeApp();
  }, []);

  const nav = useMemo<Nav>(
    () => ({
      push: (route) => {
        setDirection("push");
        setStack((s) => [...s, { route, id: nextId++ }]);
      },
      reset: (route) => {
        setDirection("push");
        setProfile(loadProfile());
        setStack([{ route, id: nextId++ }]);
      },
      back,
      addBackHandler: (h) => {
        handlers.current.push(h);
        return () => {
          handlers.current = handlers.current.filter((x) => x !== h);
        };
      },
    }),
    [back],
  );

  // Android's back button and gesture.
  useEffect(() => {
    if (!isNative) return;
    const sub = NativeApp.addListener("backButton", () => back());
    return () => void sub.then((s) => s.remove());
  }, [back]);

  // The website preview (?ui=mobile): the browser's own back goes back a screen too.
  useEffect(() => {
    if (isNative) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !(e.target instanceof HTMLInputElement)) back();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [back]);

  const render = (route: Route, active: boolean) => {
    switch (route.name) {
      case "setup":
        return <Setup />;
      case "home":
        return profile ? <Home profile={profile} active={active} /> : <Setup />;
      case "game":
        return <GameFlow game={route.game} />;
      case "privacy":
        return (
          <div className="m-screen-body">
            <TopBar title="Privacy policy" onBack={back} />
            <iframe title="KnightReview privacy policy" className="m-privacy" src="/privacy.html" />
          </div>
        );
      case "settings":
        return <Settings onProfileChange={() => setProfile(loadProfile())} />;
    }
  };

  return (
    <NavContext.Provider value={nav}>
      <PieceDefs />
      <ClassificationIconDefs />
      <div className={`m-app ${launching ? "m-app--launch" : ""}`}>
        {stack.map((entry, i) => {
          const active = i === stack.length - 1;
          return (
            <div key={entry.id} className={`m-screen ${active ? `is-active m-screen--${direction}` : ""}`} hidden={!active}>
              {render(entry.route, active)}
            </div>
          );
        })}
        {launching && <Launch onDone={() => setLaunching(false)} />}
      </div>
    </NavContext.Provider>
  );
}
