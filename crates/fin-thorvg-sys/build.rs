//! Builds thorvg 1.1.3 (static) from the pinned submodule `third_party/thorvg` into `OUT_DIR`,
//! with the shim `csrc/tvg_shim.c` in the same archive (6D plan Decisions 15 and 28; built from
//! source at a pinned tag, never a prebuilt download).
//!
//! No meson: this script compiles the `source_file` lists of `src/common`, `src/renderer`, the
//! CPU engine (`src/renderer/cpu_engine`), the Lottie loader (with its header-only RapidJSON),
//! the PNG (LodePNG), JPEG (jpgd) and raw loaders and the C API (`src/bindings/capi`) with the
//! `cc` crate as C++17 and a `config.h` of its own. Not compiled: JerryScript and Lottie
//! expressions (`THORVG_LOTTIE_EXPRESSIONS_SUPPORT` unset: templates with expressions draw their
//! static values), the SVG, TTF/OTF, WebP and media loaders, the GL and WebGPU engines, the GIF
//! saver, the AVX2/NEON raster (`THORVG_AVX_SUPPORT`, `THORVG_NEON_SUPPORT` unset;
//! `tvgSwRasterSimd.cpp` not built), threads (`THORVG_THREAD_SUPPORT` unset, the task scheduler
//! started with 0 threads), OpenMP, partial rendering, file I/O and logging. Floating-point
//! contraction is off (`-ffp-contract=off`; MSVC `/fp:precise`). Exceptions and RTTI are off as
//! thorvg's meson turns them off on GCC and clang. The source lists live in `src/version.rs`,
//! which also recognises the release: moving the submodule fails the build until they are
//! re-checked (the dav1d rule).

#[path = "src/version.rs"]
mod version;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let root = manifest.join("../../third_party/thorvg");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/version.rs");
    println!("cargo:rerun-if-changed=csrc");
    for d in ["meson.build", "src", "inc"] {
        println!("cargo:rerun-if-changed={}", root.join(d).display());
    }
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    // The archive the tests scan for JerryScript (`tests/smoke.rs`).
    let lib = out.join(if msvc { "thorvg.lib" } else { "libthorvg.a" });
    println!("cargo:rustc-env=FIN_THORVG_LIB={}", lib.display());
    println!("cargo:rerun-if-env-changed=FIN_THORVG_CHECK_ONLY");
    // `cargo check --target <other>` type-checks without compiling C++: nothing links.
    if env::var("FIN_THORVG_CHECK_ONLY").as_deref() == Ok("1") {
        return;
    }
    let read = |f: &str| fs::read_to_string(root.join(f)).ok();
    if read("meson.build").is_none() {
        panic!(
            "thorvg sources are missing at {}: run `git submodule update --init --depth 1 third_party/thorvg`",
            root.display()
        );
    }
    if let Err(why) = version::check(read) {
        panic!("{why}");
    }

    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let gen_dir = out.join("gen");
    fs::create_dir_all(&gen_dir).expect("OUT_DIR is writable");
    write(&gen_dir.join("config.h"), &config_h());

    // The shim is C: compiled on its own, then archived with thorvg's objects.
    let mut shim = cc::Build::new();
    shim.include(root.join("src/bindings/capi"))
        .include(manifest.join("csrc"))
        .define("TVG_STATIC", None)
        .file(manifest.join("csrc/tvg_shim.c"));
    if !msvc {
        shim.flag("-std=c11");
    }
    common(&mut shim, msvc);
    let shim_objects = shim.compile_intermediates();

    let mut b = cc::Build::new();
    b.cpp(true)
        .include(&gen_dir)
        .include(root.join("inc"))
        .include(root.join("src/loaders"))
        .define("TVG_STATIC", None);
    for (dir, _) in version::LISTS {
        b.include(root.join(dir));
    }
    if os == "windows" {
        b.define("NOMINMAX", None);
    }
    if msvc {
        b.flag("/std:c++17").define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        b.flag("-std=c++17")
            .flag("-fno-exceptions")
            .flag("-fno-rtti")
            .flag("-fno-math-errno")
            .flag("-Wno-unknown-pragmas");
    }
    common(&mut b, msvc);
    for (dir, list) in version::LISTS {
        for f in list.iter().filter(|f| f.ends_with(".cpp")) {
            b.file(root.join(dir).join(f));
        }
    }
    b.objects(shim_objects).compile("thorvg");
}

/// Flags both builds share: optimised whatever the profile (thorvg is slow unoptimised), no
/// debug info, no contraction, hidden symbols.
fn common(b: &mut cc::Build, msvc: bool) {
    b.define("NDEBUG", None)
        .opt_level(2)
        .debug(false)
        .warnings(false)
        .cargo_warnings(false);
    if msvc {
        b.flag("/fp:precise");
    } else {
        b.flag("-ffp-contract=off").flag("-fvisibility=hidden");
    }
}

fn write(path: &Path, text: &str) {
    // Unchanged files keep their mtime, so cc's objects do not rebuild for nothing.
    if fs::read_to_string(path).ok().as_deref() != Some(text) {
        fs::write(path, text).expect("OUT_DIR is writable");
    }
}

/// thorvg's `config.h` (what its meson writes from the options) for this build: the version,
/// the CPU engine, the Lottie, PNG and JPEG loaders and the C API, and nothing else
/// (`version::UNSET` lists what stays off).
fn config_h() -> String {
    let mut s =
        String::from("/* thorvg config.h, written by fin-thorvg-sys/build.rs */\n#pragma once\n");
    s.push_str(&format!(
        "#define THORVG_VERSION_STRING \"{}\"\n",
        version::VERSION
    ));
    for d in version::DEFINES {
        s.push_str(&format!("#define {d} 1\n"));
    }
    s.push_str("#define WIN32_LEAN_AND_MEAN 1\n");
    s
}
