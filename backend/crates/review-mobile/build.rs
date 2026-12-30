//! Link settings for the Android library.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // Google Play requires native libraries that load on 16 KB memory pages (Android 15 and
        // newer devices may use them); 4 KB-page devices load them too.
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,max-page-size=16384");
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,common-page-size=16384");
    }
}
