//! The phone's engine pool, started when the first review needs it and emptied when reviews
//! stop, so the app holds no engine memory while the user only reads reviews.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use review_server::config::EngineOptions;
use review_server::engine::pool::EnginePool;
use review_server::engine::uci::EngineLauncher;
use review_server::engine::{AnalysisRequest, EngineError, Evaluator, PositionAnalysis};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

/// The name Stockfish 18 gives itself (`id name`), shown before the first engine has started.
pub const ENGINE_NAME: &str = "Stockfish 18";

pub struct LazyPool {
    launcher: EngineLauncher,
    options: EngineOptions,
    pool: OnceCell<EnginePool>,
    /// When a search last finished.
    last_search: Mutex<Option<Instant>>,
}

impl LazyPool {
    pub fn new(launcher: EngineLauncher, options: EngineOptions) -> Self {
        Self {
            launcher,
            options,
            pool: OnceCell::new(),
            last_search: Mutex::new(None),
        }
    }

    async fn pool(&self) -> Result<&EnginePool, EngineError> {
        self.pool
            .get_or_try_init(|| EnginePool::start_with(self.launcher.clone(), self.options.clone()))
            .await
    }

    /// Engines started and not searching.
    pub fn idle_engines(&self) -> usize {
        self.pool.get().map_or(0, EnginePool::idle_engines)
    }

    /// Stops the engines that are not searching. Returns how many were stopped.
    pub async fn release_idle(&self) -> usize {
        match self.pool.get() {
            Some(pool) => pool.release_idle().await,
            None => 0,
        }
    }

    /// Stops the idle engines when no search has finished for `after`.
    pub async fn release_if_unused(&self, after: Duration) -> usize {
        let unused = self
            .last_search
            .lock()
            .expect("last search lock")
            .is_some_and(|t| t.elapsed() >= after);
        if unused && self.idle_engines() > 0 {
            self.release_idle().await
        } else {
            0
        }
    }
}

#[async_trait]
impl Evaluator for LazyPool {
    async fn analyze(
        &self,
        request: &AnalysisRequest,
        cancel: &CancellationToken,
    ) -> Result<PositionAnalysis, EngineError> {
        let result = self.pool().await?.analyze(request, cancel).await;
        *self.last_search.lock().expect("last search lock") = Some(Instant::now());
        result
    }

    fn name(&self) -> String {
        self.pool
            .get()
            .map_or_else(|| ENGINE_NAME.to_owned(), Evaluator::name)
    }

    fn parallelism(&self) -> usize {
        self.options.pool_size
    }
}
