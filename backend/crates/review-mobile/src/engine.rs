//! The engines of the phone's pool: Stockfish inside the app (embedded-stockfish), behind the same
//! UCI link as the server's engine processes, so the pool, the searches and the review are the
//! server's own code.

use std::io;

use async_trait::async_trait;
use embedded_stockfish::Engine;
use review_server::engine::EngineError;
use review_server::engine::uci::{LinkFactory, UciLink};
use tokio::sync::mpsc;

/// Makes Stockfish engines with the networks in `big` and `small` (checked, and handed to
/// Stockfish, before the first one).
pub struct EmbeddedFactory {
    big: &'static [u8],
    small: &'static [u8],
}

impl EmbeddedFactory {
    pub fn new(big: &'static [u8], small: &'static [u8]) -> Self {
        Self { big, small }
    }
}

#[async_trait]
impl LinkFactory for EmbeddedFactory {
    async fn open(&self) -> Result<Box<dyn UciLink>, EngineError> {
        let (big, small) = (self.big, self.small);
        let (tx, rx) = mpsc::unbounded_channel();
        // Checking the networks (once) and loading them into the new engine take a moment.
        let engine = tokio::task::spawn_blocking(move || {
            embedded_stockfish::install_networks(big, small)
                .map_err(|e| EngineError::Spawn(e.to_string()))?;
            Engine::new(Box::new(move |line: &str| {
                // The receiver is gone only once the link is: nothing is waiting for the line.
                let _ = tx.send(line.to_owned());
            }))
            .map_err(|e| EngineError::Spawn(e.to_string()))
        })
        .await
        .map_err(|e| EngineError::Spawn(e.to_string()))??;
        Ok(Box::new(EmbeddedLink {
            engine: Some(engine),
            lines: rx,
        }))
    }
}

/// One engine: commands go straight to it, its lines come back through the channel.
struct EmbeddedLink {
    engine: Option<Engine>,
    lines: mpsc::UnboundedReceiver<String>,
}

/// Commands that wait for Stockfish to clear or resize its hash, which takes some milliseconds.
fn may_block(line: &str) -> bool {
    line.starts_with("ucinewgame") || line.starts_with("setoption")
}

#[async_trait]
impl UciLink for EmbeddedLink {
    async fn send_line(&mut self, line: &str) -> io::Result<()> {
        let Some(engine) = self.engine.as_mut() else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        if may_block(line) {
            tokio::task::block_in_place(|| engine.command(line));
        } else {
            engine.command(line);
        }
        Ok(())
    }

    async fn next_line(&mut self) -> io::Result<Option<String>> {
        Ok(self.lines.recv().await)
    }

    async fn close(&mut self) {
        if let Some(engine) = self.engine.take() {
            // Freeing waits for the search thread to end.
            let _ = tokio::task::spawn_blocking(move || drop(engine)).await;
        }
    }
}
