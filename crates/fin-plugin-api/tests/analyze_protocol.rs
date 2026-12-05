//! The `analyze` job's params and result and the 8C host calls (plan 8C Decisions 13–15,
//! 17; pl §3.5, §3.6).

use std::fmt::Debug;

use fin_core::analysis::{ArtifactRef, BuiltinArtifactKind};
use fin_plugin_api::protocol::calls::{
    self, HostMethod, RESERVED_METHODS, decode_params, reserved_method,
};
use fin_plugin_api::protocol::calls_analysis::{
    AnalysisFind, AnalysisFindReply, AnalysisGet, AnalysisGetReply, Delivery, JobSubmit,
    JobSubmitReply, MediaPcm, MediaPcmReply,
};
use fin_plugin_api::protocol::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, AnalyzeResult, AnalyzeRun, PluginContext, output_name_ok,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn round<T: Serialize + DeserializeOwned + PartialEq + Debug>(v: Value) -> T {
    let t: T = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
    assert_eq!(serde_json::to_value(&t).unwrap(), v);
    t
}

fn with_extra(mut v: Value) -> Value {
    v.as_object_mut()
        .unwrap()
        .insert("surprise".into(), json!(1));
    v
}

const SHA: &str = "4610c229a70a8fcb538134ac71982d549674b8d49ae00352d0ac8575ffa09a25";

fn run_json() -> Value {
    json!({
        "analyzer": "speech",
        "artifact": "ar:transcript:0123456789abcdef",
        "recipe": {
            "spec": { "analyzer": "speech", "analyzerVersion": "0.1.0+s1", "models": [SHA], "params": { "endRule": "rawCtc" } },
            "input": {
                "fingerprint": "fp1",
                "stream": 0,
                "feed": { "recipe": "pcm16m", "recipeVersion": 1, "renderVersion": 3, "audioVersion": 2, "decoderClass": "fin-codecs" }
            },
            "runtime": { "ort": "1.22.0", "provider": "cpu" }
        },
        "input": { "fingerprint": "fp1", "durationMs": 61_000, "language": "en" },
        "params": { "endRule": "rawCtc" },
        "models": [{ "id": "silero-vad", "sha256": SHA, "files": ["silero_vad.onnx"] }]
    })
}

#[test]
fn analyze_run_round_trip() {
    assert_eq!((ANALYZE_KIND, ANALYZE_KIND_VERSION), ("plugin.analyze", 1));
    let r: AnalyzeRun = round(run_json());
    assert_eq!(
        r.artifact,
        ArtifactRef::new(BuiltinArtifactKind::Transcript, "0123456789abcdef").unwrap()
    );
    assert_eq!(r.input.duration_ms, 61_000);
    assert_eq!(r.input.language.as_deref(), Some("en"));
    assert_eq!(r.models[0].files, ["silero_vad.onnx"]);
    assert_eq!(r.recipe.input.feed.recipe, "pcm16m");
    // The language is optional (detected when unset).
    let mut v = run_json();
    v["input"].as_object_mut().unwrap().remove("language");
    let r: AnalyzeRun = round(v);
    assert_eq!(r.input.language, None);
    // The engine validates every submit with this type: an unknown field is refused anywhere
    // (a new field is a new kind version).
    for pointer in ["", "/input", "/models/0"] {
        let mut v = run_json();
        let at = v.pointer_mut(pointer).unwrap().take();
        *v.pointer_mut(pointer).unwrap() = with_extra(at);
        assert!(
            serde_json::from_value::<AnalyzeRun>(v).is_err(),
            "{pointer}"
        );
    }
    let bad = calls_set(run_json(), "/artifact", json!("ar:transcript:XYZ"));
    assert!(serde_json::from_value::<AnalyzeRun>(bad).is_err());
    // The result: one artifact by a plain name in this job's `out/`.
    let res = json!({ "artifacts": [{ "kind": "transcript", "file": "artifact.json", "bytes": 1234, "contentBlake3": "a".repeat(64) }] });
    let got: AnalyzeResult = round(res.clone());
    assert_eq!(got.artifacts[0].kind, BuiltinArtifactKind::Transcript);
    assert!(got.check().is_ok());
    assert!(serde_json::from_value::<AnalyzeResult>(with_extra(res.clone())).is_err());
    let extra = calls_set(res.clone(), "/artifacts/0/path", json!("/x"));
    assert!(serde_json::from_value::<AnalyzeResult>(extra).is_err());
    for (pointer, value) in [
        ("/artifacts/0/file", json!("../artifact.json")),
        ("/artifacts/0/contentBlake3", json!("A".repeat(64))),
    ] {
        let r: AnalyzeResult =
            serde_json::from_value(calls_set(res.clone(), pointer, value)).unwrap();
        assert!(r.check().is_err(), "{pointer}");
    }
}

#[test]
fn output_names_are_plain() {
    for ok in ["artifact.json", "a", "t-1.json", "x_y.z", &"a".repeat(64)] {
        assert!(output_name_ok(ok), "{ok}");
    }
    for bad in [
        "",
        "/abs",
        "../x",
        "..",
        "a/b",
        "a\\b",
        "A.json",
        ".x",
        "-x",
        "con",
        "NUL.json",
        "com1.txt",
        "x.",
        &"a".repeat(65),
        "a b",
    ] {
        assert!(!output_name_ok(bad), "{bad:?}");
    }
}

#[test]
fn media_pcm_params_refuse_unknown_fields() {
    let p = json!({ "fingerprint": "fp1", "range": { "fromMs": 0, "toMs": 30_000 }, "rate": 16_000, "channels": 1 });
    let got: MediaPcm = round(p.clone());
    assert_eq!(got.range.unwrap().to_ms, 30_000);
    assert!(serde_json::from_value::<MediaPcm>(with_extra(p.clone())).is_err());
    let nested = calls_set(p.clone(), "/range/extra", json!(1));
    assert!(serde_json::from_value::<MediaPcm>(nested).is_err());
    // Decoding through the host method checks the shape too: exactly one of `fingerprint` and
    // `asset`, and a non-empty range.
    assert_eq!(decode_params(HostMethod::MediaPcm, &p).unwrap(), p);
    assert!(decode_params(HostMethod::MediaPcm, &with_extra(p.clone())).is_err());
    let both = calls_set(p.clone(), "/asset", json!("a1"));
    assert!(decode_params(HostMethod::MediaPcm, &both).is_err());
    let mut neither = p.clone();
    neither.as_object_mut().unwrap().remove("fingerprint");
    assert!(decode_params(HostMethod::MediaPcm, &neither).is_err());
    let empty = calls_set(p.clone(), "/range/toMs", json!(0));
    assert!(decode_params(HostMethod::MediaPcm, &empty).is_err());
    // The reply, host → plugin, ignores a newer host's fields.
    let reply = json!({ "file": "pcm-0.f32", "rate": 16_000, "channels": 1, "frames": 480_000, "startSample": 0 });
    let r: MediaPcmReply = round(reply.clone());
    assert_eq!(r.frames, 480_000);
    assert!(serde_json::from_value::<MediaPcmReply>(with_extra(reply)).is_ok());
}

#[test]
fn analysis_calls_decode() {
    let get = json!({ "ref": "ar:transcript:0123456789abcdef" });
    let g: AnalysisGet = serde_json::from_value(get.clone()).unwrap();
    assert_eq!(g.delivery, Delivery::File, "file delivery is the default");
    assert!(serde_json::from_value::<AnalysisGet>(with_extra(get.clone())).is_err());
    let inline = json!({ "ref": "ar:transcript:0123456789abcdef", "delivery": "inline", "page": 2, "expect": "b".repeat(64) });
    let g: AnalysisGet = round(inline.clone());
    assert_eq!((g.delivery, g.page), (Delivery::Inline, Some(2)));
    assert!(decode_params(HostMethod::AnalysisGet, &inline).is_ok());
    let file = json!({ "file": "artifact-0.json", "bytes": 10, "contentBlake3": "c".repeat(64) });
    assert!(matches!(
        round::<AnalysisGetReply>(file),
        AnalysisGetReply::File { .. }
    ));
    let page = json!({ "page": 0, "pages": 3, "bytes": 3_000_000, "contentBlake3": "c".repeat(64), "data": "e30=" });
    assert!(matches!(
        round::<AnalysisGetReply>(page),
        AnalysisGetReply::Page { .. }
    ));
    let find = json!({ "fingerprint": "fp1", "kind": "transcript" });
    let f: AnalysisFind = round(find.clone());
    assert_eq!(f.kind, BuiltinArtifactKind::Transcript);
    assert!(serde_json::from_value::<AnalysisFind>(with_extra(find)).is_err());
    let none: AnalysisFindReply = round(json!({}));
    assert_eq!(none.r#ref, None);
    round::<AnalysisFindReply>(json!({ "ref": "ar:transcript:0123456789abcdef" }));
    let submit = json!({ "kind": ANALYZE_KIND, "params": run_json() });
    let s: JobSubmit = round(submit.clone());
    assert_eq!(s.kind, ANALYZE_KIND);
    assert!(decode_params(HostMethod::JobSubmit, &with_extra(submit)).is_err());
    round::<JobSubmitReply>(json!({ "job": "01J000" }));
}

#[test]
fn context_new_fields_optional() {
    // A command job's context: no cold halves, no models, no runtimes.
    let old = json!({
        "hostApi": "1.2.0",
        "plugin": { "id": "@finisher/speech", "version": "0.1.0" },
        "grants": [{ "perm": "media:read" }],
        "handles": { "pkg": { "kind": "dir", "access": "read" }, "tmp": { "kind": "dir", "access": "readWrite" } },
        "locale": "en",
        "limits": { "timeoutS": 14400, "messageBytes": 1048576, "pageBytes": 768000 }
    });
    let c: PluginContext = round(old.clone());
    assert!(!c.handles.contains_key("in") && !c.handles.contains_key("out"));
    assert!(c.runtimes.is_empty());
    // A cold analyze job's context names `in`, `out`, its models and the host's ONNX Runtime
    // as handles (arch D46): no path.
    let mut new = old;
    new["handles"]["in"] = json!({ "kind": "dir", "access": "read" });
    new["handles"]["out"] = json!({ "kind": "dir", "access": "readWrite" });
    new["handles"]["model:silero-vad"] = json!({ "kind": "dir", "access": "read" });
    new["handles"]["runtime:onnxruntime"] = json!({ "kind": "dir", "access": "read" });
    new["runtimes"] = json!({ "onnxruntime": { "version": "1.22.0" } });
    let c: PluginContext = round(new.clone());
    assert_eq!(c.handles.len(), 6);
    assert_eq!(c.runtimes["onnxruntime"].version, "1.22.0");
    // Host → plugin: a newer host's field inside `runtimes` is ignored.
    new["runtimes"]["onnxruntime"]["future"] = json!(1);
    assert!(serde_json::from_value::<PluginContext>(new).is_ok());
}

#[test]
fn reserved_methods_moved() {
    // Each reserved method answers the feature id it will arrive under (arch D39, #300).
    assert_eq!(
        RESERVED_METHODS,
        ["media.frames", "media.file", "secret.grant"]
    );
    for m in RESERVED_METHODS {
        assert_eq!(
            reserved_method(m).map(|f| f.to_string()),
            Some(format!("call:{m}"))
        );
    }
    for (name, m) in [
        ("media.pcm", HostMethod::MediaPcm),
        ("analysis.get", HostMethod::AnalysisGet),
        ("analysis.find", HostMethod::AnalysisFind),
        ("job.submit", HostMethod::JobSubmit),
    ] {
        assert_eq!(reserved_method(name), None, "{name} is no longer reserved");
        assert_eq!(HostMethod::from_name(name), Some(m));
        assert_eq!(m.name(), name);
    }
    // 8K Task 9 added `ui.state.set`, `ui.notify` and `ui.reveal`.
    assert_eq!(calls::HostMethod::ALL.len(), 12);
}

/// `v` with `pointer` set to `value` (the parent must exist).
fn calls_set(mut v: Value, pointer: &str, value: Value) -> Value {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let p = if parent.is_empty() {
        &mut v
    } else {
        v.pointer_mut(parent).unwrap()
    };
    match p {
        Value::Object(o) => {
            o.insert(key.to_string(), value);
        }
        Value::Array(a) => a[key.parse::<usize>().unwrap()] = value,
        _ => panic!("{pointer}"),
    }
    v
}
