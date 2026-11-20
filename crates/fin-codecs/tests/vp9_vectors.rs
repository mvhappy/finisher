//! The libvpx VP9 test vectors under `tests/data/vp9/` (6B-2 Decision 18): each file is the
//! one libvpx v1.17.0's `test/test-data.sha1` names (`SHA1SUMS` is that file's lines for them),
//! each `.webm` has its `.md5` (the per-frame MD5s of libvpx's decode, the VP9 T3 reference on
//! Windows where libvpx is not built), and together they are at most 2 MiB.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use sha1::{Digest, Sha1};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9")
}

/// `SHA1SUMS`: libvpx's `test-data.sha1` lines (`<sha1> *<file>`) for the committed files.
fn sums() -> Vec<(String, String)> {
    let text = fs::read_to_string(dir().join("SHA1SUMS")).expect("SHA1SUMS");
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let (sum, name) = l
                .split_once(" *")
                .unwrap_or_else(|| panic!("bad line {l:?}"));
            (name.to_string(), sum.to_string())
        })
        .collect()
}

fn data_files() -> BTreeSet<String> {
    fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".webm") || n.ends_with(".md5"))
        .collect()
}

#[test]
fn vectors_match_libvpx_sha1() {
    let sums = sums();
    assert!(sums.len() >= 24, "{} entries", sums.len());
    for (name, want) in &sums {
        let bytes = fs::read(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let got: String = Sha1::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            &got, want,
            "{name} differs from libvpx v1.17.0's test-data.sha1"
        );
    }
    // Every committed vector and md5 is listed, and every `.webm` has its `.md5`.
    let listed: BTreeSet<String> = sums.iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(listed, data_files());
    for n in &listed {
        if let Some(stem) = n.strip_suffix(".webm") {
            assert!(
                listed.contains(&format!("{stem}.webm.md5")),
                "{n} has no .md5"
            );
        }
    }
}

#[test]
fn vectors_cover_the_planned_cases_within_budget() {
    let files = data_files();
    let has = |part: &str| {
        files
            .iter()
            .any(|n| n.contains(part) && n.ends_with(".webm"))
    };
    for part in [
        "show-existing-frame",
        "intra-only",
        "resize_inter",
        "big_superframe",
        "-size-",                 // odd and tiny sizes
        "vp92-2-20-10bit-yuv420", // profile 2, 10-bit
        "vp91-2-04-yuv444",       // profile 1, 4:4:4 (for the refusal)
    ] {
        assert!(has(part), "no vector for {part}");
    }
    let total: u64 = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    assert!(total <= 2 << 20, "{total} bytes of vectors (budget 2 MiB)");
    // Provenance and licence sit beside them.
    let readme = fs::read_to_string(dir().join("README.md")).expect("README.md");
    assert!(readme.contains("BSD-3-Clause") && readme.contains("v1.17.0"));
}

#[test]
fn md5_files_list_one_hash_per_frame() {
    for n in data_files().iter().filter(|n| n.ends_with(".md5")) {
        let text = fs::read_to_string(dir().join(n)).unwrap();
        let mut frames = 0;
        for l in text.lines() {
            let (h, name) = l.split_once("  ").unwrap_or_else(|| panic!("{n}: {l:?}"));
            assert!(
                h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()),
                "{n}: {l:?}"
            );
            assert!(name.contains(".i4"), "{n}: {l:?}"); // .i420, .i444, …
            frames += 1;
        }
        assert!(frames > 0, "{n} is empty");
    }
}
