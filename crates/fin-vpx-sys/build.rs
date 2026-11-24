//! Builds libvpx's VP9 decoder (static, 8- to 12-bit, no encoder, no VP8) from the pinned
//! submodule `third_party/libvpx` into `OUT_DIR`, and the shim `shim/fin_vpx.c` (6B-2 plan
//! Task 9; spec §6.4: built from source at a pinned tag, never a prebuilt download).
//!
//! **Linux x86_64 and aarch64 only**, the shipped Linux targets (6B-2 OD11: no libvpx on
//! Windows; macOS decodes VP9 with VideoToolbox): on every other target this script compiles
//! nothing and the crate is empty; `fin-codecs` takes it only under `cfg(target_os = "linux")`
//! (`scripts/check-crate-deps.mjs`) and uses it on those two architectures (`BUILT` in
//! `src/lib.rs` keeps the same rule). aarch64 is Neon C intrinsics only (#376: built with the
//! aarch64 GNU cross toolchain and tested under qemu-user; no assembly).
//!
//! No configure, no make: libvpx's configuration for each shipped Linux target is committed
//! under `config/<triple>/` by `scripts/gen-vpx-config.mjs` (the generated `vpx_config.h`,
//! `vpx_config.c`, the run-time CPU dispatch headers and, on x86_64, `vpx_config.asm`), with
//! `sources.txt`, libvpx's own source list for that configuration (`make libvpx_srcs.txt`).
//! This script compiles exactly those files with the compiler flags libvpx's makefiles give them
//! (`-O3`, `-DNDEBUG`, the per-file x86 intrinsics flags), assembles the x86_64 `.asm` files
//! with nasm, and archives everything as one `libvpx`. A submodule at another release fails the
//! build until the configuration is regenerated and reviewed (`src/version.rs`).

#[path = "src/version.rs"]
mod version;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let root = manifest.join("../../third_party/libvpx");
    let out = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/version.rs");
    println!("cargo:rerun-if-changed=shim");
    println!("cargo:rerun-if-changed=config");
    for d in [
        "CHANGELOG",
        "vpx",
        "vp9",
        "vpx_dsp",
        "vpx_mem",
        "vpx_ports",
        "vpx_scale",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(d).display());
    }
    println!("cargo:rerun-if-changed={}", root.join("vpx_util").display());
    println!("cargo:rerun-if-env-changed=FIN_VPX_CHECK_ONLY");
    println!("cargo:rerun-if-env-changed=FIN_VPX_TSAN");
    let linux = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux");
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if !linux || !matches!(arch.as_str(), "x86_64" | "aarch64") {
        return;
    }
    // The decision, for `BUILT`'s test to check against (#588).
    println!("cargo:rustc-env=FIN_VPX_TARGET={arch}");
    // `cargo check --target <linux triple>` from another host type-checks without compiling C.
    if env::var("FIN_VPX_CHECK_ONLY").as_deref() == Ok("1") {
        return;
    }
    let changelog = fs::read_to_string(root.join("CHANGELOG")).unwrap_or_else(|_| {
        panic!(
            "libvpx sources are missing at {}: run `git submodule update --init --depth 1 third_party/libvpx`",
            root.display()
        )
    });
    if let Err(why) = version::check(&changelog) {
        panic!("{why}");
    }
    let target = env::var("TARGET").expect("cargo sets it");
    assert!(
        version::TARGETS.contains(&target.as_str()),
        "fin-vpx-sys has no libvpx configuration for {target} (one of {:?}): run \
         `node scripts/gen-vpx-config.mjs --target {target}` after adding it to the script",
        version::TARGETS
    );
    let config = manifest.join("config").join(&target);
    let list = fs::read_to_string(config.join("sources.txt")).expect("config/<target>/sources.txt");
    let x86_64 = target.starts_with("x86_64");

    let base = || {
        let mut b = cc::Build::new();
        b.include(&config)
            .include(manifest.join("config"))
            .include(&root)
            .opt_level(3)
            .debug(false)
            .define("NDEBUG", None)
            .define("_LARGEFILE_SOURCE", None)
            .define("_FILE_OFFSET_BITS", "64")
            .warnings(false)
            .cargo_warnings(false)
            .flag("-std=gnu11")
            .flag("-fvisibility=hidden");
        if x86_64 {
            b.flag("-m64");
        } else {
            b.flag("-march=armv8-a");
        }
        // A ThreadSanitizer build of libvpx's C (the Task 9 race check). Rust stays
        // uninstrumented (no nightly needed). With GCC's TSan on Linux x86_64: build with
        // `--target x86_64-unknown-linux-gnu` and
        // `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=-fsanitize=thread
        // -C link-arg=-fuse-ld=bfd -C link-arg=-Wl,--no-as-needed -C link-arg=<libtsan.so>"`
        // (rust-lld drops the runtime), then run the test binary under `setarch -R` with
        // `LD_PRELOAD=<libtsan.so.2>`. Reports on the test harness's own channels are std's
        // (uninstrumented atomics), not libvpx's.
        if env::var("FIN_VPX_TSAN").as_deref() == Ok("1") {
            b.flag("-fsanitize=thread").flag("-g");
        }
        b
    };

    let mut objects = Vec::new();
    let mut plain = base();
    let mut groups: Vec<(&'static [&'static str], cc::Build)> = Vec::new();
    for f in version::sources(&list) {
        let path = if f == "vpx_config.c" {
            config.join(f)
        } else {
            root.join(f)
        };
        if f.ends_with(".asm") {
            continue;
        }
        assert!(
            f.ends_with(".c"),
            "unexpected source {f} in {target}'s sources.txt"
        );
        let flags = version::intrinsics_flags(f);
        if flags.is_empty() {
            plain.file(path);
        } else if let Some((_, b)) = groups.iter_mut().find(|(g, _)| *g == flags) {
            b.file(path);
        } else {
            let mut b = base();
            let name = flags[0].trim_start_matches("-m").replace('.', "");
            b.out_dir(out.join(format!("isa-{name}")));
            for fl in flags {
                b.flag(fl);
            }
            b.file(path);
            groups.push((flags, b));
        }
    }
    for (_, b) in &groups {
        objects.extend(b.compile_intermediates());
    }
    if x86_64 {
        check_nasm();
        let asm: Vec<&str> = version::sources(&list)
            .into_iter()
            .filter(|f| f.ends_with(".asm"))
            .collect();
        objects.extend(assemble(&root, &config, &asm, &out.join("nasm")));
    }
    plain
        .include(manifest.join("shim"))
        .file(manifest.join("shim/fin_vpx.c"))
        .objects(&objects)
        .compile("vpx");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=m");
}

fn check_nasm() {
    let v = Command::new("nasm")
        .arg("-v")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_else(|| {
            panic!(
                "nasm is needed to build libvpx's x86_64 assembly: install it (Debian/Ubuntu `apt install nasm`)"
            )
        });
    // "NASM version 2.16.03 compiled on …"; libvpx's configure takes nasm 2.14 and later.
    let ver: Vec<u32> = v
        .split_whitespace()
        .nth(2)
        .unwrap_or("")
        .split('.')
        .map_while(|p| p.parse().ok())
        .collect();
    assert!(
        ver.as_slice() >= [2, 14].as_slice(),
        "libvpx needs nasm 2.14 or later; found {}",
        v.trim()
    );
}

/// `nasm -f elf64 -I<config>/ -I<libvpx>/` as libvpx's makefiles run it (`vpx_config.asm` from
/// the configuration, `third_party/x86inc/x86inc.asm` from the submodule).
fn assemble(root: &Path, config: &Path, files: &[&str], dir: &Path) -> Vec<PathBuf> {
    fs::create_dir_all(dir).expect("OUT_DIR is writable");
    let inc = |p: &Path| format!("{}{}", p.display(), std::path::MAIN_SEPARATOR);
    let mut objs = Vec::new();
    for f in files {
        let src = root.join(f);
        let obj = dir.join(f.replace('/', "_")).with_extension("o");
        let status = Command::new("nasm")
            .args(["-f", "elf64"])
            .arg(format!("-I{}", inc(config)))
            .arg(format!("-I{}", inc(root)))
            .arg(&src)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("nasm runs");
        assert!(status.success(), "nasm failed on {}", src.display());
        objs.push(obj);
    }
    objs
}
