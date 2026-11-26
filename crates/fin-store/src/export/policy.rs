//! Export cadence, the lease seen by export, and the temp-file sweep.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use fin_core::CoreError;

use crate::folder::{FolderKey, SegmentStore};
use crate::lease::LeaseLost;
use crate::lease::activity::WriteFence;
use crate::lease::authority::{HeldLease, LeaseFence};
use crate::names;
use crate::storage_kind::StorageKind;

/// Segment export delay after commits…
pub(crate) const DELAY: Duration = Duration::from_secs(2);
/// …and under churn (more than [`CHURN_SEGMENTS`] segments within [`CHURN_WINDOW`]) on a local
/// disk or a share. Kept short for follow latency: a commit waits up to this long before
/// another server can see it. It caps a continuous session at 12 segments a minute, and
/// compaction (`crate::compact`, more than 200 non-pack segments on a branch) packs them, so
/// the count on a share stays bounded.
pub(crate) const CHURN_DELAY: Duration = Duration::from_secs(5);
/// …and under churn on a sync folder: every file is an upload and a download for the sync
/// client, and compaction deletes there only after a 24 h grace, so the rate stays low.
pub(crate) const SYNC_CHURN_DELAY: Duration = Duration::from_secs(30);
pub(crate) const CHURN_SEGMENTS: usize = 30;
pub(crate) const CHURN_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Temp files unchanged this long (2×TTL) are crash leftovers.
pub(crate) const TEMP_MAX_AGE: Duration = Duration::from_secs(20);
/// How often the temp sweep runs.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(10);

/// How long to wait before writing: 2 s, or while more than 30 segments were written in the
/// last 10 minutes 5 s ([`CHURN_DELAY`]; 30 s on a sync folder, [`SYNC_CHURN_DELAY`]).
#[derive(Debug, Default)]
pub(crate) struct ExportPolicy {
    recent: VecDeque<Instant>,
}

impl ExportPolicy {
    pub(crate) fn delay(&self, now: Instant, kind: StorageKind) -> Duration {
        let recent = self
            .recent
            .iter()
            .filter(|t| now.saturating_duration_since(**t) <= CHURN_WINDOW)
            .count();
        if recent <= CHURN_SEGMENTS {
            DELAY
        } else if kind.is_sync() {
            SYNC_CHURN_DELAY
        } else {
            CHURN_DELAY
        }
    }

    pub(super) fn wrote(&mut self, now: Instant) {
        self.recent.push_back(now);
        while self
            .recent
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) > CHURN_WINDOW)
        {
            self.recent.pop_front();
        }
    }
}

/// The leases as the store sees them, one per branch it holds (spec 4 §4.9.3; U2 stage 3 Task
/// 6): a commit fences its branch set ([`StoreLeases::fence_write`]) and an export each
/// segment's branch ([`StoreLeases::fence`]) right before writing, and refuse when the check
/// fails. There is no way to get an epoch without that check. A branch with no lease here is
/// not held: nothing of it is written until a write acquires it. The store is the leases' only
/// owner: removing one lets it go (dropping a [`HeldLease`] releases nothing).
#[derive(Debug, Default)]
pub(crate) struct StoreLeases(BTreeMap<String, Box<dyn HeldLease>>);

/// Why there is no epoch while `branch`'s lease is not held (`LEASE_LOST`; the reason reaches
/// clients in its details).
fn not_held(branch: &str) -> CoreError {
    CoreError::from(LeaseLost::lost(
        crate::lease::LostKind::Unavailable,
        format!("this server does not hold the lease of branch {branch}"),
    ))
}

impl StoreLeases {
    /// `branch`'s lease, held or lost since (not yet dropped).
    pub(crate) fn get(&self, branch: &str) -> Option<&dyn HeldLease> {
        self.0.get(branch).map(AsRef::as_ref)
    }

    /// `lease` is in force for `branch` now (replacing any other).
    pub(crate) fn insert(&mut self, branch: &str, lease: Box<dyn HeldLease>) {
        self.0.insert(branch.to_string(), lease);
    }

    /// Lets go of `branch`'s lease (returned to release it).
    pub(crate) fn remove(&mut self, branch: &str) -> Option<Box<dyn HeldLease>> {
        self.0.remove(branch)
    }

    /// Lets go of every lease (returned to release them).
    pub(crate) fn take_all(&mut self) -> BTreeMap<String, Box<dyn HeldLease>> {
        std::mem::take(&mut self.0)
    }

    /// Every branch with a lease here, held or lost since, in id order.
    pub(crate) fn branches(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    /// Whether `branch`'s lease is held now (in memory).
    pub(crate) fn holds(&self, branch: &str) -> bool {
        self.quick_check(branch).is_ok()
    }

    /// Whether any lease is held now (in memory).
    pub(crate) fn any_held(&self) -> bool {
        self.0.values().any(|l| l.quick_check().is_ok())
    }

    /// The branches held now (in memory), in id order.
    pub(crate) fn held(&self) -> Vec<String> {
        self.0
            .iter()
            .filter(|(_, l)| l.quick_check().is_ok())
            .map(|(b, _)| b.clone())
            .collect()
    }

    /// The in-memory part of [`StoreLeases::check`] ([`HeldLease::quick_check`]): for use under
    /// a database lock and per temp-file delete. No folder I/O.
    pub(crate) fn quick_check(&self, branch: &str) -> Result<u64, CoreError> {
        match self.0.get(branch) {
            Some(l) => l.quick_check().map_err(CoreError::from),
            None => Err(not_held(branch)),
        }
    }

    /// [`HeldLease::fence_write`] of `branch`: the write marked in flight on the lease's
    /// activity, then a full check up to `max_age` old trusted (commits only). Hold the
    /// [`WriteFence`] through the commit.
    pub(crate) fn fence_write(
        &self,
        branch: &str,
        max_age: Duration,
    ) -> Result<WriteFence, CoreError> {
        match self.0.get(branch) {
            Some(l) => l.fence_write(Some(max_age)).map_err(CoreError::from),
            None => Err(not_held(branch)),
        }
    }

    /// `branch`'s current epoch if this server may write it now, else why not (`LEASE_LOST`).
    pub(crate) fn check(&self, branch: &str) -> Result<u64, CoreError> {
        match self.0.get(branch) {
            Some(l) => l.check().map_err(CoreError::from),
            None => Err(not_held(branch)),
        }
    }

    /// The fence of `branch`'s lease in force, for folder I/O run without the store ([`Fence`]).
    pub(crate) fn fence(&self, branch: &str) -> Fence {
        Fence {
            branch: branch.to_string(),
            lease: self.0.get(branch).map(|l| l.fence()),
        }
    }

    /// `branch`'s lease unless it is a test lease (`Store::set_test_lease`): the one a poll
    /// re-checks, a lost one is dropped, and a newer format or a twin lets go of.
    pub(crate) fn real(&self, branch: &str) -> Option<&dyn HeldLease> {
        let l = self.0.get(branch)?.as_ref();
        #[cfg(any(test, feature = "test-hooks"))]
        if l.as_any().is::<crate::lease::authority::FixedLease>() {
            return None;
        }
        Some(l)
    }

    /// Whether any lease here is a real one ([`StoreLeases::real`]).
    pub(crate) fn any_real(&self) -> bool {
        self.0.keys().any(|b| self.real(b).is_some())
    }
}

/// [`StoreLeases`]'s checks of one branch taken out of the store: a tick's folder I/O runs
/// without the store lock (`crate::tick`), and every write in it is fenced by the lease of its
/// branch that was in force when it was planned. One that the store let go (or replaced) since
/// fails ([`LeaseFence`]).
#[derive(Clone)]
pub(crate) struct Fence {
    branch: String,
    lease: Option<Arc<dyn LeaseFence>>,
}

impl Fence {
    /// [`StoreLeases::check`] (folder I/O).
    pub(crate) fn check(&self) -> Result<u64, CoreError> {
        match &self.lease {
            Some(f) => f.check().map_err(CoreError::from),
            None => Err(not_held(&self.branch)),
        }
    }

    /// [`StoreLeases::quick_check`] (in memory).
    pub(crate) fn quick_check(&self) -> Result<u64, CoreError> {
        match &self.lease {
            Some(f) => f.quick_check().map_err(CoreError::from),
            None => Err(not_held(&self.branch)),
        }
    }

    /// The branch this fence is of.
    pub(crate) fn branch(&self) -> &str {
        &self.branch
    }

    /// Whether the store's lease of this fence's branch now (in `leases`) is still the lease
    /// this fence was taken from.
    pub(crate) fn is_current(&self, leases: &StoreLeases) -> bool {
        match (&self.lease, leases.get(&self.branch)) {
            (None, None) => true,
            (Some(f), Some(l)) => f.is(l),
            _ => false,
        }
    }
}

/// Removes our own temp files once they have been seen unchanged for [`TEMP_MAX_AGE`].
///
/// Age is observed, never computed from the mtime: the mtime is the file server's clock,
/// which may be far from ours. Each temp file is remembered with its `(len, mtime)` and the
/// monotonic time it was first seen so; any change restarts its clock.
#[derive(Debug, Default)]
pub(crate) struct TempSweep {
    seen: HashMap<FolderKey, (u64, Option<SystemTime>, Instant)>,
}

impl TempSweep {
    /// One sweep of each of `dirs`. Errors are ignored: the next sweep tries again. Each
    /// delete is fenced by `may_delete` (the lease's in-memory check): the folder belongs to
    /// whoever holds the lease now.
    pub(super) fn sweep(
        &mut self,
        folder: &dyn SegmentStore,
        dirs: &[FolderKey],
        now: Instant,
        may_delete: &dyn Fn() -> bool,
    ) {
        let mut present = HashMap::new();
        for dir in dirs {
            let Ok(listed) = folder.list_names(dir, false) else {
                continue;
            };
            for e in listed.entries {
                // A temp name is always a key (`names::temp_name`).
                let Some(key) = e.key.filter(|k| k.name().is_some_and(names::is_temp)) else {
                    continue;
                };
                let Ok(Some(meta)) = folder.stat(&key) else {
                    continue;
                };
                let state = (meta.len, meta.modified);
                let since = match self.seen.get(&key) {
                    Some((len, mtime, since)) if (*len, *mtime) == state => *since,
                    _ => now,
                };
                if now.saturating_duration_since(since) >= TEMP_MAX_AGE
                    && may_delete()
                    && folder.validate(std::slice::from_ref(dir)).is_ok()
                    && folder.remove(&key).is_ok()
                {
                    continue;
                }
                present.insert(key, (state.0, state.1, since));
            }
        }
        self.seen = present;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::folder::LocalFolder;
    use std::fs;

    #[test]
    fn the_temp_sweep_deletes_only_while_fenced_in() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = LocalFolder::new(tmp.path().to_path_buf(), StorageKind::Local);
        let dir = tmp.path().join("main");
        fs::create_dir(&dir).unwrap();
        let temp = dir.join(names::temp_name());
        fs::write(&temp, b"x").unwrap();
        let t0 = Instant::now();
        let mut sweep = TempSweep::default();
        let dirs = [FolderKey::parse("main").unwrap()];
        sweep.sweep(&folder, &dirs, t0, &|| false);
        sweep.sweep(&folder, &dirs, t0 + TEMP_MAX_AGE, &|| false);
        assert!(temp.exists(), "no lease, no delete");
        sweep.sweep(&folder, &dirs, t0 + TEMP_MAX_AGE, &|| true);
        assert!(!temp.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_temp_sweep_never_deletes_through_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let temp = outside.join(names::temp_name());
        fs::write(&temp, b"x").unwrap();
        let segs = tmp.path().join("project/.finisher/segments");
        fs::create_dir_all(&segs).unwrap();
        std::os::unix::fs::symlink(&outside, segs.join("main")).unwrap();
        let folder = LocalFolder::new(tmp.path().join("project"), StorageKind::Local);
        let t0 = Instant::now();
        let mut sweep = TempSweep::default();
        let dirs = [FolderKey::segments("main").unwrap()];
        sweep.sweep(&folder, &dirs, t0, &|| true);
        sweep.sweep(&folder, &dirs, t0 + TEMP_MAX_AGE, &|| true);
        assert!(temp.exists(), "deleted beyond the link");
    }

    #[test]
    fn delay_is_2s_then_5s_or_30s_on_sync_above_30_segments_in_10_minutes() {
        use crate::conflict_names::Provider;
        let local = StorageKind::Local;
        let net = StorageKind::Network;
        let sync = StorageKind::Sync(Provider::Dropbox);
        let t0 = Instant::now();
        let mut p = ExportPolicy::default();
        for k in [local, net, sync] {
            assert_eq!(p.delay(t0, k), DELAY);
        }
        for i in 0..30 {
            p.wrote(t0 + Duration::from_secs(i));
        }
        assert_eq!(p.delay(t0 + Duration::from_secs(30), net), DELAY);
        p.wrote(t0 + Duration::from_secs(30));
        let t = t0 + Duration::from_secs(31);
        assert_eq!(p.delay(t, local), Duration::from_secs(5));
        assert_eq!(p.delay(t, net), Duration::from_secs(5));
        assert_eq!(p.delay(t, sync), Duration::from_secs(30));
        // The oldest leaves the window 10 minutes after it was written.
        assert_eq!(p.delay(t0 + CHURN_WINDOW, net), CHURN_DELAY);
        assert_eq!(p.delay(t0 + CHURN_WINDOW, sync), SYNC_CHURN_DELAY);
        let after = t0 + CHURN_WINDOW + Duration::from_secs(1);
        assert_eq!(p.delay(after, net), DELAY);
        assert_eq!(p.delay(after, sync), DELAY);
        p.wrote(t0 + CHURN_WINDOW + Duration::from_secs(100));
        assert!(p.recent.len() < 31, "old entries are pruned");
    }
}
