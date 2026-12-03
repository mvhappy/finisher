//! Reads answer their rev and move the read cursor (arch D41, #303; plan
//! `2026-11-23-arch-seen-rev.md` Task 7, parts 7a and 7b). Against a scripted fake server that announces
//! `tx.seenRev` (the real server announces it from #634 on), and one that does not.
//!
//! A read asks `branch.seen {branch, upTo, from?}` (nothing moves), puts `since` into its answer
//! when other authors committed since the reader's cursor, writes its answer, and only then
//! acknowledges: `branch.seen.ack {receipt}` for a principal whose cursor the server keeps
//! (`kept`), the cursor `seen[projectId][branchId] = {rev, generation}` in `fin-config.json` for
//! any other (a person's `fin`).

use crate::support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, empty_snapshot};

const FEATURE: &str = "tx.seenRev";
const PROJECT: &str = "01fakeproject0000000000000";
const HEAD: u64 = 7;

/// Every registry row marked `Mark::Sees`, as it is run here (`src/seen_tests.rs` holds the
/// two lists equal).
const READS: &[(&str, &[&str])] = &[
    ("view", &["view"]),
    ("status", &["status"]),
    ("track.ls", &["track", "ls"]),
    ("asset.ls", &["asset", "ls"]),
    ("bin.ls", &["bin", "ls"]),
    ("effect.ls", &["effect", "ls"]),
    ("mask.ls", &["mask", "ls"]),
    ("style.ls", &["style", "ls"]),
    ("eval.frame", &["eval", "frame", "--at", "0"]),
    ("eval.audio", &["eval", "audio", "--range", "0..1"]),
    ("look", &["look", "--at", "0"]),
    ("listen", &["listen"]),
    ("log", &["log"]),
    ("fonts.ls", &["fonts", "ls", "--pinned"]),
];

fn generation(incarnation: &str) -> Value {
    json!({ "incarnation": incarnation, "n": 0 })
}

/// What the fake answers `branch.seen` with, given its payload.
type Seen = dyn Fn(&Value) -> Reply + Send + Sync;

/// `branch.seen` as a server answers a person (`kept: false`): every record since `from`
/// (`upTo` without one), here none.
fn nothing_since(p: &Value) -> Reply {
    let up_to = p["upTo"].as_u64().unwrap();
    let from = p["from"].as_u64().unwrap_or(up_to).min(up_to);
    Reply::Ok(json!({
        "kept": false, "fromRev": from, "through": up_to, "generation": generation("g1"),
        "others": [], "moreTotal": 0, "receipt": "r-person",
    }))
}

struct Fake {
    fake: Scripted,
    now: Arc<Mutex<Value>>,
    /// The rev `media.look` and `media.listen` say they drew at (the server reads the head
    /// again; default [`HEAD`]).
    drawn: Arc<AtomicU64>,
    /// Answers that replace the usual ones, by tag ([`Fake::answer`]).
    over: Arc<Mutex<BTreeMap<String, Value>>>,
}

/// `media.look`'s answer once the stills are drawn (`LookResult` as the answer names it).
fn look_drawn(rev: u64) -> Value {
    json!({
        "stills": [], "skipped": [], "rev": rev,
        "adapter": {
            "adaptersSeen": 1, "backend": "vulkan", "deviceId": 0, "deviceType": "cpu",
            "name": "llvmpipe", "pick": "software", "pinSource": "none", "pinned": false,
            "software": true, "vendor": 0,
        },
        "stats": { "deviceReused": false, "sourcesOpened": 0, "sourcesReused": 0, "workerJobs": 1 },
    })
}

/// `media.listen`'s job result (`ListenResult`).
fn listen_result(rev: u64) -> Value {
    let mix = json!({ "integrated": -16.0, "range": 0.4, "truePeak": -1.2, "samplePeak": -1.3,
                      "clipped": { "samples": 0 }, "silences": [], "loudest": [] });
    json!({
        "timeline": "tl1", "rev": rev, "from": "0", "to": "1", "mix": mix, "tracks": [],
        "notes": [], "stats": { "sourcesFromCache": 0, "sourcesDecoded": 0 },
    })
}

impl Fake {
    fn start(features: &[&str], seen: impl Fn(&Value) -> Reply + Send + Sync + 'static) -> Fake {
        let now = Arc::new(Mutex::new(generation("g1")));
        let g = now.clone();
        let drawn = Arc::new(AtomicU64::new(HEAD));
        let d = drawn.clone();
        let over: Arc<Mutex<BTreeMap<String, Value>>> = Arc::default();
        let o = over.clone();
        let seen: Arc<Seen> = Arc::new(seen);
        let fake = Scripted::start_with(features, move |tag, p| {
            let mut snapshot = empty_snapshot();
            snapshot["rev"] = json!(HEAD);
            snapshot["generation"] = g.lock().unwrap().clone();
            if let Some(v) = o.lock().unwrap().get(tag) {
                return Reply::Ok(v.clone());
            }
            match tag {
                "project.open" => Reply::Ok(json!({ "projectId": PROJECT })),
                "snapshot.get" => Reply::Ok(snapshot),
                "tx.get" => Reply::Ok(json!({ "kind": "unseen" })),
                "branch.seen" => seen(p),
                "branch.seen.ack" => Reply::Ok(json!({ "moved": true, "rev": HEAD })),
                // As the server answers a person (`whoamiAuthor`: an author only for a credential).
                "auth.whoami" => Reply::Ok(json!({
                    "principal": { "kind": "local", "id": "local" },
                })),
                "branch.list" => Reply::Ok(json!({ "branches": [
                    { "id": "main", "name": "main", "display": "main", "state": "active", "head": HEAD },
                ] })),
                "project.status" => Reply::Ok(json!({
                    "branches": [{ "branch": "main", "head": HEAD }], "lease": null,
                    "readOnly": null, "lastExportMs": null, "fonts": {}, "warnings": [],
                })),
                "fonts.status" => Reply::Ok(json!({ "files": [] })),
                // An agent session's state (its default branch), under an agent credential.
                "agent.self" => Reply::Ok(json!({ "projectId": PROJECT, "defaultBranch": "main" })),
                // The plans as fin-core makes them (their typed outputs check them, #740).
                "eval.frame" => Reply::Ok(json!({
                    "timeline": "tl1", "t": "0", "resolution": { "width": 1920, "height": 1080 },
                    "layers": [],
                })),
                "eval.audio" => {
                    Reply::Ok(json!({ "timeline": "tl1", "from": "0", "to": "1", "items": [] }))
                }
                // A look or a listen reads the head again and answers the rev it drew at.
                "media.look" if p["wait"] == false => {
                    Reply::Ok(json!({ "job": "01look", "rev": d.load(Ordering::SeqCst) }))
                }
                "media.look" => Reply::Ok(look_drawn(d.load(Ordering::SeqCst))),
                "media.listen" => {
                    Reply::Ok(json!({ "job": "01listen", "rev": d.load(Ordering::SeqCst) }))
                }
                "jobs.wait" => Reply::Ok(json!({ "jobs": [{
                    "id": "01listen", "state": "succeeded",
                    "result": listen_result(d.load(Ordering::SeqCst)),
                }] })),
                // The head and its generation, read together (#688).
                "history.log" => Reply::Ok(json!({
                    "head": HEAD, "generation": g.lock().unwrap().clone(), "records": [],
                })),
                _ => Reply::fail("NOT_FOUND", json!({ "unexpected": tag })),
            }
        });
        Fake {
            fake,
            now,
            drawn,
            over,
        }
    }

    /// From now on the fake answers `tag` with `v`.
    fn answer(&self, tag: &str, v: Value) {
        self.over.lock().unwrap().insert(tag.into(), v);
    }

    fn person() -> Fake {
        Fake::start(&[FEATURE], nothing_since)
    }

    fn sent(&self, tag: &str) -> Vec<Value> {
        self.fake
            .requests()
            .into_iter()
            .filter(|f| f["tag"] == tag)
            .map(|f| f["payload"].clone())
            .collect()
    }

    fn config(&self) -> Value {
        std::fs::read_to_string(self.fake.sd.join("fin-config.json"))
            .map(|t| serde_json::from_str(&t).unwrap())
            .unwrap_or(json!({}))
    }

    fn cursor(&self) -> Value {
        self.config()["seen"][PROJECT]["main"].clone()
    }

    fn set_cursor(&self, cursor: Value) {
        let doc = json!({ "seen": { PROJECT: { "main": cursor } } });
        std::fs::create_dir_all(&self.fake.sd).unwrap();
        std::fs::write(self.fake.sd.join("fin-config.json"), doc.to_string()).unwrap();
    }

    fn read(&self, args: &[&str]) -> Value {
        self.read_as(None, args)
    }

    /// A read with `$FIN_AUTHOR` set to `author` (unset: `fin`).
    fn read_as(&self, author: Option<&str>, args: &[&str]) -> Value {
        let mut cmd = self.fake.cmd(args);
        match author {
            Some(a) => cmd.env("FIN_AUTHOR", a),
            None => cmd.env_remove("FIN_AUTHOR"),
        };
        let run = support::finish(args, cmd.output().unwrap());
        assert_eq!(run.code, 0, "{args:?}: {}", run.stdout);
        run.json
    }
}

#[test]
fn every_read_in_sees_answers_rev_and_asks_branch_seen() {
    for (name, args) in READS {
        let fake = Fake::person();
        let doc = fake.read(args);
        assert_eq!(doc["rev"], HEAD, "{name}: {doc}");
        assert!(doc.get("since").is_none(), "{name}: nothing since: {doc}");
        let seen = fake.sent("branch.seen");
        assert_eq!(seen.len(), 1, "{name}: one branch.seen");
        assert_eq!(seen[0]["upTo"], HEAD, "{name}");
        assert_eq!(seen[0]["branch"], "main", "{name}");
        assert_eq!(seen[0]["projectId"], PROJECT, "{name}");
        // A person's cursor is a file: no ack is sent for it.
        assert!(fake.sent("branch.seen.ack").is_empty(), "{name}");
        assert_eq!(
            fake.cursor(),
            json!({ "rev": HEAD, "generation": generation("g1") }),
            "{name}"
        );
    }
}

#[test]
fn an_older_server_is_not_called() {
    let fake = Fake::start(&[], nothing_since);
    for (name, args) in READS {
        let doc = fake.read(args);
        assert_eq!(doc["rev"], HEAD, "{name}: {doc}");
        assert!(doc.get("since").is_none(), "{name}");
    }
    assert!(fake.sent("branch.seen").is_empty());
    assert!(fake.sent("branch.seen.ack").is_empty());
    assert!(fake.config().get("seen").is_none(), "{}", fake.config());
}

#[test]
fn person_cursor_is_written_to_fin_config_and_sent_as_from() {
    let fake = Fake::person();
    fake.read(&["view"]);
    assert!(
        fake.sent("branch.seen")[0].get("from").is_none(),
        "no cursor yet"
    );
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD, "generation": generation("g1") })
    );
    fake.fake.clear();
    fake.read(&["track", "ls"]);
    assert_eq!(fake.sent("branch.seen")[0]["from"], HEAD);
}

#[test]
fn file_cursor_holds_its_generation() {
    let fake = Fake::person();
    *fake.now.lock().unwrap() = generation("g1");
    fake.set_cursor(json!({ "rev": 3, "generation": generation("g1") }));
    fake.read(&["status"]);
    assert_eq!(fake.sent("branch.seen")[0]["from"], 3);
    assert_eq!(fake.cursor()["generation"], generation("g1"));
    assert_eq!(fake.cursor()["rev"], HEAD);
}

#[test]
fn a_rewind_replaces_the_file_cursor() {
    // The cursor was read at g0; the branch is at g1 now: its rev says nothing of this history.
    let fake = Fake::person();
    fake.set_cursor(json!({ "rev": 9, "generation": generation("g0") }));
    fake.read(&["view"]);
    assert!(fake.sent("branch.seen")[0].get("from").is_none());
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD, "generation": generation("g1") })
    );
}

#[test]
fn a_rewind_between_the_snapshot_and_the_answer_moves_nothing() {
    // The snapshot was read at g2; `branch.seen` answers for g1, listing another author's
    // record: not what was shown, so it is neither told nor acknowledged.
    let fake = Fake::start(&[FEATURE], |p| {
        Reply::Ok(json!({
            "kept": false, "fromRev": p["upTo"], "through": p["upTo"], "generation": generation("g1"),
            "others": [notice(6, "agent:editor:s2")], "moreTotal": 0, "receipt": "r1",
        }))
    });
    *fake.now.lock().unwrap() = generation("g2");
    let doc = fake.read(&["view"]);
    assert!(doc.get("since").is_none(), "{doc}");
    assert_eq!(fake.sent("branch.seen").len(), 1);
    assert!(fake.config().get("seen").is_none(), "{}", fake.config());
}

fn notice(rev: u64, author: &str) -> Value {
    json!({ "rev": rev, "author": author, "txId": format!("01tx{rev}"), "ids": ["c1"], "idsTotal": 1 })
}

#[test]
fn since_lists_another_authors_record_but_not_ones_own() {
    let fake = Fake::start(&[FEATURE], |p| {
        Reply::Ok(json!({
            "kept": false, "fromRev": p["from"], "through": HEAD, "generation": generation("g1"),
            "others": [notice(5, "fin"), notice(6, "agent:editor:s2")], "moreTotal": 0,
            "receipt": "r1",
        }))
    });
    fake.set_cursor(json!({ "rev": 4, "generation": generation("g1") }));
    let doc = fake.read(&["view"]);
    let since = &doc["since"];
    assert_eq!(since["fromRev"], 4, "{doc}");
    assert_eq!(since["throughRev"], HEAD);
    // The person's own record (author `fin`, `$FIN_AUTHOR` unset) is not news to it.
    assert_eq!(since["others"], json!([notice(6, "agent:editor:s2")]));
    assert_eq!(since["othersTotal"], 1);
    let lines = since["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{since}");
    let line = lines[0].as_str().unwrap();
    assert!(
        line.contains("agent:editor:s2") && line.contains("rev 6") && line.contains("c1"),
        "{line}"
    );
    assert_eq!(fake.cursor()["rev"], HEAD);
}

#[test]
fn a_persons_own_records_are_those_of_fin_author() {
    let fake = Fake::start(&[FEATURE], |_| {
        Reply::Ok(json!({
            "kept": false, "fromRev": 4, "through": HEAD, "generation": generation("g1"),
            "others": [notice(5, "fin"), notice(6, "alice")], "moreTotal": 0, "receipt": "r1",
        }))
    });
    fake.set_cursor(json!({ "rev": 4, "generation": generation("g1") }));
    let doc = fake.read_as(Some("alice"), &["view"]);
    assert_eq!(doc["since"]["others"], json!([notice(5, "fin")]), "{doc}");
    // A person's author is `$FIN_AUTHOR`: the server is not asked (it names none for a person).
    assert!(fake.sent("auth.whoami").is_empty());
}

#[test]
fn only_ones_own_records_since_show_nothing() {
    let fake = Fake::start(&[FEATURE], |_| {
        Reply::Ok(json!({
            "kept": false, "fromRev": 4, "through": HEAD, "generation": generation("g1"),
            "others": [notice(5, "fin")], "moreTotal": 0, "receipt": "r1",
        }))
    });
    fake.set_cursor(json!({ "rev": 4, "generation": generation("g1") }));
    let doc = fake.read(&["status"]);
    assert!(doc.get("since").is_none(), "{doc}");
    assert_eq!(fake.cursor()["rev"], HEAD);
}

#[test]
fn truncated_since_stops_the_cursor_at_through() {
    let fake = Fake::start(&[FEATURE], |_| {
        let others: Vec<Value> = (2..=5).map(|r| notice(r, "agent:editor:s2")).collect();
        Reply::Ok(json!({
            "kept": false, "fromRev": 1, "through": 5, "generation": generation("g1"),
            "others": others, "moreTotal": 2, "receipt": "r1",
        }))
    });
    fake.set_cursor(json!({ "rev": 1, "generation": generation("g1") }));
    let doc = fake.read(&["bin", "ls"]);
    let since = &doc["since"];
    assert_eq!(since["throughRev"], 5, "{doc}");
    assert_eq!(since["othersTotal"], 6);
    let last = since["lines"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        last.contains("2 more") && last.contains("fin log") && !last.contains("by others"),
        "{last}"
    );
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 5, "generation": generation("g1") })
    );
}

#[test]
fn a_scan_cut_short_says_so_with_nothing_listed() {
    // #634: one answer reads at most so many revs; `through < upTo` with no notice and `more: 0`.
    let fake = Fake::start(&[FEATURE], |_| {
        Reply::Ok(json!({
            "kept": false, "fromRev": 1, "through": 4, "generation": generation("g1"),
            "others": [], "moreTotal": 0, "receipt": "r1",
        }))
    });
    fake.set_cursor(json!({ "rev": 1, "generation": generation("g1") }));
    let doc = fake.read(&["style", "ls"]);
    let since = &doc["since"];
    assert_eq!(since["throughRev"], 4, "{doc}");
    assert_eq!(since["others"], json!([]));
    assert!(
        since["lines"][0].as_str().unwrap().contains("read again"),
        "{since}"
    );
    assert_eq!(fake.cursor()["rev"], 4);
}

#[test]
fn mark_failure_keeps_the_read() {
    let fake = Fake::start(&[FEATURE], |_| Reply::fail("ENGINE_BUSY", json!({})));
    let doc = fake.read(&["view"]);
    assert_eq!(doc["rev"], HEAD);
    assert!(doc.get("since").is_none());
    assert!(fake.config().get("seen").is_none(), "{}", fake.config());
}

#[test]
fn dry_run_does_not_mark() {
    let fake = Fake::person();
    let doc = fake.read(&["track", "add", "--kind", "video", "--dry-run"]);
    assert!(doc.get("since").is_none(), "{doc}");
    assert!(fake.sent("branch.seen").is_empty());
    assert!(fake.config().get("seen").is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn output_failure_sends_no_ack() {
    // `/dev/full` refuses every write: the answer was never delivered, so the cursor stays.
    let fake = Fake::person();
    fake.set_cursor(json!({ "rev": 2, "generation": generation("g1") }));
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let status = fake.fake.cmd(&["view"]).stdout(full).status().unwrap();
    assert!(status.code().is_some());
    assert_eq!(fake.sent("branch.seen").len(), 1, "the read asked");
    assert_eq!(
        fake.cursor(),
        json!({ "rev": 2, "generation": generation("g1") })
    );
}

#[test]
fn two_reads_in_parallel_leave_a_valid_cursor() {
    // Answers alternate between telling `(from, 5]` and `(from, 7]`: whatever order the acks
    // land in, the cursor ends at 7 and never goes back.
    let calls = Arc::new(AtomicU64::new(0));
    let fake = Arc::new(Fake::start(&[FEATURE], move |p| {
        let n = calls.fetch_add(1, Ordering::Relaxed);
        let from = p["from"].as_u64().unwrap_or(HEAD);
        let through = from.max(if n.is_multiple_of(2) { 5 } else { HEAD });
        Reply::Ok(json!({
            "kept": false, "fromRev": from, "through": through, "generation": generation("g1"),
            "others": [], "moreTotal": 0, "receipt": format!("r{n}"),
        }))
    }));
    fake.set_cursor(json!({ "rev": 3, "generation": generation("g1") }));
    let runs: Vec<_> = (0..6)
        .map(|i| {
            let fake = fake.clone();
            std::thread::spawn(move || {
                let args: &[&str] = if i % 2 == 0 {
                    &["view"]
                } else {
                    &["asset", "ls"]
                };
                fake.read(args)
            })
        })
        .collect();
    for r in runs {
        r.join().unwrap();
    }
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD, "generation": generation("g1") })
    );
}

#[cfg(target_os = "linux")]
#[test]
fn output_failure_under_a_credential_sends_no_ack() {
    let fake = Fake::start(&[FEATURE], |p| {
        Reply::Ok(json!({
            "kept": true, "fromRev": 3, "through": p["upTo"], "generation": generation("g1"),
            "others": [], "moreTotal": 0, "receipt": "r0",
        }))
    });
    let cred = agent_credential(&fake.fake);
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let status = fake
        .fake
        .cmd(&["view"])
        .env("FIN_CREDENTIAL", &cred)
        .stdout(full)
        .status()
        .unwrap();
    assert!(status.code().is_some());
    assert_eq!(fake.sent("branch.seen").len(), 1, "the read asked");
    assert!(
        fake.sent("branch.seen.ack").is_empty(),
        "never shown, never acked"
    );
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
fn agent_credential_acks_the_receipt_and_writes_no_file() {
    let receipts = Arc::new(AtomicU64::new(0));
    let r = receipts.clone();
    let fake = Fake::start(&[FEATURE], move |p| {
        let n = r.fetch_add(1, Ordering::Relaxed);
        Reply::Ok(json!({
            "kept": true, "fromRev": 3, "through": p["upTo"], "generation": generation("g1"),
            "others": [notice(5, "agent:colorist:s3")], "moreTotal": 0, "receipt": format!("r{n}"),
        }))
    });
    let cred = agent_credential(&fake.fake);
    let out = fake
        .fake
        .cmd(&["view"])
        .env("FIN_CREDENTIAL", &cred)
        .output()
        .unwrap();
    let run = support::finish(&["view"], out);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(
        run.json["since"]["others"],
        json!([notice(5, "agent:colorist:s3")])
    );
    let seen = fake.sent("branch.seen");
    assert_eq!(seen.len(), 1);
    // The server keeps an agent's cursor: fin sends none of its own.
    assert!(seen[0].get("from").is_none(), "{}", seen[0]);
    let acks = fake.sent("branch.seen.ack");
    assert_eq!(
        acks,
        [json!({ "projectId": PROJECT, "branch": "main", "receipt": "r0" })]
    );
    assert!(!fake.fake.sd.join("fin-config.json").exists());
}

/// A read run through a live alias records what it saw, as its current name does (arch D54
/// Task 6 step 6.4): `Mark::Sees` belongs to the row, not to the spelling. The `test-hooks`
/// fixture (`FIN_TEST_ALIASES`) gives `track.ls` the live alias `lane.ls`.
#[test]
fn a_read_through_a_live_alias_records_what_it_saw() {
    let fake = Fake::person();
    let args = ["lane", "ls"];
    let mut cmd = fake.fake.cmd(&args);
    cmd.env("FIN_TEST_ALIASES", "1").env_remove("FIN_AUTHOR");
    let run = support::finish(&args, cmd.output().unwrap());
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["rev"], HEAD, "{}", run.json);
    assert_eq!(
        run.json["deprecated"]["use"], "track.ls",
        "the alias says so: {}",
        run.json
    );
    let seen = fake.sent("branch.seen");
    assert_eq!(seen.len(), 1, "one branch.seen");
    assert_eq!(seen[0]["upTo"], HEAD);
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD, "generation": generation("g1") })
    );
}

/// 7b (#688): a look or a listen answers the rev the server drew or measured at (it reads the
/// head again, which may be past the snapshot `fin` resolved the timeline from), and marks that.
#[test]
fn look_and_listen_answer_rev() {
    for args in [
        &["look", "--at", "0"][..],
        &["listen"][..],
        &["listen", "--json"][..],
    ] {
        let fake = Fake::person();
        fake.drawn.store(HEAD + 2, Ordering::SeqCst);
        let doc = fake.read(args);
        assert_eq!(doc["rev"], HEAD + 2, "{args:?}: {doc}");
        assert_eq!(fake.sent("branch.seen")[0]["upTo"], HEAD + 2, "{args:?}");
        assert_eq!(fake.cursor()["rev"], HEAD + 2, "{args:?}");
    }
}

/// A server before #688 names no rev drawn: the answer's `rev` is the head `fin` read before
/// asking (the stills are of it or a later head), so, as for `--no-wait`, no cursor moves.
#[test]
fn a_look_or_listen_naming_no_rev_drawn_marks_nothing() {
    for (args, tag, reply) in [
        (
            &["look", "--at", "0"][..],
            "media.look",
            look_drawn(HEAD + 2),
        ),
        (&["listen"][..], "jobs.wait", listen_result(HEAD + 2)),
    ] {
        let fake = Fake::person();
        let mut reply = reply;
        reply.as_object_mut().unwrap().remove("rev");
        if tag == "jobs.wait" {
            reply =
                json!({ "jobs": [{ "id": "01listen", "state": "succeeded", "result": reply }] });
        }
        fake.answer(tag, reply);
        let doc = fake.read(args);
        assert_eq!(doc["rev"], HEAD, "{args:?}: {doc}");
        assert!(doc.get("since").is_none(), "{args:?}: {doc}");
        assert!(fake.sent("branch.seen").is_empty(), "{args:?}");
        assert!(fake.config().get("seen").is_none(), "{args:?}");
    }
}

/// `--no-wait` shows nothing yet: the answer names the head read as the job was submitted
/// (the job draws the head its run reads, this one or a later one), and no cursor moves (the
/// job's result, read later with `fin wait`, is not a read either). A server before #688
/// names none: then it is the head `fin` read.
#[test]
fn a_queued_look_or_listen_answers_rev_and_marks_nothing() {
    for args in [
        &["look", "--at", "0", "--no-wait"][..],
        &["listen", "--no-wait"][..],
    ] {
        let fake = Fake::person();
        let doc = fake.read(args);
        assert_eq!(doc["kind"], "queued", "{args:?}: {doc}");
        assert_eq!(doc["rev"], HEAD, "{args:?}: {doc}");
        assert!(fake.sent("branch.seen").is_empty(), "{args:?}");
        assert!(fake.config().get("seen").is_none(), "{args:?}");
        let old = Fake::person();
        let tag = if args[0] == "look" {
            "media.look"
        } else {
            "media.listen"
        };
        old.answer(tag, json!({ "job": "01old" }));
        assert_eq!(old.read(args)["rev"], HEAD, "{args:?}");
        assert!(old.sent("branch.seen").is_empty(), "{args:?}");
    }
}

/// A log page answers `rev` (the head it was read at, beside `head`) and marks it at the
/// generation `history.log` read with it; a rewind since then moves nothing.
#[test]
fn a_log_page_marks_the_head_it_was_read_at() {
    let fake = Fake::person();
    let doc = fake.read(&["log", "--limit", "5"]);
    assert_eq!(doc["kind"], "page", "{doc}");
    assert_eq!(
        (doc["rev"].clone(), doc["head"].clone()),
        (json!(HEAD), json!(HEAD))
    );
    assert_eq!(
        fake.cursor(),
        json!({ "rev": HEAD, "generation": generation("g1") })
    );
    // `history.log` read the branch at g2; `branch.seen` answers for g1.
    let fake = Fake::person();
    *fake.now.lock().unwrap() = generation("g2");
    let doc = fake.read(&["log"]);
    assert_eq!(doc["rev"], HEAD);
    assert!(doc.get("since").is_none(), "{doc}");
    assert!(fake.config().get("seen").is_none(), "{}", fake.config());
}

/// A server whose `history.log` answers no generation (before #688): no cursor is written.
#[test]
fn a_log_without_a_generation_marks_nothing() {
    let fake = Fake::start(&[FEATURE], nothing_since);
    fake.answer("history.log", json!({ "head": HEAD, "records": [] }));
    let doc = fake.read(&["log"]);
    assert_eq!(doc["rev"], HEAD, "{doc}");
    assert!(fake.sent("branch.seen").is_empty());
    assert!(fake.config().get("seen").is_none(), "{}", fake.config());
}

/// Not reads of the branch: one record (`log <txId>`) and the font catalog answer no rev and
/// move nothing.
#[test]
fn a_log_record_and_the_font_catalog_mark_nothing() {
    let fake = Fake::person();
    fake.answer(
        "tx.get",
        json!({ "kind": "record", "record": {
        "rev": 3, "tx": { "txId": "01tx3", "author": "fin", "branch": "main", "ops": [] },
        "diff": { "changes": [], "shifts": [] } } }),
    );
    fake.answer(
        "fonts.catalog",
        json!({ "catalogVersion": "1", "entries": [] }),
    );
    for args in [&["log", "01tx3"][..], &["fonts", "ls"][..]] {
        let doc = fake.read(args);
        assert!(doc.get("rev").is_none(), "{args:?}: {doc}");
    }
    assert!(fake.sent("branch.seen").is_empty());
    assert!(fake.config().get("seen").is_none(), "{}", fake.config());
}
