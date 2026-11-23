//! `fin batch` over every composable write (plan 7G Task 3, OD1: the whole input is one
//! transaction). Offline cases run against the `FIN_OFFLINE_SNAPSHOT` hook; online ones against
//! a real `finisherd` (they print `SKIPPED <test>: <reason>` and pass when Node or fin-node is
//! missing, unless `FIN_REQUIRE_SERVER=1`).

mod support;
mod tagged;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use support::fontserver::{self, CatalogFile, FontServer};
use support::{Run, Server, fin, fin_cmd, finish, media, media_av, ok};
use tagged::Tag;

/// `fin <args> batch` in `cwd` with `lines` on stdin (`sd`: server data; with `snapshot`, the
/// offline hook instead of a server).
fn batch_in(sd: &Path, cwd: &Path, args: &[&str], snapshot: Option<&Path>, lines: &str) -> Run {
    use std::io::Write as _;
    let mut all: Vec<&str> = args.to_vec();
    all.push("batch");
    let mut cmd = fin_cmd(sd, cwd, &all);
    if let Some(file) = snapshot {
        cmd.env("FIN_OFFLINE_SNAPSHOT", file);
    }
    cmd.stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(lines.as_bytes()).unwrap();
    drop(stdin);
    finish(&all, child.wait_with_output().unwrap())
}

/// `fin batch` against the offline snapshot of [`support::settings::snapshot`].
fn offline_batch(lines: &[Value]) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("snapshot.json");
    std::fs::write(&file, support::settings::snapshot().to_string()).unwrap();
    batch_in(
        &dir.path().join("no-server"),
        dir.path(),
        &[],
        Some(&file),
        &jsonl(lines),
    )
}

fn jsonl(lines: &[Value]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

fn line(cmd: &str, args: Value) -> Value {
    json!({ "cmd": cmd, "args": args })
}

/// The ids the online tests name that the server mints (spec 4 §4.9.1: they carry the
/// project's device tag). `c99`/`c999` name nothing either way and stay bare.
const MINTED: &[&str] = &["a1", "a2", "c1", "c2", "c3", "c4", "tl2", "t3", "st1"];

/// [`line`] with the [`MINTED`] ids in `args` under `t`'s tag.
fn tline(t: &Tag, cmd: &str, args: Value) -> Value {
    line(cmd, t.json(args, MINTED))
}

/// The registry's composable commands, from `fin schema --registry`.
fn composable() -> Vec<String> {
    let (_guard, dir) = support::real_tempdir();
    let reg = ok(fin(&dir, &dir, &["schema", "--registry"]));
    let mut names: Vec<String> = reg["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["composable"] == true)
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    names
}

/// No hand list: `fin schema batch` names exactly the composable rows, and a line naming any
/// other command is `USAGE {line, cmd, reason: notComposable}` (nothing planned).
#[test]
fn batchable_list_is_derived() {
    let (_guard, dir) = support::real_tempdir();
    let schema = ok(fin(&dir, &dir, &["schema", "batch"]));
    let mut listed: Vec<String> = schema["properties"]["cmd"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect();
    listed.sort();
    let rows = composable();
    assert!(rows.len() > 40, "{rows:?}");
    assert_eq!(listed, rows);
    let ok_line = line("clip.delete", json!({ "clip": "c1" }));
    for (cmd, args) in [
        ("undo", json!({})),
        ("track.ls", json!({})),
        ("asset.reprobe", json!({ "asset": "a1" })),
        ("checkpoint", json!({ "name": "x" })),
        ("merge", json!({ "branch": "b1" })),
    ] {
        let r = offline_batch(&[ok_line.clone(), line(cmd, args)]);
        assert_eq!(r.code, 2, "{cmd}: {}", r.stdout);
        let e = &r.json["error"];
        assert_eq!(e["code"], "USAGE", "{cmd}: {}", r.stdout);
        assert_eq!(e["details"]["line"], 2, "{cmd}: {}", r.stdout);
        assert_eq!(
            e["details"]["reason"], "notComposable",
            "{cmd}: {}",
            r.stdout
        );
        assert_eq!(e["details"]["cmd"], cmd, "{}", r.stdout);
    }
}

/// Each line's new ids bind as `$<kind>N` (N its line number), and a later line names them.
#[test]
fn batch_bindings_for_every_create() {
    let r = offline_batch(&[
        line("track.add", json!({ "kind": "video" })),
        line(
            "clip.insert",
            json!({ "track": "$track1", "at": "0", "asset": "a1", "dur": "2s", "noAudio": true }),
        ),
        line("effect.add", json!({ "item": "$clip2", "kind": "blur" })),
        line(
            "keyframe.set",
            json!({ "item": "$clip2", "path": "opacity", "at": "1s", "value": "0.5" }),
        ),
        line(
            "keyframe.set",
            json!({ "item": "$clip2", "path": "opacity", "key": "$kf4", "value": "0.25" }),
        ),
        line(
            "param.set",
            json!({ "target": "$clip2", "path": "transform.rotation", "value": "45deg" }),
        ),
        line("marker.add", json!({ "at": "1s", "label": "x" })),
        line("bin.add", json!({ "name": "B" })),
        line("style.add", json!({ "name": "S" })),
        line("timeline.add", json!({ "name": "T" })),
        line("caption.split", json!({ "item": "cap1", "word": 1 })),
        line("item.split", json!({ "item": "c1", "at": "2s" })),
    ]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    let bindings = r.json["bindings"].as_object().unwrap();
    for p in [
        "$track1",
        "$clip2",
        "$fx3",
        "$kf4",
        "$marker7",
        "$bin8",
        "$style9",
        "$timeline10",
        "$cap11",
    ] {
        assert!(bindings.contains_key(p), "no {p}: {}", r.json["bindings"]);
    }
    assert!(bindings.contains_key("$split12"), "{}", r.json["bindings"]);
    // Line 5 edited the key line 4 made: one key more than the snapshot's two, at 0.25.
    assert_eq!(r.json["resolved"][4]["resolved"]["key"], bindings["$kf4"]);
    assert_eq!(r.json["resolved"][4]["resolved"]["value"], 0.25);
}

/// `timeline` in a line selects that line's timeline (as `fin --timeline <tl>` does); the next
/// line is back on the outer call's.
#[test]
fn batch_line_timeline() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("snapshot.json");
    let mut snap = support::settings::snapshot();
    let tl2 = json!({ "id": "tl2", "name": "Alt", "rate": "25",
                      "resolution": { "width": 1920, "height": 1080 }, "tracks": [] });
    snap["project"]["timelines"]
        .as_array_mut()
        .unwrap()
        .push(tl2);
    std::fs::write(&file, snap.to_string()).unwrap();
    let lines = jsonl(&[
        line(
            "marker.add",
            json!({ "at": "1s", "label": "a", "timeline": "tl2" }),
        ),
        line("marker.add", json!({ "at": "1s", "label": "b" })),
    ]);
    let r = batch_in(
        &tmp.path().join("no-server"),
        tmp.path(),
        &[],
        Some(&file),
        &lines,
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    let resolved = &r.json["resolved"];
    assert_eq!(resolved[0]["resolved"]["timeline"], "tl2", "{resolved}");
    assert_eq!(resolved[1]["resolved"]["timeline"], "tl1", "{resolved}");
}

/// A server and a project `film` holding `av.mp4` (10 s, video and audio) as a1 and `v.mp4`
/// (10 s, video only) as a2, with c1 (a2, 0–4 s) and c2 (a2, 4–8 s) on t1, and the project's
/// device tag (`a1_<tag>`, `c1_<tag>`).
fn project(server: &Server) -> (PathBuf, Tag) {
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media_av(&dir.join("av.mp4"), 10);
    media(&dir.join("v.mp4"), 10);
    let added = ok(fin(&server.sd, &dir, &["asset", "add", "av.mp4"]));
    let t = Tag::of(&added["bindings"]["$asset"]);
    ok(fin(&server.sd, &dir, &["asset", "add", "v.mp4"]));
    let a2 = t.id("a2");
    for at in ["0", "end"] {
        ok(fin(
            &server.sd,
            &dir,
            &[
                "clip", "insert", "--track", "t1", "--at", at, "--asset", &a2, "--dur", "4s",
            ],
        ));
    }
    (dir, t)
}

fn rev(sd: &Path, dir: &Path) -> Value {
    ok(fin(sd, dir, &["status"]))["rev"].clone()
}

/// Seven lines planned, the seventh refused: `details.line = 7`, and the branch head is where
/// it was (nothing of lines 1–6 committed), for a refusal while parsing and while planning.
#[test]
fn batch_line_error_commits_nothing() {
    let Some(server) = Server::start("batch_line_error_commits_nothing") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let six = [
        tline(&t, "track.add", json!({ "kind": "video" })),
        tline(&t, "marker.add", json!({ "at": "1s", "label": "m" })),
        tline(&t, "effect.add", json!({ "item": "c1", "kind": "blur" })),
        tline(
            &t,
            "param.set",
            json!({ "target": "c2", "path": "opacity", "value": 0.5 }),
        ),
        tline(&t, "bin.add", json!({ "name": "B" })),
        tline(&t, "clip.trim", json!({ "clip": "c1", "end": "-1s" })),
    ];
    for (seventh, exit, code) in [
        (
            tline(&t, "clip.trim", json!({ "clip": "c99", "end": "-1s" })),
            3,
            "NOT_FOUND",
        ),
        (
            tline(
                &t,
                "param.set",
                json!({ "target": "c1", "path": "opacity", "value": 9 }),
            ),
            3,
            "",
        ),
        (tline(&t, "undo", json!({})), 2, "USAGE"),
        (
            tline(&t, "clip.delete", json!({ "clip": "c1", "nope": true })),
            2,
            "USAGE",
        ),
    ] {
        for keyed in [false, true] {
            let mut lines = six.to_vec();
            lines.push(seventh.clone());
            let args: &[&str] = if keyed {
                &["--idem-key", "late-error"]
            } else {
                &[]
            };
            let r = batch_in(sd, &dir, args, None, &jsonl(&lines));
            assert_eq!(r.code, exit, "{seventh} keyed={keyed}: {}", r.stdout);
            let e = &r.json["error"];
            if !code.is_empty() {
                assert_eq!(e["code"], code, "{seventh}: {}", r.stdout);
            }
            assert_eq!(
                e["details"]["line"], 7,
                "{seventh} keyed={keyed}: {}",
                r.stdout
            );
            assert_eq!(rev(sd, &dir), head, "{seventh} keyed={keyed}: committed");
        }
    }
    // The same six lines alone commit, once.
    let r = ok(batch_in(sd, &dir, &[], None, &jsonl(&six)));
    assert_eq!(r["rev"], head.as_u64().unwrap() + 1, "{r}");
}

/// The key covers the whole input: the same key and input answer the commit; one line changed
/// is `IDEM_KEY_REUSED`.
#[test]
fn batch_key_scope() {
    let Some(server) = Server::start("batch_key_scope") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let lines = [
        tline(&t, "marker.add", json!({ "at": "1s", "label": "m" })),
        tline(&t, "effect.add", json!({ "item": "c1", "kind": "blur" })),
        tline(&t, "clip.trim", json!({ "clip": "c2", "end": "-1s" })),
    ];
    let args = ["--idem-key", "batch-scope"];
    let first = ok(batch_in(sd, &dir, &args, None, &jsonl(&lines)));
    let head = rev(sd, &dir);
    assert_eq!(head, first["rev"]);
    let again = ok(batch_in(sd, &dir, &args, None, &jsonl(&lines)));
    assert_eq!(again["rev"], first["rev"], "{again}");
    assert_eq!(again["txId"], first["txId"], "{again}");
    assert_eq!(again["bindings"], first["bindings"], "{again}");
    let mut changed = lines.to_vec();
    changed[1] = tline(&t, "effect.add", json!({ "item": "c2", "kind": "blur" }));
    let r = batch_in(sd, &dir, &args, None, &jsonl(&changed));
    assert_eq!(r.code, 3, "{}", r.stdout);
    assert_eq!(r.json["error"]["code"], "IDEM_KEY_REUSED", "{}", r.stdout);
    assert_eq!(rev(sd, &dir), head);
}

/// `--dry-run` answers the whole input's delta (diff, bindings, every line's resolved values)
/// and commits nothing.
#[test]
fn batch_dry_run_delta() {
    let Some(server) = Server::start("batch_dry_run_delta") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let lines = jsonl(&[
        tline(&t, "track.add", json!({ "kind": "audio" })),
        tline(&t, "effect.add", json!({ "item": "c1", "kind": "blur" })),
        tline(&t, "clip.trim", json!({ "clip": "c2", "end": "-1s" })),
    ]);
    let dry = ok(batch_in(sd, &dir, &["--dry-run"], None, &lines));
    assert_eq!(dry["dryRun"], true, "{dry}");
    assert!(dry.get("rev").is_none(), "{dry}");
    assert!(dry["bindings"]["$track1"].is_string(), "{dry}");
    assert!(dry["bindings"]["$fx2"].is_string(), "{dry}");
    assert_eq!(dry["resolved"].as_array().unwrap().len(), 3, "{dry}");
    assert!(
        !dry["diff"]["changes"].as_array().unwrap().is_empty(),
        "{dry}"
    );
    assert_eq!(rev(sd, &dir), head);
    // The commit makes the delta the dry run predicted.
    let real = ok(batch_in(sd, &dir, &[], None, &lines));
    assert_eq!(real["diff"], dry["diff"], "{real}");
    assert_eq!(real["bindings"], dry["bindings"], "{real}");
}

/// A single command's `--dry-run` with a server names the ids its commit mints (spec 4 §4.9.7
/// question 10: the server's plan, `tx.commit {dryRun: true}`), and commits nothing.
#[test]
fn single_dry_run_names_the_minted_ids() {
    let Some(server) = Server::start("single_dry_run_names_the_minted_ids") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let args = ["track", "add", "--kind", "audio"];
    let dry = ok(fin(sd, &dir, &[&["--dry-run"][..], &args].concat()));
    assert_eq!(dry["bindings"]["$track"], json!(t.id("t3")), "{dry}");
    assert_eq!(rev(sd, &dir), head);
    let real = ok(fin(sd, &dir, &args));
    assert_eq!(real["bindings"], dry["bindings"], "{real}");
    assert_eq!(real["diff"], dry["diff"], "{real}");
}

/// 4C edits in one input (caption import and text, an effect and its parameter, a trim): one
/// commit, the fonts the captions need planned once for it.
#[test]
fn batch_takes_4c_edits() {
    let fonts = FontServer::start();
    let bytes = fin_testfonts::test_sans();
    let url = fonts.serve("sans.ttf", &bytes);
    let catalog = fontserver::catalog_json(
        "2026.11.1",
        &[CatalogFile {
            id: "sans",
            family: "Test Sans",
            weight: 400,
            bytes: &bytes,
            url,
        }],
        &["sans"],
    );
    let Some(f) = fontserver::start("batch_takes_4c_edits", &catalog) else {
        return;
    };
    let (dir, t) = project(&f.server);
    let sd = &f.server.sd;
    let words = json!([
        { "text": "Hello", "start": 0, "end": 0.5 },
        { "text": "again", "start": 4.25, "end": "5" },
    ]);
    std::fs::write(dir.join("w.json"), words.to_string()).unwrap();
    let head = rev(sd, &dir).as_u64().unwrap();
    let lines = jsonl(&[
        tline(&t, "track.add", json!({ "kind": "caption" })),
        tline(
            &t,
            "style.add",
            json!({ "name": "S", "set": ["text.family=Test Sans", "text.weight=400"] }),
        ),
        tline(
            &t,
            "caption.import",
            json!({ "track": "$track1", "words": "w.json", "style": "$style2" }),
        ),
        tline(
            &t,
            "caption.set-text",
            json!({ "item": "$cap1_3", "text": "Hi there" }),
        ),
        tline(&t, "effect.add", json!({ "item": "c1", "kind": "blur" })),
        tline(
            &t,
            "param.set",
            json!({ "target": "c2", "path": "opacity", "value": 0.5 }),
        ),
        tline(&t, "clip.trim", json!({ "clip": "c2", "end": "-1s" })),
    ]);
    let r = ok(batch_in(sd, &dir, &[], None, &lines));
    assert_eq!(r["rev"], head + 1, "{r}");
    assert_eq!(rev(sd, &dir), head + 1);
    assert_eq!(r["resolved"].as_array().unwrap().len(), 7, "{r}");
    let planned = r["fonts"]["planned"].as_array().unwrap();
    assert_eq!(planned.len(), 1, "{r}");
    assert!(r["bindings"]["$cap1_3"].is_string(), "{r}");
    assert!(r["bindings"]["$fx5"].is_string(), "{r}");
    assert_eq!(r["resolved"][3]["resolved"]["text"], "Hi there", "{r}");
    assert_eq!(r["resolved"][5]["resolved"]["value"], 0.5, "{r}");
}

/// A line edits an effect an earlier line added, through its binding in the parameter path
/// (`effects.$fx1.radius`): set, keyed and removed, the path echoed as given.
#[test]
fn batch_edits_new_effect_by_binding() {
    let path = "effects.$fx1.radius";
    let r = offline_batch(&[
        line("effect.add", json!({ "item": "c1", "kind": "blur" })),
        line(
            "param.set",
            json!({ "target": "c1", "path": path, "value": 4 }),
        ),
        line(
            "keyframe.set",
            json!({ "item": "c1", "path": path, "at": "1s", "value": 2 }),
        ),
        line(
            "keyframe.remove",
            json!({ "item": "c1", "path": path, "key": "$kf3" }),
        ),
    ]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    for i in 1..4 {
        assert_eq!(
            r.json["resolved"][i]["resolved"]["path"], path,
            "{}",
            r.stdout
        );
    }
    assert_eq!(
        r.json["resolved"][3]["resolved"]["key"], r.json["resolved"][2]["resolved"]["key"],
        "{}",
        r.stdout
    );
}

/// A keyed batch whose first line holds a validation error for the server and whose second
/// cannot be planned (a missing item, or a bad input) reports the first line (nothing
/// committed under the key).
#[test]
fn batch_reports_first_failure() {
    let Some(server) = Server::start("batch_reports_first_failure") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let seconds = [
        tline(
            &t,
            "param.set",
            json!({ "target": "c999", "path": "opacity", "value": 0.5 }),
        ),
        tline(
            &t,
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "at": "1s", "value": 0.5, "interp": "bogus" }),
        ),
    ];
    for second in seconds {
        let lines = jsonl(&[
            tline(&t, "track.move", json!({ "track": "t1", "index": 999 })),
            second.clone(),
        ]);
        for args in [&["--idem-key", "first-failure"][..], &[]] {
            let r = batch_in(sd, &dir, args, None, &lines);
            assert_eq!(r.code, 3, "{second} {args:?}: {}", r.stdout);
            let e = &r.json["error"];
            assert_eq!(
                e["code"], "INVALID_RANGE",
                "{second} {args:?}: {}",
                r.stdout
            );
            assert_eq!(e["details"]["line"], 1, "{second} {args:?}: {}", r.stdout);
            assert_eq!(rev(sd, &dir), head);
        }
    }
}

/// A key inserted by time echoes the id the server minted (not the working copy's guess, a
/// removed key's id) on its own line.
#[test]
fn batch_keyframe_echoes_committed_key() {
    let Some(server) = Server::start("batch_keyframe_echoes_committed_key") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let set = ok(fin(
        sd,
        &dir,
        &[
            "keyframe",
            "set",
            &t.id("c1"),
            "opacity",
            "--at",
            "1s",
            "0.5",
        ],
    ));
    let old = set["resolved"]["key"].as_str().unwrap().to_string();
    ok(fin(
        sd,
        &dir,
        &["keyframe", "remove", &t.id("c1"), "opacity", "--key", &old],
    ));
    let r = ok(batch_in(
        sd,
        &dir,
        &[],
        None,
        &jsonl(&[
            tline(&t, "marker.add", json!({ "at": "1s", "label": "m" })),
            tline(
                &t,
                "keyframe.set",
                json!({ "item": "c1", "path": "opacity", "at": "1s", "value": 0.25 }),
            ),
        ]),
    ));
    let minted = r["bindings"]["$kf2"].as_str().unwrap();
    assert_ne!(minted, old, "{r}");
    assert_eq!(r["resolved"][1]["resolved"]["key"], minted, "{r}");
}

/// A keyed retry answered from the log gives each split line its own cuts, also when the
/// retry's lines sit at other line numbers (a leading blank line).
#[test]
fn batch_retry_splits_per_line() {
    let Some(server) = Server::start("batch_retry_splits_per_line") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let lines = jsonl(&[
        tline(&t, "item.split", json!({ "item": "c1", "at": "2s" })),
        tline(&t, "item.split", json!({ "item": "c2", "at": "6s" })),
    ]);
    let args = ["--idem-key", "split-retry"];
    let first = ok(batch_in(sd, &dir, &args, None, &lines));
    let again = ok(batch_in(sd, &dir, &args, None, &lines));
    assert_eq!(again["rev"], first["rev"], "{again}");
    let shifted = ok(batch_in(sd, &dir, &args, None, &format!("\n{lines}")));
    assert_eq!(shifted["rev"], first["rev"], "{shifted}");
    let ids = |doc: &Value, i: usize| -> Vec<Value> {
        doc["resolved"][i]["resolved"]["splits"]
            .as_array()
            .unwrap_or_else(|| panic!("line {}: {doc}", i + 1))
            .iter()
            .map(|s| s["id"].clone())
            .collect()
    };
    for i in 0..2 {
        assert_eq!(ids(&first, i).len(), 1, "{first}");
        assert_eq!(ids(&again, i), ids(&first, i), "line {}: {again}", i + 1);
        assert_eq!(
            ids(&shifted, i),
            ids(&first, i),
            "step {}: {shifted}",
            i + 1
        );
    }
}

/// A keyed retry answered from the log echoes a keyframe line's committed key even when the
/// retry cannot plan that line (its item is gone: a later line deleted it).
#[test]
fn batch_retry_keyframe_line_keeps_key() {
    let Some(server) = Server::start("batch_retry_keyframe_line_keeps_key") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let lines = jsonl(&[
        tline(
            &t,
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "at": "1s", "value": 0.5 }),
        ),
        tline(&t, "clip.delete", json!({ "clip": "c1" })),
    ]);
    let args = ["--idem-key", "keyframe-retry"];
    let first = ok(batch_in(sd, &dir, &args, None, &lines));
    let key = first["bindings"]["$kf1"].clone();
    assert!(key.is_string(), "{first}");
    assert_eq!(first["resolved"][0]["resolved"]["key"], key, "{first}");
    let again = ok(batch_in(sd, &dir, &args, None, &lines));
    assert_eq!(again["rev"], first["rev"], "{again}");
    let echo = &again["resolved"][0]["resolved"];
    assert_eq!(echo["key"], key, "{again}");
    assert_eq!(echo["item"], t.id("c1"), "{again}");
    assert_eq!(echo["path"], "opacity", "{again}");
}

/// A keyed batch, run once and retried with the same key (also behind a leading blank line,
/// which renumbers the retry's lines): every retry answers the first commit.
fn keyed_twice(sd: &Path, dir: &Path, key: &str, lines: &[Value]) -> (Value, Value, Value) {
    let args = ["--idem-key", key];
    let first = ok(batch_in(sd, dir, &args, None, &jsonl(lines)));
    let again = ok(batch_in(sd, dir, &args, None, &jsonl(lines)));
    let shifted = ok(batch_in(
        sd,
        dir,
        &args,
        None,
        &format!("\n{}", jsonl(lines)),
    ));
    for doc in [&again, &shifted] {
        assert_eq!(doc["rev"], first["rev"], "{doc}");
        assert_eq!(doc["bindings"], first["bindings"], "{doc}");
    }
    assert_eq!(rev(sd, dir), first["rev"]);
    (first, again, shifted)
}

/// A nested insert's overwrite split is its own line's on a retry: a later `item.split` line
/// echoes its own cut, not the insert's (review: echo.rs, media.rs:246).
#[test]
fn batch_retry_nested_insert_owns_its_splits() {
    let Some(server) = Server::start("batch_retry_nested_insert_owns_its_splits") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    // tl2 holds a 2 s clip, so it can be nested.
    ok(fin(sd, &dir, &["timeline", "add", "--name", "N"]));
    let added = ok(fin(
        sd,
        &dir,
        &[
            "--timeline",
            &t.id("tl2"),
            "track",
            "add",
            "--kind",
            "video",
        ],
    ));
    let track = added["bindings"]["$track"].as_str().unwrap().to_string();
    ok(fin(
        sd,
        &dir,
        &[
            "clip",
            "insert",
            "--track",
            &track,
            "--at",
            "0",
            "--asset",
            &t.id("a2"),
            "--dur",
            "2s",
        ],
    ));
    let lines = [
        tline(
            &t,
            "item.insert",
            json!({ "track": "t1", "at": "1s", "nested": "tl2", "dur": "1s" }),
        ),
        tline(&t, "item.split", json!({ "item": "c2", "at": "6s" })),
    ];
    let (first, again, shifted) = keyed_twice(sd, &dir, "nested-retry", &lines);
    assert_eq!(
        first["resolved"][0]["resolved"]["split"]["item"],
        t.id("c1"),
        "{first}"
    );
    assert_eq!(
        first["resolved"][1]["resolved"]["splits"][0]["item"],
        t.id("c2"),
        "{first}"
    );
    for doc in [&again, &shifted] {
        for i in 0..2 {
            let (a, b) = (
                &doc["resolved"][i]["resolved"],
                &first["resolved"][i]["resolved"],
            );
            assert_eq!(a["split"], b["split"], "line {}: {doc}", i + 1);
            assert_eq!(a["splits"], b["splits"], "line {}: {doc}", i + 1);
        }
        let insert = &doc["resolved"][0]["resolved"];
        assert_eq!(insert["at"], "1", "{doc}");
        assert_eq!(insert["duration"], "1", "{doc}");
    }
}

/// A retry that cannot plan an insert any more (its anchor `after:c1` is gone: a later line
/// deleted it) still echoes that insert from its committed op, and the next insert its own.
#[test]
fn batch_retry_insert_whose_anchor_was_deleted() {
    let Some(server) = Server::start("batch_retry_insert_whose_anchor_was_deleted") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let lines = [
        tline(
            &t,
            "clip.insert",
            json!({ "track": "t1", "at": "after:c1", "asset": "a2", "dur": "1s", "noAudio": true }),
        ),
        tline(&t, "clip.delete", json!({ "clip": "c1" })),
        tline(
            &t,
            "clip.insert",
            json!({ "track": "t1", "at": "end", "asset": "a2", "in": "2s", "dur": "2s", "noAudio": true }),
        ),
    ];
    let (first, again, shifted) = keyed_twice(sd, &dir, "anchor-retry", &lines);
    assert_eq!(first["resolved"][0]["resolved"]["at"], "4", "{first}");
    assert_eq!(first["resolved"][2]["resolved"]["in"], "2", "{first}");
    for doc in [&again, &shifted] {
        for i in 0..3 {
            let (a, b) = (
                &doc["resolved"][i]["resolved"],
                &first["resolved"][i]["resolved"],
            );
            assert_eq!(a, b, "line {}: {doc}", i + 1);
        }
    }
}

/// A retry's re-plan that fails with a state-dependent `USAGE` (an A/V insert's automatic
/// audio once a later line removed the audio track) is still answered from the commit.
#[test]
fn batch_retry_answers_commit_despite_usage() {
    let Some(server) = Server::start("batch_retry_answers_commit_despite_usage") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let lines = [
        tline(
            &t,
            "clip.insert",
            json!({ "track": "t1", "at": "end", "asset": "a1", "dur": "1s" }),
        ),
        tline(
            &t,
            "track.remove",
            json!({ "track": "t2", "withItems": true }),
        ),
    ];
    let (first, again, shifted) = keyed_twice(sd, &dir, "usage-retry", &lines);
    let audio = &first["resolved"][0]["resolved"]["audio"];
    assert_eq!(audio["track"], "t2", "{first}");
    for doc in [&again, &shifted] {
        let insert = &doc["resolved"][0]["resolved"];
        for k in ["at", "duration", "in", "out", "mode", "track", "asset"] {
            assert_eq!(insert[k], first["resolved"][0]["resolved"][k], "{k}: {doc}");
        }
        assert_eq!(insert["audio"]["track"], "t2", "{doc}");
    }
}

/// A line that is not provably the owner of a committed op echoes `null` for what the op
/// would tell: two `transition.set` lines, the first updating a transition (no new id), the
/// second adding one: the commit's one new transition may be either line's once blank lines
/// may have moved, so neither line names it.
#[test]
fn batch_retry_ambiguous_op_is_null() {
    let Some(server) = Server::start("batch_retry_ambiguous_op_is_null") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    for _ in 0..2 {
        ok(fin(
            sd,
            &dir,
            &[
                "clip",
                "insert",
                "--track",
                "t1",
                "--at",
                "end",
                "--asset",
                &t.id("a2"),
                "--in",
                "4s",
                "--dur",
                "2s",
            ],
        ));
    }
    ok(fin(
        sd,
        &dir,
        &[
            "transition",
            "set",
            "--between",
            &t.id("c2"),
            &t.id("c3"),
            "--dur",
            "0.5s",
        ],
    ));
    let lines = [
        tline(
            &t,
            "transition.set",
            json!({ "between": ["c2", "c3"], "dur": "1s" }),
        ),
        tline(
            &t,
            "transition.set",
            json!({ "between": ["c3", "c4"], "dur": "1s" }),
        ),
    ];
    let (first, again, shifted) = keyed_twice(sd, &dir, "ambiguous-retry", &lines);
    assert_eq!(
        first["resolved"][0]["resolved"]["transitions"][0]["updated"], true,
        "{first}"
    );
    assert!(
        first["resolved"][1]["resolved"]["transitions"][0]["id"].is_string(),
        "{first}"
    );
    for doc in [&again, &shifted] {
        for i in 0..2 {
            let t = &doc["resolved"][i]["resolved"]["transitions"];
            assert!(t.is_null(), "line {}: {doc}", i + 1);
        }
    }
}

/// Two `transition.set` lines that each add a transition: each echoes its own on a retry.
#[test]
fn batch_retry_two_transition_sets() {
    let Some(server) = Server::start("batch_retry_two_transition_sets") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    for _ in 0..2 {
        ok(fin(
            sd,
            &dir,
            &[
                "clip",
                "insert",
                "--track",
                "t1",
                "--at",
                "end",
                "--asset",
                &t.id("a2"),
                "--in",
                "4s",
                "--dur",
                "2s",
            ],
        ));
    }
    let lines = [
        tline(
            &t,
            "transition.set",
            json!({ "between": ["c2", "c3"], "dur": "1s" }),
        ),
        tline(
            &t,
            "transition.set",
            json!({ "between": ["c3", "c4"], "dur": "1s" }),
        ),
    ];
    let (first, again, shifted) = keyed_twice(sd, &dir, "transitions-retry", &lines);
    for doc in [&again, &shifted] {
        for i in 0..2 {
            let (a, b) = (
                &doc["resolved"][i]["resolved"],
                &first["resolved"][i]["resolved"],
            );
            assert_eq!(a["transitions"], b["transitions"], "line {}: {doc}", i + 1);
        }
    }
}

/// Two `caption.import` lines: each echoes where its own captions start on a retry.
#[test]
fn batch_retry_two_caption_imports() {
    let fonts = FontServer::start();
    let bytes = fin_testfonts::test_sans();
    let url = fonts.serve("sans.ttf", &bytes);
    let catalog = fontserver::catalog_json(
        "2026.11.1",
        &[CatalogFile {
            id: "sans",
            family: "Test Sans",
            weight: 400,
            bytes: &bytes,
            url,
        }],
        &["sans"],
    );
    let Some(f) = fontserver::start("batch_retry_two_caption_imports", &catalog) else {
        return;
    };
    let (dir, t) = project(&f.server);
    let sd = &f.server.sd;
    let words = json!([{ "text": "Hello", "start": 0, "end": 0.5 }]);
    std::fs::write(dir.join("w.json"), words.to_string()).unwrap();
    ok(fin(sd, &dir, &["track", "add", "--kind", "caption"]));
    ok(fin(
        sd,
        &dir,
        &[
            "style",
            "add",
            "--name",
            "S",
            "--set",
            "text.family=Test Sans",
            "--set",
            "text.weight=400",
        ],
    ));
    let import = |at: &str| {
        tline(
            &t,
            "caption.import",
            json!({ "track": "t3", "words": "w.json", "style": "st1", "at": at }),
        )
    };
    let lines = [import("1s"), import("6s")];
    let (first, again, shifted) = keyed_twice(sd, &dir, "captions-retry", &lines);
    assert_eq!(first["resolved"][1]["resolved"]["at"], "6", "{first}");
    for doc in [&again, &shifted] {
        for i in 0..2 {
            let (a, b) = (
                &doc["resolved"][i]["resolved"],
                &first["resolved"][i]["resolved"],
            );
            assert_eq!(a["at"], b["at"], "line {}: {doc}", i + 1);
        }
    }
}

/// A keyed retry with a line changed is `IDEM_KEY_REUSED`, also when the changed line would
/// not even plan (a bad `--interp`, `USAGE` at planning): the key is looked up first.
#[test]
fn batch_retry_changed_line_is_reused_before_planning() {
    let Some(server) = Server::start("batch_retry_changed_line_is_reused_before_planning") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let key = |interp: &str| {
        tline(
            &t,
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "at": "1s", "value": 0.5, "interp": interp }),
        )
    };
    let args = ["--idem-key", "changed-retry"];
    let marker = tline(&t, "marker.add", json!({ "at": "1s", "label": "m" }));
    let first = ok(batch_in(
        sd,
        &dir,
        &args,
        None,
        &jsonl(&[marker.clone(), key("hold")]),
    ));
    let r = batch_in(sd, &dir, &args, None, &jsonl(&[marker, key("bogus")]));
    assert_eq!(r.code, 3, "{}", r.stdout);
    assert_eq!(r.json["error"]["code"], "IDEM_KEY_REUSED", "{}", r.stdout);
    assert_eq!(rev(sd, &dir), first["rev"]);
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

/// Plan 7G Task 10: an `asset.update` line commits with the other lines, in the one transaction.
#[test]
fn batch_line_asset_update() {
    let Some(server) = Server::start("batch_line_asset_update") else {
        return;
    };
    let (dir, t) = project(&server);
    let sd = &server.sd;
    let head = rev(sd, &dir).as_u64().unwrap();
    media(&dir.join("v2.mp4"), 12);
    let lines = [
        tline(&t, "marker.add", json!({ "at": "1s", "label": "swap" })),
        tline(
            &t,
            "asset.update",
            json!({ "asset": "a2", "path": "v2.mp4" }),
        ),
        tline(&t, "clip.trim", json!({ "clip": "c2", "end": "+2s" })),
    ];
    let r = ok(batch_in(sd, &dir, &[], None, &jsonl(&lines)));
    assert_eq!(r["rev"], head + 1, "{r}");
    assert_eq!(r["resolved"][1]["cmd"], "asset.update", "{r}");
    let path = dir.join("v2.mp4").display().to_string();
    assert_eq!(r["resolved"][1]["resolved"]["path"], path.as_str(), "{r}");
    let listed = ok(fin(sd, &dir, &["asset", "ls"]));
    let a2 = listed["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == t.id("a2").as_str())
        .cloned()
        .unwrap();
    // Arch D40: `asset ls` lists the location the record holds, below the project folder.
    assert_eq!(a2["path"], "v2.mp4", "{listed}");
}
