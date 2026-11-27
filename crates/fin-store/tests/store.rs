//! `fin-store` behaviour: create/open, commit, rebase-on-commit, idempotency, crash safety.

use std::path::{Path, PathBuf};

use fin_core::{CoreError, Op, Project, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::{MAIN, Store, StoreError, db_path, read_project_file, replay_record};
use tempfile::TempDir;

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
    let data = tmp.path().join("server-data");
    let dir = tmp.path().join("My Project");
    Env {
        data,
        dir,
        _tmp: tmp,
    }
}

fn create(e: &Env) -> Store {
    Store::create(&e.data, &e.dir, "Demo", secs(30), None).unwrap()
}

fn tx(id: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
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

fn asset(id: &str) -> Op {
    fin_core::AssetAdd::media(
        id,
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

fn insert(id: &str, at: i64, asset: &str, duration: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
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

/// Store with asset `a1` committed at rev 1.
fn with_asset(e: &Env) -> Store {
    let mut s = create(e);
    s.commit(tx("tx-asset", 0, vec![asset("$a")])).unwrap();
    s
}

/// Replays the first `n` stored records of `main` onto `zero` through `replay_record`.
fn replay_all(s: &Store, zero: Project, n: usize) -> Project {
    let conn = rusqlite::Connection::open(s.db_path()).unwrap();
    let mut stmt = conn
        .prepare("SELECT record_bytes FROM txs WHERE branch = ?1 ORDER BY seq")
        .unwrap();
    let rows: Vec<Vec<u8>> = stmt
        .query_map([MAIN], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), n);
    rows.iter()
        .fold(zero, |p, b| replay_record(&p, b).unwrap().project)
}

/// Folds `ops_since` output (intent + bindings) onto `zero` with `apply_committed`.
fn fold_history(zero: Project, history: &[fin_core::CommittedTx]) -> Project {
    history.iter().fold(zero, |p, c| {
        fin_core::apply_committed(&p, &c.tx, &c.bindings)
            .unwrap()
            .project
    })
}

/// The tag `s` mints under (spec 4 §4.9.1): its current namespace, or the one its first claim
/// would take in a folder where no other device claimed.
fn tag(s: &Store) -> String {
    s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    )
}

/// `id` as `s` mints it: `a1` → `a1_<tag>`. Genesis ids (`t1`, `tl1`) stay bare.
fn tg(s: &Store, id: &str) -> String {
    format!("{id}_{}", tag(s))
}

fn delete(item: &str) -> Op {
    fin_core::ItemDelete {
        item: item.into(),
        mode: fin_core::DeleteMode::Ripple,
    }
    .into()
}

fn code(e: StoreError) -> CoreError {
    CoreError::from(e)
}

#[test]
fn create_then_open_round_trips() {
    let e = env();
    let s = create(&e);
    let id = s.project_id().to_string();
    assert_eq!(id.len(), 26);
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase()),
        "{id}"
    );
    assert_eq!(s.db_path(), db_path(&e.data, &id));
    assert!(s.db_path().is_file());
    assert!(
        !e.dir.join("project.fdb").exists(),
        "the db never lives in the project folder"
    );
    let file = read_project_file(&e.dir).unwrap();
    assert_eq!(
        (file.id.as_str(), file.name.as_str(), file.schema_version),
        (id.as_str(), "Demo", SCHEMA_VERSION)
    );
    let (rev, project) = s.snapshot(MAIN).unwrap();
    drop(s);

    let s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(s.project_id(), id);
    assert_eq!(s.head(MAIN), 0);
    assert_eq!(s.snapshot(MAIN).unwrap(), (rev, project));
}

#[test]
fn create_refuses_an_existing_project() {
    let e = env();
    create(&e);
    let err = code(Store::create(&e.data, &e.dir, "Again", secs(30), None).unwrap_err());
    assert_eq!(err.code, "PROJECT_EXISTS");
}

#[test]
fn create_under_a_file_is_project_dir_unwritable() {
    let e = env();
    std::fs::create_dir_all(&e.dir).unwrap();
    let file = e.dir.join("not-a-dir");
    std::fs::write(&file, b"x").unwrap();
    let dir = file.join("film");
    let err = code(Store::create(&e.data, &dir, "Film", secs(30), None).unwrap_err());
    assert_eq!(err.code, "PROJECT_DIR_UNWRITABLE");
    assert_eq!(err.details["path"], dir.to_string_lossy().as_ref());
    assert!(
        err.details["reason"]
            .as_str()
            .is_some_and(|r| !r.is_empty())
    );
    assert!(err.fix.is_some());
}

#[test]
fn create_rejects_a_bad_rate_without_touching_disk() {
    let e = env();
    let err = code(Store::create(&e.data, &e.dir, "Demo", secs(0), None).unwrap_err());
    assert_eq!(err.code, "INVALID_RANGE");
    assert!(!e.dir.exists() && !e.data.exists());
}

#[test]
fn open_without_db_is_project_db_missing() {
    // A project file without a genesis (sub-project 2, never backfilled) cannot be rebuilt.
    // (With one, the database is rebuilt from the folder: tests/integration.)
    let e = env();
    let s = create(&e);
    let db = s.db_path().to_path_buf();
    drop(s);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
    let path = e.dir.join("finisher.project.json");
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file.as_object_mut().unwrap().remove("genesis");
    std::fs::write(&path, file.to_string()).unwrap();
    let err = code(Store::open(&e.data, &e.dir).unwrap_err());
    assert_eq!(err.code, "PROJECT_DB_MISSING");
    assert!(!db.exists(), "nothing created");
}

#[test]
fn open_without_project_file_is_project_not_found() {
    let e = env();
    assert_eq!(
        code(Store::open(&e.data, &e.dir).unwrap_err()).code,
        "PROJECT_NOT_FOUND"
    );
}

#[test]
fn open_rejects_an_id_that_is_not_a_ulid() {
    let e = env();
    std::fs::create_dir_all(&e.dir).unwrap();
    std::fs::write(
        e.dir.join("finisher.project.json"),
        r#"{"id":"../../etc","name":"x","schemaVersion":1}"#,
    )
    .unwrap();
    assert_eq!(
        code(Store::open(&e.data, &e.dir).unwrap_err()).code,
        "PROJECT_INVALID"
    );
}

/// A project file written by a newer Finisher (a higher `schemaVersion`) opens read-only
/// (`NEWER_FORMAT`) instead of failing: reads work, commits are refused, and the file is
/// never rewritten.
#[test]
fn newer_project_file_opens_read_only() {
    let e = env();
    let mut s = create(&e);
    s.commit(tx("tx-1", 0, vec![asset("$a"), insert("$c", 0, "$a", 5)]))
        .unwrap();
    let before = s.snapshot(MAIN).unwrap();
    drop(s);
    let path = e.dir.join("finisher.project.json");
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["schemaVersion"] = (SCHEMA_VERSION + 1).into();
    // Breaking: no floor this code meets (it writes one only below its version: 9 at 10).
    file.as_object_mut().unwrap().remove("minSchemaVersion");
    std::fs::write(&path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
    let written = std::fs::read(&path).unwrap();

    let mut s = Store::open(&e.data, &e.dir).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    s.acquire_for_test(MAIN);
    assert_eq!(s.read_only(), Some(fin_store::ReadOnlyReason::NewerFormat));
    let status = serde_json::to_value(s.status()).unwrap();
    assert_eq!(status["readOnly"]["reason"], "NEWER_FORMAT", "{status}");
    assert_eq!(s.snapshot(MAIN).unwrap(), before);
    assert_eq!(s.ops_since(MAIN, 0).unwrap().len(), 1);
    let err = code(s.commit(tx("tx-2", 1, vec![asset("$a")])).unwrap_err());
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "NEWER_FORMAT");
    assert_eq!(s.head(MAIN), 1);
    drop(s);
    assert_eq!(std::fs::read(&path).unwrap(), written, "the file is kept");
}

#[test]
fn commit_returns_rev_1_and_bindings() {
    let e = env();
    let mut s = create(&e);
    let c = s
        .commit(tx("tx-1", 0, vec![asset("$a"), insert("$c", 0, "$a", 5)]))
        .unwrap();
    assert_eq!(c.rev, 1);
    assert_eq!(c.bindings.get("$a"), Some(&tg(&s, "a1")));
    assert_eq!(c.bindings.get("$c"), Some(&tg(&s, "c1")));
    assert_eq!(c.tx.base_rev, 0);
    assert_eq!(s.head(MAIN), 1);
    assert_eq!(
        clips(&s.snapshot(MAIN).unwrap().1),
        vec![(tg(&s, "c1"), secs(0), secs(5))]
    );
    assert_eq!(s.ops_since(MAIN, 0).unwrap(), vec![c]);
}

#[test]
fn commit_stale_base_rebases() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    s.commit(tx("tx-base", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    // Two writers both read rev 2 and insert at the end of c1 (5s) on t1.
    let a = s
        .commit(tx("tx-a", 2, vec![insert("$x", 5, &a1, 3)]))
        .unwrap();
    let b = s
        .commit(tx("tx-b", 2, vec![insert("$y", 5, &a1, 2)]))
        .unwrap();
    assert_eq!((a.rev, b.rev), (3, 4));
    assert_eq!(b.tx.base_rev, 3, "the stored tx is the rebased one");
    match &b.tx.ops[0] {
        Op::ItemInsert(i) => assert_eq!(i.at, secs(8)),
        op => panic!("unexpected {op:?}"),
    }
    let (rev, p) = s.snapshot(MAIN).unwrap();
    assert_eq!(rev, 4);
    assert_eq!(
        clips(&p),
        vec![
            (tg(&s, "c1"), secs(0), secs(5)),
            (tg(&s, "c2"), secs(5), secs(3)),
            (tg(&s, "c3"), secs(8), secs(2))
        ]
    );
}

#[test]
fn conflicting_stale_tx_is_conflict_with_both_tx_ids() {
    let e = env();
    let mut s = with_asset(&e);
    let (a1, c1) = (tg(&s, "a1"), tg(&s, "c1"));
    s.commit(tx("tx-base", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    s.commit(tx("tx-del", 2, vec![delete(&c1)])).unwrap();
    let before = s.snapshot(MAIN).unwrap();
    let err = code(s.commit(tx("tx-late", 2, vec![delete(&c1)])).unwrap_err());
    assert_eq!(err.code, "CONFLICT");
    assert_eq!(err.details["againstTx"], "tx-del");
    assert_eq!(err.details["txId"], "tx-late");
    assert_eq!(s.snapshot(MAIN).unwrap(), before);
    assert_eq!(s.head(MAIN), 3);
}

/// 4A refused a position after our own delete on a track the committed side moved; the frame
/// at the base (`state_at`) lets the engine map it exactly.
#[test]
fn commit_rebases_after_own_delete_exactly() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    s.commit(tx(
        "tx-base",
        1,
        vec![insert("$c", 0, &a1, 5), insert("$d", 5, &a1, 3)],
    ))
    .unwrap();
    // A inserts 3 s at 0: x [0, 3), c1 [3, 8), c2 [8, 11).
    s.commit(tx("tx-a", 2, vec![insert("$x", 0, &a1, 3)]))
        .unwrap();
    // B read rev 2: deletes c1, then inserts at c2's end, 3 s after the delete.
    let b = s
        .commit(tx(
            "tx-b",
            2,
            vec![delete(&tg(&s, "c1")), insert("$y", 3, &a1, 1)],
        ))
        .unwrap();
    assert_eq!(b.tx.base_rev, 3);
    match &b.tx.ops[1] {
        Op::ItemInsert(i) => assert_eq!(i.at, secs(6)),
        op => panic!("unexpected {op:?}"),
    }
    let (rev, p) = s.snapshot(MAIN).unwrap();
    assert_eq!(rev, 4);
    assert_eq!(
        clips(&p),
        vec![
            (tg(&s, "c3"), secs(0), secs(3)),
            (tg(&s, "c2"), secs(3), secs(3)),
            (tg(&s, "c4"), secs(6), secs(1)),
        ]
    );
    // The stored record replays to the same state.
    let zero = fin_core::new_project(s.project_id().into(), "Demo".into(), secs(30)).unwrap();
    assert_eq!(fold_history(zero, &s.ops_since(MAIN, 0).unwrap()), p);
}

#[test]
fn conflict_details_list_conflicts() {
    let e = env();
    let mut s = with_asset(&e);
    let (a1, c1) = (tg(&s, "a1"), tg(&s, "c1"));
    s.commit(tx("tx-base", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    s.commit(tx(
        "tx-trim",
        2,
        vec![
            fin_core::ItemTrim {
                item: c1.clone(),
                edge: fin_core::Edge::End,
                delta: secs(1),
                mode: fin_core::TrimMode::Ripple,
                alone: false,
            }
            .into(),
        ],
    ))
    .unwrap();
    let err = code(
        s.commit(tx(
            "tx-late",
            2,
            vec![
                fin_core::ItemTrim {
                    item: c1.clone(),
                    edge: fin_core::Edge::End,
                    delta: secs(2),
                    mode: fin_core::TrimMode::Ripple,
                    alone: false,
                }
                .into(),
            ],
        ))
        .unwrap_err(),
    );
    assert_eq!(err.code, "CONFLICT");
    assert_eq!(err.details["reason"], "SAME_EDGE");
    assert_eq!(
        err.details["conflicts"],
        serde_json::json!([{
            "txId": "tx-late",
            "opIndex": 0,
            "reason": "SAME_EDGE",
            "againstTx": "tx-trim",
            "fix": "the same edit was made since; read the project at the current head and decide",
            // The record it names, with its author (arch D41, #303).
            "details": { "since": { "rev": 3, "author": "test" } },
        }])
    );
    assert_eq!(s.head(MAIN), 3);
}

#[test]
fn duplicate_tx_id_returns_the_committed_tx() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    let first = s
        .commit(tx("tx-1", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    let again = s
        .commit(tx("tx-1", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    assert_eq!(again, first);
    assert_eq!(s.head(MAIN), 2);
    drop(s);
    let mut s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(
        s.commit(tx("tx-1", 0, vec![asset("$other")])).unwrap(),
        first,
        "dedupe survives reopen"
    );
    assert_eq!(s.head(MAIN), 2);
}

fn hash(c: char) -> Option<String> {
    Some(format!("blake3:{}", c.to_string().repeat(64)))
}

#[test]
fn idem_key_same_key_different_args_rejected() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    let mut t = tx("key-1", 1, vec![insert("$c", 0, &a1, 5)]);
    t.args_hash = hash('a');
    let first = s.commit(t.clone()).unwrap();
    assert_eq!(first.tx.args_hash, hash('a'));
    // The same command again (even rebuilt against a newer base): the commit.
    let mut retry = t.clone();
    retry.ops = vec![insert("$c", 5, &a1, 5)];
    assert_eq!(s.commit(retry).unwrap(), first);
    // No hash (a client that does not send one): the commit, as before.
    let mut bare = t.clone();
    bare.args_hash = None;
    assert_eq!(s.commit(bare).unwrap(), first);
    // Another command under the same key.
    let mut other = t.clone();
    other.args_hash = hash('b');
    let err = code(s.commit(other.clone()).unwrap_err());
    assert_eq!(err.code, "IDEM_KEY_REUSED", "{err:?}");
    assert_eq!(err.details["txId"], "key-1");
    assert_eq!(err.details["rev"], 2);
    assert!(err.fix.is_some());
    assert_eq!(s.head(MAIN), 2);
    // The hash is stored with the record: it survives a reopen.
    drop(s);
    let mut s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(code(s.commit(other).unwrap_err()).code, "IDEM_KEY_REUSED");
    // A malformed hash is refused before anything else.
    let mut bad = tx("key-2", 2, vec![asset("$b")]);
    bad.args_hash = Some("md5:abc".into());
    assert_eq!(code(s.commit(bad).unwrap_err()).code, "INVALID_OP");
}

#[test]
fn empty_tx_id_or_ops_is_invalid_op() {
    let e = env();
    let mut s = with_asset(&e);
    let committed = s.commit(tx("tx-1", 1, vec![asset("$b")])).unwrap();
    for (t, field) in [
        (tx("", 2, vec![asset("$c")]), "txId"),
        (tx("  ", 2, vec![asset("$c")]), "txId"),
        (tx("tx-2", 2, vec![]), "ops"),
        // Even for a committed txId: an empty retry is malformed, not a replay.
        (tx("tx-1", 1, vec![]), "ops"),
    ] {
        let err = code(s.commit(t).unwrap_err());
        assert_eq!(
            (err.code.as_str(), &err.details["field"]),
            ("INVALID_OP", &serde_json::json!(field))
        );
        assert!(err.fix.is_some());
    }
    assert_eq!(s.head(MAIN), committed.rev);
}

#[test]
fn base_rev_ahead_of_head_is_rejected() {
    let e = env();
    let mut s = create(&e);
    assert_eq!(
        code(s.commit(tx("tx-1", 5, vec![asset("$a")])).unwrap_err()).code,
        "BASE_REV_AHEAD"
    );
}

#[test]
fn unknown_branch_is_branch_not_found() {
    let e = env();
    let mut s = create(&e);
    let mut t = tx("tx-1", 0, vec![asset("$a")]);
    t.branch = "feature".into();
    assert_eq!(code(s.commit(t).unwrap_err()).code, "BRANCH_NOT_FOUND");
    assert_eq!(
        code(s.snapshot("feature").unwrap_err()).code,
        "BRANCH_NOT_FOUND"
    );
}

#[test]
fn reopen_after_uncommitted_tx() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    s.commit(tx("tx-1", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    let before = s.snapshot(MAIN).unwrap();
    s.fail_next_commit_after_apply();
    let err = code(
        s.commit(tx("tx-crash", 2, vec![insert("$x", 5, &a1, 3)]))
            .unwrap_err(),
    );
    assert_eq!(err.code, "TEST_FAULT");
    assert_eq!(
        s.snapshot(MAIN).unwrap(),
        before,
        "in-memory head untouched"
    );
    drop(s);

    let mut s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(
        s.snapshot(MAIN).unwrap(),
        before,
        "head is the last fully committed tx"
    );
    assert_eq!(s.ops_since(MAIN, 2).unwrap(), vec![]);
    // The crashed tx neither landed nor consumed its id; it can be retried under the same txId.
    let c = s
        .commit(tx("tx-crash", 2, vec![insert("$x", 5, &a1, 3)]))
        .unwrap();
    assert_eq!((c.rev, &c.bindings["$x"]), (3, &tg(&s, "c2")));
}

#[test]
fn failed_commit_does_not_consume_ids() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    // Op 0 binds an id, op 1 fails validation: the whole tx is rejected.
    let bad = tx(
        "tx-bad",
        1,
        vec![insert("$c", 0, &a1, 5), insert("$d", 0, &tg(&s, "a404"), 5)],
    );
    assert!(s.commit(bad).is_err());
    let c = s
        .commit(tx("tx-good", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    assert_eq!(c.bindings["$c"], tg(&s, "c1"));
}

#[test]
fn ids_are_never_reused_after_reopen() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    s.commit(tx("tx-1", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    s.commit(tx("tx-2", 2, vec![delete(&tg(&s, "c1"))]))
        .unwrap();
    let before = tag(&s);
    drop(s);
    let mut s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(tag(&s), before, "the reopened store keeps its namespace");
    let c = s
        .commit(tx("tx-3", 3, vec![asset("$b"), insert("$c", 0, "$b", 5)]))
        .unwrap();
    assert_eq!(
        (&c.bindings["$b"], &c.bindings["$c"]),
        (&format!("a2_{before}"), &format!("c2_{before}"))
    );
}

#[test]
fn ops_since_zero_replays_to_the_snapshot() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    s.commit(tx(
        "tx-1",
        1,
        vec![insert("$c", 0, &a1, 5), insert("$d", 5, &a1, 4)],
    ))
    .unwrap();
    s.commit(tx(
        "tx-2",
        2,
        vec![
            fin_core::ItemTrim {
                item: tg(&s, "c1"),
                edge: fin_core::Edge::End,
                delta: secs(-1),
                mode: fin_core::TrimMode::Ripple,
                alone: false,
            }
            .into(),
        ],
    ))
    .unwrap();
    s.commit(tx("tx-3", 2, vec![insert("$e", 0, &a1, 2)]))
        .unwrap(); // stale: rebased
    s.commit(tx("tx-4", 4, vec![delete(&tg(&s, "c2"))]))
        .unwrap();
    let history = s.ops_since(MAIN, 0).unwrap();
    assert_eq!(history.len() as u64, s.head(MAIN));
    let head = s.snapshot(MAIN).unwrap().1;
    let zero =
        fin_core::new_project(s.project_id().to_string(), head.name.clone(), head.rate).unwrap();
    let replayed = replay_all(&s, zero.clone(), history.len());
    assert_eq!(replayed, head);
    assert_eq!(fold_history(zero, &history), head);
    drop(s);
    assert_eq!(
        Store::open(&e.data, &e.dir)
            .unwrap()
            .snapshot(MAIN)
            .unwrap()
            .1,
        head
    );
}

#[test]
fn reopen_replays_past_a_periodic_snapshot() {
    let e = env();
    let mut s = with_asset(&e);
    let a1 = tg(&s, "a1");
    for i in 1..=(fin_store::SNAPSHOT_EVERY + 5) {
        s.commit(tx(
            &format!("tx-{i}"),
            i,
            vec![insert(&format!("$c{i}"), 0, &a1, 1)],
        ))
        .unwrap();
    }
    let expected = s.snapshot(MAIN).unwrap();
    drop(s);
    let s = Store::open(&e.data, &e.dir).unwrap();
    assert_eq!(s.snapshot(MAIN).unwrap(), expected);
}

#[test]
fn ukrainian_name_and_dir_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("дані сервера");
    let dir: &Path = &tmp.path().join("Проєкти").join("Мій фільм — ґанок");
    let s = Store::create(&data, dir, "Літній відпочинок у Львові", secs(25), None).unwrap();
    let id = s.project_id().to_string();
    drop(s);
    let raw = std::fs::read_to_string(dir.join("finisher.project.json")).unwrap();
    assert!(raw.contains("Літній відпочинок у Львові"), "{raw}");
    let s = Store::open(&data, dir).unwrap();
    assert_eq!(s.project_id(), id);
    assert_eq!(
        s.snapshot(MAIN).unwrap().1.name,
        "Літній відпочинок у Львові"
    );
}

#[test]
fn two_stores_on_one_project_interleave_commits() {
    let e = env();
    let mut a = with_asset(&e);
    let a1 = tg(&a, "a1");
    let mut b = Store::open(&e.data, &e.dir).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    b.acquire_for_test(MAIN);
    assert_eq!(b.head(MAIN), 1);
    // The second store of this process on the folder follows (A holds the lease); give it
    // A's epoch to exercise two writers on one database.
    assert_eq!(
        b.read_only_for(MAIN),
        Some(fin_store::ReadOnlyReason::LeaseHeld)
    );
    b.set_test_lease(a.lease().unwrap().epoch(), true);

    let x1 = a
        .commit(tx("tx-a1", 1, vec![insert("$x", 0, &a1, 5)]))
        .unwrap();
    assert_eq!(b.head(MAIN), 2, "B sees A's commit");
    assert_eq!(b.snapshot(MAIN).unwrap(), a.snapshot(MAIN).unwrap());

    // B still thinks in terms of rev 1: its tx is rebased over A's (the committed insert at the
    // same point stays first), not rejected.
    let b1 = b
        .commit(tx("tx-b1", 1, vec![insert("$y", 0, &a1, 2)]))
        .unwrap();
    let a2 = a
        .commit(tx("tx-a2", 3, vec![insert("$z", 7, &a1, 1)]))
        .unwrap();
    let b2 = b
        .commit(tx("tx-b2", 4, vec![delete(&tg(&a, "c3"))]))
        .unwrap();
    assert_eq!([x1.rev, b1.rev, a2.rev, b2.rev], [2, 3, 4, 5]);
    assert_eq!(
        [&x1.bindings["$x"], &b1.bindings["$y"], &a2.bindings["$z"]],
        [&tg(&a, "c1"), &tg(&a, "c2"), &tg(&a, "c3")],
        "ids are unique across stores"
    );

    let (rev, p) = b.snapshot(MAIN).unwrap();
    assert_eq!(rev, 5);
    assert_eq!(a.snapshot(MAIN).unwrap(), (rev, p.clone()));
    assert_eq!(
        clips(&p),
        vec![
            (tg(&a, "c1"), secs(0), secs(5)),
            (tg(&a, "c2"), secs(5), secs(2)),
        ]
    );
    assert_eq!(a.ops_since(MAIN, 1).unwrap(), b.ops_since(MAIN, 1).unwrap());
}

#[test]
fn same_tx_id_via_two_stores_is_idempotent() {
    let e = env();
    let mut a = with_asset(&e);
    let a1 = tg(&a, "a1");
    let mut b = Store::open(&e.data, &e.dir).unwrap();
    let first = a
        .commit(tx("tx-same", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    let again = b
        .commit(tx("tx-same", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    assert_eq!(again, first);
    assert_eq!((a.head(MAIN), b.head(MAIN)), (2, 2));
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

/// The committed sub-project 2 fixture opens read-only `OLD_LAYOUT` (snapshot at rev 200 + tail) and replays from rev 0
/// (every tx, through `apply_committed`) to the state it was generated with.
#[test]
fn sp2_fixture_opens_and_replays_to_expected_state() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sp2");
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&fixture, tmp.path());
    let expected: serde_json::Value =
        serde_json::from_slice(&std::fs::read(tmp.path().join("expected_v2.json")).unwrap())
            .unwrap();
    let folder = tmp.path().join("folder");
    let file = std::fs::read(folder.join("finisher.project.json")).unwrap();
    let store = Store::open(&tmp.path().join("server-data"), &folder).unwrap();
    // A sub-project 2 file (no format version) is an old layout (spec §4.9.5): read-only, no
    // genesis backfilled, no `.finisher/` made.
    assert_eq!(
        store.read_only(),
        Some(fin_store::ReadOnlyReason::OldLayout)
    );
    assert_eq!(
        std::fs::read(folder.join("finisher.project.json")).unwrap(),
        file
    );
    assert!(!folder.join(".finisher").exists());
    let (rev, head) = store.snapshot(MAIN).unwrap();
    assert_eq!(rev, expected["rev"].as_u64().unwrap());
    assert_eq!(
        serde_json::to_value(&head).unwrap(),
        current(&expected["project"])
    );

    let history = store.ops_since(MAIN, 0).unwrap();
    assert_eq!(history.len() as u64, rev);
    let zero = fin_core::new_project(head.id.clone(), head.name.clone(), head.rate).unwrap();
    let replayed = replay_all(&store, zero.clone(), history.len());
    assert_eq!(replayed, head);
    assert_eq!(fold_history(zero, &history), head);
}

/// The checks a commit runs through `Store::write`, in 4A's order: the dedupe answers before
/// the read-only state, the read-only state before `BASE_REV_AHEAD`, and the generation
/// (`HISTORY_REWOUND`) before `BASE_REV_AHEAD`.
#[test]
fn commit_through_write_keeps_4a_order() {
    let e = env();
    let mut a = with_asset(&e);
    let a1 = tg(&a, "a1");
    let first = a
        .commit(tx("tx-1", 1, vec![insert("$c", 0, &a1, 5)]))
        .unwrap();
    let mut b = Store::open(&e.data, &e.dir).unwrap();
    // An attempt, as a write's (U2 stage 3 Task 6: leases are acquired on demand).
    b.acquire_for_test(MAIN);
    assert_eq!(
        b.read_only_for(MAIN),
        Some(fin_store::ReadOnlyReason::LeaseHeld)
    );
    // A retry of a committed tx is answered on a follower.
    assert_eq!(b.commit(tx("tx-1", 0, vec![asset("$x")])).unwrap(), first);
    // Read-only before a bad base.
    let err = code(b.commit(tx("tx-2", 9, vec![asset("$x")])).unwrap_err());
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    // The generation before a bad base; the dedupe before the generation.
    let other = fin_store::Generation {
        incarnation: "another-db".into(),
        n: 0,
    };
    let err = code(
        a.commit_at_generation(tx("tx-2", 9, vec![asset("$x")]), Some(&other))
            .unwrap_err(),
    );
    assert_eq!(err.code, "HISTORY_REWOUND", "{err:?}");
    assert_eq!(
        a.commit_at_generation(tx("tx-1", 9, vec![asset("$x")]), Some(&other))
            .unwrap(),
        first
    );
    let current = a.generation_token(MAIN);
    let err = code(
        a.commit_at_generation(tx("tx-2", 9, vec![asset("$x")]), Some(&current))
            .unwrap_err(),
    );
    assert_eq!(err.code, "BASE_REV_AHEAD", "{err:?}");
    assert_eq!((a.head(MAIN), b.head(MAIN)), (2, 2));
}

/// A v2 golden project as this Finisher reads it: upcast to the current model (the fixtures
/// stay as written; spec §5.12.2).
fn current(v: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(fin_core::upcast_snapshot(v.clone()).unwrap()).unwrap()
}
