//! What this process knows of its own leases (the in-process registry, spec §3.5 "ours at
//! an epoch this process held … ours to re-take at once") is about the folder it acquired,
//! not the path (#631): another folder put at that path, even one whose record names our
//! server id and the same epoch, never inherits a lease's "held here" or "stopped here".

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_store::lease::record::{self, LeaseRecord};
use fin_store::lease::{FakeClock, Lease, LeaseState, Params};
use fin_store::storage_kind::StorageKind;
use tempfile::TempDir;

const A: &str = "servera";

fn local(clock: &Arc<FakeClock>) -> Params {
    Params {
        clock: clock.clone(),
        poll: std::time::Duration::from_millis(2),
        ..Params::for_kind(StorageKind::Local)
    }
}

fn acquire(dir: &Path, p: Params) -> Result<Lease, LeaseState> {
    Lease::acquire(dir, A, "holder a", p)
}

fn held_elsewhere(r: Result<Lease, LeaseState>) {
    match r {
        Err(LeaseState::HeldElsewhere { .. }) => {}
        Err(other) => panic!("expected HeldElsewhere, got {other:?}"),
        Ok(l) => panic!("expected HeldElsewhere, acquired epoch {}", l.epoch()),
    }
}

/// `p/.finisher` in a fresh temp dir, and `p`.
fn project() -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("p");
    let dot = p.join(".finisher");
    fs::create_dir_all(&dot).unwrap();
    (tmp, p, dot)
}

/// The project folder at `p` renamed away and a new, empty one put in its place.
fn swap(tmp: &TempDir, p: &Path) -> PathBuf {
    let away = tmp.path().join("away");
    fs::rename(p, &away).unwrap();
    fs::create_dir_all(p.join(".finisher")).unwrap();
    away.join(".finisher")
}

#[test]
fn a_stopped_lease_gives_no_shortcut_to_another_folder_at_its_path() {
    // Folder X held at epoch 1 and dropped (stopped). Folder Y, put at the same path, holds
    // a record of our server id at epoch 1 that this process never wrote (another process of
    // this server, or a copy made while held): judged like anyone's, not re-taken at once.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let x = acquire(&dot, local(&c)).unwrap();
    assert_eq!(x.epoch(), 1);
    drop(x);
    swap(&tmp, &p);
    let theirs = LeaseRecord::new(A, 1, 0, "holder a (another process)", 0);
    fs::write(dot.join("lease.json"), record::encode(&theirs)).unwrap();
    held_elsewhere(acquire(&dot, local(&c)));
    assert_eq!(
        record::decode(&fs::read(dot.join("lease.json")).unwrap()).unwrap(),
        theirs,
        "untouched"
    );
}

#[test]
fn a_lease_stopping_never_marks_another_folders_lease_at_its_path_stopped() {
    // Folder X held at epoch 1; then folder Y put at the path and held by this process at the
    // same epoch 1 (`forget_process_for_test` stands in for epochs that coincide, as when the
    // two leases come from different processes' views). X's lease stopping must leave Y's
    // lease live here: a second acquisition on Y sees it held, never its own leftover.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    let x = acquire(&dot, local(&c)).unwrap();
    let x_dir = swap(&tmp, &p);
    fin_store::lease::forget_process_for_test(&dot);
    let y = acquire(&dot, local(&c)).unwrap();
    assert_eq!((x.epoch(), y.epoch()), (1, 1));
    drop(x);
    held_elsewhere(acquire(&dot, local(&c)));
    assert_eq!(y.check(), Ok(1), "Y's lease still holds");
    assert!(x_dir.join("lease.json").exists());
}

#[test]
fn a_stopped_lease_is_still_retaken_at_once_in_the_same_folder() {
    let (_tmp, _p, dot) = project();
    let c = FakeClock::new();
    drop(acquire(&dot, local(&c)).unwrap());
    // No wait for staleness: the record is ours, from this process, in this very folder.
    assert_eq!(acquire(&dot, local(&c)).unwrap().epoch(), 2);
}

#[test]
fn a_live_lease_still_holds_its_own_folder() {
    let (_tmp, _p, dot) = project();
    let c = FakeClock::new();
    let _x = acquire(&dot, local(&c)).unwrap();
    held_elsewhere(acquire(&dot, local(&c)));
}

#[test]
fn a_renamed_parent_drops_the_shortcut() {
    // The very folder (same inode) reached through a renamed parent is another path: what
    // this process knows is keyed by path and identity, so its stopped record there is judged
    // like anyone's (held until stale), not re-taken at once. As before #631.
    let (tmp, p, dot) = project();
    let c = FakeClock::new();
    drop(acquire(&dot, local(&c)).unwrap());
    let q = tmp.path().join("q");
    fs::rename(&p, &q).unwrap();
    held_elsewhere(acquire(&q.join(".finisher"), local(&c)));
}
