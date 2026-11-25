//! What this process knows about its own leases, per (folder, server id).
//!
//! A folder is its path (one spelling) and, where the OS gives one, its identity
//! ([`super::folder::identity_at`]: device and inode on Unix, with the birth time on Linux
//! where the file system records one; the volume serial and file id on Windows). A lease's
//! entry takes the identity from the handle [`super::folder::Acquired`] opened at the
//! acquisition, so the entry and the release always name the same folder; lookups before an
//! acquisition take it from the path, in the same format from one look, so they find that
//! entry exactly while the path still reaches that folder. Another folder put at the same
//! path (the project folder renamed away, a copy or a restore in its place) is never confused
//! with it, even at the same epoch (#631): it gets neither "held here" nor the shortcut below.
//! Without an identity the path alone decides, as before. Without a birth time (macOS,
//! Windows, file systems such as NFS or tmpfs that record none) a folder deleted and another
//! made at its path that reuses its inode can still be taken for it, as before. The folder
//! renamed or reached through a renamed parent is another path: the shortcut is lost there,
//! as before (it is judged like anyone's).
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
use super::folder;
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

/// The folder at `dir` now: its path as one spelling and its identity where it has one
/// (module docs).
pub(super) fn key(dir: &Path, server_id: &str) -> Key {
    Key(
        spelling(dir),
        server_id.to_string(),
        folder::identity_at(dir),
    )
}

/// The path as one spelling: canonical while it exists, else absolute.
fn spelling(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir)
        .or_else(|_| std::path::absolute(dir))
        .unwrap_or_else(|_| dir.to_path_buf())
}

/// A lease of ours was acquired in `dir` with `record`: its key, with the identity of the
/// folder acquired taken from its handle (module docs), and that folder.
pub(super) fn started(
    dir: &Path,
    server_id: &str,
    record: &LeaseRecord,
) -> (Key, Option<folder::Acquired>) {
    let acquired = folder::Acquired::open(dir);
    let key = match acquired.as_ref().map(folder::Acquired::identity) {
        Some(id) => Key(spelling(dir), server_id.to_string(), id),
        None => key(dir, server_id),
    };
    lock(table()).insert(
        key.clone(),
        Entry {
            epoch: record.epoch,
            live: true,
            last: record.clone(),
        },
    );
    (key, acquired)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn record(epoch: u64) -> LeaseRecord {
        LeaseRecord::new("s", epoch, 0, "holder s", 0)
    }

    #[test]
    fn without_an_identity_the_path_alone_keys_a_lease() {
        // A folder that cannot be opened (here: missing) has no identity: the entry is keyed
        // by its path, and lookups by that path find it, live and then stopped.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("gone").join(".finisher");
        let (k, acquired) = started(&dir, "s", &record(3));
        assert!(acquired.is_none());
        assert_eq!(k, key(&dir, "s"));
        assert_eq!(k.2, None);
        assert!(matches!(lookup(&key(&dir, "s"), &record(3)), Mine::Live));
        stopped(&k, 3);
        assert!(matches!(
            lookup(&key(&dir, "s"), &record(3)),
            Mine::Leftover
        ));
        assert!(stopped_at(&key(&dir, "s"), 3));
    }

    #[test]
    fn the_handle_and_the_path_name_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let (k, acquired) = started(tmp.path(), "s", &record(1));
        assert!(acquired.is_some());
        assert!(k.2.is_some(), "a temp dir has an identity");
        assert_eq!(k, key(tmp.path(), "s"), "found by a lookup at its path");
    }
}
