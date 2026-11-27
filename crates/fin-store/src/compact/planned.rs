//! What a compaction run started against (module docs of `compact`, "Locking"): the store's
//! `io_gen` and the fences of the leases then in force, which its folder I/O runs under: a
//! branch's segments and snapshots under that branch's lease (spec 4 §4.9.5: a pack's epoch is
//! its branch's), the project's own files (manifests, claim sets) under `main`'s. A branch the
//! ordering rule blocks (not caught up since its acquisition, U2 stage 3 Task 7) is not among
//! the run's: nothing of it is written or deleted until a pass lifted its block.

use std::collections::BTreeMap;

use super::{Fence, fence_at};
use crate::export;
use crate::folder::FolderKey;
use crate::{MAIN, Store};

const SHARED: &str = "this server's id is shared with a live twin (SERVER_ID_SHARED)";

/// Taken with the store when a run starts; checked again by every step with the store.
pub(super) struct Planned {
    io_gen: u64,
    /// `main`'s: the project's own files.
    fence: export::Fence,
    /// Every branch held and not blocked by the ordering rule when the run started.
    branches: BTreeMap<String, export::Fence>,
    twin: crate::devices::TwinMark,
    #[cfg(any(test, feature = "test-hooks"))]
    hooks: crate::tick::hooks::TickHooks,
}

impl Planned {
    pub(super) fn new(store: &Store) -> Planned {
        Planned {
            io_gen: store.phase.io_gen,
            fence: store.export.leases.fence(MAIN),
            branches: store
                .export
                .leases
                .held()
                .into_iter()
                .filter(|b| !store.ctl.gated(b))
                .map(|b| {
                    let f = store.export.leases.fence(&b);
                    (b, f)
                })
                .collect(),
            twin: store.twin_mark(),
            #[cfg(any(test, feature = "test-hooks"))]
            hooks: store.phase.hooks.clone(),
        }
    }

    /// Whether nothing changed what the run's reads are checked against since it started:
    /// the same `io_gen` (no applied import, marked export, other compaction, rebuild,
    /// recovery or lease change) and the same lease in force.
    pub(super) fn fresh(&self, store: &Store) -> bool {
        self.io_gen == store.phase.io_gen
            && self.fence.is_current(&store.export.leases)
            && self
                .branches
                .values()
                .all(|f| f.is_current(&store.export.leases))
    }

    /// The full lease check before a folder write or delete (folder I/O, without the store),
    /// at `min_epoch` ([`fence_at`]), and no twin marked since the run began (#523).
    pub(super) fn check(&self, min_epoch: u64) -> Fence {
        if self.twin.marked() {
            return Fence::Lost(SHARED.into());
        }
        fence_at(self.fence.check(), min_epoch)
    }

    /// [`Planned::check`] of `branch`'s lease (its segments, packs and snapshots).
    pub(super) fn check_in(&self, branch: &str, min_epoch: u64) -> Fence {
        if self.twin.marked() {
            return Fence::Lost(SHARED.into());
        }
        match self.branches.get(branch) {
            Some(f) => fence_at(f.check(), min_epoch),
            None => Fence::Lost(format!("the lease of branch {branch} is not held")),
        }
    }

    /// With the store, right before a delete: the lease is still the one the run started
    /// with and in force at `min_epoch` (in memory; the full check ran just before).
    pub(super) fn held(&self, store: &Store, min_epoch: u64) -> Fence {
        self.held_by(store, &self.fence, min_epoch)
    }

    /// [`Planned::held`] for a delete in `dir`: a branch's segments or snapshots by that
    /// branch's lease, anything else by `main`'s.
    pub(super) fn held_at(&self, store: &Store, dir: &FolderKey, min_epoch: u64) -> Fence {
        let Some(branch) = branch_of(dir) else {
            return self.held(store, min_epoch);
        };
        match self.branches.get(branch) {
            Some(f) => self.held_by(store, f, min_epoch),
            None => Fence::Lost(format!("the lease of branch {branch} is not held")),
        }
    }

    fn held_by(&self, store: &Store, fence: &export::Fence, min_epoch: u64) -> Fence {
        if !fence.is_current(&store.export.leases) {
            return Fence::Lost("the lease in force changed".into());
        }
        // A twin found since the run began (spec 4 §4.9.1) deletes nothing more.
        if crate::devices::shared_here(&store.conn, &store.device()) {
            return Fence::Lost(SHARED.into());
        }
        fence_at(store.export.leases.quick_check(fence.branch()), min_epoch)
    }

    /// Test hook: a held or panicking test tick stops here (`crate::TickPoint`).
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fn at(&self, point: Point) {
        self.hooks.at(point);
    }

    #[cfg(not(any(test, feature = "test-hooks")))]
    pub(super) fn at(&self, _point: Point) {}
}

/// The branch of a `segments/<b>` or `snapshots/<b>` directory.
fn branch_of(dir: &FolderKey) -> Option<&str> {
    let mut parts = dir.segments_iter().skip_while(|p| *p == ".finisher");
    match (parts.next(), parts.next(), parts.next()) {
        (Some("segments" | "snapshots"), Some(b), None) => Some(b),
        _ => None,
    }
}

#[cfg(any(test, feature = "test-hooks"))]
pub(super) use crate::TickPoint as Point;

/// The test points outside test builds (never armed).
#[cfg(not(any(test, feature = "test-hooks")))]
#[derive(Clone, Copy)]
#[expect(
    clippy::enum_variant_names,
    reason = "the names of `TickPoint`'s variants"
)]
pub(super) enum Point {
    CompactList,
    CompactRead,
    CompactWrite,
    CompactSnapshotWrite,
    CompactDelete,
}
