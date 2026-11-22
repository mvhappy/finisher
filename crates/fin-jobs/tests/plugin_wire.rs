//! Plugin protocol 1.0's wire (arch D46, #312; plan Task 7): the plugin-facing `start` the job
//! host projects from the envelope's, the `hello` extension naming the plugin protocol, and
//! the protocol constants.

use std::path::PathBuf;

use fin_jobs::plugin_wire::{
    HelloPlugin, PLUGIN_MAX_PATH_BYTES, PLUGIN_PROTOCOL, PLUGIN_WIRE_MINOR, PLUGIN_WIRE_V,
    PluginFile, PluginStart, ProjectError, encode_start, parse_protocol,
};
use fin_jobs::{
    Dirs, FileGrant, FileMode, Hello, HelperGrant, HelperKind, Limits, Role, Start, StartJob,
};
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

fn grant(name: &str, path: &str, mode: FileMode, bytes: Option<u64>) -> FileGrant {
    FileGrant {
        name: name.into(),
        path: PathBuf::from(path),
        mode,
        bytes,
    }
}

fn envelope_start(files: Vec<FileGrant>) -> Start {
    Start {
        job: StartJob {
            id: "j1".into(),
            kind: "analyze".into(),
            kind_version: 1,
            params: json!({ "analyzer": "speech" }),
            checkpoint: None,
            attempt: 2,
            extra: Some(json!({ "hostApi": "1.2.0", "opaque": [1, 2] })),
        },
        limits: Limits {
            alive_ms: 5000,
            memory_bytes: Some(1 << 30),
            read_bytes_per_sec: None,
        },
        files,
        helpers: vec![HelperGrant {
            id: "h1".into(),
            kind: HelperKind::Codec,
            files: vec!["in/pcm.raw".into()],
        }],
        dirs: Dirs {
            job: PathBuf::from("/srv/fin/jobs/j1"),
            tmp: PathBuf::from("/srv/fin/jobs/j1/tmp"),
        },
        diagnostics: true,
    }
}

/// Every string in `v`.
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|i| strings(i, out)),
        Value::Object(m) => m.values().for_each(|i| strings(i, out)),
        _ => {}
    }
}

#[test]
fn constants() {
    assert_eq!(PLUGIN_PROTOCOL, "1.0");
    assert_eq!((PLUGIN_WIRE_V, PLUGIN_WIRE_MINOR), (1, 0));
    assert_eq!(parse_protocol(PLUGIN_PROTOCOL), Some((1, 0)));
    assert_eq!(parse_protocol("2.13"), Some((2, 13)));
    for bad in [
        "", "1", "1.", ".0", "1.0.0", "v1.0", "1.x", "+1.0", "1 .0", "１.0",
    ] {
        assert_eq!(parse_protocol(bad), None, "{bad:?}");
    }
}

#[test]
fn projection_maps_in_and_out_files_to_handles() {
    let s = envelope_start(vec![
        grant(
            "in/pcm.raw",
            "/srv/fin/jobs/j1/in/pcm.raw",
            FileMode::Read,
            Some(64),
        ),
        grant(
            "in/frames/0001.bin",
            "/srv/fin/jobs/j1/in/frames/0001.bin",
            FileMode::Read,
            None,
        ),
        grant(
            "out/transcript.json",
            "/srv/fin/jobs/j1/out/transcript.json",
            FileMode::Write,
            Some(0),
        ),
        grant("out/", "/srv/fin/jobs/j1/out/", FileMode::ReadWrite, None),
    ]);
    let p = PluginStart::project(&s).unwrap();
    assert_eq!(
        p.job, s.job,
        "the job and its opaque `extra` pass unchanged"
    );
    assert_eq!(p.limits, s.limits);
    let file = |name: &str, handle: &str, path: &str, mode, bytes| PluginFile {
        name: name.into(),
        handle: handle.into(),
        path: path.into(),
        mode,
        bytes,
    };
    assert_eq!(
        p.files,
        [
            file("in/pcm.raw", "in", "pcm.raw", FileMode::Read, Some(64)),
            file(
                "in/frames/0001.bin",
                "in",
                "frames/0001.bin",
                FileMode::Read,
                None
            ),
            file(
                "out/transcript.json",
                "out",
                "transcript.json",
                FileMode::Write,
                Some(0)
            ),
            file("out/", "out", "", FileMode::ReadWrite, None),
        ]
    );
    // A directory grant is its handle's root: no path.
    assert_eq!(
        (p.files[3].handle.as_str(), p.files[3].path.as_str()),
        ("out", "")
    );
    // On the wire: `t: start`, no `dirs`, `helpers` or `diagnostics`, and no absolute path.
    let line = encode_start(7, &p).unwrap();
    let v: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(
        (v["t"].as_str(), v["seq"].as_u64()),
        (Some("start"), Some(7))
    );
    assert_eq!(v["v"], json!(1));
    for gone in ["dirs", "helpers", "diagnostics"] {
        assert!(v.get(gone).is_none(), "{gone}");
    }
    let mut all = Vec::new();
    strings(&v, &mut all);
    assert!(
        all.iter()
            .all(|s| !s.starts_with('/') && !s.contains("/srv/")),
        "{all:?}"
    );
    // It decodes back.
    let back: PluginStart = serde_json::from_value(v).unwrap();
    assert_eq!(back, p);
}

#[test]
fn projection_refuses_files_outside_in_and_out() {
    for name in [
        "pcm.raw",
        "tmp/x",
        "in",
        "inx/a",
        "in/../x",
        "in//a",
        "in/./a",
        "out/a/../../b",
        "in/a\\b",
        "out/c:x",
    ] {
        let s = envelope_start(vec![grant(name, "/abs/x", FileMode::Read, None)]);
        let e: ProjectError = PluginStart::project(&s).expect_err(name);
        assert_eq!(e.name, name);
        assert!(e.to_string().contains(&format!("{name:?}")), "{e}");
    }
    // The path under the handle is at most PLUGIN_MAX_PATH_BYTES (the SDKs' relative-path
    // rule): one byte more is refused, a multi-byte character counted in UTF-8 bytes.
    let at_limit = format!("in/{}", "a".repeat(PLUGIN_MAX_PATH_BYTES));
    let s = envelope_start(vec![grant(&at_limit, "/abs/x", FileMode::Read, None)]);
    assert!(PluginStart::project(&s).is_ok());
    for name in [
        format!("in/{}", "a".repeat(PLUGIN_MAX_PATH_BYTES + 1)),
        format!("out/{}é", "a".repeat(PLUGIN_MAX_PATH_BYTES - 1)),
    ] {
        let s = envelope_start(vec![grant(&name, "/abs/x", FileMode::Read, None)]);
        assert_eq!(PluginStart::project(&s).expect_err(&name).name, name);
    }
    // No files: nothing to refuse.
    assert!(PluginStart::project(&envelope_start(vec![])).is_ok());
}

#[test]
fn plugin_start_decodes_leniently() {
    // A newer host's field is ignored; `files` may be absent.
    let v = json!({
        "job": { "id": "j1", "kind": "plugin.command", "kindVersion": 1, "params": {}, "attempt": 1 },
        "limits": { "aliveMs": 5000 },
        "future": true
    });
    let p: PluginStart = serde_json::from_value(v).unwrap();
    assert!(p.files.is_empty());
}

#[test]
fn hello_carries_the_plugin_protocol() {
    let hello = json!({
        "v": 1, "minor": 0, "role": "worker", "family": "plugin", "pid": 9,
        "plugin": { "protocol": "1.0" }
    });
    let h: Hello = serde_json::from_value(hello.clone()).unwrap();
    assert_eq!(
        h.plugin,
        Some(HelloPlugin {
            protocol: "1.0".into()
        })
    );
    assert_eq!(h.role, Role::Worker);
    assert_eq!(serde_json::to_value(&h).unwrap(), hello);
    // A bundled worker's hello has none, and writes none.
    let mut bare = hello;
    bare.as_object_mut().unwrap().remove("plugin");
    let h: Hello = serde_json::from_value(bare.clone()).unwrap();
    assert_eq!(h.plugin, None);
    assert_eq!(serde_json::to_value(&h).unwrap(), bare);
}

#[test]
fn plugin_start_schema_has_no_host_path() {
    let mut g = SchemaGenerator::new(SchemaSettings::draft2020_12());
    g.subschema_for::<PluginStart>();
    g.subschema_for::<HelloPlugin>();
    let defs = g.definitions().clone();
    assert!(defs.contains_key("PluginStart") && defs.contains_key("PluginFile"));
    fn walk(def: &str, v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(props)) = m.get("properties") {
                    for name in props.keys() {
                        let bad = ["dir", "dirs", "lib"].contains(&name.as_str())
                            || (name == "path" && def != "PluginFile");
                        if bad {
                            out.push(format!("{def}.{name}"));
                        }
                    }
                }
                m.values().for_each(|c| walk(def, c, out));
            }
            Value::Array(a) => a.iter().for_each(|c| walk(def, c, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, def) in &defs {
        walk(name, def, &mut out);
    }
    assert_eq!(out, Vec::<String>::new());
}

#[test]
fn a_plugin_reads_attach_as_unknown_whatever_its_payload() {
    use fin_jobs::codec::{Decoded, decode_plugin_host};
    // Plugin protocol 1.0 has no `attach`: dropped before its payload is decoded, so a frame
    // that would not decode as the envelope's `Attach` does not end the plugin.
    let line = json!({"v": fin_jobs::PROTOCOL, "seq": 1, "t": "attach", "id": 7}).to_string();
    match decode_plugin_host(line.as_bytes(), 1) {
        Ok(Decoded::Unknown { t, id }) => assert_eq!((t.as_str(), id), ("attach", Some(7))),
        other => panic!("{other:?}"),
    }
}
