//! `Store::patches_page_at` (arch D50, #320, P-3 and P-7): a page of committed records as
//! patches, each the change between the states before and after its rev, with the branch's
//! generation read together. A page stops at `limit` records or `maxBytes` of JSON (at least
//! one record); a record whose patch is over 4 MiB of JSON is a `resync` record; a start the
//! store can no longer rebuild is `REV_UNAVAILABLE {reason: folded}`.

use std::path::PathBuf;

use fin_core::patch::{self, PatchRecord};
use fin_core::{MarkerAdd, Op, Rational, RecordKind, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{BranchCreate, HistoryReq, MAIN, Store};
use rusqlite::{Connection, params};
use tempfile::TempDir;

const ALL: u64 = u64::MAX;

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

fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "ann".into(),
        branch: branch.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn asset() -> Op {
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(600),
        Some(VideoInfo::coded(1920, 1080, secs(30))),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

/// `id` as `s` mints it (spec 4 §4.9.1): `a1` → `a1_<tag>`, the tag of `s`'s namespace or of
/// the one its first claim takes.
fn tg(s: &Store, id: &str) -> String {
    let tag = s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    );
    format!("{id}_{tag}")
}

/// A clip of `asset` (the store's tagged `a1`).
fn insert(asset: &str, id: &str, at: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(2),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

fn marker(label: &str) -> Op {
    marker_as("$m", label)
}

fn marker_as(id: &str, label: &str) -> Op {
    MarkerAdd {
        id: id.into(),
        timeline: "tl1".into(),
        at: secs(1),
        duration: None,
        label: label.into(),
        color: None,
    }
    .into()
}

fn commit(s: &mut Store, branch: &str, id: &str, ops: Vec<Op>) {
    let base = s.head(branch);
    s.commit(tx(id, branch, base, ops)).unwrap();
}

/// An asset, ripple inserts at the start (each shifts the clips after it), a marker and an
/// undo of it: revs 1 to 6.
fn store(e: &Env) -> Store {
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    commit(&mut s, MAIN, "m1", vec![asset()]);
    let a1 = tg(&s, "a1");
    for (i, id) in ["$x", "$y", "$z"].iter().enumerate() {
        commit(
            &mut s,
            MAIN,
            &format!("m{}", i + 2),
            vec![insert(&a1, id, 0)],
        );
    }
    commit(&mut s, MAIN, "m5", vec![marker("intro")]);
    s.undo(HistoryReq {
        tx_id: "u1".into(),
        author: "ann".into(),
        stack: None,
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    })
    .unwrap();
    assert_eq!(s.head(MAIN), 6);
    s
}

/// Each record of the page is the patch between the states `project_at` gives either side of
/// its rev, and names the record `ops_page_at` gives at that rev.
fn assert_page_matches(s: &Store, branch: &str, after: u64, page: &[PatchRecord]) {
    let (_, ops) = s.ops_page_at(branch, after, page.len() as u64).unwrap();
    assert_eq!(page.len(), ops.len());
    for (r, c) in page.iter().zip(&ops) {
        let pre = s.project_at(branch, r.rev - 1).unwrap();
        let post = s.project_at(branch, r.rev).unwrap();
        assert_eq!(
            r,
            &PatchRecord::new(c, patch::between(&pre, &post)),
            "rev {}",
            r.rev
        );
    }
}

#[test]
fn page_is_between_consecutive_states() {
    let e = env();
    let s = store(&e);
    for after in 0..=6 {
        let (_, page) = s.patches_page_at(MAIN, after, 100, ALL).unwrap();
        assert_eq!(
            page.iter().map(|r| r.rev).collect::<Vec<_>>(),
            (after + 1..=6).collect::<Vec<_>>()
        );
        assert_page_matches(&s, MAIN, after, &page);
    }
    let (_, page) = s.patches_page_at(MAIN, 0, ALL, ALL).unwrap();
    // A ripple insert at the start upserts the clips it shifted.
    let ids: Vec<&str> = page[3].upserts.iter().map(|u| u.id()).collect();
    assert_eq!(ids, ["t1", &tg(&s, "c1"), &tg(&s, "c2"), &tg(&s, "c3")]);
    // The undo is an `undo` record that takes the marker out of the timeline again.
    let undo = &page[5];
    assert_eq!(
        (undo.tx_id.as_str(), undo.author.as_str(), undo.kind),
        ("u1", "ann", Some(RecordKind::Undo))
    );
    assert_eq!(page[4].kind, None);
    let mut flat = patch::flatten(&s.project_at(MAIN, 0).unwrap());
    for r in &page {
        patch::apply(&mut flat, &r.patch());
    }
    assert_eq!(
        patch::unflatten(&flat).unwrap(),
        s.snapshot(MAIN).unwrap().1
    );
    // `limit` bounds the page as `ops_page_at`'s; nothing above the head is an empty page.
    let (_, two) = s.patches_page_at(MAIN, 1, 2, ALL).unwrap();
    assert_eq!(two.iter().map(|r| r.rev).collect::<Vec<_>>(), [2, 3]);
    assert!(s.patches_page_at(MAIN, 6, 10, ALL).unwrap().1.is_empty());
    assert!(s.patches_page_at(MAIN, 9, 10, ALL).unwrap().1.is_empty());
    assert_eq!(
        s.patches_page_at("nope", 0, 10, ALL).unwrap_err().code(),
        "BRANCH_NOT_FOUND"
    );
}

#[test]
fn page_across_a_fork_reads_the_ancestors_records() {
    let e = env();
    let mut s = store(&e);
    let created = s
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "ann".into(),
            name: Some("feature".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap();
    let br = created.branch.id.clone();
    let a1 = tg(&s, "a1");
    commit(&mut s, &br, "f1", vec![insert(&a1, "$f", 4)]);
    commit(&mut s, &br, "f2", vec![marker("feature")]);
    // Main moves on; the branch does not see it.
    commit(&mut s, MAIN, "m9", vec![insert(&a1, "$late", 0)]);
    let head = s.head(&br);
    let (_, page) = s.patches_page_at(&br, 0, ALL, ALL).unwrap();
    assert_eq!(page.len() as u64, head);
    assert_page_matches(&s, &br, 0, &page);
    let holders: Vec<&str> = page.iter().map(|r| r.branch.as_str()).collect();
    assert!(holders[..6].iter().all(|b| *b == MAIN), "{holders:?}");
    assert_eq!(&holders[head as usize - 2..], [br.as_str(), br.as_str()]);
    // A page starting below the fork and ending above it.
    let (_, page) = s.patches_page_at(&br, 4, ALL, ALL).unwrap();
    assert_page_matches(&s, &br, 4, &page);
    assert!(!page.iter().any(|r| r.tx_id == "m9"));
}

#[test]
fn generation_is_ops_page_ats() {
    let e = env();
    let s = store(&e);
    let (g, _) = s.patches_page_at(MAIN, 2, 3, ALL).unwrap();
    assert_eq!(g, s.ops_page_at(MAIN, 2, 3).unwrap().0);
    assert_eq!(g, s.generation_token(MAIN));
    assert_eq!(s.patches_page_at(MAIN, 6, 3, ALL).unwrap().0, g);
}

fn json_len(r: &PatchRecord) -> u64 {
    serde_json::to_vec(r).unwrap().len() as u64
}

#[test]
fn max_bytes_cuts_the_page() {
    let e = env();
    let s = store(&e);
    let (_, all) = s.patches_page_at(MAIN, 0, ALL, ALL).unwrap();
    let (a, b) = (json_len(&all[0]), json_len(&all[1]));
    let revs = |max: u64| -> Vec<u64> {
        let (_, page) = s.patches_page_at(MAIN, 0, ALL, max).unwrap();
        page.iter().map(|r| r.rev).collect()
    };
    assert_eq!(revs(0), [1], "always at least one record");
    assert_eq!(revs(a), [1]);
    assert_eq!(revs(a + b - 1), [1]);
    assert_eq!(revs(a + b), [1, 2]);
    // `limit` and `maxBytes` together: the first one reached.
    let (_, page) = s.patches_page_at(MAIN, 0, 1, ALL).unwrap();
    assert_eq!(page.len(), 1);
}

#[test]
fn a_patch_over_4_mib_is_a_resync_record() {
    let e = env();
    let mut s = store(&e);
    // 16 000 markers with labels at the 256-character limit, 4 000 a record (a record is at
    // most 4 MiB too): the timeline the last one upserts is over 4 MiB, the one before is not.
    let label = "x".repeat(256);
    for n in 0..4 {
        let markers = (0..4_000)
            .map(|i| marker_as(&format!("$m{i}"), &label))
            .collect();
        commit(&mut s, MAIN, &format!("big{n}"), markers);
    }
    commit(&mut s, MAIN, "after", vec![asset()]);
    let (_, page) = s.patches_page_at(MAIN, 8, ALL, ALL).unwrap();
    assert_eq!(page.len(), 3);
    assert!(!page[0].resync && page[0].upserts.len() == 1);
    let big = serde_json::to_value(&page[1]).unwrap();
    assert_eq!(
        big,
        serde_json::json!({
            "rev": 10, "txId": "big3", "author": "ann", "branch": MAIN, "resync": true,
        })
    );
    // The page goes on past it, from the state after it.
    assert!(!page[2].resync);
    assert_eq!(
        page[2].upserts.iter().map(|u| u.id()).collect::<Vec<_>>(),
        [tg(&s, "a2")]
    );
}

#[test]
fn folded_start_is_rev_unavailable() {
    let e = env();
    let s = store(&e);
    // Fold revs 0..=3 as a compaction would (as `project_at`'s test does).
    let state3 = s.project_at(MAIN, 3).unwrap();
    let conn = Connection::open(s.db_path()).unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO snapshots (branch, seq, json) VALUES (?1, 3, ?2)",
        params![MAIN, serde_json::to_string(&state3).unwrap()],
    )
    .unwrap();
    conn.execute(
        "DELETE FROM snapshots WHERE branch = ?1 AND seq < 3",
        params![MAIN],
    )
    .unwrap();
    conn.execute(
        "DELETE FROM txs WHERE branch = ?1 AND seq <= 3",
        params![MAIN],
    )
    .unwrap();
    drop(conn);
    for after in [0, 1, 2] {
        let err = s.patches_page_at(MAIN, after, 10, ALL).unwrap_err();
        assert_eq!(err.code(), "REV_UNAVAILABLE", "after {after}: {err}");
        let e = fin_core::CoreError::from(err);
        assert_eq!(e.details["reason"], "folded");
        assert_eq!(e.details["rev"], after);
    }
    let (_, page) = s.patches_page_at(MAIN, 3, 10, ALL).unwrap();
    assert_eq!(page.iter().map(|r| r.rev).collect::<Vec<_>>(), [4, 5, 6]);
}

/// Makes the row at `rev` on main unreadable (not JSON) through a second connection.
fn damage(s: &Store, rev: u64) {
    let conn = Connection::open(s.db_path()).unwrap();
    let n = conn
        .execute(
            "UPDATE txs SET record_bytes = X'7B6E6F74206A736F6E' WHERE branch = ?1 AND seq = ?2",
            params![MAIN, rev as i64],
        )
        .unwrap();
    assert_eq!(n, 1);
}

fn assert_damaged(s: &Store, after: u64, limit: u64, rev: u64) {
    let err = s.patches_page_at(MAIN, after, limit, ALL).unwrap_err();
    let e = fin_core::CoreError::from(err);
    assert_eq!(e.code, "INVALID_FORMAT", "{e}");
    assert_eq!(e.details["seq"], rev);
}

#[test]
fn a_page_cut_by_max_bytes_reads_no_record_past_the_cut() {
    let e = env();
    let s = store(&e);
    let (_, all) = s.patches_page_at(MAIN, 0, ALL, ALL).unwrap();
    let a = json_len(&all[0]);
    // The page is cut after rev 1; rev 2 is the record that does not fit, rev 3 is damaged.
    damage(&s, 3);
    let (_, page) = s.patches_page_at(MAIN, 0, ALL, a).unwrap();
    assert_eq!(page, all[..1]);
    let (_, page) = s.patches_page_at(MAIN, 1, ALL, json_len(&all[1])).unwrap();
    assert_eq!(page, all[1..2]);
    // The next page reaches the damage and reports it.
    assert_damaged(&s, 2, ALL, 3);
    assert_damaged(&s, 1, ALL, 3);
}

#[test]
fn a_page_cut_by_limit_reads_no_record_past_the_cut() {
    let e = env();
    let s = store(&e);
    let (_, all) = s.patches_page_at(MAIN, 0, ALL, ALL).unwrap();
    damage(&s, 3);
    for after in [0, 1] {
        let (_, page) = s.patches_page_at(MAIN, after, 1, ALL).unwrap();
        assert_eq!(page, all[after as usize..after as usize + 1]);
    }
    assert_damaged(&s, 2, 1, 3);
}

#[test]
fn a_records_kind_is_its_ops_page_links() {
    let e = env();
    let mut s = store(&e);
    let created = s
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "ann".into(),
            name: Some("feature".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap();
    let child = created.branch.id;
    commit(&mut s, &child, "f1", vec![marker("feature")]);
    let kinds_on = |branch: &str| {
        let (_, page) = s.patches_page_at(branch, 0, ALL, ALL).unwrap();
        let (_, ops) = s.ops_page_at(branch, 0, ALL).unwrap();
        assert_eq!(page.len(), ops.len(), "{branch}");
        let kinds: Vec<Option<RecordKind>> = ops
            .iter()
            .map(|c| {
                c.link
                    .as_deref()
                    .map(|l| l.kind())
                    .filter(|k| *k != RecordKind::Edit)
            })
            .collect();
        assert_eq!(
            page.iter().map(|r| r.kind).collect::<Vec<_>>(),
            kinds,
            "{branch}"
        );
        kinds
    };
    // The undo on main; the `branch` record is the new branch's own first record (U2 stage 2:
    // main's log no longer holds it), with its edit after it.
    let kinds = kinds_on(MAIN);
    assert!(kinds.contains(&Some(RecordKind::Undo)), "{kinds:?}");
    assert!(kinds.contains(&None));
    assert!(!kinds.contains(&Some(RecordKind::Branch)), "{kinds:?}");
    let kinds = kinds_on(&child);
    assert!(kinds.contains(&Some(RecordKind::Branch)), "{kinds:?}");
    assert!(kinds.contains(&None));
}

// A page starts from the previous page's end state (#366). Each test damages a row below that
// state's rev after the first page: only a rebuild of the start state reads it.

/// Sets a meta value of the store's database through a second connection.
fn set_meta(s: &Store, key: &str, value: &str) {
    let conn = Connection::open(s.db_path()).unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .unwrap();
}

#[test]
fn a_page_starts_from_the_previous_pages_end() {
    let e = env();
    let s = store(&e);
    let (_, rest) = s.patches_page_at(MAIN, 2, ALL, ALL).unwrap();
    let (_, first) = s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    assert_eq!(first.iter().map(|r| r.rev).collect::<Vec<_>>(), [1, 2]);
    damage(&s, 1);
    // The control: the store can no longer rebuild the state after rev 2.
    assert!(s.project_at(MAIN, 2).is_err());
    let (_, page) = s.patches_page_at(MAIN, 2, ALL, ALL).unwrap();
    assert_eq!(page, rest);
}

#[test]
fn an_end_state_is_used_once() {
    let e = env();
    let s = store(&e);
    let (_, all) = s.patches_page_at(MAIN, 0, ALL, ALL).unwrap();
    s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    damage(&s, 1);
    let (_, page) = s.patches_page_at(MAIN, 2, 1, ALL).unwrap();
    assert_eq!(page, all[2..3]);
    // Taken by that page: the same read again rebuilds the start state and meets the damage.
    assert_damaged(&s, 2, 1, 1);
    // The page that read it left its own end, at rev 3.
    let (_, page) = s.patches_page_at(MAIN, 3, ALL, ALL).unwrap();
    assert_eq!(page, all[3..]);
}

#[test]
fn an_end_state_of_another_generation_is_not_used() {
    let e = env();
    let s = store(&e);
    s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    set_meta(&s, &format!("generation.{MAIN}"), "1");
    let (generation, page) = s.patches_page_at(MAIN, 2, ALL, ALL).unwrap();
    assert_eq!(generation.n, 1);
    assert_page_matches(&s, MAIN, 2, &page);
    s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    set_meta(&s, &format!("generation.{MAIN}"), "2");
    damage(&s, 1);
    assert_damaged(&s, 2, ALL, 1);
}

#[test]
fn an_end_state_whose_record_changed_is_not_used() {
    let e = env();
    let s = store(&e);
    s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    let conn = Connection::open(s.db_path()).unwrap();
    let n = conn
        .execute(
            "UPDATE txs SET tx_hash = 'other' WHERE branch = ?1 AND seq = 2",
            params![MAIN],
        )
        .unwrap();
    assert_eq!(n, 1);
    drop(conn);
    damage(&s, 1);
    assert_damaged(&s, 2, ALL, 1);
}

#[test]
fn an_end_state_is_its_branchs_only() {
    let e = env();
    let mut s = store(&e);
    let created = s
        .create_branch(BranchCreate {
            tx_id: "b1".into(),
            author: "ann".into(),
            name: Some("feature".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap();
    let br = created.branch.id.clone();
    commit(&mut s, &br, "f1", vec![marker("feature")]);
    let (_, rest) = s.patches_page_at(MAIN, 2, ALL, ALL).unwrap();
    s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    damage(&s, 1);
    // The branch's records below its fork are main's, but main's end state is not the branch's.
    let err = s.patches_page_at(&br, 2, ALL, ALL).unwrap_err();
    let err = fin_core::CoreError::from(err);
    assert_eq!(
        (err.code.as_str(), &err.details["seq"]),
        ("INVALID_FORMAT", &serde_json::json!(1))
    );
    // Main's page still has it.
    let (_, page) = s.patches_page_at(MAIN, 2, ALL, ALL).unwrap();
    assert_eq!(page, rest);
}

#[test]
fn a_catch_up_cut_by_max_bytes_equals_one_page() {
    let e = env();
    let s = store(&e);
    let (_, all) = s.patches_page_at(MAIN, 0, ALL, ALL).unwrap();
    let (_, mut got) = s
        .patches_page_at(MAIN, 0, ALL, json_len(&all[0]) + json_len(&all[1]))
        .unwrap();
    assert_eq!(got.len(), 2);
    damage(&s, 1);
    let mut pages = 1;
    loop {
        let after = got.last().unwrap().rev;
        if after as usize == all.len() {
            break;
        }
        let (_, page) = s
            .patches_page_at(MAIN, after, ALL, json_len(&all[after as usize]))
            .unwrap();
        assert!(!page.is_empty(), "no record after {after}");
        got.extend(page);
        pages += 1;
    }
    assert!(pages >= 3, "{pages}");
    assert_eq!(got, all);
}

#[test]
fn a_head_the_store_cannot_catch_up_with_is_the_pages_error() {
    let e = env();
    let s = store(&e);
    s.patches_page_at(MAIN, 0, 2, ALL).unwrap();
    // The head row is replaced by one the store cannot read, as another writer's broken commit.
    let conn = Connection::open(s.db_path()).unwrap();
    conn.execute(
        "UPDATE txs SET record_bytes = X'7B6E6F74206A736F6E', tx_hash = 'other' WHERE branch = ?1 AND seq = 6",
        params![MAIN],
    )
    .unwrap();
    drop(conn);
    assert!(s.project_at(MAIN, 2).is_err());
    let err = fin_core::CoreError::from(s.patches_page_at(MAIN, 2, 1, ALL).unwrap_err());
    assert_eq!(
        (err.code.as_str(), &err.details["seq"]),
        ("INVALID_FORMAT", &serde_json::json!(6))
    );
}

#[test]
fn an_end_state_is_kept_across_a_snapshot() {
    let e = env();
    let s = store(&e);
    // A snapshot row at rev 2 that holds the replay's state (a consistent store).
    let at2 = s.project_at(MAIN, 2).unwrap();
    let conn = Connection::open(s.db_path()).unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO snapshots (branch, seq, json) VALUES (?1, 2, ?2)",
        params![MAIN, serde_json::to_string(&at2).unwrap()],
    )
    .unwrap();
    drop(conn);
    let (_, rest) = s.patches_page_at(MAIN, 3, ALL, ALL).unwrap();
    // Across it, ending at rev 3; then the rebuild of rev 3 would read row 3 (from the snapshot).
    s.patches_page_at(MAIN, 1, 2, ALL).unwrap();
    let conn = Connection::open(s.db_path()).unwrap();
    conn.execute(
        "UPDATE txs SET record_bytes = X'7B6E6F74206A736F6E' WHERE branch = ?1 AND seq = 3",
        params![MAIN],
    )
    .unwrap();
    drop(conn);
    assert!(s.project_at(MAIN, 3).is_err());
    let (_, page) = s.patches_page_at(MAIN, 3, ALL, ALL).unwrap();
    assert_eq!(page, rest);
}
