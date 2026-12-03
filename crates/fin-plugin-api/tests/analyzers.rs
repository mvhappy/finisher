//! The `analyzers` contribution (plan 8C Task 4; pl §4.2, §8.1; Decisions 13, 19, 21, 24).

use crate::support;

use fin_core::analysis::BuiltinArtifactKind;
use fin_plugin_api::features::legacy_features;
use fin_plugin_api::manifest::{AnalyzerInputs, MediaKind};
use fin_plugin_api::{ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx, consumable};
use semver::Version;
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, remove, set};

fn speech() -> Value {
    fixture("speech")
}

/// Validates as a bundled package (the speech fixture is `@finisher/speech`).
fn bundled(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::speech(), &ctx(SourceClass::Bundled))
}

/// The problems other than the 1.2 host's refusal of the kind itself.
fn analyzer_reasons(v: &Value) -> Vec<String> {
    let mut r = reasons(bundled(v));
    r.retain(|c| c != "PLUGIN_CONTRIBUTION_UNSUPPORTED");
    r
}

const A: &str = "/contributes/analyzers/0";

#[test]
fn analyzer_contribution_parses_the_speech_manifest() {
    let m: Manifest = serde_json::from_value(speech()).unwrap();
    let a = &m.contributes.analyzers[0];
    assert_eq!(a.id, "speech");
    assert_eq!(a.version, "0.1.0+s1");
    assert_eq!(a.artifact, BuiltinArtifactKind::Transcript);
    assert_eq!(a.kv, 1);
    assert_eq!(
        a.inputs,
        AnalyzerInputs::Audio {
            rate: 16_000,
            channels: 1
        }
    );
    assert_eq!(a.applies_to.languages.as_deref(), Some(&[][..]));
    assert_eq!(a.applies_to.media, [MediaKind::Audio, MediaKind::Video]);
    assert_eq!(a.resources.memory_mib, 8192);
    assert_eq!(a.resources.threads, 4);
    assert_eq!(
        a.models,
        [
            "silero-vad",
            "parakeet-tdt-0.6b-v2",
            "whisper-large-v3-turbo",
            "wav2vec2-base-960h"
        ]
    );
    let stage = a.stage.as_ref().unwrap();
    assert!(stage.library && stage.default);
    assert_eq!(stage.depends_on, ["pcm16m"]);
    assert_eq!(a.defaults, Some(json!({ "endRule": "rawCtc" })));
    assert_eq!(m.contributes.kinds(), [ContributionKind::Analyzers]);
    // It serialises back unchanged (the empty language list survives).
    assert_eq!(serde_json::to_value(&m).unwrap(), speech());
    // The host API that consumes analyzers (Task 15a) accepts it; 1.2 did not.
    assert_eq!(reasons(bundled(&speech())), Vec::<String>::new());
}

#[test]
fn applies_to_languages_empty_is_none_absent_is_any() {
    let parse = |v: Value| -> Manifest { serde_json::from_value(v).unwrap() };
    let empty = parse(speech());
    let applies = &empty.contributes.analyzers[0].applies_to;
    for lang in ["en", "uk", "pt-BR"] {
        assert!(!applies.covers(lang), "empty covers nothing: {lang}");
    }
    let absent = parse(remove(speech(), &format!("{A}/appliesTo/languages")));
    let applies = &absent.contributes.analyzers[0].applies_to;
    assert_eq!(applies.languages, None);
    assert!(
        applies.covers("en") && applies.covers("uk"),
        "absent covers any"
    );
    // Absent stays absent when written back, so the difference survives a round trip.
    let back = serde_json::to_value(&absent).unwrap();
    assert!(back.pointer(&format!("{A}/appliesTo/languages")).is_none());
    let some = parse(set(
        speech(),
        &format!("{A}/appliesTo/languages"),
        json!(["en", "pt-BR"]),
    ));
    let applies = &some.contributes.analyzers[0].applies_to;
    assert!(applies.covers("en") && applies.covers("pt-BR"));
    assert!(!applies.covers("uk") && !applies.covers("pt"));
    // Languages are BCP 47 tags, each once.
    let v = set(speech(), &format!("{A}/appliesTo/languages"), json!(["EN"]));
    assert_eq!(analyzer_reasons(&v), ["analyzerLanguage"]);
    let v = set(
        speech(),
        &format!("{A}/appliesTo/languages"),
        json!(["en", "en"]),
    );
    assert_eq!(analyzer_reasons(&v), ["analyzerLanguage"]);
    // `media` names at least one kind, each once.
    let v = set(speech(), &format!("{A}/appliesTo/media"), json!([]));
    assert_eq!(analyzer_reasons(&v), ["analyzerMedia"]);
}

#[test]
fn analyzer_unknown_field_refused() {
    for pointer in [
        format!("{A}/extra"),
        format!("{A}/inputs/extra"),
        format!("{A}/appliesTo/extra"),
        format!("{A}/resources/extra"),
        format!("{A}/stage/extra"),
    ] {
        let v = set(speech(), &pointer, json!(1));
        assert_eq!(reasons(bundled(&v)), ["schema"], "{pointer}");
    }
    let v = set(speech(), &format!("{A}/inputs/type"), json!("video"));
    assert_eq!(reasons(bundled(&v)), ["schema"]);
    let v = set(speech(), &format!("{A}/artifact"), json!("subtitles"));
    assert_eq!(reasons(bundled(&v)), ["schema"]);
}

#[test]
fn analyzer_model_must_be_declared() {
    let v = set(
        speech(),
        &format!("{A}/models/1"),
        json!("parakeet-tdt-1.1b"),
    );
    let errs = bundled(&v).unwrap_err();
    let e = errs
        .iter()
        .find(|e| e.reason() == Some("analyzerModel"))
        .unwrap();
    assert_eq!(e.path(), Some(&format!("{A}/models/1")[..]));
    assert_eq!(e.details["model"], "parakeet-tdt-1.1b");
    let v = set(speech(), &format!("{A}/models/1"), json!("silero-vad"));
    assert_eq!(
        analyzer_reasons(&v),
        ["analyzerModel"],
        "a model is listed once"
    );
}

#[test]
fn analyzer_params_outside_subset_refused() {
    let v = set(
        speech(),
        &format!("{A}/params/properties/language/format"),
        json!("bcp47"),
    );
    assert_eq!(analyzer_reasons(&v), ["analyzerParams"]);
    let v = remove(speech(), &format!("{A}/params/additionalProperties"));
    assert_eq!(analyzer_reasons(&v), ["analyzerParams"]);
    // The defaults are values of the schema.
    let v = set(speech(), &format!("{A}/defaults/endRule"), json!("offset"));
    assert_eq!(analyzer_reasons(&v), ["analyzerDefaults"]);
    let v = set(speech(), &format!("{A}/defaults/beam"), json!(4));
    assert_eq!(analyzer_reasons(&v), ["analyzerDefaults"]);
    // A parameter's description is a message key in the `en` catalogue.
    let v = set(
        speech(),
        &format!("{A}/params/properties/language/description"),
        json!("speech.param.missing"),
    );
    assert_eq!(analyzer_reasons(&v), ["messageKeyMissing"]);
}

#[test]
fn analyzer_fields_checked() {
    for (pointer, value, reason) in [
        ("/id", json!("Speech"), "analyzerId"),
        (
            "/id",
            json!("a-very-long-analyzer-id-of-33-cha"),
            "analyzerId",
        ),
        ("/version", json!("1.0"), "analyzerVersion"),
        ("/kv", json!(0), "analyzerKv"),
        ("/kv", json!(2), "analyzerKv"),
        ("/resources/memoryMiB", json!(16_385), "analyzerResources"),
        ("/resources/memoryMiB", json!(0), "analyzerResources"),
        ("/resources/threads", json!(0), "analyzerResources"),
        ("/inputs/rate", json!(48_000), "analyzerInputs"),
        ("/inputs/channels", json!(2), "analyzerInputs"),
        ("/stage/library", json!(false), "analyzerStage"),
        ("/stage/dependsOn/0", json!("PCM 16m"), "analyzerStage"),
    ] {
        let v = set(speech(), &format!("{A}{pointer}"), value.clone());
        assert_eq!(analyzer_reasons(&v), [reason], "{pointer} = {value}");
    }
    // Ids are unique in the plugin.
    let mut v = speech();
    let first = v.pointer(A).unwrap().clone();
    v.pointer_mut("/contributes/analyzers")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(first);
    assert_eq!(analyzer_reasons(&v), ["duplicateAnalyzer"]);
    // An analyzer over other artifacts names them.
    let v = set(
        speech(),
        &format!("{A}/inputs"),
        json!({ "type": "artifacts", "kinds": [] }),
    );
    assert_eq!(analyzer_reasons(&v), ["analyzerInputs"]);
    let v = set(
        speech(),
        &format!("{A}/inputs"),
        json!({ "type": "artifacts", "kinds": ["transcript"] }),
    );
    assert_eq!(analyzer_reasons(&v), Vec::<String>::new());
}

#[test]
fn content_pack_with_analyzers_refused() {
    let analyzers = speech().pointer("/contributes/analyzers").unwrap().clone();
    let mut v = set(fixture("content-pack"), "/contributes/analyzers", analyzers);
    // Its models live in no manifest field of a content pack, so only the kind is at issue.
    v = set(v, &format!("{A}/models"), json!([]));
    let mut r = reasons(check_with(&v, &MemFiles::full().with("i18n/en.json", br#"{"style.boldPop":"Bold pop","speech.param.language":"L","speech.param.endRule":"E"}"#), &ctx(SourceClass::Registry)));
    // (The pack's `^1.0` also admits hosts without analyzers: `hostApiTooLow`, audit PLUG-4.)
    r.retain(|c| c != "PLUGIN_CONTRIBUTION_UNSUPPORTED" && c != "hostApiTooLow");
    assert_eq!(r, ["contentAnalyzers"]);
}

#[test]
fn analyzers_still_unconsumable_at_1_2() {
    // Every minor before the one that consumes analyzers refuses them (`consumable.rs` pins the
    // table; this is the manifest-level consequence).
    let first = fin_plugin_api::features::LEGACY_MINORS
        .iter()
        .find(|(_, f)| *f == fin_plugin_api::features::Feature::Kind(ContributionKind::Analyzers))
        .map(|(m, _)| *m)
        .expect("a legacy row for analyzers");
    for minor in 0..first {
        assert!(!consumable(&legacy_features(minor)).contains(&ContributionKind::Analyzers));
        let c = ValidateCtx {
            host_api: Version::new(1, minor, 0),
            features: legacy_features(minor),
            ..ctx(SourceClass::Bundled)
        };
        let v = set(speech(), "/hostApi", json!("^1.0"));
        let errs = check_with(&v, &MemFiles::speech(), &c).unwrap_err();
        // The kind is refused, and the range `^1.0` that admits this host is too low for it.
        assert_eq!(errs.len(), 2, "1.{minor}: {errs:?}");
        let e = errs
            .iter()
            .find(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
            .expect("unsupported");
        assert_eq!(e.details["kind"], "analyzers");
        assert_eq!(e.details["hostApi"], format!("1.{minor}.0"));
        assert!(
            errs.iter().any(|e| e.reason() == Some("hostApiTooLow")),
            "{errs:?}"
        );
    }
}

/// `appliesTo.languages` are BCP 47 well-formed language tags (RFC 5646 §2.1): language (with
/// extlangs), script, region, variants, singleton extensions and `x-` private use, plus the
/// irregular grandfathered tags; a tag names a content language, so the message-locale rule
/// (`[a-z]{2,3}` and short subtags) is not reused. `covers` compares tags as written, so each is
/// in RFC 5646 §2.1.1's case, and a repeated variant or extension singleton is refused (§2.2.5,
/// §2.2.6).
#[test]
fn applies_to_languages_bcp47_well_formed() {
    let langs = |tags: &[&str]| set(speech(), &format!("{A}/appliesTo/languages"), json!(tags));
    for good in [
        "en",
        "en-US",
        "pt-BR",
        "zh-Hant",
        "zh-Hant-TW",
        "sr-Latn-RS",
        "es-419",
        "en-US-u-ca-gregory",
        "de-DE-u-co-phonebk-ka-shifted",
        "en-a-bbb-x-a-ccc",
        "sl-rozaj-biske",
        "de-CH-1901",
        "hy-Latn-IT-arevela",
        "zh-yue-HK",
        "ar-afb-Arab-SA",
        "x-whatever",
        "qaa-Qaaa-QM-x-southern",
        "en-x-1",
        "abcde",
        "i-klingon",
        "en-GB-oed",
        "en-u-ca-gregory-t-ja",
        "sgn-BE-FR",
        "abcd",
    ] {
        assert_eq!(
            analyzer_reasons(&langs(&[good])),
            Vec::<String>::new(),
            "{good:?}"
        );
    }
    for bad in [
        "",
        "EN",
        "e",
        "en-",
        "-en",
        "en--US",
        "en_US",
        "abcdefghi",
        "en-US-u",
        "en-u-ca-x",
        "en-a-b",
        "en-u-ca-u-co",
        "en-US-US",
        "de-1901-1901",
        "en-x",
        "en-x-abcdefghi",
        "x-",
        "en-Latn-Cyrl",
        "en-USA",
        "en-1",
        "en-a",
        "en-é",
        "en US",
        "en-us",
        "zh-hant",
        "en-US-U-ca-gregory",
        "en-x-ABC",
        "en-Rozaj",
        "I-klingon",
        "en-GB-OED",
        "zh-yue-min-nan-xxx",
        "abcde-yue",
        &format!("en-{}", "x".repeat(300)),
    ] {
        assert_eq!(
            analyzer_reasons(&langs(&[bad])),
            ["analyzerLanguage"],
            "{bad:?}"
        );
    }
}
