//! The session table's states and the staging root a record is bound to (`staging.rs`).

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use fin_probe::create::{FolderId, folder_id};

use super::err::{busy, io_error, open_error};
use super::{Error, Staging, os};

pub(super) enum State {
    Idle(Box<Staging>),
    /// A discard failed with no record to keep (none here, or its handle closed for the delete
    /// on Windows): poisoned, discard-pending, under this root.
    Pending(Root),
    /// A chunk, an open, a resume or a discard has it.
    Busy,
}

impl State {
    pub(super) fn root(&self) -> Option<&Root> {
        match self {
            State::Idle(st) => Some(&st.root),
            State::Pending(root) => Some(root),
            State::Busy => None,
        }
    }

    pub(super) fn poisoned(&self) -> bool {
        match self {
            State::Idle(st) => st.poisoned,
            State::Pending(_) => true,
            State::Busy => false,
        }
    }
}

pub(super) type Map = Arc<Mutex<HashMap<String, State>>>;

pub(super) fn lock(map: &Map) -> MutexGuard<'_, HashMap<String, State>> {
    // No call under the map can panic but an allocation.
    map.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ends a `Busy` hold of `session`: back to idle with `staging`, or gone without.
pub(super) fn settle(map: &Map, session: &str, staging: Option<Box<Staging>>) {
    put(map, session, staging.map(State::Idle));
}

/// Leaves `session` in `state`, or gone without.
pub(super) fn put(map: &Map, session: &str, state: Option<State>) {
    let mut map = lock(map);
    match state {
        Some(s) => map.insert(session.to_string(), s),
        None => map.remove(session),
    };
}

/// A staging root: its folder identity (what equality compares) and the path it was named by.
#[derive(Clone)]
pub(super) struct Root {
    pub(super) id: FolderId,
    pub(super) dir: PathBuf,
}

impl PartialEq for Root {
    fn eq(&self, other: &Root) -> bool {
        self.id == other.id
    }
}

/// The staging root `dir` (opened without following a link at it, checked owner-only).
pub(super) fn root_of(dir: &Path, session: &str) -> Result<(File, Root), Error> {
    let root = os::open_root(dir).map_err(|e| open_error(e, dir, session, true))?;
    let id = folder_id(&root).map_err(|e| io_error("inspect", &e))?;
    Ok((
        root,
        Root {
            id,
            dir: dir.to_path_buf(),
        },
    ))
}

/// Takes `session` for a call (`Busy`) after `check` passed on what is there; returns what was.
pub(super) fn hold(
    map: &Map,
    session: &str,
    check: impl FnOnce(Option<&State>) -> Result<(), Error>,
) -> Result<Option<State>, Error> {
    let mut map = lock(map);
    let state = map.get(session);
    if matches!(state, Some(State::Busy)) {
        return Err(busy(session));
    }
    check(state)?;
    Ok(map.insert(session.to_string(), State::Busy))
}
