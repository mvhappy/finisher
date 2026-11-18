//! `every_composable_command_round_trips` (plan 7G Task 2): each composable command's example,
//! planned through a line and through the shell words, sends the same ops and `argsHash`.

use std::cell::RefCell;
use std::path::Path;

use fin_core::{CommittedTx, CoreError, Rational, Tx};
use serde_json::{Value, json};

use super::{line, shell_write};
use crate::backend::{Backend, Probed, Snapshot, TxLookup};
use crate::commands::{Builder, Globals, Write, write};
use crate::registry;
/// Plans every write against one snapshot and records the transaction it sends.
struct Recording {
    snapshot: Snapshot,
    sent: RefCell<Vec<Tx>>,
}

impl Backend for Recording {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        Ok(self.snapshot.clone())
    }
    fn commit(&self, tx: &Tx, _generation: Option<&Value>) -> Result<CommittedTx, CoreError> {
        self.sent.borrow_mut().push(tx.clone());
        Err(CoreError::new("RECORDED", "recorded, not committed"))
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        Ok(TxLookup::Unknown)
    }
    fn project_call(&self, tag: &str, _payload: Value) -> Result<Value, CoreError> {
        Err(CoreError::new("SERVER_UNAVAILABLE", tag))
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, path: &Path) -> Result<Probed, CoreError> {
        Ok(serde_json::from_value(json!({
            "path": path.display().to_string(), "kind": "media", "duration": "60",
            "video": { "width": 1920, "height": 1080, "rate": "30" }, "fingerprint": "new",
        }))
        .unwrap())
    }
    fn create_project(
        &self,
        _: &Path,
        _: &str,
        _: Rational,
        _: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

/// `cli_edit.rs`'s project (rate 30; tl1 with t1 video c1 [0,5) c2 [5,10) linked to c3/c4 on
/// t2 audio with crossfade tr1, t3 locked c5, t4 empty audio, t6 img1 and g1; marker m1; tl2
/// with t5 (c6 [0,5) a2); bins b1 ⊃ b2; assets a1–a5) with an empty caption track t7.
fn base() -> Value {
    let clip = |id: &str, start: &str, asset: &str, link: Option<&str>| {
        let mut c = json!({ "id": id, "kind": "clip", "asset": asset, "start": start,
                            "sourceIn": start, "duration": "5" });
        if let Some(l) = link {
            c["link"] = json!(l);
        }
        c
    };
    let mut c5 = clip("c5", "0", "a2", None);
    c5["duration"] = json!("2");
    let media = |id: &str, audio: bool| {
        let mut a = json!({ "id": id, "kind": "media", "path": format!("/m/{id}.mp4"), "duration": "60",
                            "video": { "width": 1920, "height": 1080, "rate": "30" }, "fingerprint": id });
        if audio {
            a["audio"] = json!({ "sampleRate": 48000, "channels": 2 });
        }
        a
    };
    json!({
        "id": "p1", "name": "Demo", "schemaVersion": 2, "rate": "30",
        "timelines": [
            { "id": "tl1", "name": "Timeline 1", "rate": "30", "resolution": { "width": 1080, "height": 1920 },
              "markers": [{ "id": "m1", "at": "2", "label": "drop" }],
              "tracks": [
                { "id": "t1", "kind": "video", "name": "V1", "items": [
                    clip("c1", "0", "a1", Some("lk1")), clip("c2", "5", "a1", Some("lk2")) ] },
                { "id": "t2", "kind": "audio", "name": "A1", "items": [
                    clip("c3", "0", "a1", Some("lk1")), clip("c4", "5", "a1", Some("lk2")) ],
                  "transitions": [{ "id": "tr1", "between": ["c3", "c4"], "kind": "crossfade", "duration": "1" }] },
                { "id": "t3", "kind": "video", "name": "V2", "lock": true, "items": [c5] },
                { "id": "t4", "kind": "audio", "name": "A2", "items": [] },
                { "id": "t6", "kind": "video", "name": "V3", "items": [
                    { "id": "img1", "kind": "image", "asset": "a3", "start": "0", "duration": "3" },
                    { "id": "g1", "kind": "graphic", "asset": "a4", "start": "3", "duration": "3" } ] },
                { "id": "t7", "kind": "caption", "name": "C1", "items": [] },
              ] },
            { "id": "tl2", "name": "Alt", "rate": "25", "resolution": { "width": 1920, "height": 1080 },
              "tracks": [{ "id": "t5", "kind": "video", "name": "V1", "items": [clip("c6", "0", "a2", None)] }] },
        ],
        "bins": { "b1": { "id": "b1", "name": "Footage" }, "b2": { "id": "b2", "name": "Sub", "parent": "b1" } },
        "assets": {
            "a1": media("a1", true), "a2": media("a2", false),
            "a3": { "id": "a3", "kind": "image", "path": "/m/a3.png", "fingerprint": "a3",
                    "image": { "width": 640, "height": 480 } },
            "a4": { "id": "a4", "kind": "lottieTemplate", "path": "/m/a4.json", "fingerprint": "a4", "duration": "3",
                    "lottie": { "width": 1080, "height": 1920, "rate": "30", "duration": "3",
                                "slots": [{ "id": "title", "kind": "text" }, { "id": "tint", "kind": "color" }] } },
            "a5": media("a5", false),
        },
    })
}

/// [`base`] after the setup commands (captions, an effect, a keyframe, a style), planned
/// through the shell path; `words` is the caption import's file.
fn recording(words: &Path) -> Recording {
    let project = fin_core::upcast_snapshot(base()).unwrap();
    let blank = Recording {
        snapshot: Snapshot {
            rev: 7,
            project,
            generation: None,
        },
        sent: RefCell::default(),
    };
    let w = words.display().to_string();
    let setup: [&[&str]; 4] = [
        &[
            "caption",
            "import",
            "--track",
            "t7",
            "--words",
            &w,
            "--style",
            "preset:bold",
        ],
        &["effect", "add", "c1", "blur"],
        &["keyframe", "set", "c1", "opacity", "--at", "0", "0.5"],
        &["style", "add", "--name", "Big"],
    ];
    let mut b = Builder::new(&blank, &Globals::default()).unwrap();
    for s in setup {
        let step = shell_write(s).unwrap();
        crate::commands::plan(&mut b, &step, None).unwrap_or_else(|e| panic!("{s:?}: {e:?}"));
    }
    Recording {
        snapshot: Snapshot {
            rev: 7,
            project: b.work.clone(),
            generation: None,
        },
        sent: RefCell::default(),
    }
}

/// One example per composable command: its line args and the shell words meaning the same.
fn examples(words: &str) -> Vec<(&'static str, Value, Vec<String>)> {
    let ex = |cmd: &'static str, args: Value, shell: &str| {
        (
            cmd,
            args,
            shell.split('|').map(str::to_string).collect::<Vec<_>>(),
        )
    };
    vec![
        ex(
            "asset.add",
            json!({ "path": "/m/new.mp4" }),
            "asset|add|/m/new.mp4",
        ),
        ex(
            "clip.insert",
            json!({ "track": "t1", "at": "after:c2", "asset": "a1", "in": "1s", "dur": "2s",
                                  "mode": "overwrite", "audioTrack": "t4" }),
            "clip|insert|--track|t1|--at|after:c2|--asset|a1|--in|1s|--dur|2s|--mode|overwrite|--audio-track|t4",
        ),
        ex(
            "clip.trim",
            json!({ "clip": "c1", "end": "-1s", "mode": "roll" }),
            "clip|trim|c1|--end|-1s|--mode|roll",
        ),
        ex(
            "clip.delete",
            json!({ "clip": "c2", "mode": "lift" }),
            "clip|delete|c2|--mode|lift",
        ),
        ex(
            "image.insert",
            json!({ "track": "t6", "at": "end", "asset": "a3", "dur": "2s" }),
            "image|insert|--track|t6|--at|end|--asset|a3|--dur|2s",
        ),
        ex(
            "graphic.insert",
            json!({ "track": "t6", "at": "end", "template": "a4", "slots": ["title=Hi"] }),
            "graphic|insert|--track|t6|--at|end|--template|a4|--slot|title=Hi",
        ),
        ex(
            "item.insert",
            json!({ "track": "t1", "at": "end", "nested": "tl2", "dur": "2s" }),
            "item|insert|--track|t1|--at|end|--nested|tl2|--dur|2s",
        ),
        ex(
            "item.move",
            json!({ "item": "g1", "to": "end" }),
            "item|move|g1|--to|end",
        ),
        ex(
            "item.split",
            json!({ "item": "c1", "at": "2s" }),
            "item|split|c1|--at|2s",
        ),
        ex(
            "item.delete",
            json!({ "item": "img1", "mode": "lift" }),
            "item|delete|img1|--mode|lift",
        ),
        ex(
            "item.trim",
            json!({ "item": "g1", "end": "-1s" }),
            "item|trim|g1|--end|-1s",
        ),
        ex(
            "item.slip",
            json!({ "item": "c2", "delta": "+2s" }),
            "item|slip|c2|+2s",
        ),
        ex(
            "item.slide",
            json!({ "item": "g1", "delta": "-1s" }),
            "item|slide|g1|-1s",
        ),
        ex(
            "item.link",
            json!({ "items": ["img1", "g1"] }),
            "item|link|img1|g1",
        ),
        ex("item.unlink", json!({ "target": "lk1" }), "item|unlink|lk1"),
        ex(
            "transition.set",
            json!({ "between": ["c1", "c2"], "dur": "1s", "curve": "equalPower", "noLinked": true }),
            "transition|set|--between|c1|c2|--dur|1s|--curve|equalPower|--no-linked",
        ),
        ex(
            "transition.remove",
            json!({ "transition": "tr1" }),
            "transition|remove|tr1",
        ),
        ex(
            "track.add",
            json!({ "kind": "audio", "index": 1, "name": "Music" }),
            "track|add|--kind|audio|--index|1|--name|Music",
        ),
        ex("track.remove", json!({ "track": "t4" }), "track|remove|t4"),
        ex(
            "track.move",
            json!({ "track": "t4", "index": 0 }),
            "track|move|t4|--index|0",
        ),
        ex(
            "track.set",
            json!({ "target": "t1", "path": "mute", "value": true }),
            "track|set|t1|mute|true",
        ),
        ex(
            "timeline.add",
            json!({ "name": "Cut 2", "rate": "25", "resolution": "1280x720" }),
            "timeline|add|--name|Cut 2|--rate|25|--resolution|1280x720",
        ),
        ex(
            "timeline.set",
            json!({ "target": "tl2", "path": "name", "value": "Alt 2" }),
            "timeline|set|tl2|name|Alt 2",
        ),
        ex(
            "timeline.remove",
            json!({ "timeline": "tl2" }),
            "timeline|remove|tl2",
        ),
        ex(
            "marker.add",
            json!({ "at": "3s", "label": "beat", "color": "#ff0000" }),
            "marker|add|--at|3s|--label|beat|--color|#ff0000",
        ),
        ex(
            "marker.set",
            json!({ "target": "m1", "path": "label", "value": "drop 2" }),
            "marker|set|m1|label|drop 2",
        ),
        ex(
            "marker.remove",
            json!({ "marker": "m1" }),
            "marker|remove|m1",
        ),
        ex(
            "bin.add",
            json!({ "name": "Music", "parent": "b1" }),
            "bin|add|--name|Music|--parent|b1",
        ),
        ex("bin.move", json!({ "bin": "b2" }), "bin|move|b2"),
        ex("bin.remove", json!({ "bin": "b2" }), "bin|remove|b2"),
        ex(
            "asset.move",
            json!({ "asset": "a5", "bin": "b1" }),
            "asset|move|a5|--bin|b1",
        ),
        ex("asset.remove", json!({ "asset": "a5" }), "asset|remove|a5"),
        ex(
            "param.set",
            json!({ "target": "c2", "path": "opacity", "value": 0.5 }),
            "param|set|c2|opacity|0.5",
        ),
        ex(
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "at": "1s", "value": "0.25", "interp": "easeIn" }),
            "keyframe|set|c1|opacity|--at|1s|0.25|--interp|easeIn",
        ),
        ex(
            "keyframe.remove",
            json!({ "item": "c1", "path": "opacity", "at": "0" }),
            "keyframe|remove|c1|opacity|--at|0",
        ),
        ex(
            "effect.add",
            json!({ "item": "c2", "kind": "blur", "index": 0 }),
            "effect|add|c2|blur|--index|0",
        ),
        ex(
            "effect.remove",
            json!({ "item": "c1", "effect": "fx1" }),
            "effect|remove|c1|fx1",
        ),
        ex(
            "effect.move",
            json!({ "item": "c1", "effect": "fx1", "index": 0 }),
            "effect|move|c1|fx1|--index|0",
        ),
        ex(
            "mask.set",
            json!({ "item": "c1", "matte": "a2", "feather": 2.5, "invert": true }),
            "mask|set|c1|--matte|a2|--feather|2.5|--invert",
        ),
        ex("mask.remove", json!({ "item": "c1" }), "mask|remove|c1"),
        ex(
            "caption.import",
            json!({ "track": "t7", "words": words, "style": "preset:bold", "at": "20s" }),
            &format!("caption|import|--track|t7|--words|{words}|--style|preset:bold|--at|20s"),
        ),
        ex(
            "caption.set-text",
            json!({ "item": "cap1", "text": "w:3..w:9 stays" }),
            "caption|set-text|cap1|w:3..w:9 stays",
        ),
        ex(
            "caption.split",
            json!({ "item": "cap1", "word": 1 }),
            "caption|split|cap1|--word|1",
        ),
        ex(
            "caption.merge",
            json!({ "item": "cap1", "with": "cap2" }),
            "caption|merge|cap1|cap2",
        ),
        ex(
            "caption.style",
            json!({ "item": "cap1", "style": "preset:bold", "clear": true }),
            "caption|style|cap1|preset:bold|--clear",
        ),
        ex(
            "style.add",
            json!({ "name": "Small", "from": "preset:bold" }),
            "style|add|--name|Small|--from|preset:bold",
        ),
        ex(
            "style.set",
            json!({ "target": "st1", "path": "name", "value": "Huge" }),
            "style|set|st1|name|Huge",
        ),
        ex(
            "style.remove",
            json!({ "style": "st1" }),
            "style|remove|st1",
        ),
        ex(
            "fonts.pin",
            json!({ "family": "Inter", "weight": 700, "italic": true }),
            "fonts|pin|Inter|--weight|700|--italic",
        ),
        ex(
            "fonts.repin",
            json!({ "key": "inter-700" }),
            "fonts|repin|inter-700",
        ),
        ex(
            "fonts.unpin",
            json!({ "key": "inter-700" }),
            "fonts|unpin|inter-700",
        ),
    ]
}

/// The examples that cannot plan without a server (the font catalog): both paths
/// must still refuse alike.
const REFUSED_ALIKE: &[&str] = &["fonts.pin", "fonts.repin"];

/// What one path sent: the transaction's ops and `argsHash`, or the refusal.
fn planned(
    backend: &Recording,
    step: Result<Write, CoreError>,
) -> Result<(Value, Option<String>), Value> {
    let globals = Globals {
        idem_key: Some("k1".into()),
        ..Globals::default()
    };
    backend.sent.borrow_mut().clear();
    let step = step.map_err(|e| json!({ "parse": e.code, "message": e.message }))?;
    let err = write(backend, &globals, step).expect_err("never committed");
    match backend.sent.borrow().first() {
        Some(tx) => Ok((json!(tx.ops), tx.args_hash.clone())),
        None => Err(json!({ "code": err.code, "details": err.details })),
    }
}

#[test]
fn every_composable_command_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.json");
    let words = r#"[{"text":"one","start":"0","end":"1"},{"text":"two","start":"1","end":"2"},{"text":"three","start":"2","end":"3"}]"#;
    std::fs::write(&file, words).unwrap();
    let backend = recording(&file);
    let examples = examples(&file.display().to_string());
    let composable: Vec<&str> = registry::commands()
        .filter(|c| c.composable)
        .map(|c| c.name)
        .collect();
    let named: Vec<&str> = examples.iter().map(|e| e.0).collect();
    assert_eq!(
        named, composable,
        "one example per composable command, in registry order"
    );
    for (cmd, args, words) in examples {
        let via_line = planned(&backend, line(cmd, args));
        let shell_words: Vec<&str> = words.iter().map(String::as_str).collect();
        let via_shell = planned(&backend, shell_write(&shell_words));
        assert_eq!(via_line, via_shell, "{cmd}: line and shell differ");
        assert_eq!(
            via_line.is_err(),
            REFUSED_ALIKE.contains(&cmd),
            "{cmd}: {via_line:?}"
        );
        if let Ok((ops, hash)) = &via_line {
            assert!(
                ops.as_array().is_some_and(|o| !o.is_empty()),
                "{cmd}: no ops"
            );
            assert!(
                hash.as_deref().is_some_and(|h| h.starts_with("blake3:")),
                "{cmd}"
            );
        }
    }
}
