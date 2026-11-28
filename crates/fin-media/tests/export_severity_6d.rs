//! 6E Decision 1 / Task 19: the export severity table classes every skip code 6D can emit.
//!
//! 6D keeps no list of its codes, so the list is collected from its sources: every catalogue
//! code (`fin_errors::find`) named as a string literal in the picture provider's modules
//! (`fin-workers/src/media/{pictures,sources,images,svgs,lotties,lottie_sizes,captions_src,
//! mattes,luts}.rs`), in the compositor (`fin-compositor/src`, its stages, groups, mattes and
//! transitions), and in the crates those modules draw with (`fin-graphics`, `fin-captions`).
//! Each must be in `severity::WARN` or `severity::REFUSE` by name (an unknown code refuses
//! anyway, but a new 6D code must be classed on purpose), except the codes that end a frame
//! instead of skipping a layer ([`NOT_SKIPS`]: the job fails with them, never through the table).

#![cfg(not(target_os = "wasi"))]
// Reads this repository's sources by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use fin_media::export::severity;

/// Codes these sources raise that are a frame's or a job's failure, never a layer's skip.
const NOT_SKIPS: &[&str] = &[
    // The device, the compositor's own bug guards and its request checks.
    "GPU_UNAVAILABLE",
    "GPU_OUT_OF_MEMORY",
    "GPU_DEVICE_LOST",
    "INTERNAL",
    "INVALID_OP",
    "INVALID_RANGE",
    "INVALID_REQUEST",
    // The browser compositor's canvas and argument checks (6F Tasks 8-9: `device_web.rs`,
    // `surface.rs`): the frame's failure, never a layer's skip.
    "INVALID_ARGUMENT",
    // A caption whose glyphs are not the plan's fails the look or export (6D Decision 18).
    "PLAN_MISMATCH",
    // A decode cut short by a cancel is the job's (`#555`).
    "JOB_CANCELLED",
];

const WORKER_MODULES: &[&str] = &[
    "pictures",
    "sources",
    "images",
    "svgs",
    "lotties",
    "lottie_sizes",
    "captions_src",
    "mattes",
    "luts",
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Every upper-case string literal of `src` that is a catalogue code.
fn codes_in(src: &str, out: &mut BTreeSet<String>) {
    for (i, _) in src.match_indices('"') {
        let rest = &src[i + 1..];
        let end = rest
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .unwrap_or(rest.len());
        let word = &rest[..end];
        if end > 2 && rest[end..].starts_with('"') && fin_errors::find(word).is_some() {
            out.insert(word.to_string());
        }
    }
}

#[test]
fn severity_covers_every_6d_code() {
    let root = crates();
    let mut files: Vec<PathBuf> = WORKER_MODULES
        .iter()
        .map(|m| root.join(format!("fin-workers/src/media/{m}.rs")))
        .collect();
    for c in ["fin-compositor/src", "fin-graphics/src", "fin-captions/src"] {
        rust_files(&root.join(c), &mut files);
    }
    let mut codes = BTreeSet::new();
    for f in &files {
        codes_in(&fs::read_to_string(f).unwrap(), &mut codes);
    }
    // The collection sees the codes 6D is known to skip with.
    for known in [
        "LAYER_UNAVAILABLE",
        "MATTE_MISSING",
        "LUT_INVALID",
        "TEMPLATE_INVALID",
        "TEMPLATE_UNCHECKED",
        "MEDIA_LIMIT",
        "NESTED_CYCLE",
        "COLOUR_PROFILE_UNSUPPORTED",
    ] {
        assert!(codes.contains(known), "{known} not collected: {codes:?}");
    }
    let unclassed: Vec<&String> = codes
        .iter()
        .filter(|c| !NOT_SKIPS.contains(&c.as_str()))
        .filter(|c| {
            !severity::WARN.contains(&c.as_str()) && !severity::REFUSE.contains(&c.as_str())
        })
        .collect();
    assert!(
        unclassed.is_empty(),
        "6D skip codes without an export class (add each to severity::WARN or REFUSE): {unclassed:?}"
    );
}
