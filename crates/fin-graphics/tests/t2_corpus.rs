//! The T2 corpus (6F Decision 20 (1), Task 18): what native thorvg and the shipped dotlottie-web
//! are measured on. Generated in code; its version is the data file the pair-lock gate reads.
#![cfg(feature = "lottie-plan")]

use std::collections::BTreeSet;

use fin_graphics::lottie::t2::{self, Feature, SlotKind};
use serde_json::Value;

#[test]
fn t2_corpus_version_matches_json() {
    let text = include_str!("../src/lottie/t2-corpus.json");
    let v: Value = serde_json::from_str(text).unwrap();
    // Exactly `{"version": n}` (scripts/check-lottie-pair.mjs refuses anything else).
    let obj = v.as_object().unwrap();
    assert_eq!(obj.keys().collect::<Vec<_>>(), ["version"]);
    assert_eq!(
        v["version"].as_u64(),
        Some(u64::from(t2::T2_CORPUS_VERSION))
    );
}

#[test]
fn t2_corpus_covers_features() {
    let corpus = t2::templates().unwrap();
    assert_eq!(corpus.len(), 24, "24 templates (Decision 20 (1))");
    let names: BTreeSet<_> = corpus.iter().map(|t| t.name).collect();
    assert_eq!(names.len(), corpus.len(), "template names are unique");
    let seen: BTreeSet<Feature> = corpus
        .iter()
        .flat_map(|t| t.features.iter().copied())
        .collect();
    for f in Feature::ALL {
        assert!(seen.contains(f), "no template covers {f:?}");
    }
    // Six frames each (first, last, midpoint, a fractional time, two inside eased keyframes),
    // distinct, inside the template.
    for t in &corpus {
        let frames: BTreeSet<u32> = t.frames.iter().map(|(_, f)| *f).collect();
        assert_eq!(frames.len(), 6, "{}: {:?}", t.name, t.frames);
        assert!(frames.iter().all(|f| *f < t.op), "{}", t.name);
        assert_eq!(t.passes[0].name, "default", "{}", t.name);
        assert!(
            t.passes[0].set.is_empty() && t.passes[0].slots.is_none(),
            "{}",
            t.name
        );
    }
    // Every slot type 6D applies, with a non-default value on a second pass: a slot document
    // (colour, number, vec2, image) or a template whose text image differs (text).
    for kind in SlotKind::ALL {
        let hit = corpus.iter().find_map(|t| {
            t.passes
                .iter()
                .skip(1)
                .find(|p| p.set.contains(kind))
                .map(|p| (t, p))
        });
        let (t, p) = hit.unwrap_or_else(|| panic!("no second pass sets a {kind:?} slot"));
        let base = &t.passes[0];
        match kind {
            SlotKind::Text => assert_ne!(
                p.json, base.json,
                "{}: the text image is the default's",
                t.name
            ),
            _ => {
                let doc: Value =
                    serde_json::from_str(p.slots.as_deref().expect("a slot document")).unwrap();
                let own: Value =
                    serde_json::from_slice::<Value>(&base.json).unwrap()["slots"].clone();
                for (id, v) in doc.as_object().unwrap() {
                    assert_ne!(
                        Some(v),
                        own.get(id),
                        "{}: slot {id} is set to its default",
                        t.name
                    );
                }
            }
        }
    }
    // Three sizes; each case is a template pass, a frame and a size.
    assert_eq!(
        t2::SIZES.map(|s| (s.width, s.height)),
        [(256, 256), (1080, 1920), (333, 777)]
    );
    let passes: usize = corpus.iter().map(|t| t.passes.len()).sum();
    assert_eq!(t2::cases(&corpus).len(), passes * 6 * 3);
}

#[test]
fn t2_corpus_generated_not_downloaded() {
    // Generated: the same corpus each time, from code alone.
    let (a, b) = (t2::templates().unwrap(), t2::templates().unwrap());
    assert_eq!(a, b);
    // No file, path or URL reaches either renderer: every asset is embedded (`e: 1`, a PNG data
    // URL made here) and nothing names a remote or local file.
    for t in &a {
        for p in &t.passes {
            let v: Value = serde_json::from_slice(&p.json).unwrap();
            for asset in v["assets"].as_array().into_iter().flatten() {
                if asset.get("layers").is_some() {
                    continue; // a precomp
                }
                assert_eq!(asset["e"], 1, "{}: {asset}", t.name);
                assert_eq!(asset["u"], "", "{}", t.name);
                assert!(
                    asset["p"]
                        .as_str()
                        .unwrap()
                        .starts_with("data:image/png;base64,"),
                    "{}",
                    t.name
                );
            }
            let text = String::from_utf8_lossy(&p.json);
            assert!(
                !text.contains("http:") && !text.contains("https:") && !text.contains("file:"),
                "{}",
                t.name
            );
        }
    }
    // And the generator reads nothing: no file system, include or network in its source.
    for src in [
        include_str!("../src/lottie/t2.rs"),
        include_str!("../src/lottie/t2/templates.rs"),
        include_str!("../src/lottie/t2/composites.rs"),
    ] {
        for needle in [
            "std::fs",
            "fs::",
            "File::",
            "include_bytes!",
            "include_str!",
            "read_to",
            "http",
            "TcpStream",
        ] {
            assert!(!src.contains(needle), "the T2 generator mentions {needle}");
        }
    }
}
