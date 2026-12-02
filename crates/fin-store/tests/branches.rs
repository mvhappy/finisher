//! Branches derived from the log (plan 4B Task 8): `branch` and `branchSet` records on the
//! branch's own log (U2 stage 2, spec 4 §4.9.2), the index, names and references, archived
//! branches.

use std::path::PathBuf;

use fin_core::branch::BranchState;
use fin_core::{
    CommittedTx, CoreError, Link, Op, Project, Rational, SCHEMA_VERSION, Tx, VideoInfo,
};
use fin_store::{At, BranchCreate, BranchCreated, BranchSet, MAIN, Store, StoreError};
use rusqlite::{Connection, params};
use tempfile::TempDir;

use crate::integration_support;
use integration_support::{tag, tg};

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
        author: "test".into(),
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
        secs(60),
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

/// A clip of the asset `s` minted first (`a1_<tag>`).
fn insert(s: &Store, id: &str, at: i64, duration: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: tg(s, "a1"),
            source_in: secs(0),
            speed: fin_core::Rational::from_int(1),
        },
    }
    .into()
}

fn clips(p: &Project) -> Vec<(String, Rational, Rational)> {
    p.timelines[0].tracks[0]
        .items
        .iter()
        .map(|c| (c.id.clone(), c.start, c.duration))
        .collect()
}

fn code(e: StoreError) -> CoreError {
    e.into()
}

fn conn(s: &Store) -> Connection {
    Connection::open(s.db_path()).unwrap()
}

fn hash_at(s: &Store, branch: &str, seq: u64) -> String {
    conn(s)
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

/// Everything a write could leave behind, for "nothing was written" checks.
fn rows(s: &Store) -> Vec<String> {
    let c = conn(s);
    let mut out = vec![];
    for q in [
        "SELECT branch || ':' || seq || ':' || tx_id FROM txs ORDER BY branch, seq",
        "SELECT branch || ':' || seq FROM snapshots ORDER BY branch, seq",
        "SELECT tag || ':' || kind || '=' || next FROM id_counters ORDER BY tag, kind",
        "SELECT tx_id || ':' || kind FROM record_links ORDER BY tx_id",
        "SELECT id || ':' || name || ':' || archived FROM branches ORDER BY id",
    ] {
        let mut stmt = c.prepare(q).unwrap();
        let r = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        out.extend(r.map(Result::unwrap));
    }
    out
}

/// Main at rev 2: the asset, then `c1` at 0 for 5 s.
fn project(e: &Env) -> Store {
    let mut s = Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap();
    s.commit(tx("m1", MAIN, 0, vec![asset()])).unwrap();
    s.commit(tx("m2", MAIN, 1, vec![insert(&s, "$c", 0, 5)]))
        .unwrap();
    s
}

fn create(id: &str, from: &str, name: Option<&str>) -> BranchCreate {
    BranchCreate {
        tx_id: id.into(),
        author: "ann".into(),
        name: name.map(String::from),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    }
}

fn set(id: &str, branch: &str, name: Option<&str>, archived: Option<bool>) -> BranchSet {
    BranchSet {
        tx_id: id.into(),
        author: "ann".into(),
        branch: branch.into(),
        name: name.map(String::from),
        archived,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    }
}

fn new_branch(s: &mut Store, id: &str, from: &str, name: &str) -> BranchCreated {
    s.create_branch(create(id, from, Some(name))).unwrap()
}

/// The creating device's hash a `branch` record carries (64 lowercase hex).
fn appender(c: &CommittedTx) -> Option<String> {
    let Some(Link::Branch { appender, .. }) = c.link.as_deref() else {
        panic!("not a branch record: {:?}", c.link)
    };
    let a = appender
        .clone()
        .expect("a branch record names its appender");
    assert!(
        a.len() == 64
            && a.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "{a}"
    );
    Some(a)
}

/// The `branch` record is the child's first record (seq `forkSeq + 1`); the parent's head
/// does not move.
#[test]
fn create_branch_writes_branch_record_first_on_child() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let fork_hash = hash_at(&s, MAIN, 2);
    let c = new_branch(&mut s, "b1", MAIN, "feature");
    assert!(!c.dry_run);
    assert_eq!(c.record.rev, 3);
    assert_eq!(c.record.tx.branch, br1.as_str());
    assert_eq!(c.record.tx.base_rev, 2);
    assert_eq!(c.record.tx.author, "ann");
    assert!(c.record.tx.ops.is_empty());
    assert_eq!(
        c.record.link.as_deref(),
        Some(&Link::Branch {
            branch_id: br1.as_str().into(),
            name: "feature".into(),
            fork_seq: 2,
            fork_hash: Some(fork_hash.clone()),
            epoch: 1,
            recovers: None,
            parent: Some(MAIN.into()),
            appender: appender(&c.record),
        })
    );
    assert_eq!(s.head(MAIN), 2);
    let v = &c.branch;
    assert_eq!(
        (v.id.as_str(), v.name.as_str(), v.display.as_str()),
        (br1.as_str(), "feature", "feature")
    );
    assert_eq!(
        (v.parent.as_deref(), v.fork_seq, v.head),
        (Some(MAIN), 2, 3)
    );
    assert_eq!(
        (v.state, v.created_by.as_str()),
        (BranchState::Active, "ann")
    );

    // The record and its link row are on the child, as is the index row.
    let c2 = conn(&s);
    let kind: String = c2
        .query_row(
            "SELECT kind FROM txs WHERE branch = ?1 AND seq = 3",
            [&br1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kind, "branch");
    let link: (String, String, String) = c2
        .query_row(
            "SELECT branch, targets, name FROM record_links WHERE tx_id = 'b1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        link,
        (br1.clone(), format!("[\"{br1}\"]"), "feature".into())
    );
    let row: (String, String, i64, Option<String>, i64, String) = c2
        .query_row(
            "SELECT name, parent, fork_seq, fork_hash, created_seq, created_by FROM branches
             WHERE id = ?1",
            [&br1],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "feature".into(),
            "main".into(),
            2,
            Some(fork_hash),
            3,
            "ann".into()
        )
    );

    let all = s.branches(false).unwrap();
    let ids: Vec<(&str, u64)> = all.iter().map(|b| (b.id.as_str(), b.head)).collect();
    assert_eq!(ids, vec![("main", 2), (br1.as_str(), 3)]);
}

/// The head is its branch record (`forkSeq + 1`); the state is the parent's at the fork.
#[test]
fn branch_head_is_its_branch_record_and_state_matches_parent_at_fork() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let (_, at_fork) = s.snapshot(MAIN).unwrap();
    new_branch(&mut s, "b1", MAIN, "feature");
    // Main moves on; the branch keeps the state at its fork.
    s.commit(tx("m3", MAIN, 2, vec![insert(&s, "$d", 5, 3)]))
        .unwrap();
    assert_eq!(s.head(br1.as_str()), 3);
    assert_eq!(s.snapshot(br1.as_str()).unwrap(), (3, at_fork.clone()));
    // The fork state is stored as the child's snapshot (Decision 14).
    let json: String = conn(&s)
        .query_row(
            "SELECT json FROM snapshots WHERE branch = ?1 AND seq = 2",
            [&br1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(serde_json::from_str::<Project>(&json).unwrap(), at_fork);
    // A reopened store sees the same.
    drop(s);
    let s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(s.snapshot(br1.as_str()).unwrap(), (3, at_fork));
}

/// The branch record (seq 3) links to the fork hash; the first edit lands above it.
#[test]
fn first_record_on_branch_links_to_fork_hash_and_seq_continues() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    let parent_of = |s: &Store, seq: u64| -> Option<String> {
        conn(s)
            .query_row(
                "SELECT parent_hash FROM txs WHERE branch = ?1 AND seq = ?2",
                params![br1, seq as i64],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(parent_of(&s, 3), Some(hash_at(&s, MAIN, 2)));
    let c = s
        .commit(tx("f4", br1.as_str(), 3, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    assert_eq!(c.rev, 4);
    assert_eq!(c.tx.branch, br1.as_str());
    assert_eq!(parent_of(&s, 4), Some(hash_at(&s, br1.as_str(), 3)));
    let c = s
        .commit(tx("f5", br1.as_str(), 4, vec![insert(&s, "$f", 0, 1)]))
        .unwrap();
    assert_eq!(c.rev, 5);
    assert_eq!(s.head(br1.as_str()), 5);
    assert_eq!(s.head(MAIN), 2, "main got nothing");
}

#[test]
fn from_older_seq_forks_there() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let br2 = tg(&s, "br2");
    let at1 = s.ops_since(MAIN, 0).unwrap()[0].clone();
    let mut r = create("b1", MAIN, Some("early"));
    r.at = Some(At::Seq(1));
    let c = s.create_branch(r).unwrap();
    assert_eq!(
        c.record.rev, 2,
        "the record goes right above the fork, on the child"
    );
    assert_eq!(
        c.record.link.as_deref(),
        Some(&Link::Branch {
            branch_id: br1.as_str().into(),
            name: "early".into(),
            fork_seq: 1,
            fork_hash: Some(hash_at(&s, MAIN, 1)),
            epoch: 1,
            recovers: None,
            parent: Some(MAIN.into()),
            appender: appender(&c.record),
        })
    );
    assert_eq!(c.branch.head, 2);
    let (rev, p) = s.snapshot(br1.as_str()).unwrap();
    assert_eq!(rev, 2);
    assert!(clips(&p).is_empty(), "main's c1 came at 2");
    assert_eq!(s.ops_since(br1.as_str(), 0).unwrap(), vec![at1, c.record]);

    // A fork below a branch's own fork reads the grandparent.
    let mut r = create("b2", br1.as_str(), Some("earlier"));
    r.at = Some(At::Seq(1));
    let c = s.create_branch(r).unwrap();
    assert_eq!(c.record.tx.branch, br2.as_str());
    assert_eq!((c.record.rev, c.branch.fork_seq), (2, 1));
    assert_eq!(c.branch.parent.as_deref(), Some(br1.as_str()));
    assert_eq!(s.snapshot(br2.as_str()).unwrap().0, 2);

    // Beyond the head is refused; so are checkpoints, until Task 15.
    let mut r = create("b3", MAIN, Some("late"));
    r.at = Some(At::Seq(9));
    assert_eq!(code(s.create_branch(r).unwrap_err()).code, "INVALID_OP");
    let mut r = create("b3", MAIN, Some("late"));
    r.at = Some(At::Checkpoint("cut".into()));
    let err = code(s.create_branch(r).unwrap_err());
    assert_eq!(
        (err.code.as_str(), &err.details["kind"]),
        ("NOT_FOUND", &serde_json::json!("checkpoint"))
    );
}

#[test]
fn fork_at_zero_has_null_fork_hash() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let mut r = create("b1", MAIN, Some("blank"));
    r.at = Some(At::Seq(0));
    let c = s.create_branch(r).unwrap();
    assert_eq!(
        c.record.link.as_deref(),
        Some(&Link::Branch {
            branch_id: br1.as_str().into(),
            name: "blank".into(),
            fork_seq: 0,
            fork_hash: None,
            epoch: 1,
            recovers: None,
            parent: Some(MAIN.into()),
            appender: appender(&c.record),
        })
    );
    let (rev, p) = s.snapshot(br1.as_str()).unwrap();
    assert_eq!(rev, 1);
    assert!(p.assets.is_empty());
    // The branch record (seq 1) is the one on the null fork hash.
    let parent: Option<String> = conn(&s)
        .query_row(
            "SELECT parent_hash FROM txs WHERE branch = ?1 AND seq = 1",
            [&br1],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(parent, None);
    let c = s.commit(tx("z1", br1.as_str(), 1, vec![asset()])).unwrap();
    assert_eq!(c.rev, 2);
}

#[test]
fn duplicate_active_name_refused_name_taken() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    let before = rows(&s);
    for name in ["feature", "FEATURE"] {
        let err = code(s.create_branch(create("b2", MAIN, Some(name))).unwrap_err());
        assert_eq!(err.code, "NAME_TAKEN");
        assert_eq!(err.details["name"], name);
        assert_eq!(err.details["branch"], br1.as_str());
        assert!(err.fix.is_some());
    }
    // A bad name is refused before anything else.
    let err = code(
        s.create_branch(create("b2", MAIN, Some("main")))
            .unwrap_err(),
    );
    assert_eq!(err.code, "INVALID_NAME");
    // Renaming onto a taken name too; renaming to a new case of one's own name is not.
    new_branch(&mut s, "b2", MAIN, "other");
    let err = code(
        s.set_branch(set("r1", "other", Some("Feature"), None))
            .unwrap_err(),
    );
    assert_eq!(err.code, "NAME_TAKEN");
    s.set_branch(set("r2", "feature", Some("Feature"), None))
        .unwrap();
    assert_eq!(s.resolve_branch("feature").unwrap(), br1.as_str());
    assert_ne!(rows(&s), before);
}

#[test]
fn archived_name_can_be_reused() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let br2 = tg(&s, "br2");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.set_branch(set("a1", "feature", None, Some(true)))
        .unwrap();
    let c = new_branch(&mut s, "b2", MAIN, "feature");
    assert_eq!(c.branch.id, br2.as_str());
    assert_eq!(s.resolve_branch("feature").unwrap(), br2.as_str());
    assert_eq!(
        s.resolve_branch(format!("feature#{br1}").as_str()).unwrap(),
        br1.as_str()
    );
    // Listings hide archived branches unless asked; an archived one shows as name#id.
    let shown: Vec<String> = s
        .branches(false)
        .unwrap()
        .into_iter()
        .map(|b| b.display)
        .collect();
    assert_eq!(shown, vec!["main", "feature"]);
    let all: Vec<(String, BranchState)> = s
        .branches(true)
        .unwrap()
        .into_iter()
        .map(|b| (b.display, b.state))
        .collect();
    assert_eq!(
        all,
        vec![
            ("main".into(), BranchState::Active),
            (format!("feature#{br1}"), BranchState::Archived),
            ("feature".into(), BranchState::Active),
        ]
    );
}

#[test]
fn restore_onto_taken_name_needs_as() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let br2 = tg(&s, "br2");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.set_branch(set("a1", br1.as_str(), None, Some(true)))
        .unwrap();
    new_branch(&mut s, "b2", MAIN, "feature");
    let err = code(
        s.set_branch(set("a2", br1.as_str(), None, Some(false)))
            .unwrap_err(),
    );
    assert_eq!(err.code, "NAME_TAKEN");
    assert_eq!(err.details["branch"], br2.as_str());
    assert!(
        err.fix.as_deref().unwrap().contains("--restore --as"),
        "{:?}",
        err.fix
    );
    // An archived branch may be renamed without restoring it, even to a name an active
    // branch holds: archived names hold nothing.
    s.set_branch(set(
        "a3",
        format!("feature#{br1}").as_str(),
        Some("Feature"),
        None,
    ))
    .unwrap();
    // `--restore --as <new>`.
    let c = s
        .set_branch(set(
            "a4",
            format!("Feature#{br1}").as_str(),
            Some("feature-old"),
            Some(false),
        ))
        .unwrap();
    assert_eq!(
        c.link.as_deref(),
        Some(&Link::BranchSet {
            branch_id: br1.as_str().into(),
            name: Some("feature-old".into()),
            archived: Some(false),
            recovers: None,
            appender: None,
            from: None,
            at: None,
        })
    );
    assert_eq!(s.resolve_branch("feature-old").unwrap(), br1.as_str());
    assert_eq!(s.resolve_branch("feature").unwrap(), br2.as_str());
}

/// A `branchSet` goes on the branch's own log, at its head (U2 stage 2, spec 4 §4.9.2).
#[test]
fn rename_and_archive_are_branch_set_on_own_log() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let br2 = tg(&s, "br2");
    new_branch(&mut s, "b1", MAIN, "feature");
    new_branch(&mut s, "b2", "feature", "deep");
    let r = s
        .set_branch(set("r1", "deep", Some("deeper"), None))
        .unwrap();
    // br2 forks br1 at its head 3, its branch record at 4: the rename is on br2's log at 5.
    assert_eq!((r.tx.branch.as_str(), r.rev), (br2.as_str(), 5));
    assert!(r.tx.ops.is_empty());
    assert_eq!(
        r.link.as_deref(),
        Some(&Link::BranchSet {
            branch_id: br2.as_str().into(),
            name: Some("deeper".into()),
            archived: None,
            recovers: None,
            appender: None,
            from: None,
            at: None,
        })
    );
    let a = s
        .set_branch(set("r2", "feature", None, Some(true)))
        .unwrap();
    assert_eq!((a.tx.branch.as_str(), a.rev), (br1.as_str(), 4));
    assert_eq!(s.head(MAIN), 2, "the parent never moves");
    let views = s.branches(true).unwrap();
    let v1 = views.iter().find(|b| b.id == br1).unwrap();
    assert_eq!(v1.state, BranchState::Archived);
    let v2 = views.iter().find(|b| b.id == br2).unwrap();
    assert_eq!((v2.name.as_str(), v2.fork_seq, v2.head), ("deeper", 3, 5));
    // Nothing to set is refused.
    let err = code(s.set_branch(set("r3", "deeper", None, None)).unwrap_err());
    assert_eq!(err.code, "INVALID_OP");
    // A child of an archived branch still takes its own set.
    let a = s.set_branch(set("r4", "deeper", None, Some(true))).unwrap();
    assert_eq!((a.tx.branch.as_str(), a.rev), (br2.as_str(), 6));
    // A dry run writes nothing.
    let before = rows(&s);
    let mut d = set("r5", format!("deeper#{br2}").as_str(), None, Some(false));
    d.dry_run = true;
    let planned = s.set_branch(d).unwrap();
    // An archived branch takes its own restore.
    assert_eq!((planned.tx.branch.as_str(), planned.rev), (br2.as_str(), 7));
    assert_eq!(rows(&s), before);
}

#[test]
fn archived_branch_refuses_commits() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.set_branch(set("a1", "feature", None, Some(true)))
        .unwrap();
    for r in [br1.clone(), format!("feature#{br1}")] {
        let r = r.as_str();
        let err = code(
            s.commit(tx("x", r, 2, vec![insert(&s, "$e", 0, 2)]))
                .unwrap_err(),
        );
        assert_eq!(err.code, "BRANCH_ARCHIVED", "{r}");
        assert_eq!(err.details["branch"], br1.as_str());
        assert_eq!(
            err.fix.as_deref(),
            Some(format!("fin branch archive {br1} --restore").as_str())
        );
    }
    // By its old name it is not found at all.
    let err = code(
        s.commit(tx("x", "feature", 2, vec![insert(&s, "$e", 0, 2)]))
            .unwrap_err(),
    );
    assert_eq!(err.code, "BRANCH_NOT_FOUND");
    // No branch forks from it either.
    let err = code(
        s.create_branch(create("b2", br1.as_str(), Some("child")))
            .unwrap_err(),
    );
    assert_eq!(err.code, "BRANCH_ARCHIVED");
    // Restored, it takes commits again.
    s.set_branch(set("a2", br1.as_str(), None, Some(false)))
        .unwrap();
    s.commit(tx("x", "feature", 2, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
}

#[test]
fn main_cannot_be_renamed_or_archived() {
    let e = env();
    let mut s = project(&e);
    for (name, archived) in [
        (Some("trunk"), None),
        (None, Some(true)),
        (None, Some(false)),
    ] {
        let err = code(s.set_branch(set("m", MAIN, name, archived)).unwrap_err());
        assert_eq!(err.code, "INVALID_OP");
        assert_eq!(err.details["branch"], MAIN);
    }
    assert_eq!(s.head(MAIN), 2);
}

#[test]
fn resolve_by_name_or_id_everywhere() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let br2 = tg(&s, "br2");
    let br7 = tg(&s, "br7");
    new_branch(&mut s, "b1", MAIN, "feature");
    let c = s
        .commit(tx("f4", "Feature", 3, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    // The stored intent holds the id.
    assert_eq!(c.tx.branch, br1.as_str());
    assert_eq!(
        s.ops_since(br1.as_str(), 3).unwrap()[0].tx.branch,
        br1.as_str()
    );
    for r in [
        br1.clone(),
        "feature".into(),
        "FEATURE".into(),
        format!("feature#{br1}"),
    ] {
        let r = r.as_str();
        assert_eq!(s.resolve_branch(r).unwrap(), br1.as_str(), "{r}");
        assert_eq!(s.head(r), 4, "{r}");
        assert_eq!(s.snapshot(r).unwrap().0, 4, "{r}");
        assert_eq!(s.ops_since(r, 3).unwrap(), vec![c.clone()], "{r}");
        assert_eq!(s.ops_since_at(r, 3).unwrap().1, vec![c.clone()], "{r}");
        assert_eq!(s.generation(r), 0);
    }
    // A retried commit by name dedupes on its txId.
    let again = s
        .commit(tx("f4", "feature", 3, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    assert_eq!(again, c);
    // A truncated id (`br1` of `br1_<tag>`) names nothing either.
    for bad in [
        "nope".into(),
        format!("feature#{br2}"),
        br7,
        "br1".into(),
        "br7".into(),
    ] {
        let bad = bad.as_str();
        let err = code(s.resolve_branch(bad).unwrap_err());
        assert_eq!(err.code, "BRANCH_NOT_FOUND", "{bad}");
        assert_eq!(err.details["branch"], bad);
        assert_eq!(s.head(bad), 0);
        assert_eq!(code(s.snapshot(bad).unwrap_err()).code, "BRANCH_NOT_FOUND");
        assert_eq!(
            code(s.ops_since(bad, 0).unwrap_err()).code,
            "BRANCH_NOT_FOUND"
        );
    }
}

#[test]
fn ops_since_below_fork_reads_parent() {
    let e = env();
    let mut s = project(&e);
    let main = s.ops_since(MAIN, 0).unwrap();
    let b = new_branch(&mut s, "b1", MAIN, "feature").record;
    let with = |m: &[CommittedTx]| [m, std::slice::from_ref(&b)].concat();
    assert_eq!(s.ops_since("feature", 0).unwrap(), with(&main));
    assert_eq!(s.ops_since("feature", 1).unwrap(), with(&main[1..]));
    // Above the fork only the branch's own: its branch record (seq 3).
    assert_eq!(s.ops_since("feature", 2).unwrap(), vec![b]);
    assert_eq!(s.ops_since("feature", 3).unwrap(), vec![]);
    // Main holds no branch record.
    assert_eq!(s.ops_since(MAIN, 2).unwrap(), vec![]);
}

#[test]
fn stale_base_below_fork_rebases_over_lineage() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    // Built at rev 1, before main's c1: rebased over main's rev 2 and the branch record.
    let c = s
        .commit(tx("f-stale", "feature", 1, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    assert_eq!((c.rev, c.tx.base_rev), (4, 3));
    let (_, p) = s.snapshot(br1.as_str()).unwrap();
    assert_eq!(
        clips(&p),
        vec![
            (tg(&s, "c1"), secs(0), secs(5)),
            (tg(&s, "c2"), secs(5), secs(2)),
        ]
    );
}

#[test]
fn recompute_matches_incremental() {
    let e = env();
    let mut s = project(&e);
    new_branch(&mut s, "b1", MAIN, "feature");
    new_branch(&mut s, "b2", "feature", "deep");
    new_branch(&mut s, "b3", MAIN, "other");
    s.set_branch(set("r1", "deep", Some("deeper"), None))
        .unwrap();
    s.set_branch(set("r2", "other", None, Some(true))).unwrap();
    s.commit(tx("f", "deeper", 2, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    // A link row whose record is gone is collected.
    conn(&s)
        .execute(
            "INSERT INTO record_links (tx_id, branch, seq, kind, author) VALUES ('gone', 'main', 99, 'checkpoint', 'x')",
            [],
        )
        .unwrap();
    let table = |s: &Store| -> Vec<String> {
        let c = conn(s);
        let mut stmt = c
            .prepare(
                "SELECT id || '|' || name || '|' || IFNULL(parent, '-') || '|' || fork_seq || '|'
                        || IFNULL(fork_hash, '-') || '|' || IFNULL(created_seq, '-') || '|'
                        || created_by || '|' || created_at || '|' || archived || '|' || merged
                 FROM branches ORDER BY id",
            )
            .unwrap();
        let r = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        r.map(Result::unwrap).collect()
    };
    let before = table(&s);
    assert_eq!(before.len(), 4);
    let links = |s: &Store| -> i64 {
        conn(s)
            .query_row("SELECT COUNT(*) FROM record_links", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(links(&s), 6);
    s.recompute_derived_for_test().unwrap();
    assert_eq!(table(&s), before);
    assert_eq!(links(&s), 5);
}

#[test]
fn branch_ids_never_reused_after_reopen() {
    let e = env();
    let mut s = project(&e);
    let br2 = tg(&s, "br2");
    let br3 = tg(&s, "br3");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.set_branch(set("a1", "feature", None, Some(true)))
        .unwrap();
    drop(s);
    let mut s = Store::open(&e.data, &e.dir).unwrap();
    let c = new_branch(&mut s, "b2", MAIN, "feature");
    assert_eq!(c.branch.id, br2.as_str());
    // A failed create consumes no id.
    assert!(
        s.create_branch(create("b3", MAIN, Some("feature")))
            .is_err()
    );
    assert_eq!(
        new_branch(&mut s, "b4", MAIN, "third").branch.id,
        br3.as_str()
    );
}

#[test]
fn create_branch_dry_run_writes_nothing() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    let before = rows(&s);
    let mut r = create("b1", MAIN, Some("feature"));
    r.dry_run = true;
    let planned = s.create_branch(r).unwrap();
    assert!(planned.dry_run);
    assert_eq!(
        (planned.branch.id.as_str(), planned.branch.head),
        (br1.as_str(), 3)
    );
    assert_eq!(planned.record.rev, 3);
    assert_eq!(rows(&s), before);
    assert_eq!(s.head(MAIN), 2);
    assert_eq!(
        code(s.resolve_branch("feature").unwrap_err()).code,
        "BRANCH_NOT_FOUND"
    );

    // On a follower too (no lease): planned against the local database, nothing kept.
    let mut f = Store::open(&e.data, &e.dir).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand). A real
    // create would not need `main`'s: a new branch takes its own lease (spec 4 §4.9.3).
    f.acquire_for_test(MAIN);
    assert!(f.read_only_for(MAIN).is_some());
    let mut r = create("b1", MAIN, Some("feature"));
    r.dry_run = true;
    let planned = f.create_branch(r).unwrap();
    assert_eq!(planned.branch.id, br1.as_str());
    assert_eq!(rows(&f), before);

    // The real create gets the id the dry runs planned.
    assert_eq!(
        new_branch(&mut s, "b1", MAIN, "feature").branch.id,
        br1.as_str()
    );
}

#[test]
fn branch_args_hash_is_stored_and_checked_on_retry() {
    let e = env();
    let mut s = project(&e);
    let h1 = format!("blake3:{}", "a".repeat(64));
    let h2 = format!("blake3:{}", "b".repeat(64));
    let mut c = create("b1", MAIN, Some("feature"));
    c.args_hash = Some(h1.clone());
    let first = s.create_branch(c.clone()).unwrap();
    assert_eq!(first.record.tx.args_hash.as_deref(), Some(h1.as_str()));
    assert_eq!(s.create_branch(c.clone()).unwrap().record, first.record);
    c.args_hash = Some(h2.clone());
    assert_eq!(
        code(s.create_branch(c).unwrap_err()).code,
        "IDEM_KEY_REUSED"
    );
    let mut bad = create("b2", MAIN, None);
    bad.args_hash = Some("nope".into());
    assert_eq!(code(s.create_branch(bad).unwrap_err()).code, "INVALID_OP");

    let mut r = set("r1", "feature", Some("renamed"), None);
    r.args_hash = Some(h1.clone());
    let rec = s.set_branch(r.clone()).unwrap();
    assert_eq!(rec.tx.args_hash.as_deref(), Some(h1.as_str()));
    assert_eq!(s.set_branch(r.clone()).unwrap(), rec);
    r.args_hash = Some(h2);
    assert_eq!(code(s.set_branch(r).unwrap_err()).code, "IDEM_KEY_REUSED");
}

#[test]
fn create_branch_retry_same_tx_id_returns_first() {
    let e = env();
    let mut s = project(&e);
    let first = new_branch(&mut s, "b1", MAIN, "feature");
    let before = rows(&s);
    // The retry is answered from the log, whatever else it asks.
    let again = s.create_branch(create("b1", MAIN, Some("other"))).unwrap();
    assert_eq!(again.record, first.record);
    assert_eq!(again.branch, first.branch);
    assert_eq!(rows(&s), before);
    // A set retry likewise.
    let r = s
        .set_branch(set("r1", "feature", Some("renamed"), None))
        .unwrap();
    assert_eq!(
        s.set_branch(set("r1", "renamed", None, Some(true)))
            .unwrap(),
        r
    );
    // The key of another kind of record is reused.
    let err = code(s.create_branch(create("r1", MAIN, Some("x"))).unwrap_err());
    assert_eq!(err.code, "IDEM_KEY_REUSED");
    let err = code(
        s.set_branch(set("m1", "renamed", Some("y"), None))
            .unwrap_err(),
    );
    assert_eq!(err.code, "IDEM_KEY_REUSED");
}

#[test]
fn default_try_name_uses_branch_id() {
    let e = env();
    let mut s = project(&e);
    let t = tag(&s);
    let br1 = tg(&s, "br1");
    let br3 = tg(&s, "br3");
    // The default name carries the tag (spec 4 §4.9.1), so two devices' never clash.
    let c = s.create_branch(create("t1", MAIN, None)).unwrap();
    let try1 = format!("try-1_{t}");
    assert_eq!(
        (c.branch.id.as_str(), c.branch.name.as_str()),
        (br1.as_str(), try1.as_str())
    );
    new_branch(&mut s, "b2", MAIN, "x");
    let c = s.create_branch(create("t3", &try1, None)).unwrap();
    assert_eq!(
        (c.branch.id.as_str(), c.branch.name),
        (br3.as_str(), format!("try-3_{t}"))
    );
    assert_eq!(c.branch.parent.as_deref(), Some(br1.as_str()));
}

// Task 8 review: a user branch holding `try-<n>_<tag>` never blocks unnamed creates that draw
// br<n>_<tag>.
#[test]
fn default_try_name_skips_a_taken_one() {
    let e = env();
    let mut s = project(&e);
    let t = tag(&s);
    let br2 = tg(&s, "br2");
    new_branch(&mut s, "b1", MAIN, &format!("try-2_{t}"));
    let c = s.create_branch(create("t2", MAIN, None)).unwrap();
    assert_eq!(
        (c.branch.id.as_str(), c.branch.name),
        (br2.as_str(), format!("try-2_{t}-2"))
    );
    new_branch(&mut s, "b3", MAIN, &format!("try-3_{t}-2"));
    new_branch(&mut s, "b4", MAIN, &format!("try-5_{t}"));
    let c = s.create_branch(create("t5", MAIN, None)).unwrap();
    assert_eq!(c.branch.name, format!("try-5_{t}-2"));
}

// Task 8 review: a `branchSet` that changes nothing is refused, never written.
#[test]
fn branch_set_that_changes_nothing_is_refused() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    let before = rows(&s);
    for (id, name, archived) in [
        ("n1", None, Some(false)),
        ("n2", Some("feature"), None),
        ("n3", Some("feature"), Some(false)),
    ] {
        let err = code(
            s.set_branch(set(id, br1.as_str(), name, archived))
                .unwrap_err(),
        );
        assert_eq!(err.code, "INVALID_OP", "{id}");
        assert!(err.message.contains("nothing to change"), "{id}");
    }
    s.set_branch(set("a1", br1.as_str(), None, Some(true)))
        .unwrap();
    let err = code(
        s.set_branch(set(
            "a2",
            format!("feature#{br1}").as_str(),
            None,
            Some(true),
        ))
        .unwrap_err(),
    );
    assert_eq!(err.code, "INVALID_OP");
    assert!(err.fix.unwrap().contains("--restore"));
    // A change of case is a rename.
    s.set_branch(set(
        "a3",
        format!("feature#{br1}").as_str(),
        Some("Feature"),
        None,
    ))
    .unwrap();
    assert_ne!(rows(&s), before);
}

// Task 8 review: rows without an index row read as a root, but no write goes there.
#[test]
fn branch_without_index_row_refuses_writes() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.commit(tx("c1", br1.as_str(), 3, vec![insert(&s, "$c", 5, 1)]))
        .unwrap();
    conn(&s)
        .execute("DELETE FROM branches WHERE id = ?1", [&br1])
        .unwrap();
    assert_eq!(s.head(br1.as_str()), 4, "still readable");
    let err = code(
        s.commit(tx("c2", br1.as_str(), 4, vec![insert(&s, "$c", 6, 1)]))
            .unwrap_err(),
    );
    assert_eq!(err.code, "DB_ERROR");
    assert!(err.fix.unwrap().contains("rebuild"));
    let err = code(
        s.create_branch(create("b2", br1.as_str(), Some("x")))
            .unwrap_err(),
    );
    assert_eq!(err.code, "DB_ERROR");
}

fn expecting(id: &str, branch: &str, archived: bool, head: u64) -> BranchSet {
    BranchSet {
        expect_head: Some(head),
        ..set(id, branch, None, Some(archived))
    }
}

#[test]
fn branch_set_with_its_expected_head_archives() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.commit(tx("f1", &br1, 3, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    assert_eq!(s.head(&br1), 4);
    let r = s.set_branch(expecting("a1", &br1, true, 4)).unwrap();
    assert_eq!((r.tx.branch.as_str(), r.rev), (br1.as_str(), 5));
    assert_eq!(s.branches(true).unwrap()[1].state, BranchState::Archived);
}

#[test]
fn branch_set_whose_branch_moved_is_conflict_head_moved_and_writes_nothing() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    // Read at 3 (its branch record), then a commit moves it to 4.
    s.commit(tx("f1", &br1, 3, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    let before = rows(&s);
    let err = code(s.set_branch(expecting("a1", &br1, true, 3)).unwrap_err());
    assert_eq!(err.code, "CONFLICT");
    assert_eq!(err.details["reason"], "headMoved");
    assert_eq!(err.details["branch"], br1.as_str());
    assert_eq!(err.details["expectHead"], 3);
    assert_eq!(err.details["head"], 4);
    assert!(err.details.get("conflicts").is_none());
    assert_eq!(err.fix.as_deref(), Some("read the branch again"));
    assert_eq!(rows(&s), before);
    // Without one, as before: the archive is written.
    s.set_branch(set("a2", &br1, None, Some(true))).unwrap();
    assert_eq!(s.branches(true).unwrap()[1].state, BranchState::Archived);
}

#[test]
fn branch_set_replay_with_a_stale_expected_head_answers_the_stored_record() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    let first = s.set_branch(expecting("a1", &br1, true, 3)).unwrap();
    // Restored and moved since: the same key answers its record, and changes nothing.
    s.set_branch(set("r1", &br1, None, Some(false))).unwrap();
    s.commit(tx("f1", &br1, 5, vec![insert(&s, "$e", 0, 2)]))
        .unwrap();
    let before = rows(&s);
    let again = s.set_branch(expecting("a1", &br1, true, 3)).unwrap();
    assert_eq!(again, first);
    assert_eq!(rows(&s), before);
    assert_eq!(s.branches(true).unwrap()[1].state, BranchState::Active);
}

/// Archive and restore are records on the branch's own log: each moves its head by one (it
/// used to stay put, the records being on the parent's), and the parent's never moves.
#[test]
fn archive_and_restore_move_the_branch_head_by_one() {
    let e = env();
    let mut s = project(&e);
    let br1 = tg(&s, "br1");
    new_branch(&mut s, "b1", MAIN, "feature");
    s.set_branch(expecting("a1", &br1, true, 3)).unwrap();
    assert_eq!(s.head(&br1), 4);
    s.set_branch(expecting("r1", &br1, false, 4)).unwrap();
    assert_eq!(s.head(&br1), 5);
    assert_eq!(s.head(MAIN), 2);
}
