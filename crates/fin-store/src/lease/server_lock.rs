//! The server-data lock: `<server-data>/projects/<id>/lease.lock`, an OS file lock
//! ([`File::try_lock`]: `flock` on Unix, `LockFileEx` on Windows) that a [`super::Lease`]
//! holds for its whole life, including while its heartbeat thread is stuck in I/O (the
//! handle is in the lease's shared state). It never lives in the project folder (the spec
//! forbids OS locks there) and is never a PID file.
//!
//! What it answers: whether any process using this server data still holds a lease on the
//! project. A restarted server finds `lease.json` naming its own server id, which the
//! in-process registry cannot vouch for; without this it would wait out staleness (about a
//! minute) like any other server. So, in [`super::Contender`]:
//! - our own record, the lock is free, the record's holder host is this host, and the server
//!   data is on local storage (an OS lock on a network or sync folder proves nothing) → the
//!   previous process is gone: re-take at once, at a **fresh** epoch through a claim (the claim
//!   still settles a race with another server);
//! - our own record and the lock is held → another process of this server data holds it: held,
//!   follow;
//! - the lock cannot be taken for another reason → no shortcut.
//!
//! Every acquisition takes the lock first when one is configured; if another process holds
//! it, the acquisition backs off.
//!
//! **`beat.lock`** ([`BeatLock`], spec 4 §4.9.3 "The OS lock"; U2 stage 3 Task 3) is the same
//! kind of lock for the per-branch leases, beside `lease.lock` until the store switches
//! (Task 5a): `<server-data>/projects/<id>/beat.lock`, held by the one process of a server data
//! that beats the project ([`super::scheduler`]) for as long as it beats. A record naming our
//! device hash under another `run` while the lock is ours proves that run's process gone: the
//! restart shortcut per branch. It is built only from a [`ServerIdentity`], which only
//! [`crate::server_identity`] makes, after the copy-class renewal (`otherMachine`,
//! `otherDirectory`, `sharedId`): a copied server data has a new id by then, so it never takes
//! its source's records as its own (judge, 2026-11-26).

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use crate::ServerIdentity;

/// The file name of the per-branch leases' OS lock in a project's server-data directory.
pub const BEAT_LOCK: &str = "beat.lock";

/// Where `beat.lock` lives, and whether the restart shortcut may use it (module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeatLock {
    pub(crate) path: PathBuf,
    /// The server data, where a twin found by the beat is marked (`server-id.shared`).
    pub(crate) server_data: PathBuf,
    /// The id the renewal left: the shortcut serves only a holder of this id.
    pub(crate) id: String,
    /// A clone would have been detected and the server data is on local storage.
    pub(crate) shortcut: bool,
}

impl BeatLock {
    /// `beat.lock` in `data_dir` (`<server-data>/projects/<id>`), for `identity`, which
    /// [`crate::server_identity`] returned after its renewal ran: the order the restart
    /// shortcut needs. `local`: the server data is on local storage.
    pub fn after_renewal(
        server_data: &Path,
        data_dir: &Path,
        identity: &ServerIdentity,
        local: bool,
    ) -> BeatLock {
        BeatLock {
            path: data_dir.join(BEAT_LOCK),
            server_data: server_data.to_path_buf(),
            id: identity.id.clone(),
            shortcut: identity.shortcut_ok && local,
        }
    }

    /// Test hook: the same for `id` as read, skipping the renewal (a copied server data still
    /// under its source's id), to show the double holder the order prevents.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn skipping_renewal_for_test(server_data: &Path, data_dir: &Path, id: &str) -> BeatLock {
        BeatLock {
            path: data_dir.join(BEAT_LOCK),
            server_data: server_data.to_path_buf(),
            id: id.to_string(),
            shortcut: true,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Where the lock lives and whether the restart shortcut may use it.
#[derive(Debug, Clone)]
pub struct ServerLock {
    pub path: PathBuf,
    /// The server data is on local storage.
    pub shortcut: bool,
}

/// A held lock (released when dropped).
#[derive(Debug)]
pub(crate) struct Held(#[allow(dead_code)] File);

pub(crate) enum Attempt {
    Locked(Held),
    /// Another process (or another open handle) holds it.
    Busy,
    /// It cannot be opened or locked for another reason.
    Failed,
}

pub(crate) fn try_lock(path: &Path) -> Attempt {
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
    {
        Ok(f) => f,
        Err(_) => return Attempt::Failed,
    };
    match file.try_lock() {
        Ok(()) => Attempt::Locked(Held(file)),
        Err(TryLockError::WouldBlock) => Attempt::Busy,
        Err(TryLockError::Error(_)) => Attempt::Failed,
    }
}

/// Whether a record's holder description (`"<host> (finisher <version>)"`) names this host.
pub(crate) fn same_host(holder: &str) -> bool {
    holder
        .rsplit_once(" (finisher ")
        .is_some_and(|(host, _)| host == super::host_name())
}
