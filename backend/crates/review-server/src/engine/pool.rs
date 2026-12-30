//! Bounded pool of UCI engines (processes, or engines inside this process) with an analysis
//! cache.

use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use lru::LruCache;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::uci::{EngineLauncher, UciEngine};
use super::{AnalysisRequest, EngineError, Evaluator, PositionAnalysis};
use crate::config::EngineOptions;

pub struct EnginePool {
    launcher: EngineLauncher,
    options: EngineOptions,
    /// Limits concurrently running searches (and therefore engines).
    permits: Arc<Semaphore>,
    idle: Mutex<Vec<UciEngine>>,
    cache: Option<Mutex<LruCache<AnalysisRequest, PositionAnalysis>>>,
    name: Mutex<String>,
}

impl EnginePool {
    /// Starts one engine process to validate the configuration and learn its name.
    pub async fn start(path: PathBuf, options: EngineOptions) -> Result<Self, EngineError> {
        Self::start_with(EngineLauncher::Process(path), options).await
    }

    /// As [`EnginePool::start`], with engines made by `launcher`.
    pub async fn start_with(
        launcher: EngineLauncher,
        options: EngineOptions,
    ) -> Result<Self, EngineError> {
        let first = Self::launch(&launcher, &options).await?;
        let name = first.name().to_owned();
        Ok(Self {
            permits: Arc::new(Semaphore::new(options.pool_size)),
            cache: NonZeroUsize::new(options.cache_entries).map(|n| Mutex::new(LruCache::new(n))),
            idle: Mutex::new(vec![first]),
            name: Mutex::new(name),
            launcher,
            options,
        })
    }

    async fn launch(
        launcher: &EngineLauncher,
        options: &EngineOptions,
    ) -> Result<UciEngine, EngineError> {
        UciEngine::start(
            launcher,
            options.threads,
            options.hash_mb,
            options.handshake_timeout,
        )
        .await
    }

    fn take_idle(&self) -> Option<UciEngine> {
        self.idle.lock().expect("engine pool lock").pop()
    }

    fn put_idle(&self, engine: UciEngine) {
        self.idle.lock().expect("engine pool lock").push(engine);
    }

    /// Engines started and waiting for a search.
    pub fn idle_engines(&self) -> usize {
        self.idle.lock().expect("engine pool lock").len()
    }

    /// Stops the engines that are not searching, to give their memory back; the pool starts
    /// new ones when it needs them. Returns how many were stopped.
    pub async fn release_idle(&self) -> usize {
        let engines: Vec<_> = std::mem::take(&mut *self.idle.lock().expect("engine pool lock"));
        let released = engines.len();
        for engine in engines {
            engine.shutdown().await;
        }
        released
    }

    pub async fn shutdown(&self) {
        self.release_idle().await;
    }
}

#[async_trait]
impl Evaluator for EnginePool {
    async fn analyze(
        &self,
        request: &AnalysisRequest,
        cancel: &CancellationToken,
    ) -> Result<PositionAnalysis, EngineError> {
        if let Some(cache) = &self.cache
            && let Some(hit) = cache.lock().expect("cache lock").get(request)
        {
            return Ok(hit.clone());
        }

        let _permit = tokio::select! {
            () = cancel.cancelled() => return Err(EngineError::Cancelled),
            permit = self.permits.acquire() => permit.map_err(|_| EngineError::Crashed("pool closed".into()))?,
        };

        let mut engine = match self.take_idle() {
            Some(engine) => engine,
            None => {
                let engine = Self::launch(&self.launcher, &self.options).await?;
                *self.name.lock().expect("name lock") = engine.name().to_owned();
                engine
            }
        };

        let result = engine
            .analyze(request, cancel, self.options.search_timeout)
            .await;
        if engine.is_healthy() {
            self.put_idle(engine);
        } else {
            tracing::warn!(error = ?result.as_ref().err(), "discarding unhealthy engine process");
        }

        if let (Ok(analysis), Some(cache)) = (&result, &self.cache) {
            cache
                .lock()
                .expect("cache lock")
                .put(request.clone(), analysis.clone());
        }
        result
    }

    fn name(&self) -> String {
        self.name.lock().expect("name lock").clone()
    }

    fn parallelism(&self) -> usize {
        self.options.pool_size
    }
}
