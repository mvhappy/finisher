//! A scan of some branch directories only (U2 stage 3 Task 7, D2's inline import pass: spec 4
//! §4.9.3 "The ordering rule is per branch"): one listing of each `segments/<b>/` asked for
//! (refreshed first where the client caches listings, as the full scan does), each file
//! classified as the full scan classifies it. The cache keeps every other directory's entries.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use super::{Cached, Entry, NotArrivedWhy, Place, Scanner, Walk, file, list, valid_branch};
use crate::folder::{FolderKey, SegmentStore, What};
use crate::storage_kind::DirCache;

impl Scanner {
    /// The entries of `segments/<b>/` for each of `branches` (names that are no branch id
    /// are skipped), in that order, then by name. A listing that fails, or a reserved
    /// directory that is a link, fails the scan, as in [`Scanner::scan_folder_for`].
    pub(crate) fn scan_branch_dirs(
        &mut self,
        folder: &dyn SegmentStore,
        cache: DirCache,
        branches: &[String],
    ) -> io::Result<Vec<Entry>> {
        let mut w = Walk {
            old: self.cache.clone(),
            new: HashMap::new(),
            out: Vec::new(),
        };
        let mut listed: Vec<PathBuf> = Vec::new();
        let walked = self.walk_dirs(&mut w, folder, cache, branches, &mut listed);
        // Kept for the cache that owns them ([`Scanner::settle_dirs`], [`Scanner::adopt_dirs`]):
        // this one may be a snapshot another pass shares.
        self.dirs_found = Some((listed, w.new));
        walked.map(|()| w.out)
    }

    /// What the last [`Scanner::scan_branch_dirs`] of this scanner found replaces what its
    /// cache held under those directories; every other entry stays.
    pub(crate) fn settle_dirs(&mut self) {
        if let Some(found) = self.dirs_found.take() {
            merge(&mut self.cache, found);
        }
    }

    /// [`Scanner::settle_dirs`] with what `other` (a snapshot of this cache a pass scanned
    /// beside another) found: a pass hands back what it verified without replacing a newer
    /// cache another pass left. In place: no copy of the map unless another pass still shares
    /// it (a tick reading).
    pub(crate) fn adopt_dirs(&mut self, mut other: Scanner) {
        let found = other.dirs_found.take();
        drop(other);
        if let Some(found) = found {
            merge(&mut self.cache, found);
        }
    }

    /// Before this scanner (a full pass's) replaces `current`, the store's cache: the entries
    /// another pass verified into `current` since this one's walk started from it (an inline
    /// pass's adopted directories, `adopt_dirs`), absent from its result, are kept. Write-once
    /// files: an entry is used only for a path a later walk lists, so one kept for a file gone
    /// since is dropped at the next full walk. An older snapshot never replaces a newer one.
    pub(crate) fn keep_since(&mut self, current: &Scanner) {
        let Some(base) = self.walked_from.take() else {
            return;
        };
        if Arc::ptr_eq(&base, &current.cache) {
            return;
        }
        let added: Vec<(PathBuf, Cached)> = current
            .cache
            .iter()
            .filter(|(p, _)| !base.contains_key(*p) && !self.cache.contains_key(*p))
            .map(|(p, c)| (p.clone(), c.clone()))
            .collect();
        if !added.is_empty() {
            Arc::make_mut(&mut self.cache).extend(added);
        }
    }

    fn walk_dirs(
        &self,
        w: &mut Walk,
        folder: &dyn SegmentStore,
        cache: DirCache,
        branches: &[String],
        listed: &mut Vec<PathBuf>,
    ) -> io::Result<()> {
        let mut keys = vec![FolderKey::dot(), FolderKey::segments_root()];
        for b in branches.iter().filter(|b| valid_branch(b)) {
            let Ok(dir) = FolderKey::segments(b) else {
                continue;
            };
            if cache.refresh {
                // The probe is a write: never through a link.
                folder.validate(std::slice::from_ref(&dir))?;
                folder.refresh_listing(&dir);
            }
            let items = list(folder, &dir)?;
            #[cfg(any(test, feature = "test-hooks"))]
            LISTED.with(|l| l.borrow_mut().push(b.clone()));
            listed.push(folder.describe(&dir));
            keys.push(dir);
            for f in items {
                self.check_cancel()?;
                if f.meta.what != What::Dir {
                    file::entry(w, folder, &f, Place::Seg(b));
                }
            }
        }
        // A link swapped in while the files were read: nothing read through it is used.
        folder.validate(&keys)
    }
}

/// Replaces what `cache` holds under the directories `found` listed by what they held.
fn merge(
    cache: &mut Arc<HashMap<PathBuf, Cached>>,
    (listed, new): (Vec<PathBuf>, HashMap<PathBuf, Cached>),
) {
    let c = Arc::make_mut(cache);
    c.retain(|p, _| !listed.iter().any(|d| p.starts_with(d)));
    c.extend(new);
}

/// Whether a file not arrived yet (`why`) holds the sync gate of its directory: a placeholder,
/// an incomplete file or one locked by its writer (spec §3.6; the full pass's status and the
/// inline pass ask the same).
pub(crate) fn arriving(why: NotArrivedWhy) -> bool {
    matches!(
        why,
        NotArrivedWhy::Placeholder | NotArrivedWhy::Incomplete | NotArrivedWhy::Locked
    )
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static LISTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(any(test, feature = "test-hooks"))]
impl Scanner {
    /// Test hook: the paths this scanner's cache holds verified entries for.
    #[doc(hidden)]
    pub fn cached_paths_for_test(&self) -> Vec<String> {
        self.cache
            .keys()
            .map(|p| p.to_string_lossy().to_string())
            .collect()
    }
}

/// Test hook: the branch directories [`Scanner::scan_branch_dirs`] listed on this thread since
/// the last call, in order.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn branch_dirs_listed_for_test() -> Vec<String> {
    LISTED.with(|l| std::mem::take(&mut *l.borrow_mut()))
}
