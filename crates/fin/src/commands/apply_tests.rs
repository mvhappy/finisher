//! `apply.rs`'s unit tests (plan 7G Task 4): every edit is planned before anything is sent,
//! one transaction, `expect.rev` sent as `expectRev`, hashed into `argsHash`, and checked by a
//! dry run against the snapshot's head.

use std::cell::RefCell;
use std::path::Path;

use fin_core::{CommittedTx, CoreError, Rational, Tx};
use serde_json::{Value, json};

use super::*;
use crate::backend::{Probed, Snapshot, TxLookup};

/// A server holding one project at `rev` that counts what is sent: each `tx.commit` (with its
/// options) is recorded and refused (`RECORDED`, or `refuse` when set). Every key is unknown, unless `landed` holds a commit: the
/// key's first `tx.get` answers `Unknown`, every later one that commit (it lands meanwhile).
struct Counting {
    rev: u64,
    sent: RefCell<Vec<(Tx, CommitOpts)>>,
    landed: Option<CommittedTx>,
    asked: RefCell<usize>,
    refuse: Option<CoreError>,
}

fn counting(rev: u64) -> Counting {
    Counting {
        rev,
        sent: RefCell::new(Vec::new()),
        landed: None,
        asked: RefCell::new(0),
        refuse: None,
    }
}

impl Backend for Counting {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        Ok(Snapshot {
            rev: self.rev,
            project: serde_json::from_value(project()).unwrap(),
            generation: None,
            served_schema: None,
        })
    }
    fn commit(&self, tx: &Tx, _: Option<&Value>, o: &CommitOpts) -> Result<CommittedTx, CoreError> {
        self.sent.borrow_mut().push((tx.clone(), o.clone()));
        Err((self.refuse.clone())
            .unwrap_or_else(|| CoreError::new("RECORDED", "recorded, not committed")))
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        *self.asked.borrow_mut() += 1;
        Ok(match (&self.landed, *self.asked.borrow()) {
            (Some(c), 2..) => TxLookup::Committed(Box::new(c.clone())),
            _ => TxLookup::Unknown,
        })
    }
    fn project_call(&self, tag: &str, _payload: Value) -> Result<Value, CoreError> {
        Err(CoreError::new("SERVER_UNAVAILABLE", tag))
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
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

/// tl1 with t1 (video: c1 [0,5), c2 [5,10) of a1), t2 (audio, empty); asset a1.
fn project() -> Value {
    let clip = |id: &str, start: &str| {
        json!({ "id": id, "kind": "clip", "asset": "a1", "start": start, "sourceIn": start,
                "duration": "5" })
    };
    json!({
        "id": "p1", "name": "Demo", "schemaVersion": 2, "rate": "30",
        "timelines": [{ "id": "tl1", "name": "Timeline 1", "rate": "30",
            "resolution": { "width": 1920, "height": 1080 },
            "tracks": [
                { "id": "t1", "kind": "video", "name": "V1", "items": [clip("c1", "0"), clip("c2", "5")] },
                { "id": "t2", "kind": "audio", "name": "A1", "items": [] } ] }],
        "assets": { "a1": { "id": "a1", "kind": "media", "location": { "root": { "kind": "legacy" }, "path": "/m/a1.mp4" }, "duration": "60",
            "video": { "width": 1920, "height": 1080, "rate": "30" },
            "audio": { "sampleRate": 48000, "channels": 2 }, "fingerprint": "a1" } },
    })
}

fn edit(cmd: &str, args: Value) -> Value {
    json!({ "cmd": cmd, "args": args })
}

/// Five valid edits (the fourth uses the track the first makes).
fn five() -> Vec<Value> {
    vec![
        edit("track.add", json!({ "kind": "video" })),
        edit("marker.add", json!({ "at": "1s", "label": "m" })),
        edit("clip.trim", json!({ "clip": "c1", "end": "-1s" })),
        edit(
            "clip.insert",
            json!({ "track": "$track0", "at": "0", "asset": "a1", "dur": "2s" }),
        ),
        edit("effect.add", json!({ "item": "c2", "kind": "blur" })),
    ]
}

/// `fin apply` of `doc` (written to a file) with `globals`.
fn apply(backend: &Counting, globals: &Globals, doc: &Value) -> Result<Value, CoreError> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("spec.json");
    std::fs::write(&file, doc.to_string()).unwrap();
    let a = ApplyArgs {
        spec: file.display().to_string(),
    };
    run(backend, globals, &a)
}

fn spec(edits: Vec<Value>, expect: Option<u64>) -> Value {
    let mut doc = json!({ "version": 1, "edits": edits });
    if let Some(rev) = expect {
        doc["expect"] = json!({ "rev": rev });
    }
    doc
}

fn keyed(key: &str) -> Globals {
    Globals {
        idem_key: Some(key.into()),
        ..Globals::default()
    }
}

/// An invalid edit, the third or the last of five: `APPLY_INVALID {index, error}` with the
/// edit's own error inside, and no `tx.commit` sent (with and without a key, whose build holds
/// a local error for the server).
#[test]
fn apply_validates_all_before_sending() {
    let bad = edit("clip.trim", json!({ "clip": "c99", "end": "-1s" }));
    for at in [2, 4] {
        for globals in [Globals::default(), keyed("k-validate")] {
            let backend = counting(7);
            let mut edits = five();
            edits[at] = bad.clone();
            let e = apply(&backend, &globals, &spec(edits, None)).unwrap_err();
            assert_eq!(e.code, "APPLY_INVALID", "{e:?}");
            assert_eq!(e.details["index"], at, "{e:?}");
            assert_eq!(e.details["error"]["code"], "NOT_FOUND", "{e:?}");
            assert!(e.details["error"]["details"].get("line").is_none(), "{e:?}");
            assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 3);
            assert!(backend.sent.borrow().is_empty(), "sent: at {at}");
        }
    }
    // A parse failure (an unknown argument, a non-composable command) is the same.
    for bad in [
        edit("clip.trim", json!({ "clip": "c1", "nope": 1 })),
        edit("undo", json!({})),
    ] {
        let backend = counting(7);
        let mut edits = five();
        edits[3] = bad;
        let e = apply(&backend, &Globals::default(), &spec(edits, None)).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["index"]),
            ("APPLY_INVALID", &json!(3))
        );
        assert_eq!(e.details["error"]["code"], "USAGE", "{e:?}");
        assert!(backend.sent.borrow().is_empty());
    }
}

/// Five edits are one `tx.commit`, holding every edit's ops in order, sent without `expectRev`
/// when the spec has no `expect`; the dry run echoes `steps` per index.
#[test]
fn apply_one_transaction() {
    let backend = counting(7);
    let e = apply(&backend, &Globals::default(), &spec(five(), None)).unwrap_err();
    assert_eq!(e.code, "RECORDED", "{e:?}");
    let sent = backend.sent.borrow();
    assert_eq!(sent.len(), 1);
    let (tx, opts) = &sent[0];
    assert_eq!(opts.expect_rev, None);
    assert_eq!(tx.base_rev, 7);
    let names: Vec<&str> = tx.ops.iter().map(|o| o.name()).collect();
    assert_eq!(
        names,
        // The insert puts the clip\'s audio on an audio track too, linked.
        [
            "track.add",
            "marker.add",
            "item.trim",
            "item.insert",
            "item.insert",
            "item.link",
            "effect.add"
        ],
        "{names:?}"
    );
    let dry = Globals {
        dry_run: true,
        ..Globals::default()
    };
    let doc = apply(&counting(7), &dry, &spec(five(), None)).unwrap();
    let resolved = doc["steps"].as_array().unwrap();
    let indexes: Vec<&Value> = resolved.iter().map(|r| &r["index"]).collect();
    assert_eq!(indexes, [0, 1, 2, 3, 4], "{doc}");
    assert_eq!(resolved[2]["cmd"], "clip.trim");
    assert!(doc["bindings"]["$track0"].is_string(), "{doc}");
}

/// `expect.rev` goes to the server as `expectRev` when the snapshot's head is that rev or
/// behind it (a lagging snapshot: the server decides; Decision 6).
#[test]
fn expect_rev_is_sent() {
    for rev in [7, 8] {
        let backend = counting(7);
        let e = apply(&backend, &Globals::default(), &spec(five(), Some(rev))).unwrap_err();
        assert_eq!(e.code, "RECORDED", "{e:?}");
        let sent = backend.sent.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.expect_rev, Some(rev));
    }
}

/// A snapshot head past `expect.rev` has moved: `headMoved` before any edit is planned, so an
/// edit the moved head broke (`c99` stands for a deleted clip) is not the answer, and nothing
/// is sent; the same for a dry run and a keyed run.
#[test]
fn moved_head_refused_before_planning() {
    let broken = vec![edit("clip.trim", json!({ "clip": "c99", "end": "-1s" }))];
    let dry = Globals {
        dry_run: true,
        ..Globals::default()
    };
    for globals in [Globals::default(), dry, keyed("k-moved")] {
        let backend = counting(9);
        let e = apply(&backend, &globals, &spec(broken.clone(), Some(8))).unwrap_err();
        assert_eq!(e.code, "CONFLICT", "{e:?}");
        assert_eq!(e.details["reason"], "headMoved");
        assert_eq!(e.details["expected"], 8);
        assert_eq!(e.details["head"], 9);
        assert!(backend.sent.borrow().is_empty());
    }
}

/// `expect` is part of `argsHash`: the same edits with another `rev`, or without one, hash
/// differently; the same spec hashes the same.
#[test]
fn expect_rev_in_args_hash() {
    let hash = |expect: Option<u64>| {
        let backend = counting(7);
        apply(&backend, &keyed("k-hash"), &spec(five(), expect)).unwrap_err();
        let sent = backend.sent.borrow();
        sent[0].0.args_hash.clone().unwrap()
    };
    assert_eq!(hash(Some(7)), hash(Some(7)));
    assert_ne!(hash(Some(7)), hash(Some(8)));
    assert_ne!(hash(Some(7)), hash(None));
}

/// A dry run with `expect` compares it with the snapshot's head: another rev is `CONFLICT
/// {reason: headMoved, expected, head}` (exit 4), the head itself the planned delta.
#[test]
fn dry_run_predicts_head_moved() {
    let dry = Globals {
        dry_run: true,
        ..Globals::default()
    };
    let backend = counting(9);
    let e = apply(&backend, &dry, &spec(five(), Some(8))).unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(e.details["reason"], "headMoved");
    assert_eq!(e.details["expected"], 8);
    assert_eq!(e.details["head"], 9);
    assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 4);
    let doc = apply(&backend, &dry, &spec(five(), Some(9))).unwrap();
    assert_eq!(doc["dryRun"], true, "{doc}");
    assert!(backend.sent.borrow().is_empty());
}

/// A snapshot behind `expect.rev` (a lagging read, another server's rev, a typo) whose edit
/// fails against it: a real apply answers `headMoved` as the dry run does, not the edit the
/// older snapshot broke, and sends nothing; with or without a key (#477).
#[test]
fn snapshot_behind_expect_that_breaks_an_edit_is_head_moved() {
    let broken = vec![edit("clip.trim", json!({ "clip": "c99", "end": "-1s" }))];
    let dry = Globals {
        dry_run: true,
        ..Globals::default()
    };
    for globals in [dry, Globals::default(), keyed("k-behind")] {
        let backend = counting(7);
        let e = apply(&backend, &globals, &spec(broken.clone(), Some(8))).unwrap_err();
        assert_eq!(e.code, "CONFLICT", "{e:?}");
        assert_eq!(e.details["reason"], "headMoved", "{e:?}");
        assert_eq!(e.details["expected"], 8);
        assert_eq!(e.details["head"], 7);
        assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 4);
        assert!(backend.sent.borrow().is_empty());
    }
}

/// A keyed apply whose key commits between `look_up` and `expect_head` (another attempt's
/// commit moved the head past `expect.rev`): `expect_head` looks again and answers that commit,
/// not `headMoved`, and nothing is sent (#477).
#[test]
fn key_committed_before_expect_head_answers_the_commit() {
    let globals = keyed("k-raced");
    let s = spec(five(), Some(8));
    // The tx an attempt against head 8 sends: the commit that lands at rev 9.
    let first = counting(8);
    apply(&first, &globals, &s).unwrap_err();
    let tx = first.sent.borrow()[0].0.clone();
    let landed: CommittedTx = serde_json::from_value(json!({
        "rev": 9, "tx": tx, "bindings": {}, "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    let backend = Counting {
        landed: Some(landed),
        ..counting(9)
    };
    let doc = apply(&backend, &globals, &s).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(doc["rev"], 9, "{doc}");
    assert_eq!(doc["txId"], "k-raced", "{doc}");
    assert_eq!(
        *backend.asked.borrow(),
        2,
        "looked up, then again by expect_head"
    );
    assert!(backend.sent.borrow().is_empty());
}

/// A snapshot behind `expect.rev` (7, the server's head 8) against which every edit plans: the
/// commit goes out with `expectRev` 8, the server takes that rev and rejects an edit as
/// invalid. That is the edit's failure at the spec's own head, `APPLY_INVALID`, not
/// `headMoved`; with a key too, whose build holds a local error the server confirms (Opus
/// review of fu-l2-fin, #477).
#[test]
fn server_rejection_after_expect_rev_is_apply_invalid() {
    let invalid = CoreError::new("INVALID_RANGE", "the server rejects op 2")
        .with_details(json!({ "opIndex": 2 }));
    assert_eq!(
        crate::output::exit_code(&invalid.code, invalid.class.as_deref()),
        VALIDATION
    );
    // The key's build holds the local failure of edit 1 (beyond its asset's end) and sends it.
    let held = vec![
        edit("marker.add", json!({ "at": "1s", "label": "m" })),
        edit("clip.trim", json!({ "clip": "c1", "end": "+100s" })),
    ];
    for (globals, edits, index) in [
        (Globals::default(), five(), 2),
        (keyed("k-invalid"), five(), 2),
        (keyed("k-held"), held, 1),
    ] {
        let backend = Counting {
            refuse: Some(invalid.clone()),
            ..counting(7)
        };
        let e = apply(&backend, &globals, &spec(edits, Some(8))).unwrap_err();
        assert_eq!(e.code, "APPLY_INVALID", "{e:?}");
        assert_eq!(e.details["index"], index, "{e:?}");
        let sent = backend.sent.borrow();
        assert_eq!(sent.len(), 1, "{e:?}");
        assert_eq!(sent[0].1.expect_rev, Some(8));
    }
}
