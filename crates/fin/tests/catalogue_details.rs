//! Writers are checked against the error catalogue in tests (arch D51, #323 Task 3): `finish()`
//! refuses an error document whose details its code's row refuses, and every field a typed
//! details type declares is a key the journal keeps (fin-core's `DETAIL_KEYS`; any other key is
//! scrubbed to `other`).

mod support;

use std::collections::BTreeSet;
use std::process::{ExitStatus, Output};

use fin_core::events::names::DETAIL_KEYS;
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
#[should_panic(expected = "CONFLICT")]
fn finish_refuses_an_untyped_code_whose_details_are_not_an_object() {
    finish(&["x"], printed(4, error("CONFLICT", json!([1]))));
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
        printed(4, error("CONFLICT", json!({ "anything": [1] }))),
    );
    // A success document holding an `error` field (a job row) is not an error document.
    finish(
        &["x"],
        printed(0, json!({ "error": { "code": "REV_GAP", "details": {} } })),
    );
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
            if DETAIL_KEYS.get(&key).is_none() {
                missing.push(format!("{}.{key}", row["code"].as_str().unwrap()));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "detail keys the journal would scrub to `other` (add them to fin-core's DETAIL_KEYS): {missing:?}"
    );
}
