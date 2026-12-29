//! The review server inside the app: the server's own API router, with its job store, review
//! store and rules, answering requests in-process (no socket, no port) with an engine pool of
//! Stockfish built into the app.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, header};
use http_body_util::BodyExt;
use review_server::api::{self, AppState};
use review_server::config::EngineOptions;
use review_server::engine::Evaluator;
use review_server::engine::uci::EngineLauncher;
use review_server::jobs::JobStore;
use review_server::store::ReviewStore;
use serde::Serialize;
use tokio::runtime::Runtime;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use crate::data;
use crate::engine::EmbeddedFactory;
use crate::pool::LazyPool;

/// A finished review is kept this long, as on the server: long enough to open it right after
/// the run and to judge explored moves against it; the app keeps its own copy for good.
const STORE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
/// Finished reviews kept on disk; the app shows one at a time.
const MAX_STORED_REVIEWS: usize = 20;
/// Engines are stopped this long after the last search, to give their memory back.
const IDLE_RELEASE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct MobileConfig {
    /// Where finished reviews are kept (the app's cache directory).
    pub store_dir: PathBuf,
    /// Engines that search at the same time.
    pub engines: usize,
    /// The networks' bytes, which must stay valid for the life of the process.
    pub big_network: &'static [u8],
    pub small_network: &'static [u8],
}

/// The engine settings of a review. Threads, hash and the per-search reset (`UciEngine::analyze`)
/// are the server's: they decide every search's result. The timeouts are long because the phone
/// may pause the app mid-search, and the clock goes on while it is paused.
pub fn engine_options(engines: usize) -> EngineOptions {
    EngineOptions {
        pool_size: engines.max(1),
        threads: 1,
        hash_mb: 64,
        search_timeout: Duration::from_secs(30 * 60),
        handshake_timeout: Duration::from_secs(30 * 60),
        cache_entries: 2_000,
    }
}

/// A response: the HTTP status and body the server would send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

#[derive(Serialize)]
pub struct Info {
    pub engine: String,
    /// The Stockfish build this CPU runs ("armv8-dotprod").
    pub variant: &'static str,
    pub engines: usize,
    /// Engines started and waiting; they hold memory until released.
    pub idle_engines: usize,
}

pub struct Service {
    runtime: Runtime,
    router: Router,
    pool: Arc<LazyPool>,
    jobs: JobStore,
    stop: CancellationToken,
}

impl Service {
    /// Builds the server. No engine starts until a review needs one.
    pub fn start(config: MobileConfig) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("kr-review")
            .enable_time()
            .build()
            .map_err(|e| format!("cannot start the review runtime: {e}"))?;
        let _context = runtime.enter();

        let factory = EmbeddedFactory::new(config.big_network, config.small_network);
        let pool = Arc::new(LazyPool::new(
            EngineLauncher::InProcess(Arc::new(factory)),
            engine_options(config.engines),
        ));
        let store = ReviewStore::open(&config.store_dir, STORE_TTL, MAX_STORED_REVIEWS)
            .map_err(|e| format!("cannot open {}: {e}", config.store_dir.display()))?;
        // One review at a time: the phone's engines all work on it.
        let jobs = JobStore::new(1, store);
        let stop = CancellationToken::new();
        let _sweeper = jobs.spawn_sweeper(Duration::from_secs(600), stop.clone());
        {
            let pool = Arc::clone(&pool);
            let stop = stop.clone();
            runtime.spawn(async move {
                let mut ticks = tokio::time::interval(Duration::from_secs(15));
                loop {
                    tokio::select! {
                        () = stop.cancelled() => break,
                        _ = ticks.tick() => {
                            let released = pool.release_if_unused(IDLE_RELEASE).await;
                            if released > 0 {
                                tracing::info!(released, "idle engines stopped");
                            }
                        }
                    }
                }
            });
        }

        let state = AppState {
            evaluator: Some(Arc::clone(&pool) as Arc<dyn Evaluator>),
            engine_error: None,
            openings: Arc::new(data::opening_book()),
            jobs: jobs.clone(),
        };
        let router = api::router(state);
        tracing::info!(
            engines = config.engines,
            variant = embedded_stockfish::variant(),
            "review service ready"
        );
        Ok(Self {
            runtime,
            router,
            pool,
            jobs,
            stop,
        })
    }

    /// Answers one API request (`path` as on the server, "/api/reviews"), as the server would.
    /// Blocks the calling thread until the answer is ready; a review itself runs in the
    /// background, and its progress is read with further requests.
    pub fn request(&self, method: &str, path: &str, body: Option<String>) -> Reply {
        let Ok(method) = Method::from_bytes(method.as_bytes()) else {
            return Reply::error(400, "bad_request", "unknown method");
        };
        let mut builder = Request::builder().method(method).uri(path);
        let body = match body {
            Some(body) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(body)
            }
            None => Body::empty(),
        };
        let request = match builder.body(body) {
            Ok(r) => r,
            Err(e) => return Reply::error(400, "bad_request", &e.to_string()),
        };
        self.runtime.block_on(async {
            let response = match self.router.clone().oneshot(request).await {
                Ok(r) => r,
                Err(never) => match never {},
            };
            let status = response.status().as_u16();
            match response.into_body().collect().await {
                Ok(bytes) => Reply {
                    status,
                    body: String::from_utf8_lossy(&bytes.to_bytes()).into_owned(),
                },
                Err(e) => Reply::error(500, "internal_error", &e.to_string()),
            }
        })
    }

    /// Stops the engines that are not searching now (the app went to the background, or the
    /// phone is short of memory). Returns how many were stopped.
    pub fn release_idle(&self) -> usize {
        self.runtime.block_on(self.pool.release_idle())
    }

    pub fn info(&self) -> Info {
        Info {
            engine: self.pool.name(),
            variant: embedded_stockfish::variant(),
            engines: self.pool.parallelism(),
            idle_engines: self.pool.idle_engines(),
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.cancel();
        self.jobs.cancel_all();
        self.runtime.block_on(self.pool.release_idle());
    }
}

impl Reply {
    /// An error in the server's envelope (`api::error`).
    fn error(status: u16, code: &str, message: &str) -> Self {
        let body = serde_json::json!({ "error": { "code": code, "message": message } });
        Self {
            status,
            body: body.to_string(),
        }
    }
}
