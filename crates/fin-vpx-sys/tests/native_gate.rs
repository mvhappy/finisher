//! The native build gate's libvpx entry (`third_party/native.json`, checked in full by
//! `scripts/check-native-deps.mjs`): this crate, the submodule at tag v1.17.0's commit (6B-2
//! plan "Dependency and licence checks"), BSD-3-Clause with the WebM patent grant, and the
//! licence files' BLAKE3 as the submodule has them. Runs on every host (the files are data).

use std::path::Path;
use std::process::Command;

const COMMIT: &str = "6df3ec34557879fff673706f4a1d9fbd0f3a6f0e";

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// The bytes with CRLF line ends read as LF (a Windows checkout of a submodule has CRLF ends;
/// `scripts/check-native-deps.mjs` does the same).
fn lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (i, &b) in bytes.iter().enumerate() {
        if !(b == b'\r' && bytes.get(i + 1) == Some(&b'\n')) {
            out.push(b);
        }
    }
    out
}

#[test]
fn native_gate_lists_libvpx() {
    let text = std::fs::read_to_string(repo().join("third_party/native.json")).unwrap();
    let native: serde_json::Value = serde_json::from_str(&text).unwrap();
    let l = native["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "libvpx")
        .expect("third_party/native.json lists libvpx");
    assert_eq!(l["package"], "fin-vpx-sys");
    assert_eq!(l["path"], "third_party/libvpx");
    assert_eq!(l["tag"], "v1.17.0");
    assert_eq!(l["commit"], COMMIT);
    assert_eq!(l["license"], "BSD-3-Clause AND ISC");
    assert_eq!(l["patents"], "WebM-Patent-Grant");
    let files = l["files"].as_object().unwrap();
    for f in ["LICENSE", "PATENTS", "third_party/x86inc/LICENSE"] {
        assert!(files.contains_key(f), "{f}");
    }
    let vpx = repo().join("third_party/libvpx");
    if vpx.join("LICENSE").exists() {
        for (f, want) in files {
            let bytes = std::fs::read(vpx.join(f)).unwrap();
            assert_eq!(
                want,
                blake3::hash(&lf(&bytes)).to_hex().as_str(),
                "{f} changed: re-review it and update the hash"
            );
        }
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(repo())
        .args(["ls-files", "--stage", "third_party/libvpx"])
        .output()
        .unwrap();
    let tree = String::from_utf8_lossy(&out.stdout);
    if out.status.success() && !tree.trim().is_empty() {
        assert!(tree.contains(COMMIT), "{tree}");
    }
}

/// `.gitmodules` names the upstream repository, shallow like the other codec submodules.
#[test]
fn the_submodule_is_upstream_libvpx() {
    let text = std::fs::read_to_string(repo().join(".gitmodules")).unwrap();
    let section: Vec<&str> = text
        .split("[submodule")
        .find(|s| s.contains("path = third_party/libvpx"))
        .expect(".gitmodules lists third_party/libvpx")
        .lines()
        .map(str::trim)
        .collect();
    assert!(
        section.contains(&"url = https://github.com/webmproject/libvpx"),
        "{section:?}"
    );
    assert!(section.contains(&"shallow = true"), "{section:?}");
}
