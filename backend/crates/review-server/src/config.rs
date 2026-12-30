//! Server configuration from environment variables (see `docs/configuration.md`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind: SocketAddr,
    /// Path to a UCI engine executable. `None` disables reviews (health reports it).
    pub engine_path: Option<PathBuf>,
    pub engine: EngineOptions,
    /// Directory with `*.tsv` opening files (eco, name, pgn).
    pub openings_dir: Option<PathBuf>,
    /// Binary key book (`BOOK_FILE`). When it loads, it decides Book moves; the TSV lines
    /// still give opening names.
    pub book_file: Option<PathBuf>,
    /// Built frontend to serve (optional; in development Vite serves it).
    pub static_dir: Option<PathBuf>,
    /// Allowed browser origin for CORS (development).
    pub cors_origin: Option<String>,
    /// Reviews that may run at the same time; others wait in the queue.
    pub max_concurrent_reviews: usize,
    /// Directory where finished reviews are stored, one file each.
    pub review_store_dir: PathBuf,
    /// How long a finished review is kept on disk.
    pub review_ttl: Duration,
    /// Most finished reviews kept on disk; the oldest go first beyond it.
    pub max_stored_reviews: usize,
    /// Command that starts the human-move model sidecar (`MAIA_COMMAND`), if any.
    pub human_model_command: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EngineOptions {
    /// Engine processes in the pool (upper bound on parallel searches).
    pub pool_size: usize,
    pub threads: u32,
    pub hash_mb: u32,
    /// Hard limit for a single position search.
    pub search_timeout: Duration,
    /// Limit for each wait on the engine's `uciok` and `readyok`.
    pub handshake_timeout: Duration,
    /// Cached position analyses (LRU entries).
    pub cache_entries: usize,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("{name} has an invalid value {value:?}: {reason}")]
    Invalid {
        name: &'static str,
        value: String,
        reason: String,
    },
}

fn parse_var<T: std::str::FromStr>(name: &'static str, default: T) -> Result<T, ConfigError>
where
    T::Err: std::fmt::Display,
{
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => v.trim().parse::<T>().map_err(|e| ConfigError::Invalid {
            name,
            value: v,
            reason: e.to_string(),
        }),
        _ => Ok(default),
    }
}

fn optional_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Finds `stockfish` on `PATH` when `STOCKFISH_PATH` is not set.
fn find_on_path(binary: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
}

impl AppConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        let hash_mb = parse_var("ENGINE_HASH_MB", 64u32)?.max(1);
        let human_model_command = std::env::var("MAIA_COMMAND")
            .ok()
            .filter(|v| !v.trim().is_empty());
        let default_pool = default_pool_size(
            cpus,
            memory_limit_mb(),
            hash_mb,
            human_model_command.is_some(),
        );
        Ok(Self {
            bind: parse_var("BIND_ADDR", SocketAddr::from(([127, 0, 0, 1], 8080)))?,
            engine_path: optional_path("STOCKFISH_PATH").or_else(|| find_on_path("stockfish")),
            engine: EngineOptions {
                pool_size: parse_var("ENGINE_POOL_SIZE", default_pool)?.max(1),
                threads: parse_var("ENGINE_THREADS", 1u32)?.max(1),
                hash_mb,
                search_timeout: Duration::from_secs(
                    parse_var("ENGINE_SEARCH_TIMEOUT_SECS", 60u64)?.max(1),
                ),
                handshake_timeout: crate::engine::uci::DEFAULT_HANDSHAKE_TIMEOUT,
                cache_entries: parse_var("ANALYSIS_CACHE_ENTRIES", 20_000usize)?,
            },
            openings_dir: optional_path("OPENINGS_DIR").or_else(|| {
                let local = PathBuf::from("data/openings");
                local.is_dir().then_some(local)
            }),
            book_file: optional_path("BOOK_FILE").or_else(|| {
                let local = PathBuf::from("data/book/book.bin");
                local.is_file().then_some(local)
            }),
            static_dir: optional_path("STATIC_DIR"),
            cors_origin: std::env::var("CORS_ORIGIN").ok().filter(|v| !v.is_empty()),
            max_concurrent_reviews: parse_var("MAX_CONCURRENT_REVIEWS", 2usize)?.max(1),
            // Not the OS temp dir: on many Linux hosts /tmp is a tmpfs, which is held in memory.
            review_store_dir: optional_path("REVIEW_STORE_DIR")
                .unwrap_or_else(|| PathBuf::from("data/reviews")),
            review_ttl: Duration::from_secs(parse_var("REVIEW_TTL_SECS", 86_400u64)?.max(60)),
            max_stored_reviews: parse_var("MAX_STORED_REVIEWS", 5_000usize)?.max(1),
            human_model_command,
        })
    }
}

/// Memory one Stockfish process holds besides its hash (the NNUE networks and code, about
/// 300 MB for Stockfish 18), in MB, with a margin.
const ENGINE_MEMORY_MB: u64 = 320;
/// Memory left for the server and the system, in MB.
const RESERVED_MEMORY_MB: u64 = 512;
/// Memory the human-move model holds when it runs, in MB.
const HUMAN_MODEL_MEMORY_MB: u64 = 400;

/// The engine pool when `ENGINE_POOL_SIZE` is not set: one single-threaded engine per physical
/// core (assumed half the logical CPUs), up to 8, and no more than fit in `memory_mb` (when it is
/// known) after the share of the server and the human-move model. At least one.
fn default_pool_size(
    cpus: usize,
    memory_mb: Option<u64>,
    hash_mb: u32,
    human_model: bool,
) -> usize {
    let by_cores = (cpus / 2).clamp(1, 8);
    let Some(memory_mb) = memory_mb else {
        return by_cores;
    };
    let reserved = RESERVED_MEMORY_MB + u64::from(human_model) * HUMAN_MODEL_MEMORY_MB;
    let per_engine = ENGINE_MEMORY_MB + u64::from(hash_mb);
    let by_memory = memory_mb.saturating_sub(reserved) / per_engine;
    by_cores
        .min(usize::try_from(by_memory).unwrap_or(usize::MAX))
        .max(1)
}

/// The memory this process may use, in MB: the machine's total memory, or the container's
/// memory limit (cgroup v2, then v1) when that is lower. `None` where neither can be read (not
/// Linux).
fn memory_limit_mb() -> Option<u64> {
    let total = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| meminfo_total_kb(&text))
        .map(|kb| kb / 1024);
    let limit = [
        "/sys/fs/cgroup/memory.max",
        "/sys/fs/cgroup/memory/memory.limit_in_bytes",
    ]
    .into_iter()
    .find_map(|path| {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| cgroup_limit_bytes(&text))
    })
    .map(|bytes| bytes / (1024 * 1024));
    match (total, limit) {
        (Some(total), Some(limit)) => Some(total.min(limit)),
        (total, limit) => total.or(limit),
    }
}

/// `MemTotal` from the text of `/proc/meminfo`, in kB.
fn meminfo_total_kb(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .and_then(|kb| kb.trim().parse().ok())
}

/// A cgroup memory limit in bytes: `None` for `max` (no limit) or anything else that is not a
/// number.
fn cgroup_limit_bytes(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pool_follows_physical_cores_up_to_eight() {
        assert_eq!(default_pool_size(16, None, 64, true), 8);
        assert_eq!(default_pool_size(32, Some(64_000), 64, true), 8);
        assert_eq!(default_pool_size(8, Some(16_000), 64, true), 4);
        assert_eq!(default_pool_size(1, None, 64, false), 1);
    }

    #[test]
    fn the_pool_fits_in_memory() {
        // 384 MB per engine at the default hash; 912 MB kept with the human-move model, 512 without.
        assert_eq!(default_pool_size(16, Some(2_048), 64, true), 2);
        assert_eq!(default_pool_size(16, Some(2_048), 64, false), 4);
        assert_eq!(default_pool_size(16, Some(4_096), 256, true), 5);
        // Never below one engine.
        assert_eq!(default_pool_size(16, Some(512), 64, true), 1);
    }

    #[test]
    fn reads_total_memory_and_cgroup_limits() {
        let meminfo = "MemTotal:       16303412 kB\nMemFree:         1048576 kB\n";
        assert_eq!(meminfo_total_kb(meminfo), Some(16_303_412));
        assert_eq!(meminfo_total_kb("MemFree: 1 kB\n"), None);
        assert_eq!(cgroup_limit_bytes("4294967296\n"), Some(4_294_967_296));
        assert_eq!(cgroup_limit_bytes("max\n"), None);
    }
}
