//! `fin transcript` starting an analysis and `fin analysis run` (plan 8C Task 20b) against a
//! scripted fake server: a transcript read that misses asks `analysis.run` for one, then reads
//! the artifact it names through the one reader (`transcripts::fetch`). `--no-wait` prints the
//! run's answer (its job); a waiting read learns the job with one `wait: false` call and asks
//! again for at most fin's wait (`FIN_TEST_WAIT_MS` shortens it here). Models still downloading
//! are `MODELS_FETCHING` (exit 5) for a waiting read, the run's answer for `--no-wait` and
//! `fin analysis run`; the server's refusals come through as it sent them.

use crate::support;

use fin_core::analysis::{Segment, Span, TWord, Transcript, TranscriptModels, WordTiming};
use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, basics, empty_snapshot};
use support::{Run, assert_error, finish};

const WAIT_MS: &str = "1500";
const ART: &str = "ar:transcript:0123456789abcdef";

/// A project with asset `a1` (10 s, fingerprint `fp1`) and its clip `c1` (0–5 s at 0).
fn snapshot() -> Value {
    let mut snap = empty_snapshot();
    snap["project"]["assets"]["a1"] = json!({
        "id": "a1", "kind": "media", "location": { "root": { "kind": "project" }, "path": "a.mp4" },
        "duration": "10", "video": { "width": 1920, "height": 1080, "rate": "30" }, "fingerprint": "fp1",
    });
    snap["project"]["timelines"][0]["tracks"][0]["items"] = json!([
        { "id": "c1", "kind": "clip", "asset": "a1", "start": "0", "sourceIn": "0", "duration": "5" },
    ]);
    snap
}

/// "one two" as the run made it, one `analysis.get` page.
fn page() -> Value {
    let word = |text: &str, start_ms, end_ms| TWord {
        text: text.into(),
        spoken: None,
        start_ms,
        end_ms,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    };
    let t = Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "boundary-start".into(),
        },
        words: vec![word("one", 500, 900), word("two", 1500, 1900)],
        segments: vec![Segment {
            start_ms: 500,
            end_ms: 1900,
            words: [0, 2],
        }],
        silences: Vec::<Span>::new(),
    };
    json!({
        "artifact": ART, "kind": "transcript", "fingerprint": "fp1", "contentBlake3": "c0ffee",
        "bytes": 400, "durationMs": 10_000, "createdAt": 1_764_000_000_000_u64,
        "analyzer": "@finisher/speech:transcribe", "analyzerVersion": "1.0.0+s1", "wordCount": 2,
        "cursor": 0, "nextCursor": null, "firstWord": 0, "firstSegment": 0, "firstSilence": 0,
        "transcript": t,
    })
}

/// `analysis.run`'s answer: `state`, `job`, and the rest of the reply.
fn reply(state: &str, job: Option<&str>) -> Value {
    json!({
        "state": state, "kind": "transcript", "analyzer": "@finisher/speech:transcribe",
        "analyzerVersion": "1.0.0+s1", "fingerprint": "fp1", "cached": false, "job": job,
        "artifact": ART, "asset": "a1",
    })
}

/// The models a run fetches first (Decision 11).
fn fetching() -> Value {
    let mut r = reply("making", None);
    r["models"] = json!([
        { "id": "parakeet-tdt-0.6b", "bytes": 640_000_000, "licence": "CC-BY-4.0",
          "attribution": "NVIDIA" },
        { "id": "wav2vec2-base", "bytes": 377_000_000, "licence": "Apache-2.0" },
    ]);
    r
}

/// A fake whose by-asset read misses until a run has answered `ready`; `run` answers each
/// `analysis.run` (its payload in hand).
fn server(run: impl Fn(&Value) -> Reply + Send + Sync + 'static) -> Scripted {
    let snap = snapshot();
    Scripted::start(move |tag, p| match tag {
        "snapshot.get" => Reply::Ok(snap.clone()),
        "analysis.get" if p["ref"] == ART => Reply::Ok(page()),
        "analysis.get" => Reply::fail(
            "ARTIFACT_NOT_FOUND",
            json!({ "asset": "a1", "kind": "transcript" }),
        ),
        "analysis.run" | "analysis.runLibrary" => run(p),
        t => basics(t).unwrap_or_else(|| Reply::fail("NOT_FOUND", json!({ "unexpected": t }))),
    })
}

fn run(fake: &Scripted, args: &[&str]) -> Run {
    let out = fake
        .cmd(args)
        .env("FIN_TEST_WAIT_MS", WAIT_MS)
        .output()
        .unwrap();
    finish(args, out)
}

/// The `analysis.run` payloads sent.
fn runs(fake: &Scripted) -> Vec<Value> {
    fake.requests()
        .into_iter()
        .filter(|r| r["tag"] == "analysis.run")
        .map(|r| r["payload"].clone())
        .collect()
}

#[test]
fn transcript_starts_analysis_and_no_wait_prints_job() {
    let fake = server(|p| {
        if p["wait"] == false {
            Reply::Ok(reply("making", Some("01job")))
        } else {
            Reply::fail("NOT_FOUND", json!({ "unexpected": "a waiting run" }))
        }
    });
    let r = run(&fake, &["transcript", "show", "c1", "--no-wait"]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert_eq!(r.json["state"], "making", "{}", r.stdout);
    assert_eq!(r.json["job"], "01job");
    assert_eq!(r.json["artifact"], ART);
    let sent = runs(&fake);
    assert_eq!(sent.len(), 1, "{:?}", fake.tags());
    assert_eq!(
        (
            &sent[0]["asset"],
            &sent[0]["kind"],
            &sent[0]["branch"],
            &sent[0]["wait"]
        ),
        (
            &json!("a1"),
            &json!("transcript"),
            &json!("main"),
            &json!(false)
        )
    );
    // `fin analysis run --no-wait` prints the same answer.
    fake.clear();
    let r = run(&fake, &["analysis", "run", "--clip", "c1", "--no-wait"]);
    assert_eq!(
        (r.code, &r.json["job"]),
        (0, &json!("01job")),
        "{}",
        r.stdout
    );
    assert_eq!(runs(&fake)[0]["clip"], "c1");
}

#[test]
fn transcript_waits_for_the_analysis_then_reads_what_it_made() {
    let fake = server(|p| {
        if p["wait"] == false {
            Reply::Ok(reply("making", Some("01job")))
        } else {
            Reply::Ok(reply("ready", Some("01job")))
        }
    });
    let r = run(&fake, &["transcript", "show", "c1"]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert_eq!(r.json["artifact"], ART);
    assert_eq!(r.json["lines"][1]["text"], "two", "{}", r.stdout);
    // The job is learned, then asked for again with a wait; the artifact is read by its ref.
    let sent = runs(&fake);
    assert_eq!(
        sent.iter().map(|p| p["wait"].clone()).collect::<Vec<_>>(),
        [json!(false), Value::Null],
        "{:?}",
        fake.tags()
    );
    let by_ref = fake
        .requests()
        .into_iter()
        .filter(|r| r["tag"] == "analysis.get" && r["payload"]["ref"] == ART)
        .count();
    assert_eq!(by_ref, 1);
    // A lone paper edit starts and reads the new transcript the same way (its commit is this
    // fake's refusal: only the reads before it are checked).
    fake.clear();
    let cut = ["transcript", "cut", "c1", "w:0"];
    fake.cmd(&cut)
        .env("FIN_TEST_WAIT_MS", WAIT_MS)
        .output()
        .unwrap();
    assert_eq!(runs(&fake).len(), 2, "{:?}", fake.tags());
    let read = fake
        .requests()
        .into_iter()
        .any(|r| r["tag"] == "analysis.get" && r["payload"]["ref"] == ART);
    assert!(read, "{:?}", fake.tags());
}

/// Re-check 2 (owner decision): a dry run never starts an analysis, lone or not; on a miss it
/// answers as 20a did, its fix naming `fin analysis run` and the command without `--dry-run`.
#[test]
fn a_lone_dry_run_never_starts_an_analysis() {
    let fake = server(|_| Reply::Ok(reply("making", Some("01job"))));
    for args in [
        &["--dry-run", "transcript", "cut", "c1", "w:0"][..],
        &["transcript", "keep", "c1", "w:0", "--dry-run"],
    ] {
        fake.clear();
        let r = run(&fake, args);
        assert_error(&r, 3, "ARTIFACT_NOT_FOUND");
        assert_eq!(
            r.json["error"]["details"],
            json!({ "asset": "a1", "kind": "transcript" })
        );
        let fix = r.json["error"]["fix"].as_str().unwrap();
        let without: Vec<&str> = args.iter().copied().filter(|a| *a != "--dry-run").collect();
        assert!(
            fix.contains("fin analysis run") && fix.contains(&format!("fin {}", without.join(" "))),
            "{fix}"
        );
        assert_eq!(runs(&fake).len(), 0, "{args:?}: {:?}", fake.tags());
    }
}

/// Re-check 1: a word-range refusal of a batch or apply line names its line (`line`, declared on
/// the transcript refusals a line relays, as on their siblings).
#[test]
fn a_lines_word_range_refusal_names_its_line() {
    let snap = snapshot();
    let fake = Scripted::start(move |tag, _| match tag {
        "snapshot.get" => Reply::Ok(snap.clone()),
        "analysis.get" => Reply::Ok(page()),
        t => basics(t).unwrap_or_else(|| Reply::fail("NOT_FOUND", json!({ "unexpected": t }))),
    });
    let line = json!({ "cmd": "transcript.cut", "args": { "clip": "c1", "ranges": ["w:5"] } });
    let mut cmd = fake.cmd(&["batch"]);
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    use std::io::Write as _;
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
    drop(stdin);
    let b = finish(&["batch"], child.wait_with_output().unwrap());
    assert_error(&b, 3, "WORD_RANGE_INVALID");
    assert_eq!(b.json["error"]["details"]["line"], 1, "{}", b.stdout);
    let spec = json!({ "version": 1, "edits": [line] });
    std::fs::write(fake.project.join("spec.json"), spec.to_string()).unwrap();
    let a = run(&fake, &["apply", "spec.json"]);
    assert_error(&a, 3, "APPLY_INVALID");
    let inner = &a.json["error"]["details"]["error"];
    assert_eq!(inner["code"], "WORD_RANGE_INVALID", "{}", a.stdout);
    let row = fin_errors::find("WORD_RANGE_INVALID").unwrap();
    (row.check)(&inner["details"]).unwrap_or_else(|e| panic!("{e}: {}", a.stdout));
}

#[test]
fn models_still_fetching_is_models_fetching_for_a_waiting_read() {
    let fake = server(|_| Reply::Ok(fetching()));
    for args in [
        &["transcript", "show", "c1"][..],
        &["transcript", "cut", "c1", "w:0"],
    ] {
        fake.clear();
        let r = run(&fake, args);
        assert_error(&r, 5, "MODELS_FETCHING");
        let e = &r.json["error"];
        assert_eq!(
            e["details"],
            json!({
                "asset": "a1", "artifact": ART, "analyzer": "@finisher/speech:transcribe",
                "models": fetching()["models"],
            })
        );
        // Decision 11: the size, licence and attribution are printed.
        let message = e["message"].as_str().unwrap();
        for part in [
            "parakeet-tdt-0.6b",
            "640 MB",
            "CC-BY-4.0",
            "NVIDIA",
            "377 MB",
            "Apache-2.0",
        ] {
            assert!(message.contains(part), "{part}: {message}");
        }
        let fix = e["fix"].as_str().unwrap();
        assert!(fix.contains("fin models ls"), "{fix}");
        // Nothing else starts until the models are ready: no second ask.
        assert_eq!(runs(&fake).len(), 1, "{:?}", fake.tags());
    }
    // --no-wait and `fin analysis run` print the run's answer, exit 0.
    for args in [
        &["transcript", "show", "c1", "--no-wait"][..],
        &["analysis", "run", "--asset", "a1"],
    ] {
        let r = run(&fake, args);
        assert_eq!(r.code, 0, "{args:?}: {}", r.stdout);
        assert_eq!(r.json["models"], fetching()["models"], "{}", r.stdout);
        assert_eq!(r.json["job"], Value::Null);
    }
}

#[test]
fn a_wait_that_runs_out_names_the_job() {
    let fake = server(|p| {
        if p["wait"] == false {
            Reply::Ok(reply("making", Some("01job")))
        } else {
            Reply::Never
        }
    });
    let r = run(&fake, &["transcript", "show", "c1"]);
    assert_error(&r, 5, "WAIT_TIMEOUT");
    assert_eq!(r.json["error"]["details"]["jobs"], json!(["01job"]));
    let fix = r.json["error"]["fix"].as_str().unwrap();
    assert!(
        fix.contains("fin wait 01job") && fix.contains("fin transcript show c1 --no-wait"),
        "{fix}"
    );
    assert_eq!(runs(&fake).len(), 2, "{:?}", fake.tags());
    // A paper edit has no --no-wait: its fix runs it again once the job is done.
    let r = run(&fake, &["transcript", "cut", "c1", "w:0"]);
    assert_error(&r, 5, "WAIT_TIMEOUT");
    let fix = r.json["error"]["fix"].as_str().unwrap();
    assert!(
        fix.contains("fin wait 01job") && !fix.contains("--no-wait"),
        "{fix}"
    );
    let r = run(&fake, &["analysis", "run", "--asset", "a1"]);
    assert_error(&r, 5, "WAIT_TIMEOUT");
}

#[test]
fn the_runs_refusals_come_through_as_the_server_sent_them() {
    for (code, details, exit) in [
        (
            "ARTIFACT_NOT_FOUND",
            json!({ "asset": "a1", "kind": "transcript", "reason": "unverified" }),
            3,
        ),
        (
            "ANALYZER_NOT_FOUND",
            json!({ "kind": "transcript", "language": "und" }),
            3,
        ),
        (
            "ANALYSIS_LANGUAGE_UNSUPPORTED",
            json!({ "language": "und", "supported": [] }),
            3,
        ),
    ] {
        let d = details.clone();
        let fake = server(move |_| Reply::fail(code, d.clone()));
        for args in [
            &["transcript", "show", "c1"][..],
            &["transcript", "cut", "c1", "w:0"],
            &["analysis", "run", "--asset", "a1"],
        ] {
            fake.clear();
            let r = run(&fake, args);
            assert_error(&r, exit, code);
            assert_eq!(r.json["error"]["details"], details, "{args:?}");
            assert_eq!(r.json["error"]["fix"], "scripted", "the server's own fix");
            // One ask, never a second run nor a read after the refusal.
            assert_eq!(runs(&fake).len(), 1, "{args:?}: {:?}", fake.tags());
        }
    }
}

#[test]
fn analysis_run_sends_what_it_is_given() {
    let fake = server(|p| {
        let mut r = reply("ready", None);
        r["cached"] = json!(true);
        if p.get("library").is_some() {
            r.as_object_mut().unwrap().remove("asset");
            r["library"] = json!("lib1");
        }
        Reply::Ok(r)
    });
    let r = run(
        &fake,
        &[
            "analysis",
            "run",
            "--asset",
            "a1",
            "--language",
            "de",
            "--analyzer",
            "@finisher/speech:transcribe",
            "--params",
            r#"{"beam":4}"#,
        ],
    );
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert_eq!(
        (&r.json["state"], &r.json["cached"]),
        (&json!("ready"), &json!(true))
    );
    let p = &runs(&fake)[0];
    assert_eq!(
        (
            &p["asset"],
            &p["kind"],
            &p["language"],
            &p["analyzer"],
            &p["params"]
        ),
        (
            &json!("a1"),
            &json!("transcript"),
            &json!("de"),
            &json!("@finisher/speech:transcribe"),
            &json!({ "beam": 4 })
        )
    );
    fake.clear();
    let r = run(
        &fake,
        &[
            "analysis",
            "run",
            "--library",
            "lib1",
            "--fingerprint",
            "fp1",
            "--no-wait",
        ],
    );
    assert_eq!(
        (r.code, &r.json["library"]),
        (0, &json!("lib1")),
        "{}",
        r.stdout
    );
    let lib = fake
        .requests()
        .into_iter()
        .find(|r| r["tag"] == "analysis.runLibrary")
        .expect("analysis.runLibrary");
    assert_eq!(
        lib["payload"],
        json!({ "library": "lib1", "fingerprint": "fp1", "kind": "transcript", "wait": false })
    );
    let r = run(
        &fake,
        &["analysis", "run", "--asset", "a1", "--params", "[1]"],
    );
    assert_eq!(r.code, 2, "{}", r.stdout);
}

/// `analysis status` lists what is being made, each row typed (`making`, 17-run's shape).
#[test]
fn analysis_status_lists_what_is_being_made() {
    let fake = Scripted::start(|tag, _| match tag {
        "analysis.status" => Reply::Ok(json!({
            "ready": [],
            "making": [{
                "artifact": ART, "kind": "transcript", "analyzer": "@finisher/speech:transcribe",
                "fingerprint": "fp1", "assets": ["a1"], "state": "running", "job": "01job",
                "startedAt": 1_764_000_000_000_u64,
            }, {
                "artifact": "ar:transcript:fedcba9876543210", "kind": "transcript",
                "analyzer": "@finisher/speech:transcribe", "fingerprint": "fp2", "assets": ["a2"],
                "state": "feed", "job": null, "startedAt": 1_764_000_000_001_u64,
            }],
        })),
        t => basics(t).unwrap_or_else(|| Reply::fail("NOT_FOUND", json!({ "unexpected": t }))),
    });
    let r = run(&fake, &["analysis", "status"]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    assert_eq!(r.json["making"][0]["job"], "01job");
    assert_eq!(r.json["making"][1]["state"], "feed");
}

/// Review B1 (Decision 2, 7G D8): only the lone `fin transcript cut|keep` starts an analysis; a
/// `fin batch` line and a `fin apply {cmd, args}` edit only read, `--dry-run` or not.
#[test]
fn batch_and_apply_lines_never_start_an_analysis() {
    let fake = server(|_| Reply::Ok(reply("making", Some("01job"))));
    let line = json!({ "cmd": "transcript.cut", "args": { "clip": "c1", "ranges": ["w:0"] } });
    let spec = json!({ "version": 1, "edits": [line] });
    std::fs::write(fake.project.join("spec.json"), spec.to_string()).unwrap();
    for dry in [true, false] {
        let flag: &[&str] = if dry { &["--dry-run"] } else { &[] };
        fake.clear();
        let mut cmd = fake.cmd(&[flag, &["batch"]].concat());
        cmd.env("FIN_TEST_WAIT_MS", WAIT_MS)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        let b = finish(&["batch"], out);
        assert_ne!(b.code, 0, "batch (dry {dry}): {}", b.stdout);
        assert!(b.stdout.contains("ARTIFACT_NOT_FOUND"), "{}", b.stdout);
        assert_eq!(runs(&fake).len(), 0, "batch (dry {dry}): {:?}", fake.tags());
        fake.clear();
        let a = run(&fake, &[flag, &["apply", "spec.json"]].concat());
        assert_error(&a, 3, "APPLY_INVALID");
        assert_eq!(
            a.json["error"]["details"]["error"]["code"], "ARTIFACT_NOT_FOUND",
            "{}",
            a.stdout
        );
        assert_eq!(runs(&fake).len(), 0, "apply (dry {dry}): {:?}", fake.tags());
        assert!(
            fake.tags().iter().any(|t| t == "analysis.get"),
            "{:?}",
            fake.tags()
        );
    }
}

/// Review O1: a first call the server never answers names no `--no-wait` to a paper edit, which
/// has none; `show` still offers it.
#[test]
fn an_unanswered_run_gives_each_command_a_fix_it_can_follow() {
    let fake = server(|_| Reply::Never);
    let r = run(&fake, &["transcript", "cut", "c1", "w:0"]);
    assert_error(&r, 5, "WAIT_TIMEOUT");
    assert_eq!(r.json["error"]["details"]["jobs"], json!([]));
    let fix = r.json["error"]["fix"].as_str().unwrap();
    assert!(!fix.contains("--no-wait"), "{fix}");
    assert!(fix.contains("fin analysis status"), "{fix}");
    let r = run(&fake, &["transcript", "show", "c1"]);
    assert_error(&r, 5, "WAIT_TIMEOUT");
    let fix = r.json["error"]["fix"].as_str().unwrap();
    assert!(fix.contains("fin transcript show c1 --no-wait"), "{fix}");
}

/// Owner decision 2026-11-27: a plan session's `fin transcript show` whose analyzer's models are
/// not ready meets the server's `MODEL_MISSING {models}` (no fetch starts; the server knows the
/// session's mode): `fin` prints it as sent, exit 5, and asks nothing again.
#[test]
fn a_plan_sessions_missing_models_are_model_missing_exit_5() {
    let fake = server(|_| {
        Reply::fail(
            "MODEL_MISSING",
            json!({ "models": ["parakeet-tdt-0.6b", "wav2vec2-base"] }),
        )
    });
    let r = run(&fake, &["transcript", "show", "c1"]);
    assert_error(&r, 5, "MODEL_MISSING");
    assert_eq!(
        r.json["error"]["details"],
        json!({ "models": ["parakeet-tdt-0.6b", "wav2vec2-base"] })
    );
    assert_eq!(r.json["error"]["fix"], "scripted", "the server's own fix");
    assert_eq!(runs(&fake).len(), 1, "{:?}", fake.tags());
}
