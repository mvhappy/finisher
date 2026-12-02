//! Nested items (plan 6D Task 6, 4C Decision 48): `item.insert {kind: nested, timeline,
//! sourceIn}` on video tracks, its refusals (`NOT_FOUND`, `NESTED_CYCLE` directly, transitively
//! and past `MAX_NESTING`, `INVALID_RANGE` past the nested timeline's end, `TRACK_KIND_MISMATCH`
//! on audio tracks), the restores that could close a cycle (`item.restore`, `track.restore`,
//! `timeline.restore`), `timeline.remove` of a used timeline, and split, trim and slip of a
//! nested item's `sourceIn`.

use crate::common;

use common::*;
use fin_core::{
    ApplyMode, CommittedTx, CoreError, DeleteMode, Edge, InsertMode, Item, ItemBody, ItemDelete,
    ItemInsert, ItemMove, ItemSlip, ItemSplit, MemIds, Op, Project, Rational, Resolution,
    TimelineAdd, TimelineRemove, TimelineRestore, TrackAdd, TrackKind, TrackRemove, apply_internal,
    apply_tx, apply_tx_mode, rebase_tx,
};

fn add_timeline(id: &str) -> Op {
    TimelineAdd {
        id: id.into(),
        name: "Nested".into(),
        rate: secs(30),
        resolution: Resolution {
            width: 1920,
            height: 1080,
        },
    }
    .into()
}

fn add_track(id: &str, timeline: &str) -> Op {
    TrackAdd {
        id: id.into(),
        timeline: timeline.into(),
        kind: TrackKind::Video,
        index: None,
        name: None,
    }
    .into()
}

fn nested(id: &str, track: &str, at: i64, duration: i64, timeline: &str, source_in: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: track.into(),
        at: secs(at),
        duration: secs(duration),
        mode: InsertMode::Ripple,
        body: ItemBody::Nested {
            timeline: timeline.into(),
            source_in: secs(source_in),
        },
    }
    .into()
}

fn item<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

/// `(sourceIn, start, duration)` of nested item `id`.
fn span(p: &Project, id: &str) -> (Rational, Rational, Rational) {
    let it = item(p, id);
    let ItemBody::Nested { source_in, .. } = &it.body else {
        panic!("{id} is not nested");
    };
    (*source_in, it.start, it.duration)
}

/// Applies `op` to `p`, taking new ids after those of `seen` (so an id freed since is not
/// handed out again, as the store's allocator would not).
fn apply_after(seen: &Project, p: &Project, op: Op) -> Project {
    apply_tx(p, &tx(vec![op]), &mut MemIds::after(seen))
        .unwrap()
        .project
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    r.unwrap_err().code
}

/// Asset `a1` (100 s); `tl1` (`t1` video, `t2` audio holding a 10 s clip `c3`); `tl2` with
/// video track `t3` holding a 10 s clip `c1`; `tl3` with video track `t4` holding a 10 s clip
/// `c2`.
fn nesting() -> Project {
    let p = apply(
        &project(),
        vec![
            av_asset("$a", secs(100)),
            add_timeline("$tl2"),
            add_track("$t3", "$tl2"),
            insert("$c1", "$t3", secs(0), "$a", secs(0), secs(10)),
            add_timeline("$tl3"),
            add_track("$t4", "$tl3"),
            insert("$c2", "$t4", secs(0), "$a", secs(0), secs(10)),
            insert("$c3", "t2", secs(0), "$a", secs(0), secs(10)),
        ],
    )
    .project;
    let ids: Vec<&str> = p.timelines.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["tl1", "tl2", "tl3"]);
    assert_eq!(p.timelines[1].tracks[0].id, "t3");
    assert_eq!(p.timelines[2].tracks[0].id, "t4");
    p
}

#[test]
fn insert_nested_ok_and_undo() {
    let p = nesting();
    let a = golden_apply(&p, vec![nested("$n", "t1", 0, 6, "tl2", 4)]);
    assert_eq!(span(&a.project, "nst1"), (secs(4), secs(0), secs(6)));
    let ItemBody::Nested { timeline, .. } = &item(&a.project, "nst1").body else {
        unreachable!()
    };
    assert_eq!(timeline, "tl2");
    // A timeline added in the same transaction is named through its placeholder.
    let b = apply(
        &p,
        vec![
            add_timeline("$new"),
            add_track("$v", "$new"),
            insert("$c", "$v", secs(0), "a1", secs(0), secs(5)),
            nested("$n", "t1", 0, 5, "$new", 0),
        ],
    );
    let ItemBody::Nested { timeline, .. } = &item(&b.project, "nst1").body else {
        unreachable!()
    };
    assert_eq!(timeline, "tl4");
    // Its footprint uses the timeline it shows, so a concurrent `timeline.remove` conflicts.
    let op = nested("$n", "t1", 0, 6, "tl2", 4);
    let f = fin_core::rebase::footprint(&op, &a.diff);
    assert!(f.uses.iter().any(|u| u == "tl2"), "{f:?}");
}

#[test]
fn insert_nested_unknown_timeline_refused() {
    let p = nesting();
    let e = try_apply(&p, vec![nested("$n", "t1", 0, 2, "tl9", 0)]).unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
    assert_eq!(e.details["kind"], "timeline");
}

#[test]
fn insert_self_nested_cycle() {
    let p = nesting();
    let e = try_apply(&p, vec![nested("$n", "t3", 0, 2, "tl2", 0)]).unwrap_err();
    assert_eq!(e.code, "NESTED_CYCLE");
    assert_eq!(e.details["timelines"], serde_json::json!(["tl2", "tl2"]));
    // Structural: replay refuses it too.
    let r = apply_tx_mode(
        &p,
        &tx(vec![nested("$n", "t3", 0, 2, "tl2", 0)]),
        &mut MemIds::after(&p),
        ApplyMode::Replay,
    );
    assert_eq!(code(r), "NESTED_CYCLE");
}

#[test]
fn insert_transitive_cycle() {
    // tl2 nests tl3; inserting tl2 into tl3 closes tl3 → tl2 → tl3.
    let p = apply(&nesting(), vec![nested("$n", "t3", 10, 5, "tl3", 0)]).project;
    let e = try_apply(&p, vec![nested("$m", "t4", 10, 5, "tl2", 0)]).unwrap_err();
    assert_eq!(e.code, "NESTED_CYCLE");
    assert_eq!(
        e.details["timelines"],
        serde_json::json!(["tl3", "tl2", "tl3"])
    );
    // tl1 nesting tl2 (which nests tl3) is fine, and so is tl1 nesting tl3 directly.
    apply(
        &p,
        vec![
            nested("$a", "t1", 0, 5, "tl2", 0),
            nested("$b", "t1", 5, 5, "tl3", 0),
        ],
    );
}

/// A chain of `MAX_NESTING` timelines (the root counted) is allowed; one more is refused,
/// at either end of the chain.
#[test]
fn insert_nested_deeper_than_max_refused() {
    let max = fin_core::eval::MAX_NESTING;
    let mut ops = vec![av_asset("$a", secs(100))];
    // tl2 … tl(max+1), each with a video track; the last holds a clip.
    for k in 2..=max + 1 {
        ops.push(add_timeline(&format!("$tl{k}")));
        ops.push(add_track(&format!("$v{k}"), &format!("$tl{k}")));
    }
    ops.push(insert(
        "$c",
        &format!("$v{}", max + 1),
        secs(0),
        "$a",
        secs(0),
        secs(10),
    ));
    // tl3 → tl4 → … → tl(max+1): max − 1 timelines, the far end first (each nested
    // timeline has content by then).
    for k in (3..=max).rev() {
        ops.push(nested(
            &format!("$n{k}"),
            &format!("$v{k}"),
            0,
            10,
            &format!("$tl{}", k + 1),
            0,
        ));
    }
    let p = apply(&project(), ops).project;
    // tl2 → tl3: max timelines, allowed.
    let q = apply(&p, vec![nested("$x", "t3", 0, 10, "tl3", 0)]).project;
    // tl1 → tl2 → …: max + 1, refused.
    let e = try_apply(&q, vec![nested("$y", "t1", 0, 10, "tl2", 0)]).unwrap_err();
    assert_eq!(e.code, "NESTED_CYCLE");
    assert_eq!(e.details["maxDepth"], max);
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("nest fewer levels"), "{fix}");
    assert!(!fix.contains("does not contain"), "{fix}");
    assert!(e.details["timelines"].is_array());
    // The same chain, made longer at its far end (no cycle, but max + 1 deep): refused too.
    let last = format!("t{}", max + 2);
    let e = try_apply(
        &q,
        vec![
            add_timeline("$far"),
            add_track("$fv", "$far"),
            insert("$fc", "$fv", secs(0), "a1", secs(0), secs(10)),
            nested("$z", &last, 10, 5, "$far", 0),
        ],
    )
    .unwrap_err();
    assert_eq!(e.code, "NESTED_CYCLE");
}

#[test]
fn insert_nested_past_timeline_end_refused() {
    let p = nesting();
    // tl2 ends at 10: sourceIn 4 leaves 6 s.
    apply(&p, vec![nested("$n", "t1", 0, 6, "tl2", 4)]);
    let e = try_apply(&p, vec![nested("$n", "t1", 0, 7, "tl2", 4)]).unwrap_err();
    assert_eq!(e.code, "INVALID_RANGE");
    assert_eq!(e.details["max"], serde_json::json!(secs(6)));
    assert_eq!(e.details["timelineDuration"], serde_json::json!(secs(10)));
    assert_eq!(
        code(try_apply(&p, vec![nested("$n", "t1", 0, 2, "tl2", -1)])),
        "INVALID_RANGE"
    );
    // An empty timeline has nothing to show.
    let q = apply(&p, vec![add_timeline("$e")]).project;
    assert_eq!(
        code(try_apply(&q, vec![nested("$n", "t1", 0, 1, "tl4", 0)])),
        "INVALID_RANGE"
    );
}

#[test]
fn nested_on_audio_track_refused() {
    let p = nesting();
    let e = try_apply(&p, vec![nested("$n", "t2", 0, 2, "tl2", 0)]).unwrap_err();
    assert_eq!(e.code, "TRACK_KIND_MISMATCH");
    assert_eq!(e.details["kind"], "nested");
}

#[test]
fn remove_used_timeline_refused() {
    let p = apply(&nesting(), vec![nested("$n", "t1", 0, 6, "tl2", 0)]).project;
    let remove = |tl: &str| -> Op {
        TimelineRemove {
            timeline: tl.into(),
        }
        .into()
    };
    let e = try_apply(&p, vec![remove("tl2")]).unwrap_err();
    assert_eq!(e.code, "TIMELINE_NESTED");
    assert_eq!(e.details["items"], serde_json::json!(["nst1"]));
    // Once the nested item is gone, the timeline can go.
    apply(
        &p,
        vec![
            ItemDelete {
                item: "nst1".into(),
                mode: DeleteMode::Lift,
            }
            .into(),
            remove("tl2"),
        ],
    );
}

#[test]
fn split_nested_keeps_source_in() {
    let p = apply(&nesting(), vec![nested("$n", "t1", 1, 6, "tl2", 2)]).project;
    let a = golden_apply(
        &p,
        vec![
            ItemSplit {
                item: "nst1".into(),
                offset: secs(2),
                id: "$s".into(),
            }
            .into(),
        ],
    );
    assert_eq!(span(&a.project, "nst1"), (secs(2), secs(1), secs(2)));
    assert_eq!(span(&a.project, "nst2"), (secs(4), secs(3), secs(4)));
}

#[test]
fn trim_nested_moves_source_in() {
    let p = apply(&nesting(), vec![nested("$n", "t1", 0, 6, "tl2", 2)]).project;
    let a = golden_apply(&p, vec![trim("nst1", Edge::Start, secs(1))]);
    assert_eq!(span(&a.project, "nst1"), (secs(3), secs(0), secs(5)));
    // The start edge cannot reveal source before 0.
    assert_eq!(
        code(try_apply(&p, vec![trim("nst1", Edge::Start, secs(-3))])),
        "INVALID_RANGE"
    );
    let b = golden_apply(&p, vec![trim("nst1", Edge::End, secs(-2))]);
    assert_eq!(span(&b.project, "nst1"), (secs(2), secs(0), secs(4)));
}

#[test]
fn slip_nested_moves_source_in() {
    let p = apply(&nesting(), vec![nested("$n", "t1", 0, 6, "tl2", 2)]).project;
    let slip = |delta: i64| -> Op {
        ItemSlip {
            item: "nst1".into(),
            delta: secs(delta),
        }
        .into()
    };
    let a = golden_apply(&p, vec![slip(1)]);
    assert_eq!(span(&a.project, "nst1"), (secs(3), secs(0), secs(6)));
    let b = golden_apply(&p, vec![slip(-2)]);
    assert_eq!(span(&b.project, "nst1"), (secs(0), secs(0), secs(6)));
    assert_eq!(code(try_apply(&p, vec![slip(-3)])), "INVALID_RANGE");
}

/// Undoing a delete puts a nested item back only if no cycle has formed since.
#[test]
fn restore_refuses_a_cycle_formed_since() {
    let p = apply(&nesting(), vec![nested("$n", "t1", 0, 6, "tl2", 0)]).project;
    let deleted = apply(
        &p,
        vec![
            ItemDelete {
                item: "nst1".into(),
                mode: DeleteMode::Ripple,
            }
            .into(),
        ],
    );
    // The undo restores it (the restore checks the nested item like an insert).
    assert_eq!(undo(&deleted), p);
    // tl2 now nests tl1: putting nst1 (tl1 → tl2) back would close tl1 → tl2 → tl1.
    let q = apply_after(&p, &deleted.project, nested("$m", "t3", 10, 2, "tl1", 0));
    let r = apply_internal(&q, &tx(deleted.inverse.clone()), &mut MemIds::after(&q));
    assert_eq!(code(r), "NESTED_CYCLE");
    // Its timeline gone since: NOT_FOUND.
    let gone = apply(
        &deleted.project,
        vec![
            TimelineRemove {
                timeline: "tl2".into(),
            }
            .into(),
        ],
    )
    .project;
    let r = apply_internal(
        &gone,
        &tx(deleted.inverse.clone()),
        &mut MemIds::after(&gone),
    );
    assert_eq!(code(r), "NOT_FOUND");
}

/// A track (or timeline) put back with nested items is checked for cycles too.
#[test]
fn track_and_timeline_restore_refuse_cycles() {
    let p = apply(
        &nesting(),
        vec![add_track("$t5", "tl1"), nested("$n", "$t5", 0, 6, "tl2", 0)],
    )
    .project;
    let removed = apply(
        &p,
        vec![
            TrackRemove {
                track: "t5".into(),
                with_items: true,
            }
            .into(),
        ],
    );
    assert_eq!(undo(&removed), p);
    let q = apply_after(&p, &removed.project, nested("$m", "t3", 10, 2, "tl1", 0));
    let r = apply_internal(&q, &tx(removed.inverse.clone()), &mut MemIds::after(&q));
    assert_eq!(code(r), "NESTED_CYCLE");
    // A timeline that would come back nesting itself.
    let mut tl = p.timelines[2].clone();
    tl.id = "tl9".into();
    tl.tracks[0].id = "t9".into();
    tl.tracks[0].items[0] = Item::new(
        "nst9",
        secs(0),
        secs(2),
        ItemBody::Nested {
            timeline: "tl9".into(),
            source_in: secs(0),
        },
    );
    let restore: Op = TimelineRestore {
        timeline: tl,
        index: 3,
    }
    .into();
    let r = apply_internal(&p, &tx(vec![restore]), &mut MemIds::after(&p));
    assert_eq!(code(r), "NESTED_CYCLE");
}

/// `item.move` keeps an item on its own timeline, so it cannot make a cycle.
#[test]
fn move_nested_to_another_timeline_refused() {
    let p = apply(&nesting(), vec![nested("$n", "t1", 0, 6, "tl2", 0)]).project;
    let r = try_apply(
        &p,
        vec![
            ItemMove {
                item: "nst1".into(),
                track: "t3".into(),
                at: secs(10),
                mode: InsertMode::Ripple,
            }
            .into(),
        ],
    );
    assert_eq!(code(r), "INVALID_OP");
}

/// Two branches that each nest one timeline in the other: the second to land is refused on
/// rebase, never committed as a cycle.
#[test]
fn concurrent_nesting_cannot_rebase_into_a_cycle() {
    let base = nesting();
    let mut theirs = tx(vec![nested("$n", "t1", 0, 6, "tl2", 0)]);
    theirs.tx_id = "tx-a".into();
    let theirs = fin_core::canonicalize(&base, &theirs).unwrap();
    let a = apply_tx(&base, &theirs, &mut MemIds::after(&base)).unwrap();
    let c = CommittedTx {
        min_schema_version: None,
        rev: 1,
        tx: theirs,
        diff: a.diff,
        bindings: a.bindings,
        link: None,
    };
    let mut ours = tx(vec![nested("$m", "t3", 10, 2, "tl1", 0)]);
    ours.tx_id = "tx-b".into();
    let r = rebase_tx(
        &base,
        &a.project,
        &ours,
        &[c],
        &mut MemIds::after(&a.project),
    );
    let e = r.unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(e.details["reason"], "NESTED_CYCLE", "{e:?}");
}

/// A timeline removal and a concurrent nested insert of it conflict on rebase.
#[test]
fn concurrent_remove_of_a_nested_timeline_conflicts() {
    let base = nesting();
    let mut theirs = tx(vec![
        TimelineRemove {
            timeline: "tl2".into(),
        }
        .into(),
    ]);
    theirs.tx_id = "tx-a".into();
    let theirs = fin_core::canonicalize(&base, &theirs).unwrap();
    let a = apply_tx(&base, &theirs, &mut MemIds::after(&base)).unwrap();
    let c = CommittedTx {
        min_schema_version: None,
        rev: 1,
        tx: theirs,
        diff: a.diff,
        bindings: a.bindings,
        link: None,
    };
    let mut ours = tx(vec![nested("$n", "t1", 0, 6, "tl2", 0)]);
    ours.tx_id = "tx-b".into();
    let r = rebase_tx(
        &base,
        &a.project,
        &ours,
        &[c],
        &mut MemIds::after(&a.project),
    );
    let e = r.unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
}
