//! `apply_spec.rs`'s unit tests: the document's shape, version and limits, checked before any
//! edit is (plan 7G Task 4: `apply_limits`, `apply_version_required`).

use serde_json::{Value, json};

use super::*;

fn spec(edits: Vec<Value>) -> Value {
    json!({ "version": 1, "edits": edits })
}

fn trim() -> Value {
    json!({ "cmd": "clip.trim", "args": { "clip": "c1", "end": "-1s" } })
}

fn refused(doc: &Value) -> CoreError {
    parse(&doc.to_string()).unwrap_err()
}

#[test]
fn reads_a_v1_spec() {
    let doc = json!({ "version": 1, "expect": { "rev": 412 }, "edits": [trim()] });
    let s = parse(&doc.to_string()).unwrap().unwrap();
    assert_eq!(s.expect_rev, Some(412));
    assert_eq!(
        s.edits,
        vec![Edit::Line {
            cmd: "clip.trim".into(),
            args: json!({ "clip": "c1", "end": "-1s" })
        }]
    );
    // `args` may be left out; `expect` too.
    let s = parse(&spec(vec![json!({ "cmd": "track.add" })]).to_string())
        .unwrap()
        .unwrap();
    assert_eq!(s.expect_rev, None);
    assert_eq!(
        s.edits,
        vec![Edit::Line {
            cmd: "track.add".into(),
            args: json!({})
        }]
    );
}

/// No version, another version, or a version that is not the number 1: `USAGE {field:
/// version, supported: [1]}`, whatever the edits hold.
#[test]
fn apply_version_required() {
    for doc in [
        json!({ "edits": [trim()] }),
        json!({ "version": 2, "edits": [trim()] }),
        json!({ "version": "1", "edits": [trim()] }),
        json!({ "version": null, "edits": [json!({ "cmd": "nope" })] }),
    ] {
        let e = refused(&doc);
        assert_eq!(e.code, "USAGE", "{doc}: {e:?}");
        assert_eq!(e.details["field"], "version", "{doc}: {e:?}");
        assert_eq!(e.details["supported"], json!([1]), "{doc}: {e:?}");
    }
}

/// 4,097 edits are refused before any edit's envelope is looked at (each is malformed here);
/// 4,096 are read. No edits at all is refused too.
#[test]
fn apply_limits_edit_count() {
    let bad = vec![json!(17); MAX_EDITS + 1];
    let e = refused(&spec(bad));
    assert_eq!(e.code, "USAGE", "{e:?}");
    assert_eq!(e.details["field"], "edits");
    assert_eq!(e.details["count"], MAX_EDITS + 1);
    assert_eq!(e.details["max"], MAX_EDITS);
    let s = parse(&spec(vec![trim(); MAX_EDITS]).to_string()).unwrap();
    assert_eq!(s.unwrap().edits.len(), MAX_EDITS);
    assert_eq!(refused(&spec(vec![])).details["count"], 0);
}

/// A spec over 16 MiB is `FILE_TOO_LARGE {path, size, limit}`, before it is parsed (the
/// bytes here are not JSON); one of exactly 16 MiB is read.
#[test]
fn apply_limits_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let over = dir.path().join("over.json");
    std::fs::write(&over, vec![b'x'; MAX_SPEC_BYTES + 1]).unwrap();
    let e = read(over.to_str().unwrap()).unwrap_err();
    assert_eq!(e.code, "FILE_TOO_LARGE", "{e:?}");
    assert_eq!(e.details["size"], MAX_SPEC_BYTES + 1);
    assert_eq!(e.details["limit"], MAX_SPEC_BYTES);
    let at = dir.path().join("at.json");
    std::fs::write(&at, vec![b' '; MAX_SPEC_BYTES]).unwrap();
    assert_eq!(read(at.to_str().unwrap()).unwrap().len(), MAX_SPEC_BYTES);
    // A missing file is USAGE naming it.
    let gone = read(dir.path().join("gone.json").to_str().unwrap()).unwrap_err();
    assert_eq!(gone.code, "USAGE");
    assert_eq!(gone.details["field"], "spec");
}

/// The document is closed: an unknown field, a non-object, `expect` without a `rev` number.
#[test]
fn the_document_is_closed() {
    for (doc, field) in [
        (
            json!({ "version": 1, "edits": [trim()], "dryRun": true }),
            "dryRun",
        ),
        (json!([trim()]), "spec"),
        (
            json!({ "version": 1, "edits": [trim()], "expect": { "rev": -1 } }),
            "expect",
        ),
        (
            json!({ "version": 1, "edits": [trim()], "expect": { "rev": 3, "at": 1 } }),
            "expect",
        ),
        (
            json!({ "version": 1, "edits": [trim()], "expect": 3 }),
            "expect",
        ),
        (json!({ "version": 1, "edits": {} }), "edits"),
    ] {
        let e = refused(&doc);
        assert_eq!(e.code, "USAGE", "{doc}: {e:?}");
        assert_eq!(e.details["field"], field, "{doc}: {e:?}");
    }
    assert_eq!(parse("{").unwrap_err().details["field"], "spec");
}

/// An edit's envelope is checked per edit: the first bad one is named by its index.
#[test]
fn a_bad_envelope_names_its_index() {
    for (bad, field) in [
        (json!({ "args": {} }), json!("cmd")),
        (json!({ "cmd": "clip.trim", "args": [] }), json!("args")),
        (json!({ "cmd": "clip.trim", "arg": {} }), json!("arg")),
        // Task 5's kind, not read yet: its fields are unknown to a line.
        (
            json!({ "cmd": "paper", "clip": "c1", "quotes": ["x"], "mode": "cut" }),
            json!("clip"),
        ),
        (json!("clip.trim"), Value::Null),
    ] {
        let doc = spec(vec![trim(), trim(), bad.clone(), json!(1)]);
        let (index, e) = parse(&doc.to_string()).unwrap().unwrap_err();
        assert_eq!(index, 2, "{bad}");
        assert_eq!(e.code, "USAGE", "{bad}: {e:?}");
        assert_eq!(e.details["field"], field, "{bad}: {e:?}");
    }
}
