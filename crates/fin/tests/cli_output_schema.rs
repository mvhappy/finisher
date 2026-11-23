//! Declared output schemas (arch D54, #325 Task 3): `fin schema <cmd> --output` and
//! `fin schema --outputs` export them, and with `FIN_TEST_CHECK_OUTPUT` (set by `fin_cmd` for
//! every CLI test) `fin` checks each success document, and each line of a streamed answer,
//! against the running command's declaration: a mismatch is `INTERNAL {command, at, reason}`
//! (exit 6) instead of the answer. The fixtures (`FIN_TEST_OUTPUT_FIXTURE`) exist only under
//! `test-hooks`.

mod support;

use std::collections::BTreeSet;
use std::process::Stdio;

use serde_json::{Value, json};
use support::agent_host::AgentHost;
use support::{assert_error, fin, fin_cmd, finish, ok, server_tests_ran_or_explicitly_skipped};

#[test]
fn server_tests_ran() {
    server_tests_ran_or_explicitly_skipped();
}

fn here() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn the_output_of_status_is_a_schema() {
    let dir = here();
    let s = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "status", "--output"],
    ));
    assert_eq!(s["type"], "object", "{s}");
    assert_eq!(s["title"], "status", "{s}");
    for k in [
        "project",
        "branch",
        "head",
        "rev",
        "timelines",
        "assets",
        "fonts",
    ] {
        assert!(s["properties"].get(k).is_some(), "{k}: {s}");
    }
    assert!(s["properties"]["deprecated"].is_object(), "{s}");
    // Word form, as the input schema takes it.
    let words = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "budget", "--output"],
    ));
    assert_eq!(words["title"], "budget", "{words}");
}

#[test]
fn the_output_of_an_untyped_command_says_so() {
    let dir = here();
    let s = ok(fin(
        dir.path(),
        dir.path(),
        &["schema", "clip", "insert", "--output"],
    ));
    assert_eq!(s["x-untyped"], true, "{s}");
}

#[test]
fn outputs_export_lists_typed_ids() {
    let dir = here();
    let all = ok(fin(dir.path(), dir.path(), &["schema", "--outputs"]));
    assert_eq!(all["version"], 1);
    for k in ["status", "context", "budget"] {
        assert_eq!(all["outputs"][k]["type"], "object", "{k}");
    }
    assert!(all["outputs"].get("clip.insert").is_none());
}

#[test]
fn output_flags_are_refused_where_they_mean_nothing() {
    let dir = here();
    for args in [
        &["schema", "--outputs", "status"][..],
        &["schema", "--outputs", "--registry"],
        &["schema", "--output"],
        &["schema", "param", "--output"],
    ] {
        let run = fin(dir.path(), dir.path(), args);
        assert_error(&run, 2, "USAGE");
    }
}

fn fixture(which: &str) -> std::process::Output {
    let dir = here();
    let mut cmd = fin_cmd(&dir.path().join("sd"), dir.path(), &["whoami"]);
    cmd.env("FIN_TEST_OUTPUT_FIXTURE", which)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.output().unwrap()
}

#[test]
fn a_document_matching_its_type_passes() {
    let out = finish(&["whoami"], fixture("document-ok"));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.json, json!({ "n": 1 }));
}

#[test]
fn a_key_the_type_lacks_is_internal_naming_it() {
    let run = finish(&["whoami"], fixture("document"));
    assert_error(&run, 6, "INTERNAL");
    let d = &run.json["error"]["details"];
    assert_eq!(d["command"], "fixture.document", "{d}");
    assert_eq!(d["at"], "document", "{d}");
    assert!(d["reason"].as_str().unwrap().contains("bogus"), "{d}");
}

#[test]
fn without_the_switch_nothing_is_checked() {
    let dir = here();
    let mut cmd = fin_cmd(&dir.path().join("sd"), dir.path(), &["whoami"]);
    cmd.env("FIN_TEST_OUTPUT_FIXTURE", "document")
        .env_remove("FIN_TEST_CHECK_OUTPUT");
    let run = finish(&["whoami"], cmd.output().unwrap());
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["bogus"], true);
}

#[test]
fn a_late_line_that_mismatches_ends_the_stream_with_internal() {
    let out = fixture("lines");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(out.status.code(), Some(6), "{stdout}");
    assert_eq!(lines.len(), 3, "two lines, then the error: {stdout}");
    assert_eq!(lines[0], json!({ "n": 1 }));
    assert_eq!(lines[1], json!({ "n": 2 }));
    let e = &lines[2]["error"];
    assert_eq!(e["code"], "INTERNAL", "{stdout}");
    assert_eq!(e["details"]["at"], "line 3", "{stdout}");
    assert!(
        e["details"]["reason"].as_str().unwrap().contains("bogus"),
        "{stdout}"
    );
}

/// Who runs an exercising invocation.
#[derive(Clone, Copy)]
enum By {
    /// A person, against the test server and a fixture project.
    Person,
    /// An agent session of that project.
    Session,
    /// A person's step a later row needs (an edit, say), of any command: not counted as
    /// exercising its id.
    Setup,
}

/// An insert of 1 s of the project's asset (`$a1`) at the end of `t1` (a [`By::Setup`] step;
/// `--idem-key` names it).
macro_rules! insert {
    ($($pre:literal),*) => {
        &[$($pre,)* "clip", "insert", "--track", "t1", "--at", "end", "--asset", "$a1", "--dur", "1s"]
    };
}

/// Every typed output and the invocations that exercise it, switch on, run in order against
/// one project. An argument `@/…` (`@` and a JSON pointer) is that string of the previous row's answer (a
/// server-made id); `$a1` is the project's asset (its id carries the device tag). Each command's own tests exercise the rest of its shapes (`cli_context.rs`,
/// `cli_view.rs`, …), since the switch is on for every CLI test.
const EXERCISED: &[(&str, By, &[&str])] = &[
    ("status", By::Person, &["status"]),
    ("context", By::Person, &["context"]),
    ("context", By::Session, &["context"]),
    ("budget", By::Person, &["budget"]),
    ("budget", By::Session, &["budget"]),
    // meta
    ("whoami", By::Person, &["whoami"]),
    ("help", By::Person, &["help"]),
    ("help", By::Person, &["help", "review"]),
    // project
    ("project.status", By::Person, &["project", "status"]),
    ("project.verify", By::Person, &["project", "verify"]),
    ("project.compact", By::Person, &["project", "compact"]),
    ("project.recover", By::Person, &["project", "recover"]),
    ("project.takeover", By::Person, &["project", "takeover"]),
    (
        "project.acknowledge",
        By::Person,
        &["project", "acknowledge", "--rewind", "1"],
    ),
    ("project.rebuild", By::Person, &["project", "rebuild"]),
    ("project.open", By::Person, &["project", "open", "."]),
    (
        "project.create",
        By::Person,
        &["project", "create", "../film2", "--name", "Film2"],
    ),
    // read (`render --check` needs a source this machine decodes: `cli_render.rs` has one)
    ("render", By::Person, &["render", "--list-templates"]),
    ("clip.insert", By::Setup, insert!("--idem-key", "e1")),
    ("view", By::Person, &["view"]),
    ("look", By::Person, &["look", "--at", "0s"]),
    ("listen", By::Person, &["listen"]),
    // history
    ("checkpoint", By::Person, &["checkpoint", "c1"]),
    ("undo", By::Person, &["undo"]),
    ("redo", By::Person, &["redo"]),
    ("branch.new", By::Person, &["branch", "new", "b2"]),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "b2", "--idem-key", "e2"),
    ),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "b2", "--idem-key", "e3"),
    ),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "b2", "--idem-key", "e4"),
    ),
    ("cherry-pick", By::Person, &["cherry-pick", "e2"]),
    ("drop", By::Person, &["drop", "e3", "--from", "b2"]),
    ("merge", By::Person, &["merge", "b2"]),
    ("revert", By::Person, &["revert", "@/merge/mergeId"]),
    ("log", By::Person, &["log"]),
    ("log", By::Person, &["log", "e2"]),
    // branch
    ("branch.ls", By::Person, &["branch", "ls", "--all"]),
    (
        "branch.rename",
        By::Person,
        &["branch", "rename", "b2", "b3"],
    ),
    ("branch.default", By::Person, &["branch", "default", "b3"]),
    (
        "branch.default",
        By::Person,
        &["branch", "default", "--clear"],
    ),
    ("branch.archive", By::Person, &["branch", "archive", "b3"]),
    // review
    ("branch.new", By::Person, &["branch", "new", "r1"]),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "r1", "--idem-key", "r1e"),
    ),
    (
        "review.request",
        By::Person,
        &["--branch", "r1", "review", "request", "--title", "R1"],
    ),
    ("review.show", By::Person, &["review", "show", "@/item/id"]),
    (
        "review.refresh",
        By::Person,
        &["review", "refresh", "@/item/id"],
    ),
    (
        "review.comment",
        By::Person,
        &["review", "comment", "@/item/id", "looks good"],
    ),
    (
        "review.decide",
        By::Person,
        &["review", "decide", "@/comment/itemId", "--accept", "r1e"],
    ),
    (
        "review.merge",
        By::Person,
        &["review", "merge", "@/item/id"],
    ),
    ("review.ls", By::Person, &["review", "ls"]),
    ("branch.new", By::Person, &["branch", "new", "r2"]),
    (
        "clip.insert",
        By::Setup,
        insert!("--branch", "r2", "--idem-key", "r2e"),
    ),
    (
        "review.request",
        By::Person,
        &["--branch", "r2", "review", "request", "--title", "R2"],
    ),
    (
        "review.close",
        By::Person,
        &["review", "close", "@/item/id", "--dismissed"],
    ),
    // try (last: it moves the default branch)
    ("try", By::Person, &["try", "t1"]),
    ("clip.insert", By::Setup, insert!("--idem-key", "t1e")),
    ("try.keep", By::Person, &["try", "keep"]),
    ("try", By::Person, &["try", "t2"]),
    ("try.drop", By::Person, &["try", "drop"]),
];

#[test]
fn every_typed_output_is_exercised() {
    let dir = here();
    let all = ok(fin(dir.path(), dir.path(), &["schema", "--outputs"]));
    let typed: BTreeSet<&str> = all["outputs"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, s)| s.get("x-dynamic").is_none())
        .map(|(k, _)| k.as_str())
        .collect();
    let listed: BTreeSet<&str> = (EXERCISED.iter())
        .filter(|(_, by, _)| !matches!(by, By::Setup))
        .map(|(id, _, _)| *id)
        .collect();
    let missing: Vec<&&str> = typed.difference(&listed).collect();
    assert!(
        missing.is_empty(),
        "typed outputs no invocation exercises (add them to EXERCISED): {missing:?}"
    );
    let stale: Vec<&&str> = listed.difference(&typed).collect();
    assert!(stale.is_empty(), "EXERCISED lists untyped ids: {stale:?}");
}

#[test]
fn exercised_invocations_pass_their_check() {
    let Some(host) = AgentHost::start("exercised_invocations_pass_their_check") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let a1 = ok(host.fin(&dir, &["status"]))["assets"][0]
        .as_str()
        .unwrap()
        .to_string();
    let mut last = Value::Null;
    for (id, by, args) in EXERCISED {
        let args: Vec<String> = (args.iter())
            .map(
                |a| match a.strip_prefix('@').filter(|at| at.starts_with('/')) {
                    _ if *a == "$a1" => a1.clone(),
                    Some(at) => last.pointer(at).and_then(Value::as_str).map_or_else(
                        || panic!("{id} {args:?}: no string at {at} in {last}"),
                        str::to_string,
                    ),
                    None => a.to_string(),
                },
            )
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let run = match by {
            By::Person | By::Setup => host.fin(&dir, &args),
            By::Session => host.agent(&s, &ws, &args),
        };
        assert_eq!(run.code, 0, "{id} {args:?}: {}", run.stdout);
        last = run.json;
    }
}

#[test]
fn an_offline_status_passes_its_check() {
    let snap = json!({
        "rev": 3,
        "project": {
            "id": "p1", "name": "Film", "schemaVersion": 2, "rate": "30",
            "timelines": [{
                "id": "tl1", "name": "Main", "rate": "30",
                "resolution": { "width": 1920, "height": 1080 },
                "tracks": [{ "id": "t1", "kind": "video", "name": "V1", "items": [] }]
            }],
            "assets": {}
        }
    });
    let run = support::offline(&snap, &["status"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["server"], false, "{}", run.stdout);
}
