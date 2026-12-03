//! Writes carry `seenRev` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 8), against a
//! scripted fake server that announces `tx.seenRev`, and one that does not.
//!
//! A person's `tx.commit` carries `tx.seenRev` and `seenGeneration`: its file cursor
//! `seen[projectId][branchId] = {rev, generation}`, else its own base at the snapshot's
//! generation (a blind first write); `--seen-rev` overrides the cursor for one command. The
//! answer's `seenThrough` moves the cursor by the ack rule. An agent sends none (the server
//! stamps it). A refusal names who changed what; one only the caller's own records caused
//! (`MOVED_SINCE_SEEN`) is planned again once. The loop against a real server is
//! `cli_seen_live.rs`.

use crate::support;

use std::io::Write;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, empty_snapshot};

const FEATURE: &str = "tx.seenRev";
const PLUGIN_GENERATION: &str = "plugin.command.seenGeneration";
const DRY_RUN: &str = "tx.commit.dryRun";
const PROJECT: &str = "01fakeproject0000000000000";
const HEAD: u64 = 7;
const PLUGIN: &str = "plugin:@acme/tools/edit";
const LOOK: &str = "plugin:@acme/tools/look";

fn generation(incarnation: &str) -> Value {
    json!({ "incarnation": incarnation, "n": 0 })
}

/// How the fake answers the `n`th `tx.commit` (from 0), given its payload.
type Commit = dyn Fn(usize, &Value) -> Reply + Send + Sync;

/// A real commit's answer: the tx at `HEAD + 1` on branch id `main`, with `seenThrough` when
/// the tx carried a `seenRev`.
fn committed(p: &Value) -> Reply {
    if p["dryRun"] == true {
        return Reply::Ok(json!({ "rev": HEAD + 1, "tx": p["tx"], "bindings": {},
            "diff": { "changes": [], "shifts": [] } }));
    }
    let mut tx = p["tx"].clone();
    tx["branch"] = json!("main");
    let mut answer = json!({ "rev": HEAD + 1, "tx": tx, "bindings": {},
        "diff": { "changes": [], "shifts": [] } });
    if tx.get("seenRev").is_some() {
        answer["seenThrough"] = json!(HEAD + 1);
    }
    Reply::Ok(answer)
}

/// `CONFLICT` as the store refuses a write judged from its `seenRev`, naming a record at rev 6
/// (the head is 7).
fn refused(reason: &str, author: &str) -> Reply {
    refused_at(reason, author, 6)
}

/// [`refused`] naming the record at `rev`.
fn refused_at(reason: &str, author: &str, rev: u64) -> Reply {
    let since = json!({ "rev": rev, "author": author,
        "changes": [{ "kind": "marker", "id": "mk1", "change": "updated", "op": 0 }], "shifts": [] });
    let conflict = json!({ "txId": "01me", "opIndex": 0, "reason": reason, "againstTx": "01tx6",
        "fix": "core", "details": { "since": since } });
    Reply::fail(
        "CONFLICT",
        json!({ "reason": reason, "opIndex": 0, "againstTx": "01tx6", "txId": "01me",
            "conflicts": [conflict],
            "seen": { "seenRev": 3, "baseRev": HEAD, "head": HEAD, "branch": "main" } }),
    )
}

struct Fake {
    fake: Scripted,
    snapshot_generation: &'static str,
}

impl Fake {
    fn start(
        features: &[&str],
        commit: impl Fn(usize, &Value) -> Reply + Send + Sync + 'static,
    ) -> Fake {
        Fake::at(features, "g1", commit)
    }

    /// A fake whose snapshots are of generation `now`.
    fn at(
        features: &[&str],
        now: &'static str,
        commit: impl Fn(usize, &Value) -> Reply + Send + Sync + 'static,
    ) -> Fake {
        let commit: Arc<Commit> = Arc::new(commit);
        let commits = Arc::new(AtomicUsize::new(0));
        let fake = Scripted::start_with(features, move |tag, p| {
            let mut snapshot = empty_snapshot();
            snapshot["rev"] = json!(HEAD);
            snapshot["generation"] = generation(now);
            match tag {
                "project.open" => Reply::Ok(json!({ "projectId": PROJECT })),
                "snapshot.get" => Reply::Ok(snapshot),
                "tx.get" => Reply::Ok(json!({ "kind": "unseen" })),
                "tx.commit" => commit(commits.fetch_add(1, Ordering::Relaxed), p),
                "auth.whoami" => {
                    Reply::Ok(json!({ "principal": { "kind": "local", "id": "local" } }))
                }
                "branch.list" => Reply::Ok(json!({ "branches": [
                    { "id": "main", "name": "main", "display": "main", "state": "active", "head": HEAD },
                ] })),
                "fonts.plan" => Reply::Ok(json!({ "ops": [], "notes": [] })),
                "agent.self" => Reply::Ok(json!({ "projectId": PROJECT, "defaultBranch": "main" })),
                "plugin.commands" => Reply::Ok(json!({ "digest": "d1", "commands": [{
                    "name": PLUGIN, "plugin": "@acme/tools@1.0.0", "command": "edit", "title": "t",
                    "args": { "type": "object", "properties": { "op": { "type": "string" } },
                        "additionalProperties": false },
                    "writes": true, "timeoutS": 10 }, {
                    "name": LOOK, "plugin": "@acme/tools@1.0.0", "command": "look", "title": "t",
                    "args": { "type": "object", "properties": { "op": { "type": "string" } },
                        "additionalProperties": false },
                    "writes": false, "timeoutS": 10 }] })),
                "plugin.command.run" if p["name"] == LOOK => {
                    Reply::Ok(json!({ "outcome": "data", "data": {} }))
                }
                "plugin.command.run" => {
                    Reply::Ok(json!({ "outcome": "accepted", "txId": "01p", "rev": HEAD + 1 }))
                }
                // A `RebuildReport` as fin-store makes it (its typed output checks it, #740).
                "project.rebuild" => Reply::Ok(json!({
                    "reason": "manual", "problem": null, "recordsTotal": 0, "salvaged": 0,
                    "missingFromFolder": 0, "rebuiltThrough": 0, "salvageComplete": true,
                    "salvageErrors": [], "seededFromSnapshot": null, "corruptCopy": null,
                    "salvagedCopies": [], "keptForRecovery": [], "genesisMismatch": false,
                    "importError": null, "verify": { "ok": true, "checks": [] },
                })),
                _ => Reply::fail("NOT_FOUND", json!({ "unexpected": tag })),
            }
        });
        Fake {
            fake,
            snapshot_generation: now,
        }
    }

    fn person() -> Fake {
        Fake::start(&[FEATURE], |_, p| committed(p))
    }

    fn sent(&self, tag: &str) -> Vec<Value> {
        self.fake
            .requests()
            .into_iter()
            .filter(|f| f["tag"] == tag)
            .map(|f| f["payload"].clone())
            .collect()
    }

    fn cursor(&self) -> Value {
        std::fs::read_to_string(self.fake.sd.join("fin-config.json"))
            .map(|t| serde_json::from_str::<Value>(&t).unwrap())
            .unwrap_or(json!({}))["seen"][PROJECT]["main"]
            .clone()
    }

    fn set_cursor(&self, rev: u64, incarnation: &str) {
        let cursor = json!({ "rev": rev, "generation": generation(incarnation) });
        let doc = json!({ "seen": { PROJECT: { "main": cursor } } });
        std::fs::create_dir_all(&self.fake.sd).unwrap();
        std::fs::write(self.fake.sd.join("fin-config.json"), doc.to_string()).unwrap();
    }

    fn run(&self, args: &[&str]) -> support::Run {
        self.run_with(args, &[], None)
    }

    fn run_with(&self, args: &[&str], env: &[(&str, &str)], stdin: Option<&str>) -> support::Run {
        let mut cmd = self.fake.cmd(args);
        cmd.env_remove("FIN_AUTHOR")
            .env("FIN_CACHE_DIR", self.fake.sd.join("cache"));
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = match stdin {
            None => cmd.output().unwrap(),
            Some(text) => {
                let mut child = cmd.stdin(Stdio::piped()).spawn().unwrap();
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(text.as_bytes())
                    .unwrap();
                child.wait_with_output().unwrap()
            }
        };
        support::finish(args, out)
    }
}

const ADD: &[&str] = &["marker", "add", "--at", "1", "--label", "x"];

#[test]
fn person_write_sends_the_file_cursor_with_its_generation() {
    // The cursor was read at g0 (a rewind since): it is sent at g0, for the store to check.
    let fake = Fake::person();
    fake.set_cursor(3, "g0");
    let doc = support::ok(fake.run(ADD));
    assert_eq!(doc["rev"], HEAD + 1, "{doc}");
    let commits = fake.sent("tx.commit");
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0]["tx"]["seenRev"], 3, "{}", commits[0]);
    assert_eq!(commits[0]["seenGeneration"], generation("g0"));
    assert_eq!(
        commits[0]["generation"],
        generation(fake.snapshot_generation)
    );
    // `seenThrough` moves it by the ack rule, at its own generation.
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD + 1, "generation": generation("g0") })
    );
}

#[test]
fn first_write_sends_its_base_and_seeds_after_success() {
    let fake = Fake::person();
    support::ok(fake.run(ADD));
    let commit = &fake.sent("tx.commit")[0];
    assert_eq!(commit["tx"]["seenRev"], commit["tx"]["baseRev"], "{commit}");
    assert_eq!(commit["tx"]["seenRev"], HEAD);
    assert_eq!(commit["seenGeneration"], generation("g1"));
    assert!(fake.sent("branch.seen").is_empty(), "a write is not a read");
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD + 1, "generation": generation("g1") })
    );
}

#[test]
fn dry_run_and_refusal_seed_nothing() {
    let fake = Fake::start(&[FEATURE, DRY_RUN], |_, p| committed(p));
    let dry = support::ok(fake.run(&[ADD, &["--dry-run"]].concat()));
    assert_eq!(dry["dryRun"], true, "{dry}");
    let plan = &fake.sent("tx.commit")[0];
    assert_eq!(plan["dryRun"], true);
    assert_eq!(plan["tx"]["seenRev"], HEAD, "a plan is judged too: {plan}");
    assert_eq!(plan["seenGeneration"], generation("g1"));
    assert_eq!(fake.cursor(), Value::Null);

    let fake = Fake::start(&[FEATURE], |_, _| {
        refused("CHANGED_SINCE_SEEN", "agent:editor:s2")
    });
    assert_eq!(fake.run(ADD).code, 4);
    assert_eq!(fake.cursor(), Value::Null);
    // An answer without `seenThrough` moves nothing either.
    let fake = Fake::start(&[FEATURE], |_, p| {
        let Reply::Ok(mut a) = committed(p) else {
            unreachable!()
        };
        a.as_object_mut().unwrap().remove("seenThrough");
        Reply::Ok(a)
    });
    fake.set_cursor(3, "g1");
    support::ok(fake.run(ADD));
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 3, "generation": generation("g1") })
    );
}

#[test]
fn older_server_gets_no_seen_fields() {
    let fake = Fake::start(&[], |_, p| committed(p));
    fake.set_cursor(3, "g1");
    support::ok(fake.run(ADD));
    let commit = &fake.sent("tx.commit")[0];
    assert!(commit["tx"].get("seenRev").is_none(), "{commit}");
    assert!(commit.get("seenGeneration").is_none(), "{commit}");
    support::ok(fake.run(&["@acme/tools", "edit", "--op", "x"]));
    let run = &fake.sent("plugin.command.run")[0];
    assert!(run.get("seenRev").is_none(), "{run}");
    assert!(run.get("seenGeneration").is_none(), "{run}");
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 3, "generation": generation("g1") })
    );
    // An explicit `--seen-rev` such a server would drop unjudged is refused, nothing sent.
    let flagged = fake.run(&[ADD, &["--seen-rev", "2"]].concat());
    assert_eq!(flagged.code, 2, "{}", flagged.stdout);
    assert_eq!(flagged.json["error"]["details"]["flag"], "seen-rev");
    assert_eq!(fake.sent("tx.commit").len(), 1);
}

/// An agent credential the scripted fake's key proves (its `local.key`).
fn agent_credential(fake: &Scripted) -> std::path::PathBuf {
    let file = fake.sd.join("agent.json");
    let cred = json!({ "v": 1, "kind": "agent", "id": "01agent000000000000000000a",
        "key": support::auth::FAKE_SERVER_KEY, "env": "01fakeenv00000000000000000" });
    support::auth::write_private(&file, &cred.to_string());
    file
}

#[test]
fn agent_write_sends_none() {
    let fake = Fake::person();
    let cred = agent_credential(&fake.fake);
    let cred = cred.to_str().unwrap();
    let run = fake.run_with(ADD, &[("FIN_CREDENTIAL", cred)], None);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let commit = &fake.sent("tx.commit")[0];
    assert!(commit["tx"].get("seenRev").is_none(), "{commit}");
    assert!(commit.get("seenGeneration").is_none(), "{commit}");
    // Nor `--seen-rev`: the server stamps an agent's.
    let run = fake.run_with(
        &[ADD, &["--seen-rev", "2"]].concat(),
        &[("FIN_CREDENTIAL", cred)],
        None,
    );
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert!(fake.sent("tx.commit")[1]["tx"].get("seenRev").is_none());
    assert!(!fake.fake.sd.join("fin-config.json").exists());
}

#[test]
fn seen_rev_flag_overrides_the_cursor_for_one_command() {
    let fake = Fake::person();
    fake.set_cursor(3, "g0");
    support::ok(fake.run(&[
        "--seen-rev",
        "5",
        "marker",
        "add",
        "--at",
        "1",
        "--label",
        "x",
    ]));
    let commit = &fake.sent("tx.commit")[0];
    assert_eq!(commit["tx"]["seenRev"], 5, "{commit}");
    // Checked against the snapshot's generation, not the cursor's.
    assert_eq!(commit["seenGeneration"], generation("g1"));
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 3, "generation": generation("g0") })
    );
    // A command that sends no `tx.commit` refuses it, as a batch line does.
    let view = fake.run(&["view", "--seen-rev", "5"]);
    assert_eq!(view.code, 2, "{}", view.stdout);
    assert_eq!(view.json["error"]["details"]["flag"], "seen-rev");
    let line = r#"{"cmd":"marker.add","args":{"at":"1","label":"x","seenRev":5}}"#;
    let batch = fake.run_with(&["batch"], &[], Some(line));
    assert_eq!(batch.code, 2, "{}", batch.stdout);
    assert_eq!(batch.json["error"]["details"]["field"], "seenRev");
}

#[test]
fn refusal_names_author_and_change() {
    let fake = Fake::start(&[FEATURE], |_, _| {
        refused("CHANGED_SINCE_SEEN", "agent:editor:s2")
    });
    let run = fake.run(ADD);
    assert_eq!(run.code, 4, "{}", run.stdout);
    let e = &run.json["error"];
    assert_eq!(e["code"], "CONFLICT");
    assert_eq!(e["details"]["reason"], "CHANGED_SINCE_SEEN");
    let fix = e["fix"].as_str().unwrap();
    assert!(fix.starts_with("agent:editor:s2 changed it"), "{fix}");
    assert!(fix.contains("fin view"), "{fix}");
    assert_eq!(
        e["details"]["lines"],
        json!(["op 0: rev 6 by agent:editor:s2 (fin log 01tx6): updated marker mk1"])
    );
    // No retry: the author has to look.
    assert_eq!(fake.sent("tx.commit").len(), 1);
}

#[test]
fn own_author_remap_is_replanned_once() {
    // Refused once by the person's own record: planned again at the head, without a read.
    let fake = Fake::start(&[FEATURE], |n, p| match n {
        0 => refused_at("MOVED_SINCE_SEEN", "fin", HEAD),
        _ => committed(p),
    });
    support::ok(fake.run(ADD));
    assert_eq!(fake.sent("tx.commit").len(), 2);
    assert_eq!(
        fake.sent("snapshot.get").len(),
        2,
        "planned again from a new snapshot"
    );
    assert!(fake.sent("branch.seen").is_empty());
    // `$FIN_AUTHOR` is the person's own author.
    let fake = Fake::start(&[FEATURE], |n, p| match n {
        0 => refused_at("MOVED_SINCE_SEEN", "me", HEAD),
        _ => committed(p),
    });
    let run = fake.run_with(ADD, &[("FIN_AUTHOR", "me")], None);
    assert_eq!(run.code, 0, "{}", run.stdout);
    // Once only: a second refusal is the answer.
    let fake = Fake::start(&[FEATURE], |_, _| {
        refused_at("MOVED_SINCE_SEEN", "fin", HEAD)
    });
    assert_eq!(fake.run(ADD).code, 4);
    assert_eq!(fake.sent("tx.commit").len(), 2);
    // One's own record that is not the head's: another author's may follow it, shown.
    let fake = Fake::start(&[FEATURE], |_, _| refused("MOVED_SINCE_SEEN", "fin"));
    assert_eq!(fake.run(ADD).code, 4);
    assert_eq!(fake.sent("tx.commit").len(), 1);
    // Another author's: shown, not retried.
    let fake = Fake::start(&[FEATURE], |_, _| {
        refused("MOVED_SINCE_SEEN", "agent:editor:s2")
    });
    let run = fake.run(ADD);
    assert_eq!(run.code, 4);
    assert!(
        run.json["error"]["fix"]
            .as_str()
            .unwrap()
            .contains("agent:editor:s2 moved")
    );
    assert_eq!(fake.sent("tx.commit").len(), 1);
}

#[test]
fn apply_and_batch_send_one_seen_rev() {
    let fake = Fake::person();
    fake.set_cursor(4, "g1");
    let spec = json!({ "version": 1, "edits": [
        { "cmd": "marker.add", "args": { "at": "1", "label": "a" } },
        { "cmd": "marker.add", "args": { "at": "2", "label": "b" } },
    ] });
    let file = fake.fake.project.join("spec.json");
    std::fs::write(&file, spec.to_string()).unwrap();
    support::ok(fake.run(&["apply", file.to_str().unwrap()]));
    let lines = "{\"cmd\":\"marker.add\",\"args\":{\"at\":\"3\",\"label\":\"c\"}}\n\
                 {\"cmd\":\"marker.add\",\"args\":{\"at\":\"4\",\"label\":\"d\"}}\n";
    let batch = fake.run_with(&["batch"], &[], Some(lines));
    assert_eq!(batch.code, 0, "{}", batch.stdout);
    let commits = fake.sent("tx.commit");
    assert_eq!(commits.len(), 2);
    for c in &commits {
        assert_eq!(c["tx"]["ops"].as_array().unwrap().len(), 2, "{c}");
        assert!(c["tx"]["seenRev"].is_u64(), "{c}");
        assert_eq!(c["seenGeneration"], generation("g1"));
    }
    // The apply's commit moved the cursor (seenThrough), which the batch then sent.
    assert_eq!(commits[0]["tx"]["seenRev"], 4);
    assert_eq!(commits[1]["tx"]["seenRev"], HEAD + 1);
}

/// The `seenRev` and `seenGeneration` of a person's `fin @acme/tools edit` against `fake`.
fn plugin_seen(fake: &Fake) -> (Value, Option<Value>) {
    fake.fake.clear();
    support::ok(fake.run(&["@acme/tools", "edit", "--op", "x"]));
    let run = fake.sent("plugin.command.run")[0].clone();
    (run["seenRev"].clone(), run.get("seenGeneration").cloned())
}

#[test]
fn person_plugin_run_sends_the_file_cursor_at_its_generation() {
    // #690: against a server that announces `plugin.command.seenGeneration`, the cursor goes
    // with the generation it was read at, as a `tx.commit`'s does.
    let fake = Fake::start(&[FEATURE, PLUGIN_GENERATION], |_, p| committed(p));
    // No cursor: the snapshot's rev at its generation, a blind write.
    assert_eq!(plugin_seen(&fake), (json!(HEAD), Some(generation("g1"))));
    fake.set_cursor(3, "g1");
    assert_eq!(plugin_seen(&fake), (json!(3), Some(generation("g1"))));
    // One read before a rewind is sent at its own generation, for the store to judge.
    fake.set_cursor(3, "g0");
    assert_eq!(plugin_seen(&fake), (json!(3), Some(generation("g0"))));
    // The run's answer moves no cursor.
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 3, "generation": generation("g0") })
    );
    // An agent sends neither: the server stamps its own.
    let cred = agent_credential(&fake.fake);
    fake.fake.clear();
    let run = fake.run_with(
        &["@acme/tools", "edit", "--op", "x"],
        &[("FIN_CREDENTIAL", cred.to_str().unwrap())],
        None,
    );
    assert_eq!(run.code, 0, "{}", run.stdout);
    let sent = &fake.sent("plugin.command.run")[0];
    assert!(sent.get("seenRev").is_none(), "{sent}");
    assert!(sent.get("seenGeneration").is_none(), "{sent}");
}

#[test]
fn person_plugin_run_reads_the_cursor_generation_as_the_store_does() {
    let fake = Fake::start(&[FEATURE, PLUGIN_GENERATION], |_, p| committed(p));
    let cursor = |generation: Value| {
        let doc =
            json!({ "seen": { PROJECT: { "main": { "rev": 3, "generation": generation } } } });
        std::fs::create_dir_all(&fake.fake.sd).unwrap();
        std::fs::write(fake.fake.sd.join("fin-config.json"), doc.to_string()).unwrap();
    };
    // A key fin-store's `Generation` does not know is left out, as the server's schema does.
    cursor(json!({ "incarnation": "g0", "n": 0, "later": true }));
    assert_eq!(plugin_seen(&fake), (json!(3), Some(generation("g0"))));
    // One that names no generation is refused before anything is sent (never a blind run),
    // with the reads that replace the cursor.
    cursor(json!({ "n": 0 }));
    fake.fake.clear();
    let run = fake.run(&["@acme/tools", "edit", "--op", "x"]);
    assert_ne!(run.code, 0, "{}", run.stdout);
    assert!(fake.sent("plugin.command.run").is_empty());
    let e = &run.json["error"];
    assert_eq!(e["details"]["branch"], "main", "{e}");
    let fix = e["fix"].as_str().unwrap_or_default();
    assert_eq!(
        fix,
        "run fin view or fin status to read the branch again (it replaces the cursor), then run \
         the command again",
        "{e}"
    );
}

#[test]
fn person_plugin_run_without_plugin_seen_generation_keeps_the_old_rule() {
    // A server without `plugin.command.seenGeneration` gets no `seenGeneration` field.
    let fake = Fake::person();
    // No cursor: the head fin sees, a blind write.
    assert_eq!(plugin_seen(&fake), (json!(HEAD), None));
    // A cursor read at the branch's generation now.
    fake.set_cursor(3, "g1");
    assert_eq!(plugin_seen(&fake), (json!(3), None));
    // One of a rewound history the payload cannot name: blind again.
    fake.set_cursor(3, "g0");
    assert_eq!(plugin_seen(&fake), (json!(HEAD), None));
    // The run's answer moves no cursor.
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 3, "generation": generation("g0") })
    );
}

#[test]
fn plugin_refusal_names_author_and_change() {
    // The run's conflict carries the store's details.
    let fake = Scripted::start_with(&[FEATURE], |tag, _| match tag {
        "plugin.command.run" => Reply::Ok(json!({ "outcome": "conflict", "rev": HEAD, "ops": [],
            "details": { "reason": "CHANGED_SINCE_SEEN", "conflicts": [{ "txId": "01me",
                "opIndex": 0, "reason": "CHANGED_SINCE_SEEN", "againstTx": "01tx6", "fix": "core",
                "details": { "since": { "rev": 6, "author": "agent:editor:s2",
                    "changes": [], "shifts": [] } } }] } })),
        "plugin.commands" => Reply::Ok(json!({ "digest": "d1", "commands": [{
            "name": PLUGIN, "plugin": "@acme/tools@1.0.0", "command": "edit", "title": "t",
            "args": { "type": "object", "properties": { "op": { "type": "string" } },
                "additionalProperties": false },
            "writes": true, "timeoutS": 10 }] })),
        "branch.list" => Reply::Ok(json!({ "branches": [
            { "id": "main", "name": "main", "display": "main", "state": "active", "head": HEAD },
        ] })),
        "project.open" => Reply::Ok(json!({ "projectId": PROJECT })),
        "snapshot.get" => Reply::Ok(empty_snapshot()),
        _ => Reply::fail("NOT_FOUND", json!({ "unexpected": tag })),
    });
    let mut cmd = fake.cmd(&["@acme/tools", "edit", "--op", "x"]);
    cmd.env("FIN_CACHE_DIR", fake.sd.join("cache"));
    let run = support::finish(&["plugin"], cmd.output().unwrap());
    assert_eq!(run.code, 4, "{}", run.stdout);
    let e = &run.json["error"];
    assert_eq!(e["details"]["name"], PLUGIN);
    let fix = e["fix"].as_str().unwrap();
    assert!(fix.starts_with("agent:editor:s2 changed it"), "{e}");
    assert!(fix.contains("run the command again"), "{e}");
    assert_eq!(
        e["details"]["lines"],
        json!(["op 0: rev 6 by agent:editor:s2 (fin log 01tx6): committed"])
    );
}

#[test]
fn a_cursor_older_than_a_rebuild_or_rewind_says_which_read_moves_it() {
    let fake = Fake::start(&[FEATURE], |_, _| {
        Reply::fail(
            "HISTORY_REWOUND",
            json!({ "reason": "REBUILT", "seenRev": 3, "baseRev": HEAD, "branch": "main" }),
        )
    });
    fake.set_cursor(3, "g0");
    let run = fake.run(ADD);
    assert_eq!(
        run.json["error"]["code"], "HISTORY_REWOUND",
        "{}",
        run.stdout
    );
    let fix = run.json["error"]["fix"].as_str().unwrap();
    assert!(
        fix.starts_with(
            "your last read of the branch (rev 3) was before it was rebuilt or rewound"
        ),
        "{fix}"
    );
    assert!(
        fix.contains("fin view") && fix.contains("fin status"),
        "{fix}"
    );
    // The base's own rewind (no `seenRev`) keeps the store's fix.
    let fake = Fake::start(&[FEATURE], |_, _| {
        Reply::fail(
            "HISTORY_REWOUND",
            json!({ "reason": "REBUILT", "baseRev": HEAD }),
        )
    });
    let run = fake.run(ADD);
    assert_eq!(run.json["error"]["fix"], "scripted", "{}", run.stdout);
}

#[test]
fn rebuild_keeps_the_persons_cursor() {
    // Never a blind write after a rebuild: other authors' records since the cursor would go
    // unjudged and untold. The store refuses it until a read (`cli_seen_live.rs`).
    let fake = Fake::person();
    fake.set_cursor(3, "g0");
    support::ok(fake.run(&["project", "rebuild"]));
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 3, "generation": generation("g0") })
    );
    support::ok(fake.run(ADD));
    let commit = &fake.sent("tx.commit")[0];
    assert_eq!(commit["tx"]["seenRev"], 3, "{commit}");
    assert_eq!(commit["seenGeneration"], generation("g0"));
}

#[test]
fn seen_rev_offline_is_refused_in_its_own_words() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("snapshot.json");
    std::fs::write(&file, empty_snapshot().to_string()).unwrap();
    let args = [ADD, &["--seen-rev", "2"]].concat();
    let mut cmd = support::fin_cmd(&dir.path().join("no-server"), dir.path(), &args);
    cmd.env("FIN_OFFLINE_SNAPSHOT", &file);
    let run = support::finish(&args, cmd.output().unwrap());
    assert_eq!(run.code, 2, "{}", run.stdout);
    let e = &run.json["error"];
    assert_eq!(
        e["details"],
        json!({ "flag": "seen-rev", "offline": true }),
        "{e}"
    );
    let words = format!("{} {}", e["message"], e["fix"]);
    assert!(words.contains("needs the Finisher server"), "{words}");
    assert!(
        !words.contains("this server") && !words.contains("update"),
        "{words}"
    );
    // Without the flag the offline edit plans as before.
    let plain = support::fin_cmd(&dir.path().join("no-server"), dir.path(), ADD)
        .env("FIN_OFFLINE_SNAPSHOT", &file)
        .output()
        .unwrap();
    assert_eq!(support::finish(ADD, plain).code, 0);
}

#[test]
fn plugin_runs_take_no_seen_rev_and_reads_send_none() {
    let fake = Fake::person();
    fake.set_cursor(3, "g1");
    for args in [
        &["@acme/tools", "edit", "--op", "x", "--seen-rev", "2"][..],
        &["@acme/tools", "--seen-rev", "2", "edit", "--op", "x"],
        &["--seen-rev", "2", "@acme/tools", "edit", "--op", "x"],
    ] {
        let run = fake.run(args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.stdout);
        assert_eq!(
            run.json["error"]["details"]["flag"], "--seen-rev",
            "{args:?}"
        );
    }
    assert!(fake.sent("plugin.command.run").is_empty());
    // A read-only command commits nothing: no snapshot is read for it, no `seenRev` sent.
    support::ok(fake.run(&["@acme/tools", "look", "--op", "x"]));
    let run = &fake.sent("plugin.command.run")[0];
    assert!(run.get("seenRev").is_none(), "{run}");
    assert!(fake.sent("snapshot.get").is_empty());
}
