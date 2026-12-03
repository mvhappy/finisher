//! `fin mask set|remove` (plan 6D Task 5) against the `FIN_OFFLINE_SNAPSHOT` hook: the dry-run
//! documents (the op's mask as given, its changes), the matte the core judges (`INVALID_OP`
//! with a fix for an asset of another kind, `NOT_FOUND` for none) and usage errors.

use crate::support;

use serde_json::{Value, json};
use support::settings::snapshot;
use support::{Run, offline};

/// The settings snapshot (upcast on load) with matte `a4`, and `g1` masked by it.
fn masked() -> Value {
    let mut s = snapshot();
    s["project"]["assets"]["a4"] = json!({
        "id": "a4", "kind": "matte", "path": "/m/a4.mp4", "fingerprint": "a4", "duration": "60",
        "video": { "width": 1920, "height": 1080, "rate": "30" } });
    s["project"]["timelines"][0]["tracks"][0]["items"][1]["mask"] = json!({ "matte": "a4" });
    s
}

fn run(args: &[&str]) -> Run {
    offline(&masked(), args)
}

fn dry(args: &[&str]) -> Value {
    let r = run(args);
    assert_eq!(r.code, 0, "{args:?}: {}", r.stdout);
    assert_eq!(r.json["dryRun"], true, "{args:?}");
    r.json
}

fn paths(doc: &Value) -> Vec<&str> {
    doc["diff"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap())
        .collect()
}

#[test]
fn fin_mask_set_cli() {
    let doc = dry(&[
        "mask",
        "set",
        "c1",
        "--matte",
        "a4",
        "--feather",
        "6",
        "--choke",
        "-2",
        "--invert",
    ]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1",
                "mask": { "matte": "a4", "feather": 6.0, "choke": -2.0, "invert": true } })
    );
    assert_eq!(
        paths(&doc),
        ["mask.matte", "mask.feather", "mask.choke", "mask.invert"]
    );
    // Absent flags are the defaults (and left out of the stored mask).
    let doc = dry(&["mask", "set", "c1", "--matte", "a4"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "mask": { "matte": "a4" } })
    );
    // A replace and a removal.
    dry(&["mask", "set", "g1", "--matte", "a4", "--feather", "1"]);
    let doc = dry(&["mask", "remove", "g1"]);
    assert_eq!(doc["resolved"], json!({ "item": "g1" }));
    assert_eq!(paths(&doc).len(), 4);
}

#[test]
fn fin_mask_refusals() {
    let refused = |args: &[&str], exit: i32, code: &str| -> Value {
        let r = run(args);
        assert_eq!(r.code, exit, "{args:?}: {}", r.stdout);
        assert_eq!(r.json["error"]["code"], code, "{args:?}: {}", r.stdout);
        r.json["error"].clone()
    };
    let e = refused(&["mask", "set", "c1", "--matte", "a1"], 3, "INVALID_OP");
    let fix = e["fix"].as_str().unwrap_or_default();
    assert!(fix.contains("--matte"), "{fix}");
    refused(&["mask", "set", "c1", "--matte", "a9"], 3, "NOT_FOUND");
    refused(&["mask", "remove", "c1"], 3, "NOT_FOUND");
    refused(
        &["mask", "set", "c1", "--matte", "a4", "--feather", "-1"],
        3,
        "INVALID_RANGE",
    );
    refused(&["mask", "set", "c1"], 2, "USAGE");
}
