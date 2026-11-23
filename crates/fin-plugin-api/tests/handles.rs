//! Plugin protocol 1.0's named handles (arch D46, #312; plan Task 7): the handle grammar, the
//! spawn variable naming each handle's root, the relative-path rule (all held to the shared
//! vectors the TypeScript SDK reads too), the context's `handles` and `runtimes`, and a schema
//! walk proving no plugin-facing type carries a host path.

use std::collections::BTreeMap;

use fin_plugin_api::protocol::handles::{
    FileRef, Handle, HandleAccess, HandleInfo, HandleKind, MAX_PATH_BYTES, PathError, ROOT_ENV,
    relative_path_ok, root_env_name,
};
use fin_plugin_api::protocol::{ModelPath, PluginContext, RuntimeInfo};
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

fn vectors() -> Value {
    let path = format!(
        "{}/tests/fixtures/handle-vectors.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn handle_grammar_and_root_names_match_the_vectors() {
    let v = vectors();
    for case in v["handles"]["valid"].as_array().unwrap() {
        let text = case["handle"].as_str().unwrap();
        let h: Handle = text.parse().unwrap_or_else(|e| panic!("{text}: {e:?}"));
        assert_eq!(h.to_string(), text);
        assert_eq!(root_env_name(&h), case["env"].as_str().unwrap(), "{text}");
        assert!(root_env_name(&h).starts_with(ROOT_ENV));
        // As JSON it is the plain string, both ways.
        assert_eq!(serde_json::to_value(&h).unwrap(), json!(text));
        assert_eq!(serde_json::from_value::<Handle>(json!(text)).unwrap(), h);
    }
    for case in v["handles"]["invalid"].as_array().unwrap() {
        let text = case.as_str().unwrap();
        assert!(text.parse::<Handle>().is_err(), "{text:?} parses");
        assert!(serde_json::from_value::<Handle>(json!(text)).is_err());
    }
}

#[test]
fn ids_follow_the_model_id_grammar() {
    let long = "a".repeat(128);
    let h: Handle = format!("model:{long}").parse().unwrap();
    assert_eq!(h, Handle::Model(long.clone()));
    assert!(format!("model:{long}a").parse::<Handle>().is_err());
    assert!(format!("runtime:{long}a").parse::<Handle>().is_err());
    assert_eq!(
        "runtime:onnxruntime".parse::<Handle>().unwrap(),
        Handle::Runtime("onnxruntime".into())
    );
}

#[test]
fn root_names_are_one_to_one() {
    // Distinct ids never share a variable (ids differing only in `.`/`-`/`_`, or a prefix).
    let ids = ["a.b", "a-b", "a_b", "ab", "a", "a0", "0a"];
    let mut seen = BTreeMap::new();
    for id in ids {
        for h in [Handle::Model(id.into()), Handle::Runtime(id.into())] {
            let name = root_env_name(&h);
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
                "{name}"
            );
            assert!(seen.insert(name.clone(), h.clone()).is_none(), "{name}");
        }
    }
    for h in [
        Handle::Pkg,
        Handle::Data,
        Handle::Tmp,
        Handle::In,
        Handle::Out,
    ] {
        assert!(seen.insert(root_env_name(&h), h).is_none());
    }
}

#[test]
fn relative_paths_match_the_vectors() {
    let v = vectors();
    for case in v["paths"]["valid"].as_array().unwrap() {
        let p = case.as_str().unwrap();
        assert_eq!(relative_path_ok(p), Ok(()), "{p:?}");
    }
    for case in v["paths"]["invalid"].as_array().unwrap() {
        let p = case["path"].as_str().unwrap();
        let err = relative_path_ok(p).expect_err(p);
        assert_eq!(err.reason(), case["reason"].as_str().unwrap(), "{p:?}");
    }
    let at = "a".repeat(MAX_PATH_BYTES);
    assert_eq!(relative_path_ok(&at), Ok(()));
    assert_eq!(relative_path_ok(&format!("{at}b")), Err(PathError::Long));
    assert_eq!(PathError::Long.reason(), "long");
}

#[test]
fn file_ref_and_handle_info_round_trip() {
    let f: FileRef =
        serde_json::from_value(json!({ "handle": "in", "path": "pcm/a.raw" })).unwrap();
    assert_eq!(
        f,
        FileRef {
            handle: Handle::In,
            path: "pcm/a.raw".into()
        }
    );
    assert_eq!(
        serde_json::to_value(&f).unwrap(),
        json!({ "handle": "in", "path": "pcm/a.raw" })
    );
    assert!(serde_json::from_value::<FileRef>(json!({ "handle": "home", "path": "a" })).is_err());
    let i = HandleInfo {
        kind: HandleKind::Dir,
        access: HandleAccess::ReadWrite,
    };
    assert_eq!(
        serde_json::to_value(i).unwrap(),
        json!({ "kind": "dir", "access": "readWrite" })
    );
    let i: HandleInfo =
        serde_json::from_value(json!({ "kind": "file", "access": "read" })).unwrap();
    assert_eq!((i.kind, i.access), (HandleKind::File, HandleAccess::Read));
}

fn context_json() -> Value {
    json!({
        "hostApi": "1.1.0",
        "plugin": { "id": "@acme/tools", "version": "1.2.0" },
        "grants": [{ "perm": "project:read" }],
        "handles": {
            "pkg": { "kind": "dir", "access": "read" },
            "tmp": { "kind": "dir", "access": "readWrite" }
        },
        "locale": "en",
        "limits": { "timeoutS": 10, "messageBytes": 1048576, "pageBytes": 774144 }
    })
}

#[test]
fn context_names_handles_and_runtimes_not_dirs() {
    let c: PluginContext = serde_json::from_value(context_json()).unwrap();
    assert_eq!(c.handles.len(), 2);
    assert_eq!(c.handles["tmp"].access, HandleAccess::ReadWrite);
    assert!(c.runtimes.is_empty());
    // Written back unchanged: `runtimes` is left out while empty.
    assert_eq!(serde_json::to_value(&c).unwrap(), context_json());
    let mut v = context_json();
    v["runtimes"] = json!({ "onnxruntime": { "version": "1.22.0" } });
    let c: PluginContext = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(
        c.runtimes["onnxruntime"],
        RuntimeInfo {
            version: "1.22.0".into()
        }
    );
    assert_eq!(serde_json::to_value(&c).unwrap(), v);
    // A pre-release host's `dirs` and `onnx` are ignored, never read.
    let mut old = context_json();
    old["dirs"] = json!({ "plugin": "/store/x", "tmp": "/tmp/p" });
    old["onnx"] = json!({ "lib": "/app/libonnxruntime.so", "version": "1.22.0" });
    let c: PluginContext = serde_json::from_value(old).unwrap();
    assert_eq!(serde_json::to_value(&c).unwrap(), context_json());
}

#[test]
fn model_path_has_no_dir() {
    let m: ModelPath = serde_json::from_value(
        json!({ "id": "silero-vad", "sha256": "ab", "files": ["silero_vad.onnx"] }),
    )
    .unwrap();
    assert_eq!(m.files, ["silero_vad.onnx"]);
    // Its handle is `model:<id>`; a host path is refused (the engine's params deny unknowns).
    assert!(
        serde_json::from_value::<ModelPath>(
            json!({ "id": "x", "sha256": "ab", "dir": "/models/ab", "files": [] })
        )
        .is_err()
    );
}

/// Properties a plugin-facing type may not have: a host directory, a library path, a path
/// anywhere but a handle-relative file reference.
const PATH_PROPS: &[&str] = &["dir", "dirs", "lib"];
/// The types whose `path` is relative to a handle.
const PATH_OK: &[&str] = &["FileRef", "PluginFile"];

/// Every `(definition, property)` pair of `defs` that names a host path.
fn path_props(defs: &serde_json::Map<String, Value>) -> Vec<(String, String)> {
    fn walk(def: &str, v: &Value, out: &mut Vec<(String, String)>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(props)) = m.get("properties") {
                    for name in props.keys() {
                        let bad = PATH_PROPS.contains(&name.as_str())
                            || (name == "path" && !PATH_OK.contains(&def));
                        if bad {
                            out.push((def.to_owned(), name.clone()));
                        }
                    }
                }
                for child in m.values() {
                    walk(def, child, out);
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(def, i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, def) in defs {
        walk(name, def, &mut out);
    }
    out
}

/// The schema definitions of every plugin-facing protocol type. `CommandOut` is left out: its
/// `tx` ops are fin-core's model (a `path` there is a model member's path or an asset's project
/// path), which a plugin edits as project content, not a file it opens.
fn protocol_defs() -> serde_json::Map<String, Value> {
    use fin_plugin_api::protocol::{self, calls, calls_analysis};
    let mut g = SchemaGenerator::new(SchemaSettings::draft2020_12());
    g.subschema_for::<protocol::PluginContext>();
    g.subschema_for::<protocol::CommandRun>();
    g.subschema_for::<protocol::HookRun>();
    g.subschema_for::<protocol::HookReply>();
    g.subschema_for::<protocol::AnalyzeRun>();
    g.subschema_for::<protocol::AnalyzeResult>();
    g.subschema_for::<protocol::PluginError>();
    g.subschema_for::<FileRef>();
    g.subschema_for::<HandleInfo>();
    g.subschema_for::<calls::ProjectSnapshot>();
    g.subschema_for::<calls::ProjectSnapshotPage>();
    g.subschema_for::<calls::ProjectView>();
    g.subschema_for::<calls::ProjectViewText>();
    g.subschema_for::<calls::NetFetch>();
    g.subschema_for::<calls::NetFetchReply>();
    g.subschema_for::<calls::NetRead>();
    g.subschema_for::<calls::NetReadPage>();
    g.subschema_for::<calls::Log>();
    g.subschema_for::<calls_analysis::MediaPcm>();
    g.subschema_for::<calls_analysis::MediaPcmReply>();
    g.subschema_for::<calls_analysis::AnalysisGet>();
    g.subschema_for::<calls_analysis::AnalysisGetReply>();
    g.subschema_for::<calls_analysis::AnalysisFind>();
    g.subschema_for::<calls_analysis::AnalysisFindReply>();
    g.subschema_for::<calls_analysis::JobSubmit>();
    g.subschema_for::<calls_analysis::JobSubmitReply>();
    g.definitions().clone()
}

#[test]
fn no_plugin_facing_type_carries_a_host_path() {
    let defs = protocol_defs();
    for t in [
        "PluginContext",
        "ModelPath",
        "AnalyzeRun",
        "PluginHookRequest",
        "PluginHookProject",
        "FileRef",
    ] {
        assert!(defs.contains_key(t), "{t} is walked");
    }
    // No exception (owner decision 2026-11-23, #439): a `plugin.hook` job's request is the
    // plugin type, and the command hooks' `HookRequest`/`HookProject` (with `dir`) are not
    // plugin-facing.
    assert_eq!(path_props(&defs), Vec::<(String, String)>::new());
    for t in ["HookRequest", "HookProject"] {
        assert!(
            !defs.contains_key(t),
            "{t} is a command hook's, not a plugin's"
        );
    }
    let props: Vec<&String> = defs["PluginHookProject"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(props, ["id"]);
    // The walk itself finds what it looks for.
    let mut planted = defs.clone();
    planted.insert(
        "Planted".into(),
        json!({ "properties": { "lib": {}, "nested": { "properties": { "path": {} } } } }),
    );
    assert_eq!(
        path_props(&planted),
        [
            ("Planted".to_owned(), "lib".to_owned()),
            ("Planted".to_owned(), "path".to_owned())
        ]
    );
}
