//! What compaction remembers between runs: the manifests seen and their grace periods, and
//! the orphan packs and since when (in memory: a grace period is never carried over a
//! restart or a lost lease), and the abandoned ones (in the database's `meta`, `compactionAbandoned`: an abandoned manifest is
//! never acted on again, across restarts, until `fin project compact` checks it again or
//! `super::cleanup` removes it).

use std::collections::{BTreeMap, HashMap, HashSet};
#[cfg(any(test, feature = "test-hooks"))]
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::Serialize;

#[cfg(any(test, feature = "test-hooks"))]
use super::CompactFail;
use super::grace;
use super::manifest::{self, Manifest};
use super::planned::Planned;
use crate::folder::{FolderKey, SegmentStore, What};
use crate::names::ManifestName;
use crate::{Store, StoreError, db};

const ABANDONED_KEY: &str = "compactionAbandoned";

/// What one compaction run did (serialised camelCase; `waiting` and `abandoned` as
/// `[name, why]` pairs).
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompactReport {
    /// Why nothing ran (not holding the lease, read-only); `skipReason` on the wire (#571:
    /// `skipped` is a list everywhere else).
    #[serde(rename = "skipReason")]
    pub skipped: Option<String>,
    /// Manifests written (phase 1).
    pub manifests: Vec<String>,
    pub packs_written: u32,
    /// Segments the new manifests replace.
    pub replaced: u32,
    /// Manifests finished (phase 2).
    pub finished: Vec<String>,
    /// Segment files deleted, a count (`deletedTotal` on the wire, #571).
    #[serde(rename = "deletedTotal")]
    pub deleted: u32,
    /// `(manifest or branch, why)`: steps that wait and are retried.
    pub waiting: Vec<(String, String)>,
    /// `(manifest, why)`: abandoned this run.
    pub abandoned: Vec<(String, String)>,
}

/// One manifest as status shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PendingCompaction {
    pub manifest: String,
    pub branch: Option<String>,
    pub writer_id: Option<String>,
    /// `arriving` (its packs or snapshot are not all here yet), `grace`, `waiting`,
    /// `abandoned` or `unreadable`.
    pub state: String,
    pub reason: Option<String>,
    /// Unix ms (this machine's clock, informational) when the grace period ends, once it runs.
    pub grace_ends_ms: Option<i64>,
}

/// Compaction in `fin project status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompactionStatus {
    /// Manifests seen while holding the lease.
    pub pending: Vec<PendingCompaction>,
    /// Unix ms of the last run that wrote or deleted something.
    pub last_run_ms: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum State {
    Grace,
    Waiting(String),
    Abandoned(String),
    Unreadable(String),
}

pub(super) struct Seen {
    pub(super) manifest: Option<Manifest>,
    /// When its packs and snapshot were first all seen present (the grace period runs from
    /// then); `None` until they are.
    pub(super) observed: Option<Instant>,
    pub(super) grace_ends_ms: Option<i64>,
    pub(super) state: State,
    pub(super) retry_at: Option<Instant>,
    /// When this server, holding the lease, first saw it abandoned (`super::cleanup`: the
    /// manifest is removed one grace period later if it still does not check out).
    pub(super) abandoned_at: Option<Instant>,
    /// When this server, holding the lease, first listed it.
    pub(super) listed_at: Instant,
    /// Its branch's listing as the last run read it, once its grace is over (`super::park`).
    pub(super) listing: Option<super::park::Listing>,
    /// Its phase 2 waits for something to change (`super::park`).
    pub(super) parked: Option<super::park::Park>,
}

/// Why a manifest whose packs have not all arrived a grace period after it was listed is
/// abandoned, when every segment it replaces is here: its packs were deleted as orphans
/// before it arrived (or never come), so it can never finish and must not block phase 1.
pub(super) const PACKS_NEVER_ARRIVED: &str =
    "its packs never arrived, and every segment it replaces is still here";

impl Seen {
    /// A manifest this server just wrote, its packs and snapshot in place.
    pub(super) fn written(m: Manifest, now: Instant, ends_ms: i64) -> Seen {
        Seen {
            manifest: Some(m),
            observed: Some(now),
            grace_ends_ms: Some(ends_ms),
            state: State::Grace,
            retry_at: None,
            abandoned_at: None,
            listed_at: now,
            listing: None,
            parked: None,
        }
    }

    /// Whether it keeps phase 1 off `branch`: readable for that branch and not abandoned, or
    /// unreadable (its branch is unknown).
    pub(super) fn blocks(&self, branch: &str) -> bool {
        match (&self.manifest, &self.state) {
            (_, State::Abandoned(_)) => false,
            (None, _) => true,
            (Some(m), _) => m.branch == branch,
        }
    }
}

/// Compaction state held by the `Store`.
#[derive(Default)]
pub(crate) struct CompactState {
    pub(super) seen: BTreeMap<ManifestName, Seen>,
    /// Packs no manifest names whose replaced segments are all present, by hash, and since
    /// when (`super::cleanup`; in memory, forgotten with the lease like a grace period).
    pub(super) orphans: HashMap<String, super::cleanup::Orphan>,
    /// Phase 1 of a branch that had to wait is retried after this.
    pub(super) retry_plan: HashMap<String, Instant>,
    pub(super) last_run_ms: Option<i64>,
    pub(super) last_error: Option<String>,
    /// The newest claim set and since when it has been seen (`super::claim_sets`).
    pub(super) claim_set: Option<(String, Instant)>,
    /// The seed supersede checks (`super::supersede`, #577).
    pub(super) supersede: super::supersede::Supersede,
    /// Claim sets that do not decode, by name, and since when (`super::claim_sets`, #522).
    pub(super) corrupt_sets: BTreeMap<String, Instant>,
    /// The leases compaction runs took and still hold, each with its activity's uses when
    /// taken (`super::taken`: let go when a run ends or cannot run, unless used since; kept
    /// only across a run refused while catching up).
    pub(super) taken: BTreeMap<String, u64>,
    /// Test hook: a grace period replacing [`grace`].
    pub(crate) grace: Option<Duration>,
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fail_at: Option<CompactFail>,
    #[cfg(any(test, feature = "test-hooks"))]
    #[allow(clippy::type_complexity)]
    pub(super) on_delete: Option<Box<dyn FnMut(&Path) + Send>>,
}

/// The abandoned manifests recorded in the database: name → why.
pub(super) fn abandoned(store: &Store) -> Result<BTreeMap<String, String>, StoreError> {
    Ok(db::meta(&store.conn, ABANDONED_KEY)?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

pub(super) fn set_abandoned(
    store: &Store,
    all: &BTreeMap<String, String>,
) -> Result<(), StoreError> {
    db::set_meta(&store.conn, ABANDONED_KEY, &serde_json::to_string(all)?)
}

/// The grace period of `m` here: the longer of this folder's and the writer's.
pub(super) fn grace_of(store: &Store, m: Option<&Manifest>) -> Duration {
    store.compact.grace.unwrap_or_else(|| {
        let kind = store.storage_kind();
        grace(kind).max(grace(m.map_or(kind, Manifest::writer_kind)))
    })
}

/// The regular, downloaded files directly in `dir`.
pub(super) fn present_files(folder: &dyn SegmentStore, dir: &FolderKey) -> HashSet<String> {
    // Nothing is present through a link (`crate::reserved`).
    if folder.validate(std::slice::from_ref(dir)).is_err() {
        return HashSet::new();
    }
    let Ok(listed) = folder.list(dir) else {
        return HashSet::new();
    };
    listed
        .entries
        .into_iter()
        .filter(|e| {
            e.meta
                .as_ref()
                .is_ok_and(|m| m.what == What::File && !m.placeholder)
        })
        .filter_map(|e| Some(e.key?.name()?.to_owned()))
        .collect()
}

/// `present_files` of `branch`'s `segments/` and `snapshots/` directories.
fn present_in(folder: &dyn SegmentStore, branch: &str) -> (HashSet<String>, HashSet<String>) {
    let present = |dir: Result<FolderKey, _>| {
        dir.map_or_else(|_| HashSet::new(), |d| present_files(folder, &d))
    };
    (
        present(FolderKey::segments(branch)),
        present(FolderKey::snapshots(branch)),
    )
}

/// What noting the manifests needs from the store ([`ObservePlan::new`]); the folder reads
/// ([`ObservePlan::read`]) run without it, and [`observe`] applies them with it.
pub(super) struct ObservePlan {
    folder: Arc<dyn SegmentStore>,
    /// The manifests read already, each with the branch to list (`None`: nothing to look
    /// for): one whose packs and snapshot are still to be seen present, or whose phase 2 is
    /// due or waits (its listing, `super::park`).
    known: HashMap<ManifestName, Option<String>>,
}

/// What [`ObservePlan::read`] found in the folder.
pub(super) struct ObserveRead {
    /// `compaction/`'s manifests, or why it cannot be listed.
    names: Result<Vec<ManifestName>, String>,
    /// The manifests not read before.
    manifests: HashMap<ManifestName, manifest::Read>,
    /// `(segments, snapshots)` present in the branches to look in.
    present: HashMap<String, (HashSet<String>, HashSet<String>)>,
}

/// What [`observe`] did.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Observed {
    Listed,
    /// `compaction/` cannot be listed (`last_error` says why).
    Unlisted,
    /// Something changed what the reads are checked against: nothing noted.
    Overtaken,
}

impl ObservePlan {
    pub(super) fn new(store: &Store) -> ObservePlan {
        let now = store.ctl.now();
        let known = store
            .compact
            .seen
            .iter()
            .filter_map(|(n, s)| {
                let m = s.manifest.as_ref()?;
                let look = match (&s.state, s.observed) {
                    (State::Abandoned(_) | State::Unreadable(_), _) => false,
                    (_, None) | (State::Waiting(_), _) => true,
                    (State::Grace, Some(t)) => {
                        now.saturating_duration_since(t) >= grace_of(store, Some(m))
                    }
                };
                Some((n.clone(), look.then(|| m.branch.clone())))
            })
            .collect();
        ObservePlan {
            folder: store.folder.clone(),
            known,
        }
    }

    /// Lists `compaction/`, reads the manifests not read before and lists the directories
    /// of those whose packs and snapshot are still to be seen (folder I/O, without the store).
    pub(super) fn read(self) -> ObserveRead {
        let folder = self.folder.as_ref();
        let dir = FolderKey::compaction();
        let names = match manifest::list(folder) {
            Ok(n) => n,
            Err(e) => {
                return ObserveRead {
                    names: Err(format!(
                        "cannot list {}: {e}",
                        folder.describe(&dir).display()
                    )),
                    manifests: HashMap::new(),
                    present: HashMap::new(),
                };
            }
        };
        let mut manifests = HashMap::new();
        let mut branches = HashSet::new();
        for name in &names {
            match self.known.get(name) {
                Some(look) => branches.extend(look.clone()),
                None => {
                    let r = match dir.child(&name.to_string()) {
                        Ok(key) => manifest::read(folder, &key),
                        Err(e) => manifest::Read::Unreadable(e.to_string()),
                    };
                    // Never a directory outside `segments/` (an invalid branch is abandoned).
                    if let manifest::Read::Ok(m) = &r
                        && crate::scan::valid_branch(&m.branch)
                    {
                        branches.insert(m.branch.clone());
                    }
                    manifests.insert(name.clone(), r);
                }
            }
        }
        let present = branches
            .into_iter()
            .map(|b| {
                let present = present_in(folder, &b);
                (b, present)
            })
            .collect();
        ObserveRead {
            names: Ok(names),
            manifests,
            present,
        }
    }
}

/// Notes every manifest `read` listed and forgets the rest (with the store, unless
/// `planned` was overtaken). A manifest's grace period starts at the first run that finds all
/// its packs and its snapshot present (on a sync folder the manifest may arrive first); one
/// that names something no compaction may act on is abandoned at once; the database's
/// abandoned list is pruned to the manifests still there. A manifest the read did not read
/// (it was known when the run started) is noted by the next run.
pub(super) fn observe(
    store: &mut Store,
    planned: &Planned,
    mut read: ObserveRead,
    now: Instant,
    now_ms: i64,
) -> Result<Observed, StoreError> {
    if !planned.fresh(store) {
        return Ok(Observed::Overtaken);
    }
    let names = match read.names {
        Ok(n) => n,
        Err(why) => {
            store.compact.last_error = Some(why);
            return Ok(Observed::Unlisted);
        }
    };
    let mut gone = abandoned(store)?;
    let before = gone.len();
    gone.retain(|n, _| names.iter().any(|m| m.to_string() == *n));
    if gone.len() != before {
        set_abandoned(store, &gone)?;
    }
    store.compact.seen.retain(|n, _| names.contains(n));
    for name in &names {
        let label = name.to_string();
        if store
            .compact
            .seen
            .get(name)
            .is_none_or(|s| s.manifest.is_none())
        {
            let Some(r) = read.manifests.remove(name) else {
                continue;
            };
            let (manifest, state) = match r {
                manifest::Read::Ok(m) => {
                    let state = match (gone.get(&label), m.invalid(&store.project_id)) {
                        (Some(why), _) => State::Abandoned(why.clone()),
                        (None, Some(why)) => {
                            gone.insert(label.clone(), why.clone());
                            set_abandoned(store, &gone)?;
                            State::Abandoned(why)
                        }
                        (None, None) => State::Grace,
                    };
                    (Some(m), state)
                }
                manifest::Read::Gone => continue,
                manifest::Read::Unreadable(why) => (None, State::Unreadable(why)),
            };
            store.compact.seen.insert(
                name.clone(),
                Seen {
                    manifest,
                    observed: None,
                    grace_ends_ms: None,
                    abandoned_at: matches!(state, State::Abandoned(_)).then_some(now),
                    listed_at: now,
                    state,
                    retry_at: None,
                    listing: None,
                    parked: None,
                },
            );
        }
        let s = store.compact.seen.get_mut(name).expect("noted above");
        if let Some(m) = s.manifest.as_ref().filter(|_| s.observed.is_some())
            && let Some(present) = read.present.get(&m.branch)
        {
            s.listing = Some(super::park::listing(m, present));
        }
        let s = &store.compact.seen[name];
        let Some(m) = s.manifest.as_ref().filter(|_| s.observed.is_none()) else {
            continue;
        };
        if matches!(s.state, State::Abandoned(_)) {
            continue;
        }
        let Some((segs, snaps)) = read.present.get(&m.branch) else {
            continue;
        };
        let packs_here = m.packs.iter().all(|p| segs.contains(p));
        let complete = packs_here && m.snapshot.as_ref().is_none_or(|n| snaps.contains(n));
        let g = grace_of(store, Some(m));
        if complete {
            let s = store.compact.seen.get_mut(name).expect("inserted above");
            s.observed = Some(now);
            s.grace_ends_ms =
                Some(now_ms.saturating_add(i64::try_from(g.as_millis()).unwrap_or(i64::MAX)));
        } else if !packs_here
            // Packs here and the snapshot still syncing: it arrives (#283).
            && now.saturating_duration_since(s.listed_at) >= g
            && m.replaced.iter().all(|r| segs.contains(r))
        {
            let why = PACKS_NEVER_ARRIVED.to_string();
            gone.insert(label.clone(), why.clone());
            set_abandoned(store, &gone)?;
            let s = store.compact.seen.get_mut(name).expect("inserted above");
            s.state = State::Abandoned(why);
            s.abandoned_at = Some(now);
        }
    }
    Ok(Observed::Listed)
}

impl CompactState {
    pub(crate) fn status(&self) -> CompactionStatus {
        let pending = self
            .seen
            .iter()
            .map(|(n, s)| {
                let (state, reason) = match &s.state {
                    State::Grace if s.observed.is_none() => ("arriving", None),
                    State::Grace => ("grace", None),
                    State::Waiting(w) => ("waiting", Some(w.clone())),
                    State::Abandoned(w) => ("abandoned", Some(w.clone())),
                    State::Unreadable(w) => ("unreadable", Some(w.clone())),
                };
                PendingCompaction {
                    manifest: n.to_string(),
                    branch: s.manifest.as_ref().map(|m| m.branch.clone()),
                    writer_id: s.manifest.as_ref().map(|m| m.writer_id.clone()),
                    state: state.to_string(),
                    reason,
                    grace_ends_ms: s.grace_ends_ms,
                }
            })
            .collect();
        CompactionStatus {
            pending,
            last_run_ms: self.last_run_ms,
            last_error: self.last_error.clone(),
        }
    }
}

impl Store {
    /// Compacts now (`fin project compact`): phase 1 of every branch with at least two
    /// segments worth packing, whatever their number, and phase 2 of every manifest past its
    /// grace period (`force` never shortens it). Abandoned manifests are checked again. Only
    /// the lease holder compacts; otherwise the report says why nothing ran.
    pub fn compact(&mut self, force: bool) -> Result<CompactReport, StoreError> {
        self.acquire_for_compaction()?;
        super::run(self, crate::commit::now_ms(), force)
    }

    /// An asked-for run is a write: it takes `main`'s lease (the project's own files) and,
    /// where it can, the lease of each branch with segments in the folder, as a write takes its
    /// branch's (spec 4 §4.9.3), each lifted as a write's are (D2's inline pass). A branch held
    /// elsewhere is left out, and one not caught up waits (`crate::compact::planned`).
    fn acquire_for_compaction(&mut self) -> Result<(), StoreError> {
        let mut want: Vec<String> = self
            .import
            .segrefs()
            .map(|s| s.header().branch.clone())
            .filter(|b| !self.import.scopes.contains_key(b))
            .collect();
        want.push(crate::MAIN.to_string());
        self.acquire_lifting(&want, false)?;
        Ok(())
    }

    /// Compaction as status shows it.
    pub fn compaction_status(&self) -> CompactionStatus {
        self.compact.status()
    }

    /// Test hook: the next compaction stops at `point` with `TEST_FAULT`.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn fail_next_compaction_at(&mut self, point: CompactFail) {
        self.compact.fail_at = Some(point);
    }

    /// Test hook: the grace period between the phases, replacing the spec's.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn set_compaction_grace_for_test(&mut self, grace: Duration) {
        self.compact.grace = Some(grace);
    }

    /// Test hook: `f` runs after each replaced segment phase 2 deletes.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn on_compaction_delete_for_test(&mut self, f: Box<dyn FnMut(&Path) + Send>) {
        self.compact.on_delete = Some(f);
    }
}
