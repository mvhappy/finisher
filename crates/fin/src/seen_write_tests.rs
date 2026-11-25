use serde_json::json;

use super::*;

fn conflict(reason: &str, author: Option<&str>) -> Value {
    let mut c = json!({ "txId": "01me", "opIndex": 0, "reason": reason, "againstTx": "01x" });
    if let Some(a) = author {
        c["details"] = json!({ "since": { "rev": 5, "author": a, "changes": [], "shifts": [] } });
    }
    c
}

fn refusal(conflicts: Vec<Value>) -> CoreError {
    refusal_at(conflicts, 5)
}

/// A refusal judged over a window whose head is `head` (the records name rev 5).
fn refusal_at(conflicts: Vec<Value>, head: u64) -> CoreError {
    CoreError::new("CONFLICT", "x").with_details(
        json!({ "conflicts": conflicts, "seen": { "seenRev": 2, "baseRev": 4, "head": head } }),
    )
}

#[test]
fn only_a_remap_by_ones_own_records_is_planned_again() {
    let moved = |a| conflict("MOVED_SINCE_SEEN", Some(a));
    assert!(own_remap(&refusal(vec![moved("fin")]), "fin"));
    assert!(own_remap(&refusal(vec![moved("fin"), moved("fin")]), "fin"));
    // Another author's record, or a mix: shown.
    assert!(!own_remap(&refusal(vec![moved("agent:a:s1")]), "fin"));
    assert!(!own_remap(
        &refusal(vec![moved("fin"), moved("agent:a:s1")]),
        "fin"
    ));
    // Another reason, even by one's own records, or none named.
    let changed = conflict("CHANGED_SINCE_SEEN", Some("fin"));
    assert!(!own_remap(&refusal(vec![changed]), "fin"));
    assert!(!own_remap(
        &refusal(vec![conflict("MOVED_SINCE_SEEN", None)]),
        "fin"
    ));
    assert!(!own_remap(&refusal(vec![]), "fin"));
    // One's own record before the head: another author's may follow it after the base.
    assert!(!own_remap(&refusal_at(vec![moved("fin")], 6), "fin"));
    let unjudged =
        CoreError::new("CONFLICT", "x").with_details(json!({ "conflicts": [moved("fin")] }));
    assert!(!own_remap(&unjudged, "fin"));
    let other =
        CoreError::new("HISTORY_REWOUND", "x").with_details(json!({ "conflicts": [moved("fin")] }));
    assert!(!own_remap(&other, "fin"));
}

fn generation(i: &str) -> Value {
    json!({ "incarnation": i, "n": 0 })
}

fn pend(sd: &std::path::Path, from: u64, seen: Option<SeenCursor>) {
    *pending() = Some(Pending {
        tx_id: "01tx".into(),
        sd: sd.to_path_buf(),
        project_id: "p".into(),
        from,
        generation: generation("g1"),
        seen,
    });
}

fn answer(through: Option<u64>) -> Value {
    let mut a = json!({ "rev": 9, "tx": { "txId": "01tx", "branch": "b1" } });
    if let Some(t) = through {
        a["seenThrough"] = json!(t);
    }
    a
}

/// One test: [`PENDING`] is the process's.
#[test]
fn a_committed_answer_moves_the_file_cursor_by_the_ack_rule() {
    let dir = tempfile::tempdir().unwrap();
    let sd = dir.path();
    let at = |rev| SeenCursor {
        rev,
        generation: generation("g1"),
    };
    let cursor = || config::seen_cursor(sd, "p", "b1").unwrap();
    // A first write seeds the cursor at `seenThrough`.
    pend(sd, 7, None);
    answered("01tx", &answer(Some(9)));
    assert_eq!(cursor(), Some(at(9)));
    // Another tx's answer, or one without `seenThrough`, moves nothing.
    pend(sd, 9, Some(at(9)));
    answered("01other", &answer(Some(12)));
    assert_eq!(cursor(), Some(at(9)));
    answered("01tx", &answer(None));
    assert_eq!(cursor(), Some(at(9)));
    // Taken: a second answer finds nothing pending.
    answered("01tx", &answer(Some(12)));
    assert_eq!(cursor(), Some(at(9)));
    // A cursor a read moved past `seenThrough` meanwhile stays.
    config::update_seen(sd, "p", "b1", |_| Some(at(14))).unwrap();
    pend(sd, 9, Some(at(9)));
    answered("01tx", &answer(Some(12)));
    assert_eq!(cursor(), Some(at(14)));
    pend(sd, 14, Some(at(14)));
    answered("01tx", &answer(Some(15)));
    assert_eq!(cursor(), Some(at(15)));
}
