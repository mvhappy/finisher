//! The A0 corpus of the speech stages (plan 8C Task 5; Determinism): every case is a function
//! of generated inputs only, and its output hashes to the same BLAKE3 on every OS and on
//! `wasm32-wasip1` (CI runs this file under `wasmtime --dir .`).
//!
//! **The hashes.** `tests/a0/expected.json` holds `speechVersion` (the `SPEECH_VERSION` it was
//! blessed at) and, per case, the BLAKE3 of the case's bytes. `FIN_A0_BLESS=1` rewrites it
//! natively after review (under cargo-nextest with `-j 1`: the cases write one file); it is refused under `CI`, and refused when a blessed hash moves while
//! `fin_speech::SPEECH_VERSION` still equals the blessed one: a change that moves an A0 hash
//! bumps `SPEECH_VERSION` in the same commit (it re-keys every speech artifact), and
//! `scripts/check-a0-history.mjs` walks every commit that touched `expected.json`, so editing
//! or dropping a hash by hand without a bump fails too.
//!
//! Later Batch B tasks add their cases to [`cases`]. A panic aborts on wasm32-wasip1, so the
//! harness shows its message only with `-- --nocapture` (which CI passes).

// Reads the committed corpus file by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::Path;

use fin_speech::SPEECH_VERSION;
use serde_json::{Map, Value, json};

#[path = "a0/assemble.rs"]
mod assemble_case;
#[path = "a0/boundary.rs"]
mod boundary_case;
#[path = "a0/ctc.rs"]
mod ctc_case;
#[path = "a0/features.rs"]
mod features;

const EXPECTED: &str = "tests/a0/expected.json";

/// One corpus case: a name (sorted, numbered by stage) and the bytes it hashes.
type Case = (&'static str, Vec<u8>);

/// Every case, in name order. Inputs are generated in code (no media files).
fn cases() -> Vec<Case> {
    vec![
        ("00-libm-sine-table", libm_sine_table()),
        (
            "07-verbalise-all-languages",
            a0_verbalise::verbalise_all_languages(),
        ),
        ("08-ctc-synthetic", ctc_case::a0_ctc_synthetic()),
        (
            "09-boundary-features",
            boundary_case::a0_boundary_features(),
        ),
        ("09-gbt-predict", boundary_case::a0_gbt_predict()),
        (
            "10-features-whisper-mel-tone-sweep",
            features::a0_whisper_mel_tone_sweep(),
        ),
        (
            "11-features-parakeet-mel-speechlike",
            features::a0_parakeet_mel_speechlike(),
        ),
        ("12-assemble-fixture", assemble_case::a0_assemble_fixture()),
        (
            "13-features-whisper-boundary-rows",
            features::a0_whisper_boundary_rows(),
        ),
    ]
}

/// Task 7's case, `a0_verbalise_all_languages`.
#[path = "a0/verbalise.rs"]
mod a0_verbalise;

/// The seed case: the pinned `libm` transcendentals over a fixed grid, as little-endian `f64`
/// bits. It is the real determinism hazard of every later stage (mel filters, windows, DFT
/// tables), so a platform whose `libm` rounds differently fails here first.
fn libm_sine_table() -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..512u32 {
        let x = f64::from(i) * 0.037_5 - 3.0;
        for v in [
            libm::sin(x),
            libm::cos(x),
            libm::log10(x.abs() + 1.0),
            libm::exp(x * 0.1),
        ] {
            out.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
    out
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn computed() -> BTreeMap<&'static str, String> {
    cases().into_iter().map(|(n, b)| (n, hash(&b))).collect()
}

/// Runs the bless (when asked) once, before any test reads `expected.json`: libtest runs the
/// tests on parallel threads, and a reader must never see the file half-written or stale.
fn read_expected() -> Value {
    static BLESSED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    BLESSED.get_or_init(|| {
        if env_is("FIN_A0_BLESS") && !cfg!(target_os = "wasi") {
            bless(&computed());
        }
    });
    let text = std::fs::read_to_string(Path::new(EXPECTED))
        .unwrap_or_else(|e| panic!("{EXPECTED}: {e} (wasm runners need --dir .)"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{EXPECTED}: {e}"))
}

fn blessed_version(expected: &Value) -> u64 {
    expected["speechVersion"]
        .as_u64()
        .expect("expected.json: `speechVersion`")
}

fn env_is(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == "1")
}

/// Rewrites `expected.json`; refused under CI and when a blessed hash moves under the same
/// `SPEECH_VERSION`.
fn bless(got: &BTreeMap<&'static str, String>) {
    assert!(
        std::env::var_os("CI").is_none(),
        "FIN_A0_BLESS is refused under CI: run it locally after review and commit"
    );
    if let Ok(text) = std::fs::read_to_string(EXPECTED) {
        let old: Value = serde_json::from_str(&text).expect("expected.json parses");
        if blessed_version(&old) == u64::from(SPEECH_VERSION) {
            for (name, h) in got {
                let was = old["cases"][name]["hash"].as_str();
                assert!(
                    was.is_none() || was == Some(h.as_str()),
                    "case {name} moved under SPEECH_VERSION {SPEECH_VERSION}: bump \
                     fin_speech::SPEECH_VERSION in the same commit, then bless"
                );
            }
        }
    }
    let mut cases = Map::new();
    for (name, h) in got {
        cases.insert((*name).to_string(), json!({ "hash": h }));
    }
    let doc = json!({ "speechVersion": SPEECH_VERSION, "cases": cases });
    let text = serde_json::to_string_pretty(&doc).expect("serialises") + "\n";
    // Write beside it, then rename: a reader in another process never sees a truncated file.
    let tmp = format!("{EXPECTED}.tmp");
    std::fs::write(&tmp, text).expect("write expected.json.tmp");
    std::fs::rename(&tmp, EXPECTED).expect("rename expected.json.tmp");
}

/// Every case has a blessed hash and none is stale; an empty corpus fails.
#[test]
fn corpus_is_listed() {
    let got = computed();
    assert!(!got.is_empty(), "the A0 corpus holds no cases");
    let expected = read_expected();
    let listed = expected["cases"]
        .as_object()
        .expect("expected.json: `cases`");
    assert!(
        !listed.is_empty(),
        "{EXPECTED} lists no cases: bless it (FIN_A0_BLESS=1)"
    );
    for name in got.keys() {
        let h = listed.get(*name).and_then(|c| c["hash"].as_str());
        assert!(
            h.is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())),
            "case {name} has no blessed hash in {EXPECTED} (bless with FIN_A0_BLESS=1)"
        );
    }
    let stale: Vec<&String> = listed
        .keys()
        .filter(|k| !got.contains_key(k.as_str()))
        .collect();
    assert!(
        stale.is_empty(),
        "{EXPECTED} lists cases the corpus no longer has: {stale:?}"
    );
}

/// Native and `wasm32-wasip1` runs produce the blessed hashes.
#[test]
fn a0_corpus_matches_expected() {
    let got = computed();
    let expected = read_expected();
    for (name, h) in &got {
        let want = expected["cases"][name]["hash"].as_str();
        assert_eq!(
            want,
            Some(h.as_str()),
            "case {name}: hash differs from {EXPECTED} (a moved hash needs a SPEECH_VERSION bump \
             and a re-bless)"
        );
    }
}

/// `expected.json` was blessed at this `SPEECH_VERSION`: bumping it without re-blessing fails
/// here, and blessing a moved hash without bumping it is refused by the bless.
#[test]
fn a0_hash_change_requires_speech_version_bump() {
    let expected = read_expected();
    assert_eq!(
        blessed_version(&expected),
        u64::from(SPEECH_VERSION),
        "{EXPECTED} was blessed at speechVersion {} but fin_speech::SPEECH_VERSION is \
         {SPEECH_VERSION}: re-bless the A0 corpus (FIN_A0_BLESS=1) in the commit that bumps it",
        blessed_version(&expected)
    );
}
