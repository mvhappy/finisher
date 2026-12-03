//! A model's `languages` (plan 8C Task 29): the content languages it serves, BCP 47 in fin-core's
//! canonical form, each once, at least one (absent: every language its analyzers cover), within
//! each naming analyzer's `appliesTo.languages` when that list is non-empty; a derived host-API
//! feature (`field:models[].languages`) a manifest setting it must require.

use crate::support;

use fin_plugin_api::features::{DERIVED_FIELDS, LEGACY_MINORS, MODEL_LANGUAGES, host_features};
use fin_plugin_api::{FeatureId, Invalid, Manifest, SourceClass, ValidateCtx};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture};

const FIELD: &str = "field:models[].languages";

/// The speech fixture with `requires` (the feature among them) and the analyzer's languages.
fn speech(analyzer_languages: Value) -> Value {
    let mut v = fixture("speech");
    v["hostApi"] = json!("^1.6");
    v["requires"] = json!(["kind:analyzers", FIELD]);
    v["contributes"]["analyzers"][0]["appliesTo"]["languages"] = analyzer_languages;
    v
}

fn with_languages(mut v: Value, model: usize, languages: Value) -> Value {
    v["models"][model]["languages"] = languages;
    v
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::speech(), &ctx(SourceClass::Bundled))
}

fn reasons_at(v: &Value) -> Vec<(String, String)> {
    run(v)
        .err()
        .unwrap_or_default()
        .iter()
        .map(|e| {
            (
                e.reason().unwrap_or(e.code.as_str()).to_string(),
                e.path().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn manifest_model_languages_validated() {
    let all = json!(["en", "uk", "de", "es", "fr", "pt"]);
    // Parakeet serves English, whisper the other five: valid, and read back as written.
    let v = with_languages(
        with_languages(speech(all.clone()), 1, json!(["en"])),
        2,
        json!(["uk", "de", "es", "fr", "pt"]),
    );
    let m = run(&v).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        m.models[1].languages.as_deref(),
        Some(&["en".to_string()][..])
    );
    assert_eq!(m.models[0].languages, None, "absent stays absent");
    let back = serde_json::to_value(&m).unwrap();
    assert_eq!(back["models"][1]["languages"], json!(["en"]));
    assert!(back["models"][0].get("languages").is_none());
    // Not a tag, not canonical (fin-core's spelling), twice, or none at all: refused at the list.
    for bad in [
        json!(["en_US"]),
        json!(["EN"]),
        json!(["pt-br"]),
        json!(["en", "en"]),
        json!([]),
    ] {
        // The analyzer offers none yet, so no other rule (coverage) speaks.
        let v = with_languages(speech(json!([])), 1, bad.clone());
        assert_eq!(
            reasons_at(&v),
            vec![(
                "modelLanguage".to_string(),
                "/models/1/languages".to_string()
            )],
            "{bad}"
        );
    }
    // The canonical spelling of a region subtag is accepted.
    let v = with_languages(speech(json!(["pt-BR"])), 1, json!(["pt-BR"]));
    assert!(run(&v).is_ok(), "{:?}", run(&v).err());
}

#[test]
fn model_languages_within_analyzer_languages() {
    // Within the analyzer's list when it is non-empty.
    let v = with_languages(
        with_languages(speech(json!(["en", "de"])), 1, json!(["en"])),
        2,
        json!(["de", "uk"]),
    );
    let errs = run(&v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("modelLanguageOutside"));
    assert_eq!(errs[0].path(), Some("/models/2/languages"));
    assert_eq!(errs[0].details["languages"], json!(["uk"]));
    assert_eq!(errs[0].details["analyzer"], json!("speech"));
    // The analyzer's list empty (no language offered yet, Decision 24) or absent (any): any tag.
    for open in [json!([]), Value::Null] {
        let mut v = with_languages(speech(open.clone()), 2, json!(["de", "uk"]));
        if open.is_null() {
            v["contributes"]["analyzers"][0]["appliesTo"]
                .as_object_mut()
                .unwrap()
                .remove("languages");
        }
        assert!(run(&v).is_ok(), "{open}: {:?}", run(&v).err());
    }
    // A model no analyzer names is held to no list.
    let mut v = with_languages(speech(json!(["en"])), 2, json!(["uk"]));
    v["contributes"]["analyzers"][0]["models"] =
        json!(["silero-vad", "parakeet-tdt-0.6b-v2", "wav2vec2-base-960h"]);
    let errs = run(&v).err().unwrap_or_default();
    assert!(
        !errs
            .iter()
            .any(|e| e.reason() == Some("modelLanguageOutside")),
        "{errs:?}"
    );
}

#[test]
fn host_without_feature_refuses_model_languages() {
    // A derived field without a legacy row: an older host refuses the pack rather than drop the
    // field (owner, 2026-11-28: the plan's "ignores the field" was wrong; a host built before it
    // refuses the unknown key in any case).
    assert_eq!(MODEL_LANGUAGES.id().as_str(), FIELD);
    assert!(DERIVED_FIELDS.contains(&MODEL_LANGUAGES));
    assert!(host_features().contains(&MODEL_LANGUAGES.id()));
    assert!(!LEGACY_MINORS.iter().any(|(_, f)| *f == MODEL_LANGUAGES));
    let all = json!(["en", "uk", "de", "es", "fr", "pt"]);
    let v = with_languages(speech(json!(["en"])), 1, json!(["en"]));
    // Used but not required: undeclared.
    let mut undeclared = v.clone();
    undeclared["requires"] = json!(["kind:analyzers"]);
    let errs = run(&undeclared).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].details["features"], json!([FIELD]));
    // A host that has analyzers but not the field: `PLUGIN_HOST_API {missing}`.
    let mut older: ValidateCtx = ctx(SourceClass::Bundled);
    older.features = host_features()
        .into_iter()
        .filter(|f| *f != MODEL_LANGUAGES.id())
        .collect();
    assert!(
        older
            .features
            .contains(&FeatureId::parse("kind:analyzers").unwrap())
    );
    let errs = check_with(&v, &MemFiles::speech(), &older).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_HOST_API");
    assert_eq!(errs[0].details["missing"], json!([FIELD]));
    // No model sets it: nothing to require.
    let mut plain = speech(all);
    plain["requires"] = json!(["kind:analyzers"]);
    assert!(run(&plain).is_ok(), "{:?}", run(&plain).err());
}

#[test]
fn analyzer_languages_are_covered_by_a_listing_model() {
    // When a model lists languages, every language the analyzer offers is listed by one (review
    // optional 1): `[en, ja]` with only parakeet's `[en]` leaves `ja` with no recogniser.
    let v = with_languages(speech(json!(["en", "ja"])), 1, json!(["en"]));
    let errs = run(&v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("analyzerLanguageUncovered"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/analyzers/0/appliesTo/languages")
    );
    assert_eq!(errs[0].details["languages"], json!(["ja"]));
    // Listed by another model: fine. No model listing any: nothing to cover (every model serves all).
    let both = with_languages(v.clone(), 2, json!(["ja"]));
    assert!(run(&both).is_ok(), "{:?}", run(&both).err());
    assert!(run(&speech(json!(["en", "ja"]))).is_ok());
}

#[test]
fn a_language_range_covers_its_regional_tags() {
    // RFC 4647 basic filtering (review optional 2): a model listing `pt` serves `pt-BR`, so it
    // covers an analyzer offering `pt-BR` and lies within it; one listing `pt-BR` does not serve `pt`.
    let v = with_languages(speech(json!(["en", "pt-BR"])), 1, json!(["en"]));
    let v = with_languages(v, 2, json!(["pt"]));
    assert!(run(&v).is_ok(), "{:?}", run(&v).err());
    let narrow = with_languages(
        with_languages(speech(json!(["en", "pt"])), 1, json!(["en"])),
        2,
        json!(["pt-BR"]),
    );
    let reasons: Vec<_> = run(&narrow)
        .unwrap_err()
        .iter()
        .filter_map(|e| e.reason().map(str::to_string))
        .collect();
    assert_eq!(reasons, vec!["analyzerLanguageUncovered".to_string()]);
}
