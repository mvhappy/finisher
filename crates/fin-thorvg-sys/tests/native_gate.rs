//! The native build gate's thorvg entry (`third_party/native.json`, checked in full by
//! `scripts/check-native-deps.mjs`): this crate, the submodule at the pinned commit, the licence
//! expression, and the BLAKE3 of every licence-bearing file it compiles as the submodule has it.

use std::path::Path;
use std::process::Command;

const COMMIT: &str = "589bc4120f2097fb1b135e552c2ef39f6581612b";

/// The files whose texts carry the licences of what `build.rs` compiles: thorvg's own, RapidJSON
/// (header-only, MIT), LodePNG (Zlib), jpgd (public domain), the FreeType-derived scan converter
/// (FTL) and the MPL-2.0 easing curve.
const LICENCE_FILES: &[&str] = &[
    "LICENSE",
    "src/loaders/lottie/rapidjson/LICENSE",
    "src/loaders/png/tvgLodePng.cpp",
    "src/loaders/png/tvgLodePngUtil.cpp",
    "src/loaders/jpg/tvgJpgd.cpp",
    "src/renderer/cpu_engine/tvgSwRle.cpp",
    "src/loaders/lottie/tvgLottieInterpolator.cpp",
];

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// CR LF folded to LF, as `scripts/check-native-deps.mjs` hashes (Git for Windows checks a
/// submodule's text out with CRLF). A lone CR is kept.
fn lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            continue;
        }
        out.push(b);
    }
    out
}

#[test]
fn native_gate_lists_thorvg() {
    let text = std::fs::read_to_string(repo().join("third_party/native.json")).unwrap();
    let native: serde_json::Value = serde_json::from_str(&text).unwrap();
    let l = native["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "thorvg")
        .expect("third_party/native.json lists thorvg");
    assert_eq!(l["package"], "fin-thorvg-sys");
    assert_eq!(l["path"], "third_party/thorvg");
    assert_eq!(l["tag"], format!("v{}", fin_thorvg_sys::VERSION));
    assert_eq!(l["commit"], COMMIT);
    assert_eq!(
        l["license"],
        "MIT AND Zlib AND FTL AND MPL-2.0 AND (LicenseRef-Public-Domain OR Apache-2.0)"
    );
    let files = l["files"].as_object().unwrap();
    assert_eq!(files.len(), LICENCE_FILES.len(), "{files:?}");
    for f in LICENCE_FILES {
        let bytes = std::fs::read(repo().join("third_party/thorvg").join(f)).unwrap();
        assert_eq!(
            files[*f],
            blake3::hash(&lf(&bytes)).to_hex().as_str(),
            "{f} changed: re-review its licence and update the hash"
        );
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(repo())
        .args(["ls-files", "--stage", "third_party/thorvg"])
        .output()
        .unwrap();
    let tree = String::from_utf8_lossy(&out.stdout);
    if out.status.success() && !tree.trim().is_empty() {
        assert!(tree.contains(COMMIT), "{tree}");
    }
}
