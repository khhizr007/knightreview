// Settings: the accounts, sound and haptics, the review defaults, and what the app keeps.
import { useState } from "react";
import { SITE_NAMES } from "../lib/onlineGames";
import { haptic, hapticSupport, hapticsEnabled, setHapticsEnabled } from "../platform/haptics";
import { loadProfile, profileSites } from "../platform/storage";
import { MIcons } from "./icons";
import { useBackHandler, useNav } from "./nav";
import { Setup } from "./Setup";
import { SwitchRow, TopBar } from "./ui";

/** The review screen's own switches (useReviewController reads them when a review opens). */
function flag(key: string, fallback: boolean): boolean {
  try {
    const v = localStorage.getItem(key);
    return v == null ? fallback : v === "1";
  } catch {
    return fallback;
  }
}

function setFlag(key: string, on: boolean) {
  try {
    localStorage.setItem(key, on ? "1" : "0");
  } catch {
    // Not kept.
  }
}

export function Settings({ onProfileChange }: { onProfileChange: () => void }) {
  const nav = useNav();
  const [editing, setEditing] = useState(false);
  const [sound, setSound] = useState(() => flag("review.sound", true));
  const [arrow, setArrow] = useState(() => flag("review.engineArrow", true));
  const [haptics, setHaptics] = useState(hapticsEnabled);
  const profile = loadProfile();
  useBackHandler(() => {
    setEditing(false);
    return true;
  }, editing);

  if (editing) {
    return (
      <div className="m-screen-body m-settings">
        <TopBar title="Your accounts" onBack={() => setEditing(false)} />
        <div className="m-settings__scroll">
          <Setup
            initial={profile}
            onDone={() => {
              setEditing(false);
              onProfileChange();
            }}
          />
        </div>
      </div>
    );
  }

  return (
    <div className="m-screen-body m-settings">
      <TopBar title="Settings" onBack={() => nav.back()} />
      <div className="m-settings__scroll">
        <h2 className="m-section">Accounts</h2>
        <div className="m-card m-list">
          {profile &&
            profileSites(profile).map((s) => (
              <div key={s.site} className="m-row">
                <span className="m-row__text">
                  <span className="m-row__label">{SITE_NAMES[s.site]}</span>
                  <span className="m-row__hint">{s.username}</span>
                </span>
              </div>
            ))}
          <button type="button" className="m-row m-row--button" onClick={() => setEditing(true)}>
            <span className="m-row__label">Change accounts</span>
            <span className="m-row__chev">{MIcons.next}</span>
          </button>
        </div>

        <h2 className="m-section">Feedback</h2>
        <div className="m-card m-list">
          <SwitchRow
            label="Sounds"
            hint="Moves, captures and the review's cues"
            checked={sound}
            onChange={(on) => {
              setSound(on);
              setFlag("review.sound", on);
            }}
          />
          {hapticSupport() !== "none" ? (
            <SwitchRow
              label="Haptics"
              hint={hapticSupport() === "rich" ? "Feel each move, and the big moments" : "Short taps for the main moments"}
              checked={haptics}
              onChange={(on) => {
                setHapticsEnabled(on);
                setHaptics(on);
                if (on) haptic("success");
              }}
            />
          ) : (
            <div className="m-row">
              <span className="m-row__text">
                <span className="m-row__label">Haptics</span>
                <span className="m-row__hint">Not available on this device</span>
              </span>
            </div>
          )}
        </div>

        <h2 className="m-section">Review</h2>
        <div className="m-card m-list">
          <SwitchRow
            label="Engine arrow"
            hint="Show the engine's best move from the position on the board"
            checked={arrow}
            onChange={(on) => {
              setArrow(on);
              setFlag("review.engineArrow", on);
            }}
          />
        </div>

        <h2 className="m-section">About</h2>
        <div className="m-card m-about">
          <p>
            KnightReview is free and open source. Your usernames and finished reviews stay on this phone. A game is sent to the
            KnightReview server only to be reviewed, and the server deletes the review after a day.
          </p>
          <p>Not affiliated with Chess.com or Lichess.</p>
          <a className="m-btn m-btn--quiet m-btn--icon-end" href="https://github.com/khhizr007/knightreview" target="_blank" rel="noopener noreferrer">
            Source code
            {MIcons.external}
          </a>
        </div>
      </div>
    </div>
  );
}
