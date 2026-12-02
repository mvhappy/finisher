//! Merge through the store (plan 4B Task 13): `merge` records appended in one transaction,
//! conflicts listed in full, `--skip-conflicting`, retries and re-merges, crashes, dry runs on
//! a follower, merging both ways, undoing a merge unit, and followers applying a merge, a
//! prefix of it first; merges limited by `include` and `sourceUpTo`, and the review plan
//! (plan 5E Task 3).

use crate::integration_support;

use std::fs;
use std::path::PathBuf;

use fin_core::branch::BranchState;
use fin_core::history::EntryStatus;
use fin_core::{
    CommittedTx, CoreError, Edge, Link, LogPos, Op, Project, Rational, SCHEMA_VERSION, Tx,
    VideoInfo, apply_committed,
};
use fin_store::{
    BranchCreate, DropReq, HistoryReq, MAIN, MergeReport, MergeReq, ReviewPlan, Store, StoreError,
};
use integration_support as is;
use rusqlite::Connection;
use tempfile::TempDir;

use fin_core::history::stack_key;

/// Another writer than the person `alice`: an agent session, a stack of its own (arch D44). The
/// project's setup is written by the system, on no person's stack.
const BOB: &str = "agent:editor:bob";
const SETUP: &str = "system:setup";

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

struct Env {
    _tmp: TempDir,
    data: PathBuf,
    dir: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    Env {
        data: tmp.path().join("server-data"),
        dir: tmp.path().join("p"),
        _tmp: tmp,
    }
}

fn asset() -> Op {
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(600),
        Some(VideoInfo {
            width: 1920,
            height: 1080,
            rate: secs(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

/// `id` for `t`'s store: `c1` → `c1_<t>` (spec 4 §4.9.1).
fn id(t: &str, base: &str) -> String {
    format!("{base}_{t}")
}

/// A clip of the asset `a1` the store tagged `t` minted.
fn insert(t: &str, id: &str, at: i64, duration: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: self::id(t, "a1"),
            source_in: secs(0),
            speed: fin_core::Rational::from_int(1),
        },
    }
    .into()
}

/// `item.delete` of the clip `clip` the store tagged `t` minted.
fn delete(t: &str, clip: &str) -> Op {
    fin_core::ItemDelete {
        item: id(t, clip),
        mode: fin_core::DeleteMode::Ripple,
    }
    .into()
}

/// `item.trim` of the end of the clip `clip` the store tagged `t` minted.
fn trim(t: &str, clip: &str, delta: i64) -> Op {
    fin_core::ItemTrim {
        item: id(t, clip),
        edge: Edge::End,
        delta: secs(delta),
        mode: fin_core::TrimMode::Ripple,
        alone: false,
    }
    .into()
}

fn edit(s: &mut Store, branch: &str, id: &str, author: &str, ops: Vec<Op>) -> CommittedTx {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: author.into(),
        branch: branch.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    })
    .unwrap()
}

fn req(id: &str, from: &str, into: &str) -> MergeReq {
    MergeReq {
        tx_id: id.into(),
        author: "carol".into(),
        from: from.into(),
        into: into.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    }
}

fn merge(s: &mut Store, id: &str, from: &str, into: &str) -> MergeReport {
    s.merge(req(id, from, into)).unwrap()
}

fn code(e: StoreError) -> CoreError {
    e.into()
}

fn state(s: &Store, branch: &str) -> Project {
    s.snapshot(branch).unwrap().1
}

fn starts(p: &Project) -> Vec<(String, Rational)> {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .map(|c| (c.id.clone(), c.start))
        .collect()
}

fn at(t: &str, list: &[(&str, i64)]) -> Vec<(String, Rational)> {
    list.iter().map(|(c, s)| (id(t, c), secs(*s))).collect()
}

/// Everything a write could leave behind, for "nothing was written" checks.
fn rows(s: &Store) -> Vec<String> {
    let c = Connection::open(s.db_path()).unwrap();
    let mut out = vec![];
    for q in [
        "SELECT branch || ':' || seq || ':' || tx_id FROM txs ORDER BY branch, seq",
        "SELECT branch || ':' || seq FROM snapshots ORDER BY branch, seq",
        "SELECT tag || ':' || kind || '=' || next FROM id_counters ORDER BY tag, kind",
        "SELECT tx_id || ':' || kind || ':' || coalesce(merge_id, '') FROM record_links ORDER BY tx_id",
    ] {
        let mut stmt = c.prepare(q).unwrap();
        let r = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        out.extend(r.map(Result::unwrap));
    }
    out
}

/// Main at rev 2: the asset `a1`, then `c1` [0,10), `c2` [10,20), `c3` [20,30) (each with the
/// store's tag).
fn setup(s: &mut Store) {
    edit(s, MAIN, "s1", SETUP, vec![asset()]);
    let t = is::tag(s);
    let clips = vec![
        insert(&t, "$x", 0, 10),
        insert(&t, "$y", 10, 10),
        insert(&t, "$z", 20, 10),
    ];
    edit(s, MAIN, "s2", SETUP, clips);
}

/// `br1` ("feature", tagged as the store mints it) forked from main at its head.
fn branch(s: &mut Store) {
    s.create_branch(BranchCreate {
        tx_id: "b1".into(),
        author: "alice".into(),
        name: Some("feature".into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
}

fn project(e: &Env) -> Store {
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    setup(&mut s);
    branch(&mut s);
    s
}

fn tx_ids(c: &[CommittedTx]) -> Vec<&str> {
    c.iter().map(|c| c.tx.tx_id.as_str()).collect()
}

#[test]
fn merge_child_without_target_edits_applies_all() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, &br1, "e2", "alice", vec![trim(&t, "c1", -1)]);
    edit(&mut s, &br1, "e3", BOB, vec![delete(&t, "c2")]);
    let r = merge(&mut s, "m", "feature", MAIN);
    assert_eq!(r.merged, ["e1", "e2", "e3"]);
    assert!(r.skipped.is_empty() && r.excluded.is_empty() && !r.dry_run);
    assert_eq!(
        r.source_state,
        BranchState::Merged,
        "nothing of br1 is left"
    );
    assert_eq!(state(&s, MAIN), state(&s, &br1));
    // The setup's two records, then the three merged (the branch record is br1's own first
    // record since U2 stage 2, not main's).
    assert_eq!(s.head(MAIN), 2 + 3);
    let v = s.verify();
    assert!(v.ok, "{v:?}");
}

#[test]
fn merge_rebases_over_target_edits_on_same_track() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    // br1 appends P at 30; main inserts W (5 s) at 0, so P lands at 35, keeping its id.
    let p = edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, MAIN, "t1", BOB, vec![insert(&t, "$w", 0, 5)]);
    let r = merge(&mut s, "m", &br1, MAIN);
    let c = &r.committed[0];
    assert_eq!(c.bindings, p.bindings);
    let Op::ItemInsert(i) = &c.tx.ops[0] else {
        panic!("{:?}", c.tx.ops)
    };
    assert_eq!(i.at, secs(35));
    assert_eq!(
        starts(&state(&s, MAIN)),
        at(
            &t,
            &[("c5", 0), ("c1", 5), ("c2", 15), ("c3", 25), ("c4", 35)]
        )
    );
}

#[test]
fn merge_conflict_returns_full_list_and_commits_nothing() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![trim(&t, "c3", -2)]);
    edit(&mut s, &br1, "e2", "alice", vec![trim(&t, "c2", -1)]);
    edit(&mut s, &br1, "e3", "alice", vec![insert(&t, "$p", 0, 1)]);
    edit(&mut s, MAIN, "t1", BOB, vec![delete(&t, "c3")]);
    edit(&mut s, MAIN, "t2", BOB, vec![delete(&t, "c2")]);
    let before = rows(&s);
    let err = code(s.merge(req("m", &br1, MAIN)).unwrap_err());
    assert_eq!(err.code, "CONFLICT");
    let all: Vec<(&str, &str, Option<&str>)> = err.details["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["txId"].as_str().unwrap(),
                c["reason"].as_str().unwrap(),
                c["againstTx"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        all,
        [("e1", "REMOVED", Some("t1")), ("e2", "REMOVED", Some("t2"))]
    );
    // The 4A detail fields come from the first conflict.
    assert_eq!(err.details["txId"], "e1");
    assert_eq!(rows(&s), before, "nothing written");
}

#[test]
fn skip_conflicting_merges_rest_and_reoffers_skipped() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(
        &mut s,
        &br1,
        "e1",
        "alice",
        vec![trim(&t, "c3", -2), insert(&t, "$p", 28, 2)],
    );
    edit(&mut s, &br1, "e2", "alice", vec![trim(&t, "c4", -1)]);
    edit(&mut s, &br1, "e3", "alice", vec![delete(&t, "c1")]);
    edit(&mut s, MAIN, "t1", BOB, vec![delete(&t, "c3")]);
    let r = s
        .merge(MergeReq {
            skip_conflicting: true,
            ..req("m", &br1, MAIN)
        })
        .unwrap();
    assert_eq!(r.merged, ["e3"]);
    let skipped: Vec<(&str, &str)> = r
        .skipped
        .iter()
        .map(|c| (c.tx_id.as_str(), c.reason.as_str()))
        .collect();
    assert_eq!(skipped, [("e1", "REMOVED"), ("e2", "DEPENDS_ON_SKIPPED")]);
    assert_eq!(starts(&state(&s, MAIN)), at(&t, &[("c2", 0)]));
    // A later merge offers the skipped records again (and only them).
    let err = code(s.merge(req("m2", &br1, MAIN)).unwrap_err());
    let again: Vec<&str> = err.details["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["txId"].as_str().unwrap())
        .collect();
    assert_eq!(again, ["e1", "e2"]);
}

#[test]
fn merge_records_share_merge_id_and_txids_are_derived() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, &br1, "e2", BOB, vec![insert(&t, "$q", 32, 2)]);
    let r = merge(&mut s, "m", &br1, MAIN);
    assert_eq!(r.merge_id, "m");
    assert_eq!(tx_ids(&r.committed), ["m-1", "m-2"]);
    // Each record names the source head it merged (format 4 `sourceAt`): br1's branch record
    // at 3 (forkSeq 2 + 1), then e1 and e2.
    let source_head = s.head(&br1);
    assert_eq!(source_head, 5);
    let source_hash: String = Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
            rusqlite::params![br1, source_head as i64],
            |r| r.get(0),
        )
        .unwrap();
    for (c, origin) in r.committed.iter().zip(["e1", "e2"]) {
        assert_eq!(
            c.link.as_deref(),
            Some(&Link::Merge {
                merge_id: "m".into(),
                from: br1.clone(),
                origin: origin.into(),
                source_at: Some(LogPos {
                    seq: source_head,
                    hash: source_hash.clone(),
                }),
            })
        );
        assert_eq!(
            (c.tx.author.as_str(), c.tx.branch.as_str()),
            ("carol", MAIN)
        );
    }
    // Main was at 2 (no branch record on it since U2 stage 2).
    assert_eq!(s.ops_since(MAIN, 2).unwrap(), r.committed);
    assert!(rows(&s).contains(&"m-2:merge:m".to_string()));
    // The group is one unit of the merging author on the target.
    let st = s.undo_stacks(MAIN, &stack_key("carol")).unwrap();
    assert_eq!(st.undo.len(), 1);
    assert_eq!(st.undo[0].records, ["m-1", "m-2"]);
}

#[test]
fn merge_retry_same_merge_id_is_idempotent() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    let h = |c: char| Some(format!("blake3:{}", c.to_string().repeat(64)));
    let first = s
        .merge(MergeReq {
            args_hash: h('a'),
            ..req("m", &br1, MAIN)
        })
        .unwrap();
    assert_eq!(first.committed[0].tx.args_hash, h('a'));
    let before = rows(&s);
    // The retry answers from the log, also as a dry run, and writes nothing.
    for dry_run in [false, true] {
        let again = s
            .merge(MergeReq {
                dry_run,
                args_hash: h('a'),
                ..req("m", &br1, MAIN)
            })
            .unwrap();
        assert_eq!(again, first);
    }
    assert_eq!(rows(&s), before);
    let err = code(
        s.merge(MergeReq {
            args_hash: h('b'),
            ..req("m", &br1, MAIN)
        })
        .unwrap_err(),
    );
    assert_eq!(err.code, "IDEM_KEY_REUSED");
    // A new mergeId with nothing left merges nothing.
    let none = merge(&mut s, "m2", &br1, MAIN);
    assert!(none.committed.is_empty() && none.merged.is_empty());
    assert_eq!(rows(&s), before);
    // A mergeId that is a record's txId, or whose `<id>-1` is, is refused.
    for key in ["e1", "b1"] {
        let err = code(s.merge(req(key, &br1, MAIN)).unwrap_err());
        assert_eq!(err.code, "IDEM_KEY_REUSED", "{key}");
    }
    edit(&mut s, &br1, "x-1", "alice", vec![insert(&t, "$q", 32, 1)]);
    edit(&mut s, &br1, "y-2", "alice", vec![insert(&t, "$r", 33, 1)]);
    let err = code(s.merge(req("x", &br1, MAIN)).unwrap_err());
    assert_eq!(err.code, "IDEM_KEY_REUSED", "x-1 holds an edit");
    let err = code(s.merge(req("y", &br1, MAIN)).unwrap_err());
    assert_eq!(err.code, "IDEM_KEY_REUSED", "y-2 would be written");
    assert_eq!(err.details["txId"], "y-2");
    assert_eq!(
        code(s.merge(req(" ", &br1, MAIN)).unwrap_err()).code,
        "INVALID_OP"
    );
    assert_eq!(
        code(s.merge(req("z", &br1, &br1)).unwrap_err()).code,
        "INVALID_OP"
    );
    assert_eq!(
        code(s.merge(req("z", "nope", MAIN)).unwrap_err()).code,
        "BRANCH_NOT_FOUND"
    );
}

#[test]
fn merge_is_all_or_nothing_on_crash() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, &br1, "e2", "alice", vec![insert(&t, "$q", 32, 2)]);
    edit(&mut s, &br1, "e3", "alice", vec![delete(&t, "c1")]);
    let before = rows(&s);
    let main_before = state(&s, MAIN);
    s.fail_next_commit_after_apply();
    let err = code(s.merge(req("m", &br1, MAIN)).unwrap_err());
    assert_eq!(err.code, "TEST_FAULT");
    assert_eq!(rows(&s), before, "no prefix of the merge is kept");
    assert_eq!(state(&s, MAIN), main_before);
    // A reopened store sees nothing either, and the retry merges all three.
    drop(s);
    let mut s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(rows(&s), before);
    let r = merge(&mut s, "m", &br1, MAIN);
    assert_eq!(r.merged, ["e1", "e2", "e3"]);
    assert_eq!(state(&s, MAIN), state(&s, &br1));
}

#[test]
fn update_branch_from_main() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, MAIN, "t1", BOB, vec![insert(&t, "$w", 0, 5)]);
    edit(&mut s, &br1, "e1", "alice", vec![trim(&t, "c3", -2)]);
    let r = merge(&mut s, "m", MAIN, "feature");
    assert_eq!(r.merged, ["t1"]);
    assert_eq!(r.committed[0].tx.branch, br1);
    assert_eq!(
        starts(&state(&s, &br1)),
        at(&t, &[("c4", 0), ("c1", 5), ("c2", 15), ("c3", 25)])
    );
    // A merge into a descendant (br1 is main's child) drops nothing: t1 stays undoable.
    assert_eq!(
        s.undo_stacks(MAIN, &stack_key(BOB)).unwrap().undo[0].id,
        "t1"
    );
}

#[test]
fn merge_both_directions() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, MAIN, "t1", BOB, vec![insert(&t, "$w", 0, 5)]);
    edit(&mut s, &br1, "e1", "alice", vec![trim(&t, "c3", -2)]);
    merge(&mut s, "m1", MAIN, &br1);
    edit(&mut s, &br1, "e2", "alice", vec![insert(&t, "$p", 33, 1)]);
    let r = merge(&mut s, "m2", &br1, MAIN);
    assert_eq!(r.merged, ["e1", "e2"], "the copy of t1 is not merged back");
    assert_eq!(state(&s, MAIN), state(&s, &br1));
    // Each record is applied once on each branch: one clip each.
    let count = |p: &Project| p.timelines[0].tracks[0].items.len();
    assert_eq!(count(&state(&s, MAIN)), 5);
    // Nothing is left either way.
    assert!(merge(&mut s, "m3", &br1, MAIN).committed.is_empty());
    assert!(merge(&mut s, "m4", MAIN, &br1).committed.is_empty());
    let v = s.verify();
    assert!(v.ok, "{v:?}");
}

#[test]
fn merge_then_undo_of_the_merge_unit() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    let before = state(&s, MAIN);
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, &br1, "e2", "alice", vec![delete(&t, "c1")]);
    edit(&mut s, MAIN, "t1", BOB, vec![insert(&t, "$w", 30, 1)]);
    let after_t1 = state(&s, MAIN);
    merge(&mut s, "m", &br1, MAIN);
    let u = s
        .undo(HistoryReq {
            tx_id: "u1".into(),
            author: "carol".into(),
            stack: None,
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
            to: None,
            after_seq: None,
        })
        .unwrap();
    assert_eq!(u.undone, ["m"]);
    assert_eq!(state(&s, MAIN), after_t1, "the whole group undone, t1 kept");
    assert_ne!(state(&s, MAIN), before);
    // Alice's br1 stack was dropped by the merge into main (its parent).
    assert!(
        s.undo_stacks(&br1, &stack_key("alice"))
            .unwrap()
            .undo
            .is_empty()
    );
}

#[test]
fn merge_dry_run_on_follower_plans() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, MAIN, "t1", BOB, vec![insert(&t, "$w", 0, 5)]);
    let before = rows(&s);
    let dry = |r: MergeReq| MergeReq { dry_run: true, ..r };
    let planned = s.merge(dry(req("m", &br1, MAIN))).unwrap();
    assert!(planned.dry_run);
    assert_eq!(planned.merged, ["e1"]);
    assert_eq!(rows(&s), before);
    let mut f = Store::open(&e.data, &e.dir).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    f.acquire_for_test(MAIN);
    assert!(f.read_only_for(MAIN).is_some());
    let on_f = f.merge(dry(req("m", &br1, MAIN))).unwrap();
    assert_eq!(on_f.committed, planned.committed);
    assert_eq!(rows(&f), before);
    assert_eq!(
        code(f.merge(req("m", &br1, MAIN)).unwrap_err()).code,
        "PROJECT_READ_ONLY"
    );
    let real = merge(&mut s, "m", &br1, MAIN);
    assert_eq!(real.committed, planned.committed);
    assert!(!real.dry_run);
}

#[test]
fn follower_applies_partial_merge_prefix() {
    let e = is::env();
    let mut a = e.create("a");
    let mut b = e.open("b");
    setup(&mut a);
    branch(&mut a);
    let t = is::tag(&a);
    let br1 = id(&t, "br1");
    edit(&mut a, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut a, &br1, "e2", "alice", vec![insert(&t, "$q", 32, 2)]);
    edit(&mut a, &br1, "e3", "alice", vec![delete(&t, "c1")]);
    e.flush(&mut a);
    e.poll(&mut b);
    assert_eq!(b.head(MAIN), a.head(MAIN));
    let pre = a.head(MAIN);
    let pre_state = state(&a, MAIN);

    // Two records per segment: the three merge records span two segments.
    fin_store::segment::set_max_records_for_test(2);
    let r = merge(&mut a, "m", &br1, MAIN);
    assert_eq!(r.committed.len(), 3);
    e.flush(&mut a);
    let segs = is::segments(&e.dir);
    let (last_path, last_name, _) = segs.last().unwrap();
    assert_eq!(last_name.first_seq(), pre + 3, "the third record alone");
    let held = e.root.join("held.fseg");
    fs::rename(last_path, &held).unwrap();

    // The follower applies the prefix it has: two of the three copies.
    e.poll(&mut b);
    assert_eq!(b.head(MAIN), pre + 2);
    let mut expect = pre_state;
    for c in &r.committed[..2] {
        expect = apply_committed(&expect, &c.tx, &c.bindings)
            .unwrap()
            .project;
    }
    assert_eq!(state(&b, MAIN), expect);
    assert_eq!(b.ops_since(MAIN, pre).unwrap(), r.committed[..2]);

    // The rest arrives: the same state as the leader's.
    fs::rename(&held, last_path).unwrap();
    e.poll(&mut b);
    assert_eq!(b.head(MAIN), a.head(MAIN));
    assert_eq!(state(&b, MAIN), state(&a, MAIN));
    let v = b.verify();
    assert!(v.ok, "{v:?}");
}

#[test]
fn merges_replay_identically_on_follower() {
    let e = is::env();
    let mut a = e.create("a");
    let mut b = e.open("b");
    setup(&mut a);
    branch(&mut a);
    let t = is::tag(&a);
    let br1 = id(&t, "br1");
    edit(&mut a, MAIN, "t1", BOB, vec![insert(&t, "$w", 0, 5)]);
    edit(&mut a, &br1, "e1", "alice", vec![trim(&t, "c3", -2)]);
    merge(&mut a, "m1", MAIN, &br1);
    edit(&mut a, &br1, "e2", "alice", vec![insert(&t, "$p", 33, 1)]);
    merge(&mut a, "m2", &br1, MAIN);
    e.flush(&mut a);
    e.poll(&mut b);
    for br in [MAIN, br1.as_str()] {
        assert_eq!(b.head(br), a.head(br), "{br}");
        assert_eq!(state(&b, br), state(&a, br), "{br}");
        assert_eq!(
            b.ops_since(br, 0).unwrap(),
            a.ops_since(br, 0).unwrap(),
            "{br}"
        );
    }
    assert_eq!(
        b.undo_stacks(MAIN, &stack_key("carol")).unwrap(),
        a.undo_stacks(MAIN, &stack_key("carol")).unwrap()
    );
    // A follower's dry run of another merge plans what the leader commits.
    edit(&mut a, &br1, "e3", "alice", vec![delete(&t, "c1")]);
    e.flush(&mut a);
    e.poll(&mut b);
    let planned = b
        .merge(MergeReq {
            dry_run: true,
            ..req("m3", &br1, MAIN)
        })
        .unwrap();
    let real = merge(&mut a, "m3", &br1, MAIN);
    assert_eq!(planned.committed, real.committed);
    let v = b.verify();
    assert!(v.ok, "{v:?}");
}

fn new_branch(s: &mut Store, key: &str, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: key.into(),
        author: "alice".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

fn branch_state(s: &Store, id: &str) -> BranchState {
    s.branches(true)
        .unwrap()
        .into_iter()
        .find(|b| b.id == id)
        .unwrap()
        .state
}

#[test]
fn transitive_merge_and_merged_state() {
    // br2 → br1 → main brings br2's clip and br1's trim of it (Decision 34); both branches
    // are merged then, br2 through br1.
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    let br2 = new_branch(&mut s, "b2", "other");
    edit(&mut s, &br2, "e1", BOB, vec![insert(&t, "$p", 30, 5)]);
    merge(&mut s, "ma", &br2, &br1);
    assert_eq!(branch_state(&s, &br2), BranchState::Merged);
    edit(&mut s, &br1, "e2", "alice", vec![trim(&t, "c4", -1)]);
    let r = merge(&mut s, "mb", &br1, MAIN);
    assert_eq!(r.merged, ["ma-1", "e2"]);
    assert_eq!(r.source_state, BranchState::Merged);
    assert_eq!(state(&s, MAIN), state(&s, &br1));
    assert_eq!(branch_state(&s, &br2), BranchState::Merged);
    // A merge into br1 gives it something to merge on: active again, merged once it does.
    let br3 = new_branch(&mut s, "b3", "third");
    edit(&mut s, &br3, "e3", BOB, vec![insert(&t, "$q", 0, 1)]);
    merge(&mut s, "mc", &br3, &br1);
    assert_eq!(branch_state(&s, &br1), BranchState::Active);
    merge(&mut s, "md", &br1, MAIN);
    assert_eq!(branch_state(&s, &br1), BranchState::Merged);
    assert_eq!(state(&s, MAIN), state(&s, &br1));
    // An update from main into a merged branch copies nothing that is left to merge back.
    edit(&mut s, MAIN, "t1", "carol", vec![delete(&t, "c1")]);
    merge(&mut s, "me", MAIN, &br1);
    assert_eq!(branch_state(&s, &br1), BranchState::Merged);
    let v = s.verify();
    assert!(v.ok, "{v:?}");
}

#[test]
fn txid_equal_to_a_merge_id_is_refused() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 1)]);
    merge(&mut s, "m", &br1, MAIN);
    let before = rows(&s);
    let base = s.head(MAIN);
    let err = code(
        s.commit(Tx {
            tx_id: "m".into(),
            author: "carol".into(),
            branch: MAIN.into(),
            base_rev: base,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![insert(&t, "$q", 0, 1)],
        })
        .unwrap_err(),
    );
    assert_eq!(
        (err.code.as_str(), err.details["mergeId"].as_str()),
        ("IDEM_KEY_REUSED", Some("m"))
    );
    let hist = HistoryReq {
        tx_id: "m".into(),
        author: "carol".into(),
        stack: None,
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    };
    assert_eq!(
        code(s.undo(hist.clone()).unwrap_err()).code,
        "IDEM_KEY_REUSED"
    );
    assert_eq!(code(s.redo(hist).unwrap_err()).code, "IDEM_KEY_REUSED");
    let err = code(
        s.create_branch(BranchCreate {
            tx_id: "m".into(),
            author: "alice".into(),
            name: Some("x".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap_err(),
    );
    assert_eq!(err.code, "IDEM_KEY_REUSED");
    assert_eq!(rows(&s), before);
    // The merge unit stays one unit: undo takes the group.
    let u = s
        .undo(HistoryReq {
            tx_id: "u1".into(),
            author: "carol".into(),
            stack: None,
            branch: MAIN.into(),
            dry_run: false,
            args_hash: None,
            to: None,
            after_seq: None,
        })
        .unwrap();
    assert_eq!(u.undone, ["m"]);
}

#[test]
fn empty_merge_leaves_no_trace() {
    // Nothing to merge writes nothing, so the same key merges what arrives later.
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    let before = rows(&s);
    assert!(merge(&mut s, "k", &br1, MAIN).committed.is_empty());
    assert_eq!(rows(&s), before);
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 1)]);
    assert_eq!(merge(&mut s, "k", &br1, MAIN).merged, ["e1"]);
}

/// [`req`] limited to `include` (origin roots) and `up_to`.
fn limited(
    id: &str,
    from: &str,
    into: &str,
    include: Option<&[&str]>,
    up_to: Option<u64>,
) -> MergeReq {
    MergeReq {
        include: include.map(|i| i.iter().map(|t| t.to_string()).collect()),
        source_up_to: up_to,
        ..req(id, from, into)
    }
}

fn origins_with(plan: &ReviewPlan, status: EntryStatus) -> Vec<&str> {
    plan.entries
        .iter()
        .filter(|e| e.status == status)
        .map(|e| e.origin.as_str())
        .collect()
}

fn statuses(plan: &ReviewPlan) -> Vec<(&str, EntryStatus)> {
    plan.entries
        .iter()
        .map(|e| (e.tx_id.as_str(), e.status))
        .collect()
}

#[test]
fn include_and_up_to_limit_a_store_merge() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    let e2 = edit(&mut s, &br1, "e2", "alice", vec![delete(&t, "c1")]);
    edit(&mut s, &br1, "e3", "alice", vec![delete(&t, "c3")]);
    let r = s
        .merge(limited("m", &br1, MAIN, Some(&["e1", "e3"]), Some(e2.rev)))
        .unwrap();
    assert_eq!(r.merged, ["e1"]);
    assert_eq!(r.not_included, ["e2", "e3"]);
    assert_eq!(r.source_state, BranchState::Active);
    // An empty include merges nothing and writes nothing.
    let before = rows(&s);
    let none = s.merge(limited("m2", &br1, MAIN, Some(&[]), None)).unwrap();
    assert!(none.committed.is_empty() && none.merged.is_empty());
    assert_eq!(none.not_included, ["e2", "e3"]);
    assert_eq!(rows(&s), before);
    // Too many ids is refused before anything is read.
    let many: Vec<String> = (0..=fin_core::history::MAX_INCLUDE)
        .map(|n| format!("t{n}"))
        .collect();
    let err = code(
        s.merge(MergeReq {
            include: Some(many),
            ..req("m3", &br1, MAIN)
        })
        .unwrap_err(),
    );
    assert_eq!(
        (err.code.as_str(), &err.details["field"]),
        ("INVALID_OP", &serde_json::json!("include"))
    );
    // The report's JSON names what was left out; a plain report omits the field.
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["notIncluded"], serde_json::json!(["e2", "e3"]));
    assert!(
        serde_json::to_value(&none)
            .unwrap()
            .get("notIncluded")
            .is_some()
    );
    let plain = merge(&mut s, "m4", &br1, MAIN);
    assert!(
        serde_json::to_value(&plain)
            .unwrap()
            .get("notIncluded")
            .is_none()
    );
}

#[test]
fn commit_between_plan_and_write_not_included() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(&mut s, &br1, "e2", "alice", vec![delete(&t, "c1")]);
    let plan = s.review_plan("feature", MAIN).unwrap();
    assert_eq!(plan.source.seq, s.head(&br1));
    assert_eq!(plan.target.seq, s.head(MAIN));
    assert!(plan.source.hash.is_some() && plan.target.hash.is_some());
    let include = origins_with(&plan, EntryStatus::WillMerge);
    assert_eq!(include, ["e1", "e2"]);
    // e3 lands on the source after the review, before the merge's transaction.
    edit(&mut s, &br1, "e3", "alice", vec![delete(&t, "c3")]);
    let up_to = Some(plan.source.seq);
    let r = s
        .merge(limited("m", &br1, MAIN, Some(&include), up_to))
        .unwrap();
    assert_eq!(r.merged, ["e1", "e2"]);
    assert_eq!(r.not_included, ["e3"]);
    assert!(!r.origins.iter().any(|o| o == "e3"));
    assert!(
        state(&s, MAIN).timelines[0].tracks[0]
            .items
            .iter()
            .any(|c| c.id == id(&t, "c3"))
    );
    // Naming it does not get past the snapshot's seq either.
    let r = s
        .merge(limited("m2", &br1, MAIN, Some(&["e3"]), up_to))
        .unwrap();
    assert!(r.committed.is_empty() && r.merged.is_empty());
    assert_eq!(r.not_included, ["e3"]);
    // The heads moved: a new plan says so, by seq and hash.
    let again = s.review_plan(&br1, MAIN).unwrap();
    assert_ne!(again.source, plan.source);
    assert_ne!(again.target, plan.target);
    assert_eq!(origins_with(&again, EntryStatus::WillMerge), ["e3"]);
}

/// br1: e1 (merged before), e2 (dropped), e3 (conflicts: main deleted c2), e4 (merges),
/// e5 (trims e2's clip: depends on the dropped e2).
fn mixed(s: &mut Store) {
    let t = is::tag(s);
    let br1 = id(&t, "br1");
    edit(s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    edit(s, &br1, "e2", "alice", vec![insert(&t, "$q", 0, 2)]);
    edit(s, &br1, "e3", "alice", vec![trim(&t, "c2", -1)]);
    edit(s, &br1, "e4", "alice", vec![delete(&t, "c3")]);
    edit(s, &br1, "e5", "alice", vec![trim(&t, "c5", -1)]);
    s.merge(limited("m0", &br1, MAIN, Some(&["e1"]), None))
        .unwrap();
    s.drop(DropReq {
        tx_id: "d1".into(),
        author: "rev".into(),
        into: MAIN.into(),
        from: br1.clone(),
        drops: vec!["e2".into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    edit(s, MAIN, "t1", BOB, vec![delete(&t, "c2")]);
}

#[test]
fn plan_statuses_match_merge() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    mixed(&mut s);
    let plan = s.review_plan(&br1, MAIN).unwrap();
    assert_eq!(
        statuses(&plan),
        [
            ("e1", EntryStatus::AlreadyPresent),
            ("e2", EntryStatus::Dropped),
            ("e3", EntryStatus::Conflict),
            ("e4", EntryStatus::WillMerge),
            ("e5", EntryStatus::DependsOnSkipped),
        ]
    );
    assert!(!plan.truncated);
    let conflicts: Vec<&str> = plan.conflicts.iter().map(|c| c.tx_id.as_str()).collect();
    assert_eq!(conflicts, ["e3", "e5"]);
    assert_eq!(plan.entries[2].blame.as_deref(), Some("t1"));
    // A merge of everything with skipConflicting copies exactly the willMerge entries.
    let all: Vec<&str> = plan.entries.iter().map(|e| e.origin.as_str()).collect();
    let dry = MergeReq {
        dry_run: true,
        skip_conflicting: true,
        ..limited("m1", &br1, MAIN, Some(&all), Some(plan.source.seq))
    };
    let planned = s.merge(dry).unwrap();
    assert_eq!(planned.merged, origins_with(&plan, EntryStatus::WillMerge));
    let skipped: Vec<&str> = planned.skipped.iter().map(|c| c.tx_id.as_str()).collect();
    assert_eq!(skipped, conflicts);
    // And a merge of just the willMerge entries has no conflict and copies them.
    let will = origins_with(&plan, EntryStatus::WillMerge);
    let r = s
        .merge(limited(
            "m2",
            &br1,
            MAIN,
            Some(&will),
            Some(plan.source.seq),
        ))
        .unwrap();
    assert_eq!(r.merged, will);
    assert_eq!(r.not_included, ["e3", "e5"]);
    let after = s.review_plan(&br1, MAIN).unwrap();
    assert_eq!(
        origins_with(&after, EntryStatus::AlreadyPresent),
        ["e1", "e4"]
    );
}

#[test]
fn review_plan_on_follower() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    mixed(&mut s);
    let plan = s.review_plan(&br1, MAIN).unwrap();
    let before = rows(&s);
    let mut f = Store::open(&e.data, &e.dir).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    f.acquire_for_test(MAIN);
    assert!(f.read_only_for(MAIN).is_some());
    assert_eq!(f.review_plan("feature", MAIN).unwrap(), plan);
    assert_eq!(rows(&f), before, "a review plan writes nothing");
    let err = code(f.review_plan("nope", MAIN).unwrap_err());
    assert_eq!(err.code, "BRANCH_NOT_FOUND");
    let err = code(f.review_plan(MAIN, MAIN).unwrap_err());
    assert_eq!(err.code, "INVALID_OP");
}

#[test]
fn review_plan_truncates() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    for n in 1..=5 {
        edit(
            &mut s,
            &br1,
            &format!("e{n}"),
            "alice",
            vec![insert(&t, "$p", 30, 1)],
        );
    }
    let cut = s.review_plan_capped(&br1, MAIN, 3).unwrap();
    assert!(cut.truncated);
    let ids: Vec<&str> = cut.entries.iter().map(|e| e.tx_id.as_str()).collect();
    assert_eq!(ids, ["e1", "e2", "e3"], "the oldest");
    let whole = s.review_plan_capped(&br1, MAIN, 5).unwrap();
    assert!(!whole.truncated);
    assert_eq!(whole.entries.len(), 5);
    assert_eq!(s.review_plan(&br1, MAIN).unwrap(), whole);
    assert_eq!(fin_store::REVIEW_PLAN_MAX, 10_000);
}

/// `asset.hash` of the setup's asset `a1` (store tag `t`), as the server commits it.
fn hash(t: &str) -> Op {
    fin_core::AssetHash {
        id: id(t, "a1"),
        fingerprint: "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f".into(),
        content_hash: Some(format!("blake3:{}", "b".repeat(64))),
    }
    .into()
}

/// #639: the source records a merge leaves out because the target holds their file edit
/// (arch D40) are in the report as `present`; a retry answers from the log without them, and
/// a merge with none omits the key.
#[test]
fn a_merge_reports_the_file_edits_the_target_holds_as_present() {
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    let br1 = id(&t, "br1");
    edit(&mut s, MAIN, "h-main", "system:media", vec![hash(&t)]);
    edit(&mut s, &br1, "h-br", "system:media", vec![hash(&t)]);
    edit(&mut s, &br1, "e1", "alice", vec![insert(&t, "$p", 30, 2)]);
    let r = merge(&mut s, "m", "feature", MAIN);
    assert_eq!(r.merged, ["e1"]);
    assert_eq!(r.present, ["h-br"]);
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["present"], serde_json::json!(["h-br"]), "{v}");
    let again = merge(&mut s, "m", "feature", MAIN);
    assert!(again.present.is_empty(), "{again:?}");
    let e = env();
    let mut s = project(&e);
    let t = is::tag(&s);
    edit(
        &mut s,
        &id(&t, "br1"),
        "e1",
        "alice",
        vec![trim(&t, "c1", -1)],
    );
    let none = merge(&mut s, "m", "feature", MAIN);
    let v = serde_json::to_value(&none).unwrap();
    assert!(v.get("present").is_none(), "{v}");
}
