// The game list: the user's latest games from their sites, newest first, grouped by day. Tapping a
// game opens it in place, with its final position and what to do with it (review it, open it on
// its site), as the website's game list does.
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { MiniBoard } from "../components/MiniBoard";
import { LogoMark } from "../components/Logo";
import { formatAccuracy } from "../lib/format";
import { OnlineGamesError, SITE_NAMES, fetchRecentGames, outcomeFor, type OnlineGame } from "../lib/onlineGames";
import { haptic } from "../platform/haptics";
import { gameKey, loadGames, profileSites, reviewIndex, saveGames, type Profile, type ReviewSummary } from "../platform/storage";
import { agoText, dayLabel, endingText, finalFen, openingName, plyCount, speedLabel } from "./games";
import { MIcons } from "./icons";
import { useNav } from "./nav";
import { IconButton, Spinner } from "./ui";

/** Games loaded per site. */
const PER_SITE = 30;
const OUTCOME = { won: "W", lost: "L", drawn: "D" } as const;

/** The user's accuracy in a saved review, from the side they played. */
function yourAccuracy(s: ReviewSummary, game: OnlineGame): number | null {
  const side = s.side ?? game.userSide;
  return side ? s.accuracy[side] : null;
}

/** Accuracy colour band, as the report's phase grades. */
function accuracyBand(acc: number): string {
  if (acc >= 90) return "best";
  if (acc >= 80) return "excellent";
  if (acc >= 70) return "good";
  if (acc >= 60) return "inaccuracy";
  if (acc >= 50) return "mistake";
  return "blunder";
}

export function Home({ profile, active }: { profile: Profile; active: boolean }) {
  const nav = useNav();
  const [games, setGames] = useState<OnlineGame[]>(() => loadGames(profile)?.games ?? []);
  const [loading, setLoading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [filter, setFilter] = useState("all");
  const [open, setOpen] = useState<string | null>(null);
  const [index, setIndex] = useState(reviewIndex);
  const request = useRef<AbortController | null>(null);

  const refresh = useCallback(async () => {
    request.current?.abort();
    const controller = new AbortController();
    request.current = controller;
    setLoading(true);
    const results = await Promise.allSettled(
      profileSites(profile).map(({ site, username }) => fetchRecentGames(site, username, { max: PER_SITE, signal: controller.signal })),
    );
    if (controller.signal.aborted) return;
    const fetched = results.flatMap((r) => (r.status === "fulfilled" ? r.value : []));
    const failed = results.find((r): r is PromiseRejectedResult => r.status === "rejected");
    if (fetched.length > 0 || !failed) {
      fetched.sort((a, b) => b.endedAt - a.endedAt);
      setGames(fetched);
      saveGames(profile, fetched);
    }
    setProblem(failed ? (failed.reason instanceof OnlineGamesError ? failed.reason.message : "Could not load your games.") : null);
    setLoading(false);
  }, [profile]);

  useEffect(() => {
    void refresh();
    return () => request.current?.abort();
  }, [refresh]);

  // Back on this screen after a review: show its accuracy in the list.
  useEffect(() => {
    if (active) setIndex(reviewIndex());
  }, [active]);

  const speeds = useMemo(() => [...new Set(games.map((g) => g.speed).filter(Boolean))], [games]);
  const shown = filter === "all" ? games : games.filter((g) => g.speed === filter);

  const pull = usePullToRefresh(() => void refresh(), loading);
  const sites = profileSites(profile);

  return (
    <div className="m-screen-body m-home">
      <header className="m-topbar m-topbar--home">
        <span className="m-brand">
          <LogoMark size={30} />
          <span className="m-brand__word">
            Knight<span>Review</span>
          </span>
        </span>
        <div className="m-topbar__end">
          <IconButton label="Settings" onClick={() => nav.push({ name: "settings" })}>
            {MIcons.settings}
          </IconButton>
        </div>
      </header>

      <div className="m-home__scroll" ref={pull.ref}>
        <div className="m-pull" style={{ height: pull.offset }} aria-hidden={pull.offset === 0}>
          <span className={`m-pull__icon ${pull.armed ? "is-armed" : ""}`} style={{ opacity: Math.min(1, pull.offset / 48) }}>
            {loading ? <Spinner size={22} /> : MIcons.refresh}
          </span>
        </div>

        <div className="m-home__intro">
          <h1 className="m-home__title">Your games</h1>
          <p className="m-home__who">
            {sites.map((s, i) => (
              <Fragment key={s.site}>
                {i > 0 && <span className="m-dot" />}
                {SITE_NAMES[s.site]} · <strong>{s.username}</strong>
              </Fragment>
            ))}
            {loading && games.length > 0 && <Spinner size={14} />}
          </p>
        </div>

        {speeds.length > 1 && (
          <div className="m-chips" role="tablist" aria-label="Time control">
            {["all", ...speeds].map((s) => (
              <button key={s} type="button" role="tab" aria-selected={filter === s} className="m-chip" onClick={() => setFilter(s)}>
                {s === "all" ? "All" : speedLabel(s)}
              </button>
            ))}
          </div>
        )}

        {problem && (
          <div className="m-notice" role="status">
            {problem}
            <button type="button" className="m-notice__btn" onClick={() => void refresh()}>
              Try again
            </button>
          </div>
        )}

        {games.length === 0 && loading && (
          <div className="m-empty">
            <Spinner size={28} />
            <p>Loading your games…</p>
          </div>
        )}
        {games.length === 0 && !loading && !problem && (
          <div className="m-empty">
            <p className="m-empty__title">No games yet</p>
            <p>Finish a game on {sites.map((s) => SITE_NAMES[s.site]).join(" or ")}, then pull down to refresh.</p>
          </div>
        )}

        <GameList
          games={shown}
          index={index}
          open={open}
          onToggle={(key) => {
            haptic("selection");
            setOpen((o) => (o === key ? null : key));
          }}
          onReview={(game, fresh) => nav.push({ name: "game", game, fresh })}
          username={(g) => sites.find((s) => s.site === g.site)?.username ?? null}
        />
      </div>
    </div>
  );
}

function GameList({
  games,
  index,
  open,
  onToggle,
  onReview,
  username,
}: {
  games: OnlineGame[];
  index: Record<string, ReviewSummary>;
  open: string | null;
  onToggle: (key: string) => void;
  onReview: (game: OnlineGame, fresh: boolean) => void;
  username: (g: OnlineGame) => string | null;
}) {
  const groups: { label: string; games: OnlineGame[] }[] = [];
  for (const g of games) {
    const label = dayLabel(g.endedAt);
    const last = groups.at(-1);
    if (last?.label === label) last.games.push(g);
    else groups.push({ label, games: [g] });
  }
  return (
    <>
      {groups.map((group) => (
        <section key={group.label} className="m-day" aria-label={group.label}>
          <h2 className="m-day__label">{group.label}</h2>
          <ul className="m-games">
            {group.games.map((g) => {
              const key = gameKey(g);
              return (
                <GameRow
                  key={key}
                  game={g}
                  summary={index[key] ?? null}
                  open={open === key}
                  onToggle={() => onToggle(key)}
                  onReview={(fresh) => onReview(g, fresh)}
                  username={username(g)}
                />
              );
            })}
          </ul>
        </section>
      ))}
    </>
  );
}

function GameRow({
  game,
  summary,
  open,
  onToggle,
  onReview,
  username,
}: {
  game: OnlineGame;
  summary: ReviewSummary | null;
  open: boolean;
  onToggle: () => void;
  onReview: (fresh: boolean) => void;
  username: string | null;
}) {
  const outcome = outcomeFor(game);
  const opponent = game.userSide === "black" ? game.white : game.black;
  const moves = useMemo(() => Math.ceil(plyCount(game.pgn) / 2), [game.pgn]);
  const acc = summary ? yourAccuracy(summary, game) : null;
  const meta = [game.chess960 ? "Chess960" : null, speedLabel(game.speed), game.timeControl, moves ? `${moves} moves` : null, agoText(game.endedAt)]
    .filter(Boolean)
    .join(" · ");
  return (
    <li className={`m-game ${open ? "is-open" : ""}`}>
      <button type="button" className="m-game__row" aria-expanded={open} onClick={onToggle}>
        <span className={`m-result m-result--${outcome ?? "none"}`} aria-label={outcome ?? "No result"}>
          {outcome ? OUTCOME[outcome] : "–"}
        </span>
        <span className="m-game__main">
          <span className="m-game__opp">
            <span className="m-game__vs">vs</span> {opponent.name}
            {opponent.rating !== null && <span className="m-game__elo">{opponent.rating}</span>}
          </span>
          <span className="m-game__meta">{meta}</span>
        </span>
        {acc !== null ? (
          <span className={`m-acc m-acc--${accuracyBand(acc)}`} title="Your accuracy">
            {formatAccuracy(acc)}
          </span>
        ) : (
          <span className="m-game__chev" aria-hidden="true">
            {MIcons.chevronDown}
          </span>
        )}
      </button>
      <div className="m-game__more" aria-hidden={!open}>
        <div className="m-game__more-inner">{open && <GameDetails game={game} summary={summary} onReview={onReview} username={username} />}</div>
      </div>
    </li>
  );
}

function GameDetails({
  game,
  summary,
  onReview,
  username,
}: {
  game: OnlineGame;
  summary: ReviewSummary | null;
  onReview: (fresh: boolean) => void;
  username: string | null;
}) {
  const fen = useMemo(() => finalFen(game.pgn), [game.pgn]);
  const opening = openingName(game.pgn);
  const ending = endingText(game, username);
  const played = new Date(game.endedAt).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  const side = game.userSide ? `You played ${game.userSide === "white" ? "White" : "Black"}` : null;
  const you = summary ? yourAccuracy(summary, game) : null;
  const them = summary && game.userSide ? summary.accuracy[game.userSide === "white" ? "black" : "white"] : null;
  return (
    <div className="m-details">
      <div className="m-details__top">
        {fen && (
          <div className="m-details__board">
            <MiniBoard fen={fen} flipped={game.userSide === "black"} label="Final position" />
          </div>
        )}
        <div className="m-details__facts">
          {ending && <p className="m-details__ending">{ending}</p>}
          {opening && <p className="m-details__opening">{opening}</p>}
          <p className="m-details__when">{[side, game.rated ? "Rated" : "Casual", played].filter(Boolean).join(" · ")}</p>
          {you !== null && (
            <p className="m-details__acc">
              Accuracy <strong>{formatAccuracy(you)}</strong>
              {them !== null && <span> vs {formatAccuracy(them)}</span>}
            </p>
          )}
          <a className="m-details__link" href={game.url} target="_blank" rel="noopener noreferrer">
            View on {SITE_NAMES[game.site]}
            {MIcons.external}
          </a>
        </div>
      </div>
      <div className="m-details__actions">
        {summary ? (
          <>
            <button type="button" className="m-btn m-btn--primary" onClick={() => onReview(false)}>
              Open review
            </button>
            <button type="button" className="m-btn m-btn--quiet" onClick={() => onReview(true)}>
              Review again
            </button>
          </>
        ) : (
          <button type="button" className="m-btn m-btn--primary" onClick={() => onReview(false)}>
            Review game
          </button>
        )}
      </div>
    </div>
  );
}

/**
 * Pull the list down from its top to refresh: the indicator follows the finger with resistance,
 * ticks once when the pull is far enough, and refreshes on release.
 */
function usePullToRefresh(onRefresh: () => void, busy: boolean) {
  const ref = useRef<HTMLDivElement>(null);
  const [offset, setOffset] = useState(0);
  const [armed, setArmed] = useState(false);
  const latest = useRef({ onRefresh, busy });
  useEffect(() => {
    latest.current = { onRefresh, busy };
  });
  useEffect(() => {
    if (!busy) setOffset(0);
  }, [busy]);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const THRESHOLD = 64;
    let startY: number | null = null;
    let current = 0;
    let wasArmed = false;
    const onStart = (e: TouchEvent) => {
      startY = el.scrollTop <= 0 && !latest.current.busy ? (e.touches[0]?.clientY ?? null) : null;
    };
    const onMove = (e: TouchEvent) => {
      if (startY === null) return;
      const dy = (e.touches[0]?.clientY ?? startY) - startY;
      current = dy > 0 ? Math.min(96, dy * 0.45) : 0;
      setOffset(current);
      const isArmed = current >= THRESHOLD;
      if (isArmed !== wasArmed) {
        wasArmed = isArmed;
        setArmed(isArmed);
        if (isArmed) haptic("selection");
      }
    };
    const onEnd = () => {
      if (startY === null) return;
      startY = null;
      if (wasArmed) {
        setOffset(48);
        latest.current.onRefresh();
      } else setOffset(0);
      wasArmed = false;
      setArmed(false);
    };
    el.addEventListener("touchstart", onStart, { passive: true });
    el.addEventListener("touchmove", onMove, { passive: true });
    el.addEventListener("touchend", onEnd);
    el.addEventListener("touchcancel", onEnd);
    return () => {
      el.removeEventListener("touchstart", onStart);
      el.removeEventListener("touchmove", onMove);
      el.removeEventListener("touchend", onEnd);
      el.removeEventListener("touchcancel", onEnd);
    };
  }, []);
  return { ref, offset, armed };
}
