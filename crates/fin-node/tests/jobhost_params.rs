//! The plugin kinds' params rows (8C Task 15, Decision 13): `plugin.analyze` v1 is decoded by
//! `fin_plugin_api::protocol::AnalyzeRun`, so the engine's submit validates it (an unknown kind is
//! `no params type`), and the host's decode of the job's answer (`analyze_result.rs`). The crate
//! is a napi `cdylib`, so this includes the napi-free modules by path.

#[path = "../src/analysis/analyze_result.rs"]
mod analyze_result;
#[path = "../src/jobhost/plugin_params.rs"]
mod plugin_params;

use fin_jobs::kinds::find;
use fin_plugin_api::protocol::{ANALYZE_KIND, ANALYZE_KIND_VERSION};
use serde_json::{Value, json};

fn run() -> Value {
    json!({
        "analyzer": "transcribe",
        "artifact": "ar:transcript:0123456789abcdef",
        "recipe": {
            "spec": { "analyzer": "transcribe", "analyzerVersion": "1.0.0", "models": [], "params": {} },
            "input": {
                "fingerprint": "fp1",
                "stream": 0,
                "feed": { "recipe": "pcm16m", "recipeVersion": 1, "renderVersion": 1, "audioVersion": 1, "decoderClass": "ffmpeg-7" }
            },
            "runtime": { "ort": "1.31.0", "provider": "cpu" }
        },
        "input": { "fingerprint": "fp1", "durationMs": 10000 },
        "params": { "probe": {} },
        "models": []
    })
}

fn validate(params: &Value) -> Result<Value, Vec<String>> {
    let k = find(&[plugin_params::PLUGIN], ANALYZE_KIND, ANALYZE_KIND_VERSION)
        .expect("plugin.analyze@1 is registered");
    (k.validate)(params)
}

#[test]
fn analyze_params_registered_natively() {
    assert_eq!((ANALYZE_KIND, ANALYZE_KIND_VERSION), ("plugin.analyze", 1));
    let ok = validate(&run()).expect("a well-formed run validates");
    // `language` is optional and stays absent; the params come back as decoded.
    assert_eq!(
        ok["input"],
        json!({ "fingerprint": "fp1", "durationMs": 10000 })
    );
    assert_eq!(ok["models"], json!([]));
    // An unknown field anywhere is refused, naming it.
    let mut extra = run();
    extra["memoryMiB"] = json!(16384);
    let errors = validate(&extra).expect_err("an unknown field is refused");
    assert!(errors.iter().any(|e| e.contains("memoryMiB")), "{errors:?}");
    let mut inner = run();
    inner["input"]["path"] = json!("/x");
    assert!(validate(&inner).is_err());
    // A missing field is refused too.
    let mut missing = run();
    missing.as_object_mut().unwrap().remove("artifact");
    assert!(validate(&missing).is_err());
    // The schema is the type's.
    let k = find(&[plugin_params::PLUGIN], ANALYZE_KIND, 1).unwrap();
    let schema = serde_json::to_value((k.schema)()).unwrap();
    assert_eq!(schema["additionalProperties"], json!(false));
    // Every 8B row is still there.
    for kind in ["plugin.command", "plugin.hook"] {
        assert!(find(&[plugin_params::PLUGIN], kind, 1).is_some(), "{kind}");
    }
}

#[test]
fn analyze_result_checked_without_echoing_the_plugin() {
    let hash = "a".repeat(64);
    let ok = json!({ "artifacts": [{ "kind": "transcript", "file": "artifact.json", "bytes": 10, "contentBlake3": hash }] });
    assert!(analyze_result::check_analyze_result(&ok.to_string()).is_ok());
    for (bad, rule) in [
        (
            json!({ "artifacts": [{ "kind": "transcript", "file": "/etc/secret-host-path", "bytes": 1, "contentBlake3": hash }] }),
            "output",
        ),
        (
            json!({ "artifacts": [{ "kind": "transcript", "file": "../j2/out/artifact.json", "bytes": 1, "contentBlake3": hash }] }),
            "output",
        ),
        (
            json!({ "artifacts": [{ "kind": "transcript", "file": "nul.json", "bytes": 1, "contentBlake3": hash }] }),
            "output",
        ),
        (
            json!({ "artifacts": [{ "kind": "transcript", "file": "artifact.json", "bytes": 1, "contentBlake3": "XYZ" }] }),
            "output",
        ),
        (json!({ "artifacts": [], "secret-host-path": 1 }), "decode"),
        (json!({ "kind": "data" }), "decode"),
    ] {
        let e = analyze_result::check_analyze_result(&bad.to_string()).expect_err("refused");
        assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
        assert_eq!(
            e.details,
            json!({ "reason": "schema", "rule": rule }),
            "{bad}"
        );
        assert!(
            !e.message.contains("secret-host-path") && !e.message.contains("j2"),
            "{}",
            e.message
        );
    }
}
