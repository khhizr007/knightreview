// One game's review: the saved one when the phone has it, else a fresh run (on the phone, or on the
// server: src/platform/offline.ts) with its progress, then the report and the move-by-move review.
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Backend } from "../api/client";
import type { GameSummary } from "../api/generated/GameSummary";
import type { ReviewResult } from "../api/generated/ReviewResult";
import type { Side } from "../api/generated/Side";
import { BoardView } from "../components/BoardView";
import { CoachBubble } from "../components/Coach";
import { PlayerStrip } from "../components/PlayerStrip";
import { useReviewController } from "../hooks/useReviewController";
import { useReviewJob } from "../hooks/useReviewJob";
import { materialFromFen } from "../lib/material";
import type { OnlineGame } from "../lib/onlineGames";
import { haptic } from "../platform/haptics";
import { keepAwake } from "../platform/offline";
import { gameKey, loadReview, reviewIndex, saveReview } from "../platform/storage";
import { MobileReport } from "./MobileReport";
import { MobileReview } from "./MobileReview";
import { useBackHandler, useNav } from "./nav";
import { EvalStrip } from "./ReviewParts";
import { TopBar } from "./ui";

type Phase =
  | { kind: "opening" }
  | { kind: "running" }
  | { kind: "ready"; result: ReviewResult; id: string }
  | { kind: "error"; message: string };

const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

export function GameFlow({ game }: { game: OnlineGame }) {
  const nav = useNav();
  const key = gameKey(game);
  const [phase, setPhase] = useState<Phase>({ kind: "opening" });
  const [summary, setSummary] = useState<GameSummary | null>(null);
  const job = useReviewJob();
  const { start, reset, cancel } = job;

  /** Runs the review: on the phone when it can (Settings), or where `on` says. */
  const run = useCallback(
    (on?: Backend) => {
      reset();
      setPhase({ kind: "running" });
      api
        .parseGames(game.pgn)
        .then((p) => setSummary(p.games[0]?.game ?? null))
        .catch(() => {});
      void start({ pgn: game.pgn, game_index: 0, strength: "standard", ...(game.userSide ? { player_side: game.userSide } : {}) }, on);
    },
    [game, start, reset],
  );

  // Open the saved review, or run one.
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current) return;
    opened.current = true;
    const saved = reviewIndex()[key];
    if (!saved) return run();
    void loadReview(key).then((result) => (result ? setPhase({ kind: "ready", result, id: saved.id }) : run()));
  }, [key, run]);

  // The run's outcome.
  const view = job.view;
  useEffect(() => {
    if (phase.kind !== "running") return;
    if (view.kind === "done") {
      void saveReview(key, view.id, game.userSide, view.result);
      setPhase({ kind: "ready", result: view.result, id: view.id });
      haptic("results");
    } else if (view.kind === "error") {
      setPhase({ kind: "error", message: view.message });
      haptic("error");
    } else if (view.kind === "cancelled") nav.back();
  }, [view, phase.kind, key, game.userSide, nav]);

  // Leaving while the engine works stops the run, so the engine is free for the next one.
  const running = phase.kind === "running";
  useBackHandler(() => {
    if (view.kind === "running" || view.kind === "submitting") void cancel();
    return false;
  }, running);

  // A review on the phone needs the phone awake: the screen stays on until it is done.
  const onPhone = job.backend === "phone";
  useEffect(() => {
    if (!running || !onPhone) return;
    keepAwake(true);
    return () => keepAwake(false);
  }, [running, onPhone]);

  if (phase.kind === "ready") {
    return <ReviewRoot key={phase.id} result={phase.result} id={phase.id} />;
  }

  const progress = view.kind === "running" && view.status.state !== "queued" ? view.status.progress : null;
  return (
    <ReviewProgress
      summary={summary}
      game={game}
      error={phase.kind === "error" ? phase.message : null}
      queued={view.kind === "running" && view.status.state === "queued"}
      progress={progress}
      finishing={view.kind === "loading"}
      onPhone={onPhone}
      onBack={() => nav.back()}
      onRetry={() => run()}
      onServer={onPhone && phase.kind === "error" ? () => run("server") : null}
    />
  );
}

/** The report and the review share one controller, so going back to the report keeps the move. */
function ReviewRoot({ result, id }: { result: ReviewResult; id: string }) {
  const nav = useNav();
  const c = useReviewController({ review: result, reviewId: id, initialPly: null, syncUrl: false });
  const { mode, setMode, ply, total, go } = c;
  useBackHandler(() => {
    if (mode !== "review") return false;
    setMode("report");
    return true;
  });
  if (mode === "report") {
    return (
      <MobileReport
        c={c}
        onBack={() => nav.back()}
        onStart={() => {
          setMode("review");
          if (ply === 0 && total > 0) go(1);
        }}
        onReviewAt={(p) => {
          go(p);
          setMode("review");
        }}
      />
    );
  }
  return <MobileReview c={c} onBack={() => setMode("report")} />;
}

/**
 * While the server reviews the game: the board replays the game as positions are checked, under
 * the players, with the coach saying how far it is.
 */
function ReviewProgress({
  summary,
  game,
  error,
  queued,
  progress,
  finishing,
  onPhone,
  onBack,
  onRetry,
  onServer,
}: {
  summary: GameSummary | null;
  game: OnlineGame;
  error: string | null;
  queued: boolean;
  progress: { done: number; total: number } | null;
  finishing: boolean;
  /** The review runs on the phone, not the server. */
  onPhone: boolean;
  onBack: () => void;
  onRetry: () => void;
  /** Runs the review on the server instead (offered when it failed on the phone). */
  onServer: (() => void) | null;
}) {
  const share = finishing ? 1 : progress ? Math.min(1, progress.done / Math.max(1, progress.total)) : 0;
  const moves = summary?.moves ?? [];
  const shownPly = Math.round(share * moves.length);
  const fen = shownPly > 0 ? (moves[shownPly - 1]?.fen ?? START_FEN) : (summary?.start_fen ?? START_FEN);
  const last = shownPly > 0 ? moves[shownPly - 1] : undefined;
  const material = materialFromFen(fen);
  const toMove: Side = fen.split(" ")[1] === "b" ? "black" : "white";
  const bottom: Side = game.userSide ?? "white";
  const top: Side = bottom === "white" ? "black" : "white";
  const strip = (side: Side) => (
    <PlayerStrip
      side={side}
      name={(side === "white" ? game.white.name : game.black.name) || (side === "white" ? "White" : "Black")}
      elo={(side === "white" ? game.white.rating : game.black.rating) ?? null}
      material={material[side]}
      toMove={toMove === side}
    />
  );

  // A light tick each tenth of the way, as the reference app's "analyzing" haptic.
  const tenth = Math.floor(share * 10);
  const lastTenth = useRef(tenth);
  useEffect(() => {
    if (tenth > lastTenth.current && tenth < 10) haptic("analyzing");
    lastTenth.current = tenth;
  }, [tenth]);

  const pct = Math.round(share * 100);
  const lastSquares = last && last.uci.length >= 4 ? { from: last.uci.slice(0, 2), to: last.uci.slice(2, 4) } : null;
  return (
    <div className="m-screen-body m-review m-review--loading">
      <TopBar title="Game Review" onBack={onBack} />
      <section className="m-review__board" aria-label="Board">
        {strip(top)}
        <EvalStrip whiteExpectedPoints={null} evaluation={null} />
        <div className="m-boardbox">
          <BoardView
            motion="mobile"
            fen={fen}
            flipped={bottom === "black"}
            arrows={[]}
            squareStyles={
              lastSquares
                ? { [lastSquares.from]: { background: "rgba(255, 255, 255, 0.16)" }, [lastSquares.to]: { background: "rgba(255, 255, 255, 0.22)" } }
                : {}
            }
          />
        </div>
        {strip(bottom)}
      </section>
      <section className="m-review__coach" aria-live="polite">
        <CoachBubble mood={error ? "concerned" : "neutral"}>
          <div className="coach__head">
            <h2 className="coach__title">{error ? "The review could not finish" : finishing ? "Putting the review together…" : "Reviewing your game…"}</h2>
          </div>
          <div className="coach__body">
            {error ? (
              <p>{error}</p>
            ) : queued ? (
              <p>Waiting for a free engine. It starts in a moment.</p>
            ) : progress ? (
              <p>
                Checked {progress.done} of {progress.total} positions.
              </p>
            ) : (
              <p>{onPhone ? "Starting the engine on your phone." : "Sending the game to the engine."}</p>
            )}
          </div>
          {!error && (
            <div className="m-progress" role="progressbar" aria-label="Review progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}>
              <span className="m-progress__fill" style={{ width: `${pct}%` }} />
            </div>
          )}
        </CoachBubble>
      </section>
      <footer className="m-review__dock m-review__dock--plain">
        {error ? (
          <>
            <button type="button" className="m-btn m-btn--primary m-btn--block m-btn--big" onClick={onRetry}>
              Try again
            </button>
            {onServer && (
              <button type="button" className="m-btn m-btn--quiet m-btn--block" onClick={onServer}>
                Review on our server instead
              </button>
            )}
          </>
        ) : (
          <button type="button" className="m-btn m-btn--quiet m-btn--block" onClick={onBack}>
            Cancel
          </button>
        )}
      </footer>
    </div>
  );
}
