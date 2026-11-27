//! Steps 1–3 of an import pass and the lease-file read (module docs): the folder I/O, run
//! without the store ([`ImportPlan::read`], `crate::tick`'s unlocked phase) between
//! [`Store::import_plan`] and [`Store::import_apply`].

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use fin_core::CoreError;
use serde_json::json;

use super::{ImportReport, hydrate};
use crate::chain::SegRef;
use crate::export::Fence;
use crate::folder::{FolderKey, SegmentStore};
use crate::lease::MonoClock;
use crate::lease::tops::LeaseTops;
use crate::project_file::ProjectFile;
use crate::scan::{Entry, ForeignContent, NotArrivedWhy, Scanner};
use crate::segment::Segment;
use crate::storage_kind::DirCache;
use crate::{Store, StoreError};

/// The lease-file read's key: the segment hashes listed and the leases held then.
pub(super) type LeaseSeen = (BTreeSet<String>, BTreeMap<String, u64>);

/// What an import pass takes out of the store to read the folder with.
pub(crate) struct ImportPlan {
    project_dir: PathBuf,
    folder: Arc<dyn SegmentStore>,
    /// The folder's directory cache (whether the scan refreshes listings first).
    dir_cache: DirCache,
    scanner: Scanner,
    segrefs: HashMap<String, SegRef>,
    hydrate_from: Option<PathBuf>,
    genesis: String,
    /// The fence of every branch held when planned.
    pub(super) fences: Vec<Fence>,
    forked: bool,
    lease_seen: Option<LeaseSeen>,
    lease_top: LeaseTops,
    clock: Arc<dyn MonoClock>,
    /// [`crate::tick::Phase::io_gen`] when planned.
    pub(super) io_gen: u64,
    /// `ImportState::cancel`: the scan stops between segment files once it is raised.
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// D2's inline pass (`super::filtered`): only these branch directories are listed, nothing
    /// is hydrated, and the project file, `devices/` and the lease files are not read.
    pub(super) only: Option<Vec<String>>,
    /// `devices/` as the last pass read it (kept by a filtered pass).
    claims: crate::branch::authority::Claims,
    #[cfg(any(test, feature = "test-hooks"))]
    hooks: crate::tick::hooks::TickHooks,
}

/// A foreign file: its path, conflict-copy pattern and, if it decodes as one, the segment.
pub(super) type Foreign = (
    PathBuf,
    Option<crate::conflict_names::Provider>,
    Option<Arc<Segment>>,
);

/// What the folder held (steps 1–3).
pub(super) struct Folder {
    /// The report so far: `hydrated` and `not_arrived`.
    pub(super) report: ImportReport,
    pub(super) by_branch: HashMap<String, Vec<SegRef>>,
    pub(super) present: HashMap<String, SegRef>,
    pub(super) foreign: Vec<Foreign>,
    pub(super) newer: bool,
    pub(super) foreign_genesis: Vec<String>,
    /// Damaged, incomplete and locked files, and when they were seen (verify's 60 s rule).
    pub(super) damaged: Vec<(PathBuf, u64, Option<SystemTime>)>,
    pub(super) seen_at: Instant,
    /// The leases held right after the scan (a full check each), by branch.
    pub(super) held: BTreeMap<String, u64>,
    pub(super) lease_seen: LeaseSeen,
    pub(super) lease_top: LeaseTops,
}

/// What [`ImportPlan::read`] hands back to [`Store::import_apply`].
pub(crate) struct ImportRead {
    pub(super) scanner: Scanner,
    pub(super) hydrate_from: Option<PathBuf>,
    pub(super) genesis: String,
    pub(super) fences: Vec<Fence>,
    pub(super) io_gen: u64,
    /// The folder could not be listed (`IO_ERROR`): nothing else was read.
    pub(super) folder: Result<Folder, CoreError>,
    /// `finisher.project.json` as read before the scan (when it could be).
    pub(crate) project_file: Option<ProjectFile>,
    /// Conflict copies of the project file beside it (status).
    pub(crate) project_file_copies: Vec<String>,
    /// The device hashes claimed in `devices/` (branch authority, `crate::branch::authority`).
    pub(super) claims: crate::branch::authority::Claims,
}

impl Store {
    /// Takes out what an import pass reads the folder with (under the store lock).
    pub(crate) fn import_plan(&mut self) -> Result<ImportPlan, StoreError> {
        let genesis = crate::project_file::db_genesis_hash(&self.conn)?;
        Ok(ImportPlan {
            project_dir: self.project_dir.clone(),
            folder: self.folder.clone(),
            dir_cache: self.dir_cache(),
            // A snapshot (shared): the store keeps its cache for a pass beside this one.
            scanner: self.import.scanner.clone(),
            // Cloned (shared segments): status and compaction read it meanwhile.
            segrefs: self.import.segrefs.clone(),
            hydrate_from: self.import.hydrate_from.clone(),
            genesis,
            fences: self
                .export
                .leases
                .held()
                .iter()
                .map(|b| self.export.leases.fence(b))
                .collect(),
            forked: self.import.forked,
            lease_seen: self.import.lease_seen.clone(),
            lease_top: self.import.lease_top.clone(),
            clock: self.ctl.params.clock.clone(),
            io_gen: self.phase.io_gen,
            cancel: self.import.cancel.clone(),
            only: None,
            claims: self.import.claims.clone(),
            #[cfg(any(test, feature = "test-hooks"))]
            hooks: self.phase.hooks.clone(),
        })
    }
}

impl ImportPlan {
    /// Reads the folder (no store, no database).
    pub(crate) fn read(mut self) -> ImportRead {
        if self.only.is_some() {
            let folder = self.folder();
            return ImportRead {
                scanner: self.scanner,
                hydrate_from: self.hydrate_from,
                genesis: self.genesis,
                fences: self.fences,
                io_gen: self.io_gen,
                folder,
                project_file: None,
                project_file_copies: Vec::new(),
                claims: self.claims,
            };
        }
        let project_file = crate::project_file::read_once_in(self.folder.as_ref()).ok();
        let project_file_copies = crate::status::project_file_copies(self.folder.as_ref());
        let claims = crate::branch::authority::Claims::read(self.folder.as_ref());
        let folder = self.folder();
        #[cfg(any(test, feature = "test-hooks"))]
        self.hooks.at(crate::tick::hooks::TickPoint::ImportRead);
        ImportRead {
            scanner: self.scanner,
            hydrate_from: self.hydrate_from,
            genesis: self.genesis,
            fences: self.fences,
            io_gen: self.io_gen,
            folder,
            project_file,
            project_file_copies,
            claims,
        }
    }

    fn folder(&mut self) -> Result<Folder, CoreError> {
        let mut report = ImportReport::default();
        let dot = self.project_dir.join(".finisher");
        let folder = self.folder.clone();
        let folder = folder.as_ref();
        self.scanner.cancel = self.cancel.clone();
        // The folder vanished (unmounted, renamed): never read that as "empty".
        let listed = if !folder.is_dir(&FolderKey::dot()) {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{} is missing", dot.display()),
            ))
        } else if let Some(only) = &self.only {
            self.scanner.scan_branch_dirs(folder, self.dir_cache, only)
        } else {
            self.scanner.scan_folder_for(folder, self.dir_cache)
        };
        let entries = listed.map_err(|e| {
            CoreError::new(
                "IO_ERROR",
                format!("cannot list {}: {e}", self.project_dir.display()),
            )
            .with_details(json!({ "path": self.project_dir.to_string_lossy() }))
        })?;
        if self.only.is_none() {
            report.hydrated = hydrate::run(folder, &entries, &mut self.hydrate_from);
        }

        // Classify. A segment written under another genesis (`genesisHash`) is another
        // project's history under this id (a hand-made copy, an edited project): it is not
        // imported, and the pass reports `GENESIS_MISMATCH` (read-only `IMPORT_ERROR`) until it
        // is moved out. It is not quarantined: its records belong to no history of ours.
        let mut foreign_genesis: Vec<String> = vec![];
        let mut by_branch: HashMap<String, Vec<SegRef>> = HashMap::new();
        let mut present = HashMap::new();
        let mut foreign = vec![];
        let mut newer = false;
        for entry in &entries {
            match entry {
                Entry::Segment { branch, seg, name } if seg.header.genesis_hash != self.genesis => {
                    let path = dot.join("segments").join(branch).join(name.to_string());
                    foreign_genesis.push(path.to_string_lossy().into_owned());
                }
                Entry::Segment { branch, seg, .. } => {
                    let r = self
                        .segrefs
                        .get(&seg.hash)
                        .cloned()
                        .unwrap_or_else(|| SegRef::new(seg.clone()));
                    by_branch.entry(branch.clone()).or_default().push(r.clone());
                    present.insert(seg.hash.clone(), r);
                }
                Entry::Newer { .. } | Entry::UnsupportedHash { .. } => newer = true,
                Entry::NotArrived { path, why } => report.not_arrived.push((path.clone(), *why)),
                Entry::Foreign {
                    path,
                    conflict_copy,
                    content,
                } => {
                    if matches!(
                        content,
                        Some(ForeignContent::Newer { .. } | ForeignContent::UnsupportedHash)
                    ) {
                        newer = true;
                    }
                    let seg = match content {
                        Some(ForeignContent::Segment(s)) => Some(s.clone()),
                        _ => None,
                    };
                    foreign.push((path.clone(), *conflict_copy, seg));
                }
                _ => {}
            }
        }
        let damaged: Vec<_> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Damaged {
                    path,
                    len,
                    modified,
                    ..
                } => Some((path.clone(), *len, *modified)),
                Entry::NotArrived {
                    path,
                    why: NotArrivedWhy::Incomplete | NotArrivedWhy::Locked,
                } => {
                    let (len, mtime) = crate::scan::stat_now(folder, path);
                    Some((path.clone(), len, mtime))
                }
                _ => None,
            })
            .collect();
        let seen_at = self.clock.now();
        for segs in by_branch.values_mut() {
            segs.sort_by(|a, b| a.hash().cmp(b.hash()));
        }
        let held: BTreeMap<String, u64> = self
            .fences
            .iter()
            .filter_map(|f| Some((f.branch().to_string(), f.check().ok()?)))
            .collect();
        // Lease files for the rewind rule, never under the database lock (module docs).
        let lease_seen: LeaseSeen = (present.keys().cloned().collect(), held.clone());
        let lease_top = if self.only.is_none()
            && (self.forked || self.lease_seen.as_ref() != Some(&lease_seen))
        {
            LeaseTops::read(&dot)
        } else {
            self.lease_top.clone()
        };
        Ok(Folder {
            report,
            by_branch,
            present,
            foreign,
            newer,
            foreign_genesis,
            damaged,
            seen_at,
            held,
            lease_seen,
            lease_top,
        })
    }
}
