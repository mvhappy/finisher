//! What this process knows about its own leases, per (folder, server id).
//!
//! A folder is the one at a path when it was looked up: its path (one spelling) and, where
//! the OS gives one, its identity ([`crate::identity::dir_identity`], with the birth time
//! where Linux records one, so an inode reused by a folder made after another was deleted is
//! still another folder). Another folder put at the same path (the project folder renamed
//! away, a copy or a restore in its place) is never confused with the one a lease acquired,
//! even at the same epoch (#631): it gets neither "held here" nor the shortcut below.
//! Without an identity the path alone decides, as before.
//!
//! Two questions only this process can answer:
//! - **Is one of our own `Lease`s still heartbeating this folder?** Then another acquisition
//!   by the same server (a second `Store` on the same project) must see "held", not its own
//!   record to re-take.
//! - **Is the record in the folder one this process wrote (our server id and an epoch our
//!   lease claimed), and has that lease stopped (lost or dropped)?** Then nobody else has
//!   written since (claims make the epoch ours alone) and nothing of ours writes it any more
//!   (every heartbeat write re-checks `lost` and `stop` first; the one exception, the
//!   release, writes only after a fresh fence in the folder acquired), so re-acquiring needs no
//!   wait for staleness: after `LEASE_LOST` (self-fence, the folder vanishing and
//!   returning) or after a `Store` closed, even while that lease's thread is still stuck in
//!   I/O. It still takes a fresh epoch through a claim, so a takeover by another server
//!   racing it is decided by the claim name.
//!
//! A record with our server id that this process did not write (a previous run, or another
//! process using the same server data) gets no shortcut: it is judged like anyone's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use super::clock::lock;
use super::record::LeaseRecord;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Key(PathBuf, String, Option<String>);

#[derive(Debug)]
struct Entry {
    epoch: u64,
    live: bool,
    last: LeaseRecord,
}

fn table() -> &'static Mutex<HashMap<Key, Entry>> {
    static TABLE: OnceLock<Mutex<HashMap<Key, Entry>>> = OnceLock::new();
    TABLE.get_or_init(Mutex::default)
}

/// The folder at `dir` now: its path as one spelling (canonical while it exists, else
/// absolute) and its identity where it has one (module docs).
pub(super) fn key(dir: &Path, server_id: &str) -> Key {
    let path = std::fs::canonicalize(dir)
        .or_else(|_| std::path::absolute(dir))
        .unwrap_or_else(|_| dir.to_path_buf());
    Key(path, server_id.to_string(), identity(dir))
}

/// [`crate::identity::dir_identity`], with [`crate::identity::dir_born`] where known.
fn identity(dir: &Path) -> Option<String> {
    let id = crate::identity::dir_identity(dir)?;
    Some(match crate::identity::dir_born(dir) {
        Some(born) => format!("{id}:{born}"),
        None => id,
    })
}

/// A lease of ours was acquired with `record`.
pub(super) fn started(key: &Key, record: &LeaseRecord) {
    lock(table()).insert(
        key.clone(),
        Entry {
            epoch: record.epoch,
            live: true,
            last: record.clone(),
        },
    );
}

/// Our lease at `record.epoch` wrote `record`.
pub(super) fn wrote(key: &Key, record: &LeaseRecord) {
    if let Some(e) = lock(table()).get_mut(key)
        && e.epoch == record.epoch
    {
        e.last = record.clone();
    }
}

/// Our lease at `epoch` no longer writes (lost, dropped, or its heartbeat thread ended).
pub(super) fn stopped(key: &Key, epoch: u64) {
    if let Some(e) = lock(table()).get_mut(key)
        && e.epoch == epoch
    {
        e.live = false;
    }
}

pub(super) enum Mine {
    /// One of our leases is heartbeating this folder.
    Live,
    /// `record` is at the epoch this process last held, and nothing of ours writes it now.
    Leftover,
    /// Nothing known.
    Unknown,
}

/// The last epoch this process held for `key`, live or not.
pub(super) fn last_epoch(key: &Key) -> Option<u64> {
    lock(table()).get(key).map(|e| e.epoch)
}

/// Whether one of our leases in this process is heartbeating `key`.
pub(super) fn live(key: &Key) -> bool {
    lock(table()).get(key).is_some_and(|e| e.live)
}

/// Whether this process held `key` at `epoch` and that lease no longer writes.
pub(super) fn stopped_at(key: &Key, epoch: u64) -> bool {
    lock(table())
        .get(key)
        .is_some_and(|e| !e.live && e.epoch == epoch)
}

pub(super) fn lookup(key: &Key, record: &LeaseRecord) -> Mine {
    match lock(table()).get(key) {
        Some(e) if e.live => Mine::Live,
        Some(e) if e.epoch == record.epoch && e.last.server_id == record.server_id => {
            Mine::Leftover
        }
        _ => Mine::Unknown,
    }
}

/// Test hook: this process forgets its leases on `dir` (`.finisher/`), as a new process
/// would know nothing of them.
#[cfg(any(test, feature = "test-hooks"))]
pub fn forget_process_for_test(dir: &Path) {
    let k = key(dir, "");
    lock(table()).retain(|key, _| key.0 != k.0);
}
