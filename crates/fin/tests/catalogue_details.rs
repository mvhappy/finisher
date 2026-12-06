//! Writers are checked against the error catalogue in tests (arch D51, #323 Task 3): `finish()`
//! refuses an error document whose details its code's row refuses, and every field a typed
//! details type declares is a key the journal keeps (fin-core's `DETAIL_KEYS`; any other key is
//! scrubbed to `other`).

use crate::support;

use std::collections::BTreeSet;
use std::process::{ExitStatus, Output};

use fin_core::events::names::{DETAIL_KEYS, SECRET_DETAIL_KEYS};
use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{MAIN, Store};
use serde_json::{Value, json};
use support::finish;

#[cfg(unix)]
fn status(code: i32) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw(code << 8)
}

#[cfg(windows)]
fn status(code: i32) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw(code as u32)
}

/// What `fin` would have printed: one document on stdout, exiting with `code`.
fn printed(code: i32, doc: Value) -> Output {
    Output {
        status: status(code),
        stdout: format!("{doc}\n").into_bytes(),
        stderr: Vec::new(),
    }
}

fn error(code: &str, details: Value) -> Value {
    json!({ "error": { "code": code, "message": "m", "details": details, "fix": "f" } })
}

#[test]
#[should_panic(expected = "LIBRARY_ID_TAKEN")]
fn finish_refuses_an_undeclared_field() {
    finish(
        &["library", "add"],
        printed(
            3,
            error("LIBRARY_ID_TAKEN", json!({ "id": "lib", "extra": 1 })),
        ),
    );
}

#[test]
#[should_panic(expected = "REV_GAP")]
fn finish_refuses_a_missing_field() {
    finish(&["x"], printed(4, error("REV_GAP", json!({ "have": 1 }))));
}

#[test]
#[should_panic(expected = "INTERNAL")]
fn finish_refuses_an_untyped_code_whose_details_are_not_an_object() {
    finish(&["x"], printed(6, error("INTERNAL", json!([1]))));
}

/// A code with no catalogue row is refused (#100, #669): every code `fin` prints has a row, so
/// none falls back to `internal` (exit 6) unseen.
#[test]
#[should_panic(expected = "SOMETHING_NEW")]
fn finish_refuses_a_code_with_no_row() {
    finish(&["x"], printed(6, error("SOMETHING_NEW", json!({}))));
}

#[test]
fn finish_takes_declared_details() {
    let run = finish(
        &["library", "add"],
        printed(3, error("LIBRARY_ID_TAKEN", json!({ "id": "lib" }))),
    );
    assert_eq!(run.json["error"]["code"], "LIBRARY_ID_TAKEN");
    finish(
        &["x"],
        printed(6, error("INTERNAL", json!({ "anything": [1] }))),
    );
    // A success document holding an `error` field (a job row) is not an error document.
    finish(
        &["x"],
        printed(0, json!({ "error": { "code": "REV_GAP", "details": {} } })),
    );
}

/// The transcript builders' refusals (plan 8C Task 20a; Gitea #728's catalogue rows): each as
/// fin-core or `fin` raises it is what its row declares.
#[test]
fn transcript_builder_refusals_fit_their_rows() {
    let art = "ar:transcript:0123456789abcdef";
    for (exit, code, details) in [
        // fin-core `caption_resync`: the caption's words no longer stand for its source range.
        (
            4,
            "ARTIFACT_STALE",
            json!({ "artifact": art, "current": art, "reason": "wordsChanged",
                                      "item": "cap1", "wordRange": [0, 3], "words": 4 }),
        ),
        // `fin caption resync`: the cited transcript is out of the project's reach.
        (
            4,
            "ARTIFACT_STALE",
            json!({ "artifact": art, "item": "cap1" }),
        ),
        // fin-core `caption_resync` without the original transcript.
        (
            4,
            "ARTIFACT_STALE",
            json!({ "artifact": art, "current": art }),
        ),
        // `fin`'s own read: a page out of step, or a transcript failing validation.
        (
            4,
            "ANALYSIS_FAILED",
            json!({ "stage": "read", "rule": "page", "artifact": art }),
        ),
        (
            4,
            "ANALYSIS_FAILED",
            json!({ "stage": "read", "rule": "wordCharacter",
                                       "at": "/words/3", "artifact": art }),
        ),
        // fin-core `paper_edit` (`compose/paper_cut.rs`, `compose/paper_edit.rs`; #724).
        (
            3,
            "INVALID_REQUEST",
            json!({ "reason": "linkedEdge", "item": "c3" }),
        ),
        (
            3,
            "INVALID_REQUEST",
            json!({ "reason": "transitionAtCut", "transition": "x1",
                                       "item": ["c2", "c3"], "track": "t2" }),
        ),
        (
            3,
            "INVALID_REQUEST",
            json!({ "reason": "linkedKind", "item": "cap1", "kind": "caption" }),
        ),
        (
            3,
            "INVALID_REQUEST",
            json!({ "reason": "cutUnderFrame", "words": [3, 4], "timeline": ["1/90", "1/45"] }),
        ),
        // The `track.closeRange`s a paper edit sends (#724): a locked followed track, a range
        // strictly inside an item, an empty or negative range.
        (3, "TRACK_LOCKED", json!({ "track": "t2", "item": null })),
        (
            3,
            "OVERWRITE_SPLITS_ITEM",
            json!({ "item": "c4", "start": "0", "end": "4", "from": "1", "to": "2" }),
        ),
        (3, "INVALID_RANGE", json!({ "from": "2", "to": "1" })),
        // `fin transcript show` with no cached transcript (Gitea #684 decision 2).
        (
            3,
            "ARTIFACT_NOT_FOUND",
            json!({ "asset": "a1", "kind": "transcript" }),
        ),
    ] {
        let run = finish(&["transcript"], printed(exit, error(code, details)));
        assert_eq!(fin_errors::class_of(code).exit(), exit, "{code}");
        assert_eq!(run.json["error"]["code"], code);
    }
}

/// The property names at the top of `schema` (resolving a `$ref` into `defs`, and the branches
/// of a `oneOf`/`anyOf`/`allOf`, as a `reason`-tagged enum exports).
fn top_keys(schema: &Value, defs: &Value, out: &mut BTreeSet<String>) {
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        let name = r.trim_start_matches("#/$defs/");
        return top_keys(&defs[name], defs, out);
    }
    if let Some(props) = schema.get("properties").and_then(Value::as_object) {
        out.extend(props.keys().cloned());
    }
    for k in ["oneOf", "anyOf", "allOf"] {
        for branch in schema
            .get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            top_keys(branch, defs, out);
        }
    }
}

#[test]
fn detail_keys_cover_the_catalogue() {
    let catalogue = fin_errors::catalogue();
    let defs = &catalogue["$defs"];
    let mut missing = Vec::new();
    for row in catalogue["codes"].as_array().unwrap() {
        let mut keys = BTreeSet::new();
        top_keys(&row["details"], defs, &mut keys);
        for key in keys {
            if DETAIL_KEYS.get(&key).is_none() && !SECRET_DETAIL_KEYS.contains(&key.as_str()) {
                missing.push(format!("{}.{key}", row["code"].as_str().unwrap()));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "detail keys the journal would scrub to `other` (add them to fin-core's DETAIL_KEYS): {missing:?}"
    );
}

/// `UI_CONFIRMATION_REQUIRED.token` is a bearer secret: the catalogue declares it, and the journal
/// takes it only as a secret key (written `redacted`), never as a key it keeps by name.
#[test]
fn a_confirmation_token_is_a_secret_detail_key() {
    let catalogue = fin_errors::catalogue();
    let row = catalogue["codes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "UI_CONFIRMATION_REQUIRED")
        .expect("the UI_CONFIRMATION_REQUIRED row");
    let mut keys = BTreeSet::new();
    top_keys(&row["details"], &catalogue["$defs"], &mut keys);
    assert!(keys.contains("token"), "{keys:?}");
    assert!(SECRET_DETAIL_KEYS.contains(&"token"));
    assert!(DETAIL_KEYS.get("token").is_none());
}

fn stale_tx(id: &str, base_rev: u64, ops: Value) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: serde_json::from_value::<Vec<Op>>(ops).unwrap(),
    }
}

fn asset_add(id: &str, path: &str, fp: &str) -> Value {
    json!({ "op": "asset.add", "id": id, "kind": "media",
            "location": { "root": { "kind": "project" }, "path": path },
            "duration": "60", "video": { "width": 1920, "height": 1080, "rate": "30" },
            "fingerprint": format!("fp2:{}", fp.repeat(64)) })
}

/// The stale-commit relays (#323 Task 4e review B3; the rule is `fin-errors`
/// `tests/op_relays.rs`): `asset.remove` sent against an old `baseRev` on an asset a clip still uses: the error at
/// the base carries `opIndex`, `baseRev` and `txId`, and passes `ASSET_IN_USE`'s row.
#[test]
fn a_stale_refusal_passes_its_row() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Store::create(
        &tmp.path().join("server-data"),
        &tmp.path().join("Project"),
        "Demo",
        Rational::from_int(30),
        None,
    )
    .unwrap();
    let used = s
        .commit(stale_tx(
            "add",
            s.head(MAIN),
            json!([asset_add("$a", "media/a.mov", "a"),
                   { "op": "item.insert", "id": "$c", "kind": "clip", "track": "t1", "at": "0",
                     "asset": "$a", "sourceIn": "0", "duration": "8", "mode": "ripple" }]),
        ))
        .unwrap();
    let asset = used.bindings["$a"].clone();
    let base = s.head(MAIN);
    s.commit(stale_tx(
        "other",
        base,
        json!([asset_add("$b", "media/b.mov", "b")]),
    ))
    .unwrap();
    let e = CoreError::from(
        s.commit(stale_tx(
            "remove",
            base,
            json!([{ "op": "asset.remove", "id": asset }]),
        ))
        .unwrap_err(),
    );
    assert_eq!(e.code, "ASSET_IN_USE", "{e:?}");
    assert_eq!(e.details["opIndex"], 0, "{e:?}");
    assert_eq!(e.details["baseRev"], base, "{e:?}");
    assert_eq!(e.details["txId"], "remove", "{e:?}");
    let row = fin_errors::entries()
        .find(|r| r.code == "ASSET_IN_USE")
        .unwrap();
    assert!(!row.open);
    (row.check)(&e.details).unwrap_or_else(|why| panic!("{}: {why}", e.details));
}
