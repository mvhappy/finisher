//! Fonts for the browser (6F Task 5, Decision 18): `FetchedFonts` holds the pinned files the
//! client fetched through `fonts.url`, refuses bytes whose SHA-256 is not the one asked for, and
//! measures captions exactly as `fin-text` does over the server's font cache.
//!
//! `tests/golden/fonts.json` holds the 4C caption case with its pins moved to generated test
//! fonts, those fonts (base64) and the measured plan hashes: checked here against `fin_core` with
//! `fin-text` over a `fin-fonts` cache natively, and by `tests/node/t0.mjs` against the wasm build
//! in Node. `FIN_WASM_FONTS_BLESS=1` rewrites it after review (refused under `CI`).
#![cfg(all(feature = "main", not(target_arch = "wasm32")))]

use std::path::Path;
use std::sync::Arc;

use fin_core::eval::eval_frame;
use fin_core::{Project, Rational, upcast_snapshot};
use fin_fonts::{FontCache, sha256_hex};
use fin_text::FontBytes;
use fin_wasm::core::fonts::FetchedFonts;
use fin_wasm::core::session::{Session, plan_hash};
use serde_json::{Value, json};

const CORPUS: &str = "../fin-core/tests/eval_corpus";
const CASE: &str = "17-captions";
const GOLDEN: &str = "tests/golden/fonts.json";
/// The case's own frames: captions in Latin, in Hebrew (the fallback), and none.
const TIMES: [&str; 8] = ["0", "1/4", "3/4", "2", "3", "7/2", "5", "69/10"];

fn r(s: &str) -> Rational {
    s.parse().unwrap()
}

#[test]
fn fetched_font_sha_mismatch_refused() {
    let sans = fin_testfonts::test_sans();
    let rtl = fin_testfonts::test_rtl();
    let (good, other) = (sha256_hex(&sans), sha256_hex(&rtl));
    let mut f = FetchedFonts::new();

    // Bytes under another file's SHA-256: refused, nothing kept.
    let e = f.insert(&other, sans.clone()).unwrap_err();
    assert_eq!(e.code, "FONT_FETCH_FAILED", "{e:?}");
    assert_eq!(
        e.details,
        json!({ "sha256": other, "got": good, "reason": "hashMismatch" })
    );
    assert!(
        e.fix.as_deref().is_some_and(|f| f.contains("fonts.url")),
        "{e:?}"
    );
    assert!(f.is_empty());
    assert!(f.get(&other).is_none());

    // A name that is not a SHA-256 in lowercase hex: refused before anything is hashed.
    for bad in [
        good.to_uppercase(),
        good[..63].to_string(),
        format!("{good}0"),
        String::new(),
    ] {
        let e = f.insert(&bad, sans.clone()).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{bad}: {e:?}");
        assert_eq!(e.details["what"], "sha256");
    }
    assert!(f.is_empty());

    // The right bytes: kept and served by that name only.
    f.insert(&good, sans.clone()).unwrap();
    assert_eq!(f.len(), 1);
    assert!(f.has(&good));
    assert_eq!(f.get(&good).as_deref(), Some(&sans[..]));
    assert!(f.get(&other).is_none());
    // Again, the same bytes: a no-op; other bytes under it: refused, the first kept.
    f.insert(&good, sans.clone()).unwrap();
    assert_eq!(
        f.insert(&good, rtl.clone()).unwrap_err().code,
        "FONT_FETCH_FAILED"
    );
    assert_eq!(f.get(&good).as_deref(), Some(&sans[..]));
    assert_eq!(f.len(), 1);
    // A clone shares the bytes and is independent from then on.
    let mut g = f.clone();
    g.insert(&other, rtl.clone()).unwrap();
    assert_eq!((f.len(), g.len()), (1, 2));
    assert_eq!(g.shas().collect::<Vec<_>>().len(), 2);
}

/// fin-text's bytes over the server's font cache, as fin-node's provider reads them.
struct CacheBytes(FontCache);

impl FontBytes for CacheBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256)
    }
}

/// The 4C caption case with `Inter|700|normal` pinned to TestSans and the Hebrew fallback to
/// TestRtl (fin-text measures by the pinned file alone, so the family names stay), and those
/// files by SHA-256.
fn fixture() -> (Value, Vec<(String, Vec<u8>)>) {
    let path = Path::new(CORPUS)
        .join("projects")
        .join(format!("{CASE}.json"));
    let case: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut project = case["project"].clone();
    let mut files = Vec::new();
    for (key, bytes) in [
        ("Inter|700|normal", fin_testfonts::test_sans()),
        ("Noto Sans Hebrew|400|normal", fin_testfonts::test_rtl()),
    ] {
        let pin = &mut project["fonts"]["pins"][key];
        assert!(pin.is_object(), "{CASE} pins {key}");
        let sha = sha256_hex(&bytes);
        pin["sha256"] = json!(sha);
        pin["size"] = json!(bytes.len());
        files.push((sha, bytes));
    }
    (project, files)
}

/// Every caption layer of `plan`: its layout hash (`null` when unmeasured) and why not.
fn captions(plan: &impl serde::Serialize) -> Vec<(Value, Value)> {
    let v = serde_json::to_value(plan).unwrap();
    v["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["kind"] == "caption")
        .map(|l| {
            let c = &l["caption"];
            let layout = if c["layout"].is_null() {
                Value::Null
            } else {
                json!(plan_hash(&c["layout"]))
            };
            (layout, c["unmeasured"].clone())
        })
        .collect()
}

#[test]
fn measure_with_fetched_fonts_equals_native() {
    let (project_json, files) = fixture();
    let project: Project = upcast_snapshot(project_json.clone()).unwrap();

    // Native: fin-text over the server's font cache (`<server-data>/fonts/<sha256>`).
    let dir = tempfile::tempdir().unwrap();
    for (sha, bytes) in &files {
        std::fs::write(dir.path().join(sha), bytes).unwrap();
    }
    let native =
        fin_text::Measurer::new(Arc::new(CacheBytes(FontCache::open_read_only(dir.path()))));

    // The browser: the same files fetched by SHA-256.
    let mut fetched = FetchedFonts::new();
    for (sha, bytes) in &files {
        fetched.insert(sha, bytes.clone()).unwrap();
    }
    let mut s =
        Session::from_snapshot(&serde_json::to_string(&project_json).unwrap(), 1, None).unwrap();
    s.set_fonts(fetched);

    let mut frames = Vec::new();
    let mut engine = None;
    let mut measured = 0;
    for t in TIMES.map(r) {
        let want = eval_frame(&project, "tl1", t, Some(&native)).unwrap();
        let got = s.frame("tl1", t).unwrap();
        assert_eq!(got, want, "t={t}");
        assert_eq!(plan_hash(&got), plan_hash(&want), "t={t}");
        assert_eq!(captions(&got), captions(&want), "t={t}: layout hashes");
        for (layout, unmeasured) in captions(&got) {
            assert!(
                layout.is_string(),
                "t={t}: every caption is measured: {unmeasured}"
            );
            measured += 1;
        }
        if !captions(&got).is_empty() {
            assert!(got.text_engine.is_some(), "t={t}: the engine is named");
            engine = got.text_engine.clone();
        }
        frames.push(json!({ "t": t, "blake3": plan_hash(&got) }));
    }
    assert!(measured >= 4, "the case shows captions ({measured})");

    // Fonts set but a pinned file not fetched: unmeasured exactly as natively without it.
    let (sha0, bytes0) = &files[0];
    let mut partial = FetchedFonts::new();
    partial.insert(sha0, bytes0.clone()).unwrap();
    s.set_fonts(partial);
    let empty = tempfile::tempdir().unwrap();
    std::fs::write(empty.path().join(sha0), bytes0).unwrap();
    let native_partial = fin_text::Measurer::new(Arc::new(CacheBytes(FontCache::open_read_only(
        empty.path(),
    ))));
    for t in TIMES.map(r) {
        let want = eval_frame(&project, "tl1", t, Some(&native_partial)).unwrap();
        assert_eq!(s.frame("tl1", t).unwrap(), want, "t={t}: one file missing");
    }

    // The golden the Node run reads.
    let golden = json!({
        "note": "6F Task 5: written by `FIN_WASM_FONTS_BLESS=1 cargo test -p fin-wasm --test fonts`; the 4C caption case with its pins on generated test fonts (bytes base64) and its measured plan hashes",
        "case": CASE,
        "timeline": "tl1",
        "textEngine": engine,
        "project": project_json,
        "fonts": files.iter().map(|(sha, b)| json!({ "sha256": sha, "bytes": base64(b) })).collect::<Vec<_>>(),
        "frames": frames,
    });
    if bless() {
        std::fs::write(
            GOLDEN,
            serde_json::to_string_pretty(&golden).unwrap() + "\n",
        )
        .unwrap();
    }
    let want: Value = serde_json::from_str(
        &std::fs::read_to_string(GOLDEN)
            .expect("tests/golden/fonts.json (FIN_WASM_FONTS_BLESS=1 writes it)"),
    )
    .unwrap();
    assert!(golden == want, "{}", stale(&golden, &want));
}

/// Why the golden is stale: the keys that differ and, when the frames do, what became of the text
/// engine the golden was blessed under. A changed engine (a `FIN_TEXT_REVISION` or
/// shaping-dependency bump) moves every measured hash by itself, but can coincide with a real
/// change, so the message never calls the frames expected.
fn stale(golden: &Value, want: &Value) -> String {
    let keys = golden
        .as_object()
        .unwrap()
        .keys()
        .chain(want.as_object().into_iter().flat_map(|o| o.keys()))
        .filter(|k| golden.get(k.as_str()) != want.get(k.as_str()))
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    let mut why = format!("tests/golden/fonts.json is stale ({keys:?} differ)");
    if keys.contains("frames") {
        let now = &golden["textEngine"];
        why += &match want.get("textEngine") {
            None => format!(
                "; the golden names no text engine (blessed before it recorded one), now {now}: find why the frames differ"
            ),
            Some(was) if was == now => format!(
                "; the text engine is unchanged ({now}), so the plans themselves changed: find the cause before blessing"
            ),
            Some(was) => format!(
                "; the text engine changed (was {was}, now {now}), which moves every measured hash: check the frames differ for no other reason"
            ),
        };
    }
    why + ": FIN_WASM_FONTS_BLESS=1 after review"
}

fn bless() -> bool {
    let bless = std::env::var("FIN_WASM_FONTS_BLESS").is_ok_and(|v| v == "1");
    assert!(
        !(bless && std::env::var_os("CI").is_some()),
        "FIN_WASM_FONTS_BLESS is refused under CI: bless locally after review and commit"
    );
    bless
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}
