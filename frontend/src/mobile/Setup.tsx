// First run: which sites the user plays on, and their usernames, checked as they type.
import { useEffect, useRef, useState } from "react";
import { LogoMark } from "../components/Logo";
import { SITE_NAMES, type Site } from "../lib/onlineGames";
import { haptic } from "../platform/haptics";
import { saveProfile, type Profile } from "../platform/storage";
import { MIcons } from "./icons";
import { useLookup, type Lookup } from "./lookup";
import { useNav } from "./nav";
import { Spinner } from "./ui";

/** One site's username field, with what the lookup found under it. */
export function AccountField({
  site,
  value,
  onChange,
  lookup,
  autoFocus,
}: {
  site: Site;
  value: string;
  onChange: (v: string) => void;
  lookup: Lookup;
  autoFocus?: boolean;
}) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (autoFocus) input.current?.focus();
  }, [autoFocus]);
  return (
    <div className="m-account">
      <input
        ref={input}
        className="m-input"
        type="text"
        inputMode="text"
        autoCapitalize="none"
        autoCorrect="off"
        autoComplete="username"
        spellCheck={false}
        enterKeyHint="done"
        placeholder={`${SITE_NAMES[site]} username`}
        aria-label={`${SITE_NAMES[site]} username`}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
      <div className={`m-account__status m-account__status--${lookup.state}`} aria-live="polite">
        {lookup.state === "checking" && (
          <>
            <Spinner size={16} /> Looking for {value.trim()}…
          </>
        )}
        {lookup.state === "found" && (
          <>
            {lookup.player.avatar ? (
              <img className="m-account__avatar" src={lookup.player.avatar} alt="" />
            ) : (
              <span className="m-account__avatar m-account__avatar--none">{lookup.player.name.charAt(0).toUpperCase()}</span>
            )}
            <span className="m-account__who">
              <strong>{lookup.player.name}</strong>
              {lookup.player.rating && <span>{lookup.player.rating}</span>}
            </span>
            <span className="m-account__ok">{MIcons.check}</span>
          </>
        )}
        {lookup.state === "missing" && <>No {SITE_NAMES[site]} player has this name.</>}
        {lookup.state === "offline" && <>Could not reach {SITE_NAMES[site]}. Check the connection.</>}
      </div>
    </div>
  );
}

const SITES: Site[] = ["chesscom", "lichess"];

export function Setup({ initial, onDone }: { initial?: Profile | null; onDone?: () => void }) {
  const nav = useNav();
  const [picked, setPicked] = useState<Record<Site, boolean>>({
    chesscom: initial ? !!initial.chesscom : true,
    lichess: !!initial?.lichess,
  });
  const [names, setNames] = useState<Record<Site, string>>({ chesscom: initial?.chesscom ?? "", lichess: initial?.lichess ?? "" });
  const [focus, setFocus] = useState<Site | null>(null);
  const chesscom = useLookup("chesscom", names.chesscom, picked.chesscom);
  const lichess = useLookup("lichess", names.lichess, picked.lichess);
  const lookups: Record<Site, Lookup> = { chesscom, lichess };

  const chosen = SITES.filter((s) => picked[s]);
  const ready = chosen.length > 0 && chosen.every((s) => lookups[s].state === "found");

  const finish = () => {
    const found = (s: Site) => {
      const l = lookups[s];
      return picked[s] && l.state === "found" ? l.player.name : null;
    };
    saveProfile({ chesscom: found("chesscom"), lichess: found("lichess") });
    if (onDone) onDone();
    else nav.reset({ name: "home" });
  };

  return (
    <div className={`m-setup ${initial ? "m-setup--edit" : ""}`}>
      {!initial && (
        <div className="m-setup__brand">
          <LogoMark size={64} />
          <h1 className="m-setup__name">
            Knight<span>Review</span>
          </h1>
          <p className="m-setup__lede">Review your games and learn from your mistakes, for free.</p>
        </div>
      )}

      <section className="m-setup__card" aria-labelledby="where">
        <h2 id="where" className="m-setup__q">
          Where do you play?
        </h2>
        <p className="m-setup__hint">As you type, we check the username on the selected site to find public games. No password needed.</p>
        {SITES.map((site) => (
          <div key={site} className={`m-site ${picked[site] ? "is-picked" : ""}`}>
            <button
              type="button"
              className="m-site__head"
              aria-pressed={picked[site]}
              onClick={() => {
                setPicked((p) => ({ ...p, [site]: !p[site] }));
                setFocus(picked[site] ? null : site);
                haptic("selection");
              }}
            >
              <span className={`m-site__logo m-site__logo--${site}`} aria-hidden="true">
                {site === "chesscom" ? "C" : "L"}
              </span>
              <span className="m-site__name">{SITE_NAMES[site]}</span>
              <span className="m-site__tick" aria-hidden="true">
                {picked[site] && MIcons.check}
              </span>
            </button>
            {picked[site] && (
              <AccountField
                site={site}
                value={names[site]}
                onChange={(v) => setNames((n) => ({ ...n, [site]: v }))}
                lookup={lookups[site]}
                autoFocus={focus === site}
              />
            )}
          </div>
        ))}
      </section>

      <div className="m-setup__foot">
        <button type="button" className="m-btn m-btn--primary m-btn--block" disabled={!ready} onClick={finish}>
          {initial ? "Save" : "Show my games"}
        </button>
        <p className="m-setup__legal">
          Reviewing a game sends its moves and player details to KnightReview.
          <button type="button" className="m-privacy-link" onClick={() => nav.push({ name: "privacy" })}>Privacy policy</button>
          Independent of Chess.com and Lichess.
        </p>
      </div>
    </div>
  );
}
