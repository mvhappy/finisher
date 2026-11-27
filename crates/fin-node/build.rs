//! Generates `$OUT_DIR/bundled_plugins.rs`: the compiled-in `BUNDLED_PLUGINS` list (8A plan
//! Task 10, Decision 24) and the executables marker (8C Decision 18). Every folder under
//! `resources/plugins/bundled/` is one first-party plugin; its entry is `(id, version, whole
//! tree hash, platform-free hash)` (`src/bundled_gen.rs`). With `FIN_BUNDLED_NATIVE_DIR` set the
//! hashes are taken from that assembled folder (`scripts/bundle-native-plugins.mjs`), so they
//! cover the bundled executables; a release build (`FIN_RELEASE_BUILD=1`) without it fails. A
//! build whose resources are not what the list says cannot exist: the list is made from the
//! files.

// The library rule (user media opens through `fin_library`) is not about this script: it reads the
// repository's own `resources/` at build time, never a person's library.
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

#[path = "src/bundled_gen.rs"]
mod bundled_gen;

fn main() {
    napi_build::setup();
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let root = manifest_dir.join("../../resources/plugins/bundled");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/bundled_gen.rs");
    println!("cargo:rerun-if-changed={}", root.display());
    println!("cargo:rerun-if-env-changed={}", bundled_gen::NATIVE_DIR_ENV);
    println!("cargo:rerun-if-env-changed={}", bundled_gen::RELEASE_ENV);
    let native = std::env::var_os(bundled_gen::NATIVE_DIR_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    if let Some(n) = &native {
        println!("cargo:rerun-if-changed={}", n.display());
    }
    let release = std::env::var(bundled_gen::RELEASE_ENV).is_ok_and(|v| v == "1");
    if let Err(e) = bundled_gen::refuse_release(release, native.as_deref()) {
        panic!("{e}");
    }
    let generated = bundled_gen::generate(&root, native.as_deref().map(Path::new))
        .unwrap_or_else(|e| panic!("{e}"));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets it"));
    std::fs::write(
        out.join("bundled_plugins.rs"),
        bundled_gen::source(&generated),
    )
    .expect("write the list");
}
