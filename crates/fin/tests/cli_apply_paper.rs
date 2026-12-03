//! Paper edits in `fin apply` against a real `finisherd` (plan 7G Task 5, Decision 8): `{cmd:
//! "paper", clip, quotes | words, mode, noFillers?}` is `fin transcript cut|keep` (8C Task 20a)
//! by another spelling, in the spec's one transaction: it resolves against the clip's own
//! transcript and its `resolved` is `transcript.cut`'s part (`ranges`, `cuts`). A clip with no
//! transcript is `ARTIFACT_NOT_FOUND` inside `APPLY_INVALID`, with a fix naming `fin transcript`;
//! `apply` never starts an analysis. `cli_transcript.rs` covers the edit itself (fillers, keep,
//! refusals); these cover what `apply` adds. Transcripts are seeded in the project's own server cache
//! (`support::analysis`), keyed by the fingerprint of the file the server probed. The tests print
//! `SKIPPED <test>: <reason>` and pass when Node or fin-node is missing, unless
//! `FIN_REQUIRE_SERVER=1`.

use crate::support;
use crate::tagged;

use std::path::{Path, PathBuf};

use fin_core::analysis::{Segment, TWord, Transcript, TranscriptModels, WordTiming};
use serde_json::{Value, json};
use support::analysis::seed_transcript;
use support::scripted::Reply;
use support::{Run, Server, assert_error, fin, media, ok};
use tagged::Tag;

fn word(text: &str, start_ms: u64, filler: bool) -> TWord {
    TWord {
        text: text.into(),
        spoken: None,
        start_ms,
        end_ms: start_ms + 250,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler,
    }
}

fn transcript(words: Vec<TWord>) -> Transcript {
    let n = words.len() as u32;
    let (start_ms, end_ms) = (words[0].start_ms, words[words.len() - 1].end_ms);
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "boundary-start".into(),
        },
        words,
        segments: vec![Segment {
            start_ms,
            end_ms,
            words: [0, n],
        }],
        silences: Vec::new(),
    }
}

/// Clip c1's transcript: 60 words `word<k>`, one every 400 ms from 1 s; `w:20` and `w:21` are
/// the fillers `um` and `uh`.
fn talk() -> Transcript {
    transcript(
        (0..60u64)
            .map(|k| match k {
                20 => word("um", 1000 + k * 400, true),
                21 => word("uh", 1000 + k * 400, true),
                _ => word(&format!("word{k}"), 1000 + k * 400, false),
            })
            .collect(),
    )
}

/// Clip c2's transcript: words found in no other clip's.
fn other() -> Transcript {
    transcript(vec![
        word("only", 1000, false),
        word("in", 1400, false),
        word("bee", 1800, false),
    ])
}

/// `word<a> … word<b>`.
fn quote(a: u64, b: u64) -> String {
    (a..=b)
        .map(|k| format!("word{k}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A server and a project `film` with three video-only files, each its own asset and clip on
/// t1: c1 (a1, 30 s, transcript [`talk`]) from 0, c2 (a2, 31 s, transcript [`other`]) and c3
/// (a3, 32 s, no transcript) after it. The transcripts are seeded while the server is stopped.
fn project(server: &mut Server) -> (PathBuf, Tag) {
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let mut tag = None;
    let mut prints = Vec::new();
    for (file, secs) in [("a.mp4", 30), ("b.mp4", 31), ("c.mp4", 32)] {
        media(&dir.join(file), secs);
        let added = ok(fin(&server.sd, &dir, &["asset", "add", file]));
        if tag.is_none() {
            tag = Some(Tag::of(&added["bindings"]["$asset"]));
        }
        let asset = added["bindings"]["$asset"].as_str().unwrap().to_string();
        let at = if prints.is_empty() { "0" } else { "end" };
        let dur = format!("{secs}s");
        ok(fin(
            &server.sd,
            &dir,
            &[
                "clip", "insert", "--track", "t1", "--at", at, "--asset", &asset, "--dur", &dur,
            ],
        ));
        prints.push(fin_probe::fingerprint(&dir.join(file)).unwrap());
    }
    server.stop();
    seed_transcript(&server.sd, &prints[0], &talk(), 30_000);
    seed_transcript(&server.sd, &prints[1], &other(), 31_000);
    server.restart();
    (dir, tag.unwrap())
}

/// `fin <args> apply spec.json` with `edits`, the spec written to `dir/spec.json` first.
fn apply(sd: &Path, dir: &Path, args: &[&str], edits: Vec<Value>) -> Run {
    let spec = json!({ "version": 1, "edits": edits });
    std::fs::write(dir.join("spec.json"), spec.to_string()).unwrap();
    let mut all = args.to_vec();
    all.extend(["apply", "spec.json"]);
    fin(sd, dir, &all)
}

fn rev(sd: &Path, dir: &Path) -> u64 {
    ok(fin(sd, dir, &["status"]))["rev"].as_u64().unwrap()
}

/// A dry-run paper edit cutting `quote` from `clip`: its `resolved`, or the edit's error.
fn try_quote(sd: &Path, dir: &Path, clip: &str, quote: &str) -> Result<Value, Value> {
    let edit = json!({ "cmd": "paper", "clip": clip, "quotes": [quote], "mode": "cut" });
    let run = apply(sd, dir, &["--dry-run"], vec![edit]);
    match run.code {
        0 => Ok(run.json["steps"][0]["resolved"].clone()),
        _ => Err(run.json["error"]["details"]["error"].clone()),
    }
}

/// The edit's error code when `quote` is not one `clip` shows.
fn not_shown(sd: &Path, dir: &Path, clip: &str, quote: &str) -> bool {
    try_quote(sd, dir, clip, quote).is_err_and(|e| e["details"]["reason"] == "quoteNotFound")
}

#[test]
fn paper_quote_cut_echoes_words() {
    let Some(mut server) = Server::start("paper_quote_cut_echoes_words") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let c1 = t.id("c1");
    let q = quote(40, 52);
    let r = ok(apply(
        sd,
        &dir,
        &[],
        vec![json!({ "cmd": "paper", "clip": c1, "quotes": [q], "mode": "cut" })],
    ));
    assert_eq!(r["rev"], head + 1, "{r}");
    let step = &r["steps"][0];
    assert_eq!(step["index"], 0, "{r}");
    assert_eq!(step["cmd"], "paper", "{r}");
    let resolved = &step["resolved"];
    assert_eq!(resolved["clip"], c1, "{r}");
    assert_eq!(resolved["mode"], "cut", "{r}");
    assert!(
        resolved["artifact"]
            .as_str()
            .is_some_and(|a| a.starts_with("ar:transcript:"))
    );
    let range = &resolved["ranges"][0];
    assert_eq!(
        (&range["fromWord"], &range["toWord"]),
        (&json!(40), &json!(52)),
        "{r}"
    );
    assert_eq!(range["text"], q, "{r}");
    let cuts = resolved["cuts"].as_array().unwrap();
    assert_eq!(cuts.len(), 1, "{r}");
    assert_eq!(
        (&cuts[0]["fromWord"], &cuts[0]["toWord"]),
        (&json!(40), &json!(52)),
        "{r}"
    );
    // No caption track: none is left behind (#728 O4).
    assert!(resolved.get("leftBehind").is_none(), "{r}");
    // The words are gone from the timeline: c1 ends before them, the right piece after.
    let right = r["bindings"]["$cut1_0"].as_str().unwrap().to_string();
    assert!(not_shown(sd, &dir, &c1, &quote(45, 46)));
    assert!(not_shown(sd, &dir, &right, &quote(45, 46)));
    assert!(try_quote(sd, &dir, &c1, &quote(38, 39)).is_ok());
    assert!(try_quote(sd, &dir, &right, &quote(53, 54)).is_ok());
}

#[test]
fn paper_words_keep() {
    let Some(mut server) = Server::start("paper_words_keep") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let c1 = t.id("c1");
    let r = ok(apply(
        sd,
        &dir,
        &[],
        vec![json!({ "cmd": "paper", "clip": c1, "words": ["w:0..w:9"], "mode": "keep" })],
    ));
    let resolved = &r["steps"][0]["resolved"];
    assert_eq!(resolved["mode"], "keep", "{r}");
    let range = &resolved["ranges"][0];
    assert_eq!(
        (&range["fromWord"], &range["toWord"]),
        (&json!(0), &json!(9)),
        "{r}"
    );
    assert_eq!(range["text"], quote(0, 9), "the matched text: {r}");
    let cuts = resolved["cuts"].as_array().unwrap();
    assert_eq!(cuts.len(), 1, "{r}");
    assert_eq!(
        (&cuts[0]["fromWord"], &cuts[0]["toWord"]),
        (&json!(10), &json!(59)),
        "{r}"
    );
    // Keep removes to the clip's end: c1 shows only the kept words.
    assert!(not_shown(sd, &dir, &c1, "word10"));
    assert!(try_quote(sd, &dir, &c1, "word9").is_ok());
}

#[test]
fn paper_and_trims_one_transaction() {
    let Some(mut server) = Server::start("paper_and_trims_one_transaction") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let r = ok(apply(
        sd,
        &dir,
        &[],
        vec![
            json!({ "cmd": "paper", "clip": t.id("c1"), "words": ["w:40..w:52"], "mode": "cut" }),
            json!({ "cmd": "clip.trim", "args": { "clip": "$cut1_0", "end": "-6s" } }),
        ],
    ));
    assert_eq!(r["rev"], head + 1, "one commit: {r}");
    assert_eq!(r["steps"][1]["index"], 1, "{r}");
    assert_eq!(r["steps"][1]["cmd"], "clip.trim", "{r}");
    assert_eq!(r["steps"][1]["resolved"]["clip"], "$cut1_0", "{r}");
    let right = r["bindings"]["$cut1_0"].as_str().unwrap().to_string();
    // Trimmed by 6 s, into its tail of words: the last are no longer shown.
    assert!(not_shown(sd, &dir, &right, "word59"));
    assert!(try_quote(sd, &dir, &right, "word53").is_ok());
}

#[test]
fn paper_quote_not_found_is_apply_invalid() {
    let Some(mut server) = Server::start("paper_quote_not_found_is_apply_invalid") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    // "only in bee" is in c2's transcript, never c1's: c1's own transcript is the one read.
    let run = apply(
        sd,
        &dir,
        &[],
        vec![
            json!({ "cmd": "marker.add", "args": { "at": "1s", "label": "m" } }),
            json!({ "cmd": "paper", "clip": t.id("c1"), "quotes": ["only in bee"], "mode": "cut" }),
        ],
    );
    assert_error(&run, 3, "APPLY_INVALID");
    let d = &run.json["error"]["details"];
    assert_eq!(d["index"], 1, "{}", run.stdout);
    assert_eq!(d["error"]["code"], "WORD_RANGE_INVALID", "{}", run.stdout);
    assert_eq!(
        d["error"]["details"]["reason"], "quoteNotFound",
        "{}",
        run.stdout
    );
    assert_eq!(rev(sd, &dir), head, "nothing committed");
    // The same quote on c2 resolves there.
    let r = ok(apply(
        sd,
        &dir,
        &[],
        vec![json!({ "cmd": "paper", "clip": t.id("c2"), "quotes": ["in bee"], "mode": "cut" })],
    ));
    let range = &r["steps"][0]["resolved"]["ranges"][0];
    assert_eq!(
        (&range["fromWord"], &range["toWord"]),
        (&json!(1), &json!(2)),
        "{r}"
    );
}

#[test]
fn paper_without_transcript_fix_names_fin_transcript() {
    let Some(mut server) = Server::start("paper_without_transcript_fix_names_fin_transcript")
    else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    let c3 = t.id("c3");
    let run = apply(
        sd,
        &dir,
        &[],
        vec![json!({ "cmd": "paper", "clip": c3, "words": ["w:0"], "mode": "cut" })],
    );
    assert_error(&run, 3, "APPLY_INVALID");
    let e = &run.json["error"];
    assert_eq!(e["details"]["index"], 0, "{}", run.stdout);
    assert_eq!(
        e["details"]["error"]["code"], "ARTIFACT_NOT_FOUND",
        "{}",
        run.stdout
    );
    let inner = &e["details"]["error"];
    assert_eq!(
        inner["details"]["kind"], "transcript",
        "the row's details: {}",
        run.stdout
    );
    assert!(inner["details"].get("clip").is_none(), "{}", run.stdout);
    assert!(
        inner["message"].as_str().is_some_and(|m| m.contains(&c3)),
        "{}",
        run.stdout
    );
    let want = format!("fin transcript show {c3}");
    for fix in [&e["fix"], &e["details"]["error"]["fix"]] {
        assert!(
            fix.as_str().is_some_and(|f| f.contains(&want)),
            "{}",
            run.stdout
        );
    }
    assert_eq!(rev(sd, &dir), head, "nothing committed");
    // No analysis was started for it: the only jobs are the server's own media probes
    // (owner `system:media`), which it starts at its own pace after a restart.
    let jobs = ok(fin(sd, &dir, &["job", "ls"]));
    let started = jobs["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|j| j["owner"] == json!({ "kind": "system", "id": "media" }));
    assert!(started, "{jobs}");
}

/// Against a scripted server with no transcript, a paper edit sends reads only: no analysis
/// or other job is asked for (D4), whatever the host can decode.
#[test]
fn paper_without_transcript_sends_reads_only() {
    let mut snap = support::scripted::empty_snapshot();
    snap["project"]["assets"]["a1"] = json!({
        "id": "a1", "kind": "media", "location": { "root": { "kind": "project" }, "path": "a.mp4" },
        "duration": "10", "video": { "width": 1920, "height": 1080, "rate": "30" }, "fingerprint": "fp1",
    });
    snap["project"]["timelines"][0]["tracks"][0]["items"] = json!([
        { "id": "c1", "kind": "clip", "asset": "a1", "start": "0", "sourceIn": "0", "duration": "5" },
    ]);
    let fake = support::scripted::Scripted::start(move |tag, _| match tag {
        "snapshot.get" => Reply::Ok(snap.clone()),
        "analysis.get" => Reply::fail(
            "ARTIFACT_NOT_FOUND",
            json!({ "asset": "a1", "kind": "transcript" }),
        ),
        t => support::scripted::basics(t).unwrap_or_else(|| Reply::fail("INTERNAL", json!({}))),
    });
    let edit = json!({ "cmd": "paper", "clip": "c1", "quotes": ["hello"], "mode": "cut" });
    let spec = json!({ "version": 1, "edits": [edit] });
    std::fs::write(fake.project.join("spec.json"), spec.to_string()).unwrap();
    let run = fake.run(&["apply", "spec.json"]);
    assert_error(&run, 3, "APPLY_INVALID");
    assert_eq!(
        run.json["error"]["details"]["error"]["code"],
        "ARTIFACT_NOT_FOUND"
    );
    let reads = [
        "project.open",
        "snapshot.get",
        "tx.get",
        "branch.list",
        "analysis.get",
    ];
    let tags = fake.tags();
    assert!(tags.iter().all(|t| reads.contains(&t.as_str())), "{tags:?}");
    assert!(tags.iter().any(|t| t == "analysis.get"), "{tags:?}");
}

#[test]
fn paper_no_fillers() {
    let Some(mut server) = Server::start("paper_no_fillers") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let c1 = t.id("c1");
    let edit = |no_fillers: bool| {
        json!({ "cmd": "paper", "clip": c1, "words": ["w:40..w:42"], "mode": "cut",
                "noFillers": no_fillers })
    };
    let plain = ok(apply(sd, &dir, &["--dry-run"], vec![edit(false)]));
    let cuts = plain["steps"][0]["resolved"]["cuts"].as_array().unwrap();
    assert_eq!(cuts.len(), 1, "{plain}");
    let r = ok(apply(sd, &dir, &[], vec![edit(true)]));
    let cuts = r["steps"][0]["resolved"]["cuts"].as_array().unwrap();
    assert_eq!(cuts.len(), 2, "{r}");
    let words = |c: &Value| (c["fromWord"].clone(), c["toWord"].clone());
    assert_eq!(words(&cuts[0]), (json!(20), json!(21)), "the fillers: {r}");
    assert_eq!(words(&cuts[1]), (json!(40), json!(42)), "{r}");
}

#[test]
fn paper_that_removes_nothing_is_noop() {
    let Some(mut server) = Server::start("paper_that_removes_nothing_is_noop") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let head = rev(sd, &dir);
    // Keeping every word c1 shows removes nothing: no commit, `kind: noop`.
    let all = json!({ "cmd": "paper", "clip": t.id("c1"), "words": ["w:0..w:59"], "mode": "keep" });
    let r = ok(apply(sd, &dir, &[], vec![all.clone()]));
    assert_eq!(
        (r["kind"].as_str(), r["rev"].as_u64()),
        (Some("noop"), Some(head)),
        "{r}"
    );
    assert_eq!(r["steps"][0]["cmd"], "paper", "{r}");
    assert_eq!(r["steps"][0]["resolved"]["outcome"], "noop", "{r}");
    assert_eq!(rev(sd, &dir), head, "nothing committed");
    // With an edit that changes something, the apply commits as one.
    let marker = json!({ "cmd": "marker.add", "args": { "at": "1s", "label": "m" } });
    let r = ok(apply(sd, &dir, &[], vec![all, marker]));
    assert_eq!(r["rev"], head + 1, "{r}");
}

/// #728 O4: a paper edit's `resolved` names the caption track of c1's transcript it left behind,
/// as `transcript.cut`'s does.
#[test]
fn paper_names_the_caption_track_left_behind() {
    let Some(mut server) = Server::start("paper_names_the_caption_track_left_behind") else {
        return;
    };
    let (dir, t) = project(&mut server);
    let sd = &server.sd;
    let c1 = t.id("c1");
    let track = ok(fin(sd, &dir, &["track", "add", "--kind", "caption"]));
    let track = track["bindings"]["$track"].as_str().unwrap().to_string();
    let args = [
        "caption",
        "import",
        "--track",
        &track,
        "--from-transcript",
        &c1,
        "--style",
        "preset:bold",
    ];
    let made = ok(fin(sd, &dir, &args));
    let caps: Vec<String> = made["resolved"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            made["bindings"][c.as_str().unwrap()]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    let resolved = try_quote(sd, &dir, &c1, &quote(40, 52)).unwrap();
    let behind = resolved["leftBehind"].as_array().expect("leftBehind");
    assert_eq!(behind.len(), 1, "{resolved}");
    assert_eq!(behind[0]["track"], track, "{resolved}");
    let named: Vec<&str> = behind[0]["captions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    // The captions from the cut on: some, not the first, each one of the import.
    assert!(
        !named.is_empty() && !named.contains(&caps[0].as_str()),
        "{resolved}"
    );
    assert!(
        named.iter().all(|c| caps.iter().any(|x| x == c)),
        "{resolved}"
    );
    assert_eq!(
        named.last().copied(),
        caps.last().map(String::as_str),
        "{resolved}"
    );
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
