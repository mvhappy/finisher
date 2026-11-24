//! The seen-rev judgment (arch D41, #303; `rebase::seen`): a write is judged over the window
//! `(min(seenRev, baseRev), head]` against the records of other authors there. The entity rule
//! runs on the whole window; before the base the positions, anchors and list slots the ops name
//! are read in each op's own frame; after the base the engine's rebase is the oracle and a
//! remap is refused (`remap_conflict`).

mod common;

use common::gen4c::{TEST_SANS, asset_pin, catalog_pin, font_asset, pin, sha};
use common::moves::{slide, with_v2};
use common::*;
use fin_core::rebase::{
    Conflict, Since, Window, reasons, remap_conflict, seen_conflicts, seen_entity_conflicts,
};
use fin_core::{
    ApplyMode, AssetKind, AssetMove, AssetUpdate, BinAdd, ChangeKind, CommittedTx, DeleteMode,
    Edge, EffectAdd, FontFace, FontFile, FontFormat, FontRepin, FontUnpin, InsertMode, Interp,
    ItemBody, ItemDelete, ItemInsert, ItemMove, ItemSplit, ItemTrim, KeyframeRemove, KeyframeSet,
    MarkerAdd, MemIds, Op, ParamSet, ParamValue, Project, Rational, Resolution, Shift, TimelineAdd,
    TimelineRemove, TimelineRestore, TrackAdd, TrackKind, TrackMove, TrackRemove, TrackRestore,
    TrimMode, Tx, apply_tx, apply_tx_mode, rebase_tx,
};
use proptest::prelude::*;

/// A branch's records and the state after each (`states[rev]`). Ids are allocated as a store
/// does, never reused: an item removed and a new one never share an id.
struct Log {
    states: Vec<Project>,
    records: Vec<CommittedTx>,
    ids: MemIds,
}

impl Log {
    fn new(p: Project) -> Log {
        Log {
            ids: MemIds::after(&p),
            states: vec![p],
            records: Vec::new(),
        }
    }

    fn head(&self) -> &Project {
        self.states.last().unwrap()
    }

    /// Commits `ops` by `author` at the head; panics when they do not apply.
    fn commit(&mut self, author: &str, tx_id: &str, ops: Vec<Op>) {
        let rev = self.records.len() as u64 + 1;
        let t = mine(author, tx_id, rev - 1, ops);
        let p = self.states.last().unwrap();
        // An undo (`track.restore`) is an internal op: committed as such.
        let mode = if t.ops.iter().any(Op::is_internal) {
            ApplyMode::Internal
        } else {
            ApplyMode::Client
        };
        let a =
            apply_tx_mode(p, &t, &mut self.ids, mode).unwrap_or_else(|e| panic!("{tx_id}: {e}"));
        self.records.push(CommittedTx {
            rev,
            tx: t,
            diff: a.diff,
            bindings: a.bindings,
            link: None,
        });
        self.states.push(a.project);
    }

    /// The window of a write planned at `base` by an author who last read `seen`.
    fn window(&self, seen: u64, base: u64) -> Window<'_> {
        let (w, b) = (seen.min(base) as usize, base as usize);
        Window {
            base: &self.states[b],
            before: &self.records[w..b],
            after: &self.records[b..],
            mode: None,
        }
    }

    /// Alice's `ops`, planned at `base`, judged with `seen`.
    fn judge(&self, seen: u64, base: u64, ops: Vec<Op>) -> Option<Vec<Conflict>> {
        let t = mine("alice", "tx-mine", base, ops);
        let frame = &self.states[base as usize];
        // A put-back is an internal op (`track.restore`): applied as such.
        let mode = if t.ops.iter().any(Op::is_internal) {
            ApplyMode::Internal
        } else {
            ApplyMode::Client
        };
        let own = apply_tx_mode(frame, &t, &mut MemIds::after(frame), mode)
            .unwrap()
            .diff;
        seen_conflicts(&t, &own, &self.window(seen, base))
            .unwrap()
            .map(|c| c.into_vec())
    }
}

fn mine(author: &str, tx_id: &str, base: u64, ops: Vec<Op>) -> Tx {
    let mut t = tx(ops);
    t.tx_id = tx_id.into();
    t.author = author.into();
    t.base_rev = base;
    t
}

/// The one conflict of `all`: its op, reason and the record it names.
fn one(all: Option<Vec<Conflict>>) -> (usize, String, Option<String>) {
    let all = all.expect("a conflict");
    assert_eq!(all.len(), 1, "{all:?}");
    let c = &all[0];
    (c.op_index, c.reason.clone(), c.against_tx.clone())
}

fn since(c: &Conflict) -> Since {
    let d = c.details.as_ref().expect("details");
    serde_json::from_value(d["since"].clone()).unwrap()
}

fn overwrite(id: &str, at: i64, len: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(len),
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: Rational::zero(),
            speed: secs(1),
        },
    }
    .into()
}

fn ins(id: &str, at: i64, len: i64) -> Op {
    insert(id, "t1", secs(at), "a1", Rational::zero(), secs(len))
}

fn opacity(item: &str, v: f64) -> Op {
    ParamSet {
        item: item.into(),
        path: "opacity".into(),
        value: Some(ParamValue::Number(v)),
    }
    .into()
}

// ---- the entity rule ----

#[test]
fn other_authors_param_change_of_a_trimmed_item() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    let all = log.judge(0, 1, vec![trim("c1", Edge::End, secs(-2))]);
    let c = &all.clone().unwrap()[0];
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    let s = since(c);
    assert_eq!((s.rev, s.author.as_str()), (1, "bob"));
    assert_eq!(s.changes.len(), 1, "{s:?}");
    assert_eq!(
        (s.changes[0].id.as_str(), s.changes[0].path.as_deref()),
        ("c1", Some("opacity"))
    );
    assert!(s.shifts.is_empty());
    // Seen after it: nothing to judge.
    assert_eq!(log.judge(1, 1, vec![trim("c1", Edge::End, secs(-2))]), None);
}

#[test]
fn same_edge_since_seen() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![trim("c1", Edge::End, secs(-2))]);
    let all = log.judge(0, 1, vec![trim("c1", Edge::End, secs(-1))]);
    assert_eq!(one(all), (0, reasons::SAME_EDGE.into(), Some("b1".into())));
}

#[test]
fn own_records_are_never_judged() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "a1", vec![opacity("c1", 0.5)]);
    log.commit("alice", "a2", vec![ins("$y", 0, 3)]);
    log.commit("alice", "a3", vec![trim("c2", Edge::End, secs(-1))]);
    let ops = vec![trim("c1", Edge::End, secs(-1)), overwrite("$x", 5, 8)];
    assert_eq!(log.judge(0, 2, ops), None);
}

#[test]
fn carved_neighbour_another_author_created() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![overwrite("$y", 12, 4)]);
    // Ours, written at the base, cuts the end of bob's item: its own diff names it.
    let all = log.judge(0, 1, vec![overwrite("$x", 14, 6)]);
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

#[test]
fn used_asset_changed_passes() {
    let mut log = Log::new(with_clips(&[10]));
    let bin: Op = BinAdd {
        id: "$b".into(),
        name: "Bin".into(),
        parent: None,
    }
    .into();
    let moved: Op = AssetMove {
        asset: "a1".into(),
        bin: Some("$b".into()),
    }
    .into();
    log.commit("bob", "b1", vec![bin, moved]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 10, 5)]), None);
}

#[test]
fn created_by_our_earlier_op_is_ours() {
    let mut log = Log::new(with_clips(&[10]));
    // Bob's clip, after our base, takes the id our `$x` was bound to there.
    log.commit("bob", "b1", vec![ins("$y", 20, 5)]);
    let ops = vec![ins("$x", 10, 5), trim("$x", Edge::End, secs(-1))];
    assert_eq!(log.judge(0, 0, ops), None);
}

#[test]
fn removed_wins_and_earliest_is_named() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    log.commit("carol", "k1", vec![opacity("c1", 0.7)]);
    let ops = || vec![trim("c1", Edge::End, secs(-1))];
    assert_eq!(
        one(log.judge(0, 2, ops())),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    log.commit("dave", "d1", vec![delete("c1")]);
    assert_eq!(
        one(log.judge(0, 2, ops())),
        (0, reasons::REMOVED.into(), Some("d1".into()))
    );
}

#[test]
fn split_offset_after_a_start_trim() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let split: Op = ItemSplit {
        item: "c1".into(),
        offset: secs(3),
        id: "$r".into(),
    }
    .into();
    assert_eq!(
        one(log.judge(0, 1, vec![split])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// `Test Sans` pinned to font asset `a1`'s face; ours updates the asset to another file, which
/// moves the pin with it (`follows`).
fn pinned() -> Project {
    let p = project();
    apply(
        &p,
        vec![font_asset("$f"), pin(TEST_SANS, asset_pin("$f"), None)],
    )
    .project
}

fn font_update() -> Op {
    AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Font,
        path: "/fonts/test-2.ttf".into(),
        fingerprint: "fp-2".into(),
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: Some(FontFile {
            sha256: sha('d'),
            size: 1300,
            format: FontFormat::Ttf,
            faces: vec![FontFace {
                index: 0,
                family: "Test Sans".into(),
                weight: 400,
                italic: false,
                scripts: vec!["Latn".into()],
            }],
        }),
        lut: None,
        pins: Default::default(),
    }
    .into()
}

#[test]
fn followed_entity_removed_is_no_conflict() {
    let mut log = Log::new(pinned());
    log.commit("bob", "b1", vec![FontUnpin::new(TEST_SANS).into()]);
    assert_eq!(log.judge(0, 0, vec![font_update()]), None);
}

#[test]
fn followed_entity_same_param_is_a_conflict() {
    let mut log = Log::new(pinned());
    let repin: Op = FontRepin {
        key: TEST_SANS.into(),
        pin: catalog_pin("Test Sans", 400, &sha('e')),
    }
    .into();
    log.commit("bob", "b1", vec![repin]);
    assert_eq!(
        one(log.judge(0, 0, vec![font_update()])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

#[test]
fn put_back_track_another_author_placed_on() {
    let p = with_v2(with_clips(&[10]));
    let t3 = p.timelines[0].tracks[2].clone();
    let mut log = Log::new(p);
    log.commit(
        "bob",
        "b1",
        vec![insert("$y", "t3", secs(0), "a1", secs(0), secs(5))],
    );
    let remove: Op = TrackRemove {
        track: "t3".into(),
        with_items: true,
    }
    .into();
    log.commit("alice", "a1", vec![remove]);
    // Ours puts back `t3` as alice saw it, without bob's clip.
    let restore: Op = TrackRestore {
        track: t3,
        timeline: "tl1".into(),
        index: 2,
    }
    .into();
    assert_eq!(
        one(log.judge(0, 2, vec![restore])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

// ---- positions before the base ----

/// #350: alice read the branch at rev 0 and writes at 5 s planned at rev 1, after bob's 3 s
/// ripple insert at 0: what she saw at 5 s is at 8 s now.
#[test]
fn overwrite_at_5s_after_a_ripple_insert_is_moved() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    let all = log.judge(0, 1, vec![overwrite("$x", 5, 8)]);
    let c = &all.clone().unwrap()[0];
    assert_eq!(
        one(all),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
    let s = since(c);
    assert_eq!((s.rev, s.author.as_str()), (1, "bob"));
    assert_eq!(
        s.shifts,
        [Shift {
            track: "t1".into(),
            from: secs(0),
            by: secs(3),
            op: 0,
        }]
    );
}

/// After the base the engine is the oracle: `seen_conflicts` walks no position there, and the
/// rebased ops differ from the sent ones, which `remap_conflict` refuses whoever moved them.
#[test]
fn shift_after_base_is_moved_too() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    let ops = vec![overwrite("$x", 5, 5)];
    assert_eq!(log.judge(0, 0, ops.clone()), None);
    let t = mine("alice", "tx-mine", 0, ops);
    let (base, head) = (&log.states[0], log.head());
    let rb = rebase_tx(base, head, &t, &log.records, &mut MemIds::after(head)).unwrap();
    let all = remap_conflict(&t.tx_id, &t.ops, &rb.tx.ops, &log.records).unwrap();
    let c = all.first();
    assert_eq!(
        (c.op_index, c.reason.as_str(), c.against_tx.as_deref()),
        (0, reasons::MOVED_SINCE_SEEN, Some("b1"))
    );
    assert_eq!(since(c).author, "bob");
    // The same ops unmoved are no remap.
    assert!(remap_conflict(&t.tx_id, &t.ops, &t.ops, &log.records).is_none());
    // `Rebased.own` is the tx's diff at its base.
    let at_base = apply_tx(base, &t, &mut MemIds::after(base)).unwrap();
    assert_eq!(rb.own, at_base.diff);
}

#[test]
fn shift_behind_the_position_passes() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![trim("c2", Edge::End, secs(-2))]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 10, 2)]), None);
}

#[test]
fn append_after_another_append_passes() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 5)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 15, 5)]), None);
    log.commit("carol", "k1", vec![ins("$z", 15, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 20, 5)]), None);
    // An append with no shift (an overwrite at the end) passes too.
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![overwrite("$y", 10, 5)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 15, 5)]), None);
}

/// A ripple earlier on the track moves the end an append was written for (decided: a
/// relative address resolved at the head is refused then, one read and a retry).
#[test]
fn ripple_before_an_append_is_moved() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 13, 5)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// `rebase_anchors.rs`' `end_anchor_follows_a_shiftless_slide` before the base: the end alice
/// saw (30) is 28 now, with no shift.
#[test]
fn shiftless_slide_before_base_changes_the_anchor() {
    let mut log = Log::new(with_v2(with_clips(&[10, 10, 10])));
    log.commit("bob", "b1", vec![slide("c3", secs(-2))]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 28, 1)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Op 1 names a position after op 0's ripple insert: it is read back through op 0 first.
#[test]
fn second_op_position_is_read_in_its_own_frame() {
    // c1 [0,5) c2 [5,10) c3 [10,20); bob inserts 3 s at 10: c3 at [13,23).
    let mut log = Log::new(with_clips(&[5, 5, 10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 3)]);
    // Op 1 at 11 (c2's start after op 0) is 5 at the base: before bob's insert.
    let ops = vec![ins("$x", 0, 6), ins("$z", 11, 1)];
    assert_eq!(log.judge(0, 1, ops), None);
    // At 19 (c3's start after op 0) it is 13 at the base, which bob's insert moved.
    let all = log
        .judge(0, 1, vec![ins("$x", 0, 6), ins("$z", 19, 1)])
        .unwrap();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        (all[0].op_index, all[0].against_tx.as_deref()),
        (1, Some("b1"))
    );
}

#[test]
fn slot_in_a_list_another_author_reordered() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    let moved: Op = TrackMove {
        track: "t3".into(),
        index: 0,
    }
    .into();
    log.commit("bob", "b1", vec![moved]);
    let add: Op = TrackAdd {
        id: "$t".into(),
        timeline: "tl1".into(),
        kind: TrackKind::Video,
        index: Some(1),
        name: None,
    }
    .into();
    assert_eq!(
        one(log.judge(0, 1, vec![add])),
        (0, reasons::SAME_PARAM.into(), Some("b1".into()))
    );
}

// ---- the track end before the base ----
//
// Alice appends at the end, resolved at the head (her base); another author's record before
// it moved the end she saw at `seenRev` with no shift.

fn lift(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Lift,
    }
    .into()
}

fn strict_trim(item: &str, edge: Edge, by: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge,
        delta: secs(by),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

/// The one conflict of `all`, as [`one`], and the ids and kinds its `since.changes` name.
fn end_moved(all: Option<Vec<Conflict>>, rec: &str) -> Vec<(String, ChangeKind)> {
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some(rec.into()))
    );
    since(&c)
        .changes
        .into_iter()
        .map(|ch| (ch.id, ch.change))
        .collect()
}

/// c1 [0,10) c2 [10,20); bob lifts c2: the end alice saw (20) is 10 now, with no shift.
#[test]
fn shiftless_removal_of_the_last_item_moves_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    for op in [ins("$x", 10, 5), overwrite("$x", 10, 5)] {
        let got = end_moved(log.judge(0, 1, vec![op]), "b1");
        assert_eq!(got, [("c2".into(), ChangeKind::Removed)]);
    }
    // Read after it: nothing to judge.
    assert_eq!(log.judge(1, 1, vec![ins("$x", 10, 5)]), None);
    // Its own lift only moves the frame.
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "a1", vec![lift("c2")]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 10, 5)]), None);
}

/// The last item lifted leaves the track empty: the position has an `empty` anchor.
#[test]
fn shiftless_removal_of_the_only_item_moves_the_end() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![lift("c1")]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 0, 5)]), "b1");
    assert_eq!(got, [("c1".into(), ChangeKind::Removed)]);
}

/// Bob's strict trim takes the end from 20 to 16, carol appends after it: the end alice
/// reads at her base is carol's new item, and the trim is what moved the one she saw.
#[test]
fn shiftless_trim_of_the_last_item_then_an_append_moves_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![strict_trim("c2", Edge::End, -4)]);
    // The trimmed item is the end at the base: its edge is the anchor.
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 16, 5)]), "b1");
    assert_eq!(got, [("c2".into(), ChangeKind::Updated)]);
    log.commit("carol", "k1", vec![overwrite("$y", 16, 5)]);
    let got = end_moved(log.judge(0, 2, vec![ins("$x", 21, 5)]), "b1");
    assert_eq!(got, [("c2".into(), ChangeKind::Updated)]);
    // Seen after the trim: carol's append alone passes.
    assert_eq!(log.judge(1, 2, vec![ins("$x", 21, 5)]), None);
}

/// A strict trim of an item an unchanged one follows never moved the end.
#[test]
fn shiftless_trim_before_the_last_item_passes() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![strict_trim("c1", Edge::End, -4)]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 20, 5)]), None);
}

/// Bob moves the last item to another track: the end of t1 is c1's now.
#[test]
fn last_item_moved_away_moves_the_end() {
    let mut log = Log::new(with_v2(with_clips(&[10, 10])));
    let moved: Op = ItemMove {
        item: "c2".into(),
        track: "t3".into(),
        at: secs(0),
        mode: InsertMode::Overwrite,
    }
    .into();
    log.commit("bob", "b1", vec![moved]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 10, 5)]), "b1");
    assert!(got.iter().any(|(id, _)| id == "c2"), "{got:?}");
}

/// Bob replaces the last item in one record (a lift, then a longer item where it was): the
/// end alice reads is bob's new item, and the one she saw is gone.
#[test]
fn last_item_replaced_moves_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2"), overwrite("$y", 10, 15)]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 25, 5)]), "b1");
    assert!(got.contains(&("c2".into(), ChangeKind::Removed)), "{got:?}");
}

/// Several records: bob lifts the last item, then appends; the lift is the record named.
/// After alice's own lift, bob's append alone passes.
#[test]
fn end_moved_by_an_earlier_record_of_the_window_is_named() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c2")]);
    log.commit("bob", "b2", vec![overwrite("$y", 10, 5)]);
    let got = end_moved(log.judge(0, 2, vec![ins("$x", 15, 5)]), "b1");
    assert_eq!(got, [("c2".into(), ChangeKind::Removed)]);
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("alice", "a1", vec![lift("c2")]);
    log.commit("bob", "b1", vec![overwrite("$y", 10, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 15, 5)]), None);
}

/// The limit: a lift is judged without the extent it had, so one before the last item refuses
/// an append too (refuses more, never less).
#[test]
fn lift_before_the_last_item_refuses_too() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![lift("c1")]);
    let got = end_moved(log.judge(0, 1, vec![ins("$x", 20, 5)]), "b1");
    assert_eq!(got, [("c1".into(), ChangeKind::Removed)]);
}

// ---- since: the record named and what of it met ours ----

/// Two records share a txId: the one that met ours is named by its own rev and diff.
#[test]
fn duplicate_tx_ids_name_the_record_that_met() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "dup", vec![opacity("c2", 0.5)]);
    log.commit("bob", "dup", vec![opacity("c1", 0.5)]);
    let all = log.judge(0, 0, vec![opacity("c1", 0.3)]);
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(
        one(all),
        (0, reasons::SAME_PARAM.into(), Some("dup".into()))
    );
    let s = since(&c);
    assert_eq!(s.rev, 2);
    assert!(s.changes.iter().all(|ch| ch.id == "c1"), "{:?}", s.changes);
    assert!(!s.changes.is_empty());
}

fn timeline(id: &str) -> Op {
    TimelineAdd {
        id: id.into(),
        name: "Second".into(),
        rate: secs(25),
        resolution: Resolution {
            width: 1920,
            height: 1080,
        },
    }
    .into()
}

/// Ours puts back a timeline as alice saw it; bob added a marker on it in between: the marker
/// is what `since.changes` names, though its change names no track or timeline.
#[test]
fn put_back_timeline_names_a_marker_added_on_it() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("alice", "a1", vec![timeline("$t")]);
    let tl = log.head().timelines[1].clone();
    let marker: Op = MarkerAdd {
        id: "$m".into(),
        timeline: tl.id.clone(),
        at: secs(2),
        duration: None,
        label: "intro".into(),
        color: None,
    }
    .into();
    log.commit("bob", "b1", vec![marker]);
    let remove: Op = TimelineRemove {
        timeline: tl.id.clone(),
    }
    .into();
    log.commit("alice", "a2", vec![remove]);
    let restore: Op = TimelineRestore {
        timeline: tl,
        index: 1,
    }
    .into();
    let all = log.judge(1, 3, vec![restore]);
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(one(all), (0, reasons::SAME_PARAM.into(), Some("b1".into())));
    let changes = since(&c).changes;
    assert!(
        changes.iter().any(|ch| ch.change == ChangeKind::Added),
        "{changes:?}"
    );
}

/// A remap names the first record after the base with its shifts on the op's track and its
/// changes of the entities the op names.
#[test]
fn remap_names_the_shifts_and_changes_that_met() {
    let p = with_v2(with_clips(&[10, 10]));
    let mut log = Log::new(p);
    log.commit(
        "bob",
        "b1",
        vec![
            ins("$y", 0, 3),
            insert("$z", "t3", secs(0), "a1", secs(0), secs(5)),
            opacity("c2", 0.5),
        ],
    );
    let ops = vec![opacity("c2", 0.3), overwrite("$x", 25, 5)];
    let t = mine("alice", "tx-mine", 0, ops);
    let (base, head) = (&log.states[0], log.head());
    let sent = fin_core::canonicalize(base, &t).unwrap();
    // The rebase over bob's opacity is a conflict of its own; judge the move alone.
    let moved = mine("alice", "tx-mine", 0, vec![overwrite("$x", 25, 5)]);
    let rb = rebase_tx(base, head, &moved, &log.records, &mut MemIds::after(head)).unwrap();
    let all = remap_conflict(&t.tx_id, &moved.ops, &rb.tx.ops, &log.records).unwrap();
    let s = since(all.first());
    assert_eq!(
        s.shifts,
        [Shift {
            track: "t1".into(),
            from: secs(0),
            by: secs(3),
            op: 0,
        }]
    );
    assert!(s.changes.is_empty(), "{:?}", s.changes);
    // An op that names an entity bob changed, and no position: his changes of it, his
    // shifts on the track he changed it on (`t1`), not those on `t3`.
    let mut differ = sent.ops.clone();
    differ[0] = opacity("c2", 0.4);
    let all = remap_conflict(&t.tx_id, &sent.ops, &differ, &log.records).unwrap();
    let s = since(all.first());
    assert_eq!(log.records[0].diff.shifts.len(), 2);
    assert!(s.shifts.iter().all(|s| s.track == "t1"), "{:?}", s.shifts);
    assert_eq!(s.shifts.len(), 1);
    assert!(!s.changes.is_empty());
    assert!(s.changes.iter().all(|ch| ch.id == "c2"), "{:?}", s.changes);
}

/// A stale write rebased over another author's record on another track is unchanged: no
/// remap.
#[test]
fn rebase_over_another_track_is_no_remap() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    log.commit(
        "bob",
        "b1",
        vec![insert("$y", "t3", secs(0), "a1", secs(0), secs(5))],
    );
    let t = mine("alice", "tx-mine", 0, vec![overwrite("$x", 5, 5)]);
    let (base, head) = (&log.states[0], log.head());
    let sent = fin_core::canonicalize(base, &t).unwrap();
    let rb = rebase_tx(base, head, &t, &log.records, &mut MemIds::after(head)).unwrap();
    assert_eq!(
        remap_conflict(&t.tx_id, &sent.ops, &rb.tx.ops, &log.records),
        None
    );
}

/// A position whose walk back to the base overflows is an error, never skipped: op 0 ripples
/// by a time whose denominator, with op 1's, overflows the frame mapping.
#[test]
fn overflowing_position_is_an_error() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    let t = |n: i64, d: i64| Rational::new(n, d).unwrap();
    let (p, q) = (4_294_967_291, 4_294_967_279);
    let ops = vec![
        insert("$x", "t3", secs(0), "a1", secs(0), t(p + 1, p)),
        insert("$y", "t3", t(2 * q + 1, q), "a1", secs(0), secs(1)),
    ];
    let mine = mine("alice", "tx-mine", 1, ops);
    let frame = &log.states[1];
    let own = apply_tx(frame, &mine, &mut MemIds::after(frame))
        .unwrap()
        .diff;
    let got = seen_conflicts(&mine, &own, &log.window(0, 1));
    assert_eq!(got.unwrap_err().code, "TIME_OVERFLOW");
}

// ---- review fixes (#303 Task 2) ----

const RADIUS: &str = "effects.fx1.radius";

/// c1 [0,10) from source 10 with blur `fx1`, c2 [10,20); `keys`: radius keys at these
/// item-relative times.
fn with_fx(keys: &[i64]) -> Project {
    let mut ops: Vec<Op> = vec![
        EffectAdd {
            item: "c1".into(),
            id: "$b".into(),
            kind: "blur".into(),
            at: None,
            params: Default::default(),
        }
        .into(),
    ];
    ops.extend(keys.iter().map(|at| key("c1", RADIUS, secs(*at), 1.0)));
    apply(&with_sourced(&[(10, 10), (10, 0)]), ops).project
}

fn key(item: &str, path: &str, at: Rational, v: f64) -> Op {
    KeyframeSet::timed(item, path, at, ParamValue::Number(v), Interp::Linear).into()
}

/// Bob's start trim moved every item-relative time of `c1`; alice's keyframe offset on its
/// effect was written before it.
#[test]
fn effect_keyframe_offset_after_an_unseen_start_trim() {
    let mut log = Log::new(with_fx(&[]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let all = log.judge(0, 1, vec![key("c1", RADIUS, secs(5), 3.0)]);
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(
        one(all),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
    let s = since(&c);
    assert!(
        s.changes.iter().any(|ch| ch.id == "c1" && ch.by.is_some()),
        "{s:?}"
    );
    // Seen after it: nothing to judge.
    assert_eq!(log.judge(1, 1, vec![key("c1", RADIUS, secs(5), 3.0)]), None);
}

#[test]
fn item_keyframe_offset_after_an_unseen_start_trim() {
    let mut log = Log::new(with_fx(&[]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    assert_eq!(
        one(log.judge(0, 1, vec![key("c1", "opacity", secs(5), 0.5)])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Keys at 3 and 5; bob trims 2 s from the start: at the base the key alice saw at 5 is at 3,
/// and canonicalising her time-form removal there picks it. The offset as sent is judged.
#[test]
fn time_form_keyframe_removal_is_judged_as_sent() {
    let mut log = Log::new(with_fx(&[3, 5]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(2))]);
    let unkey: Op = KeyframeRemove::timed("c1", RADIUS, secs(3)).into();
    assert_eq!(
        one(log.judge(0, 1, vec![unkey])),
        (0, reasons::CHANGED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// Bob removes the empty track `t3` and undoes it; alice, who saw neither, inserts onto it.
#[test]
fn removal_undone_since_seen_is_still_removed() {
    let p = with_v2(with_clips(&[10]));
    let t3 = p.timelines[0].tracks[2].clone();
    let mut log = Log::new(p);
    let remove: Op = TrackRemove {
        track: "t3".into(),
        with_items: true,
    }
    .into();
    log.commit("bob", "b1", vec![remove]);
    let restore: Op = TrackRestore {
        track: t3,
        timeline: "tl1".into(),
        index: 2,
    }
    .into();
    log.commit("bob", "b2", vec![restore]);
    let ins_t3 = || vec![insert("$x", "t3", secs(0), "a1", secs(0), secs(5))];
    assert_eq!(
        one(log.judge(0, 2, ins_t3())),
        (0, reasons::REMOVED.into(), Some("b1".into()))
    );
    // Seen the restore: nothing to judge.
    assert_eq!(log.judge(2, 2, ins_t3()), None);
}

/// An effect added to the last clip leaves its time: an append at the end it had passes.
#[test]
fn effect_added_to_the_last_clip_is_no_move_of_the_end() {
    let mut log = Log::new(with_clips(&[10, 10]));
    let fx: Op = EffectAdd {
        item: "c2".into(),
        id: "$b".into(),
        kind: "blur".into(),
        at: None,
        params: Default::default(),
    }
    .into();
    log.commit("bob", "b1", vec![fx]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 20, 5)]), None);
}

/// A split keeps the left part's start: an insert at it passes.
#[test]
fn split_is_no_move_of_the_start() {
    let mut log = Log::new(with_clips(&[10]));
    let split: Op = ItemSplit {
        item: "c1".into(),
        offset: secs(5),
        id: "$r".into(),
    }
    .into();
    log.commit("bob", "b1", vec![split]);
    assert_eq!(log.judge(0, 1, vec![ins("$x", 0, 3)]), None);
}

/// Bob, in one record, moves the asset into a bin and removes the destination track: the
/// insert only uses the asset, so `since` names the removal alone.
#[test]
fn removed_since_names_the_removal_only() {
    let mut log = Log::new(with_v2(with_clips(&[10])));
    let bin: Op = BinAdd {
        id: "$b".into(),
        name: "Bin".into(),
        parent: None,
    }
    .into();
    let moved: Op = AssetMove {
        asset: "a1".into(),
        bin: Some("$b".into()),
    }
    .into();
    let remove: Op = TrackRemove {
        track: "t3".into(),
        with_items: true,
    }
    .into();
    log.commit("bob", "b1", vec![bin, moved, remove]);
    // Planned before the removal: the entity rule reads the whole window.
    let all = log.judge(
        0,
        0,
        vec![insert("$x", "t3", secs(0), "a1", secs(0), secs(5))],
    );
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(one(all), (0, reasons::REMOVED.into(), Some("b1".into())));
    let ids: Vec<String> = since(&c).changes.into_iter().map(|ch| ch.id).collect();
    assert_eq!(ids, ["t3"]);
}

/// c1 [0,10) from source 10, the last item; bob's ripple trim of its start grows it to 12 and
/// records a shift ending at the new end. No item was added there: an append is moved.
#[test]
fn ripple_start_trim_of_the_last_item_is_no_append() {
    let mut log = Log::new(with_sourced(&[(10, 10)]));
    log.commit("bob", "b1", vec![trim("c1", Edge::Start, secs(-2))]);
    assert_eq!(
        one(log.judge(0, 1, vec![ins("$x", 12, 5)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
}

/// The track ends at 10: bob ripple-appends to 15, carol overwrite-appends to 20 (and the
/// other order); an append at 20 is an append after appends.
#[test]
fn mixed_appends_pass() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 10, 5)]);
    log.commit("carol", "k1", vec![overwrite("$z", 15, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 20, 5)]), None);
    let mut log = Log::new(with_clips(&[10]));
    log.commit("carol", "k1", vec![overwrite("$z", 10, 5)]);
    log.commit("bob", "b1", vec![ins("$y", 15, 5)]);
    assert_eq!(log.judge(0, 2, vec![ins("$x", 20, 5)]), None);
}

/// c1 [0,5) c2 [10,15); bob ripple-inserts [5,8), alice lifts it. Alice's next write, from a
/// cursor before bob's insert, names 5 s: bob's range was deleted there, the time is the same.
#[test]
fn deleted_address_at_the_same_time_is_moved() {
    let p = apply(&with_clips(&[5]), vec![overwrite("$c", 10, 5)]).project;
    let mut log = Log::new(p);
    log.commit("bob", "b1", vec![ins("$y", 5, 3)]);
    let y = log.records[0].bindings["$y"].clone();
    log.commit("alice", "a1", vec![lift(&y)]);
    assert_eq!(
        one(log.judge(0, 2, vec![overwrite("$x", 5, 1)])),
        (0, reasons::MOVED_SINCE_SEEN.into(), Some("b1".into()))
    );
    // Just before bob's range: untouched.
    assert_eq!(log.judge(0, 2, vec![overwrite("$x", 4, 1)]), None);
}

/// An early opacity edit, then another author's trim of the same edge: `SAME_EDGE` wins.
#[test]
fn same_edge_outranks_an_earlier_change() {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    log.commit("carol", "k1", vec![trim("c1", Edge::End, secs(-2))]);
    assert_eq!(
        one(log.judge(0, 2, vec![trim("c1", Edge::End, secs(-1))])),
        (0, reasons::SAME_EDGE.into(), Some("k1".into()))
    );
}

/// The store's fresh apply of alice's insert onto `t2` failed (bob removed it): the failed
/// op's named footprint is judged without replaying it, under its own index.
#[test]
fn failed_op_is_judged_by_what_it_names() {
    let mut log = Log::new(with_clips(&[10]));
    let remove: Op = TrackRemove {
        track: "t2".into(),
        with_items: true,
    }
    .into();
    log.commit("bob", "b1", vec![remove]);
    let t = mine(
        "alice",
        "tx-mine",
        1,
        vec![
            opacity("c1", 0.5),
            insert("$x", "t2", secs(0), "a1", secs(0), secs(5)),
        ],
    );
    let all = seen_entity_conflicts(&t, 1, &log.window(0, 1))
        .unwrap()
        .expect("a conflict")
        .into_vec();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(
        (
            all[0].op_index,
            all[0].reason.as_str(),
            all[0].against_tx.as_deref()
        ),
        (1, reasons::REMOVED, Some("b1"))
    );
    // Seen the removal: nothing to judge.
    assert_eq!(
        seen_entity_conflicts(&t, 1, &log.window(1, 1)).unwrap(),
        None
    );
}

/// An internal batch made only of client op variants (a literal-id `asset.add` and an
/// insert) is replayed in the mode the store applied it in (`Window::mode`), not the one its
/// ops suggest.
#[test]
fn window_mode_is_the_apply_mode() {
    let mut log = Log::new(with_clips(&[10]));
    log.commit("bob", "b1", vec![ins("$y", 0, 3)]);
    let t = mine(
        "alice",
        "tx-mine",
        1,
        vec![av_asset("a9", secs(10)), ins("$x", 13, 2)],
    );
    let frame = &log.states[1];
    let own = apply_tx_mode(frame, &t, &mut MemIds::after(frame), ApplyMode::Internal)
        .unwrap()
        .diff;
    let mut w = log.window(0, 1);
    assert!(seen_conflicts(&t, &own, &w).is_err());
    w.mode = Some(ApplyMode::Internal);
    let all = seen_conflicts(&t, &own, &w).unwrap().unwrap().into_vec();
    assert_eq!(
        (all[0].op_index, all[0].reason.as_str()),
        (1, reasons::MOVED_SINCE_SEEN)
    );
}

// ---- properties ----

mod props {
    use super::*;
    use common::gen4c::{G, Shape, World, base4c, g_edit, shape};

    /// Commits each realisable abstract op as one record, by `authors[i % len]`.
    fn history(base: &Project, gs: &[G], authors: &[&str]) -> Log {
        let mut log = Log::new(base.clone());
        for (i, g) in gs.iter().enumerate() {
            let state = log.head().clone();
            let mut w = World::new(&state, MemIds::after(&state), false);
            let Some(op) = w.realise(g) else { continue };
            let author = authors[i % authors.len()];
            let t = mine(author, "probe", 0, vec![op.clone()]);
            if apply_tx(&state, &t, &mut MemIds::after(&state)).is_ok() {
                log.commit(author, &format!("r{i}"), vec![op]);
            }
        }
        log
    }

    /// `mine` realised at `base` by `author`, judged with `seen`: `None` expected, unless
    /// `any` (then only no error).
    fn judged(
        log: &Log,
        author: &str,
        (seen, base): (u64, u64),
        mine_gs: &[G],
        any: bool,
    ) -> Result<(), TestCaseError> {
        let frame = &log.states[base as usize];
        let mut w = World::new(frame, MemIds::after(frame), false);
        let ops = w.run(mine_gs);
        if ops.is_empty() {
            return Ok(());
        }
        let t = super::mine(author, "tx-mine", base, ops);
        let Ok(own) = apply_tx(frame, &t, &mut MemIds::after(frame)) else {
            return Ok(());
        };
        let got = seen_conflicts(&t, &own.diff, &log.window(seen, base));
        prop_assert!(got.is_ok(), "{got:?}");
        prop_assert!(any || got.unwrap().is_none());
        Ok(())
    }

    fn case() -> impl Strategy<Value = (Shape, Vec<G>, Vec<G>, u64, u64)> {
        (
            shape(),
            prop::collection::vec(g_edit(), 0..6),
            prop::collection::vec(g_edit(), 1..3),
            any::<u64>(),
            any::<u64>(),
        )
    }

    proptest! {
        #![proptest_config(prop_config(48))]
        /// A single-author history never refuses its author, whatever it read.
        #[test]
        fn single_author_history_is_never_judged((s, gs, ours, a, b) in case()) {
            let log = history(&base4c(&s), &gs, &["alice"]);
            let n = log.records.len() as u64 + 1;
            judged(&log, "alice", (a % n, b % n), &ours, false)?;
        }

        /// A window that holds no record of another author is never a conflict.
        #[test]
        fn window_without_other_authors_is_none((s, gs, ours, a, b) in case()) {
            let log = history(&base4c(&s), &gs, &["alice", "bob"]);
            let last_bob = log
                .records
                .iter()
                .filter(|c| c.tx.author == "bob")
                .map(|c| c.rev)
                .max()
                .unwrap_or(0);
            let n = log.records.len() as u64 + 1;
            // seen and base at or after bob's last record.
            let span = n - last_bob;
            let (seen, base) = (last_bob + a % span, last_bob + b % span);
            judged(&log, "alice", (seen, base), &ours, false)?;
        }

        /// Any history of two authors is judged without an error (every record and our ops
        /// are read: footprints, frames, anchors, slots).
        #[test]
        fn mixed_history_is_judged_without_error((s, gs, ours, a, b) in case()) {
            let log = history(&base4c(&s), &gs, &["bob", "alice"]);
            let n = log.records.len() as u64 + 1;
            judged(&log, "alice", (a % n, b % n), &ours, true)?;
        }
    }
}
