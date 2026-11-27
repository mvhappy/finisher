//! The content language a recipe's input is forced to (plan 8C Task 17-run, owner decision
//! 2026-11-27): absent means the analyzer detects it, and an id made without one is the one
//! made before the field existed; present, it is the canonical BCP 47 spelling and moves the id.

use fin_core::analysis::{
    BuiltinArtifactKind, FeedRef, Provider, Recipe, RecipeInput, RecipeSpec, RuntimeClass,
    canonical_language,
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
    ] {
        let e = canonical_language(bad).unwrap_err();
        assert_eq!(e.code, "INVALID_REQUEST", "{bad:?}");
        assert_eq!(e.details["reason"], "language", "{bad:?}");
    }
}
