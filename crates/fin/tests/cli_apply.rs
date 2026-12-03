//! `fin apply` against a real `finisherd` (plan 7G Task 4, Decisions 5–7): a spec is one
//! transaction, refused whole on its first bad edit; `expect.rev` refuses a moved head with
//! `CONFLICT {reason: headMoved, expected, head}` (exit 4) instead of rebasing, a dry run
//! predicts it, and a keyed retry of a commit that landed answers that commit. The tests print
//! `SKIPPED <test>: <reason>` and pass when Node or fin-node is missing, unless
//! `FIN_REQUIRE_SERVER=1`.

use crate::support;
use crate::tagged;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use support::{Run, Server, assert_error, fin, fin_cmd, finish, media, ok};
use tagged::Tag;

/// `fin <args> apply <source>` in `cwd`, with `stdin` piped when given.
fn apply_run(sd: &Path, cwd: &Path, args: &[&str], source: &str, stdin: Option<&str>) -> Run {
    use std::io::Write as _;
    let mut all: Vec<&str> = args.to_vec();
    all.extend(["apply", source]);
    let mut cmd = fin_cmd(sd, cwd, &all);
    cmd.stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut pipe = child.stdin.take().unwrap();
    if let Some(text) = stdin {
        pipe.write_all(text.as_bytes()).unwrap();
    }
    drop(pipe);
    finish(&all, child.wait_with_output().unwrap())
}

/// `fin <args> apply spec.json`, the spec written to `cwd/spec.json` first.
fn apply(sd: &Path, cwd: &Path, args: &[&str], spec: &Value) -> Run {
    std::fs::write(cwd.join("spec.json"), spec.to_string()).unwrap();
    apply_run(sd, cwd, args, "spec.json", None)
}

fn spec(edits: Vec<Value>, expect: Option<&Value>) -> Value {
    let mut doc = json!({ "version": 1, "edits": edits });
    if let Some(rev) = expect {
        doc["expect"] = json!({ "rev": rev });
    }
    doc
}

fn edit(cmd: &str, args: Value) -> Value {
    json!({ "cmd": cmd, "args": args })
}

/// Five edits on the project's clips, spelled with its device tag `t`.
fn five(t: &Tag) -> Vec<Value> {
    vec![
        edit("track.add", json!({ "kind": "video" })),
        edit("marker.add", json!({ "at": "1s", "label": "m" })),
        edit("clip.trim", json!({ "clip": t.id("c1"), "end": "-1s" })),
        edit("effect.add", json!({ "item": t.id("c2"), "kind": "blur" })),
        edit(
            "param.set",
            json!({ "target": t.id("c2"), "path": "opacity", "value": 0.5 }),
        ),
    ]
}

/// A server and a project `film` holding `v.mp4` (10 s, video only) as a1, with c1 (0–4 s)
/// and c2 (4–8 s) on t1; minted ids carry the project's device tag, returned beside the folder.
fn project(server: &Server) -> (PathBuf, Tag) {
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media(&dir.join("v.mp4"), 10);
    let added = ok(fin(&server.sd, &dir, &["asset", "add", "v.mp4"]));
    let t = Tag::of(&added["bindings"]["$asset"]);
    let a1 = t.id("a1");
    for at in ["0", "end"] {
        ok(fin(
            &server.sd,
            &dir,
            &[
                "clip", "insert", "--track", "t1", "--at", at, "--asset", &a1, "--dur", "4s",
            ],
        ));
    }
    (dir, t)
}

fn rev(sd: &Path, dir: &Path) -> Value {
    ok(fin(sd, dir, &["status"]))["rev"].clone()
}

/// A person's commit (no agent credential): a marker.
fn person_commits(sd: &Path, dir: &Path, label: &str) {
    ok(fin(
        sd,
        dir,
        &["marker", "add", "--at", "3s", "--label", label],
    ));
}

/// Five edits are one commit (one rev), each echoed by its index; the same spec from stdin
/// commits the same way.
#[test]
fn apply_from_stdin_and_file() {
    let Some(server) = Server::start("apply_from_stdin_and_file") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir).as_u64().unwrap();
    let r = ok(apply(sd, &dir, &[], &spec(five(&t), None)));
    assert_eq!(r["rev"], head + 1, "{r}");
    let resolved = r["steps"].as_array().unwrap();
    assert_eq!(resolved.len(), 5, "{r}");
    for (i, step) in resolved.iter().enumerate() {
        assert_eq!(step["index"], i, "{r}");
        assert_eq!(step["cmd"], five(&t)[i]["cmd"], "{r}");
    }
    assert!(r["bindings"]["$track0"].is_string(), "{r}");
    let text = spec(five(&t), None).to_string();
    let r = ok(apply_run(sd, &dir, &[], "-", Some(&text)));
    assert_eq!(r["rev"], head + 2, "{r}");
}

/// An invalid edit 3 of 5: `APPLY_INVALID {index: 2, error}` (exit 3), the head unchanged.
#[test]
fn apply_invalid_commits_nothing() {
    let Some(server) = Server::start("apply_invalid_commits_nothing") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let mut edits = five(&t);
    edits[2] = edit("clip.trim", json!({ "clip": "c99", "end": "-1s" }));
    for args in [&[][..], &["--idem-key", "apply-invalid"][..]] {
        let r = apply(sd, &dir, args, &spec(edits.clone(), None));
        assert_error(&r, 3, "APPLY_INVALID");
        assert_eq!(r.json["error"]["details"]["index"], 2, "{}", r.stdout);
        assert_eq!(
            r.json["error"]["details"]["error"]["code"], "NOT_FOUND",
            "{}",
            r.stdout
        );
        assert_eq!(rev(sd, &dir), head);
    }
}

/// The ask of Decision 6 end to end: a spec written against the head; a person's commit lands
/// before `fin apply`, which exits 4 with `headMoved` and the real head, nothing committed;
/// the spec again with the new head's rev lands.
#[test]
fn apply_expect_rev_against_server() {
    let Some(server) = Server::start("apply_expect_rev_against_server") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let written = rev(sd, &dir);
    person_commits(sd, &dir, "person");
    let head = rev(sd, &dir);
    assert_eq!(head, written.as_u64().unwrap() + 1);
    let r = apply(sd, &dir, &[], &spec(five(&t), Some(&written)));
    assert_error(&r, 4, "CONFLICT");
    let d = &r.json["error"]["details"];
    assert_eq!(d["reason"], "headMoved", "{}", r.stdout);
    assert_eq!(d["expected"], written, "{}", r.stdout);
    assert_eq!(d["head"], head, "{}", r.stdout);
    assert_eq!(rev(sd, &dir), head, "nothing committed");
    let r = ok(apply(sd, &dir, &[], &spec(five(&t), Some(&head))));
    assert_eq!(r["rev"], head.as_u64().unwrap() + 1, "{r}");
}

/// A person's commit deletes the clip the spec trims: the moved head is the answer (exit 4
/// `headMoved`), not the edit it broke (`APPLY_INVALID … NOT_FOUND`), for a commit and a dry
/// run alike, which name the store's own branch id (`fin branch ls`).
#[test]
fn moved_head_that_breaks_an_edit_is_head_moved() {
    let Some(server) = Server::start("moved_head_that_breaks_an_edit_is_head_moved") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let written = rev(sd, &dir);
    let trim = vec![edit(
        "clip.trim",
        json!({ "clip": t.id("c1"), "end": "-1s" }),
    )];
    ok(fin(sd, &dir, &["clip", "delete", &t.id("c1")]));
    let head = rev(sd, &dir);
    let mut branches = Vec::new();
    for args in [
        &["--dry-run"][..],
        &[][..],
        &["--idem-key", "apply-broken"][..],
    ] {
        let r = apply(sd, &dir, args, &spec(trim.clone(), Some(&written)));
        assert_error(&r, 4, "CONFLICT");
        let d = &r.json["error"]["details"];
        assert_eq!(d["reason"], "headMoved", "{args:?}: {}", r.stdout);
        assert_eq!(d["expected"], written, "{}", r.stdout);
        assert_eq!(d["head"], head, "{}", r.stdout);
        branches.push(d["branch"].clone());
    }
    assert_eq!(rev(sd, &dir), head, "nothing committed");
    // The store's own id for the branch, not one fin derived the same way three times.
    let listed = ok(fin(sd, &dir, &["branch", "ls"]));
    let main = (listed["branches"].as_array().unwrap().iter())
        .find(|v| v["name"] == "main")
        .map(|v| v["id"].clone())
        .unwrap_or_else(|| panic!("no main: {listed}"));
    assert!(main.is_string(), "{listed}");
    assert!(
        branches.iter().all(|b| *b == main),
        "{branches:?} vs {main}"
    );
    // An `expect.rev` ahead of the head (another server's rev, a typo): the broken edit is
    // `headMoved` for a commit too, as for the dry run (#477).
    let ahead = json!(head.as_u64().unwrap() + 5);
    for args in [&["--dry-run"][..], &[][..]] {
        let r = apply(sd, &dir, args, &spec(trim.clone(), Some(&ahead)));
        assert_error(&r, 4, "CONFLICT");
        let d = &r.json["error"]["details"];
        assert_eq!(d["reason"], "headMoved", "{args:?}: {}", r.stdout);
        assert_eq!(
            (&d["expected"], &d["head"]),
            (&ahead, &head),
            "{}",
            r.stdout
        );
    }
}

/// The same with a key: the refused attempt committed nothing, so the key is free for the spec
/// with the new head (another `expect` is another command, but nothing holds the key).
#[test]
fn expect_rev_refuses_moved_head() {
    let Some(server) = Server::start("expect_rev_refuses_moved_head") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let written = rev(sd, &dir);
    person_commits(sd, &dir, "person");
    let key = ["--idem-key", "apply-moved"];
    let r = apply(sd, &dir, &key, &spec(five(&t), Some(&written)));
    assert_error(&r, 4, "CONFLICT");
    assert_eq!(r.json["error"]["details"]["reason"], "headMoved");
    let head = rev(sd, &dir);
    let r = ok(apply(sd, &dir, &key, &spec(five(&t), Some(&head))));
    assert_eq!(r["rev"], head.as_u64().unwrap() + 1, "{r}");
}

/// Without `expect` a spec written before a person's commit rebases onto it.
#[test]
fn no_expect_rebases() {
    let Some(server) = Server::start("no_expect_rebases") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    std::fs::write(dir.join("spec.json"), spec(five(&t), None).to_string()).unwrap();
    person_commits(sd, &dir, "person");
    let head = rev(sd, &dir).as_u64().unwrap();
    let r = ok(apply_run(sd, &dir, &[], "spec.json", None));
    assert_eq!(r["rev"], head + 1, "{r}");
}

/// A keyed apply that landed: the same key and spec answer that commit after the head moved
/// (not `headMoved`); the same key with another `expect.rev` is `IDEM_KEY_REUSED`.
#[test]
fn keyed_retry_after_landing_answers_commit() {
    let Some(server) = Server::start("keyed_retry_after_landing_answers_commit") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let key = ["--idem-key", "apply-landed"];
    let s = spec(five(&t), Some(&head));
    let first = ok(apply(sd, &dir, &key, &s));
    person_commits(sd, &dir, "after");
    let again = ok(apply(sd, &dir, &key, &s));
    assert_eq!(again["rev"], first["rev"], "{again}");
    assert_eq!(again["txId"], first["txId"], "{again}");
    assert_eq!(again["bindings"], first["bindings"], "{again}");
    // `expect_rev_in_args_hash`: another rev under the same key is another command.
    let other = spec(five(&t), Some(&json!(head.as_u64().unwrap() + 2)));
    let r = apply(sd, &dir, &key, &other);
    assert_error(&r, 3, "IDEM_KEY_REUSED");
}

/// A keyed apply retried after it landed (a fresh process, which no longer has the ops it
/// sent) echoes each edit's own committed values: edit `i`'s placeholders are suffixed `i`
/// (`$clip0`), from 0, not a batch's line numbers from 1 (#787). Also when the first edit
/// allocates nothing, and for a keyed `--dry-run` retry.
#[test]
fn keyed_retry_from_the_log_echoes_each_edits_placeholders() {
    let Some(server) = Server::start("keyed_retry_from_the_log_echoes_each_edits_placeholders")
    else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let insert = edit(
        "clip.insert",
        json!({ "track": "t1", "at": "end", "asset": t.id("a1"), "dur": "1s" }),
    );
    let marker = edit("marker.add", json!({ "at": "1s", "label": "m" }));
    let trim = edit("clip.trim", json!({ "clip": t.id("c1"), "end": "-1s" }));
    // The trim's edge is read from the state after the commit, which a later edit changed,
    // so a replay cannot tell it (`echo.rs`): null, as for a batch line.
    let specs = [
        ("apply-first", vec![insert.clone(), marker], None),
        ("apply-later", vec![trim, insert], Some(0)),
    ];
    for (key, edits, unknown_edge) in specs {
        let s = spec(edits, None);
        let first = ok(apply(sd, &dir, &["--idem-key", key], &s));
        let at = (first["steps"].as_array().unwrap().iter())
            .position(|s| s["cmd"] == "clip.insert")
            .unwrap();
        assert!(first["steps"][at]["resolved"]["at"].is_string(), "{first}");
        let mut want = first["steps"].clone();
        if let Some(i) = unknown_edge {
            want[i]["resolved"]["edgePosition"] = Value::Null;
        }
        for args in [&["--idem-key", key][..], &["--dry-run", "--idem-key", key]] {
            let again = ok(apply(sd, &dir, args, &s));
            assert_eq!(again["rev"], first["rev"], "{again}");
            assert_eq!(again["steps"], want, "{key} {args:?}");
        }
    }
}

/// `--dry-run` answers the planned delta and commits nothing; with a stale `expect` it answers
/// `headMoved`, as the commit would.
#[test]
fn apply_dry_run_delta() {
    let Some(server) = Server::start("apply_dry_run_delta") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let dry = ok(apply(
        sd,
        &dir,
        &["--dry-run"],
        &spec(five(&t), Some(&head)),
    ));
    assert_eq!(dry["dryRun"], true, "{dry}");
    assert!(dry.get("rev").is_none(), "{dry}");
    assert_eq!(dry["steps"].as_array().unwrap().len(), 5, "{dry}");
    assert_eq!(rev(sd, &dir), head);
    // `dry_run_predicts_head_moved`.
    person_commits(sd, &dir, "person");
    let r = apply(sd, &dir, &["--dry-run"], &spec(five(&t), Some(&head)));
    assert_error(&r, 4, "CONFLICT");
    assert_eq!(r.json["error"]["details"]["reason"], "headMoved");
    assert_eq!(r.json["error"]["details"]["head"], rev(sd, &dir));
    let now = rev(sd, &dir);
    let dry = ok(apply(sd, &dir, &["--dry-run"], &spec(five(&t), Some(&now))));
    let real = ok(apply(sd, &dir, &[], &spec(five(&t), Some(&now))));
    assert_eq!(real["diff"], dry["diff"], "{real}");
    assert_eq!(real["bindings"], dry["bindings"], "{real}");
}

/// A dry run whose head moves after fin read it (held at `FIN_TEST_COMMIT_GATE`, before the
/// server's plan) is refused `headMoved` by the server's plan too: it carries `expectRev`.
#[test]
fn apply_dry_run_head_moved_before_plan() {
    let Some(server) = Server::start("apply_dry_run_head_moved_before_plan") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    std::fs::write(
        dir.join("spec.json"),
        spec(five(&t), Some(&head)).to_string(),
    )
    .unwrap();
    let gate = server.root.join("gate");
    let args = ["--dry-run", "apply", "spec.json"];
    let writer = fin_cmd(sd, &dir, &args)
        .env("FIN_TEST_COMMIT_GATE", &gate)
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !std::fs::read_dir(&server.root)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("gate.ready."))
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the dry run never reached the gate"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    person_commits(sd, &dir, "person");
    std::fs::write(&gate, b"").unwrap();
    let r = finish(&args, writer.wait_with_output().unwrap());
    assert_error(&r, 4, "CONFLICT");
    assert_eq!(r.json["error"]["details"]["reason"], "headMoved");
    assert_eq!(r.json["error"]["details"]["expected"], head);
    assert_eq!(r.json["error"]["details"]["head"], rev(sd, &dir));
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
