//! SYNC-2: an exported segment that vanishes from the project folder. The holder (and a
//! server that takes the lease over) re-writes the ones its database holds, byte for byte,
//! and warns `SEGMENTS_MISSING`; a server that cannot restore one warns once its waiting
//! persists.

mod integration_support;

use std::fs;
use std::path::PathBuf;

use fin_store::{MAIN, ReadOnlyReason, Store, StoreEvent};
use integration_support::*;

fn three_segments(e: &Env) -> Store {
    let mut a = e.create("a");
    for (i, id) in ["t1", "t2", "t3"].into_iter().enumerate() {
        commit(&mut a, id, vec![asset(&format!("/m/{i}.mov"))]);
        e.flush(&mut a);
    }
    assert_eq!(segments(&e.dir).len(), 3);
    a
}

/// Removes the middle segment; its path and bytes.
fn remove_middle(e: &Env) -> (PathBuf, Vec<u8>) {
    let path = segments(&e.dir)[1].0.clone();
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    (path, bytes)
}

fn warning(s: &Store, code: &str) -> Option<String> {
    s.status()
        .warnings
        .into_iter()
        .find(|w| w.code == code)
        .map(|w| w.message)
}

#[test]
fn the_holder_rewrites_a_vanished_segment_and_warns() {
    let e = env();
    let mut a = three_segments(&e);
    let (path, bytes) = remove_middle(&e);
    e.poll(&mut a);
    assert!(
        fs::read(&path).is_ok_and(|b| b == bytes),
        "re-written byte for byte"
    );
    let m = warning(&a, "SEGMENTS_MISSING").expect("SEGMENTS_MISSING");
    assert!(m.contains("re-written"), "{m}");
    e.poll(&mut a);
    assert!(a.status().waiting.is_empty());
    // A server that opens now has the whole history.
    let b = e.open("b");
    assert_eq!(b.head(MAIN), 3);
    assert_eq!(b.snapshot(MAIN).unwrap(), a.snapshot(MAIN).unwrap());
}

#[test]
fn a_takeover_restores_a_segment_its_database_holds() {
    let e = env();
    let a = three_segments(&e);
    let mut b = e.open("b");
    assert_eq!(b.head(MAIN), 3);
    a.close().unwrap();
    let (path, bytes) = remove_middle(&e);
    e.poll(&mut b);
    assert!(fin_store::lease::LeaseState::Held { epoch: 2 } == b.lease_state());
    e.advance(10);
    e.poll(&mut b);
    e.poll(&mut b);
    assert!(
        fs::read(&path).is_ok_and(|b| b == bytes),
        "restored from b's database"
    );
    assert_eq!(b.read_only(), None, "caught up, not CATCHING_UP for good");
    assert!(warning(&b, "SEGMENTS_MISSING").is_some());
    commit(&mut b, "b1", vec![asset("/m/b.mov")]);
}

#[test]
fn a_server_that_cannot_restore_warns_once_its_waiting_persists() {
    let e = env();
    let a = three_segments(&e);
    a.close().unwrap();
    remove_middle(&e);
    // C never saw the middle segment: it waits for it and cannot write it.
    let mut c = e.open("c");
    assert_eq!(c.head(MAIN), 1);
    e.poll(&mut c);
    assert_eq!(c.status().waiting.len(), 1);
    assert_eq!(
        warning(&c, "SEGMENTS_MISSING"),
        None,
        "not yet: it may be arriving"
    );
    e.advance(61);
    e.poll(&mut c);
    let m = warning(&c, "SEGMENTS_MISSING").expect("waiting persisted");
    let hex = c.status().waiting[0].trim_start_matches("blake3:")[..12].to_string();
    assert!(m.contains(&hex), "{m}");
    assert_eq!(c.read_only(), Some(ReadOnlyReason::CatchingUp));
    // A steady warning is not a status event on every poll.
    e.poll(&mut c);
    e.advance(5);
    let r = e.poll(&mut c);
    assert!(
        !r.events
            .iter()
            .any(|ev| matches!(ev, StoreEvent::Status(_))),
        "{:?}",
        r.events
    );
}

/// On a sync folder the holder waits 10 min before re-writing (its client may still be
/// delivering the file; one written on two devices can come back as a conflict copy).
#[test]
fn on_a_sync_folder_the_holder_waits_before_rewriting() {
    let e = env();
    let mut a = three_segments(&e);
    a.set_test_storage_kind(fin_store::storage_kind::StorageKind::Sync(
        fin_store::conflict_names::Provider::Dropbox,
    ));
    let (path, bytes) = remove_middle(&e);
    e.poll(&mut a);
    e.clock.advance(std::time::Duration::from_secs(590));
    e.poll(&mut a);
    assert!(!path.exists(), "not yet");
    assert_eq!(warning(&a, "SEGMENTS_MISSING"), None);
    e.clock.advance(std::time::Duration::from_secs(11));
    e.poll(&mut a);
    assert!(
        fs::read(&path).is_ok_and(|b| b == bytes),
        "re-written once waited out"
    );
    assert!(warning(&a, "SEGMENTS_MISSING").is_some_and(|m| m.contains("re-written")));
}

/// A segment the database cannot reproduce (another writer's, whose id no present segment
/// names) is never written: no guess reaches the folder. Once a segment of that writer is
/// back, its id is a candidate and the rest are restored.
#[test]
fn a_segment_that_cannot_be_reproduced_is_not_written() {
    let e = env();
    let a = three_segments(&e);
    let mut b = e.open("b");
    a.close().unwrap();
    let segs = segments(&e.dir);
    let saved: Vec<(PathBuf, Vec<u8>)> = segs
        .iter()
        .map(|(p, _, _)| (p.clone(), fs::read(p).unwrap()))
        .collect();
    for (p, _) in &saved {
        fs::remove_file(p).unwrap();
    }
    e.poll(&mut b);
    e.advance(10);
    e.poll(&mut b);
    e.poll(&mut b);
    assert!(segments(&e.dir).is_empty(), "no guessed file");
    assert_eq!(b.status().waiting.len(), 1);
    assert_eq!(b.read_only(), Some(ReadOnlyReason::CatchingUp));
    // The first segment comes back (a backup): A's id is known now.
    fs::write(&saved[0].0, &saved[0].1).unwrap();
    for _ in 0..4 {
        e.poll(&mut b);
    }
    for (p, bytes) in &saved {
        assert!(fs::read(p).is_ok_and(|b| &b == bytes), "{}", p.display());
    }
    assert_eq!(b.read_only(), None);
}
