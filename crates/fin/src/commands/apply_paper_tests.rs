//! `apply_paper.rs`'s unit tests (plan 7G Task 5): a clip with no transcript names `fin
//! transcript`, and the edit hashes as the spec gave it.

use super::*;

#[test]
fn no_transcript_names_fin_transcript() {
    let refused = CoreError::new("ARTIFACT_NOT_FOUND", "no transcript of asset a1 is cached")
        .with_details(json!({ "asset": "a1", "kind": "transcript" }))
        .with_fix("analyze the asset first");
    let e = missing(refused, "c1");
    assert_eq!(e.code, "ARTIFACT_NOT_FOUND");
    assert_eq!(e.details["clip"], "c1");
    assert_eq!(e.details["asset"], "a1");
    assert!(e.fix.as_deref().unwrap().contains("fin transcript c1"), "{e:?}");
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
