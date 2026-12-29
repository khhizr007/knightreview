//! A review on the phone is the server's review.
//!
//! Each calibration-sample game is reviewed twice: by the phone's service (Stockfish built in, the
//! bundled opening data, the API answered in-process: POST /api/reviews, then its status and
//! result) and by the server's pipeline with a `stockfish` 18 process and the files in
//! backend/data. The two results must be the same JSON, every field of every move.
//!
//! Needs the networks (tools/stockfish/fetch.sh) and a Stockfish 18 executable
//! (`STOCKFISH_PATH`); skipped without them. `PARITY_GAMES` sets how many games (default 4,
//! `all` for every sample).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use review_core::ReviewConfig;
use review_mobile::{MobileConfig, Service, engine_options, networks};
use review_server::analysis::model::Strength;
use review_server::analysis::{ReviewRequest, run_review};
use review_server::engine::Evaluator;
use review_server::engine::pool::EnginePool;
use review_server::openings::{KeyBook, OpeningBook};
use review_server::pgn::parse_pgn;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn backend() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn samples() -> Vec<PathBuf> {
    let dir = backend().join("crates/review-server/tests/fixtures/calibration-sample");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "pgn"))
        .collect();
    files.sort();
    let wanted = std::env::var("PARITY_GAMES").unwrap_or_else(|_| "4".to_owned());
    if wanted != "all" {
        files.truncate(wanted.parse().expect("PARITY_GAMES is a number or `all`"));
    }
    files
}

/// The server's opening book, from the files (as `review_server::load_openings` reads them).
fn server_openings() -> OpeningBook {
    let data = backend().join("data");
    let (book, _) = OpeningBook::load_dir(&data.join("openings")).unwrap();
    book.with_keys(KeyBook::load(&data.join("book/book.bin")).unwrap())
}

fn phone(nets: &Path) -> Service {
    let store = std::env::temp_dir().join(format!("kr-parity-{}", std::process::id()));
    Service::start(MobileConfig {
        store_dir: store,
        engines: 2,
        big_network: networks::read_file(&nets.join(embedded_stockfish::BIG_NETWORK.name)).unwrap(),
        small_network: networks::read_file(&nets.join(embedded_stockfish::SMALL_NETWORK.name))
            .unwrap(),
    })
    .unwrap()
}

fn body(reply: review_mobile::Reply) -> Value {
    assert!(
        (200..300).contains(&reply.status),
        "{} {}",
        reply.status,
        reply.body
    );
    serde_json::from_str(&reply.body).unwrap()
}

/// The phone's review, through its API, as the app runs one.
fn phone_review(service: &Service, pgn: &str) -> Value {
    let request = json!({ "pgn": pgn, "game_index": 0, "strength": "standard" });
    let status = body(service.request("POST", "/api/reviews", Some(request.to_string())));
    let id = status["id"].as_str().unwrap().to_owned();
    loop {
        let status = body(service.request("GET", &format!("/api/reviews/{id}"), None));
        match status["state"].as_str().unwrap() {
            "completed" => break,
            "failed" | "cancelled" => panic!("phone review ended: {status}"),
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    body(service.request("GET", &format!("/api/reviews/{id}/result"), None))
}

/// Where two reviews first differ, as a JSON path.
fn first_difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_difference(v, w, &format!("{at}.{k}")) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{at}.{k}: missing on the phone")),
                }
            }
            y.keys()
                .find(|k| !x.contains_key(*k))
                .map(|k| format!("{at}.{k}: only on the phone"))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (v, w))| first_difference(v, w, &format!("{at}[{i}]"))),
        _ if a == b => None,
        _ => Some(format!("{at}: server {a} / phone {b}")),
    }
}

#[test]
fn phone_reviews_match_the_server() {
    let nets = backend().join("vendor/stockfish/assets/stockfish");
    let Some(stockfish) = std::env::var_os("STOCKFISH_PATH").map(PathBuf::from) else {
        eprintln!("skipping: set STOCKFISH_PATH to a Stockfish 18 executable");
        return;
    };
    if !nets.join(embedded_stockfish::BIG_NETWORK.name).is_file() {
        eprintln!(
            "skipping: no networks in {} (tools/stockfish/fetch.sh)",
            nets.display()
        );
        return;
    }

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server_pool: Arc<dyn Evaluator> = Arc::new(
        runtime
            .block_on(EnginePool::start(stockfish, engine_options(2)))
            .expect("the Stockfish executable starts"),
    );
    assert_eq!(
        server_pool.name(),
        "Stockfish 18",
        "STOCKFISH_PATH is not Stockfish 18"
    );
    let openings = Arc::new(server_openings());
    let service = phone(&nets);

    let (mut games, mut moves) = (0, 0);
    let (mut server_time, mut phone_time) = (Duration::ZERO, Duration::ZERO);
    for file in samples() {
        let pgn = std::fs::read_to_string(&file).unwrap();
        let game = parse_pgn(&pgn).unwrap().remove(0).unwrap();
        let started = Instant::now();
        let server = runtime
            .block_on(run_review(
                ReviewRequest {
                    game,
                    limit: Strength::Standard.limit(),
                    multipv: 3,
                    config: ReviewConfig::default(),
                    player_side: None,
                },
                Arc::clone(&server_pool),
                Arc::clone(&openings),
                CancellationToken::new(),
                Arc::new(|_, _| {}),
            ))
            .unwrap();
        server_time += started.elapsed();
        let server = serde_json::to_value(&server).unwrap();

        let started = Instant::now();
        let phone = phone_review(&service, &pgn);
        phone_time += started.elapsed();

        if let Some(difference) = first_difference(&server, &phone, "review") {
            panic!(
                "{}: the phone's review differs at {difference}",
                file.display()
            );
        }
        games += 1;
        moves += phone["plies"].as_array().unwrap().len();
        eprintln!("{}: identical", file.file_name().unwrap().to_string_lossy());
    }
    eprintln!(
        "{games} games, {moves} moves identical; server {:.1}s, phone {:.1}s ({})",
        server_time.as_secs_f64(),
        phone_time.as_secs_f64(),
        embedded_stockfish::variant()
    );
    assert!(games > 0);
}
