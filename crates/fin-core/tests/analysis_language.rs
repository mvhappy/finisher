//! The content language a recipe's input is forced to (plan 8C Task 17-run, owner decision
//! 2026-11-27): absent means the analyzer detects it, and an id made without one is the one
//! made before the field existed; present, it is the canonical BCP 47 spelling and moves the id.

use fin_core::analysis::{
    BuiltinArtifactKind, FeedRef, Provider, Recipe, RecipeInput, RecipeSpec, RuntimeClass,
    canonical_language, language_tag_ok,
};
use serde_json::json;

fn recipe(language: Option<&str>) -> Recipe {
    Recipe {
        spec: RecipeSpec {
            analyzer: "@finisher/speech/transcribe".into(),
            analyzer_version: "1.0.0+s1".into(),
            models: vec!["a".repeat(64), "b".repeat(64)],
            params: json!({"language": "en", "vad": {"minSpeechMs": 250, "thresholdPermille": 500}}),
        },
        input: RecipeInput {
            fingerprint: "fp:0123456789abcdef".into(),
            stream: 1,
            language: language.map(str::to_string),
            feed: FeedRef {
                recipe: "pcm16m".into(),
                recipe_version: 1,
                render_version: 3,
                audio_version: 2,
                decoder_class: "ffmpeg-7".into(),
            },
        },
        runtime: RuntimeClass {
            ort: "1.22.0".into(),
            provider: Provider::Cpu,
        },
    }
}

/// `recipe_id_golden`'s id (tests/analysis.rs): a recipe without a language keeps it.
#[test]
fn recipe_without_language_keeps_its_id() {
    let r = recipe(None);
    r.check().unwrap();
    assert_eq!(
        r.artifact_ref(BuiltinArtifactKind::Transcript).to_string(),
        "ar:transcript:13b6fac7c01d1065"
    );
    let v = serde_json::to_value(&r).unwrap();
    assert!(v["input"].get("language").is_none());
    // Read back from JSON without the key: the same recipe.
    assert_eq!(serde_json::from_value::<Recipe>(v).unwrap(), r);
}

#[test]
fn recipe_language_moves_the_id() {
    let de = recipe(Some("de"));
    let uk = recipe(Some("uk"));
    de.check().unwrap();
    uk.check().unwrap();
    let ids: Vec<String> = [recipe(None), de.clone(), uk]
        .iter()
        .map(|r| r.artifact_ref(BuiltinArtifactKind::Transcript).to_string())
        .collect();
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);
    assert!(
        de.canonical_json()
            .contains(r#""fingerprint":"fp:0123456789abcdef","language":"de","stream":1"#),
        "{}",
        de.canonical_json()
    );
    let back: Recipe = serde_json::from_str(&serde_json::to_string(&de).unwrap()).unwrap();
    assert_eq!(back, de);
}

#[test]
fn recipe_language_must_be_canonical() {
    for bad in ["DE", "pt-br", "", "e", "de_DE", "de--x", "toolongprimary"] {
        let e = recipe(Some(bad)).check().unwrap_err();
        assert_eq!(e.code, "INVALID_REQUEST", "{bad}");
        assert_eq!(e.details["field"], "input.language", "{bad}");
    }
}

#[test]
fn canonical_language_cases_each_subtag() {
    for (given, want) in [
        ("de", "de"),
        ("DE", "de"),
        (" en ", "en"),
        ("pt-br", "pt-BR"),
        ("PT-BR", "pt-BR"),
        ("zh-hant-tw", "zh-Hant-TW"),
        ("es-419", "es-419"),
        ("sr-LATN", "sr-Latn"),
        // After a singleton every subtag is lower case (RFC 5646 §2.1.1, review B1).
        ("de-u-co-phonebk", "de-u-co-phonebk"),
        ("DE-U-CO-PHONEBK", "de-u-co-phonebk"),
        ("sl-x-ro", "sl-x-ro"),
        ("sl-X-RO", "sl-x-ro"),
        ("en-x-abcd", "en-x-abcd"),
        ("en-US-u-ca-gregory-x-abcd", "en-US-u-ca-gregory-x-abcd"),
        ("zh-Hant-TW-x-ab-cdef", "zh-Hant-TW-x-ab-cdef"),
        // A lone private-use tag and the irregular grandfathered tags, in their registered case.
        ("x-whatever", "x-whatever"),
        ("X-Whatever", "x-whatever"),
        ("i-klingon", "i-klingon"),
        ("I-KLINGON", "i-klingon"),
        ("en-gb-oed", "en-GB-oed"),
        ("sgn-be-fr", "sgn-BE-FR"),
        // Extlangs and variants stay lower case.
        ("zh-yue-hk", "zh-yue-HK"),
        ("sl-rozaj-biske", "sl-rozaj-biske"),
        ("de-CH-1901", "de-CH-1901"),
    ] {
        assert_eq!(canonical_language(given).unwrap(), want, "{given}");
    }
    for bad in [
        "",
        "e",
        "1a",
        "de_DE",
        "de-",
        "de--x",
        "abcdefghi",
        "de-toolongsubtag",
        // Not well formed (review B1): two regions, a singleton with no extension, an empty
        // private use, a repeated variant or singleton, a lone `x`.
        "en-US-GB",
        "en-a",
        "en-x",
        "x",
        "de-1901-1901",
        "de-u-co-u-ca",
        "en-a-bb-x",
    ] {
        let e = canonical_language(bad).unwrap_err();
        assert_eq!(e.code, "INVALID_REQUEST", "{bad:?}");
        assert_eq!(e.details["reason"], "language", "{bad:?}");
    }
}

/// One grammar (review B1): every canonical spelling is a tag fin-plugin-api's manifest check
/// accepts, and a tag it accepts is its own canonical spelling.
#[test]
fn canonical_language_agrees_with_language_tag_ok() {
    for tag in [
        "en",
        "pt-BR",
        "zh-Hant-TW",
        "es-419",
        "de-u-co-phonebk",
        "sl-x-ro",
        "en-x-abcd",
        "x-whatever",
        "i-klingon",
        "en-GB-oed",
        "zh-yue-HK",
        "de-CH-1901",
    ] {
        assert!(language_tag_ok(tag), "{tag}");
        assert_eq!(canonical_language(tag).unwrap(), tag);
    }
    for bad in [
        "en-US-GB",
        "en-a",
        "DE",
        "pt-br",
        "sl-x-RO",
        "de-u-CO-phonebk",
        "en-x-Abcd",
    ] {
        assert!(!language_tag_ok(bad), "{bad}");
    }
}
