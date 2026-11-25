//! A snapshot from a newer model (audit PLUG-1, owner decision D5): a plugin built against
//! model schema N reads a project of schema N+1 that carries values its fin-core does not know.
//! The SDK decodes it without failing; each model entity (timeline, track, item, asset, bin,
//! style) that does not decode is set aside whole, with its JSON pointer and raw JSON, and
//! never kept in part or mapped to a known value. Reading the project then needs an explicit
//! opt-in to the partial one.

mod support;

use std::thread::JoinHandle;

use fin_core::model::{SCHEMA_VERSION, Track, TrackKind, new_project};
use fin_core::{Item, ItemBody, Rational};
use fin_jobs::worker::Channel;
use fin_jobs::{JobError, WorkerMsg};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::runtime;
use fin_plugin_sdk::snapshot::{SetAside, Snapshot};
use serde_json::Value;
use support::*;

/// Reads the snapshot: whether `project()` refuses, and what the partial project holds.
#[derive(Default)]
struct Reader;

impl Plugin for Reader {
    fn command(&mut self, host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        assert_eq!(call.name, "read");
        let s: Snapshot = host.snapshot()?;
        let refused = s.project().err().map(|e| serde_json::to_value(e).unwrap());
        let p = s.partial_project();
        let tracks: Vec<Value> = p.timelines[0]
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "id": t.id,
                    "hostIndex": s.host_index("/timelines/0/tracks", i),
                    "items": t.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
                })
            })
            .collect();
        let value = json!({
            "assets": p.assets.keys().collect::<Vec<_>>(),
            "tracks": tracks,
            "schemaVersion": p.schema_version,
            "unknown": s.unknown(),
            "refused": refused,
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

fn value(m: WorkerMsg) -> Value {
    match m {
        WorkerMsg::Result { value, .. } => value["value"].clone(),
        m => panic!("a result, got {m:?}"),
    }
}

fn clip(id: &str, at: i64, asset: &str) -> Item {
    Item::new(
        id,
        Rational::from_int(at),
        Rational::from_int(1),
        ItemBody::Clip {
            asset: asset.into(),
            source_in: Rational::from_int(0),
            speed: Rational::from_int(1),
        },
    )
}

/// A schema-N project: two assets; three tracks, the first with five clips (the third with two
/// keyframes, the fourth with an effect).
fn project() -> Value {
    let mut p = new_project("p1".into(), "Talk".into(), Rational::from_int(25)).unwrap();
    let mut v1 = Track::new("t1", TrackKind::Video, "V1");
    for (i, asset) in ["a1", "a2", "a1", "a1", "a1"].iter().enumerate() {
        v1.items.push(clip(&format!("i{i}"), i as i64, asset));
    }
    p.timelines[0].tracks = vec![
        v1,
        Track::new("t2", TrackKind::Video, "V2"),
        Track::new("t3", TrackKind::Audio, "A1"),
    ];
    let mut v = serde_json::to_value(&p).unwrap();
    for id in ["a1", "a2"] {
        v["assets"][id] = json!({
            "id": id, "kind": "media",
            "location": { "root": { "kind": "project" }, "path": format!("media/{id}.mp4") },
            "fingerprint": format!("fp-{id}"),
        });
    }
    let items = v["timelines"][0]["tracks"][0]["items"]
        .as_array_mut()
        .unwrap();
    items[3]["keyframes"] = json!({ "opacity": [
        { "id": "k1", "at": "0", "value": 1.0, "interp": { "type": "linear" } },
        { "id": "k2", "at": "1/2", "value": 0.5, "interp": { "type": "linear" } },
    ] });
    items[4]["effects"] = json!([
        { "id": "e1", "kind": "blur", "params": { "radius": 2.0, "amount": 1.0 } },
    ]);
    v
}

/// The same project as a schema N+1 host sends it.
fn newer() -> Value {
    let mut v = project();
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v["assets"]["a2"]["kind"] = json!("hologram");
    // A new field older code ignores, as ever.
    v["assets"]["a1"]["sparkle"] = json!(true);
    let tracks = v["timelines"][0]["tracks"].as_array_mut().unwrap();
    let items = tracks[0]["items"].as_array_mut().unwrap();
    // A new item kind; a new blend mode on a known kind.
    items[1]["kind"] = json!("hologramClip");
    items[2]["blend"] = json!("dissolve");
    // The reviewer's probe: one of two keyframes with a new interpolation, and an effect param
    // of a new shape. Keeping the rest of either item would map it to something it is not.
    items[3]["keyframes"]["opacity"][1]["interp"] = json!({ "type": "spring", "k": 3 });
    items[4]["effects"][0]["params"]["amount"] = json!({ "curve": [0, 1] });
    // A new track kind, between two known tracks.
    tracks[1]["kind"] = json!("hologram");
    v
}

#[test]
fn an_older_sdk_reads_a_newer_snapshot_by_whole_entities() {
    let sent = newer();
    let got = value(read(&sent));
    // Reading the project as if it were whole is refused.
    assert_eq!(got["refused"]["code"], "PLUGIN_PROTOCOL");
    assert_eq!(got["refused"]["details"]["reason"], "snapshotPartial");
    assert_eq!(got["schemaVersion"], json!(SCHEMA_VERSION + 1));
    // The partial project holds every entity it can decode, whole.
    assert_eq!(got["assets"], json!(["a1"]));
    assert_eq!(
        got["tracks"],
        json!([
            { "id": "t1", "hostIndex": 0, "items": ["i0"] },
            { "id": "t3", "hostIndex": 2, "items": [] },
        ])
    );
    // What it cannot decode survives whole, by pointer into the snapshot as sent.
    let items = "/timelines/0/tracks/0/items";
    let unknown: Vec<SetAside> = serde_json::from_value(got["unknown"].clone()).unwrap();
    let pointers: Vec<&str> = unknown.iter().map(|u| u.pointer.as_str()).collect();
    assert_eq!(
        pointers,
        [
            "/assets/a2".to_string(),
            format!("{items}/1"),
            format!("{items}/2"),
            format!("{items}/3"),
            format!("{items}/4"),
            "/timelines/0/tracks/1".to_string(),
        ]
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

    // A newer snapshot with nothing unknown is whole: `project()` reads it.
    let mut v = project();
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    let got = value(read(&v));
    assert_eq!(got["unknown"], json!([]));
    assert_eq!(got["refused"], Value::Null);
    assert_eq!(
        got["tracks"][0]["items"],
        json!(["i0", "i1", "i2", "i3", "i4"])
    );
}

#[test]
fn an_unknown_value_outside_every_entity_is_refused() {
    // Only a whole entity is set aside; anything else that does not decode fails the read.
    let mut v = project();
    v["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    v["rate"] = json!({ "variable": true });
    let e = match read(&v) {
        WorkerMsg::Error { error, .. } => error,
        m => panic!("an error, got {m:?}"),
    };
    assert_eq!(
        (e.code.as_str(), e.details["reason"].clone()),
        ("PLUGIN_PROTOCOL", json!("snapshotVocabulary"))
    );
}

#[test]
fn every_corpus_project_reads_whole() {
    // The newer-schema path sets nothing aside that this model decodes: the eval corpus covers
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
        let s = fin_plugin_sdk::snapshot::read(&serde_json::to_vec(&project).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        assert_eq!(s.unknown(), [], "{}", path.display());
        let whole = s.project().unwrap();
        assert_eq!(whole.timelines, strict.timelines, "{}", path.display());
        assert_eq!(whole.assets, strict.assets, "{}", path.display());
        seen += 1;
    }
    assert!(seen >= 20, "the corpus is where it was");
}

#[test]
fn the_reader_floor_reads_as_part_of_the_snapshot() {
    // The host serves `project.snapshot` with the reader floor `snapshot.get` carries (arch D39,
    // #637, #725): at the SDK's own schema the key is no unknown value, and the project is whole.
    let mut v = project();
    v[fin_core::upgrade::SNAPSHOT_FLOOR_KEY] = json!(SCHEMA_VERSION - 1);
    let got = value(read(&v));
    assert_eq!(got["unknown"], json!([]));
    assert_eq!(got["refused"], Value::Null);
    assert_eq!(
        got["tracks"][0]["items"],
        json!(["i0", "i1", "i2", "i3", "i4"])
    );
}
