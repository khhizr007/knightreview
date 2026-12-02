import type { ReviewResult } from "../api/generated/ReviewResult";
import type { Side } from "../api/generated/Side";
import { useReviewController } from "../hooks/useReviewController";
import { playerName } from "../lib/coach";
import { fenAt, FILTERS, type MoveFilter } from "../lib/review";
import { inSideline } from "../lib/explore";
import { BoardView } from "./BoardView";
import { CoachActions, LiveLines } from "./Coach";
import { EvalBar } from "./EvalBar";
import { EvalGraph } from "./EvalGraph";
import { Icons } from "./icons";
import { LogoMark } from "./Logo";
import { MoveList } from "./MoveList";
import { PlayerStrip } from "./PlayerStrip";
import { ReportView } from "./ReportView";

interface Props {
  review: ReviewResult;
  /** The review's id on the server (sideline moves are judged against it). */
  reviewId: string;
  /** The move to open the review at (from the URL after a reload); null opens the report. */
  initialPly?: number | null;
  onNewGame: () => void;
}

export function ReviewScreen({ review, reviewId, initialPly = null, onNewGame }: Props) {
  const {
    total,
    mode,
    setMode,
    ply,
    go,
    stepBoard,
    filter,
    setFilter,
    playing,
    setPlaying,
    bottom,
    top,
    flipped,
    setFlipped,
    boardFlipped,
    displayFen,
    toMove,
    material,
    clocks,
    point,
    bar,
    arrows,
    squareStyles,
    badge,
    endMarks,
    checkSquare,
    boardMoves,
    boardPromotion,
    shownMove,
    shownOver,
    board,
    explored,
    path,
    listed,
    choice,
    choices,
    setChoice,
    closeChoice,
    showPath,
    judgedOf,
    playMoves,
    live,
    liveLines,
    engineLines,
    toggleEngineLines,
    soundOn,
    toggleSound,
    showSuggestion,
    setEngineArrow,
    coach: coachView,
  } = useReviewController({ review, reviewId, initialPly });

  const strip = (side: Side) => (
    <PlayerStrip
      side={side}
      name={playerName(review, side)}
      elo={side === "white" ? review.white.elo : review.black.elo}
      material={material[side]}
      toMove={toMove === side}
      clock={clocks?.[side] ?? null}
    />
  );

  const coach = coachView && (
    <>
      {coachView.bubble}
      <CoachActions actions={coachView.actions} />
    </>
  );

  /* ---------------------------------------------------------------- layout */

  return (
    <div className="review">
      <section className="board-col" aria-label="Board">
        {strip(top)}
        <div className="board-row">
          {shownMove || bar ? (
            <EvalBar whiteExpectedPoints={bar?.ep ?? null} evaluation={bar?.eval ?? null} flipped={boardFlipped} />
          ) : (
            point && <EvalBar whiteExpectedPoints={point.white_expected_points} evaluation={point.eval} flipped={boardFlipped} />
          )}
          <BoardView
            fen={displayFen}
            flipped={boardFlipped}
            arrows={arrows}
            squareStyles={squareStyles}
            badge={badge}
            endMarks={endMarks}
            check={checkSquare}
            moves={boardMoves}
            promotion={boardPromotion}
          />
        </div>
        {strip(bottom)}
      </section>

      <aside className="panel" aria-label="Game review">
        <header className="panel__header">
          {/* Flip sits on the board's side of the header, beside Back. */}
          <div className="panel__header-start">
            {mode === "review" && (
              <button type="button" className="icon-btn" onClick={() => setMode("report")} aria-label="Back to report" title="Back to report">
                {Icons.back}
              </button>
            )}
            <button
              type="button"
              className="icon-btn"
              onClick={() => setFlipped((f) => !f)}
              aria-pressed={flipped}
              aria-label="Flip board"
              title="Flip board (F)"
            >
              <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">
                <path fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" d="M7 4v15M3.5 15.5L7 19l3.5-3.5M17 20V5M13.5 8.5L17 5l3.5 3.5" />
              </svg>
            </button>
          </div>
          <h1 className="panel__title">
            <LogoMark size={26} />
            Game Review
          </h1>
          <div className="panel__header-end">
            {/* The live lines of an explored move. */}
            {mode === "review" && shownMove && !shownOver && (
              <button
                type="button"
                className="icon-btn"
                onClick={toggleEngineLines}
                aria-pressed={engineLines}
                aria-label="Engine lines"
                title={engineLines ? "Hide the engine lines" : "Show the engine lines"}
              >
                {Icons.lines}
              </button>
            )}
            {/* Sound is a header icon, so the tools row fits the panel. */}
            <button
              type="button"
              className="icon-btn"
              onClick={toggleSound}
              aria-pressed={!soundOn}
              aria-label="Mute sounds"
              title={soundOn ? "Mute move and review sounds" : "Turn move and review sounds on"}
            >
              {soundOn ? Icons.sound : Icons.muted}
            </button>
          </div>
        </header>

        {mode === "report" ? (
          <ReportView
            review={review}
            current={ply}
            onSelect={go}
            onReviewAt={(p) => {
              go(p);
              setMode("review");
            }}
            onStart={() => {
              setMode("review");
              if (ply === 0 && total > 0) go(1);
            }}
            onNewGame={onNewGame}
          />
        ) : (
          <>
            <div className="review-pane">
              <div className="review-pane__coach" aria-live="polite">
                {coach}
              </div>
              {engineLines && shownMove && !shownOver && (
                <div className="review-pane__details">
                  <LiveLines
                    fen={shownMove.fen}
                    engine={live}
                    onPlay={(line, move) => playMoves(liveLines[line]?.moves.slice(0, move + 1) ?? [])}
                  />
                </div>
              )}
              <MoveList
                plies={review.plies}
                current={ply}
                filter={filter}
                onSelect={go}
                result={review.game.result && review.game.result !== "*" ? review.game.result : null}
                sideline={
                  listed === null
                    ? null
                    : {
                        fromPly: listed,
                        lines: explored[listed] ?? [],
                        branchFen: fenAt(review, listed),
                        shown: inSideline(board) ? path : null,
                        onSelect: (to) => showPath(listed, to),
                        classOf: (moves) => judgedOf(listed, moves)?.judgement.classification ?? null,
                      }
                }
                choice={
                  choice !== null && choices
                    ? {
                        options: choices.map((n) => n.move),
                        index: choice,
                        onHover: setChoice,
                        onPick: (i) => showPath(ply, [...path, i]),
                        onClose: closeChoice,
                      }
                    : null
                }
              />
              <div className="review-pane__graph">
                <EvalGraph
                  points={review.graph}
                  plies={review.plies}
                  current={ply}
                  phaseStarts={review.phase_starts}
                  onSelect={go}
                  height={64}
                />
              </div>
            </div>

            <nav className="nav" aria-label="Move navigation">
              <button type="button" className="nav__btn" onClick={() => go(0)} aria-label="First move" title="First move (↑)">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 5h2.5v14H6zM19 5.5v13L9.5 12z" /></svg>
              </button>
              <button type="button" className="nav__btn" onClick={() => stepBoard(-1)} aria-label="Previous move" title="Previous (←)">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15.5 4.5L8 12l7.5 7.5" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" /></svg>
              </button>
              <button
                type="button"
                className="nav__btn"
                onClick={() => (ply >= total ? (go(0), setPlaying(true)) : setPlaying((p) => !p))}
                aria-label={playing ? "Pause" : "Play"}
                title={playing ? "Pause" : "Play through the game"}
              >
                {playing ? (
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" /></svg>
                ) : (
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7.5 4.5v15L19.5 12z" /></svg>
                )}
              </button>
              <button type="button" className="nav__btn" onClick={() => stepBoard(1)} aria-label="Next move" title="Next (→)">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8.5 4.5L16 12l-7.5 7.5" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" /></svg>
              </button>
              <button type="button" className="nav__btn" onClick={() => go(total)} aria-label="Last move" title="Last move (↓)">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5.5v13l9.5-6.5zM15.5 5H18v14h-2.5z" /></svg>
              </button>
            </nav>

            <div className="panel__tools">
              <label className="tool">
                {/* Named for screen readers only, so the row fits the 360 px panel. */}
                <span className="visually-hidden">Step through</span>
                <select aria-label="Step through" title="Which moves ← → step through" value={filter} onChange={(e) => setFilter(e.target.value as MoveFilter)}>
                  {FILTERS.map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="tool tool--toggle" title="Show the engine's top move from the current position">
                <input
                  type="checkbox"
                  checked={showSuggestion}
                  onChange={(e) => setEngineArrow(e.target.checked)}
                />
                <span className="switch" aria-hidden="true" />
                Engine arrow
              </label>
              <span className="tool__ply" aria-label={`Move ${ply} of ${total}`}>
                {ply}/{total}
              </span>
            </div>
          </>
        )}
      </aside>
    </div>
  );
}
