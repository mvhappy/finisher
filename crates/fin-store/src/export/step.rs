//! One segment's folder I/O (module docs, step 4), without the store: the fence, the
//! directory, adopting or encoding, the write and its read-back. [`super::plan_step`] plans it
//! under the store lock and [`super::apply_step`] applies the [`Outcome`] under it again.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_core::CoreError;
use serde_json::json;

use super::policy::Fence;
use super::prepare::{Prep, adoptable};
use super::{Attempt, MAX_FAILED_READS, READBACK_DELAY, READBACK_RETRIES, Row};
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::reserved::is_linked;
use crate::tick::StoreAccess;
use crate::{StoreError, segment};

/// A planned step: the next unexported rows of `branch` and what writing them needs.
pub(super) struct StepIo {
    pub(super) branch: String,
    pub(super) rows: Vec<Row>,
    pub(super) prev: Option<String>,
    pub(super) folder: Arc<dyn SegmentStore>,
    pub(super) dir: FolderKey,
    /// The attempt of a failed write to retry with the same bytes.
    pub(super) retry: Option<Attempt>,
    pub(super) prep: Prep,
    pub(super) fence: Fence,
    /// Checked with the fence: a twin marked by another project of the id stops the step.
    pub(super) twin: crate::devices::TwinMark,
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fail_at: Option<super::FailPoint>,
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) hooks: crate::tick::hooks::TickHooks,
}

/// What a step's folder I/O did.
pub(super) enum Outcome {
    /// The lease does not allow writing; `keep` is retried next time.
    Stopped { keep: Option<Attempt> },
    /// A folder failure; `keep` is retried next time with the same bytes.
    Failed {
        error: CoreError,
        keep: Option<Attempt>,
    },
    /// Our name holds something else.
    Collision {
        target: PathBuf,
        attempt: Attempt,
        why: String,
    },
    /// Written and verified by read-back: to mark.
    Wrote(Attempt),
    /// Found in the folder (a crash left it): to mark.
    Adopted(Attempt),
    /// Encoding found the database broken (`DB_ERROR`).
    Broken(StoreError),
    /// An injected `FailPoint` stopped it (`TEST_FAULT`); `keep` stays for the retry.
    #[cfg(any(test, feature = "test-hooks"))]
    Fault { keep: Attempt },
}

impl StepIo {
    /// Runs the step's folder I/O; `true` when it got as far as the write (which uses up an
    /// injected `FailPoint`).
    pub(super) fn run(mut self) -> (Outcome, bool) {
        let Ok(lease_epoch) = self.fence.check() else {
            return (Outcome::Stopped { keep: self.retry }, false);
        };
        if self.twin.marked() {
            return (Outcome::Stopped { keep: self.retry }, false);
        }
        // Never through a link (`crate::reserved`): checked before `create_dir_all`, which
        // would follow one, and after it.
        let folder = self.folder.as_ref();
        let dirs = std::slice::from_ref(&self.dir);
        let made = folder
            .validate(dirs)
            .and_then(|()| folder.make_dir(&self.dir))
            .and_then(|()| folder.validate(dirs));
        if let Err(e) = made {
            let error = folder_error(&folder.describe(&self.dir), &self.branch, &e);
            return (
                Outcome::Failed {
                    error,
                    keep: self.retry,
                },
                false,
            );
        }
        let attempt = match self.retry.take() {
            Some(a) => a,
            None => {
                let prev = self.prev.as_deref();
                let id = &self.prep.project_id;
                let dir = &self.dir;
                if let Some(found) = adoptable(folder, id, &self.branch, dir, &self.rows, prev) {
                    return (Outcome::Adopted(found), false);
                }
                let prev = self.prev.clone();
                match self
                    .prep
                    .encode(&self.branch, &self.rows, lease_epoch, prev)
                {
                    Ok(a) => a,
                    Err(e) => return (Outcome::Broken(e), false),
                }
            }
        };
        (self.write(attempt), true)
    }

    /// Writes `a` and verifies it by read-back.
    fn write(&self, a: Attempt) -> Outcome {
        let folder = self.folder.as_ref();
        let dir = &self.dir;
        let dirs = std::slice::from_ref(dir);
        #[cfg(any(test, feature = "test-hooks"))]
        if self.fail_at == Some(super::FailPoint::AfterTempWrite) {
            if let Ok(tmp) = dir.child(&crate::names::temp_name()) {
                let _ = folder.put_once(&tmp, &a.bytes);
            }
            return Outcome::Fault { keep: a };
        }
        #[cfg(any(test, feature = "test-hooks"))]
        self.hooks.at(crate::tick::hooks::TickPoint::ExportWrite);
        // The fence, right before the write: the lease, and no twin marked since (#523).
        if !self.fence.check().is_ok_and(|e| a.epoch <= e) || self.twin.marked() {
            return Outcome::Stopped { keep: Some(a) };
        }
        if let Err(e) = folder.validate(dirs) {
            return self.failed(&folder.describe(dir), &e, a);
        }
        let key = match dir.child(&a.name) {
            Ok(k) => k,
            Err(e) => return self.failed(&folder.describe(dir), &io::Error::from(e), a),
        };
        let written = folder.put_once(&key, &a.bytes);
        #[cfg(any(test, feature = "test-hooks"))]
        if self.fail_at == Some(super::FailPoint::AfterRename) {
            return Outcome::Fault { keep: a };
        }
        let target = folder.describe(&key);
        // Absent after a write that did not plainly fail: SMB may not show a fresh rename yet.
        let plain_failure = written.as_ref().is_err_and(|e| {
            !matches!(
                e.kind(),
                io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound
            )
        });
        // Only a write that put a file in place (or found one there) makes an unverifiable
        // read-back evidence of a foreign file; otherwise it is the folder failing.
        let file_in_place = written
            .as_ref()
            .map_or_else(|e| e.kind() == io::ErrorKind::AlreadyExists, |()| true);
        let retries = if plain_failure { 0 } else { READBACK_RETRIES };
        let mut a = a;
        match read_back(folder, &key, &a.hash, retries) {
            ReadBack::Ours => {}
            ReadBack::Other(why) => {
                return Outcome::Collision {
                    target,
                    attempt: a,
                    why,
                };
            }
            ReadBack::Missing(read_err) if read_err.kind() == io::ErrorKind::NotFound => {
                let e = written.err().unwrap_or(read_err);
                return self.failed(&target, &e, a);
            }
            ReadBack::Missing(read_err) if !file_in_place => {
                let e = written.err().unwrap_or(read_err);
                return self.failed(&target, &e, a);
            }
            ReadBack::Missing(read_err) => {
                a.failed_reads += 1;
                if a.failed_reads >= MAX_FAILED_READS {
                    let why = format!("{} read-backs failed: {read_err}", a.failed_reads);
                    return Outcome::Collision {
                        target,
                        attempt: a,
                        why,
                    };
                }
                return self.failed(&target, &read_err, a);
            }
        }
        // A link swapped in during the write: what was read back may lie outside the project.
        if let Err(e) = folder.validate(dirs) {
            return self.failed(&folder.describe(dir), &e, a);
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if self.fail_at == Some(super::FailPoint::BeforeMarkExported) {
            return Outcome::Fault { keep: a };
        }
        Outcome::Wrote(a)
    }

    fn failed(&self, path: &Path, e: &io::Error, a: Attempt) -> Outcome {
        Outcome::Failed {
            error: folder_error(path, &self.branch, e),
            keep: Some(a),
        }
    }
}

enum ReadBack {
    Ours,
    /// A complete file with other content (or damaged) under our name.
    Other(String),
    /// Absent, unreadable or still incomplete.
    Missing(io::Error),
}

/// Reads `key` back uncached; `NotFound` is retried `retries` times.
fn read_back(folder: &dyn SegmentStore, key: &FolderKey, hash: &str, retries: u32) -> ReadBack {
    let mut left = retries;
    let bytes = loop {
        match folder.read(key, ReadHow::Uncached) {
            Ok(b) => break b,
            Err(e) if e.kind() == io::ErrorKind::NotFound && left > 0 => {
                left -= 1;
                std::thread::sleep(READBACK_DELAY);
            }
            Err(e) => return ReadBack::Missing(e),
        }
    };
    match segment::decode(&bytes) {
        Ok(seg) if seg.hash == hash => ReadBack::Ours,
        Ok(seg) => ReadBack::Other(format!("hash {} is not ours", seg.hash)),
        Err(segment::SegError::Incomplete) => ReadBack::Missing(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the written segment reads back incomplete",
        )),
        Err(e) => ReadBack::Other(e.to_string()),
    }
}

/// A folder failure as reported in status: the records stay unexported.
fn folder_error(path: &Path, branch: &str, e: &io::Error) -> CoreError {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    CoreError::new(
        "PROJECT_DIR_UNWRITABLE",
        format!("cannot export to {}: {e}", path.display()),
    )
    .with_details(json!({ "path": path.to_string_lossy(), "branch": branch, "reason": e.to_string() }))
    .with_fix(if is_linked(e) {
        "replace the link with the real directory (links in .finisher are never followed); export retries automatically and nothing is lost"
    } else {
        "make the project folder writable or free space; export retries automatically and nothing is lost"
    })
}

/// An export pass that writes nothing (the lease not held or lost, the project read-only):
/// the rows it leaves are still refused for a link in place of a directory they would go
/// to (`crate::reserved`), as a write would be, not left in silence. `None`: `access` lost
/// the store.
pub(super) fn linked<A: StoreAccess>(
    access: &mut A,
    mut report: super::ExportReport,
) -> Option<super::ExportReport> {
    let (folder, pending) = access.with(|s| {
        let pending = super::rows::pending_branches(&s.conn).unwrap_or_default();
        (s.folder.clone(), pending)
    })?;
    report.error = pending.iter().find_map(|b| {
        let dir = FolderKey::segments(b).ok()?;
        let e = folder
            .validate(std::slice::from_ref(&dir))
            .err()
            .filter(is_linked)?;
        Some(folder_error(&folder.describe(&dir), b, &e))
    });
    Some(report)
}
