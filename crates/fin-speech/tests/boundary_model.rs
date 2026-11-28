//! The shipped boundary models (plan 8C Task 24, Decision 25): the retrained start corrector
//! `data/boundary-start-v1.bin` and the end candidate `data/boundary-end-v1.bin` of the bundled
//! `@finisher/speech` package parse as `FINGBT1` files of this crate's feature set, stay under
//! 1 MiB, and give literal offsets on fixed feature vectors (A0: the same bits on every target).
//!
//! The vectors are generated in code ([`vectors`]): each feature drawn from a plausible range
//! for its kind by a fixed linear congruential sequence, so the trees see varied paths without a
//! media file. A retrained model changes the literals below in the same commit as the file.

// Reads the committed model files by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;

use fin_speech::boundary::Boundary;
use fin_speech::boundary::features::{FEATURE_COUNT, FEATURE_NAMES, FEATURE_SET_HASH, Features};
use fin_speech::boundary::gbt::Model;
use fin_speech::boundary::rules::correction_ms;

const START: &str = "boundary-start-v1.bin";
const END: &str = "boundary-end-v1.bin";

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/plugins/bundled/speech/data")
        .join(name)
}

fn bytes(name: &str) -> Vec<u8> {
    let path = data(name);
    std::fs::read(&path)
        .unwrap_or_else(|e| panic!("the shipped model {} is missing: {e}", path.display()))
}

fn model(name: &str, target: Boundary) -> Model {
    Model::parse_for(&bytes(name), target, name).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// `(min, max)` of a feature by its name's kind.
fn range(name: &str) -> (f64, f64) {
    match name {
        n if n.starts_with("ctc_edge_run") => (1.0, 9.0),
        n if n.starts_with("ctc_") => (0.0, 1.0),
        n if n.starts_with("mel_") => (-9.0, 1.5),
        n if n.starts_with("edge_") && n.ends_with("_ms") => (-100.0, 100.0),
        n if n.starts_with("edge_") => (-3.0, 3.0),
        n if n.starts_with("pause_") => (0.0, 600.0),
        "letter_edge_id" => (5.0, 32.0),
        n if n.starts_with("letter_") => (0.0, 8.0),
        "word_letters" => (1.0, 13.0),
        "word_span_ms" => (40.0, 900.0),
        n => panic!("no range for feature {n}"),
    }
}

/// Eight fixed vectors; integer-valued features (runs, letters, ids, classes) are whole.
fn vectors() -> Vec<Features> {
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..8)
        .map(|_| {
            let mut v = [0f32; FEATURE_COUNT];
            for (i, name) in FEATURE_NAMES.iter().enumerate() {
                let (lo, hi) = range(name);
                let x = lo + (hi - lo) * next();
                let whole = name.starts_with("letter_")
                    || name.starts_with("ctc_edge_run")
                    || *name == "word_letters";
                v[i] = if whole { x.floor() as f32 } else { x as f32 };
            }
            Features(v)
        })
        .collect()
}

#[test]
fn shipped_model_parses_and_matches_feature_hash() {
    for (name, target) in [(START, Boundary::Start), (END, Boundary::End)] {
        let b = bytes(name);
        assert_eq!(&b[..8], b"FINGBT1\0", "{name}: magic");
        let hash = u64::from_le_bytes(b[8..16].try_into().unwrap());
        assert_eq!(hash, FEATURE_SET_HASH, "{name}: feature-set hash");
        let m = model(name, target);
        assert_eq!(m.target(), target, "{name}: target");
        assert!(m.trees() > 0, "{name}: no trees");
        // One meaning per file: re-encoding gives the same bytes.
        assert_eq!(m.to_bytes(), b, "{name}: not canonical");
    }
}

#[test]
fn shipped_model_size_under_1mib() {
    for name in [START, END] {
        let n = bytes(name).len();
        assert!(n < 1 << 20, "{name} is {n} bytes");
    }
}

/// `(predict bits, correction ms)` per vector: the `f64` bits of `Model::predict` and
/// `rules::correction_ms` (rounded, clamped to ±200 ms).
const EXPECTED_START: [(u64, i64); 8] = [
    (0xc0553f2006a79000, -85),
    (0xc060168056c7e000, -129),
    (0xc051d9369b800000, -71),
    (0xc05eb38eb4d37000, -123),
    (0xc05a7584c07ae000, -106),
    (0xc0584f09bf658000, -97),
    (0xc05830ddaeb03000, -97),
    (0xc055073797cf4000, -84),
];
const EXPECTED_END: [(u64, i64); 8] = [
    (0x4042a9e2cd420000, 37),
    (0xc03dbcb0dcedc000, -30),
    (0xc0327d55650a0000, -18),
    (0x3fe123162f100000, 1),
    (0xc03ef96ad9780000, -31),
    (0x4027037802b78000, 12),
    (0x4034c6e548794000, 21),
    (0xc0219b812f140000, -9),
];

#[test]
fn a0_shipped_model_predictions() {
    let vs = vectors();
    for (name, target, want) in [
        (START, Boundary::Start, EXPECTED_START),
        (END, Boundary::End, EXPECTED_END),
    ] {
        let m = model(name, target);
        let got: Vec<(u64, i64)> = vs
            .iter()
            .map(|f| (m.predict(f).to_bits(), correction_ms(&m, f)))
            .collect();
        assert_eq!(got, want, "{name}: {got:?}");
    }
}
