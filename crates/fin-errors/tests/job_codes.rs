//! Every code a job can end with declares the job relays' keys (#323 Task 4c review B1, B2):
//! `fin render` adds the `job` id to the error a `media.render` job ends with
//! (`render_follow.rs`), and the GPU re-probe does too (`media/frames.ts`); a media probe's
//! caller adds the `asset` (`scrubPath` in `media/proxy.ts`); the media worker puts a raised
//! error's `fix` in its details (fin-workers' `job_error`). A typed row refuses a key it does
//! not declare, so each of those rows declares all three.
//!
//! A code a job can end with is taken to be a catalogue code whose literal stands in the non-test
//! sources of what runs a job: the worker (`fin-workers` and every crate it links by path), the
//! prepare and the commit of a media kind (fin-node's `media/`, the store it reads revs from) and
//! the server's job engine and kinds (`apps/finisherd/src/{jobs,media}`, and the cold plugin job's
//! `plugins/host/cold.ts`, and the model choice's errors the analyze kind ends a job with,
//! `analysis/model-choice.ts`, 8C Task 29). Any literal counts (a code matched on as well as raised): a row taking
//! the keys it never gets costs nothing, one refusing a key it does get fails strict mode.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fin_errors::{catalogue, entries};
use serde_json::Value;

/// The keys the job relays add.
const RELAYED: [&str; 3] = ["job", "asset", "fix"];

/// Beside the worker's crates: the host side of a job.
const HOST: [&str; 6] = [
    "crates/fin-node/src/media",
    "crates/fin-store/src",
    "apps/finisherd/src/jobs",
    "apps/finisherd/src/media",
    "apps/finisherd/src/plugins/host/cold.ts",
    "apps/finisherd/src/analysis/model-choice.ts",
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `rel` (a `path` of a manifest in `crates/<from>`) as a directory under `crates/`, resolved
/// lexically: a crate below another (a fixture, `fin-plugin-test/fixtures/codec-echo`) names
/// its dependencies relative to its own directory.
fn resolve(from: &str, rel: &str) -> String {
    assert!(!rel.starts_with('/'), "{from}: {rel} is not relative");
    let mut parts: Vec<&str> = from.split('/').collect();
    for part in rel.split('/') {
        match part {
            ".." => {
                parts
                    .pop()
                    .unwrap_or_else(|| panic!("{from}: {rel} leaves crates/"));
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    assert!(!parts.is_empty(), "{from}: {rel} leaves crates/");
    parts.join("/")
}

/// The crates the crate in `crates/<name>` links by path (`[dependencies]` and target
/// dependencies, not dev or build), as directories under `crates/`.
fn path_deps(name: &str) -> Vec<String> {
    let toml = std::fs::read_to_string(repo().join("crates").join(name).join("Cargo.toml"))
        .unwrap_or_else(|e| panic!("{name}/Cargo.toml: {e}"));
    let mut linked = false;
    let mut out = Vec::new();
    for line in toml.lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            linked = line == "[dependencies]"
                || (line.starts_with("[target.") && line.ends_with(".dependencies]"));
            continue;
        }
        if let (true, Some(at)) = (linked, line.find("path = \"")) {
            let rest = &line[at + "path = \"".len()..];
            out.push(resolve(name, &rest[..rest.find('"').unwrap()]));
        }
    }
    out
}

/// `fin-workers` and every crate it links by path, transitively.
fn worker_crates() -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec!["fin-workers".to_string()];
    while let Some(name) = queue.pop() {
        if seen.insert(name.clone()) {
            queue.extend(path_deps(&name));
        }
    }
    seen
}

#[test]
fn path_dependencies_resolve_from_each_crate() {
    assert_eq!(resolve("fin-workers", "../fin-jobs"), "fin-jobs");
    assert_eq!(
        resolve(
            "fin-plugin-test/fixtures/codec-echo",
            "../../../fin-plugin-sdk"
        ),
        "fin-plugin-sdk"
    );
    let crates = worker_crates();
    for c in [
        "fin-plugin-api",
        "fin-plugin-test/fixtures/codec-echo",
        "fin-plugin-sdk",
    ] {
        assert!(crates.contains(c), "{c}: {crates:?}");
    }
}

/// Crates the worker links for one module only, scanned in that module alone. The worker uses
/// `fin-plugin-api` for the codec protocol (`media/codec_plugin`, plan 8H Task 28): its
/// manifest, UI and command validators never run in a worker, and a codec helper's own error
/// code reaches a job only inside `HELPER_FAILED {helper, code}`.
/// [`the_worker_uses_only_the_scanned_part_of_a_partial_crate`] keeps that true.
const PARTIAL: [(&str, &[&str]); 1] = [("fin-plugin-api", &["src/protocol/codec.rs"])];

/// What the worker may name of a [`PARTIAL`] crate: the scanned module, `CodecSession`
/// (re-exported from it), and `PluginError`, which the worker only carries as a reply's error
/// shape, wrapped in `HELPER_FAILED` before a job ends with it.
const PARTIAL_USES: [&str; 3] = [
    "fin_plugin_api::protocol::codec",
    "fin_plugin_api::protocol::PluginError",
    "fin_plugin_api::protocol::CodecSession",
];

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Where `name` stands in `text` as a whole identifier.
fn ident_at<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |&at| {
            let before = text[..at].bytes().next_back();
            let after = text[at + name.len()..].bytes().next();
            !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
        })
}

/// `line` (from a `fin_plugin_api` on) starts with a whole [`PARTIAL_USES`] path.
fn allowed(line: &str) -> bool {
    PARTIAL_USES.iter().any(|u| {
        line.strip_prefix(u)
            .is_some_and(|rest| !rest.bytes().next().is_some_and(is_ident))
    })
}

/// A worker crate linking `fin-plugin-api` names only [`PARTIAL_USES`] of it, and none but the
/// codec-echo fixture links `fin-plugin-sdk` (itself a plugin's side, never the worker's code).
#[test]
fn the_worker_uses_only_the_scanned_part_of_a_partial_crate() {
    let crates = worker_crates();
    let mut files = Vec::new();
    for c in &crates {
        let deps = path_deps(c);
        if c != "fin-plugin-test/fixtures/codec-echo" {
            assert!(
                !deps.iter().any(|d| d == "fin-plugin-sdk"),
                "{c} links fin-plugin-sdk: job_codes scans it in full only behind the fixture"
            );
        }
        if c != "fin-plugin-sdk" && deps.iter().any(|d| d == "fin-plugin-api") {
            sources(&repo().join("crates").join(c).join("src"), &mut files);
        }
    }
    let mut seen = 0;
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        for at in ident_at(&text, "fin_plugin_api") {
            let line = text[at..].lines().next().unwrap_or("");
            assert!(
                allowed(line),
                "{}: `{line}` uses more of fin-plugin-api than job_codes scans (PARTIAL)",
                f.display()
            );
            seen += 1;
        }
    }
    assert!(
        seen > 0,
        "the worker no longer uses fin-plugin-api: drop it from PARTIAL"
    );
}

#[test]
fn a_partial_use_matches_whole_identifiers_only() {
    let text = "use fin_plugin_api as api; my_fin_plugin_api::x; fin_plugin_api::protocol::codec";
    assert_eq!(ident_at(text, "fin_plugin_api").count(), 2);
    assert!(allowed("fin_plugin_api::protocol::codec::{"));
    assert!(allowed("fin_plugin_api::protocol::PluginError;"));
    assert!(!allowed("fin_plugin_api::protocol::codec_extra::X"));
    assert!(!allowed("fin_plugin_api::protocol::PluginErrorExt"));
    assert!(!allowed("fin_plugin_api as api;"));
}

fn is_test(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with("_tests.rs")
        || name.ends_with("_test.rs")
        || name == "tests.rs"
        || name.contains(".test.")
        || path.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("test" | "tests" | "generated" | "benches" | "examples" | "node_modules")
            )
        })
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read {
        let path = entry.unwrap().path();
        if is_test(&path) {
            continue;
        }
        if path.is_dir() {
            sources(&path, out);
        } else if matches!(path.extension().and_then(|e| e.to_str()), Some("rs" | "ts")) {
            out.push(path);
        }
    }
}

/// The code-shaped literals of `text` before its first inline `#[cfg(test)]` module (they close
/// files). An out-of-line `mod tests;` declaration does not end the scan.
fn literals(text: &str) -> BTreeSet<String> {
    let inline = text.match_indices("#[cfg(test)]\nmod ").find(|&(at, _)| {
        text[at..]
            .lines()
            .nth(1)
            .is_some_and(|l| l.trim_end().ends_with('{'))
    });
    let text = inline.map_or(text, |(at, _)| &text[..at]);
    text.split('"')
        .skip(1)
        .step_by(2)
        .filter(|s| {
            s.len() >= 3
                && s.starts_with(|c: char| c.is_ascii_uppercase())
                && s.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
        .map(str::to_string)
        .collect()
}

/// Each catalogue code a job can end with, with a file it stands in.
fn job_codes() -> BTreeMap<String, String> {
    let root = repo();
    let mut dirs: Vec<PathBuf> = worker_crates()
        .iter()
        .flat_map(|c| match PARTIAL.iter().find(|(name, _)| name == c) {
            Some((_, parts)) => parts
                .iter()
                .map(|p| root.join("crates").join(c).join(p))
                .collect(),
            None => vec![root.join("crates").join(c).join("src")],
        })
        .collect();
    dirs.extend(HOST.iter().map(|d| root.join(d)));
    let mut files = Vec::new();
    for d in &dirs {
        assert!(d.exists(), "{} is gone: update the scope", d.display());
        if d.is_file() {
            files.push(d.clone());
        } else {
            sources(d, &mut files);
        }
    }
    let known: BTreeSet<&str> = entries().map(|e| e.code).collect();
    let mut out = BTreeMap::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        for code in literals(&text) {
            if known.contains(code.as_str()) {
                let at = f.strip_prefix(&root).unwrap().display().to_string();
                out.entry(code).or_insert(at);
            }
        }
    }
    out
}

/// The keys a typed row's details declare (its `$defs` entry's `properties`).
fn declared(cat: &Value, details: &Value) -> BTreeSet<String> {
    let schema = match details["$ref"].as_str() {
        Some(r) => &cat["$defs"][r.rsplit('/').next().unwrap()],
        None => details,
    };
    schema["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

#[test]
fn every_code_a_job_can_end_with_declares_the_relayed_keys() {
    let cat = catalogue();
    let rows: BTreeMap<&str, &Value> = cat["codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["code"].as_str().unwrap(), &r["details"]))
        .collect();
    let codes = job_codes();
    // The scan sees the render's own refusals; an empty or tiny set is a broken scan.
    for code in [
        "ORIGINALS_MISSING",
        "AUDIO_EFFECT_UNAVAILABLE",
        "REV_UNAVAILABLE",
    ] {
        assert!(codes.contains_key(code), "the scan misses {code}");
    }
    let mut missing = Vec::new();
    for (code, file) in &codes {
        let row = entries().find(|e| e.code == code).unwrap();
        if row.open {
            continue;
        }
        let keys = declared(&cat, rows[code.as_str()]);
        let lacks: Vec<&str> = RELAYED.into_iter().filter(|k| !keys.contains(*k)).collect();
        if !lacks.is_empty() {
            missing.push(format!("{code} lacks {} (in {file})", lacks.join(", ")));
        }
    }
    assert!(
        missing.is_empty(),
        "codes a job can end with must declare job, asset and fix optional:\n{}",
        missing.join("\n")
    );
}

/// The relays' shapes pass strict mode: `fin render`'s `job` on the export's first refusal, the
/// worker's `fix` on a skipped audio effect, `scrubPath`'s `asset` on a full queue.
#[test]
fn relayed_details_pass_their_rows() {
    let check = |code: &str, details: Value| {
        let row = entries().find(|e| e.code == code).unwrap();
        (row.check)(&details).unwrap_or_else(|e| panic!("{code} {details}: {e}"));
    };
    check(
        "ORIGINALS_MISSING",
        serde_json::json!({ "assets": [{ "asset": "a1", "reason": "missing" }], "job": "01J" }),
    );
    check(
        "AUDIO_EFFECT_UNAVAILABLE",
        serde_json::json!({
            "items": [{ "item": "i1", "effect": "e1", "kind": "reverb2" }],
            "fix": "update finisher, or remove or disable the effect",
            "job": "01J",
        }),
    );
    check(
        "JOB_QUEUE_FULL",
        serde_json::json!({ "limit": 64, "asset": "a1" }),
    );
}
