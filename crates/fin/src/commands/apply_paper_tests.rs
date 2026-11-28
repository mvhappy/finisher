//! `apply_paper.rs`'s unit tests (plan 7G Task 5): a clip with no transcript names `fin
//! transcript`, the edit hashes as the spec gave it and spells `fin transcript cut|keep`.

use fin_core::analysis::WordRange;

use super::*;

#[test]
fn no_transcript_names_fin_transcript() {
    let refused = CoreError::new("ARTIFACT_NOT_FOUND", "no transcript of asset a1 is cached")
        .with_details(json!({ "asset": "a1", "kind": "transcript" }))
        .with_fix("analyze the asset first");
    let e = missing(refused, "c1");
    assert_eq!(e.code, "ARTIFACT_NOT_FOUND");
    assert_eq!(
        e.details,
        json!({ "asset": "a1", "kind": "transcript" }),
        "the row's details"
    );
    assert!(e.message.contains("clip c1"), "{e:?}");
    let fix = e.fix.as_deref().unwrap();
    assert!(fix.contains("fin transcript show c1"), "{e:?}");
    assert!(fix.contains(NOT_ANALYZED_FIX), "{e:?}");
    // Any other refusal is the server's, unchanged.
    let e = missing(CoreError::new("SERVER_UNAVAILABLE", "down"), "c1");
    assert_eq!((e.code.as_str(), e.fix), ("SERVER_UNAVAILABLE", None));
}

#[test]
fn the_hashed_input_is_the_edit_as_given() {
    let p = Paper {
        clip: "c1".into(),
        by: PaperBy::Words(vec![WordRange { first: 4, last: 9 }]),
        mode: PaperMode::Keep,
        no_fillers: false,
    };
    assert_eq!(
        hashed(&p, Some("main")),
        json!({ "cmd": "paper", "branch": "main",
                "args": { "clip": "c1", "words": ["w:4..w:9"], "mode": "keep", "noFillers": false } })
    );
    let q = Paper {
        by: PaperBy::Quotes(vec!["we never shipped it".into()]),
        ..p
    };
    assert_eq!(
        hashed(&q, None)["args"]["quotes"],
        json!(["we never shipped it"])
    );
}

#[test]
fn the_edit_spells_transcript_cut_or_keep() {
    let p = Paper {
        clip: "$clip0".into(),
        by: PaperBy::Words(vec![
            WordRange { first: 4, last: 9 },
            WordRange {
                first: 12,
                last: 12,
            },
        ]),
        mode: PaperMode::Cut,
        no_fillers: true,
    };
    let TranscriptCmd::Cut(a) = as_transcript(&p) else {
        panic!("cut");
    };
    assert_eq!((a.clip.as_str(), a.no_fillers), ("$clip0", true));
    assert_eq!(a.ranges, ["w:4..w:9", "w:12"]);
    assert!(a.quote.is_empty());
    let q = Paper {
        by: PaperBy::Quotes(vec!["we never shipped it".into()]),
        mode: PaperMode::Keep,
        ..p
    };
    let TranscriptCmd::Keep(a) = as_transcript(&q) else {
        panic!("keep");
    };
    assert_eq!(a.quote, ["we never shipped it"]);
    assert!(a.ranges.is_empty());
}
