//! A finish's hold of a staged session (`ingestFinish`, plan 2026-11-28-remote-ingest Task 3):
//! the session held for the whole placement, so no chunk, resume or discard runs beside it, with
//! its staging file, its session folder's handle (the same-volume move renames `data` relative
//! to it) and its digest. The hold ends by [`Finishing::release`]: back to idle (the staging
//! kept, for a discard), poisoned (a file operation failed), or ended with the staging removed.

use std::fs::File;
use std::path::Path;

use super::err::*;
use super::state::*;
use super::{DATA, Digest, Error, Sessions, Staging, os};

/// How a finish's hold ends.
pub enum End {
    /// Back to idle, the staging as it was (a refusal before anything moved).
    Keep,
    /// The staged file moved or a file operation failed: it takes only a discard now, and its
    /// handle is closed.
    Poison,
    /// Placed: the session ends here and its staging folder is removed.
    Done,
}

/// A session held for its finish.
pub struct Finishing<'a> {
    sessions: &'a Sessions,
    dir: &'a Path,
    session: String,
    staging: Option<Box<Staging>>,
    folder: File,
}

impl Sessions {
    /// Holds `session` for its finish: open here under `dir` (after a restart, `ingestResume`
    /// first), idle and not poisoned, every declared byte committed (`INGEST_OFFSET {expected}`
    /// otherwise); its session folder is opened no-follow relative to the root.
    pub fn finishing<'a>(&'a self, dir: &'a Path, session: &str) -> Result<Finishing<'a>, Error> {
        check_id(session)?;
        let (root, id) = root_of(dir, session)?;
        let held = hold(&self.map, session, |state| match state {
            None => Err(not_found(session)),
            Some(s) if s.root() != Some(&id) => Err(other_root(dir)),
            Some(s) if s.poisoned() => Err(poisoned(session)),
            Some(_) => Ok(()),
        })?;
        let Some(State::Idle(st)) = held else {
            // `hold` refused a busy session, and anything but idle is poisoned.
            put(&self.map, session, held);
            return Err(poisoned(session));
        };
        if st.committed != st.bytes {
            let committed = st.committed;
            settle(&self.map, session, Some(st));
            return Err(offset_error(committed));
        }
        match os::folder(&root, session) {
            Ok(folder) => Ok(Finishing {
                sessions: self,
                dir,
                session: session.to_string(),
                staging: Some(st),
                folder,
            }),
            Err(e) => {
                settle(&self.map, session, Some(st));
                Err(open_error(e, dir, session, false))
            }
        }
    }
}

impl Finishing<'_> {
    /// The whole upload's digest.
    pub fn digest(&self) -> Digest {
        let st = self.st();
        Digest {
            offset: st.committed,
            bytes: st.bytes,
            hash: st.hasher.finalize(),
        }
    }

    /// The staging file.
    pub fn file(&self) -> &File {
        &self.st().file
    }

    /// The session folder holding it, and its name there.
    pub fn folder(&self) -> (&File, &'static str) {
        (&self.folder, DATA)
    }

    fn st(&self) -> &Staging {
        self.staging.as_ref().expect("held until released")
    }

    /// Ends the hold as `end` says; with [`End::Done`] the staging folder is removed (its
    /// `data` gone already when moved), and a failure there is the discard's (the session left
    /// poisoned and discard-pending).
    pub fn release(mut self, end: End) -> Result<(), Error> {
        let mut st = self.staging.take().expect("held until released");
        match end {
            End::Keep => settle(&self.sessions.map, &self.session, Some(st)),
            // Poisoned with no handle kept (discard-pending): the staging file may have moved to
            // the project's temporary, whose removal on Windows without POSIX semantics completes
            // only once this last handle closes (review 2, #1).
            End::Poison => {
                let root = st.root.clone();
                drop(st);
                put(
                    &self.sessions.map,
                    &self.session,
                    Some(State::Pending(root)),
                );
            }
            End::Done => {
                st.poisoned = true;
                settle(&self.sessions.map, &self.session, Some(st));
            }
        }
        match end {
            End::Done => self.sessions.discard(self.dir, &self.session),
            End::Keep | End::Poison => Ok(()),
        }
    }
}

impl Drop for Finishing<'_> {
    /// A hold dropped unreleased (a panic) poisons the session.
    fn drop(&mut self) {
        if let Some(mut st) = self.staging.take() {
            st.poisoned = true;
            settle(&self.sessions.map, &self.session, Some(st));
        }
    }
}
