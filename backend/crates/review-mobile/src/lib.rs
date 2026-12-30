//! Reviews on the phone, with no server.
//!
//! The review server's code (`review-server`: the API router, the job and review stores, the
//! pipeline, the rules and the coach) runs inside the app, and answers the app's requests
//! in-process. Stockfish 18 is built into the app (`embedded-stockfish`) with the server's settings,
//! so a review on the phone is the review the server makes: same searches, same grades, same
//! accuracy, same notes. Only the human-move model (Maia-2) is left out; the coach then words its
//! notes without "hard to find at your level".
//!
//! The Android app calls [`Service`] through the JNI functions in `jni.rs`.

pub mod data;
pub mod engine;
pub mod networks;
pub mod pool;
pub mod service;

#[cfg(target_os = "android")]
mod jni;

pub use service::{Info, MobileConfig, Reply, Service, engine_options};
