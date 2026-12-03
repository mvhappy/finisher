//! `fin transcript show|cut|keep`, `fin caption import --from-transcript`, `fin caption resync`
//! and `fin analysis get|marks|status` against a real server (plan 8C Task 20a; starting an
//! analysis, 20b, is `cli_transcript_run.rs`'s). Nothing on integration produces a transcript
//! yet (no analyzer is enabled), so each test seeds one into the server's analysis
//! cache the way a commit leaves it (`support::analysis`), for an asset of the test's own project
//! added through `fin asset add` (the server probed it: its evidence that the project holds the
//! file, Gitea #684's fingerprint trust), then restarts the server so the cache adopts it.

use crate::support;

use std::path::PathBuf;

use fin_core::analysis::{Segment, Span, TWord, Transcript, TranscriptModels, WordTiming};
use serde_json::{Value, json};
use support::analysis::{recipe, seed_transcript_text};
use support::scripted::Reply;
use support::{Run, Server, assert_error, fin, media, ok};

/// The fix of a transcript a read-only command misses (`crate::transcripts::NOT_ANALYZED_FIX`).
const NOT_ANALYZED: &str = "no transcript of this asset is cached";

fn word(text: &str, start_ms: u64, end_ms: u64) -> TWord {
    TWord {
        text: text.into(),
        spoken: None,
        start_ms,
        end_ms,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    }
}

/// A transcript of `words` (`(text, startMs, endMs)`), one segment over all.
fn transcript(words: &[(&str, u64, u64)]) -> Transcript {
    let words: Vec<TWord> = words.iter().map(|(t, s, e)| word(t, *s, *e)).collect();
    let segments = vec![Segment {
        start_ms: words[0].start_ms,
        end_ms: words[words.len() - 1].end_ms,
        words: [0, words.len() as u32],
    }];
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "boundary-start".into(),
        },
        words,
        segments,
        silences: Vec::<Span>::new(),
    }
}

/// A project `film` with two assets of their own files (10 s and 12 s, so two fingerprints),
/// a clip of each (`c1`: asset A, 0–5 s at 0; `c2`: asset B, 0–5 s at 5 s) and a caption
/// track (`cap`).
struct Film {
    server: Server,
    dir: PathBuf,
    /// (asset id, fingerprint) of A and B.
    a: (String, String),
    b: (String, String),
    c1: String,
    c2: String,
    cap: String,
}

impl Film {
    fn new(test: &str) -> Option<Film> {
        let server = Server::start(test)?;
        let dir = server.root.join("film");
        ok(fin(
            &server.sd,
            &server.root,
            &["project", "create", "film", "--name", "Film"],
        ));
        let add = |name: &str, seconds: u32| {
            let file = dir.join(name);
            media(&file, seconds);
            let added = ok(fin(&server.sd, &dir, &["asset", "add", name]));
            let id = added["bindings"]["$asset"].as_str().unwrap().to_string();
            (id, fin_probe::fingerprint(&file).unwrap())
        };
        let a = add("a.mp4", 10);
        let b = add("b.mp4", 12);
        let clip = |asset: &str, at: &str| {
            let args = [
                "clip", "insert", "--track", "t1", "--at", at, "--asset", asset, "--dur", "5s",
            ];
            let done = ok(fin(&server.sd, &dir, &args));
            done["bindings"]["$clip"].as_str().unwrap().to_string()
        };
        let (c1, c2) = (clip(&a.0, "0"), clip(&b.0, "5s"));
        let track = ok(fin(
            &server.sd,
            &dir,
            &["track", "add", "--kind", "caption"],
        ));
        let cap = track["bindings"]["$track"].as_str().unwrap().to_string();
        Some(Film {
            server,
            dir,
            a,
            b,
            c1,
            c2,
            cap,
        })
    }

    fn fin(&self, args: &[&str]) -> Run {
        fin(&self.server.sd, &self.dir, args)
    }

    /// Seeds `t` for asset `(id, fingerprint)` and restarts the server; the artifact's ref.
    fn seed(&mut self, which: char, t: &Transcript, n: u32) -> String {
        let fp = if which == 'a' { &self.a.1 } else { &self.b.1 };
        self.server.stop();
        let text = serde_json::to_vec(t).unwrap();
        let artifact = seed_transcript_text(&self.server.sd, &recipe(fp, n), &text, 12_000);
        self.server.restart();
        artifact
    }

    /// Imports clip `clip`'s captions from its transcript onto `track`; the captions made.
    fn import(&self, clip: &str, track: &str) -> Vec<String> {
        let made = ok(self.fin(&[
            "caption",
            "import",
            "--track",
            track,
            "--from-transcript",
            clip,
            "--style",
            "preset:bold",
        ]));
        made["resolved"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                made["bindings"][c.as_str().unwrap()]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    }
}

/// "one two three … " words 1 s apart from 0.5 s.
fn counting() -> Transcript {
    transcript(&[
        ("one", 500, 900),
        ("two", 1500, 1900),
        ("three", 2500, 2900),
        ("four", 3500, 3900),
        ("five", 6500, 6900),
    ])
}

#[test]
fn transcript_shows_global_indices_and_times_with_its_analyzer() {
    let Some(mut f) = Film::new("transcript_shows_global_indices_and_times_with_its_analyzer")
    else {
        return;
    };
    let c1 = f.c1.clone();
    // "edge" (4.7–5.2 s) crosses c1's end: shown (its midpoint is inside), held inside it.
    let mut t = counting();
    t.words.insert(4, word("edge", 4700, 5200));
    t.segments[0].words = [0, 6];
    let art = f.seed('a', &t, 1);
    let doc = ok(f.fin(&["transcript", "show", &c1]));
    assert_eq!(doc["artifact"], art);
    assert_eq!(doc["analyzer"], "transcribe");
    assert_eq!(doc["analyzerVersion"], "1.0.0+seed");
    assert_eq!(doc["madeWith"]["asr"], "parakeet");
    assert_eq!(
        (doc["clip"].as_str(), doc["asset"].as_str()),
        (Some(c1.as_str()), Some(f.a.0.as_str()))
    );
    // c1 shows source 0–5 s: five words; "five" (6.5 s) is past it.
    assert_eq!(doc["shown"], "w:0..w:4");
    assert_eq!(doc["lines"].as_array().unwrap().len(), 5);
    assert_eq!(doc["lines"][4]["span"], json!(["47/10", "5"]));
    assert_eq!(
        doc["lines"][1],
        json!({ "w": 1, "text": "two", "sourceMs": [1500, 1900], "span": ["3/2", "19/10"] })
    );
    // An asset shows every word, with no timeline times.
    let all = ok(f.fin(&["transcript", "show", &f.a.0.clone(), "--range", "w:4..w:5"]));
    assert_eq!(all["clip"], Value::Null);
    assert_eq!(
        all["lines"][1],
        json!({ "w": 5, "text": "five", "sourceMs": [6500, 6900] })
    );
    let timed = ok(f.fin(&["transcript", "show", &c1, "--from", "2s", "--to", "4s"]));
    assert_eq!(timed["shown"], "w:2..w:3");
    assert_error(
        &f.fin(&["transcript", "show", &c1, "--range", "w:5"]),
        3,
        "WORD_RANGE_INVALID",
    );
}

#[test]
fn transcript_pages_at_2000_words_over_several_analysis_pages() {
    let Some(mut f) = Film::new("transcript_pages_at_2000_words_over_several_analysis_pages")
    else {
        return;
    };
    // 9,000 one-millisecond words: about 0.8 MB of JSON, two `analysis.get` pages.
    let names: Vec<String> = (0..9000).map(|k| format!("word{k}")).collect();
    let words: Vec<(&str, u64, u64)> = names
        .iter()
        .enumerate()
        .map(|(k, n)| (n.as_str(), k as u64, k as u64 + 1))
        .collect();
    f.seed('a', &transcript(&words), 1);
    let asset = f.a.0.clone();
    let first = ok(f.fin(&["transcript", "show", &asset]));
    assert_eq!(first["wordCount"], 9000);
    assert_eq!(first["lines"].as_array().unwrap().len(), 2000);
    assert_eq!(first["next"], "w:2000..w:8999");
    let last = ok(f.fin(&["transcript", "show", &asset, "--range", "w:8000..w:8999"]));
    assert_eq!(last["lines"][999]["text"], "word8999");
    assert_eq!(last["next"], Value::Null);
    let page = ok(f.fin(&["analysis", "get", "--asset", &asset]));
    let next = page["nextCursor"].as_u64().expect("more than one page");
    let again = ok(f.fin(&[
        "analysis",
        "get",
        "--asset",
        &asset,
        "--cursor",
        &next.to_string(),
    ]));
    assert_eq!(
        again["firstWord"],
        page["transcript"]["words"].as_array().unwrap().len()
    );
}

/// With no cached transcript, `fin transcript show|cut` ask the server to make one (8C Task
/// 20b), which integration refuses as no analyzer is enabled; `fin caption import
/// --from-transcript` only reads, so it answers the miss with a fix naming `fin transcript`.
/// Either way nothing starts (`making` stays empty, no job).
#[test]
fn a_missing_transcript_with_no_analyzer_starts_nothing() {
    let Some(f) = Film::new("a_missing_transcript_with_no_analyzer_starts_nothing") else {
        return;
    };
    let (c1, cap) = (f.c1.clone(), f.cap.clone());
    for args in [
        &["transcript", "show", &c1][..],
        &["transcript", "cut", &c1, "w:0"],
    ] {
        let r = f.fin(args);
        assert_error(&r, 3, "ANALYZER_NOT_FOUND");
        assert_eq!(
            r.json["error"]["details"]["kind"], "transcript",
            "{}",
            r.stdout
        );
    }
    let r = f.fin(&[
        "caption",
        "import",
        "--track",
        &cap,
        "--from-transcript",
        &c1,
        "--style",
        "preset:bold",
    ]);
    assert_error(&r, 3, "ARTIFACT_NOT_FOUND");
    assert_eq!(
        r.json["error"]["details"],
        json!({ "asset": f.a.0, "kind": "transcript" })
    );
    assert!(
        r.json["error"]["fix"]
            .as_str()
            .unwrap()
            .starts_with(NOT_ANALYZED),
        "{}",
        r.stdout
    );
    let status = ok(f.fin(&["analysis", "status"]));
    assert_eq!(status["making"], json!([]));
    // No job was started: the only ones are the server's own media probes (owner
    // `system:media`), which it starts at its own pace (comparing with a list read earlier raced them).
    let jobs = ok(f.fin(&["job", "ls"]));
    let started = jobs["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|j| j["owner"] == json!({ "kind": "system", "id": "media" }));
    assert!(started, "no job was started: {jobs}");
}

#[test]
fn transcript_cut_by_quote_dry_runs_then_commits_one_tx() {
    let Some(mut f) = Film::new("transcript_cut_by_quote_dry_runs_then_commits_one_tx") else {
        return;
    };
    let c1 = f.c1.clone();
    let art = f.seed('a', &counting(), 1);
    let before = ok(f.fin(&["view"]))["rev"].as_u64().unwrap();
    let plan = ok(f.fin(&[
        "transcript",
        "cut",
        &c1,
        "--quote",
        "two three",
        "--dry-run",
    ]));
    assert_eq!(plan["kind"], "planned");
    let resolved = &plan["resolved"];
    assert_eq!(resolved["artifact"], art);
    assert_eq!(
        (
            resolved["ranges"][0]["fromWord"].as_u64(),
            resolved["ranges"][0]["toWord"].as_u64()
        ),
        (Some(1), Some(2))
    );
    assert_eq!(resolved["ranges"][0]["text"], "two three");
    let done = ok(f.fin(&["transcript", "cut", &c1, "--quote", "two three"]));
    assert_eq!(done["kind"], "committed");
    assert_eq!(done["rev"].as_u64(), Some(before + 1), "one tx: {done}");
    assert_eq!(done["resolved"]["cuts"], plan["resolved"]["cuts"]);
    // Cut inside the silences: 0.9–1.5 s and 2.9–3.5 s around the words, frame aligned.
    let cut = &done["resolved"]["cuts"][0];
    assert_eq!(
        (cut["fromWord"].as_u64(), cut["toWord"].as_u64()),
        (Some(1), Some(2))
    );
    assert_eq!(cut["span"], json!(["6/5", "16/5"]));
    // The caption track holds no caption: none is left behind (#728 O4).
    assert!(done["resolved"].get("leftBehind").is_none(), "{done}");
}

/// #728 O4: the edit names each caption track holding captions of the clip's transcript that no
/// member is on (with its captions ending after the first cut), never one of another
/// transcript's captions, and none once a member is on it.
#[test]
fn a_paper_edit_names_the_caption_tracks_it_left_behind() {
    let Some(mut f) = Film::new("a_paper_edit_names_the_caption_tracks_it_left_behind") else {
        return;
    };
    let (c1, c2, cap) = (f.c1.clone(), f.c2.clone(), f.cap.clone());
    f.seed('a', &counting(), 1);
    f.seed(
        'b',
        &transcript(&[("alpha", 500, 900), ("beta", 1500, 1900)]),
        1,
    );
    let mine = f.import(&c1, &cap);
    assert_eq!(mine.len(), 4, "one block per word: {mine:?}");
    let other = ok(f.fin(&["track", "add", "--kind", "caption"]));
    let other = other["bindings"]["$track"].as_str().unwrap().to_string();
    f.import(&c2, &other);
    let cut = |f: &Film| {
        ok(f.fin(&[
            "transcript",
            "cut",
            &c1,
            "--quote",
            "two three",
            "--dry-run",
        ]))
    };
    // The cut starts at 1.2 s: "one" (0.5–0.9 s) still matches; c2's captions cite B's.
    let plan = cut(&f);
    assert_eq!(
        plan["resolved"]["leftBehind"],
        json!([{ "track": cap, "captions": mine[1..] }]),
        "{plan}"
    );
    // "one" linked with c1: its track follows the edit, so none is left behind.
    ok(f.fin(&["item", "link", &c1, &mine[0]]));
    let plan = cut(&f);
    assert!(plan["resolved"].get("leftBehind").is_none(), "{plan}");
}

/// Review focus: a quote is matched in the clip's own transcript, never another clip's.
#[test]
fn a_quote_in_another_clips_transcript_is_not_found() {
    let Some(mut f) = Film::new("a_quote_in_another_clips_transcript_is_not_found") else {
        return;
    };
    let (c1, c2) = (f.c1.clone(), f.c2.clone());
    f.seed(
        'a',
        &transcript(&[("alpha", 500, 900), ("beta", 1500, 1900)]),
        1,
    );
    f.seed(
        'b',
        &transcript(&[("delta", 500, 900), ("epsilon", 1500, 1900)]),
        1,
    );
    let r = f.fin(&["transcript", "cut", &c1, "--quote", "delta"]);
    assert_error(&r, 3, "WORD_RANGE_INVALID");
    assert_eq!(r.json["error"]["details"]["reason"], "quoteNotFound");
    let done = ok(f.fin(&["transcript", "cut", &c2, "--quote", "delta", "--dry-run"]));
    assert_eq!(done["resolved"]["ranges"][0]["text"], "delta");
}

#[test]
fn a_paper_edit_that_removes_nothing_exits_0_without_a_commit() {
    let Some(mut f) = Film::new("a_paper_edit_that_removes_nothing_exits_0_without_a_commit")
    else {
        return;
    };
    let c1 = f.c1.clone();
    f.seed('a', &counting(), 1);
    let before = ok(f.fin(&["view"]))["rev"].as_u64().unwrap();
    let r = f.fin(&["transcript", "cut", &c1, "--no-fillers"]);
    let doc = ok(r);
    assert_eq!(doc["kind"], "noop", "{doc}");
    assert_eq!(doc["rev"].as_u64(), Some(before));
    assert_eq!(doc["resolved"]["outcome"], "noop");
    assert_eq!(ok(f.fin(&["view"]))["rev"].as_u64(), Some(before));
    // A batch whose every line changes nothing commits nothing either.
    let line = json!({ "cmd": "transcript.cut", "args": { "clip": c1, "noFillers": true } });
    let mut cmd = support::fin_cmd(&f.server.sd, &f.dir, &["batch"]);
    cmd.stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    use std::io::Write as _;
    let lines = format!("{line}\n{line}\n");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(lines.as_bytes())
        .unwrap();
    let batch = ok(support::finish(
        &["batch"],
        child.wait_with_output().unwrap(),
    ));
    assert_eq!(
        (batch["kind"].as_str(), batch["rev"].as_u64()),
        (Some("noop"), Some(before)),
        "{batch}"
    );
    assert_eq!(batch["steps"].as_array().unwrap().len(), 2);
    assert_eq!(ok(f.fin(&["view"]))["rev"].as_u64(), Some(before));
    assert_error(&f.fin(&["transcript", "cut", &c1]), 2, "USAGE");
    let kept = ok(f.fin(&["transcript", "keep", &c1, "w:0..w:3", "--dry-run"]));
    // Keeping every word the clip shows removes nothing, under --dry-run too.
    assert_eq!(kept["kind"], "noop", "{kept}");
    let some = ok(f.fin(&["transcript", "keep", &c1, "w:1..w:2", "--dry-run"]));
    assert_eq!(some["kind"], "planned", "{some}");
}

#[test]
fn captions_from_a_transcript_cite_it_and_resync_from_a_newer_one() {
    let Some(mut f) = Film::new("captions_from_a_transcript_cite_it_and_resync_from_a_newer_one")
    else {
        return;
    };
    let (c1, cap) = (f.c1.clone(), f.cap.clone());
    let old = f.seed('a', &counting(), 1);
    let made = ok(f.fin(&[
        "caption",
        "import",
        "--track",
        &cap,
        "--from-transcript",
        &c1,
        "--style",
        "preset:bold",
    ]));
    assert_eq!(made["kind"], "committed", "{made}");
    let r = &made["resolved"];
    assert_eq!(r["fromTranscript"]["artifact"], old);
    assert_eq!(r["fromTranscript"]["range"]["text"], "one two three four");
    let caps: Vec<String> = r["items"]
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
    assert!(!caps.is_empty());
    // Untouched captions of the current transcript: nothing to do.
    let mut args = vec!["caption", "resync"];
    args.extend(caps.iter().map(String::as_str));
    let same = ok(f.fin(&args));
    assert_eq!(same["kind"], "noop", "{same}");
    // A newer transcript of the same file (another recipe) moves every word 100 ms later: the
    // captions are remapped by time and cite it.
    let mut newer = counting();
    for w in &mut newer.words {
        w.start_ms += 100;
        w.end_ms += 100;
    }
    newer.segments[0].start_ms += 100;
    newer.segments[0].end_ms += 100;
    std::thread::sleep(std::time::Duration::from_millis(5));
    let new = f.seed('a', &newer, 2);
    let moved = ok(f.fin(&args));
    assert_eq!(moved["kind"], "committed", "{moved}");
    for c in moved["resolved"]["captions"].as_array().unwrap() {
        assert_eq!(
            (c["artifact"].as_str(), c["from"].as_str()),
            (Some(new.as_str()), Some(old.as_str()))
        );
        assert_eq!(c["remapped"], true);
    }
}

/// A merged caption has no source (#728, owner decision 2026-11-27): a resync skips it
/// (`outcome: noop`, `reason: noSource`), and a run that only skips is a noop.
#[test]
fn resync_skips_a_merged_caption() {
    let Some(mut f) = Film::new("resync_skips_a_merged_caption") else {
        return;
    };
    let (c1, cap) = (f.c1.clone(), f.cap.clone());
    f.seed('a', &counting(), 1);
    let made = ok(f.fin(&[
        "caption",
        "import",
        "--track",
        &cap,
        "--from-transcript",
        &c1,
        "--style",
        "preset:bold",
    ]));
    let cap_id = |i: usize| {
        made["bindings"][made["resolved"]["items"][i].as_str().unwrap()]
            .as_str()
            .unwrap()
            .to_string()
    };
    // One caption per word ("one", "two", ...: a pause after each).
    let (first, right) = (cap_id(0), cap_id(1));
    // Both cite the transcript: an untouched pair resyncs as a noop.
    let same = ok(f.fin(&["caption", "resync", &first, &right]));
    assert_eq!(same["kind"], "noop", "{same}");
    let merged = ok(f.fin(&["caption", "merge", &first, &right]));
    assert_eq!(merged["kind"], "committed", "{merged}");
    let skipped = ok(f.fin(&["caption", "resync", &first]));
    assert_eq!(skipped["kind"], "noop", "{skipped}");
    assert_eq!(
        skipped["resolved"]["captions"],
        json!([{ "item": first, "outcome": "noop", "reason": "noSource" }]),
        "{skipped}"
    );
}

/// A caption citing a transcript the project cannot read (gone from the cache) is
/// `ARTIFACT_STALE {artifact, item}`.
#[test]
fn resync_without_the_cited_transcript_is_artifact_stale() {
    let Some(mut f) = Film::new("resync_without_the_cited_transcript_is_artifact_stale") else {
        return;
    };
    let (c1, cap) = (f.c1.clone(), f.cap.clone());
    let art = f.seed('a', &counting(), 1);
    let made = ok(f.fin(&[
        "caption",
        "import",
        "--track",
        &cap,
        "--from-transcript",
        &c1,
        "--style",
        "preset:bold",
    ]));
    let item = made["bindings"][made["resolved"]["items"][0].as_str().unwrap()]
        .as_str()
        .unwrap()
        .to_string();
    f.server.stop();
    let hex = art.strip_prefix("ar:transcript:").unwrap();
    let dir = f.server.sd.join("cache/analysis/transcript");
    for name in [format!("{hex}.json"), format!("{hex}.meta.json")] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    f.server.restart();
    let r = f.fin(&["caption", "resync", &item]);
    assert_error(&r, 4, "ARTIFACT_STALE");
    assert_eq!(
        r.json["error"]["details"],
        json!({ "artifact": art, "item": item })
    );
}

#[test]
fn analysis_views_read_what_the_project_can() {
    let Some(mut f) = Film::new("analysis_views_read_what_the_project_can") else {
        return;
    };
    let art = f.seed('a', &counting(), 1);
    let page = ok(f.fin(&["analysis", "get", "--asset", &f.a.0.clone()]));
    assert_eq!(
        (page["artifact"].as_str(), page["cursor"].as_u64()),
        (Some(art.as_str()), Some(0))
    );
    assert_eq!(page["nextCursor"], Value::Null);
    assert_eq!(page["firstWord"], 0);
    // Got by asset, it serves the project: by ref now too.
    let by_ref = ok(f.fin(&["analysis", "get", "--ref", &art]));
    assert_eq!(by_ref["transcript"], page["transcript"]);
    let marks = ok(f.fin(&[
        "analysis",
        "marks",
        &art,
        "--set",
        "words",
        "--from-ms",
        "0",
        "--to-ms",
        "3000",
    ]));
    assert_eq!(marks["total"], 3);
    let status = ok(f.fin(&["analysis", "status"]));
    let ready = status["ready"].as_array().unwrap();
    assert!(
        ready.iter().any(|r| r["artifact"] == art.as_str()),
        "{status}"
    );
    assert_eq!(status["making"], json!([]));
}

#[test]
fn models_ls_and_fetch_answer_the_model_manager() {
    let Some(f) = Film::new("models_ls_and_fetch_answer_the_model_manager") else {
        return;
    };
    let doc = ok(f.fin(&["models", "ls"]));
    assert!(doc["models"].is_array(), "{doc}");
    // No enabled plugin names a model on integration (until 8C Task 21).
    let r = f.fin(&["models", "fetch", "no-such-model"]);
    assert_error(&r, 3, "MODEL_UNKNOWN");
    assert_eq!(
        r.json["error"]["details"],
        json!({ "model": "no-such-model" })
    );
}

/// `fin transcript` reads, and starts an analysis only when the read misses (8C Task 20b; 20a's
/// `fin_transcript_sends_reads_only`, changed on purpose): against a scripted server answering
/// the miss, every request is a read but exactly one `analysis.run` per command, which this
/// server refuses as integration's does (no analyzer is enabled), so nothing more is sent.
#[test]
fn fin_transcript_sends_reads_and_one_run_on_a_miss() {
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
        "analysis.run" => Reply::fail("ANALYZER_NOT_FOUND", json!({ "kind": "transcript" })),
        t => support::scripted::basics(t).unwrap_or_else(|| Reply::fail("INTERNAL", json!({}))),
    });
    for args in [
        &["transcript", "show", "c1"][..],
        &["transcript", "cut", "c1", "w:0"],
    ] {
        let r = fake.run(args);
        assert_error(&r, 3, "ANALYZER_NOT_FOUND");
    }
    let reads = [
        "project.open",
        "snapshot.get",
        "tx.get",
        "branch.list",
        "analysis.get",
        "analysis.run",
    ];
    let tags = fake.tags();
    assert!(tags.iter().all(|t| reads.contains(&t.as_str())), "{tags:?}");
    let count = |tag: &str| tags.iter().filter(|t| *t == tag).count();
    assert_eq!(
        (count("analysis.get"), count("analysis.run")),
        (2, 2),
        "{tags:?}"
    );
    let run = fake
        .requests()
        .into_iter()
        .find(|r| r["tag"] == "analysis.run")
        .unwrap();
    assert_eq!(
        (&run["payload"]["asset"], &run["payload"]["kind"]),
        (&json!("a1"), &json!("transcript"))
    );
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
