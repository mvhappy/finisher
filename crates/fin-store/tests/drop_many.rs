//! A rejection over more than `MAX_DROP_IDS` origins in one store transaction (#375;
//! sub-project 5 spec §8.3): `Store::drop_many` cuts the request into `drop` records
//! `<groupId>-<n>` of at most `MAX_DROP_IDS` ids each and writes them all or none; a retry
//! answers the stored group; the group's ids share the merge ids' namespace; a follower that
//! has a prefix of the group applies it. Most cases cut small chunks through the test hook
//! (`drop_many_in_chunks_for_test`); one runs at the real size.

use crate::integration_support;

use std::fs;

use fin_core::{CommittedTx, CoreError, Link, MAX_DROP_IDS, Op, SCHEMA_VERSION, Tx};
use fin_store::{
    BranchCreate, BranchSet, DropManyReq, DropReq, Generation, MAIN, MAX_DROP_GROUP_IDS, MergeReq,
    Store, StoreError, WriteGuard, WriteOutcome,
};
use integration_support::diverge::all_segments;
use integration_support::{self as is, Env, asset, insert};
use rusqlite::Connection;

fn edit(s: &mut Store, branch: &str, id: &str, ops: Vec<Op>) -> CommittedTx {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: "alice".into(),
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

fn new_branch(s: &mut Store, key: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: key.into(),
        author: "alice".into(),
        name: Some(name.into()),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// A group `id` from `from` (`br1`) into `into`, with the argsHash every group carries.
fn req(id: &str, from: &str, into: &str, drops: &[String], undrops: &[String]) -> DropManyReq {
    DropManyReq {
        tx_id: id.into(),
        author: "rev".into(),
        from: from.into(),
        into: into.into(),
        drops: drops.to_vec(),
        undrops: undrops.to_vec(),
        dry_run: false,
        args_hash: h("aa"),
        source_generation: None,
    }
}

/// An ordinary `drop` record `id` of `drops` from `br1` into main by the groups' author, with
/// the argsHash the groups of these tests carry (`Store::drop` takes any well-formed one).
fn plain_drop(s: &mut Store, id: &str, drops: &[String]) -> CommittedTx {
    s.drop(DropReq {
        tx_id: id.into(),
        author: "rev".into(),
        into: MAIN.into(),
        from: is::tg(s, "br1"),
        drops: drops.to_vec(),
        undrops: vec![],
        dry_run: false,
        args_hash: hash("aa"),
        source_generation: None,
    })
    .unwrap()
}

fn ids(range: std::ops::Range<usize>) -> Vec<String> {
    range.map(origin).collect()
}

/// The txId of the `i`-th record on `br1`: sorts in order.
fn origin(i: usize) -> String {
    format!("e{i:05}")
}

fn h(byte: &str) -> String {
    format!("blake3:{}", byte.repeat(32))
}

fn hash(byte: &str) -> Option<String> {
    Some(format!("blake3:{}", byte.repeat(32)))
}

fn code<T: std::fmt::Debug>(r: Result<T, StoreError>) -> CoreError {
    r.unwrap_err().into()
}

fn dropped(s: &Store, branch: &str) -> Vec<String> {
    s.dropped(branch).unwrap().into_iter().collect()
}

fn tx_count(s: &Store) -> i64 {
    let c = Connection::open(s.db_path()).unwrap();
    c.query_row("SELECT COUNT(*) FROM txs", [], |r| r.get(0))
        .unwrap()
}

/// The `drops` and `undrops` of a `drop` record.
fn lists(c: &CommittedTx) -> (Vec<String>, Vec<String>) {
    match c.link.as_deref() {
        Some(Link::Drop { drops, undrops, .. }) => (drops.clone(), undrops.clone()),
        other => panic!("not a drop: {other:?}"),
    }
}

/// Main at rev 2 (`t0` an asset, `m0` a clip), `br1` ("feature") forked there with `n` records
/// `e00000`.., then `m1` on main.
fn writer(e: &Env, n: usize) -> Store {
    let mut s = e.create("a");
    edit(&mut s, MAIN, "t0", vec![asset("/m/a.mov")]);
    let a1 = is::tg(&s, "a1");
    edit(&mut s, MAIN, "m0", vec![insert(0, &a1)]);
    let br1 = new_branch(&mut s, "b1", "feature", MAIN);
    for i in 0..n {
        edit(&mut s, &br1, &origin(i), vec![insert(0, &a1)]);
    }
    edit(&mut s, MAIN, "m1", vec![insert(0, &a1)]);
    s
}

fn chunked(s: &mut Store, r: DropManyReq, chunk: usize) -> Result<CommittedTxs, StoreError> {
    s.drop_many_in_chunks_for_test(r, chunk).map(|g| {
        assert!(!g.group_id.is_empty());
        g.committed
    })
}

type CommittedTxs = Vec<CommittedTx>;

#[test]
fn two_chunks_at_the_real_size_commit_contiguous_revs_in_one_write() {
    let e = is::env();
    let n = MAX_DROP_IDS + 1;
    let mut s = writer(&e, n);
    let br1 = is::tg(&s, "br1");
    let head = s.head(MAIN);
    let all = ids(0..n);
    let g = s
        .drop_many(DropManyReq {
            args_hash: h("ab"),
            ..req("g", &br1, MAIN, &all, &[])
        })
        .unwrap();
    assert_eq!(s.take_write_outcome(), Some(WriteOutcome::Written));
    assert_eq!(g.group_id, "g");
    let got: Vec<_> = g
        .committed
        .iter()
        .map(|c| (c.tx.tx_id.as_str(), c.rev, lists(c).0.len()))
        .collect();
    assert_eq!(got, [("g-1", head + 1, MAX_DROP_IDS), ("g-2", head + 2, 1)]);
    // Every record carries the group's argsHash; both are the reviewer's.
    assert_eq!(g.committed[0].tx.args_hash, hash("ab"));
    assert_eq!(g.committed[1].tx.args_hash, hash("ab"));
    assert!(
        g.committed
            .iter()
            .all(|c| c.tx.author == "rev" && c.tx.ops.is_empty())
    );
    assert_eq!(dropped(&s, MAIN), all);
    assert!(s.verify().ok);
}

#[test]
fn four_chunks_cut_drops_then_undrops() {
    let e = is::env();
    let mut s = writer(&e, 8);
    let br1 = is::tg(&s, "br1");
    s.drop(DropReq {
        tx_id: "d0".into(),
        author: "rev".into(),
        into: MAIN.into(),
        from: br1.clone(),
        drops: vec![origin(0)],
        undrops: vec![],
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let head = s.head(MAIN);
    // Unsorted, with a duplicate: the store sorts and dedupes.
    let mut drops = ids(1..8);
    drops.reverse();
    drops.push(origin(3));
    let got = chunked(&mut s, req("g", &br1, MAIN, &drops, &[origin(0)]), 2).unwrap();
    let cut: Vec<_> = got
        .iter()
        .map(|c| (c.tx.tx_id.clone(), c.rev, lists(c)))
        .collect();
    assert_eq!(
        cut,
        [
            ("g-1".into(), head + 1, (ids(1..3), vec![])),
            ("g-2".into(), head + 2, (ids(3..5), vec![])),
            ("g-3".into(), head + 3, (ids(5..7), vec![])),
            ("g-4".into(), head + 4, (ids(7..8), vec![origin(0)])),
        ]
    );
    assert_eq!(s.take_write_outcome(), Some(WriteOutcome::Written));
    assert_eq!(dropped(&s, MAIN), ids(1..8));
    // A group of one: `<g>-1`.
    let one = chunked(&mut s, req("h", &br1, MAIN, &[], &[origin(1)]), 2).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].tx.tx_id, "h-1");
    assert_eq!(dropped(&s, MAIN), ids(2..8));
    assert!(s.verify().ok);
}

fn guard(deny: &[&str]) -> WriteGuard {
    WriteGuard {
        deny_branches: deny.iter().map(|s| s.to_string()).collect(),
        allow_branches: None,
        credential: None,
    }
}

#[test]
fn any_refusal_writes_nothing() {
    let e = is::env();
    let mut s = writer(&e, 6);
    let br1 = is::tg(&s, "br1");
    let br2 = new_branch(&mut s, "b2", "side", MAIN);
    s.set_branch(BranchSet {
        tx_id: "arch".into(),
        author: "alice".into(),
        branch: br2.clone(),
        name: None,
        archived: Some(true),
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
    let before = (tx_count(&s), s.head(MAIN));
    let unchanged = |s: &Store| assert_eq!((tx_count(s), s.head(MAIN)), before);
    // A bad id in the last chunk.
    let mut bad = ids(0..6);
    bad.push("zz".into());
    let err = code(chunked(&mut s, req("g", &br1, MAIN, &bad, &[]), 2));
    assert_eq!(
        (
            err.code.as_str(),
            &err.details["reason"],
            &err.details["txId"]
        ),
        ("INVALID_OP", &"notOnSource".into(), &"zz".into())
    );
    unchanged(&s);
    // An undrop of an origin not dropped, in the last chunk.
    let err = code(chunked(
        &mut s,
        req("g", &br1, MAIN, &ids(0..4), &[origin(5)]),
        2,
    ));
    assert_eq!(err.details["reason"], "notDropped");
    unchanged(&s);
    // The guard.
    let r = s.with_guard(guard(&[MAIN]), |s| {
        chunked(s, req("g", &br1, MAIN, &ids(0..6), &[]), 2)
    });
    assert_eq!(code(r).code, "BRANCH_PROTECTED");
    unchanged(&s);
    // A stale source generation: one above the branch's now.
    let now = s.generation_token(&br1);
    let stale = Generation {
        n: now.n + 1,
        ..now
    };
    let err = code(chunked(
        &mut s,
        DropManyReq {
            source_generation: Some(stale),
            ..req("g", &br1, MAIN, &ids(0..6), &[])
        },
        2,
    ));
    assert_eq!(err.code, "HISTORY_REWOUND");
    unchanged(&s);
    // An archived target.
    let err = code(chunked(&mut s, req("g", &br1, &br2, &ids(0..6), &[]), 2));
    assert_eq!(err.code, "BRANCH_ARCHIVED");
    unchanged(&s);
    // The same group at the current generation is written.
    let now = s.generation_token(&br1);
    let current = DropManyReq {
        source_generation: Some(now),
        ..req("g", &br1, MAIN, &ids(0..6), &[])
    };
    let got = chunked(&mut s, current, 2).unwrap();
    assert_eq!(got.len(), 3);
}

#[test]
fn a_retry_answers_the_stored_group() {
    let e = is::env();
    let mut s = writer(&e, 5);
    let br1 = is::tg(&s, "br1");
    let r = DropManyReq {
        args_hash: h("ab"),
        ..req("g", &br1, MAIN, &ids(0..5), &[])
    };
    let first = chunked(&mut s, r.clone(), 2).unwrap();
    let head = s.head(MAIN);
    let again = chunked(&mut s, r.clone(), 2).unwrap();
    assert_eq!(s.take_write_outcome(), Some(WriteOutcome::Deduped));
    assert_eq!(again, first);
    // A dry-run retry answers the same; so does one at a stale generation.
    let dry = chunked(
        &mut s,
        DropManyReq {
            dry_run: true,
            ..r.clone()
        },
        2,
    )
    .unwrap();
    assert_eq!(dry, first);
    let other = Generation {
        incarnation: "01rebuiltrebuiltrebuiltreb".into(),
        n: 0,
    };
    let stale = DropManyReq {
        source_generation: Some(other),
        ..r
    };
    assert_eq!(chunked(&mut s, stale, 2).unwrap(), first);
    assert_eq!(s.head(MAIN), head);
}

#[test]
fn a_retry_by_another_author_hash_or_target_is_key_reused() {
    let e = is::env();
    let mut s = writer(&e, 4);
    let br1 = is::tg(&s, "br1");
    let a1 = is::tg(&s, "a1");
    let br2 = new_branch(&mut s, "b2", "side", MAIN);
    let r = DropManyReq {
        args_hash: h("ab"),
        ..req("g", &br1, MAIN, &ids(0..4), &[])
    };
    chunked(&mut s, r.clone(), 2).unwrap();
    let head = s.head(MAIN);
    for (what, other) in [
        (
            "author",
            DropManyReq {
                author: "mallory".into(),
                ..r.clone()
            },
        ),
        (
            "argsHash",
            DropManyReq {
                args_hash: h("cd"),
                ..r.clone()
            },
        ),
        (
            "into",
            DropManyReq {
                into: br2.clone(),
                ..r.clone()
            },
        ),
    ] {
        let err = code(chunked(&mut s, other, 2));
        assert_eq!(err.code, "IDEM_KEY_REUSED", "{what}: {err:?}");
    }
    // The first record's txId held by another kind of record.
    edit(&mut s, MAIN, "k-1", vec![insert(0, &a1)]);
    let same_author = DropManyReq {
        author: "alice".into(),
        ..req("k", &br1, MAIN, &ids(0..1), &[])
    };
    let err = code(chunked(&mut s, same_author, 2));
    assert_eq!(
        (err.code.as_str(), &err.details["kind"]),
        ("IDEM_KEY_REUSED", &"edit".into())
    );
    assert_eq!(s.head(MAIN), head + 1);
}

#[test]
fn group_ids_share_the_merge_namespace() {
    let e = is::env();
    let mut s = writer(&e, 4);
    let br1 = is::tg(&s, "br1");
    let a1 = is::tg(&s, "a1");
    let br2 = new_branch(&mut s, "b2", "side", MAIN);
    let merge = |id: &str, into: &str| MergeReq {
        tx_id: id.into(),
        author: "carol".into(),
        from: br1.clone(),
        into: into.into(),
        skip_conflicting: true,
        include: None,
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    };
    // A merge copying `e00000` into `side` as `mg-1`.., and one whose id is `h-2`.
    s.merge(MergeReq {
        include: Some(vec![origin(0)]),
        ..merge("mg", &br2)
    })
    .unwrap();
    s.merge(MergeReq {
        include: Some(vec![origin(1)]),
        ..merge("h-2", &br2)
    })
    .unwrap();
    let before = (tx_count(&s), s.head(MAIN));
    let all = ids(0..4);
    // The group id is a merge's id; a record id `<g>-<n>` is one.
    for g in ["mg", "h"] {
        let err = code(chunked(&mut s, req(g, &br1, MAIN, &all, &[]), 2));
        assert_eq!(err.code, "IDEM_KEY_REUSED", "{g}: {err:?}");
    }
    // `<g>-2` is already another record's txId.
    edit(&mut s, MAIN, "t-2", vec![insert(0, &a1)]);
    let before = (before.0 + 1, before.1 + 1);
    let err = code(chunked(&mut s, req("t", &br1, MAIN, &all, &[]), 2));
    assert_eq!(err.code, "IDEM_KEY_REUSED");
    assert_eq!(err.details["txId"], "t-2");
    assert_eq!((tx_count(&s), s.head(MAIN)), before, "nothing written");
    // A group written: a merge with its id, or with one of its records' ids, is refused.
    chunked(&mut s, req("g", &br1, MAIN, &all, &[]), 2).unwrap();
    for id in ["g", "g-2"] {
        let err = code(s.merge(merge(id, MAIN)));
        assert_eq!(err.code, "IDEM_KEY_REUSED", "{id}: {err:?}");
    }
    assert!(s.verify().ok);
}

#[test]
fn a_group_cut_by_a_rewind_is_a_partial_group() {
    let e = is::env();
    let mut s = writer(&e, 4);
    let br1 = is::tg(&s, "br1");
    let r = req("g", &br1, MAIN, &ids(0..4), &[]);
    let got = chunked(&mut s, r.clone(), 2).unwrap();
    // As an import's rewind removes a branch's tail: here, the group's last record.
    let c = Connection::open(s.db_path()).unwrap();
    c.execute(
        "DELETE FROM txs WHERE branch = ?1 AND seq >= ?2",
        rusqlite::params![MAIN, i64::try_from(got[1].rev).unwrap()],
    )
    .unwrap();
    let err = code(chunked(&mut s, r, 2));
    assert_eq!(err.code, "IDEM_KEY_REUSED");
    assert_eq!(err.details["reason"], "partialGroup");
    assert_eq!(err.details["records"], 1);
    assert_eq!(err.details["expected"], 2);
}

#[test]
fn the_request_is_checked_before_anything_is_read() {
    let e = is::env();
    let mut s = writer(&e, 2);
    let br1 = is::tg(&s, "br1");
    let before = tx_count(&s);
    let over: Vec<String> = (0..=MAX_DROP_GROUP_IDS).map(|i| format!("x{i}")).collect();
    let err = code(s.drop_many(req("g", &br1, MAIN, &over, &[])));
    assert_eq!(err.code, "INVALID_OP");
    assert_eq!(err.details["count"], MAX_DROP_GROUP_IDS + 1);
    assert_eq!(err.details["max"], MAX_DROP_GROUP_IDS);
    // At the bound, the ids are read (and these are unknown).
    let at = &over[..MAX_DROP_GROUP_IDS];
    let err = code(s.drop_many(req("g", &br1, MAIN, at, &[])));
    assert_eq!(err.details["reason"], "notOnSource");
    let err = code(s.drop_many(req("g", &br1, MAIN, &ids(0..2), &[origin(1)])));
    assert_eq!(
        (err.code.as_str(), &err.details["txId"]),
        ("INVALID_OP", &origin(1).into())
    );
    assert_eq!(
        code(s.drop_many(req("g", &br1, MAIN, &[], &[]))).code,
        "INVALID_OP"
    );
    assert_eq!(
        code(s.drop_many(req(" ", &br1, MAIN, &ids(0..1), &[]))).code,
        "INVALID_OP"
    );
    let bad_hash = DropManyReq {
        args_hash: "md5:x".into(),
        ..req("g", &br1, MAIN, &ids(0..1), &[])
    };
    assert_eq!(code(s.drop_many(bad_hash)).code, "INVALID_OP");
    // A group always carries an argsHash (required by the type): an empty one is refused.
    let no_hash = DropManyReq {
        args_hash: String::new(),
        ..req("g", &br1, MAIN, &ids(0..1), &[])
    };
    let err = code(s.drop_many(no_hash));
    assert_eq!(
        (err.code.as_str(), &err.details["field"]),
        ("INVALID_OP", &"argsHash".into())
    );
    assert_eq!(tx_count(&s), before);
}

#[test]
fn a_dry_run_keeps_nothing() {
    let e = is::env();
    let mut s = writer(&e, 4);
    let br1 = is::tg(&s, "br1");
    let before = (tx_count(&s), s.head(MAIN));
    let r = req("g", &br1, MAIN, &ids(0..4), &[]);
    let planned = chunked(
        &mut s,
        DropManyReq {
            dry_run: true,
            ..r.clone()
        },
        2,
    )
    .unwrap();
    assert_eq!(s.take_write_outcome(), Some(WriteOutcome::Planned));
    assert_eq!(planned.len(), 2);
    assert_eq!((tx_count(&s), s.head(MAIN)), before);
    assert!(dropped(&s, MAIN).is_empty());
    let written = chunked(&mut s, r, 2).unwrap();
    assert_eq!(
        written
            .iter()
            .map(|c| (c.rev, c.link.clone()))
            .collect::<Vec<_>>(),
        planned
            .iter()
            .map(|c| (c.rev, c.link.clone()))
            .collect::<Vec<_>>()
    );
}

/// The group's records are plain `drop` records in segments: cut one per segment, a follower
/// that has only the first applies it, and the rest when it arrives.
#[test]
fn a_follower_applies_a_prefix_of_the_group_then_the_rest() {
    let e = is::env();
    let mut s = writer(&e, 4);
    let br1 = is::tg(&s, "br1");
    let got = chunked(&mut s, req("g", &br1, MAIN, &ids(0..4), &[]), 2).unwrap();
    fin_store::segment::set_max_records_for_test(1);
    e.flush(&mut s);
    // The segment holding `g-2`.
    let late: Vec<_> = is::segments(&e.dir)
        .into_iter()
        .filter(|(_, n, _)| n.first_seq() == got[1].rev)
        .map(|(p, ..)| p)
        .collect();
    assert_eq!(late.len(), 1, "g-2 is a segment of its own");
    let root = e.dir.join(".finisher").join("segments");
    let dir = e.root.join("follower");
    is::copy_dir(&e.dir, &dir);
    let to = |p: &std::path::Path| {
        dir.join(".finisher/segments")
            .join(p.strip_prefix(&root).unwrap())
    };
    fs::remove_file(to(&late[0])).unwrap();
    let mut f = e.try_open_at("f", &dir).unwrap();
    e.poll(&mut f);
    assert_eq!(f.head(MAIN), got[0].rev);
    assert_eq!(dropped(&f, MAIN), ids(0..2));
    fs::copy(&late[0], to(&late[0])).unwrap();
    e.poll(&mut f);
    assert_eq!(f.head(MAIN), got[1].rev);
    assert_eq!(dropped(&f, MAIN), ids(0..4));
    assert_eq!(all_segments(&dir).len(), all_segments(&e.dir).len());
    assert!(f.verify().ok);
}

/// A retry tells the group's records from an ordinary drop that reuses a record id after them,
/// though it has the group's author, target and argsHash: it names other origins.
#[test]
fn a_retry_tells_its_records_from_an_ordinary_drop_after_them() {
    let e = is::env();
    let mut s = writer(&e, 5);
    let br1 = is::tg(&s, "br1");
    let r = req("g", &br1, MAIN, &ids(0..1), &[]);
    let first = chunked(&mut s, r.clone(), 2).unwrap();
    // An ordinary drop takes `g-2` at the next rev on the same target, by the same author.
    let other = plain_drop(&mut s, "g-2", &ids(1..2));
    assert_eq!(other.rev, first[0].rev + 1);
    // The group is intact: the retry answers it.
    assert_eq!(chunked(&mut s, r, 2).unwrap(), first);
}

/// The reverse: an import rewind cut a two-record group to its first record, and an ordinary
/// drop (same author, target and argsHash) then took `g-2` at the next rev, naming other
/// origins. The retry is a partial group, not a group with it.
#[test]
fn a_cut_group_is_partial_whatever_record_took_its_place() {
    let e = is::env();
    let mut s = writer(&e, 5);
    let br1 = is::tg(&s, "br1");
    let r = req("g", &br1, MAIN, &ids(0..4), &[]);
    let got = chunked(&mut s, r.clone(), 2).unwrap();
    let c = Connection::open(s.db_path()).unwrap();
    let cut = i64::try_from(got[1].rev).unwrap();
    for table in ["txs", "drops"] {
        c.execute(
            &format!("DELETE FROM {table} WHERE branch = ?1 AND seq >= ?2"),
            rusqlite::params![MAIN, cut],
        )
        .unwrap();
    }
    c.execute("DELETE FROM record_links WHERE tx_id = 'g-2'", [])
        .unwrap();
    let other = plain_drop(&mut s, "g-2", &ids(4..5));
    assert_eq!(other.rev, got[1].rev);
    let err = code(chunked(&mut s, r, 2));
    assert_eq!(
        (err.code.as_str(), &err.details["reason"]),
        ("IDEM_KEY_REUSED", &"partialGroup".into())
    );
}

/// A later record's append fails after the first was appended: the transaction rolls back
/// and nothing of the group stays.
#[test]
fn a_failed_later_append_rolls_back_the_first() {
    let e = is::env();
    let mut s = writer(&e, 4);
    let br1 = is::tg(&s, "br1");
    let before = (tx_count(&s), s.head(MAIN));
    let c = Connection::open(s.db_path()).unwrap();
    c.execute_batch(
        "CREATE TRIGGER fail_g2 BEFORE INSERT ON txs WHEN NEW.tx_id = 'g-2'
         BEGIN SELECT RAISE(ABORT, 'injected'); END;",
    )
    .unwrap();
    let r = req("g", &br1, MAIN, &ids(0..4), &[]);
    assert!(chunked(&mut s, r.clone(), 2).is_err());
    assert_eq!((tx_count(&s), s.head(MAIN)), before, "nothing written");
    assert!(dropped(&s, MAIN).is_empty());
    c.execute_batch("DROP TRIGGER fail_g2;").unwrap();
    assert_eq!(chunked(&mut s, r, 2).unwrap().len(), 2);
    assert_eq!(dropped(&s, MAIN), ids(0..4));
}

/// An ordinary drop already holds `g-1` with the group's author, target and argsHash but other
/// origins: a later group `g` is not answered with it, and its own origins stay undropped.
#[test]
fn an_ordinary_drop_at_the_first_record_id_is_not_the_group() {
    let e = is::env();
    let mut s = writer(&e, 3);
    let br1 = is::tg(&s, "br1");
    plain_drop(&mut s, "g-1", &ids(0..1));
    let head = s.head(MAIN);
    let err = code(chunked(&mut s, req("g", &br1, MAIN, &ids(1..2), &[]), 2));
    assert_eq!(err.code, "IDEM_KEY_REUSED", "{err:?}");
    assert_ne!(err.details["reason"], "partialGroup");
    assert_eq!(s.head(MAIN), head);
    assert_eq!(dropped(&s, MAIN), ids(0..1));
    // The group under its own lists is answered: the record is exactly its first.
    let same = chunked(&mut s, req("g", &br1, MAIN, &ids(0..1), &[]), 2).unwrap();
    assert_eq!(same[0].tx.tx_id, "g-1");
}
