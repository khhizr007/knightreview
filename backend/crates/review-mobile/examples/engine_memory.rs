//! How much memory each built-in engine holds, to size the phone's pool (docs/mobile.md).
//!
//!   cargo run --release -p review-mobile --example engine_memory -- [ENGINES]
//!
//! Makes ENGINES engines (default 3) one at a time, has each search a middlegame position at the
//! review's budget, and prints the process's resident memory after each. Linux only (/proc).

use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;

use embedded_stockfish::{BIG_NETWORK, Engine, SMALL_NETWORK, install_networks};
use review_mobile::networks;

fn rss_mb() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok())
        .map_or(0.0, |kb| kb / 1024.0)
}

fn main() {
    let count: usize = std::env::args().nth(1).map_or(3, |n| n.parse().unwrap());
    let nets =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/stockfish/assets/stockfish");
    let big = networks::read_file(&nets.join(BIG_NETWORK.name)).unwrap();
    let small = networks::read_file(&nets.join(SMALL_NETWORK.name)).unwrap();
    let start = Instant::now();
    install_networks(big, small).unwrap();
    println!(
        "networks read and checked: {:.0} MB resident, {:.2}s ({})",
        rss_mb(),
        start.elapsed().as_secs_f64(),
        embedded_stockfish::variant()
    );
    let mut engines = Vec::new();
    for i in 1..=count {
        let (tx, rx) = mpsc::channel::<String>();
        let made = Instant::now();
        let mut engine = Engine::new(Box::new(move |line: &str| {
            let _ = tx.send(line.to_owned());
        }))
        .unwrap();
        let load = made.elapsed();
        for cmd in [
            "uci",
            "setoption name Threads value 1",
            "setoption name Hash value 64",
            "setoption name MultiPV value 3",
            "ucinewgame",
            "setoption name Clear Hash",
            "position fen r1b2rk1/2q1bppp/p2p1n2/np2p3/3PP3/5N1P/PPBN1PP1/R1BQR1K1 w - - 0 13",
            "go nodes 300000",
        ] {
            engine.command(cmd);
        }
        let searched = Instant::now();
        while !rx.recv().unwrap().starts_with("bestmove") {}
        println!(
            "engine {i}: {:.0} MB resident (loaded in {:.2}s, searched 300k nodes in {:.2}s)",
            rss_mb(),
            load.as_secs_f64(),
            searched.elapsed().as_secs_f64()
        );
        engines.push(engine);
    }
    drop(engines);
    println!("all engines freed: {:.0} MB resident", rss_mb());
}
