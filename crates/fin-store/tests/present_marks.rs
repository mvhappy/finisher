//! The merge's `present` mark through the store (#639, owner decision 2026-11-26): a merge
//! that leaves records out as already present (the target's own records hold their file facts)
//! writes a `present` record naming them, even when it copies nothing; it counts as the merge, so
//! the source derives `merged` (its undo stack dropped), on the writer, after a reopen or a
//! rebuild of the derived tables, and on a follower. A branch stuck before the mark existed
//! recovers on its next merge. A segment holding a mark is format 5, cut from the records before
//! it, so an older reader stops at it with "update needed".

use crate::integration_support;

use std::path::PathBuf;

use fin_core::branch::BranchState;
use fin_core::{CommittedTx, Link, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::segment::{self, SegError};
use fin_store::{BranchCreate, HistoryReq, MAIN, MergeReport, MergeReq, Store};
use integration_support as is;
use tempfile::TempDir;

const FP: &str = "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f";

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

fn add_asset() -> Op {
    let video = VideoInfo {
        width: 1920,
        height: 1080,
        rate: secs(30),
        display: None,
        rotation: None,
        pixel_aspect: None,
    };
    let loc = fin_core::AssetLocation::project("media/a.mov");
    fin_core::AssetAdd::media("$a", loc, secs(600), Some(video), None, FP).into()
}

/// `asset.hash` of the store's asset `a1`, as the server commits it.
fn hash(s: &Store) -> Op {
    fin_core::AssetHash {
        id: format!("a1_{}", is::tag(s)),
        fingerprint: FP.into(),
        content_hash: Some(format!("blake3:{}", "b".repeat(64))),
    }
    .into()
}

/// A clip of `a1` at `at`.
fn clip(s: &Store, at: i64) -> Op {
    fin_core::ItemInsert {
        id: "$c".into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(1),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: format!("a1_{}", is::tag(s)),
            source_in: secs(0),
            speed: secs(1),
        },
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

fn merge(s: &mut Store, id: &str, from: &str) -> MergeReport {
    s.merge(MergeReq {
        tx_id: id.into(),
        author: "carol".into(),
        from: from.into(),
        into: MAIN.into(),
        skip_conflicting: false,
        dry_run: false,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    })
    .unwrap()
}

/// The asset on `main`, then branch `feature` (`br1`) forked at its head; returns `br1`'s id.
fn setup(s: &mut Store) -> String {
    edit(s, MAIN, "s1", "system:setup", vec![add_asset()]);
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
    format!("br1_{}", is::tag(s))
}

fn state(s: &Store, id: &str) -> BranchState {
    let views = s.branches(true).unwrap();
    views.into_iter().find(|b| b.id == id).unwrap().state
}

/// The server hashed the same file on both branches.
fn hashed_on_both(s: &mut Store, br1: &str) {
    let h = hash(s);
    edit(s, MAIN, "h-main", "system:media", vec![h.clone()]);
    edit(s, br1, "h-br", "system:media", vec![h]);
}

fn undo(s: &mut Store, branch: &str, author: &str) -> Result<(), String> {
    s.undo(HistoryReq {
        tx_id: format!("u-{branch}"),
        author: author.into(),
        stack: None,
        branch: branch.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    })
    .map(|_| ())
    .map_err(|e| fin_core::CoreError::from(e).code)
}

/// A merge that copies nothing writes the mark (`<mergeId>-1`, after the source head it merged),
/// the source derives `merged` and its undo stack is dropped; a retry answers with the mark,
/// and the state holds after a reopen and a recompute of the derived tables.
#[test]
fn a_present_only_merge_marks_and_the_source_derives_merged() {
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let br1 = setup(&mut s);
    hashed_on_both(&mut s, &br1);
    assert_eq!(state(&s, &br1), BranchState::Active);
    let head = s.head(MAIN);
    let r = merge(&mut s, "m", &br1);
    assert!(r.merged.is_empty(), "{r:?}");
    assert_eq!(r.present, ["h-br"]);
    assert_eq!(r.source_state, BranchState::Merged);
    assert_eq!(r.committed.len(), 1);
    let mark = &r.committed[0];
    assert_eq!((mark.tx.tx_id.as_str(), mark.rev), ("m-1", head + 1));
    let Some(Link::Present {
        merge_id,
        from,
        present,
        source_at: Some(at),
    }) = mark.link.as_deref()
    else {
        panic!("{mark:?}");
    };
    assert_eq!(
        (merge_id.as_str(), from, present.as_slice()),
        ("m", &br1, &["h-br".to_string()][..])
    );
    assert_eq!(at.seq, s.head(&br1));
    assert_eq!(
        undo(&mut s, &br1, "system:media"),
        Err("NOTHING_TO_UNDO".into())
    );
    let again = merge(&mut s, "m", &br1);
    assert_eq!(again.committed, r.committed);
    assert_eq!(s.head(MAIN), head + 1);
    let v = s.verify();
    assert!(v.ok, "{v:?}");
    s.recompute_derived_for_test().unwrap();
    assert_eq!(state(&s, &br1), BranchState::Merged);
    drop(s);
    let s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(state(&s, &br1), BranchState::Merged);
}

/// A branch stuck before the mark existed: merged, then the server hashed the same file on both
/// branches (Task 15's conversion and the hash fill wrote on every live branch), which left it
/// active for good. Its next merge copies nothing new, writes the mark, and it is merged.
#[test]
fn a_branch_stuck_before_the_mark_recovers_on_its_next_merge() {
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let br1 = setup(&mut s);
    let c = clip(&s, 0);
    edit(&mut s, &br1, "e1", "alice", vec![c]);
    assert_eq!(merge(&mut s, "m0", &br1).source_state, BranchState::Merged);
    hashed_on_both(&mut s, &br1);
    // The log a pre-#639 server leaves: no record names `h-br` as merged.
    s.recompute_derived_for_test().unwrap();
    assert_eq!(state(&s, &br1), BranchState::Active);
    let r = merge(&mut s, "m1", &br1);
    assert!(r.merged.is_empty());
    assert_eq!(r.source_state, BranchState::Merged);
    s.recompute_derived_for_test().unwrap();
    assert_eq!(state(&s, &br1), BranchState::Merged);
}

/// A new edit on the source after the mark makes it active again; its merge copies it, and the
/// marked record is not offered again.
#[test]
fn an_edit_after_the_mark_reopens_and_merges() {
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let br1 = setup(&mut s);
    hashed_on_both(&mut s, &br1);
    merge(&mut s, "m", &br1);
    let c = clip(&s, 0);
    edit(&mut s, &br1, "e1", "alice", vec![c]);
    assert_eq!(state(&s, &br1), BranchState::Active);
    let r = merge(&mut s, "m2", &br1);
    assert_eq!(
        (r.merged.as_slice(), r.present.len()),
        (&["e1".to_string()][..], 0)
    );
    assert_eq!(r.committed.len(), 1, "the copy only");
    assert_eq!(r.source_state, BranchState::Merged);
}

/// Export cuts before the mark: the records before it stay in a format-4 segment an older
/// reader reads; the mark's segment is format 5, which an older reader refuses as newer
/// ("update needed", never damage), and a follower of this version reads, deriving `merged`.
#[test]
fn the_mark_is_a_format_5_segment_and_an_older_follower_stops_there() {
    let e = is::env();
    let mut a = e.create("a");
    let br1 = setup(&mut a);
    hashed_on_both(&mut a, &br1);
    merge(&mut a, "m", &br1);
    let c = clip(&a, 0);
    edit(&mut a, MAIN, "after", "alice", vec![c]);
    // One export (main's two segments, br1's one): the cut before the mark makes main's two.
    assert_eq!(e.flush(&mut a), 3);
    let segs = is::segments(&e.dir);
    let shape: Vec<((u32, u32), Vec<String>)> = segs
        .iter()
        .map(|(_, _, seg)| {
            let ids = seg
                .records
                .iter()
                .map(|r| {
                    serde_json::from_slice::<serde_json::Value>(r).unwrap()["txId"]
                        .as_str()
                        .unwrap()
                        .to_string()
                })
                .collect();
            (
                (seg.header.format_version, seg.header.min_reader_version),
                ids,
            )
        })
        .collect();
    let last = shape.last().unwrap();
    assert_eq!(last.0, (5, 5), "{shape:?}");
    assert_eq!(
        last.1,
        ["m-1", "after"],
        "the mark and what follows it: {shape:?}"
    );
    assert_eq!(shape.len(), 2, "{shape:?}");
    assert_eq!(shape[0].0, (4, 4));
    assert_eq!(shape[0].1, ["s1", "h-main"]);
    let (path, _, _) = segs.last().unwrap();
    let bytes = std::fs::read(path).unwrap();
    assert!(matches!(
        segment::decode_with_reader(&bytes, 4),
        Err(SegError::Newer { min_reader: 5 })
    ));
    assert_eq!(
        segment::decode(&bytes).unwrap().header.min_reader_version,
        5
    );
    for (p, _, _) in &segs[..segs.len() - 1] {
        segment::decode_with_reader(&std::fs::read(p).unwrap(), 4).unwrap();
    }
    // A follower of this version applies it and derives the same.
    let mut b = e.open("b");
    e.poll(&mut b);
    assert_eq!(b.head(MAIN), a.head(MAIN));
    assert_eq!(state(&b, &br1), BranchState::Merged);
}

/// A format-4 segment or pack holding a mark is damage: its label is below what the record
/// needs (#639 review).
#[test]
fn a_mark_in_a_format_4_segment_is_corrupt() {
    let e = is::env();
    let mut a = e.create("a");
    let br1 = setup(&mut a);
    hashed_on_both(&mut a, &br1);
    merge(&mut a, "m", &br1);
    e.flush(&mut a);
    let segs = is::segments(&e.dir);
    let (_, _, seg) = segs.last().unwrap();
    let mut header = seg.header.clone();
    (header.format_version, header.min_reader_version) = (4, 4);
    let recs: Vec<&[u8]> = seg.records.iter().map(Vec::as_slice).collect();
    let (bytes, _) = segment::encode(&header, &recs);
    match segment::decode(&bytes) {
        Err(SegError::Corrupt(why)) => assert!(why.contains("format 5"), "{why}"),
        other => panic!("{other:?}"),
    }
    // A pack (an older folder's records kept verbatim) is checked by its kinds: the same.
    header.pack = true;
    header.replaces = vec![segment::Replaced {
        hash: format!("blake3:{}", "c".repeat(64)),
        last_tx_hash: format!("blake3:{}", "d".repeat(64)),
    }];
    let (bytes, _) = segment::encode(&header, &recs);
    match segment::decode(&bytes) {
        Err(SegError::Corrupt(why)) => assert!(why.contains("format 5"), "{why}"),
        other => panic!("{other:?}"),
    }
    (header.format_version, header.min_reader_version) = (5, 5);
    let (bytes, _) = segment::encode(&header, &recs);
    segment::decode(&bytes).unwrap();
}

fn merge_with(s: &mut Store, r: MergeReq) -> MergeReport {
    s.merge(r).unwrap()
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

/// #639 review B1: a review merge includes only what its review lists, and a review never
/// lists a record the target already holds (`alreadyPresent`). With nothing else on the source
/// (`include: []`, `sourceUpTo` the reviewed head), it still writes the mark: the source is
/// merged and its undo stack dropped.
#[test]
fn a_review_merge_including_nothing_marks_and_merges() {
    use fin_core::history::EntryStatus;
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let br1 = setup(&mut s);
    hashed_on_both(&mut s, &br1);
    let plan = s.review_plan(&br1, MAIN).unwrap();
    let statuses: Vec<_> = plan
        .entries
        .iter()
        .map(|x| (x.tx_id.as_str(), x.status))
        .collect();
    assert_eq!(statuses, [("h-br", EntryStatus::AlreadyPresent)]);
    let include: Vec<String> = plan
        .entries
        .iter()
        .filter(|x| x.status != EntryStatus::AlreadyPresent)
        .map(|x| x.origin.clone())
        .collect();
    let r = merge_with(
        &mut s,
        MergeReq {
            include: Some(include),
            source_up_to: Some(plan.source.seq),
            ..req("m", &br1, MAIN)
        },
    );
    assert!(r.not_included.is_empty(), "{r:?}");
    assert_eq!(r.present, ["h-br"]);
    assert_eq!(r.committed.len(), 1);
    assert!(matches!(
        r.committed[0].link.as_deref(),
        Some(Link::Present { .. })
    ));
    assert_eq!(r.source_state, BranchState::Merged);
    assert_eq!(
        undo(&mut s, &br1, "system:media"),
        Err("NOTHING_TO_UNDO".into())
    );
}

/// One merge that copies and marks: the copies first (`m-1`), the mark numbered on (`m-2`);
/// the argsHash rides on `m-1` only; a retry answers with both.
#[test]
fn a_merge_that_copies_and_marks_numbers_the_mark_after_the_copies() {
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let br1 = setup(&mut s);
    hashed_on_both(&mut s, &br1);
    let c = clip(&s, 0);
    edit(&mut s, &br1, "e1", "alice", vec![c]);
    let args = format!("blake3:{}", "a".repeat(64));
    let with_args = || MergeReq {
        args_hash: Some(args.clone()),
        ..req("m", &br1, MAIN)
    };
    let r = merge_with(&mut s, with_args());
    let ids: Vec<&str> = r.committed.iter().map(|c| c.tx.tx_id.as_str()).collect();
    assert_eq!(ids, ["m-1", "m-2"]);
    assert!(matches!(
        r.committed[0].link.as_deref(),
        Some(Link::Merge { .. })
    ));
    assert!(matches!(
        r.committed[1].link.as_deref(),
        Some(Link::Present { .. })
    ));
    let hashes: Vec<Option<&str>> = r
        .committed
        .iter()
        .map(|c| c.tx.args_hash.as_deref())
        .collect();
    assert_eq!(hashes, [Some(args.as_str()), None]);
    assert_eq!(r.source_state, BranchState::Merged);
    let again = merge_with(&mut s, with_args());
    assert_eq!(again.committed, r.committed);
}

/// A follower that gets the mark before the source's records (its segments arrive later)
/// derives the source merged once they arrive, as the writer does.
#[test]
fn a_follower_importing_the_mark_first_derives_merged() {
    let e = is::env();
    let mut a = e.create("a");
    let br1 = setup(&mut a);
    hashed_on_both(&mut a, &br1);
    merge(&mut a, "m", &br1);
    e.flush(&mut a);
    let segs = e.dir.join(".finisher").join("segments");
    let aside = e.root.join("br1-aside");
    std::fs::rename(segs.join(&br1), &aside).unwrap();
    let mut b = e.open("b");
    e.poll(&mut b);
    assert_eq!(b.head(MAIN), a.head(MAIN), "the mark arrived");
    std::fs::rename(&aside, segs.join(&br1)).unwrap();
    e.poll(&mut b);
    e.advance(3);
    e.poll(&mut b);
    assert_eq!(state(&b, &br1), BranchState::Merged);
    let v = b.verify();
    assert!(v.ok, "{v:?}");
}

/// Merged through another branch: B's held record copied to T, T merged into main where the
/// copy is held. The mark names T's copy and reads as present by B's root, so T and B are both
/// merged, and B merged straight into main later copies and marks nothing.
#[test]
fn a_mark_through_another_branch_covers_the_root() {
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let t = setup(&mut s);
    s.create_branch(BranchCreate {
        tx_id: "b2".into(),
        author: "alice".into(),
        name: Some("sub".into()),
        from: t.clone(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap();
    let b = format!("br2_{}", is::tag(&s));
    let h = hash(&s);
    edit(&mut s, MAIN, "h-main", "system:media", vec![h.clone()]);
    edit(&mut s, &b, "h-b", "system:media", vec![h]);
    let c = clip(&s, 0);
    edit(&mut s, &b, "e1", "alice", vec![c]);
    let into_t = merge_with(&mut s, req("mt", &b, &t));
    assert_eq!(into_t.merged, ["h-b", "e1"]);
    let into_main = merge_with(&mut s, req("mm", &t, MAIN));
    assert_eq!(into_main.present, ["mt-1"]);
    assert_eq!(into_main.source_state, BranchState::Merged);
    assert_eq!(state(&s, &b), BranchState::Merged);
    let head = s.head(MAIN);
    let direct = merge_with(&mut s, req("mb", &b, MAIN));
    assert!(
        direct.committed.is_empty() && direct.present.is_empty(),
        "{direct:?}"
    );
    assert_eq!(s.head(MAIN), head);
    s.recompute_derived_for_test().unwrap();
    assert_eq!(
        (state(&s, &t), state(&s, &b)),
        (BranchState::Merged, BranchState::Merged)
    );
}

/// The server's own file facts ask for an active branch (`activeOnly`): refused on a merged one
/// inside the write, whenever the merge landed (#639 review).
#[test]
fn an_active_only_commit_is_refused_on_a_merged_branch() {
    let e = env();
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    let br1 = setup(&mut s);
    hashed_on_both(&mut s, &br1);
    let c = clip(&s, 0);
    let tx = |id: &str, base: u64| Tx {
        tx_id: id.into(),
        author: "system:media".into(),
        branch: br1.clone(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![c.clone()],
    };
    let opts = fin_store::CommitOpts {
        active_only: true,
        ..Default::default()
    };
    merge(&mut s, "m", &br1);
    let base = s.head(&br1);
    let e1 =
        fin_core::CoreError::from(s.commit_expecting(tx("x1", base), None, &opts).unwrap_err());
    assert_eq!(
        (e1.code.as_str(), &e1.details["reason"]),
        ("CONFLICT", &serde_json::json!("branchMerged"))
    );
    assert_eq!(s.head(&br1), base, "nothing written");
    assert_eq!(state(&s, &br1), BranchState::Merged);
    // Without it, an edit there is any edit: the branch is active again.
    s.commit(tx("x2", base)).unwrap();
    assert_eq!(state(&s, &br1), BranchState::Active);
    s.commit_expecting(tx("x3", base + 1), None, &opts).unwrap();
}
