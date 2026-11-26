//! `every_composable_command_round_trips` (plan 7G Task 2): each composable command's examples
//! (its row's [`registry::Example`]s), planned through a line and through the shell words, send
//! the same ops and `argsHash`; and each placeholder kind a line allocates is one `echo_owner`
//! knows its command makes.

use std::cell::RefCell;
use std::path::Path;

use fin_core::{CommittedTx, CoreError, Rational, Tx};
use serde_json::{Value, json};

use super::{line_of, shell_call, shell_write};
use crate::backend::{Backend, Probed, Snapshot, TxLookup};
use crate::commands::lines::{Line, plan, properties};
use crate::commands::{Builder, Globals};
use crate::registry;

/// Every composable row's examples, `{words}` and `{srt}` (in an argument's value or a shell
/// word) standing for the test's files: `(command, line args, shell words)`.
fn examples(words: &str, srt: &str) -> Vec<(&'static str, Value, Vec<String>)> {
    let fill = |s: &str| s.replace("{words}", words).replace("{srt}", srt);
    let mut out = Vec::new();
    for c in registry::commands() {
        for e in c.examples {
            let mut args: Value = serde_json::from_str(e.args)
                .unwrap_or_else(|err| panic!("{}: example args {}: {err}", c.name, e.args));
            for v in args
                .as_object_mut()
                .into_iter()
                .flat_map(|o| o.values_mut())
            {
                if let Some(s) = v.as_str() {
                    *v = Value::String(fill(s));
                }
            }
            out.push((c.name, args, e.shell.split('|').map(fill).collect()));
        }
    }
    out
}

/// Plans every write against one snapshot and records the transaction it sends.
pub(super) struct Recording {
    snapshot: Snapshot,
    sent: RefCell<Vec<Tx>>,
}

impl Backend for Recording {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        Ok(self.snapshot.clone())
    }
    fn commit(
        &self,
        tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
        self.sent.borrow_mut().push(tx.clone());
        Err(CoreError::new("RECORDED", "recorded, not committed"))
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        Ok(TxLookup::Unknown)
    }
    fn project_call(&self, tag: &str, payload: Value) -> Result<Value, CoreError> {
        // Asset a1's transcript, one page (8C Task 20a): the paper edits and the import from a
        // transcript plan against it.
        if tag == "analysis.get" && (payload["asset"] == "a1" || payload["ref"].is_string()) {
            return Ok(a1_transcript());
        }
        Err(CoreError::new("SERVER_UNAVAILABLE", tag))
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, path: &Path) -> Result<Probed, CoreError> {
        Ok(serde_json::from_value(json!({
            "path": path.display().to_string(), "kind": "media", "duration": "60",
            "video": { "width": 1920, "height": 1080, "rate": "30" },
            "fingerprint": format!("fp2:{}", "0".repeat(64)),
            // The server roots a file outside the project in a linked folder (arch D40).
            "location": { "root": { "kind": "folder", "id": "01hzzzzzzzzzzzzzzzzzzzzzzz" },
                          "path": path.file_name().unwrap().to_str().unwrap() },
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
        let mut a = json!({ "id": id, "kind": "media", "location": { "root": { "kind": "legacy" }, "path": format!("/m/{id}.mp4") }, "duration": "60",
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
            "a3": { "id": "a3", "kind": "image", "location": { "root": { "kind": "legacy" }, "path": "/m/a3.png" }, "fingerprint": "a3",
                    "image": { "width": 640, "height": 480 } },
            "a4": { "id": "a4", "kind": "lottieTemplate", "location": { "root": { "kind": "legacy" }, "path": "/m/a4.json" }, "fingerprint": "a4", "duration": "3",
                    "lottie": { "width": 1080, "height": 1920, "rate": "30", "duration": "3",
                                "slots": [{ "id": "title", "kind": "text" }, { "id": "tint", "kind": "color" }] } },
            "a5": media("a5", false),
        },
    })
}

/// [`base`] after the setup commands (captions, an effect, a keyframe, a style), planned
/// through the shell path; `words` is the caption import's file.
impl Recording {
    /// [`base`] with `edit` made to its project.
    pub(super) fn edited(edit: impl FnOnce(&mut fin_core::Project)) -> Recording {
        let mut r = Recording::blank();
        edit(&mut r.snapshot.project);
        r
    }

    /// [`base`], as it is.
    pub(super) fn blank() -> Recording {
        Recording {
            snapshot: Snapshot {
                rev: 7,
                project: fin_core::upcast_snapshot(base()).unwrap(),
                generation: None,
                served_schema: None,
            },
            sent: RefCell::default(),
        }
    }
}

/// [`base`] (less its transitions unless `transitions`) after the setup commands.
fn recording(words: &Path, transitions: bool) -> Recording {
    let blank = Recording::edited(|p| {
        let tracks = p.timelines[0].tracks.iter_mut();
        tracks
            .filter(|_| !transitions)
            .for_each(|t| t.transitions.clear());
    });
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
            served_schema: None,
        },
        sent: RefCell::default(),
    }
}

/// The examples that cannot plan without a server (the font catalog; a matte asset is
/// probed by the server only): both paths must still refuse alike.
/// The snapshot's captions cite no transcript, so `caption.resync` is refused alike too.
const REFUSED_ALIKE: &[&str] = &[
    "fonts.pin",
    "fonts.repin",
    "asset.add --matte",
    "caption.resync",
];

/// The examples planned against the base less its crossfade tr1: a cut inside c1 splits its
/// linked c3, tr1's left item, and a paper edit refuses to drop that transition
/// (`transitionAtCut`, #724).
const WITHOUT_TRANSITIONS: &[&str] = &["transcript.cut"];

/// One `analysis.get` page holding asset a1's transcript: "one two three" at 1, 2 and 3 s.
fn a1_transcript() -> Value {
    let w = |text: &str, s: u64| {
        json!({ "text": text, "startMs": s, "endMs": s + 400, "conf": 0.9, "timing": "aligned",
                "filler": false })
    };
    json!({
        "artifact": "ar:transcript:0123456789abcdef", "kind": "transcript", "fingerprint": "a1",
        "contentBlake3": "h", "bytes": 1, "durationMs": 60_000, "createdAt": 1,
        "analyzer": "transcribe", "analyzerVersion": "1.0.0", "wordCount": 3, "cursor": 0,
        "nextCursor": null, "firstWord": 0, "firstSegment": 0, "firstSilence": 0,
        "transcript": { "language": "en",
                        "models": { "asr": "a", "aligner": "b", "corrector": "c" },
                        "words": [w("one", 1000), w("two", 2000), w("three", 3000)],
                        "segments": [{ "startMs": 1000, "endMs": 3400, "words": [0, 3] }],
                        "silences": [] },
    })
}

/// The idempotency key both paths plan under (so `argsHash` is computed).
fn keyed(g: Globals) -> Globals {
    Globals {
        idem_key: Some("k1".into()),
        ..g
    }
}

/// What a write sent: the transaction's ops and `argsHash`, or the refusal.
fn sent(
    backend: &Recording,
    r: Result<Value, CoreError>,
) -> Result<(Value, Option<String>), Value> {
    let err = r.expect_err("never committed");
    match backend.sent.borrow().first() {
        Some(tx) => Ok((json!(tx.ops), tx.args_hash.clone())),
        None => Err(json!({ "code": err.code, "details": err.details })),
    }
}

/// A line planned as `fin batch` and `fin apply` plan it: the outer call's globals (only the
/// key), the line's own timeline.
fn via_line(
    backend: &Recording,
    line: Result<Line, CoreError>,
) -> Result<(Value, Option<String>), Value> {
    backend.sent.borrow_mut().clear();
    let line = line.map_err(|e| json!({ "parse": e.code, "message": e.message }))?;
    let globals = keyed(Globals::default());
    let r = Builder::new(backend, &globals).and_then(|mut b| {
        let resolved = plan(&mut b, &line, None)?;
        b.finish(&globals, resolved)
    });
    sent(backend, r)
}

/// The shell call, with the globals it was given (`--timeline`, …).
fn via_shell(backend: &Recording, words: &[&str]) -> Result<(Value, Option<String>), Value> {
    backend.sent.borrow_mut().clear();
    let (step, globals) =
        shell_call(words).map_err(|e| json!({ "parse": e.code, "message": e.message }))?;
    sent(
        backend,
        crate::commands::write(backend, &keyed(globals), step),
    )
}

#[test]
fn every_composable_command_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.json");
    let words = r#"[{"text":"one","start":"0","end":"1"},{"text":"two","start":"1","end":"2"},{"text":"three","start":"2","end":"3"}]"#;
    std::fs::write(&file, words).unwrap();
    let srt = dir.path().join("subs.srt");
    std::fs::write(&srt, "1\n00:00:30,000 --> 00:00:31,000\nhello there\n").unwrap();
    // Each example plans against `backends[WITHOUT_TRANSITIONS.contains(..)]`.
    let backends = [recording(&file, true), recording(&file, false)];
    let examples = examples(&file.display().to_string(), &srt.display().to_string());
    // Every argument of every composable command is given in some example.
    let mut missing = Vec::new();
    for c in registry::commands().filter(|c| c.composable) {
        for p in properties(c.name) {
            if !examples
                .iter()
                .any(|(cmd, args, _)| *cmd == c.name && args.get(&p).is_some())
            {
                missing.push(format!("{} {p}", c.name));
            }
        }
    }
    assert!(missing.is_empty(), "no example gives: {missing:?}");
    assert!(examples.iter().any(|(_, a, _)| a.get("timeline").is_some()));
    for (cmd, args, words) in examples {
        let label = match args.get("matte") {
            Some(_) if cmd == "asset.add" => "asset.add --matte".to_string(),
            _ => cmd.to_string(),
        };
        let backend = &backends[usize::from(WITHOUT_TRANSITIONS.contains(&cmd))];
        if WITHOUT_TRANSITIONS.contains(&cmd) {
            let refused = via_line(&backends[0], line_of(cmd, args.clone())).unwrap_err();
            assert_eq!(refused["details"]["reason"], "transitionAtCut", "{refused}");
        }
        let a = via_line(backend, line_of(cmd, args.clone()));
        let shell_words: Vec<&str> = words.iter().map(String::as_str).collect();
        let b = via_shell(backend, &shell_words);
        assert_eq!(a, b, "{cmd} {args}: line and shell differ");
        assert_eq!(
            a.is_err(),
            REFUSED_ALIKE.contains(&label.as_str()),
            "{cmd} {args}: {a:?}"
        );
        if let Ok((ops, hash)) = &a {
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

/// `batch_bindings_for_every_create` (plan 7G Task 3): every op a batch line plans that creates
/// an entity binds a placeholder carrying the line's number (`$track3`, `$fx3`, `$kf3`,
/// `$cap1_3`), so a later line can name it; a placeholder the line names itself is its own.
#[test]
fn batch_bindings_for_every_create() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.json");
    let words = r#"[{"text":"one","start":"0","end":"1"},{"text":"two","start":"1","end":"2"}]"#;
    std::fs::write(&file, words).unwrap();
    let srt = dir.path().join("subs.srt");
    std::fs::write(&srt, "1\n00:00:30,000 --> 00:00:31,000\nhello there\n").unwrap();
    // Each example plans against `backends[WITHOUT_TRANSITIONS.contains(..)]`.
    let backends = [recording(&file, true), recording(&file, false)];
    let mut binds = std::collections::BTreeSet::new();
    for (cmd, args, _) in examples(&file.display().to_string(), &srt.display().to_string()) {
        let backend = &backends[usize::from(WITHOUT_TRANSITIONS.contains(&cmd))];
        backend.sent.borrow_mut().clear();
        let line = line_of(cmd, args.clone()).unwrap();
        let globals = Globals::default();
        let r = Builder::new(backend, &globals).and_then(|mut b| {
            let resolved = plan(&mut b, &line, Some(3))?;
            b.finish(&globals, resolved)
        });
        // An example this snapshot refuses (a matte that is media, the font catalog) plans
        // nothing to bind.
        let Some(tx) = backend.sent.borrow().first().cloned() else {
            assert!(r.is_err(), "{cmd} {args}: nothing sent");
            continue;
        };
        for op in &tx.ops {
            let Some(p) = op.allocates() else { continue };
            if args.to_string().contains(&format!("\"{p}\"")) {
                continue;
            }
            let base = p.trim_end_matches("_3").trim_end_matches('3');
            assert!(
                p.ends_with('3') && crate::commands::builder::suffixed(base, "3") == p,
                "{cmd}: {} binds {p}, not a line-3 name",
                op.name()
            );
            // A retry's echo owns it by this kind (`echo_owner`; keys by count instead).
            let kind = crate::commands::echo_owner::root(p);
            assert!(
                kind == "$kf" || crate::commands::echo_owner::may_allocate(cmd).contains(&kind),
                "{cmd}: {} allocates {kind}, not in echo_owner::may_allocate",
                op.name()
            );
            binds.insert(op.name());
        }
    }
    // Each op kind that creates an id, reached by some composable command.
    let creates = [
        "asset.add",
        "bin.add",
        "caption.split",
        "effect.add",
        "item.insert",
        "item.link",
        "item.split",
        "keyframe.set",
        "marker.add",
        "style.add",
        "timeline.add",
        "track.add",
        "transition.set",
    ];
    for c in creates {
        assert!(binds.contains(c), "no example line binds a {c}: {binds:?}");
    }
}

/// A batch of shell lines planned in one builder (`fin batch` numbers them from 1), and the
/// ops it sends.
fn batch_ops(backend: &Recording, lines: &[&[&str]]) -> Vec<fin_core::Op> {
    backend.sent.borrow_mut().clear();
    let globals = Globals::default();
    let mut b = Builder::new(backend, &globals).unwrap();
    for (i, words) in lines.iter().enumerate() {
        let step = shell_write(words).unwrap();
        crate::commands::plan(&mut b, &step, Some(i + 1))
            .unwrap_or_else(|e| panic!("{words:?}: {e:?}"));
    }
    let _ = b.finish(&globals, Value::Null);
    let sent = backend.sent.borrow();
    sent.first().expect("a transaction was sent").ops.clone()
}

/// The style each `caption.setStyle` of `ops` names.
fn restyled(ops: &[fin_core::Op]) -> Vec<String> {
    ops.iter()
        .filter_map(|op| match op {
            fin_core::Op::CaptionSetStyle(s) => Some(s.style.clone()),
            _ => None,
        })
        .collect()
}

/// #316 review: a preset's copy made by an earlier line of the batch is named by its
/// placeholder, never by the working id the builder's `MemIds` guessed (it must not reach a
/// record). Two `caption style` lines with one preset, and an import then a `caption style`.
#[test]
fn a_batch_names_an_earlier_lines_preset_copy_by_its_placeholder() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.json");
    let words = r#"[{"text":"one","start":"0","end":"1"},{"text":"two","start":"3","end":"4"}]"#;
    std::fs::write(&file, words).unwrap();
    let w = file.display().to_string();
    let import = |style: &'static str| -> Vec<&str> {
        vec![
            "caption", "import", "--track", "t7", "--words", &w, "--style", style,
        ]
    };
    let backend = Recording::blank();
    let clean = import("preset:clean");
    let ops = batch_ops(
        &backend,
        &[
            &clean,
            &["caption", "style", "$cap1_1", "preset:bold"],
            &["caption", "style", "$cap2_1", "preset:bold"],
        ],
    );
    assert_eq!(restyled(&ops), ["$copy2", "$copy2"], "{ops:#?}");
    let adds = ops.iter().filter(|op| op.name() == "style.add").count();
    assert_eq!(adds, 2, "one copy of each preset");

    let bold = import("preset:bold");
    let ops = batch_ops(
        &backend,
        &[&bold, &["caption", "style", "$cap1_1", "preset:bold"]],
    );
    assert_eq!(restyled(&ops), ["$copy1"], "{ops:#?}");
    for op in &ops {
        if let fin_core::Op::ItemInsert(i) = op
            && let fin_core::ItemBody::Caption { block } = &i.body
        {
            assert_eq!(block.style, "$copy1");
        }
    }
}

/// #670: `style add --from` naming a style an earlier line of the batch added commits that
/// line's placeholder, never the working id the builder's `MemIds` guessed for it.
#[test]
fn a_batch_style_add_from_an_earlier_line_names_its_placeholder() {
    let backend = Recording::blank();
    let ops = batch_ops(
        &backend,
        &[
            &["style", "add", "--name", "A"],
            &["style", "add", "--name", "B", "--from", "$style1"],
        ],
    );
    let adds: Vec<_> = ops
        .iter()
        .filter_map(|op| match op {
            fin_core::Op::StyleAdd(s) => Some((s.id.as_str(), s.from.as_deref())),
            _ => None,
        })
        .collect();
    assert_eq!(
        adds,
        [("$style1", None), ("$style2", Some("$style1"))],
        "{ops:#?}"
    );
}

/// The JSON of every op of `ops` named `name`.
fn ops_named(ops: &[fin_core::Op], name: &str) -> Vec<Value> {
    ops.iter()
        .filter(|op| op.name() == name)
        .map(|op| serde_json::to_value(op).unwrap())
        .collect()
}

/// Review of #670: an op field filled from the working copy (an item's track, its link group,
/// the default timeline) names an earlier line's entity by that line's placeholder, never by
/// the working id `MemIds` guessed for it.
#[test]
fn a_batch_names_entities_read_from_the_working_copy_by_their_placeholders() {
    // `item move` with no `--track`: the track the clip is on, which line 1 added.
    let backend = Recording::blank();
    let ops = batch_ops(
        &backend,
        &[
            &["track", "add", "--kind", "video"],
            &[
                "clip",
                "insert",
                "--track",
                "$track1",
                "--at",
                "0",
                "--asset",
                "a1",
                "--dur",
                "1s",
                "--no-audio",
            ],
            &["item", "move", "$clip2", "--to", "10s"],
        ],
    );
    let track = &ops_named(&ops, "track.add")[0]["id"];
    assert!(track.as_str().unwrap().starts_with('$'), "{ops:#?}");
    assert_eq!(ops_named(&ops, "item.move")[0]["track"], *track, "{ops:#?}");

    // `item unlink` of an item: the group line 1 linked it into.
    let ops = batch_ops(
        &backend,
        &[&["item", "link", "img1", "g1"], &["item", "unlink", "img1"]],
    );
    let group = &ops_named(&ops, "item.link")[0]["id"];
    assert!(group.as_str().unwrap().starts_with('$'), "{ops:#?}");
    assert_eq!(
        ops_named(&ops, "item.unlink")[0]["group"],
        *group,
        "{ops:#?}"
    );

    // No `--timeline`, and the batch made the project's first timeline: `track add` and
    // `marker add` name it by its placeholder.
    let backend = Recording::edited(|p| p.timelines.clear());
    let ops = batch_ops(
        &backend,
        &[
            &["timeline", "add", "--name", "Main"],
            &["track", "add", "--kind", "video"],
            &["marker", "add", "--at", "1s", "--label", "drop"],
        ],
    );
    let timeline = &ops_named(&ops, "timeline.add")[0]["id"];
    assert!(timeline.as_str().unwrap().starts_with('$'), "{ops:#?}");
    assert_eq!(
        ops_named(&ops, "track.add")[0]["timeline"],
        *timeline,
        "{ops:#?}"
    );
    assert_eq!(
        ops_named(&ops, "marker.add")[0]["timeline"],
        *timeline,
        "{ops:#?}"
    );
}
