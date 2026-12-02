//! Publisher-qualified artifact kinds (arch D47, #313): a pack produces kinds under its own id
//! (`@pub/name:<kind>`) and reads built-in kinds and its own; built-in kinds stay bare and
//! declarable by any code plugin; the manifest field id `field:analyzers[].artifact.qualified`;
//! the protocol carries fin-core's kind; fin-core's plugin-id grammar equals `PluginId::parse`.
//! A pack kind's analyzer declares the kind's `artifactSchema` (#451), in 8B's schema subset, with
//! the field id `field:analyzers[].artifactSchema`.

use crate::support;

use fin_core::analysis::{ArtifactKind, ArtifactRef, BuiltinArtifactKind, plugin_id_ok};
use fin_plugin_api::features::{HOST_FEATURES, LEGACY_MINORS};
use fin_plugin_api::manifest::{AnalyzerInputs, PluginId};
use fin_plugin_api::protocol::calls_analysis::AnalysisFind;
use fin_plugin_api::protocol::{AnalyzeResult, AnalyzeRun};
use fin_plugin_api::{Invalid, Manifest, SourceClass, host_features};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

const A: &str = "/contributes/analyzers/0";
const QUALIFIED: &str = "field:analyzers[].artifact.qualified";
const SCHEMA: &str = "field:analyzers[].artifactSchema";

fn speech() -> Value {
    fixture("speech")
}

/// A pack kind's format: `{faces: [{atMs, box?}]}`.
fn faces_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["faces"],
        "properties": {
            "faces": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["atMs"],
                    "properties": {
                        "atMs": { "type": "integer", "minimum": 0 },
                        "box": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 }
                    }
                }
            }
        }
    })
}

/// The speech fixture (`@finisher/speech`) making `kind` in the format [`faces_schema`],
/// requiring what it uses.
fn making(kind: &str) -> Value {
    let v = set(speech(), &format!("{A}/artifact"), json!(kind));
    let v = set(v, &format!("{A}/artifactSchema"), faces_schema());
    set(v, "/requires", json!(["kind:analyzers", QUALIFIED, SCHEMA]))
}

/// `v` without the first analyzer's `artifactSchema`.
fn without_schema(mut v: Value) -> Value {
    v.pointer_mut(A)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("artifactSchema");
    v
}

fn bundled(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::speech(), &ctx(SourceClass::Bundled))
}

fn errors(v: &Value) -> Vec<Invalid> {
    bundled(v).expect_err("refused")
}

/// A second analyzer, a copy of the first with another id.
fn with_second(mut v: Value, f: impl FnOnce(&mut Value)) -> Value {
    let mut second = v.pointer(A).unwrap().clone();
    second["id"] = json!("second");
    f(&mut second);
    v.pointer_mut("/contributes/analyzers")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(second);
    v
}

#[test]
fn a_pack_produces_its_own_kinds() {
    let m = bundled(&making("@finisher/speech:faces")).expect("valid");
    assert_eq!(
        m.contributes.analyzers[0].artifact,
        ArtifactKind::parse("@finisher/speech:faces").unwrap()
    );
    // Its kinds have no format version this host knows: any kv from 1 is accepted.
    let v = set(
        making("@finisher/speech:faces"),
        &format!("{A}/kv"),
        json!(7),
    );
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
    let v = set(
        making("@finisher/speech:faces"),
        &format!("{A}/kv"),
        json!(0),
    );
    assert_eq!(reasons(bundled(&v)), ["analyzerKv"]);
}

#[test]
fn a_bare_builtin_stays_declarable_by_any_code_plugin() {
    let v = set(speech(), "/id", json!("@acme/speech"));
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
    let v = set(v, &format!("{A}/artifact"), json!("scenes"));
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
    // A bare name that is not a built-in is refused as before.
    let v = set(speech(), &format!("{A}/artifact"), json!("faces"));
    assert_eq!(reasons(bundled(&v)), ["schema"]);
}

#[test]
fn producing_under_another_id_is_foreign() {
    let errs = errors(&making("@acme/vision:faces"));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(errs[0].reason(), Some("artifactKindForeign"));
    assert_eq!(errs[0].path(), Some(&format!("{A}/artifact")[..]));
    assert_eq!(errs[0].details["kind"], "@acme/vision:faces");
}

#[test]
fn inputs_read_builtins_and_own_kinds_only() {
    let reading = |kinds: Value| {
        let v = making("@finisher/speech:faces");
        set(
            v,
            &format!("{A}/inputs"),
            json!({ "type": "artifacts", "kinds": kinds }),
        )
    };
    let ok = reading(json!(["transcript", "@finisher/speech:boxes"]));
    let m = bundled(&ok).expect("valid");
    assert_eq!(
        m.contributes.analyzers[0].inputs,
        AnalyzerInputs::Artifacts {
            kinds: vec![
                BuiltinArtifactKind::Transcript.into(),
                ArtifactKind::parse("@finisher/speech:boxes").unwrap()
            ]
        }
    );
    let errs = errors(&reading(json!(["transcript", "@acme/vision:faces"])));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("artifactKindForeign"));
    assert_eq!(errs[0].path(), Some(&format!("{A}/inputs/kinds/1")[..]));
    assert_eq!(errs[0].details["kind"], "@acme/vision:faces");
}

#[test]
fn a_pack_kind_is_no_device_name() {
    for kind in ["con", "cOm1", "lpt9", "nul", "aux", "prn"] {
        let errs = errors(&making(&format!("@finisher/speech:{kind}")));
        assert_eq!(errs.len(), 1, "{kind}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("artifactKindReserved"), "{kind}");
        assert_eq!(errs[0].path(), Some(&format!("{A}/artifact")[..]));
    }
    // Names that only start like one are fine.
    let ok = making("@finisher/speech:console");
    assert_eq!(reasons(bundled(&ok)), Vec::<String>::new());
    let v = set(
        making("@finisher/speech:faces"),
        &format!("{A}/inputs"),
        json!({ "type": "artifacts", "kinds": ["@finisher/speech:Con"] }),
    );
    // (`Con` is outside the kind grammar: a schema refusal.)
    assert_eq!(reasons(bundled(&v)), ["schema"]);
    let v = set(
        making("@finisher/speech:faces"),
        &format!("{A}/inputs"),
        json!({ "type": "artifacts", "kinds": ["@finisher/speech:cON"] }),
    );
    let errs = errors(&v);
    assert_eq!(errs[0].reason(), Some("artifactKindReserved"));
    assert_eq!(errs[0].path(), Some(&format!("{A}/inputs/kinds/0")[..]));
}

#[test]
fn one_manifests_kinds_differ_beyond_case() {
    let v = with_second(making("@finisher/speech:faces"), |a| {
        a["artifact"] = json!("@finisher/speech:faCes");
    });
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("artifactKindCase"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/analyzers/1/artifact"),
        "{errs:?}"
    );
    // The same kind made twice is not a case clash.
    let v = with_second(making("@finisher/speech:faces"), |_| {});
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
    // Nor is a pack kind spelled like a built-in.
    let v = with_second(making("@finisher/speech:transcript"), |a| {
        a["artifact"] = json!("transcript");
        a.as_object_mut().unwrap().remove("artifactSchema");
    });
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
    // A kind read clashes with one made.
    let v = with_second(making("@finisher/speech:faces"), |a| {
        a["inputs"] = json!({ "type": "artifacts", "kinds": ["@finisher/speech:fACES"] });
    });
    let errs = errors(&v);
    assert_eq!(errs[0].reason(), Some("artifactKindCase"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/analyzers/1/inputs/kinds/0")
    );
}

#[test]
fn the_qualified_field_is_a_derivable_host_feature() {
    assert!(
        host_features().contains(&fin_plugin_api::features::FeatureId::parse(QUALIFIED).unwrap())
    );
    assert!(HOST_FEATURES.iter().any(|f| f.id().as_str() == QUALIFIED));
    // Not a legacy row: the freeze is at 1.6.
    assert!(
        !LEGACY_MINORS
            .iter()
            .any(|(_, f)| f.id().as_str() == QUALIFIED)
    );
    // `requires` without it, while making a pack kind: undeclared.
    let v = set(
        making("@finisher/speech:faces"),
        "/requires",
        json!(["kind:analyzers", SCHEMA]),
    );
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].path(), Some("/requires"));
    assert_eq!(errs[0].details["features"], json!([QUALIFIED]));
    // Reading one counts too.
    let v = set(speech(), "/requires", json!(["kind:analyzers"]));
    let v = set(
        v,
        &format!("{A}/inputs"),
        json!({ "type": "artifacts", "kinds": ["@finisher/speech:faces"] }),
    );
    assert_eq!(errors(&v)[0].details["features"], json!([QUALIFIED]));
    // Built-in kinds only: no need to list it.
    let v = set(speech(), "/requires", json!(["kind:analyzers"]));
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
}

#[test]
fn a_legacy_manifest_with_a_qualified_kind_is_undeclared() {
    // No `requires`: a legacy 1.x manifest using features added after the freeze.
    let mut v = making("@finisher/speech:faces");
    v.as_object_mut().unwrap().remove("requires");
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].path(), Some("/requires"));
    assert_eq!(errs[0].details["features"], json!([QUALIFIED, SCHEMA]));
    // The same manifest with built-in kinds is valid as before.
    assert_eq!(reasons(bundled(&speech())), Vec::<String>::new());
}

// A pack kind's artifact schema (#451).

#[test]
fn a_pack_kind_declares_its_schema() {
    let m = bundled(&making("@finisher/speech:faces")).expect("valid");
    assert_eq!(
        m.contributes.analyzers[0]
            .artifact_schema
            .as_ref()
            .map(|s| s.as_value().clone()),
        Some(faces_schema())
    );
    // Missing for a pack kind.
    let errs = errors(&without_schema(making("@finisher/speech:faces")));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(errs[0].reason(), Some("artifactSchemaMissing"));
    assert_eq!(errs[0].path(), Some(&format!("{A}/artifactSchema")[..]));
    // The speech fixture (a built-in `transcript`, no schema) validates as before.
    assert_eq!(reasons(bundled(&speech())), Vec::<String>::new());
}

#[test]
fn a_builtin_kind_declares_no_schema() {
    let v = set(speech(), &format!("{A}/artifactSchema"), faces_schema());
    let v = set(v, "/requires", json!(["kind:analyzers", SCHEMA]));
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("artifactSchemaBuiltin"));
    assert_eq!(errs[0].path(), Some(&format!("{A}/artifactSchema")[..]));
}

#[test]
fn a_present_null_schema_does_not_parse() {
    // On a built-in it is not the absent field (no way around `artifactSchemaBuiltin` and
    // `featureUndeclared`); on a pack kind it is a refusal of the value, not a missing schema.
    let v = set(speech(), &format!("{A}/artifactSchema"), Value::Null);
    assert_eq!(reasons(bundled(&v)), ["schema"]);
    let v = set(
        making("@finisher/speech:faces"),
        &format!("{A}/artifactSchema"),
        Value::Null,
    );
    assert_eq!(reasons(bundled(&v)), ["schema"]);
}

#[test]
fn a_schema_outside_the_subset_is_refused() {
    for (schema, at, problem) in [
        (json!({ "type": "object" }), "", "additionalProperties"),
        (
            json!({ "type": "array", "items": { "type": "string" } }),
            "/type",
            "topType",
        ),
        (
            json!({ "type": "object", "additionalProperties": false,
                    "properties": { "x": { "type": "null" } } }),
            "/properties/x/type",
            "type",
        ),
        (
            json!({ "type": "object", "additionalProperties": false, "$ref": "#/x" }),
            "/$ref",
            "keyword",
        ),
    ] {
        let v = set(
            making("@finisher/speech:faces"),
            &format!("{A}/artifactSchema"),
            schema.clone(),
        );
        let errs = errors(&v);
        assert_eq!(errs.len(), 1, "{schema}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("artifactSchema"), "{schema}");
        assert_eq!(errs[0].path(), Some(&format!("{A}/artifactSchema")[..]));
        assert_eq!(errs[0].details["at"], at, "{schema}");
        assert_eq!(errs[0].details["problem"], problem, "{schema}");
    }
}

#[test]
fn one_kinds_analyzers_agree_on_kv_and_schema() {
    // The same kind, kv and schema: fine.
    let v = with_second(making("@finisher/speech:faces"), |_| {});
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
    // Another kv: reported on the later analyzer.
    let v = with_second(making("@finisher/speech:faces"), |a| a["kv"] = json!(2));
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("artifactSchemaMismatch"));
    assert_eq!(errs[0].path(), Some("/contributes/analyzers/1/kv"));
    assert_eq!(errs[0].details["kind"], "@finisher/speech:faces");
    // Another schema.
    let v = with_second(making("@finisher/speech:faces"), |a| {
        a["artifactSchema"]["required"] = json!([]);
    });
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("artifactSchemaMismatch"));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/analyzers/1/artifactSchema")
    );
    // Another kind may differ in both.
    let v = with_second(making("@finisher/speech:faces"), |a| {
        a["artifact"] = json!("@finisher/speech:hands");
        a["kv"] = json!(3);
        a["artifactSchema"]["required"] = json!([]);
    });
    assert_eq!(reasons(bundled(&v)), Vec::<String>::new());
}

#[test]
fn schema_descriptions_are_message_keys_in_the_catalogue() {
    let v = set(
        making("@finisher/speech:faces"),
        &format!("{A}/artifactSchema/properties/faces/description"),
        json!("speech.artifact.faces"),
    );
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("messageKeyMissing"));
    assert_eq!(
        errs[0].path(),
        Some(&format!("{A}/artifactSchema/properties/faces/description")[..])
    );
    assert_eq!(errs[0].details["key"], "speech.artifact.faces");
    // In the catalogue: valid.
    let en = json!({
        "speech.param.language": "Language",
        "speech.param.endRule": "End rule",
        "speech.model.vad": "Finds speech",
        "speech.model.asrEn": "Transcribes English",
        "speech.model.asr": "Transcribes other languages",
        "speech.model.align": "Aligns words",
        "speech.artifact.faces": "Faces",
    });
    let files = MemFiles::speech().with("i18n/en.json", en.to_string().as_bytes());
    assert_eq!(
        reasons(check_with(&v, &files, &ctx(SourceClass::Bundled))),
        Vec::<String>::new()
    );
}

#[test]
fn the_schema_field_is_a_derivable_host_feature() {
    assert!(HOST_FEATURES.iter().any(|f| f.id().as_str() == SCHEMA));
    assert!(!LEGACY_MINORS.iter().any(|(_, f)| f.id().as_str() == SCHEMA));
    let v = set(
        making("@finisher/speech:faces"),
        "/requires",
        json!(["kind:analyzers", QUALIFIED]),
    );
    let errs = errors(&v);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("featureUndeclared"));
    assert_eq!(errs[0].path(), Some("/requires"));
    assert_eq!(errs[0].details["features"], json!([SCHEMA]));
}

#[test]
fn the_protocol_carries_pack_kinds() {
    let find = json!({ "fingerprint": "fp1", "kind": "@acme/vision:faces" });
    let f: AnalysisFind = serde_json::from_value(find.clone()).unwrap();
    assert_eq!(f.kind, ArtifactKind::parse("@acme/vision:faces").unwrap());
    assert_eq!(serde_json::to_value(&f).unwrap(), find);
    assert!(
        serde_json::from_value::<AnalysisFind>(json!({ "fingerprint": "fp1", "kind": "faces" }))
            .is_err()
    );
    let result = json!({ "artifacts": [{
        "kind": "@acme/vision:faces",
        "file": "faces.json",
        "bytes": 10,
        "contentBlake3": "c".repeat(64)
    }] });
    let r: AnalyzeResult = serde_json::from_value(result.clone()).unwrap();
    assert_eq!(r.artifacts[0].kind.pack(), Some(("@acme/vision", "faces")));
    assert_eq!(serde_json::to_value(&r).unwrap(), result);
    assert_eq!(r.check(), Ok(()));
    // `AnalyzeRun.artifact` is a ref of any kind.
    let sha = "4610c229a70a8fcb538134ac71982d549674b8d49ae00352d0ac8575ffa09a25";
    let run = json!({
        "analyzer": "faces",
        "artifact": "ar:@acme/vision:faces:0123456789abcdef",
        "recipe": {
            "spec": { "analyzer": "faces", "analyzerVersion": "1.0.0", "models": [sha], "params": {} },
            "input": {
                "fingerprint": "fp1",
                "stream": 0,
                "feed": { "recipe": "pcm16m", "recipeVersion": 1, "renderVersion": 3, "audioVersion": 2, "decoderClass": "fin-codecs" }
            },
            "runtime": { "ort": "1.22.0", "provider": "cpu" }
        },
        "input": { "fingerprint": "fp1", "durationMs": 1000 },
        "params": {},
        "models": []
    });
    let r: AnalyzeRun = serde_json::from_value(run.clone()).unwrap();
    assert_eq!(
        r.artifact,
        ArtifactRef::parse("ar:@acme/vision:faces:0123456789abcdef").unwrap()
    );
    assert_eq!(serde_json::to_value(&r).unwrap(), run);
}

/// A deterministic corpus around the plugin-id grammar's edges, plus pseudo-random strings.
fn corpus() -> Vec<String> {
    let segments: Vec<String> = [
        "", "a", "ab", "a1", "1a", "a-b", "a--b", "-ab", "ab-", "Ab", "aB", "a_b", "a.b", "a b",
        "a/b", "a@b", "é1", "con", "CON", "cOn", "com1", "com0", "com10", "lpt9", "LPT1", "nul",
        "aux", "prn", "conx", "acme", "finisher", "dev",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain((36..=42).map(|n| "p".repeat(n)))
    .chain((62..=66).map(|n| "n".repeat(n)))
    .chain([
        format!("a{}-", "b".repeat(37)),
        format!("a{}", "-b".repeat(19)),
    ])
    .collect();
    let mut out = Vec::new();
    for p in &segments {
        for n in &segments {
            out.push(format!("@{p}/{n}"));
        }
        out.push(format!("@{p}"));
        out.push(format!("{p}/acme"));
        out.push(format!("@{p}/acme/x"));
        out.push(format!("@@{p}/acme"));
        out.push(format!(" @{p}/acme"));
        out.push(format!("@{p}/acme "));
    }
    // A small LCG over the id alphabet and its neighbours.
    let alphabet = b"@/ab09-Z_.:z";
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    for _ in 0..20_000 {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let len = (x >> 58) as usize;
        let mut s = String::from("@");
        for _ in 0..len {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            s.push(alphabet[(x >> 59) as usize % alphabet.len()] as char);
        }
        out.push(s);
    }
    out
}

#[test]
fn fin_core_plugin_id_grammar_equals_plugin_id_parse() {
    let corpus = corpus();
    let accepted = corpus.iter().filter(|s| plugin_id_ok(s)).count();
    // The corpus exercises both sides.
    assert!(
        accepted > 100 && accepted < corpus.len() - 100,
        "{accepted}"
    );
    for s in &corpus {
        assert_eq!(plugin_id_ok(s), PluginId::parse(s).is_ok(), "{s:?}");
    }
    // The device-name lists agree.
    assert_eq!(
        fin_core::analysis::RESERVED_DEVICE_NAMES,
        fin_plugin_api::manifest::RESERVED_DEVICE_NAMES
    );
}
