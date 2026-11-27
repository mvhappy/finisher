//! Helpers for the per-branch ordering rule's suites (U2 stage 3 Task 7): `ordering_branch`
//! and `write_catching_up`.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::LeaseState;
use fin_store::{BranchCreate, MAIN, Store};

use crate::integration_support::{Env, asset, commit};

pub fn tx(s: &Store, id: &str, branch: &str, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// One commit to `branch`, no retry.
pub fn try_once(s: &mut Store, id: &str, branch: &str) -> Result<CommittedTx, CoreError> {
    let t = tx(s, id, branch, vec![asset(&format!("/m/{id}.mov"))]);
    s.commit(t).map_err(CoreError::from)
}

/// A commit to `branch`; one refused `CATCHING_UP` is retried once the wait is over (11 s and
/// a poll).
pub fn on(e: &Env, s: &mut Store, id: &str, branch: &str) -> CommittedTx {
    match try_once(s, id, branch) {
        Err(err) if err.details["reason"] == "CATCHING_UP" => {
            e.advance(11);
            e.poll(s);
            try_once(s, id, branch).unwrap()
        }
        r => r.unwrap(),
    }
}

pub fn branch_from(s: &mut Store, tx_id: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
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

/// Branches `names` of `main`, made by `a` (each leased at its create), exported, then
/// released by a close.
pub fn released_branches(e: &Env, names: &[&str]) -> Vec<String> {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let ids = names
        .iter()
        .enumerate()
        .map(|(i, n)| branch_from(&mut a, &format!("mk{i}"), n, MAIN))
        .collect();
    e.flush(&mut a);
    a.close().unwrap();
    ids
}

/// Server `server` writes `branch` once (`id`), exports and closes: `branch`'s record names it.
pub fn written_by(e: &Env, server: &str, branch: &str, id: &str) {
    let mut s = e.open(server);
    on(e, &mut s, id, branch);
    e.flush(&mut s);
    s.close().unwrap();
}

pub fn reason(err: &CoreError) -> &str {
    err.details["reason"].as_str().unwrap_or_default()
}

/// A write's `CATCHING_UP` refusal: its `retryAfterMs`.
pub fn retry_ms(err: &CoreError) -> u64 {
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(reason(err), "CATCHING_UP", "{err:?}");
    err.details["retryAfterMs"]
        .as_u64()
        .unwrap_or_else(|| panic!("no retryAfterMs: {err:?}"))
}

pub fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

pub fn branch_dir(e: &Env, branch: &str) -> PathBuf {
    e.dir.join(".finisher").join("segments").join(branch)
}

pub fn sorted_files(e: &Env, branch: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(branch_dir(e, branch))
        .map(|d| d.map(|f| f.unwrap().path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Moves the files of `segments/<branch>/` not in `before` to `to`: on a slow folder (a share,
/// NFS) they are not visible yet. The files moved.
pub fn hide_new(e: &Env, branch: &str, before: &[PathBuf], to: &Path) -> Vec<PathBuf> {
    fs::create_dir_all(to).unwrap();
    let mut moved = Vec::new();
    for f in sorted_files(e, branch) {
        if !before.contains(&f) {
            fs::rename(&f, to.join(f.file_name().unwrap())).unwrap();
            moved.push(f);
        }
    }
    assert!(!moved.is_empty());
    moved
}

/// The files [`hide_new`] moved arrive.
pub fn arrive(moved: &[PathBuf], from: &Path) {
    for f in moved {
        fs::rename(from.join(f.file_name().unwrap()), f).unwrap();
    }
}

/// The number of rows `s`'s database has on `branch`.
pub fn rows_of(s: &Store, branch: &str) -> i64 {
    rusqlite::Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM txs WHERE branch = ?1",
            [branch],
            |r| r.get(0),
        )
        .unwrap()
}
