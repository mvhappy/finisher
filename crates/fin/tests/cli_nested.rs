//! `fin item insert --nested` (plan 6D Task 6) against the `FIN_OFFLINE_SNAPSHOT` hook: the
//! dry-run document (the insert as resolved, `dur` defaulting to the rest of the nested timeline from
//! `--source-in`) and the refusals the core makes (`NOT_FOUND`, `NESTED_CYCLE`,
//! `INVALID_RANGE`, `TRACK_KIND_MISMATCH`).

use crate::support;

use serde_json::{Value, json};
use support::settings::snapshot;
use support::{Run, offline};

/// The settings snapshot (upcast on load) with a second timeline `tl2`: video track `t3`
/// holding a 6 s clip `c9`.
fn with_tl2() -> Value {
    let mut s = snapshot();
    s["project"]["timelines"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "tl2", "name": "Inner", "rate": "30",
            "resolution": { "width": 1920, "height": 1080 },
            "tracks": [{ "id": "t3", "kind": "video", "name": "V1", "items": [
                { "id": "c9", "kind": "clip", "asset": "a1", "start": "0", "sourceIn": "0",
                  "duration": "6" } ] }],
        }));
    s
}

fn run(args: &[&str]) -> Run {
    offline(&with_tl2(), args)
}

fn dry(args: &[&str]) -> Value {
    let r = run(args);
    assert_eq!(r.code, 0, "{args:?}: {}", r.stdout);
    assert_eq!(r.json["dryRun"], true, "{args:?}");
    r.json
}

fn insert(extra: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = ["item", "insert", "--nested", "tl2"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    args.extend(extra.iter().map(|s| s.to_string()));
    args
}

fn refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

#[test]
fn fin_item_insert_nested_cli() {
    let args = insert(&["--track", "t1", "--at", "end", "--source-in", "2s"]);
    let doc = dry(&refs(&args));
    assert_eq!(
        doc["resolved"],
        json!({ "track": "t1", "at": "8", "nested": "tl2", "sourceIn": "2", "duration": "4",
                "mode": "overwrite" }),
        "{doc}"
    );
    assert_eq!(doc["bindings"], json!({ "$nested": "nst1" }));
    assert_eq!(
        doc["diff"]["changes"],
        json!([{ "change": "added", "id": "nst1", "kind": "item", "op": 0, "track": "t1" }])
    );
    // An explicit duration, in ripple mode.
    let args = insert(&[
        "--track", "t1", "--at", "0", "--dur", "3s", "--mode", "ripple",
    ]);
    let doc = dry(&refs(&args));
    assert_eq!(doc["resolved"]["duration"], "3");
    assert_eq!(doc["resolved"]["mode"], "ripple");
}

#[test]
fn fin_item_insert_nested_refusals() {
    let refused = |args: &[&str], exit: i32, code: &str| -> Value {
        let r = run(args);
        assert_eq!(r.code, exit, "{args:?}: {}", r.stdout);
        assert_eq!(r.json["error"]["code"], code, "{args:?}: {}", r.stdout);
        r.json["error"].clone()
    };
    let e = refused(
        &[
            "item", "insert", "--track", "t1", "--at", "end", "--nested", "tl9",
        ],
        3,
        "NOT_FOUND",
    );
    assert_eq!(e["details"]["field"], "nested");
    // tl2 inside itself.
    refused(
        &refs(&insert(&["--track", "t3", "--at", "end"])),
        3,
        "NESTED_CYCLE",
    );
    // Past tl2's end (6 s) from sourceIn 2.
    refused(
        &refs(&insert(&[
            "--track",
            "t1",
            "--at",
            "end",
            "--source-in",
            "2s",
            "--dur",
            "5s",
        ])),
        3,
        "INVALID_RANGE",
    );
    // Not on a caption track.
    refused(
        &refs(&insert(&["--track", "t2", "--at", "end"])),
        3,
        "TRACK_KIND_MISMATCH",
    );
    refused(
        &["item", "insert", "--track", "t1", "--at", "0"],
        2,
        "USAGE",
    );
}

/// `--dur` counts frames at the host track's rate (as every insert does); `--source-in`
/// frames count at the nested timeline's.
#[test]
fn fin_item_insert_nested_frames_count_at_the_host_rate() {
    let mut s = with_tl2();
    s["project"]["timelines"][1]["rate"] = json!("24");
    let r = offline(
        &s,
        &[
            "item",
            "insert",
            "--nested",
            "tl2",
            "--track",
            "t1",
            "--at",
            "end",
            "--source-in",
            "f24",
            "--dur",
            "f30",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    let res = &r.json["resolved"];
    assert_eq!(res["duration"], "1", "{res}");
    assert_eq!(res["sourceIn"], "1", "{res}");
}

#[test]
fn fin_item_insert_nested_source_in_past_end_refused() {
    let r = run(
        &insert(&["--track", "t1", "--at", "end", "--source-in", "6s"])
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    assert_eq!(r.code, 3, "{}", r.stdout);
    assert_eq!(r.json["error"]["code"], "INVALID_RANGE", "{}", r.stdout);
    assert_eq!(r.json["error"]["details"]["field"], "sourceIn");
}
