//! A review's merge and drop pin the source branch's generation (#355; sub-project 4 §3.6.3):
//! the review plan reports each head's generation, read in its own transaction, and a
//! `MergeReq`/`DropReq` naming one is refused with `HISTORY_REWOUND` when a rewind since then
//! reaches what it would copy (a merge: at or below `sourceUpTo`; a drop: any rewind), or when
//! the database is another incarnation (`REBUILT`). Nothing is written then; a deduped retry
//! still answers from the log. The rewinds are faked with `history::record`, as `history.rs`'s
//! own tests do. That an ancestor rewound below the source's fork bumps the source's generation
//! is `tests/orphan.rs` `rewind_orphans_child` (and
//! `subscriber_on_orphaned_branch_gets_history_rewound`).

use fin_core::{CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};

use crate::history::{self, RewindInfo};
use crate::{BranchCreate, DropReq, Generation, MAIN, MergeReq, Store, StoreError};

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn asset(id: &str) -> Op {
    fin_core::AssetAdd::media(
        format!("${id}"),
        fin_core::AssetLocation::project(format!("m/{id}.mov")),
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
        // A schema-9 fingerprint distinct per id: `fp2:` and 64 hex.
        format!(
            "fp2:{:0>64}",
            id.bytes().map(|b| format!("{b:02x}")).collect::<String>()
        ),
    )
    .into()
}

/// Commits an asset on `b`; its rev.
fn edit(s: &mut Store, b: &str, id: &str) -> u64 {
    let base_rev = s.head(b);
    s.commit(Tx {
        tx_id: id.into(),
        author: "alice".into(),
        branch: b.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![asset(id)],
    })
    .unwrap()
    .rev
}

/// A project with `side` forked from main and two records on it, `e1` and `e2`; their revs.
fn project() -> (tempfile::TempDir, Store, String, u64, u64) {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Store::create(
        &tmp.path().join("sd"),
        &tmp.path().join("p"),
        "Demo",
        secs(30),
        None,
    )
    .unwrap();
    edit(&mut s, MAIN, "s1");
    let side = s
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "alice".into(),
            name: Some("side".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    let r1 = edit(&mut s, &side, "e1");
    let r2 = edit(&mut s, &side, "e2");
    (tmp, s, side, r1, r2)
}

/// A rewind of `branch` from `from_rev`, as an import records one.
fn rewind(s: &Store, branch: &str, from_rev: u64) {
    let info = RewindInfo {
        generation: 0,
        from_rev,
        kind: "appliedLine".into(),
        count: 1,
        own: 0,
        writers: vec![],
        epochs: vec![],
        winner_epoch: 2,
        segments: 1,
        span_ms: 0,
        at: 0,
        acknowledged: false,
        retired: false,
        orphaned: false,
    };
    history::record(&s.conn, branch, info).unwrap();
}

fn merge(side: &str, id: &str, up_to: Option<u64>, generation: Option<&Generation>) -> MergeReq {
    MergeReq {
        tx_id: id.into(),
        author: "carol".into(),
        from: side.into(),
        into: MAIN.into(),
        skip_conflicting: false,
        include: None,
        source_up_to: up_to,
        dry_run: false,
        args_hash: None,
        source_generation: generation.cloned(),
    }
}

fn drop_of(side: &str, id: &str, origin: &str, generation: Option<&Generation>) -> DropReq {
    DropReq {
        tx_id: id.into(),
        author: "carol".into(),
        into: MAIN.into(),
        from: side.into(),
        drops: vec![origin.into()],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: generation.cloned(),
    }
}

/// The source generation a review plan of `side` into main reports.
fn planned(s: &Store, side: &str) -> Generation {
    s.review_plan(side, MAIN)
        .unwrap()
        .source
        .generation
        .unwrap()
}

/// The error's code and `details.reason`.
fn refused(e: StoreError) -> (String, String) {
    let e: CoreError = e.into();
    let reason = e.details["reason"].as_str().unwrap_or_default().to_string();
    (e.code, reason)
}

#[test]
fn review_plan_reports_the_generation_of_each_head() {
    let (_tmp, s, side, _, _) = project();
    let plan = s.review_plan(&side, MAIN).unwrap();
    assert_eq!(plan.source.generation, Some(s.generation_token(&side)));
    assert_eq!(plan.target.generation, Some(s.generation_token(MAIN)));
    rewind(&s, &side, 1);
    let again = s.review_plan(&side, MAIN).unwrap();
    assert_eq!(again.source.generation.as_ref().map(|g| g.n), Some(1));
    assert_eq!(again.target.generation, plan.target.generation);
}

#[test]
fn a_rewind_at_or_below_source_up_to_refuses_the_merge_and_writes_nothing() {
    let (_tmp, mut s, side, r1, r2) = project();
    let g = planned(&s, &side);
    let head = s.head(MAIN);
    for (from_rev, up_to) in [(r2, r2), (r1, r1)] {
        rewind(&s, &side, from_rev);
        let e = s
            .merge(merge(&side, "m1", Some(up_to), Some(&g)))
            .unwrap_err();
        assert_eq!(refused(e), ("HISTORY_REWOUND".into(), "REWOUND".into()));
        assert_eq!(s.head(MAIN), head, "nothing written");
    }
    // Without `sourceUpTo`, any rewind since reaches it.
    let e = s.merge(merge(&side, "m1", None, Some(&g))).unwrap_err();
    assert_eq!(refused(e).0, "HISTORY_REWOUND");
    assert_eq!(s.head(MAIN), head);
}

#[test]
fn a_rewind_above_source_up_to_merges() {
    let (_tmp, mut s, side, r1, r2) = project();
    let g = planned(&s, &side);
    rewind(&s, &side, r2);
    let report = s.merge(merge(&side, "m1", Some(r1), Some(&g))).unwrap();
    assert_eq!(report.merged, ["e1"]);
}

#[test]
fn no_source_generation_merges_and_drops_as_before() {
    let (_tmp, mut s, side, _, _) = project();
    rewind(&s, &side, 1);
    let report = s.merge(merge(&side, "m1", None, None)).unwrap();
    assert_eq!(report.merged, ["e1", "e2"]);
    edit(&mut s, &side, "e3");
    rewind(&s, &side, 1);
    s.drop(drop_of(&side, "d1", "e3", None)).unwrap();
}

#[test]
fn another_incarnation_is_rebuilt() {
    let (_tmp, mut s, side, _, r2) = project();
    let other = Generation {
        incarnation: history::new_incarnation(),
        n: s.generation_token(&side).n,
    };
    let head = s.head(MAIN);
    let e = s
        .merge(merge(&side, "m1", Some(r2), Some(&other)))
        .unwrap_err();
    assert_eq!(refused(e), ("HISTORY_REWOUND".into(), "REBUILT".into()));
    let e = s
        .drop(drop_of(&side, "d1", "e1", Some(&other)))
        .unwrap_err();
    assert_eq!(refused(e), ("HISTORY_REWOUND".into(), "REBUILT".into()));
    assert_eq!(s.head(MAIN), head);
}

#[test]
fn a_drop_with_a_stale_generation_is_refused_whatever_the_rewind() {
    let (_tmp, mut s, side, _, r2) = project();
    let g = planned(&s, &side);
    // Far above every record: a drop is refused by any rewind since.
    rewind(&s, &side, r2 + 100);
    let head = s.head(MAIN);
    let e = s.drop(drop_of(&side, "d1", "e1", Some(&g))).unwrap_err();
    assert_eq!(refused(e), ("HISTORY_REWOUND".into(), "REWOUND".into()));
    assert_eq!(s.head(MAIN), head, "nothing written");
    let now = s.generation_token(&side);
    s.drop(drop_of(&side, "d1", "e1", Some(&now))).unwrap();
    assert_eq!(s.head(MAIN), head + 1);
}

#[test]
fn a_deduped_retry_answers_from_the_log_whatever_the_generation() {
    let (_tmp, mut s, side, r1, _) = project();
    let g = planned(&s, &side);
    let first = s.merge(merge(&side, "m1", Some(r1), Some(&g))).unwrap();
    let dropped = s.drop(drop_of(&side, "d1", "e2", Some(&g))).unwrap();
    rewind(&s, &side, 1);
    let head = s.head(MAIN);
    let again = s.merge(merge(&side, "m1", Some(r1), Some(&g))).unwrap();
    assert_eq!(again.merged, first.merged);
    assert_eq!(again.committed, first.committed);
    let other = Generation {
        incarnation: history::new_incarnation(),
        n: 0,
    };
    let again = s.drop(drop_of(&side, "d1", "e2", Some(&other))).unwrap();
    assert_eq!(again, dropped);
    assert_eq!(s.head(MAIN), head);
}
