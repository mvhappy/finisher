//! `echo_owner`: what a commit proves about which step made which op.

use fin_core::Op;
use serde_json::{Value, json};

use super::*;

fn op(v: Value) -> Op {
    serde_json::from_value(v).unwrap()
}

fn split(item: &str, id: &str) -> Op {
    op(json!({ "op": "item.split", "item": item, "offset": "1", "id": id }))
}

fn track(id: &str) -> Op {
    op(json!({ "op": "track.add", "id": id, "timeline": "tl1", "kind": "video" }))
}

fn trim(item: &str) -> Op {
    op(json!({ "op": "item.trim", "item": item, "edge": "end", "delta": "-1", "mode": "ripple" }))
}

fn input(cmd: &str, args: Value) -> Value {
    json!({ "cmd": cmd, "args": args })
}

#[test]
fn placeholders_name_their_kind_and_line() {
    assert_eq!(placeholder_line("$split2_3"), Some(("$split", 3)));
    assert_eq!(placeholder_line("$clip12"), Some(("$clip", 12)));
    assert_eq!(placeholder_line("$split"), None);
    assert_eq!(placeholder_line("$a_b"), None);
    assert_eq!(root("$split2_3"), "$split");
    assert_eq!(root("$audio"), "$audio");
    assert_eq!(root("$clip3"), "$clip");
}

/// The commit numbered its lines with blank lines the retry does not have (lines 2 and 5 for
/// steps 1 and 3 of 3): the one assignment the kinds and line numbers allow.
#[test]
fn suffixes_align_across_moved_blank_lines() {
    let inputs = [
        input("item.split", json!({ "item": "c1", "at": "1s" })),
        input("marker.add", json!({ "at": "1s" })),
        input("track.add", json!({ "kind": "video" })),
    ];
    let ops = [split("c1", "$split2"), track("$track5")];
    assert_eq!(derive(&ops, &inputs, Suffix::Line), [Some(0), Some(2)]);
    // Unchanged lines: the identity.
    let ops = [split("c1", "$split1"), track("$track3")];
    assert_eq!(derive(&ops, &inputs, Suffix::Line), [Some(0), Some(2)]);
    // Two splits two lines apart in the commit, the retry's steps 1 and 2: only that fits.
    let inputs = [
        input("item.split", json!({ "item": "c1", "at": "1s" })),
        input("item.split", json!({ "item": "c2", "at": "1s" })),
    ];
    let ops = [split("c1", "$split2"), split("c2", "$split4")];
    assert_eq!(derive(&ops, &inputs, Suffix::Line), [Some(0), Some(1)]);
}

/// `fin apply` suffixes edit `i`'s placeholders with `i`, from 0 (#787): edit 0's group is
/// edit 0's, and a group is its own edit's, never the one before.
#[test]
fn apply_suffixes_are_edit_indexes() {
    let inputs = [
        input("track.add", json!({ "kind": "video" })),
        input("track.add", json!({ "kind": "video" })),
    ];
    let ops = [track("$track0"), track("$track1")];
    assert_eq!(derive(&ops, &inputs, Suffix::Index), [Some(0), Some(1)]);
    assert_eq!(
        derive(&[track("$track1")], &inputs, Suffix::Index),
        [Some(1)]
    );
    assert_eq!(
        derive(&[track("$track0")], &inputs, Suffix::Index),
        [Some(0)]
    );
    // As a batch's line 1 it would be step 0's.
    assert_eq!(
        derive(&[track("$track1")], &inputs, Suffix::Line),
        [Some(0)]
    );
    // An index past the edits, or a kind its edit may not allocate: nothing.
    assert_eq!(derive(&[track("$track2")], &inputs, Suffix::Index), [None]);
    let inputs = [
        input("marker.add", json!({ "at": "1s" })),
        input("track.add", json!({ "kind": "video" })),
    ];
    assert_eq!(derive(&[track("$track0")], &inputs, Suffix::Index), [None]);
    let ops = [split("c1", "$split1_1")];
    let inputs = [
        input("item.split", json!({ "item": "c1", "at": "1s" })),
        input("item.split", json!({ "item": "c1", "at": "2s" })),
    ];
    assert_eq!(derive(&ops, &inputs, Suffix::Index), [Some(1)]);
}

/// Two steps could have made the one track (the commit's line 2 is the retry's step 1 or 2):
/// no ownership; a group out of op order proves nothing either.
#[test]
fn a_non_unique_alignment_owns_nothing() {
    let inputs = [
        input("track.add", json!({ "kind": "video" })),
        input("track.add", json!({ "kind": "video" })),
    ];
    assert_eq!(derive(&[track("$track2")], &inputs, Suffix::Line), [None]);
    // Line 1 can only be step 1.
    assert_eq!(
        derive(&[track("$track1")], &inputs, Suffix::Line),
        [Some(0)]
    );
    let ops = [track("$track1"), track("$track2")];
    assert_eq!(derive(&ops, &inputs, Suffix::Line), [Some(0), Some(1)]);
    let ops = [track("$track2"), track("$track1")];
    assert_eq!(derive(&ops, &inputs, Suffix::Line), [None, None]);
    // A kind no step may allocate: nothing.
    let inputs = [input("marker.add", json!({ "at": "1s" }))];
    assert_eq!(derive(&[track("$track1")], &inputs, Suffix::Line), [None]);
}

/// A placeholder-less op is a step's when exactly as many unowned ops of its kind and target
/// remain as steps claim them.
#[test]
fn placeholder_less_ops_by_count() {
    let inputs = [
        input("clip.trim", json!({ "clip": "c1", "end": "-1s" })),
        input("item.trim", json!({ "item": "c1", "end": "-1s" })),
        input("item.trim", json!({ "item": "c2", "end": "-1s" })),
    ];
    let ops = [trim("c1"), trim("c1"), trim("c2")];
    assert_eq!(
        derive(&ops, &inputs, Suffix::Line),
        [Some(0), Some(1), Some(2)]
    );
    // One trim of c1 more than steps claim (another command made one): c1's are nobody's.
    let ops = [trim("c1"), trim("c1"), trim("c1"), trim("c2")];
    assert_eq!(
        derive(&ops, &inputs, Suffix::Line),
        [None, None, None, Some(2)]
    );
}

#[test]
fn exact_ownership_needs_the_planned_ops() {
    let sent = [track("$track1"), trim("c1")];
    assert_eq!(
        exact(&sent, &sent, 0, &[0, 1]),
        Some(vec![Some(0), Some(1)])
    );
    // Font pins first: no step's.
    assert_eq!(exact(&sent, &sent, 1, &[0]), Some(vec![None, Some(0)]));
    assert_eq!(exact(&sent, &sent[..1], 0, &[0, 1]), None);
    let other = [trim("c1"), track("$track1")];
    assert_eq!(exact(&sent, &other, 0, &[0, 1]), None);
}

/// Steps keyed by neither `index` nor `line` have no known numbering: their commit owns
/// nothing rather than borrowing batch's rule; one command (not an array) owns all.
#[test]
fn unnumbered_steps_own_nothing() {
    let ops = [track("$track1")];
    let inputs = [input("track.add", json!({}))];
    let steps = json!([{ "step": 0 }]);
    assert_eq!(owner(&steps, None, &ops, &inputs), vec![None]);
    assert_eq!(owner(&json!({}), None, &ops, &inputs), vec![Some(0)]);
    let by_line = json!([{ "line": 1 }]);
    assert_eq!(owner(&by_line, None, &ops, &inputs), vec![Some(0)]);
}

/// A keyframe's key is the user's (`--key $transition3`) or `$kf<line>`, never a kind's
/// allocation: it must not make two transition lines' alignment look unique.
#[test]
fn user_named_key_is_not_a_kind_allocation() {
    let transition = |id: &str, between: [&str; 2]| {
        op(
            json!({ "op": "transition.set", "id": id, "track": "t1", "between": between, "kind": "dissolve", "duration": "1" }),
        )
    };
    let ops = [
        transition("t1", ["c1", "c2"]),
        transition("$transition2", ["c3", "c4"]),
        op(
            json!({ "op": "keyframe.set", "item": "c1", "path": "opacity", "key": "$transition3", "at": "1",
            "value": 0.5, "interp": { "type": "linear" } }),
        ),
    ];
    let inputs = [
        input("transition.set", json!({ "between": ["c1", "c2"] })),
        input("transition.set", json!({ "between": ["c3", "c4"] })),
        input(
            "keyframe.set",
            json!({ "item": "c1", "path": "opacity", "key": "$transition3" }),
        ),
    ];
    assert_eq!(derive(&ops, &inputs, Suffix::Line), [None, None, Some(2)]);
}
