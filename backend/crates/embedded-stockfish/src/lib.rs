//! Stockfish 18 inside this process, for the phone app.
//!
//! The review code drives engines over UCI. [`Engine`] is one Stockfish engine, with its own
//! search thread, hash and networks, that takes UCI commands ([`Engine::command`]) and reports the
//! lines Stockfish would print to a sink. It prints what the `stockfish` program prints for the
//! same commands, so a review made with it is the review the server makes.
//!
//! The networks are not compiled in. The app hands their bytes over once with
//! [`install_networks`], which checks them against the hashes Stockfish 18 was released with.
//!
//! Stockfish is compiled once per instruction-set variant (build.rs); [`variant`] is the one this
//! CPU runs. Every variant searches the same tree and finds the same result; they differ in speed.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::OnceLock;

use sha2::{Digest, Sha256};
use thiserror::Error;

/// The two networks of Stockfish 18 (`EvalFileDefaultNameBig` and `EvalFileDefaultNameSmall`).
pub const BIG_NETWORK: NetworkFile = NetworkFile {
    name: "nn-c288c895ea92.nnue",
    sha256: "c288c895ea924429ea9092e3f36b2b3c1f00f2a3a4c759ff7e57e79e3b43e4a7",
    size: 108_919_594,
};
pub const SMALL_NETWORK: NetworkFile = NetworkFile {
    name: "nn-37f18f62d772.nnue",
    sha256: "37f18f62d772f3107e1d6aaca3898c130c3c86f2ab63e6555fbbca20635a899d",
    size: 3_519_630,
};

/// A network file Stockfish expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkFile {
    pub name: &'static str,
    pub sha256: &'static str,
    pub size: usize,
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum Error {
    #[error("{name} is {got} bytes, not {want}")]
    NetworkSize {
        name: &'static str,
        got: usize,
        want: usize,
    },
    #[error("{name} does not have the expected SHA-256")]
    NetworkHash { name: &'static str },
    #[error("the networks are not installed")]
    NoNetworks,
}

type LineFn = unsafe extern "C" fn(ctx: *mut c_void, line: *const u8, len: usize);

/// One compiled copy of Stockfish (build.rs `variants`).
struct Variant {
    name: &'static str,
    create: unsafe extern "C" fn(emit: LineFn, ctx: *mut c_void) -> *mut c_void,
    command: unsafe extern "C" fn(handle: *mut c_void, cmd: *const u8, len: usize),
    destroy: unsafe extern "C" fn(handle: *mut c_void),
}

unsafe extern "C" {
    fn kr_sf_set_networks(big: *const u8, big_len: usize, small: *const u8, small_len: usize);
}

/// Declares one variant's functions (cpp/bridge.cpp, exported as `kr_sf_<name>_*`).
macro_rules! variant {
    ($konst:ident, $name:literal, $create:ident, $command:ident, $destroy:ident) => {
        unsafe extern "C" {
            fn $create(emit: LineFn, ctx: *mut c_void) -> *mut c_void;
            fn $command(handle: *mut c_void, cmd: *const u8, len: usize);
            fn $destroy(handle: *mut c_void);
        }
        static $konst: Variant = Variant {
            name: $name,
            create: $create,
            command: $command,
            destroy: $destroy,
        };
    };
}

#[cfg(target_arch = "aarch64")]
variant!(
    NEON,
    "armv8",
    kr_sf_neon_create,
    kr_sf_neon_command,
    kr_sf_neon_destroy
);
#[cfg(target_arch = "aarch64")]
variant!(
    DOTPROD,
    "armv8-dotprod",
    kr_sf_dotprod_create,
    kr_sf_dotprod_command,
    kr_sf_dotprod_destroy
);
#[cfg(target_arch = "x86_64")]
variant!(
    X86_64,
    "x86-64-sse41-popcnt",
    kr_sf_x86_64_create,
    kr_sf_x86_64_command,
    kr_sf_x86_64_destroy
);
#[cfg(target_arch = "arm")]
variant!(
    ARMV7,
    "armv7-neon",
    kr_sf_armv7_create,
    kr_sf_armv7_command,
    kr_sf_armv7_destroy
);
#[cfg(target_arch = "x86")]
variant!(
    X86,
    "x86-32-ssse3",
    kr_sf_x86_create,
    kr_sf_x86_command,
    kr_sf_x86_destroy
);

/// The variant this CPU runs: the fastest one it has the instructions for.
fn current() -> &'static Variant {
    #[cfg(target_arch = "aarch64")]
    {
        if std::arch::is_aarch64_feature_detected!("dotprod") {
            &DOTPROD
        } else {
            &NEON
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        &X86_64
    }
    #[cfg(target_arch = "arm")]
    {
        &ARMV7
    }
    #[cfg(target_arch = "x86")]
    {
        &X86
    }
}

/// The Stockfish build this CPU runs, as Stockfish's Makefile names it ("armv8-dotprod").
pub fn variant() -> &'static str {
    current().name
}

static NETWORKS: OnceLock<()> = OnceLock::new();

/// Checks the networks' size and SHA-256 and hands them to Stockfish, for every engine made
/// after. Only the first successful call counts; later ones return `Ok` without reading.
pub fn install_networks(big: &'static [u8], small: &'static [u8]) -> Result<(), Error> {
    if NETWORKS.get().is_some() {
        return Ok(());
    }
    check(BIG_NETWORK, big)?;
    check(SMALL_NETWORK, small)?;
    NETWORKS.get_or_init(|| {
        // SAFETY: both slices are 'static, so the pointers stay valid for the process. This runs
        // once (OnceLock), before any engine exists: no engine reads the pointers while they are
        // written.
        unsafe { kr_sf_set_networks(big.as_ptr(), big.len(), small.as_ptr(), small.len()) }
    });
    Ok(())
}

/// Whether [`install_networks`] has succeeded.
pub fn networks_installed() -> bool {
    NETWORKS.get().is_some()
}

fn check(file: NetworkFile, bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() != file.size {
        return Err(Error::NetworkSize {
            name: file.name,
            got: bytes.len(),
            want: file.size,
        });
    }
    let digest = Sha256::digest(bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    if hex != file.sha256 {
        return Err(Error::NetworkHash { name: file.name });
    }
    Ok(())
}

/// Where an engine's output goes: one call per line, without the line break, from the thread
/// that sent the command or from the engine's search thread.
pub type Sink = Box<dyn Fn(&str) + Send + Sync>;

/// One Stockfish engine. Dropping it stops its search and frees it.
pub struct Engine {
    handle: NonNull<c_void>,
    variant: &'static Variant,
    /// Boxed twice so that the C side holds a thin pointer to it.
    sink: *mut Sink,
}

// SAFETY: the engine is used through `&mut self` only, one thread at a time; Stockfish's own
// threads only call the sink, which is `Send + Sync`.
unsafe impl Send for Engine {}

unsafe extern "C" fn emit(ctx: *mut c_void, line: *const u8, len: usize) {
    // SAFETY: `ctx` is the `*mut Sink` made in `Engine::new`, alive until `destroy` has returned
    // (no callback comes after it); `line` points at `len` bytes for the duration of this call.
    let (sink, bytes) = unsafe {
        (
            &*(ctx as *const Sink),
            std::slice::from_raw_parts(line, len),
        )
    };
    sink(&String::from_utf8_lossy(bytes));
}

impl Engine {
    /// A new engine with the installed networks. It loads them, which takes a moment (about a
    /// second on a phone): call it off the async runtime's threads.
    pub fn new(sink: Sink) -> Result<Self, Error> {
        if !networks_installed() {
            return Err(Error::NoNetworks);
        }
        let variant = current();
        let sink = Box::into_raw(Box::new(sink));
        // SAFETY: the networks are installed (Stockfish would exit the process when it found none);
        // `sink` outlives the engine (freed in Drop after `destroy`).
        let handle = unsafe { (variant.create)(emit, sink.cast()) };
        let handle = NonNull::new(handle).expect("Stockfish engine allocation");
        Ok(Self {
            handle,
            variant,
            sink,
        })
    }

    /// Runs one UCI command, as one line on Stockfish's standard input. `go` returns at once; the
    /// search reports through the sink until `bestmove`.
    pub fn command(&mut self, line: &str) {
        let line = line.trim_end_matches(['\r', '\n']);
        // SAFETY: `handle` is a live engine (freed only in Drop) and `line` is valid for the call.
        unsafe { (self.variant.command)(self.handle.as_ptr(), line.as_ptr(), line.len()) }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: `destroy` stops and joins the search before freeing the engine, so no callback
        // uses the sink after it returns; then the sink is freed, once.
        unsafe {
            (self.variant.destroy)(self.handle.as_ptr());
            drop(Box::from_raw(self.sink));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_networks() {
        let wrong: &'static [u8] = Box::leak(vec![0u8; 10].into_boxed_slice());
        assert_eq!(
            install_networks(wrong, wrong),
            Err(Error::NetworkSize {
                name: BIG_NETWORK.name,
                got: 10,
                want: BIG_NETWORK.size
            })
        );
        assert!(!networks_installed());
    }
}
