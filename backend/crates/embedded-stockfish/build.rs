//! Compiles Stockfish 18 and the bridge (cpp/) into static libraries, once per variant: an
//! instruction set the target may or may not have. src/lib.rs picks a variant at run time.
//!
//! The source comes from `STOCKFISH_SRC` (a Stockfish checkout), else
//! `backend/vendor/stockfish/Stockfish` (tools/stockfish/fetch.sh). The networks are not compiled
//! in: Stockfish's network.cpp is compiled from a copy whose two INCBIN lines point at bytes the
//! app hands over at run time (cpp/common.cpp), so one copy of the networks serves every variant
//! and the library stays small. Nothing else in Stockfish is changed.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The release the review server runs (Dockerfile, STOCKFISH_VERSION=sf_18). Reviews agree with
/// the server's only with the same engine.
const EXPECTED_VERSION: &str = r#"constexpr std::string_view version = "18";"#;

const INCBIN_LINES: &str = "INCBIN(EmbeddedNNUEBig, EvalFileDefaultNameBig);\n\
                            INCBIN(EmbeddedNNUESmall, EvalFileDefaultNameSmall);";

const RUNTIME_NETWORKS: &str = r#"// KnightReview: the networks come from the app at run time (embedded-stockfish/cpp/common.cpp).
extern "C" {
extern const unsigned char* kr_sf_net_big_data;
extern unsigned int         kr_sf_net_big_size;
extern const unsigned char* kr_sf_net_small_data;
extern unsigned int         kr_sf_net_small_size;
}
#define gEmbeddedNNUEBigData kr_sf_net_big_data
#define gEmbeddedNNUEBigEnd (kr_sf_net_big_data + kr_sf_net_big_size)
#define gEmbeddedNNUEBigSize kr_sf_net_big_size
#define gEmbeddedNNUESmallData kr_sf_net_small_data
#define gEmbeddedNNUESmallEnd (kr_sf_net_small_data + kr_sf_net_small_size)
#define gEmbeddedNNUESmallSize kr_sf_net_small_size"#;

struct Variant {
    /// Library and namespace suffix; src/lib.rs declares `kr_sf_<name>_*`.
    name: &'static str,
    flags: &'static [&'static str],
}

/// Stockfish's Makefile flags for each architecture (ARCH=...), as `make build` passes them.
fn variants(arch: &str) -> Vec<Variant> {
    match arch {
        // ARCH=armv8 and ARCH=armv8-dotprod. Every 64-bit Arm phone has NEON; the dot-product
        // instructions came with Armv8.2 (most phones from 2018 on).
        "aarch64" => vec![
            Variant {
                name: "neon",
                flags: &[
                    "-DIS_64BIT",
                    "-DUSE_POPCNT",
                    "-DUSE_NEON=8",
                    "-march=armv8-a",
                ],
            },
            Variant {
                name: "dotprod",
                flags: &[
                    "-DIS_64BIT",
                    "-DUSE_POPCNT",
                    "-DUSE_NEON=8",
                    "-march=armv8.2-a+dotprod",
                    "-DUSE_NEON_DOTPROD",
                ],
            },
        ],
        // ARCH=x86-64-sse41-popcnt: the Android x86_64 ABI guarantees SSE4.2 and POPCNT.
        "x86_64" => vec![Variant {
            name: "x86_64",
            flags: &[
                "-DIS_64BIT",
                "-msse",
                "-msse3",
                "-mpopcnt",
                "-DUSE_POPCNT",
                "-DUSE_SSE41",
                "-msse4.1",
                "-DUSE_SSSE3",
                "-mssse3",
                "-DUSE_SSE2",
                "-msse2",
            ],
        }],
        // ARCH=armv7-neon, with the NDK's flags (Makefile COMP=ndk).
        "arm" => vec![Variant {
            name: "armv7",
            flags: &[
                "-DUSE_POPCNT",
                "-DUSE_NEON=7",
                "-mthumb",
                "-march=armv7-a",
                "-mfloat-abi=softfp",
                "-mfpu=neon",
            ],
        }],
        // ARCH=x86-32-sse2, plus SSSE3, which the Android x86 ABI guarantees.
        "x86" => vec![Variant {
            name: "x86",
            flags: &["-msse", "-DUSE_SSE2", "-msse2", "-DUSE_SSSE3", "-mssse3"],
        }],
        other => panic!("embedded-stockfish: no Stockfish build for target arch {other}"),
    }
}

/// The `SRCS` list of Stockfish's Makefile, without main.cpp.
fn sources(src: &Path) -> Vec<String> {
    let makefile = fs::read_to_string(src.join("Makefile")).expect("read src/Makefile");
    let mut list = String::new();
    let mut lines = makefile.lines().skip_while(|l| !l.starts_with("SRCS = "));
    for line in lines.by_ref() {
        let line = line.trim_start_matches("SRCS = ");
        list.push_str(line.trim_end_matches('\\'));
        list.push(' ');
        if !line.trim_end().ends_with('\\') {
            break;
        }
    }
    let files: Vec<String> = list
        .split_whitespace()
        .filter(|f| *f != "main.cpp")
        .map(str::to_owned)
        .collect();
    assert!(
        files.iter().any(|f| f == "nnue/network.cpp") && files.len() > 15,
        "embedded-stockfish: unexpected SRCS in {}",
        src.join("Makefile").display()
    );
    files
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();

    println!("cargo:rerun-if-env-changed=STOCKFISH_SRC");
    let root = env::var_os("STOCKFISH_SRC")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../vendor/stockfish/Stockfish"));
    let src = root.join("src");
    if !src.join("engine.cpp").is_file() {
        panic!(
            "embedded-stockfish: no Stockfish source at {}. Run tools/stockfish/fetch.sh, or set \
             STOCKFISH_SRC to a Stockfish sf_18 checkout.",
            root.display()
        );
    }
    let misc = fs::read_to_string(src.join("misc.cpp")).expect("read misc.cpp");
    assert!(
        misc.contains(EXPECTED_VERSION),
        "embedded-stockfish: {} is not Stockfish 18; reviews would not match the server's",
        root.display()
    );
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", manifest.join("cpp").display());

    // network.cpp with the networks supplied at run time.
    let network = fs::read_to_string(src.join("nnue/network.cpp")).expect("read network.cpp");
    assert_eq!(
        network.matches(INCBIN_LINES).count(),
        1,
        "embedded-stockfish: network.cpp no longer has the expected INCBIN lines"
    );
    let generated = out.join("network_runtime.cpp");
    fs::write(&generated, network.replace(INCBIN_LINES, RUNTIME_NETWORKS))
        .expect("write network_runtime.cpp");

    let files = sources(&src);
    for variant in variants(&arch) {
        let mut build = base_build(&manifest, &src, &os);
        build
            .out_dir(out.join(format!("obj-{}", variant.name)))
            .define("Stockfish", format!("KrSf_{}", variant.name).as_str())
            .define("KR_SF_VARIANT", format!("kr_sf_{}", variant.name).as_str());
        for flag in variant.flags {
            build.flag(flag);
        }
        for file in &files {
            if file == "nnue/network.cpp" {
                build.file(&generated);
            } else {
                build.file(src.join(file));
            }
        }
        build.file(manifest.join("cpp/bridge.cpp"));
        build.compile(&format!("stockfish_{}", variant.name));
    }

    // Shared by the variants; compiled last so that the linker finds it after them.
    let mut common = base_build(&manifest, &src, &os);
    common
        .out_dir(out.join("obj-common"))
        .file(manifest.join("cpp/common.cpp"));
    if os == "android" {
        // The C++ library goes inside the app's library: no libc++_shared.so to ship.
        common.cpp_link_stdlib("c++_static");
    }
    common.compile("stockfish_common");
    if os == "android" {
        println!("cargo:rustc-link-lib=c++abi");
    }
}

/// The flags every file is compiled with (Stockfish's Makefile for a release build).
fn base_build(manifest: &Path, src: &Path, os: &str) -> cc::Build {
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .opt_level(3)
        .debug(false)
        .warnings(false)
        .flag("-funroll-loops")
        .flag("-fno-exceptions")
        .define("NDEBUG", None)
        .define("USE_PTHREADS", None)
        .include(src)
        .include(src.join("nnue"))
        .include(manifest.join("cpp"));
    if os == "android" {
        build.cpp_link_stdlib(None);
    }
    build
}
