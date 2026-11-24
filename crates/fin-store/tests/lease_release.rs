//! A clean close releases the lease (`Lease::release`, spec §3.5 "Release"): the holder's
//! last write marks `lease.json` released, and another server takes it at once, at a fresh
//! epoch through a claim. Only the current holder can release; a crash (a drop) releases
//! nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_store::lease::record::{self, LeaseRecord};
use fin_store::lease::{Contender, FakeClock, HangPoint, Lease, LeaseState, Params};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const A: &str = "servera";
const B: &str = "serverb";
const C: &str = "serverc";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn folder() -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".finisher");
    fs::create_dir(&dir).unwrap();
    (tmp, dir)
}

fn params(kind: StorageKind, clock: &Arc<FakeClock>) -> Params {
    Params {
        clock: clock.clone(),
        poll: Duration::from_millis(2),
        ..Params::for_kind(kind)
    }
}

fn local(clock: &Arc<FakeClock>) -> Params {
    params(StorageKind::Local, clock)
}

fn contender(dir: &Path, id: &str, p: Params) -> Contender {
    Contender::new(dir, id, &format!("holder {id}"), p)
}

fn acquire(dir: &Path, id: &str, p: Params) -> Lease {
    Lease::acquire(dir, id, &format!("holder {id}"), p).unwrap()
}

fn read_record(dir: &Path) -> LeaseRecord {
    record::decode(&fs::read(dir.join("lease.json")).unwrap()).expect("a valid record")
}

fn held_elsewhere(r: Result<Lease, LeaseState>) {
    match r {
        Err(LeaseState::HeldElsewhere { .. }) => {}
        Err(other) => panic!("expected HeldElsewhere, got {other:?}"),
        Ok(l) => panic!("expected HeldElsewhere, acquired epoch {}", l.epoch()),
    }
}

#[test]
fn a_released_lease_is_taken_at_once() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    let mut b = contender(&dir, B, local(&c));
    held_elsewhere(b.try_acquire());
    assert!(a.release(), "released");
    let r = read_record(&dir);
    assert!(r.released, "{r:?}");
    assert_eq!((r.server_id.as_str(), r.epoch), (A, 1));
    // No waiting out staleness: the next attempt takes it, at a fresh epoch.
    let l = b.try_acquire().unwrap();
    assert_eq!(l.epoch(), 2);
    assert_eq!(l.previous().record.as_deref(), Some(A));
    assert!(
        l.previous().other_writer_since(B, 0),
        "the ordering rule still applies"
    );
    let r = read_record(&dir);
    assert!(!r.released);
    assert_eq!((r.server_id.as_str(), r.epoch), (B, 2));
    // A held record serialises as before: no `released` field.
    let bytes = fs::read(dir.join("lease.json")).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("released"));
}

#[test]
fn on_a_sync_folder_a_released_lease_needs_confirmation_from_another_server() {
    // The released record syncs, but its holder may reopen offline and re-take it (the
    // restart shortcut): another machine taking it as well would fork. So, as for a stale
    // holder there, only a confirmed takeover takes it; its own server re-takes it at once.
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let sync = || {
        params(
            StorageKind::Sync(fin_store::conflict_names::Provider::Dropbox),
            &c,
        )
    };
    let a = acquire(&dir, A, sync());
    assert!(a.release());
    let mut b = contender(&dir, B, sync());
    match b.try_acquire() {
        Err(LeaseState::Stale { holder, epoch }) => {
            assert_eq!(epoch, 1);
            assert!(holder.contains("released"), "{holder}");
        }
        other => panic!("expected Stale, got {other:?}"),
    }
    let refused = b.takeover(false).unwrap_err();
    assert_eq!(refused.details["reason"], "CONFIRM_REQUIRED", "{refused:?}");
    assert!(refused.message.contains("released"), "{refused:?}");
    assert!(read_record(&dir).released, "nothing written");
    assert_eq!(b.takeover(true).unwrap().epoch(), 2);
}

#[test]
fn on_a_sync_folder_the_releasing_process_retakes_its_own_released_lease() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let sync = || {
        params(
            StorageKind::Sync(fin_store::conflict_names::Provider::Dropbox),
            &c,
        )
    };
    assert!(acquire(&dir, A, sync()).release());
    assert_eq!(acquire(&dir, A, sync()).epoch(), 2);
}

#[test]
fn a_new_process_of_the_same_server_retakes_its_released_lease() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    assert!(acquire(&dir, A, local(&c)).release());
    fin_store::lease::forget_process_for_test(&dir);
    assert_eq!(acquire(&dir, A, local(&c)).epoch(), 2);
}

#[test]
fn a_dropped_lease_releases_nothing() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    drop(acquire(&dir, A, local(&c)));
    assert!(!read_record(&dir).released);
    let mut b = contender(&dir, B, local(&c));
    held_elsewhere(b.try_acquire());
    c.advance(s(44));
    held_elsewhere(b.try_acquire());
}

#[test]
fn a_lost_lease_never_releases() {
    // Another server's record over ours: the release writes nothing.
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    let theirs = LeaseRecord::new(C, 7, 0, "holder c", 0);
    fin_store::fsio::write_in_place(&dir.join("lease.json"), &record::encode(&theirs)).unwrap();
    assert!(!a.release());
    assert_eq!(read_record(&dir), theirs, "untouched");
}

#[test]
fn a_newer_claim_blocks_the_release() {
    // An acquisition in progress (a young claim above our epoch) makes us lose, not release.
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    let before = fs::read(dir.join("lease.json")).unwrap();
    fs::write(dir.join(fin_store::lease::claim::claim_name(2)), C).unwrap();
    assert!(!a.release());
    assert_eq!(fs::read(dir.join("lease.json")).unwrap(), before);
}

#[test]
fn a_self_fenced_lease_never_releases() {
    let (_t, dir) = folder();
    let c = FakeClock::new();
    let a = acquire(&dir, A, local(&c));
    a.fail_heartbeats(u32::MAX);
    c.advance(s(21));
    let before = fs::read(dir.join("lease.json")).unwrap();
    assert!(!a.release());
    assert_eq!(fs::read(dir.join("lease.json")).unwrap(), before);
    assert!(!read_record(&dir).released);
}

/// `p/.finisher` in a fresh temp dir, and `p`.
fn project() -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("p");
    fs::create_dir_all(p.join(".finisher")).unwrap();
    let dot = p.join(".finisher");
    (tmp, p, dot)
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

/// Where a folder moved away from its path is found by its handle (`lease::folder`).
const FOUND_BY_HANDLE: bool = cfg!(any(target_os = "linux", target_os = "macos"));

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_folder_swapped_after_acquire_is_released_through_the_folder_acquired() {
    // #629: the project folder renamed away and another project's folder put at its path
    // (finisherd fails such an open). The release reaches the folder it acquired, wherever
    // it went, and leaves the newcomer's lease alone.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    fs::create_dir_all(&dot).unwrap();
    let b = acquire(&dot, B, local(&c));
    let newcomer = fs::read(dot.join("lease.json")).unwrap();
    // A fence at the path sees the newcomer's record: lost for writing, as before.
    assert!(a.check().is_err());
    assert!(a.release(), "released through the folder acquired");
    let r = read_record(&away.join(".finisher"));
    assert!(r.released, "{r:?}");
    assert_eq!((r.server_id.as_str(), r.epoch), (A, 1));
    assert_eq!(
        fs::read(dot.join("lease.json")).unwrap(),
        newcomer,
        "untouched"
    );
    assert_eq!(b.check(), Ok(1), "the newcomer's holder still holds it");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_folder_removed_after_acquire_is_released_where_it_went() {
    let (tmp, p, _dot) = project();
    let c = FakeClock::new();
    let a = acquire(&p.join(".finisher"), A, local(&c));
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    assert!(a.release());
    assert!(read_record(&away.join(".finisher")).released);
    assert!(!p.exists(), "nothing made at the old path");
}

#[test]
fn a_copy_swapped_in_after_acquire_is_never_released() {
    // A copy made while held carries our very record (server id, epoch). Put at the path in
    // place of the folder acquired, it is another folder: its record is left as held. On Unix
    // the folder acquired is released where it went; elsewhere nothing is released (the
    // folder at the path is not the one acquired: fail closed).
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let copy = tmp.path().join("copy");
    copy_dir(&p, &copy);
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    fs::rename(&copy, &p).unwrap();
    let copied = fs::read(dot.join("lease.json")).unwrap();
    let released = a.release();
    assert_eq!(
        fs::read(dot.join("lease.json")).unwrap(),
        copied,
        "the copy untouched"
    );
    assert!(!read_record(&dot).released);
    assert_eq!(released, FOUND_BY_HANDLE);
    assert_eq!(
        read_record(&away.join(".finisher")).released,
        FOUND_BY_HANDLE
    );
}

#[test]
fn a_lease_lost_in_its_own_folder_never_releases_after_the_folder_moves() {
    // Lost to evidence in the folder acquired (another server's record there), then moved
    // away: the move does not make it releasable.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let theirs = LeaseRecord::new(C, 7, 0, "holder c", 0);
    fin_store::fsio::write_in_place(&dot.join("lease.json"), &record::encode(&theirs)).unwrap();
    assert!(a.check().is_err());
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    assert!(!a.release());
    assert_eq!(read_record(&away.join(".finisher")), theirs, "untouched");
}

#[test]
fn a_moved_lease_past_its_self_fence_deadline_never_releases() {
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    assert!(a.check().is_err(), "lease.json is missing at the path");
    a.fail_heartbeats(u32::MAX);
    c.advance(s(21));
    assert!(!a.release());
    assert!(!read_record(&away.join(".finisher")).released);
}

#[test]
fn a_lease_lost_for_another_reason_never_releases_after_its_folder_moved() {
    // Only a fence that read the path once it no longer reached the folder lets a lost lease
    // release; a loss of another kind (a heartbeat thread that panicked) does not.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    a.hooks().lose("the heartbeat thread panicked");
    assert!(!a.release());
    assert!(!read_record(&away.join(".finisher")).released);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_lease_its_heartbeat_found_moved_releases_where_the_folder_went() {
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    c.advance(s(5));
    a.hooks().wait_exited(); // the beat found lease.json missing at the path: lost
    assert!(matches!(a.state(), LeaseState::Lost { .. }));
    assert!(a.release());
    assert!(read_record(&away.join(".finisher")).released);
}

#[test]
fn a_folder_moved_while_being_released_is_not_released() {
    // The folder is looked for again right before the write: moved after the looks, the
    // release writes nothing.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let hooks = a.hooks();
    hooks.hang(HangPoint::ReleaseBeforeWrite);
    let releasing = std::thread::spawn(move || a.release());
    hooks.wait_hung();
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    hooks.release();
    assert!(!releasing.join().unwrap());
    assert!(!read_record(&away.join(".finisher")).released);
}

#[cfg(unix)]
#[test]
fn a_folder_swapped_right_before_the_write_gets_nothing_written() {
    // After the last look, the write goes through the folder's handle: a folder swapped in
    // at that moment is untouched, and the folder acquired gets the release.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let a = acquire(&dot, A, local(&c));
    let hooks = a.hooks();
    hooks.hang(HangPoint::ReleaseAtWrite);
    let releasing = std::thread::spawn(move || a.release());
    hooks.wait_hung();
    let away = tmp.path().join("away");
    fs::rename(&p, &away).unwrap();
    fs::create_dir_all(&dot).unwrap();
    let b = acquire(&dot, B, local(&c));
    let newcomer = fs::read(dot.join("lease.json")).unwrap();
    hooks.release();
    assert!(releasing.join().unwrap());
    assert!(read_record(&away.join(".finisher")).released);
    assert_eq!(
        fs::read(dot.join("lease.json")).unwrap(),
        newcomer,
        "untouched"
    );
    assert_eq!(b.check(), Ok(1));
}
