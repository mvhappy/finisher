//! `fin-text` over the real catalog fonts (4C Decision 39): Arabic joining, bidi, kerning,
//! CJK, emoji (flags, ZWJ and skin-tone sequences) and Ukrainian (with decomposed and
//! stress-marked letters), by SHA-256 from a warmed cache.
//!
//! The cache is the directory `FIN_FONT_CACHE` names (files `<sha256>`, as filled by
//! `cargo run -p fin-fonts --example warm_cache`). Locally the test skips with a notice when
//! the cache, a font, a pin or a golden is absent; with `FIN_REQUIRE_FONTS=1` (CI and the
//! validation hosts) each of those fails instead. `FIN_TEXT_BLESS=1` rewrites the goldens.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::layout_hash;
use common::real::{absent, load};
use fin_core::layout::{FaceRef, Measured, TextLayout, TextMeasurer};
use fin_text::Measurer;

/// Facts each layout must show beyond its golden hash.
fn check_case(id: &str, l: &TextLayout, refs: &BTreeMap<String, FaceRef>) {
    let uses = |key: &str| l.faces.contains(&refs[key].sha256);
    match id {
        "arabic-joining" | "mixed-bidi" => assert!(uses("noto-sans-arabic:regular"), "{id}"),
        "hebrew" => assert!(uses("noto-sans-hebrew:regular") && l.lines[0].rtl, "{id}"),
        "chinese" | "japanese-kana" | "korean" => assert!(uses("noto-sans-cjk:regular"), "{id}"),
        "emoji" | "emoji-flag" | "emoji-zwj-family" | "emoji-skin-tone" | "tracking-zwj" => {
            assert!(uses("noto-color-emoji:regular"), "{id}")
        }
        "ukrainian" | "decomposed-short-i" | "stress-mark" => {
            assert_eq!(l.faces, [refs["noto-sans:regular"].sha256.clone()], "{id}")
        }
        "ukrainian-inter" => assert_eq!(l.faces, [refs["inter:regular"].sha256.clone()], "{id}"),
        "unassigned" => assert_eq!(l.missing, [0x378], "{id}"),
        "max-lines" => assert!(l.overflow, "{id}"),
        "wrap" => assert!(l.lines.len() > 1 && !l.overflow, "{id}"),
        _ => {}
    }
    if id != "unassigned" {
        assert!(l.missing.is_empty(), "{id}: missing {:?}", l.missing);
    }
}

#[test]
fn real_corpus_matches_expected() {
    let real = common::real::real();
    let Some((bytes, refs)) = load(&real) else {
        return;
    };
    let m = Measurer::new(Arc::new(bytes));
    let mut layouts = Vec::new();
    for case in &real.cases {
        let faces = case.fonts.iter().map(|k| refs[k].clone()).collect();
        let Measured::Layout(l) = m.measure(&case.request(faces)).unwrap() else {
            panic!("{}: every face is in the cache", case.id)
        };
        check_case(&case.id, &l, &refs);
        layouts.push((case.id.clone(), l));
    }
    // The variable Inter at wght 700 is wider than at 400 (the axis is applied).
    let width = |id: &str| layouts.iter().find(|(c, _)| c == id).map(|(_, l)| l.width);
    assert!(
        width("inter-bold") > width("latin-kerning"),
        "bold is wider"
    );
    let hashes: BTreeMap<String, String> = layouts
        .iter()
        .map(|(id, l)| (id.clone(), layout_hash(l)))
        .collect();
    if common::blessing() {
        common::bless("real", hashes, &layouts);
        return;
    }
    let expected = common::expected().real;
    for (id, hash) in &hashes {
        match expected.get(id) {
            Some(want) => assert_eq!(hash, want, "{id}: layout hash"),
            None => {
                absent(format!(
                    "{id} has no golden yet (FIN_TEXT_BLESS=1 after review)"
                ));
            }
        }
    }
}
