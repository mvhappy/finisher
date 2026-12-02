//! `relayFor` (U2 stage 3 Task 9; spec 4 §4.9.4 "The receiving server", "Leases are not
//! authority"): a lease held for a branch whose effective appender is a device not claimed in
//! this folder's `devices/` names that device in its record (`relayFor`). It adds nothing to a
//! write's precedence (local writes stay `REMOTE_OWNER`), it exports and compacts the branch's
//! records like any held lease, it follows the appender only at the next acquisition, and a
//! lease takeover never writes a transfer.
//!
//! Only a test hook acquires a relay lease in stage 3 (`Store::acquire_relay_for_test`): the
//! branches it is for come from sub-project 12's push. `release_for_test` lets a lease go
//! whatever its branch still has to export (a relay's branch as a push would leave it).
//!
//! Folders: `P` (the project's, home) where A writes; `Q` a copy of it made "by a pull": its
//! project file names `replicaOf` and its `devices/` starts empty, so A's branches are another
//! device's there.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::record::LogPos;
use fin_core::{CoreError, Link, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::{LeaseState, names, record};
use fin_store::names::SegmentName;
use fin_store::{BranchCreate, MAIN, ReadOnlyReason, Store};
use integration_support::{Env, asset, commit, copy_dir, edit_project_file, env, write_retrying};
use rusqlite::Connection;

/// A device hash no folder here claims.
const FOREIGN: &str = "f00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeed";

fn q(e: &Env) -> PathBuf {
    e.root.join("Q")
}

fn record_path(dir: &Path, branch: &str) -> PathBuf {
    dir.join(".finisher")
        .join(names::LEASES_DIR)
        .join(names::branch_record(branch))
}

fn record_of(dir: &Path, branch: &str) -> record::BranchRecord {
    let bytes = fs::read(record_path(dir, branch)).unwrap();
    record::decode_branch(&bytes).unwrap()
}

fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

fn tx(s: &Store, id: &str, branch: &str, ops: Vec<Op>) -> Tx {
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

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) {
    write_retrying(s, |s| {
        let t = tx(s, id, branch, ops.clone());
        s.commit(t).map(|_| ()).map_err(CoreError::from)
    });
}

fn branch(s: &mut Store, tx_id: &str, name: &str, from: &str) -> String {
    write_retrying(s, |s| {
        s.create_branch(BranchCreate {
            tx_id: tx_id.into(),
            author: "test".into(),
            name: Some(name.into()),
            from: from.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .map(|c| c.branch.id)
        .map_err(CoreError::from)
    })
}

/// `(seq, txHash)` of `branch`'s head.
fn head_pos(s: &Store, branch: &str) -> LogPos {
    let c = Connection::open(s.db_path()).unwrap();
    let (seq, hash): (i64, String) = c
        .query_row(
            "SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            [branch],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    LogPos {
        seq: seq as u64,
        hash,
    }
}

fn rows_of(s: &Store, branch: &str) -> i64 {
    Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM txs WHERE branch = ?1",
            [branch],
            |r| r.get(0),
        )
        .unwrap()
}

fn transfer(branch: &str, to: &str, from: &str, at: LogPos) -> Link {
    Link::BranchSet {
        branch_id: branch.into(),
        name: None,
        archived: None,
        recovers: None,
        appender: Some(to.into()),
        from: Some(from.into()),
        at: Some(at),
    }
}

/// The segment names under `segments/<branch>/` of `dir`, sorted.
fn segment_names(dir: &Path, branch: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir.join(".finisher/segments").join(branch))
        .map(|d| {
            d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The segments of `branch` in `from` copied into `to` (a push or a pull).
fn carry(from: &Path, to: &Path, branch: &str) {
    let src = from.join(".finisher/segments").join(branch);
    copy_dir(&src, &to.join(".finisher/segments").join(branch));
}

/// Waits out the ordering rule after an acquisition (one gate until Task 7).
fn caught_up(e: &Env, s: &mut Store, branch: &str) {
    let mut waited = 0;
    while s.read_only_for(branch) == Some(ReadOnlyReason::CatchingUp) {
        assert!(waited <= 60, "still catching up");
        e.advance(2);
        waited += 2;
        e.poll(s);
    }
}

/// `P`: A's `main` and its branches `one` and `two`, exported and released. `Q`: a pulled copy
/// (`replicaOf` A, no claims, no leases). A, still open on `P`, and the two branch ids.
fn two_folders(e: &Env) -> (Store, String, String) {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let one = branch(&mut a, "b1", "one", MAIN);
    let two = branch(&mut a, "b2", "two", MAIN);
    on(&mut a, "x1", &one, vec![asset("/m/1.mov")]);
    e.flush(&mut a);
    copy_dir(&e.dir, &q(e));
    let q = q(e);
    fs::remove_dir_all(q.join(".finisher/devices")).unwrap();
    let _ = fs::remove_dir_all(q.join(".finisher").join(names::LEASES_DIR));
    let serving = a.device_hash_for_test();
    edit_project_file(&q, |m| {
        m.insert("replicaOf".into(), serving.into());
    });
    (a, one, two)
}

fn open_q(e: &Env, server: &str) -> Store {
    let mut s = e.try_open_at(server, &q(e)).unwrap();
    s.import().unwrap();
    s
}

#[test]
fn a_relay_lease_names_the_appender_not_claimed_here() {
    let e = env();
    let (a, one, two) = two_folders(&e);
    let ha = a.device_hash_for_test();
    let mut b = open_q(&e, "b");
    let hb = b.device_hash_for_test();
    assert_eq!(b.read_only_for(&one), Some(ReadOnlyReason::RemoteOwner));
    // `one`'s effective appender (A) has no claim in Q: B holds its lease as A's relay.
    assert!(b.acquire_relay_for_test(&one));
    let r = record_of(&q(&e), &one);
    assert_eq!(r.relay_for.as_deref(), Some(ha.as_str()));
    assert_eq!(
        (r.server_id.as_str(), r.holder.as_str()),
        (hb.as_str(), hb.as_str())
    );
    assert_eq!(b.lease_relay_for(&one).as_deref(), Some(ha.as_str()));
    let states = b.lease_states();
    assert_eq!(states.relays.get(&one), Some(&ha), "{states:?}");
    // An ordinary acquisition never relays (stage 3 acquires no relay lease in production).
    assert!(b.acquire_for_test(&two));
    assert_eq!(record_of(&q(&e), &two).relay_for, None);
    assert_eq!(b.lease_relay_for(&two), None);
    assert!(!b.lease_states().relays.contains_key(&two));
    // A branch whose appender is claimed here (B's own child, B claimed at its first write)
    // carries none, through the same hook.
    caught_up(&e, &mut b, &one);
    let kid = branch(&mut b, "bk", "kid", &one);
    assert_eq!(b.read_only_for(&kid), None);
    b.release_for_test(&kid);
    assert_eq!(held(&b, &kid), None);
    assert!(b.acquire_relay_for_test(&kid));
    assert_eq!(record_of(&q(&e), &kid).relay_for, None);
    assert_eq!(b.lease_relay_for(&kid), None);
    // Nor does one whose appender is another device claimed in Q's `devices/` (C's child).
    let mut c = open_q(&e, "c");
    caught_up(&e, &mut c, &one);
    let ckid = branch(&mut c, "ck", "ckid", &one);
    let hc = c.device_hash_for_test();
    e.flush(&mut c);
    c.close().unwrap();
    b.import().unwrap();
    assert_eq!(b.read_only_for(&ckid), None, "C is claimed in Q");
    assert!(b.acquire_relay_for_test(&ckid));
    assert_eq!(record_of(&q(&e), &ckid).relay_for, None);
    assert_ne!(hc, hb);
}

#[test]
fn no_relay_while_the_claim_set_fails_to_decode() {
    let e = env();
    let (_a, one, _) = two_folders(&e);
    let mut b = open_q(&e, "b");
    let kid = branch(&mut b, "bk", "kid", &one);
    b.release_for_test(&kid);
    // A claim set that does not decode: every device's branch is foreign (fail closed), B's own
    // and A's alike, but no appender is known to be another folder's: no relay.
    let set = fin_store::names::ClaimSetName::new().to_string();
    fs::write(q(&e).join(".finisher/devices").join(set), b"{not json").unwrap();
    b.import().unwrap();
    for br in [&kid, &one] {
        assert_eq!(
            b.read_only_for(br),
            Some(ReadOnlyReason::RemoteOwner),
            "{br}"
        );
        assert!(b.acquire_relay_for_test(br), "{br}");
        assert_eq!(record_of(&q(&e), br).relay_for, None, "{br}");
        assert_eq!(b.lease_relay_for(br), None, "{br}");
    }
}

#[test]
fn local_writes_to_a_relayed_branch_are_remote_owner() {
    let e = env();
    let (a, one, _) = two_folders(&e);
    let mut b = open_q(&e, "b");
    assert!(b.acquire_relay_for_test(&one));
    let ha = a.device_hash_for_test();
    assert_eq!(b.lease_relay_for(&one).as_deref(), Some(ha.as_str()));
    let before = fs::read(record_path(&q(&e), &one)).unwrap();
    let epoch = held(&b, &one).unwrap();
    // Refused `REMOTE_OWNER` while the acquisition still catches up, and after: the relay adds
    // nothing to precedence, and the refused write keeps the lease it did not acquire.
    for round in 0..2 {
        let t = tx(&b, &format!("w{round}"), &one, vec![asset("/m/w.mov")]);
        let err: CoreError = b.commit(t).unwrap_err().into();
        assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
        assert_eq!(err.details["reason"], "REMOTE_OWNER", "{err:?}");
        assert_eq!(err.details["branch"], one.as_str(), "{err:?}");
        let fix = format!("fin branch new --from {one}");
        assert!(err.fix.as_deref().unwrap_or("").contains(&fix), "{err:?}");
        assert_eq!(held(&b, &one), Some(epoch));
        assert_eq!(fs::read(record_path(&q(&e), &one)).unwrap(), before);
        caught_up(&e, &mut b, &one);
    }
    assert_eq!(b.read_only_for(&one), Some(ReadOnlyReason::RemoteOwner));
    // The fix works: a child of it is B's.
    let kid = branch(&mut b, "bk", "kid", &one);
    on(&mut b, "k1", &kid, vec![asset("/m/k.mov")]);
}

#[test]
fn a_relay_lease_exports_and_compacts_the_branch_like_any_held_lease() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let one = branch(&mut a, "b1", "one", MAIN);
    for i in 0..3 {
        on(
            &mut a,
            &format!("x{i}"),
            &one,
            vec![asset(&format!("/m/{i}.mov"))],
        );
        e.flush(&mut a);
    }
    // `one` handed to a device with no claim here; the transfer is left to export, and the
    // branch's lease let go (as a push leaves the branches it imports).
    let ha = a.device_hash_for_test();
    let at = head_pos(&a, &one);
    a.append_link_for_test("tr", &one, transfer(&one, FOREIGN, &ha, at))
        .unwrap();
    assert_eq!(a.read_only_for(&one), Some(ReadOnlyReason::RemoteOwner));
    let exported = segment_names(&e.dir, &one);
    a.release_for_test(&one);
    assert_eq!(held(&a, &one), None);
    assert_eq!(
        segment_names(&e.dir, &one),
        exported,
        "nothing exported yet"
    );
    assert!(a.acquire_relay_for_test(&one));
    assert_eq!(record_of(&e.dir, &one).relay_for.as_deref(), Some(FOREIGN));
    let epoch = held(&a, &one).unwrap();
    // The export writes the transfer under the relay lease (its fence admits rows of an epoch
    // up to its own; a segment carries its rows' epoch, as any re-taken lease's export).
    let mut waited = 0;
    while segment_names(&e.dir, &one) == exported {
        assert!(waited <= 30, "not exported");
        e.flush(&mut a);
        waited += 3;
    }
    let new: Vec<String> = segment_names(&e.dir, &one)
        .into_iter()
        .filter(|n| !exported.contains(n))
        .collect();
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(
        SegmentName::parse(&new[0]).unwrap().epoch() <= epoch,
        "{new:?}"
    );
    assert_eq!(held(&a, &one), Some(epoch));
    // Compaction packs the branch's segments under it too.
    let r = a.compact(true).unwrap();
    assert_eq!(r.skipped, None, "{r:?}");
    assert!(r.packs_written > 0 && r.replaced >= 4, "{r:?}");
    assert_eq!(held(&a, &one), Some(epoch));
    assert_eq!(record_of(&e.dir, &one).relay_for.as_deref(), Some(FOREIGN));
}

#[test]
fn a_transfer_to_this_folder_drops_relay_for_at_the_next_acquisition() {
    let e = env();
    let (mut a, one, _) = two_folders(&e);
    let ha = a.device_hash_for_test();
    let mut b = open_q(&e, "b");
    let hb = b.device_hash_for_test();
    assert!(b.acquire_relay_for_test(&one));
    caught_up(&e, &mut b, &one);
    let first = held(&b, &one).unwrap();
    let relayed = fs::read(record_path(&q(&e), &one)).unwrap();
    // A hands `one` to B at its exported head; B reads it (a pull): `one` is B's now.
    let at = head_pos(&a, &one);
    a.append_link_for_test("tr", &one, transfer(&one, &hb, &ha, at))
        .unwrap();
    e.flush(&mut a);
    carry(&e.dir, &q(&e), &one);
    b.import().unwrap();
    caught_up(&e, &mut b, &one);
    assert_eq!(b.read_only_for(&one), None);
    // The held lease and its record are not rewritten in place: still A's relay.
    assert_eq!(held(&b, &one), Some(first));
    assert_eq!(fs::read(record_path(&q(&e), &one)).unwrap(), relayed);
    assert_eq!(b.lease_relay_for(&one).as_deref(), Some(ha.as_str()));
    // The next acquisition is no relay.
    b.release_for_test(&one);
    assert!(b.acquire_relay_for_test(&one));
    let r = record_of(&q(&e), &one);
    assert!(r.epoch > first, "a fresh acquisition: {r:?}");
    assert_eq!(r.relay_for, None);
    assert_eq!(b.lease_relay_for(&one), None);
    on(&mut b, "y1", &one, vec![asset("/m/y.mov")]);
}

#[test]
fn a_lease_takeover_never_writes_a_transfer() {
    let e = env();
    let (a, one, _) = two_folders(&e);
    let ha = a.device_hash_for_test();
    let mut b = open_q(&e, "b");
    assert!(b.acquire_relay_for_test(&one));
    assert_eq!(b.lease_relay_for(&one).as_deref(), Some(ha.as_str()));
    let mut c = open_q(&e, "c");
    let (rows, segments) = (rows_of(&c, &one), segment_names(&q(&e), &one));
    // B stops beating; once its lease is stale, C takes it over.
    b.lease_of(&one).unwrap().fail_heartbeats(u32::MAX);
    let mut waited = 0;
    while c.takeover_branch(&one, false).is_err() {
        assert!(waited < 120, "{:?}", c.lease_state_of(&one));
        e.advance(2);
        waited += 2;
    }
    assert!(held(&c, &one).is_some());
    // The taker's record is its own ordinary lease: no relay, no transfer.
    assert_eq!(record_of(&q(&e), &one).relay_for, None);
    e.flush(&mut c);
    // No record on `one`'s log, in the database or the folder: the appender is still A's.
    assert_eq!(rows_of(&c, &one), rows);
    assert_eq!(segment_names(&q(&e), &one), segments);
    assert_eq!(c.read_only_for(&one), Some(ReadOnlyReason::RemoteOwner));
    let t = tx(&c, "c1", &one, vec![asset("/m/c.mov")]);
    let err: CoreError = c.commit(t).unwrap_err().into();
    assert_eq!(err.details["reason"], "REMOTE_OWNER", "{err:?}");
}
