//! Command aliases (arch D54, #325): a renamed command's old name runs it (live) or is refused
//! with the new words (retired). No real command has an alias before the first public
//! release, so these tests use the `test-hooks` fixture: with `FIN_TEST_ALIASES=1`, `track.add`
//! has the live alias `lane.add` and the retired `track.create`. Offline cases run against the
//! `FIN_OFFLINE_SNAPSHOT` hook; the online one against a real `finisherd` (it prints
//! `SKIPPED <test>: <reason>` and passes when Node or fin-node is missing, unless
//! `FIN_REQUIRE_SERVER=1`).

mod support;

use std::path::Path;

use serde_json::{Value, json};
use support::{Run, Server, assert_error, fin_cmd, finish, ok};

const HOOK: &str = "FIN_TEST_ALIASES";

/// `fin <args>` against the offline settings snapshot, the fixture on, `stdin` piped in.
fn offline_in(dir: &Path, args: &[&str], stdin: Option<&str>) -> Run {
    use std::io::Write as _;
    let file = dir.join("snapshot.json");
    std::fs::write(&file, support::settings::snapshot().to_string()).unwrap();
    let mut cmd = fin_cmd(&dir.join("no-server"), dir, args);
    cmd.env("FIN_OFFLINE_SNAPSHOT", &file).env(HOOK, "1");
    cmd.stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut pipe = child.stdin.take().unwrap();
    if let Some(text) = stdin {
        pipe.write_all(text.as_bytes()).unwrap();
    }
    drop(pipe);
    finish(args, child.wait_with_output().unwrap())
}

fn offline(args: &[&str]) -> Run {
    let dir = tempfile::tempdir().unwrap();
    offline_in(dir.path(), args, None)
}

fn batch(lines: &[Value]) -> Run {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let dir = tempfile::tempdir().unwrap();
    offline_in(dir.path(), &["batch"], Some(&text))
}

fn apply(edits: &[Value]) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let spec = json!({ "version": 1, "edits": edits });
    std::fs::write(dir.path().join("spec.json"), spec.to_string()).unwrap();
    offline_in(dir.path(), &["apply", "spec.json"], None)
}

fn line(cmd: &str) -> Value {
    json!({ "cmd": cmd, "args": { "kind": "video" } })
}

fn notice() -> Value {
    json!({ "command": "lane.add", "use": "track.add" })
}

/// The document without its `deprecated` key (and the dry run's fresh `txId`).
fn without_notice(mut doc: Value) -> Value {
    let map = doc.as_object_mut().unwrap();
    map.remove("deprecated");
    map.remove("txId");
    doc
}

#[test]
fn a_live_alias_runs_the_command_and_says_so() {
    let current = ok(offline(&["track", "add", "--kind", "video"]));
    assert!(current.get("deprecated").is_none(), "{current}");
    let alias = ok(offline(&["lane", "add", "--kind", "video"]));
    assert_eq!(alias["deprecated"], notice(), "{alias}");
    assert_eq!(without_notice(alias), without_notice(current));
}

#[test]
fn a_live_alias_after_global_flags_that_take_values() {
    for args in [
        &["--timeline", "tl1", "lane", "add", "--kind", "video"][..],
        &[
            "--timeline=tl1",
            "--dry-run",
            "lane",
            "add",
            "--kind",
            "video",
        ][..],
    ] {
        let r = ok(offline(args));
        assert_eq!(r["deprecated"], notice(), "{args:?}: {r}");
    }
}

#[test]
fn a_retired_alias_is_refused_with_the_new_words() {
    let r = offline(&["--timeline", "tl1", "track", "create", "--kind", "video"]);
    assert_error(&r, 2, "COMMAND_RETIRED");
    let e = &r.json["error"];
    assert_eq!(
        e["details"],
        json!({ "command": "track.create", "use": "track.add" })
    );
    assert!(
        e["fix"].as_str().unwrap().contains("fin track add"),
        "{}",
        r.stdout
    );
}

#[test]
fn batch_and_apply_lines_name_the_current_command() {
    let r = ok(batch(&[line("lane.add"), line("track.add")]));
    let lines = r["resolved"].as_array().unwrap();
    assert_eq!(lines[0]["cmd"], "track.add", "{r}");
    assert_eq!(lines[0]["deprecated"], notice(), "{r}");
    assert_eq!(lines[1]["cmd"], "track.add", "{r}");
    assert!(lines[1].get("deprecated").is_none(), "{r}");
    assert!(r.get("deprecated").is_none(), "{r}");

    let r = ok(apply(&[line("track.add"), line("lane.add")]));
    let edits = r["resolved"].as_array().unwrap();
    assert_eq!(edits[1]["cmd"], "track.add", "{r}");
    assert_eq!(edits[1]["deprecated"], notice(), "{r}");
    assert!(edits[0].get("deprecated").is_none(), "{r}");
}

#[test]
fn a_retired_alias_in_a_batch_or_an_apply_spec_is_refused_at_its_line() {
    let r = batch(&[line("track.add"), line("track.create")]);
    assert_error(&r, 2, "COMMAND_RETIRED");
    assert_eq!(r.json["error"]["details"]["line"], 2, "{}", r.stdout);
    assert_eq!(
        r.json["error"]["details"]["use"], "track.add",
        "{}",
        r.stdout
    );
    // `fin apply` reports an edit's usage error as `APPLY_INVALID {index, error}`.
    let r = apply(&[line("track.add"), line("track.create")]);
    assert_error(&r, 3, "APPLY_INVALID");
    let e = &r.json["error"]["details"];
    assert_eq!(e["index"], 1, "{}", r.stdout);
    assert_eq!(e["error"]["code"], "COMMAND_RETIRED", "{}", r.stdout);
    assert_eq!(e["error"]["details"]["use"], "track.add", "{}", r.stdout);
}

#[test]
fn schema_of_an_alias_is_the_current_command_s() {
    let current = ok(offline(&["schema", "track.add"]));
    for words in [&["schema", "lane.add"][..], &["schema", "lane", "add"][..]] {
        let mut alias = ok(offline(words));
        // The notice is `x-deprecated` only: a top-level `deprecated` is JSON Schema 2020-12's
        // boolean annotation, which the D54 envelope would read as fin's notice (#571 item 1).
        assert!(alias.get("deprecated").is_none(), "{alias}");
        assert_eq!(alias["x-deprecated"], notice(), "{alias}");
        alias.as_object_mut().unwrap().remove("x-deprecated");
        assert_eq!(without_notice(alias), current);
    }
    assert_error(&offline(&["schema", "track.create"]), 2, "COMMAND_RETIRED");
    // `--output` the same way: the current command's output schema, flagged (arch D54, #325).
    let current = ok(offline(&["schema", "track.add", "--output"]));
    let mut alias = ok(offline(&["schema", "lane.add", "--output"]));
    assert!(alias.get("deprecated").is_none(), "{alias}");
    assert_eq!(alias["x-deprecated"], notice(), "{alias}");
    let map = alias.as_object_mut().unwrap();
    map.remove("x-deprecated");
    assert_eq!(alias, current);
    assert_error(
        &offline(&["schema", "track.create", "--output"]),
        2,
        "COMMAND_RETIRED",
    );
    // `fin lane add --help` is the current command's help.
    let help = ok(offline(&["lane", "add", "--help"]));
    assert_eq!(help["commands"][0]["name"], "track.add", "{help}");
}

#[test]
fn the_map_and_help_never_list_an_alias() {
    for args in [&[][..], &["help", "track"][..], &["help"][..]] {
        let r = ok(offline(args));
        let text = r.to_string();
        for alias in ["lane.add", "lane add", "track.create", "track create"] {
            assert!(!text.contains(alias), "{alias} in fin {args:?}: {text}");
        }
    }
}

#[test]
fn the_export_carries_ids_and_the_fixture_s_aliases() {
    let reg = ok(offline(&["schema", "--registry"]));
    let rows = reg["commands"].as_array().unwrap();
    let add = rows.iter().find(|c| c["name"] == "track.add").unwrap();
    assert_eq!(add["id"], "track.add");
    assert_eq!(
        add["aliases"],
        json!([
            { "name": "lane.add", "state": "live" },
            { "name": "track.create", "state": "retired" }
        ])
    );
    let index = ok(offline(&["schema", "commands"]));
    let add = index["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "track.add")
        .unwrap();
    assert_eq!(add["id"], "track.add");
    assert_eq!(add["aliases"][0]["name"], "lane.add");
}

/// Without the hook the fixture is not there: `fin lane add` is an unknown command.
#[test]
fn without_the_hook_there_is_no_alias() {
    let dir = tempfile::tempdir().unwrap();
    let args = ["lane", "add", "--kind", "video"];
    let mut cmd = fin_cmd(&dir.path().join("no-server"), dir.path(), &args);
    cmd.env_remove(HOOK);
    let r = finish(&args, cmd.output().unwrap());
    assert_error(&r, 2, "USAGE");
}

/// Against a server: a batch line and an apply edit naming the live alias commit, each
/// line's result naming the current command with the notice.
#[test]
fn alias_lines_commit_against_a_server() {
    let Some(server) = Server::start_with(
        "alias_lines_commit_against_a_server",
        vec![(HOOK.to_string(), "1".into())],
        None,
    ) else {
        return;
    };
    let sd = &server.sd;
    let run = |cwd: &Path, args: &[&str], stdin: Option<&str>| -> Run {
        use std::io::Write as _;
        let mut cmd = fin_cmd(sd, cwd, args);
        cmd.env(HOOK, "1").stdin(std::process::Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        if let Some(text) = stdin {
            pipe.write_all(text.as_bytes()).unwrap();
        }
        drop(pipe);
        finish(args, child.wait_with_output().unwrap())
    };
    ok(run(
        &server.root,
        &["project", "create", "film", "--name", "Film"],
        None,
    ));
    let dir = server.root.join("film");
    let head = ok(run(&dir, &["status"], None))["rev"].as_u64().unwrap();
    let r = ok(run(
        &dir,
        &["batch"],
        Some(&format!("{}\n", line("lane.add"))),
    ));
    assert_eq!(r["rev"], head + 1, "{r}");
    assert_eq!(r["resolved"][0]["cmd"], "track.add", "{r}");
    assert_eq!(r["resolved"][0]["deprecated"], notice(), "{r}");
    let spec = json!({ "version": 1, "edits": [line("lane.add")] });
    std::fs::write(dir.join("spec.json"), spec.to_string()).unwrap();
    let r = ok(run(&dir, &["apply", "spec.json"], None));
    assert_eq!(r["rev"], head + 2, "{r}");
    assert_eq!(r["resolved"][0]["deprecated"], notice(), "{r}");
    let r = ok(run(&dir, &["lane", "add", "--kind", "audio"], None));
    assert_eq!(r["deprecated"], notice(), "{r}");
    assert_eq!(r["rev"], head + 3, "{r}");
}
