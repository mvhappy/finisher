//! A snapshot from a newer model (audit PLUG-1, owner decision D5): a plugin built against
//! model schema N reads a project of schema N+1 that carries enum values its fin-core does
//! not know. The SDK decodes it without failing; each entity holding an unknown value is set
//! aside whole, with its JSON pointer and raw JSON, and is never mapped to a known value.

mod support;

use std::thread::JoinHandle;

use fin_core::model::{SCHEMA_VERSION, new_project};
use fin_core::{Item, ItemBody, Rational};
use fin_jobs::worker::Channel;
use fin_jobs::{JobError, WorkerMsg};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::runtime;
use fin_plugin_sdk::snapshot::{SetAside, decode};
use serde_json::Value;
use support::*;

#[derive(Default)]
struct Reader;

impl Plugin for Reader {
    fn command(&mut self, host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        assert_eq!(call.name, "read");
        let s = host.snapshot()?;
        let items: Vec<&str> = s.timelines[0].tracks[0]
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        let value = json!({
            "assets": s.assets.keys().collect::<Vec<_>>(),
            "items": items,
            "schemaVersion": s.schema_version,
            "unknown": s.unknown,
        });
        Ok(CommandOut::Data { value })
    }
}

fn start() -> (FakeHost, JoinHandle<i32>) {
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    let chan = Channel {
        input: Box::new(in_r),
        output: Box::new(out_w),
        hard_exit: false,
        self_sandbox: None,
        pid: 7,
    };
    let run = std::thread::spawn(move || runtime::run_on::<Reader>(chan, false));
    (FakeHost::new(Box::new(in_w), Box::new(out_r)), run)
}

fn read(project: &Value) -> WorkerMsg {
    let bytes = serde_json::to_vec(project).unwrap();
    let (mut host, run) = start();
    host.hello();
    host.send(&command("j1", "read", json!({}), 9));
    let (m, _) = host
        .serve(|c| -> Result<Value, JobError> { Ok(snapshot_page(&bytes, 256, asked_page(c), 9)) });
    assert_eq!(run.join().unwrap(), 0);
    m
}

/// A schema-N project with two assets and three items, as JSON.
fn project() -> Value {
    let mut p = new_project("p1".into(), "Talk".into(), Rational::from_int(25)).unwrap();
    for (i, asset) in ["a1", "a2", "a1"].iter().enumerate() {
        p.timelines[0].tracks[0].items.push(Item::new(
            format!("i{i}"),
            Rational::from_int(i as i64),
            Rational::from_int(1),
            ItemBody::Clip {
                asset: (*asset).into(),
                source_in: Rational::from_int(0),
                speed: Rational::from_int(1),
            },
        ));
    }
    let mut v = serde_json::to_value(&p).unwrap();
    for id in ["a1", "a2"] {
        v["assets"][id] = json!({
            "id": id, "kind": "media", "path": format!("media/{id}.mp4"),
            "fingerprint": format!("fp-{id}"),
        });
    }
    v
}

/// The same project as a schema N+1 host sends it: a new asset kind, a new item body kind, a
/// new blend mode on an existing item, and a new field (which older code ignores as ever).
fn newer() -> Value {
    let mut v = project();
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v["assets"]["a2"]["kind"] = json!("hologram");
    v["assets"]["a1"]["sparkle"] = json!(true);
    let items = v["timelines"][0]["tracks"][0]["items"]
        .as_array_mut()
        .unwrap();
    items[1]["kind"] = json!("hologramClip");
    items[2]["blend"] = json!("dissolve");
    v
}

#[test]
fn an_older_sdk_reads_a_newer_snapshot() {
    let sent = newer();
    let value = match read(&sent) {
        WorkerMsg::Result { value, .. } => value["value"].clone(),
        m => panic!("a result, got {m:?}"),
    };
    // What the SDK knows is decoded; nothing unknown is mapped to a known value.
    assert_eq!(value["assets"], json!(["a1"]));
    assert_eq!(value["items"], json!(["i0"]));
    assert_eq!(value["schemaVersion"], json!(SCHEMA_VERSION + 1));
    // What it does not know survives whole, by pointer into the snapshot as sent.
    let items = "/timelines/0/tracks/0/items";
    let unknown: Vec<SetAside> = serde_json::from_value(value["unknown"].clone()).unwrap();
    let pointers: Vec<&str> = unknown.iter().map(|u| u.pointer.as_str()).collect();
    assert_eq!(
        pointers,
        ["/assets/a2", &format!("{items}/1"), &format!("{items}/2")]
    );
    for u in &unknown {
        assert_eq!(&u.value, sent.pointer(&u.pointer).unwrap(), "{}", u.pointer);
    }
}

#[test]
fn a_snapshot_of_this_model_stays_strict() {
    // At the SDK's own schema an unknown value is a broken host, not a newer one.
    let mut v = newer();
    v["schemaVersion"] = json!(SCHEMA_VERSION);
    let e = match read(&v) {
        WorkerMsg::Error { error, .. } => error,
        m => panic!("an error, got {m:?}"),
    };
    assert_eq!(
        (e.code.as_str(), e.details["reason"].clone()),
        ("PLUGIN_PROTOCOL", json!("snapshotJson"))
    );

    // And a newer snapshot with nothing unknown decodes with nothing set aside.
    let mut v = project();
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    let value = match read(&v) {
        WorkerMsg::Result { value, .. } => value["value"].clone(),
        m => panic!("a result, got {m:?}"),
    };
    assert_eq!(value["unknown"], json!([]));
    assert_eq!(value["items"], json!(["i0", "i1", "i2"]));
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
enum Shade {
    Light,
    Dark,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[allow(dead_code)]
struct Doc {
    shade: Shade,
    #[serde(default)]
    list: Vec<Shade>,
    #[serde(default)]
    map: std::collections::BTreeMap<String, Shade>,
}

#[test]
fn an_unknown_value_outside_any_collection_is_reported() {
    // Set aside from lists and maps (nearest collection entry), refused anywhere else.
    let (doc, unknown) = decode::<Doc>(json!({
        "shade": "dark",
        "list": ["light", "dim", "dark"],
        "map": { "a": "dim", "b": "light" },
    }))
    .unwrap();
    assert_eq!(doc.list.len(), 2);
    assert_eq!(doc.map.keys().collect::<Vec<_>>(), ["b"]);
    let pointers: Vec<&str> = unknown.iter().map(|u| u.pointer.as_str()).collect();
    assert_eq!(pointers, ["/list/1", "/map/a"]);
    assert_eq!(unknown[0].value, json!("dim"));

    let e = decode::<Doc>(json!({ "shade": "dim" })).unwrap_err();
    assert_eq!(e.details["reason"], "snapshotVocabulary");
    assert_eq!(e.details["pointer"], "/shade");
    assert_eq!(e.details["value"], "dim");
}

#[test]
fn every_corpus_project_matches_the_vocabulary() {
    // The vocabulary check never sets aside what this model decodes: the eval corpus covers
    // every item kind, effects, keyframes, masks, captions, transitions and nesting.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fin-core/tests/eval_corpus/projects");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut project = doc["project"].clone();
        let strict: fin_core::model::Project = serde_json::from_value(project.clone()).unwrap();
        project["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        let (tolerant, unknown) = decode::<fin_core::model::Project>(project)
            .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        assert_eq!(unknown, [], "{}", path.display());
        assert_eq!(tolerant.timelines, strict.timelines, "{}", path.display());
        assert_eq!(tolerant.assets, strict.assets, "{}", path.display());
        seen += 1;
    }
    assert!(seen >= 20, "the corpus is where it was");
}
