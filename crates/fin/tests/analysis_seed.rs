//! The analysis seed helper (`support/analysis.rs`, plan 8C Task 17 read half; Gitea #684
//! decision 9) and the analysis catalogue rows `fin` exits by: a pair written while the server
//! is stopped is adopted at the next start and `analysis.get` by an asset of its fingerprint
//! answers it (the way 7G Task 5's `fin` tests seed transcripts). The seeded artifact serves no
//! project, so the asset needs evidence it holds the file (Gitea #684): a real file whose
//! fingerprint its record holds (the live check), or a probe this server ran.

use crate::support;

use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::time::Duration;

use fin_core::analysis::{
    BuiltinArtifactKind, Segment, Span, TWord, Transcript, TranscriptModels, WordTiming,
};
use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericFilePath, Stream};
use serde_json::{Value, json};
use support::Server;
use support::analysis::{recipe, seed_transcript};

fn hello() -> Transcript {
    let word = |text: &str, start_ms: u64, end_ms: u64| TWord {
        text: text.into(),
        spoken: None,
        start_ms,
        end_ms,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    };
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "boundary-start".into(),
        },
        words: vec![word("Hello", 0, 400), word("world", 500, 900)],
        segments: vec![Segment {
            start_ms: 0,
            end_ms: 900,
            words: [0, 2],
        }],
        silences: vec![Span {
            start_ms: 400,
            end_ms: 500,
        }],
    }
}

#[test]
fn the_seeded_pair_is_what_a_commit_leaves() {
    let tmp = tempfile::tempdir().unwrap();
    let t = hello();
    let artifact = seed_transcript(tmp.path(), "fp1", &t, 10_000);
    let r = recipe("fp1", 1);
    assert_eq!(
        artifact,
        r.artifact_ref(BuiltinArtifactKind::Transcript).to_string()
    );
    let hex = artifact.strip_prefix("ar:transcript:").unwrap();
    let dir = tmp.path().join("cache/analysis/transcript");
    let text = std::fs::read(dir.join(format!("{hex}.json"))).unwrap();
    assert_eq!(Transcript::from_json(&text, 10_000).unwrap(), t);
    let meta: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{hex}.meta.json"))).unwrap())
            .unwrap();
    assert_eq!(meta["artifact"], artifact);
    assert_eq!(meta["bytes"], text.len());
    assert_eq!(meta["contentBlake3"], blake3::hash(&text).to_hex().as_str());
    assert_eq!(meta["durationMs"], 10_000);
    assert_eq!(meta["recipe"], serde_json::to_value(&r).unwrap());
}

/// pl §13's classes (plan 8C Global Constraints "Errors"): `fin` and the console exit by the
/// catalogue (#323).
#[test]
fn analysis_codes_exit_as_the_plan_says() {
    for (code, exit) in [
        ("ARTIFACT_NOT_FOUND", 3),
        ("ANALYZER_NOT_FOUND", 3),
        ("ANALYSIS_LANGUAGE_UNSUPPORTED", 3),
        ("WORD_RANGE_INVALID", 3),
        ("ARTIFACT_STALE", 4),
        ("ANALYSIS_FAILED", 4),
    ] {
        assert!(fin_errors::find(code).is_some(), "{code} has a row");
        assert_eq!(fin_errors::class_of(code).exit(), exit, "{code}");
    }
}

/// A proved raw connection to a running server.
struct Conn {
    io: BufReader<Stream>,
    n: u32,
}

impl Conn {
    fn open(server: &Server) -> Conn {
        let name = server
            .socket
            .as_str()
            .to_fs_name::<GenericFilePath>()
            .unwrap();
        let stream = Stream::connect(name).unwrap();
        #[cfg(unix)]
        stream
            // A hang guard, not a timing bound: a slow CI runner's purge or seed can pass 30 s (#228).
            .set_recv_timeout(Some(Duration::from_secs(120)))
            .unwrap();
        let mut io = BufReader::new(stream);
        support::auth::prove(&mut io, &server.sd, &server.socket, "local");
        Conn { io, n: 0 }
    }

    /// The call's exit (`{_tag: Success, value}` or `{_tag: Failure, cause}`).
    fn call(&mut self, tag: &str, payload: Value) -> Value {
        self.n += 1;
        let id = format!("seed-{}", self.n);
        let frame =
            json!({ "_tag": "Request", "id": id, "tag": tag, "payload": payload, "headers": [] });
        let out = self.io.get_mut();
        out.write_all(format!("{frame}\n").as_bytes()).unwrap();
        out.flush().unwrap();
        loop {
            let mut line = String::new();
            assert!(self.io.read_line(&mut line).unwrap() > 0, "server closed");
            let f: Value = serde_json::from_str(&line).unwrap();
            if f["_tag"] == "Exit" && f["requestId"] == id.as_str() {
                return f["exit"].clone();
            }
        }
    }

    fn ok(&mut self, tag: &str, payload: Value) -> Value {
        let exit = self.call(tag, payload);
        assert_eq!(exit["_tag"], "Success", "{tag}: {exit}");
        exit["value"].clone()
    }
}

#[test]
fn a_seeded_transcript_answers_analysis_get_after_a_restart() {
    let Some(mut server) =
        Server::start("a_seeded_transcript_answers_analysis_get_after_a_restart")
    else {
        return;
    };
    let (project, asset, fingerprint) = {
        let mut c = Conn::open(&server);
        let dir = server.root.join("p");
        let project = c.ok(
            "project.create",
            json!({ "dir": dir, "name": "Demo", "rate": "30" }),
        )["projectId"]
            .as_str()
            .unwrap()
            .to_string();
        // A cross-project hit needs the server's own evidence (Gitea #684, fingerprint trust):
        // here the live check, so the asset's file is there and its fingerprint is real.
        let file = dir.join("media").join("a.mov");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"seeded footage").unwrap();
        let fingerprint = fin_probe::fingerprint(&file).unwrap();
        let snap = c.ok(
            "snapshot.get",
            json!({ "projectId": project, "branch": "main" }),
        );
        let tx = json!({
            "txId": "tx-1", "author": "test", "branch": "main", "baseRev": snap["rev"],
            "schemaVersion": fin_core::SCHEMA_VERSION,
            "ops": [{ "op": "asset.add", "id": "$a", "location": { "root": { "kind": "project" }, "path": "media/a.mov" },
                      "duration": "600", "video": { "width": 1920, "height": 1080, "rate": "30" }, "audio": null,
                      "fingerprint": fingerprint }],
        });
        let done = c.ok(
            "tx.commit",
            json!({ "projectId": project, "tx": tx, "generation": snap["generation"] }),
        );
        let asset = done["bindings"]["$a"].as_str().unwrap().to_string();
        let none = c.call(
            "analysis.get",
            json!({ "projectId": project, "asset": asset, "kind": "transcript" }),
        );
        assert_eq!(none["_tag"], "Failure", "{none}");
        assert!(none.to_string().contains("ARTIFACT_NOT_FOUND"), "{none}");
        (project, asset, fingerprint)
    };
    server.stop();
    let t = hello();
    let artifact = seed_transcript(&server.sd, &fingerprint, &t, 600_000);
    server.restart();
    let mut c = Conn::open(&server);
    let page = c.ok(
        "analysis.get",
        json!({ "projectId": project, "asset": asset, "kind": "transcript" }),
    );
    assert_eq!(page["artifact"], artifact);
    assert_eq!(page["nextCursor"], Value::Null);
    let got: Transcript = serde_json::from_value(page["transcript"].clone()).unwrap();
    assert_eq!(got, t);
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
