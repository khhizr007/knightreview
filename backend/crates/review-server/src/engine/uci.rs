//! A single UCI engine: a child process, or an engine inside this process (the phone app links
//! Stockfish in), driven by the same line protocol either way.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use review_core::{Eval, Side, UciScore};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::{Instant, timeout_at};
use tokio_util::sync::CancellationToken;

use super::{AnalysisRequest, EngineError, EngineLine, PositionAnalysis, SearchLimit};

/// How long an engine may take to answer `uci` and `isready`, unless `EngineOptions` says
/// otherwise.
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_GRACE: Duration = Duration::from_secs(3);

/// A line connection to one UCI engine. Both calls must be cancel-safe: a search is abandoned
/// by dropping `next_line` when it is cancelled or times out.
#[async_trait]
pub trait UciLink: Send {
    /// Sends one command (without the line break).
    async fn send_line(&mut self, line: &str) -> std::io::Result<()>;
    /// The next line the engine printed, or `None` once it has gone away.
    async fn next_line(&mut self) -> std::io::Result<Option<String>>;
    /// How the engine ended, once it has (for error messages).
    fn exit_status(&mut self) -> Option<String> {
        None
    }
    /// Waits a moment for the engine to finish after `quit`.
    async fn close(&mut self) {}
}

/// Makes engines that live inside this process.
#[async_trait]
pub trait LinkFactory: Send + Sync {
    async fn open(&self) -> Result<Box<dyn UciLink>, EngineError>;
}

/// How the pool starts its engines.
#[derive(Clone)]
pub enum EngineLauncher {
    /// A UCI executable, one process per engine.
    Process(PathBuf),
    /// Engines made in this process.
    InProcess(Arc<dyn LinkFactory>),
}

impl fmt::Debug for EngineLauncher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Process(path) => f.debug_tuple("Process").field(path).finish(),
            Self::InProcess(_) => f.write_str("InProcess"),
        }
    }
}

impl EngineLauncher {
    /// The engine's name until it tells its own.
    fn default_name(&self) -> String {
        match self {
            Self::Process(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Self::InProcess(_) => "engine".to_owned(),
        }
    }

    async fn open(&self) -> Result<Box<dyn UciLink>, EngineError> {
        match self {
            Self::Process(path) => Ok(Box::new(ProcessLink::spawn(path)?)),
            Self::InProcess(factory) => factory.open().await,
        }
    }
}

/// An engine process and its pipes.
struct ProcessLink {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
}

impl ProcessLink {
    fn spawn(path: &Path) -> Result<Self, EngineError> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| EngineError::Spawn(format!("{}: {e}", path.display())))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| EngineError::Spawn("no stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| EngineError::Spawn("no stdout".into()))?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout).lines(),
        })
    }
}

#[async_trait]
impl UciLink for ProcessLink {
    async fn send_line(&mut self, line: &str) -> std::io::Result<()> {
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.write_all(b"\n").await?;
        self.stdin.flush().await
    }

    async fn next_line(&mut self) -> std::io::Result<Option<String>> {
        self.stdout.next_line().await
    }

    fn exit_status(&mut self) -> Option<String> {
        self.child
            .try_wait()
            .ok()
            .flatten()
            .map(|status| status.to_string())
    }

    async fn close(&mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(1), self.child.wait()).await;
    }
}

pub struct UciEngine {
    link: Box<dyn UciLink>,
    name: String,
    multipv: u8,
    chess960: bool,
    /// False once the engine is in an unknown state; the pool discards it.
    healthy: bool,
}

impl UciEngine {
    /// Starts the executable at `path`.
    pub async fn spawn(path: &Path, threads: u32, hash_mb: u32) -> Result<Self, EngineError> {
        Self::start(
            &EngineLauncher::Process(path.to_owned()),
            threads,
            hash_mb,
            DEFAULT_HANDSHAKE_TIMEOUT,
        )
        .await
    }

    /// Starts an engine and sets its threads and hash. `handshake` bounds each wait for the
    /// engine's `uciok` and `readyok`.
    pub async fn start(
        launcher: &EngineLauncher,
        threads: u32,
        hash_mb: u32,
        handshake: Duration,
    ) -> Result<Self, EngineError> {
        let link = launcher.open().await?;
        let mut engine = Self {
            link,
            name: launcher.default_name(),
            multipv: 1,
            chess960: false,
            healthy: true,
        };
        let deadline = Instant::now() + handshake;
        engine.send("uci").await?;
        loop {
            let line = engine.read_line_until(deadline).await?;
            if let Some(name) = line.strip_prefix("id name ") {
                engine.name = name.trim().to_owned();
            } else if line.trim() == "uciok" {
                break;
            }
        }
        engine
            .send(&format!("setoption name Threads value {threads}"))
            .await?;
        engine
            .send(&format!("setoption name Hash value {hash_mb}"))
            .await?;
        engine.sync(deadline).await?;
        Ok(engine)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_healthy(&self) -> bool {
        self.healthy
    }

    async fn send(&mut self, command: &str) -> Result<(), EngineError> {
        let result = self.link.send_line(command).await;
        result.map_err(|e| {
            self.healthy = false;
            EngineError::Crashed(e.to_string())
        })
    }

    async fn read_line_until(&mut self, deadline: Instant) -> Result<String, EngineError> {
        match timeout_at(deadline, self.link.next_line()).await {
            Ok(Ok(Some(line))) => Ok(line),
            Ok(Ok(None)) => {
                self.healthy = false;
                let status = self.link.exit_status();
                Err(EngineError::Crashed(format!(
                    "stdout closed (exit status {status:?})"
                )))
            }
            Ok(Err(e)) => {
                self.healthy = false;
                Err(EngineError::Crashed(e.to_string()))
            }
            Err(_) => {
                self.healthy = false;
                Err(EngineError::Timeout)
            }
        }
    }

    async fn sync(&mut self, deadline: Instant) -> Result<(), EngineError> {
        self.send("isready").await?;
        while self.read_line_until(deadline).await?.trim() != "readyok" {}
        Ok(())
    }

    /// Searches one position. On cancellation or timeout the search is stopped
    /// and the engine is left ready for reuse when it responds in time.
    pub async fn analyze(
        &mut self,
        request: &AnalysisRequest,
        cancel: &CancellationToken,
        limit: Duration,
    ) -> Result<PositionAnalysis, EngineError> {
        let side_to_move = side_to_move(&request.fen)?;
        let deadline = Instant::now() + limit;
        if request.multipv != self.multipv {
            self.send(&format!(
                "setoption name MultiPV value {}",
                request.multipv.max(1)
            ))
            .await?;
            self.multipv = request.multipv.max(1);
        }
        if request.chess960 != self.chess960 {
            self.send(&format!(
                "setoption name UCI_Chess960 value {}",
                request.chess960
            ))
            .await?;
            self.chess960 = request.chess960;
        }
        // A fresh hash and history for every search: with one thread the result
        // then depends only on the request, not on which process ran it or what
        // it searched before.
        self.send("ucinewgame").await?;
        self.send("setoption name Clear Hash").await?;
        self.sync(deadline).await?;
        self.send(&format!("position fen {}", request.fen)).await?;
        self.send(&go_command(request)).await?;

        let mut lines: BTreeMap<u8, EngineLine> = BTreeMap::new();
        loop {
            let line = tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    self.stop_search().await;
                    return Err(EngineError::Cancelled);
                }
                line = self.read_line_until(deadline) => match line {
                    Ok(line) => line,
                    Err(EngineError::Timeout) => {
                        self.healthy = true; // give the stop below a chance
                        self.stop_search().await;
                        return Err(EngineError::Timeout);
                    }
                    Err(e) => return Err(e),
                },
            };
            if line.starts_with("bestmove") {
                break;
            }
            if let Some(info) = parse_info(&line, side_to_move) {
                lines.insert(info.rank, info);
            }
        }
        if lines.is_empty() {
            return Err(EngineError::Protocol(format!(
                "no principal variation for {}",
                request.fen
            )));
        }
        Ok(PositionAnalysis {
            lines: lines.into_values().collect(),
        })
    }

    /// Sends `stop` and waits for `bestmove`; marks the engine unhealthy if it
    /// does not answer.
    async fn stop_search(&mut self) {
        if self.send("stop").await.is_err() {
            return;
        }
        let deadline = Instant::now() + STOP_GRACE;
        loop {
            match self.read_line_until(deadline).await {
                Ok(line) if line.starts_with("bestmove") => return,
                Ok(_) => continue,
                Err(_) => {
                    self.healthy = false;
                    return;
                }
            }
        }
    }

    pub async fn shutdown(mut self) {
        let _ = self.send("quit").await;
        self.link.close().await;
    }
}

fn go_command(request: &AnalysisRequest) -> String {
    let mut go = match request.limit {
        SearchLimit::Depth { depth } => format!("go depth {}", depth.max(1)),
        SearchLimit::MoveTime { millis } => format!("go movetime {}", millis.max(10)),
        SearchLimit::Nodes { nodes } => format!("go nodes {}", nodes.max(1)),
    };
    if let Some(moves) = request.searchmoves.as_ref().filter(|m| !m.is_empty()) {
        go.push_str(" searchmoves ");
        go.push_str(&moves.join(" "));
    }
    go
}

fn side_to_move(fen: &str) -> Result<Side, EngineError> {
    match fen.split_whitespace().nth(1) {
        Some("w") => Ok(Side::White),
        Some("b") => Ok(Side::Black),
        _ => Err(EngineError::Protocol(format!("invalid FEN {fen:?}"))),
    }
}

/// Parses a final (non-bound) `info` line with a score and a PV.
pub fn parse_info(line: &str, side_to_move: Side) -> Option<EngineLine> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "info" {
        return None;
    }
    let mut depth = None;
    let mut rank = 1u8;
    let mut score = None;
    let mut pv = Vec::new();
    while let Some(token) = tokens.next() {
        match token {
            "depth" => depth = tokens.next()?.parse().ok(),
            "multipv" => rank = tokens.next()?.parse().ok()?,
            "score" => {
                let kind = tokens.next()?;
                let value: i32 = tokens.next()?.parse().ok()?;
                score = Some(match kind {
                    "cp" => UciScore::Cp(value),
                    "mate" => UciScore::Mate(value),
                    _ => return None,
                });
            }
            "lowerbound" | "upperbound" => return None,
            "pv" => {
                pv.extend(tokens.by_ref().map(str::to_owned));
                break;
            }
            // Skip the value of other numeric fields; `string` consumes the rest.
            "string" => return None,
            "seldepth" | "time" | "nodes" | "nps" | "hashfull" | "tbhits" | "cpuload"
            | "currmovenumber" => {
                tokens.next();
            }
            "wdl" => {
                tokens.next();
                tokens.next();
                tokens.next();
            }
            _ => {}
        }
    }
    if pv.is_empty() {
        return None;
    }
    Some(EngineLine {
        rank,
        eval: Eval::from_uci(side_to_move, score?),
        depth: depth?,
        pv,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multipv_info_lines() {
        let line = "info depth 18 seldepth 25 multipv 2 score cp -34 wdl 10 900 90 nodes 123 nps 1000 hashfull 3 tbhits 0 time 50 pv e7e5 g1f3 b8c6";
        let info = parse_info(line, Side::Black).unwrap();
        assert_eq!(info.rank, 2);
        assert_eq!(info.depth, 18);
        assert_eq!(info.eval, Eval::Cp { cp: 34 });
        assert_eq!(info.pv, vec!["e7e5", "g1f3", "b8c6"]);
    }

    #[test]
    fn go_command_with_and_without_searchmoves() {
        let mut request = AnalysisRequest {
            fen: "8/8/8/8/8/8/8/K6k w - - 0 1".to_owned(),
            limit: SearchLimit::Depth { depth: 18 },
            multipv: 1,
            chess960: false,
            searchmoves: None,
        };
        assert_eq!(go_command(&request), "go depth 18");
        request.searchmoves = Some(vec!["a1b1".to_owned(), "a1a2".to_owned()]);
        assert_eq!(go_command(&request), "go depth 18 searchmoves a1b1 a1a2");
        request.limit = SearchLimit::MoveTime { millis: 500 };
        request.searchmoves = Some(Vec::new());
        assert_eq!(go_command(&request), "go movetime 500");
    }

    #[test]
    fn mate_scores_and_bounds() {
        let mate = parse_info(
            "info depth 5 multipv 1 score mate -2 pv e1e2 d8d2",
            Side::White,
        )
        .unwrap();
        assert_eq!(
            mate.eval,
            Eval::Mate {
                winner: Side::Black,
                moves: 2
            }
        );
        assert!(parse_info("info depth 9 score cp 20 lowerbound pv e2e4", Side::White).is_none());
        assert!(parse_info("info string NNUE evaluation enabled", Side::White).is_none());
        assert!(parse_info("info depth 9 currmove e2e4 currmovenumber 1", Side::White).is_none());
    }
}
