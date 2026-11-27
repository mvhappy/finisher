//! The per-branch lease (spec 4 §4.9.3; U2 stage 3 Task 2): [`BranchContender`], a server that
//! wants one branch's lease, and [`BranchLease`], what it holds.
//!
//! §3.5's mechanism carries over per branch (the module docs of [`super`] for its rules): claims
//! and epochs, staleness over two counting rounds ≥ 5 s apart with the
//! evidence unchanged for 25 s, release, takeover, storage-kind parameters. What differs:
//!
//! - **Files.** `leases/<branch>.json` (record v4, [`super::record::BranchRecord`]),
//!   `leases/<branch>.claim-<epoch:08>`, and the beat of the server a record names,
//!   `leases/<hash>.beat` ([`super::beat`]). Claims of different branches never compete.
//! - **Ids.** Every id written or compared is the device hash in the project
//!   ([`super::names::own_id`]); the probe file too (`lease.probe-<hash>`).
//! - **Liveness comes from the beat** of the server the record names (§4.9.3 "Liveness"):
//!   - its beat names the record's `run` → judged by the beat's `probeServerMs` (a beat that
//!     moves is fresh evidence every time, so a live holder is never stale);
//!   - its beat names another run → that server restarted: held until this contender has seen
//!     the same record and the same new run for self-fence + beat (25 s), then stale
//!     ([`super::evidence::judge_dead_run`]), so the restarted server has the first
//!     chance (its own shortcut is Task 3's);
//!   - no beat → judged by the record's `stampServerMs`, like a claim beside a missing record;
//!   - bytes that are not one valid beat of that server (torn by a crash mid-rewrite, damaged,
//!     or another server's) → judged by the record's `stampServerMs` like no beat, but only
//!     while the same bytes stay unchanged (a beat being rewritten changes them and starts the
//!     evidence over), so a dead holder's torn beat never blocks the branch for good;
//!   - a read that fails → this round does not count.
//! - A record whose `serverId` (or `holder`) is not a device hash is damaged
//!   ([`super::record::decode_branch`]): taken by a confirmed takeover, as any damaged record.
//! - **Released** records are free on local and network storage. On a sync folder only their
//!   releaser (the same device hash, any run) re-takes one without confirmation.
//! - **`base`** is the highest of the branch's record, its claims, its segments' epochs
//!   (`floor`: `segments/<branch>/` only) and the last epoch this process held for the branch.
//!
//! - **The beat** (Task 3): a held lease is an entry in this server's table for the project
//!   ([`super::scheduler`]), whose one thread beats for all of them; every attempt joins the
//!   table first, taking `beat.lock` when the contender has one ([`BranchContender::with_beat_lock`]).
//!   Another process of this server data holding it → held (follow), nothing written.
//! - **The restart shortcut per branch** (§4.9.3, Task 3): our own record (device hash) under
//!   another `run`, not released, while this process holds `beat.lock` on local server data for
//!   the id the renewal left ([`super::BeatLock::after_renewal`]) → that run's process is gone:
//!   re-taken at once, at a fresh epoch through a claim. Without the shortcut it is judged like
//!   anyone's record (by its beat).
//!
//! The held lease's fence is its table's shared fence pass (Task 4); its idle release and the
//! release retry are the table's step 5 (Task 5, [`super::scheduler`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use fin_core::CoreError;

mod held;
mod observe;
mod ours;
mod parts;
mod restart;
mod take;

pub use held::BranchLease;
pub use restart::{NoFloor, RestartFloor};
pub(crate) use restart::{Restart, restart};

use super::activity::Activity;
use super::clock::{ProbeSample, ServerClock};
use super::evidence::Evidence;
use super::names;
use super::record::BranchRecord;
use super::refusal::refused;
use super::scheduler::{self, Handle};
use super::{BeatLock, LeaseLost, LeaseState, Params};

/// This process's run: a lowercase ULID minted once per process (spec 4 §4.9.3 "The record").
pub fn process_run() -> &'static str {
    static RUN: OnceLock<String> = OnceLock::new();
    RUN.get_or_init(|| ulid::Ulid::new().to_string().to_ascii_lowercase())
}

/// A server that wants one branch's lease. Keep one across attempts: staleness needs
/// observations over time.
pub struct BranchContender {
    /// `.finisher/`.
    dot: PathBuf,
    /// `.finisher/leases/`.
    dir: PathBuf,
    branch: String,
    /// This server's raw id (only to validate it; never written).
    server_id: String,
    /// This server's device hash in the project: every id this contender writes or compares.
    own: String,
    run: String,
    params: Params,
    clock: ServerClock,
    evidence: Option<Evidence>,
    /// The last probe that counted; used to age rival claims.
    counted: Option<ProbeSample>,
    /// `beat.lock`, taken by every attempt when set.
    beat_lock: Option<BeatLock>,
    /// The restart shortcut applies to this attempt (module docs).
    shortcut: bool,
    /// Where the table joined is kept for the owner's life (the authority's: `beat.lock` is
    /// held for as long as the project is open).
    keep: Option<Keep>,
    /// The branch's activity, handed to the lease taken ([`BranchContender::with_activity`]).
    activity: Activity,
    /// This attempt found our own newest claim beside a missing record that no lease of this
    /// server holds: its epoch, and whether this process held it (module docs).
    own_lost: Option<(u64, bool)>,
    /// The device every lease it takes is held for as a relay ([`BranchContender::relaying`]).
    relay_for: Option<String>,
    #[cfg(any(test, feature = "test-hooks"))]
    after_write: Option<AfterWrite>,
}

/// Test hook run after the record is written ([`BranchContender::after_write_for_test`]).
#[cfg(any(test, feature = "test-hooks"))]
type AfterWrite = Box<dyn FnOnce(&Path) + Send + Sync>;

/// An owner's slot for its table ([`BranchContender::keeping_table`]).
pub(crate) type Keep = Arc<std::sync::Mutex<Option<Arc<Handle>>>>;

/// What [`BranchContender::take`] expects to replace.
#[derive(Debug, Clone)]
enum Expected {
    Missing,
    /// An empty `leases/<branch>.json` (a publish without hard links cut short).
    Placeholder,
    Record(BranchRecord),
    Corrupt(Vec<u8>),
}

enum Verdict {
    Free,
    Leftover(BranchRecord),
    /// Released on a clean close; `free`: taken without confirmation (not on a sync folder,
    /// unless we released it).
    Released {
        record: BranchRecord,
        free: bool,
    },
    Stale {
        holder: String,
        epoch: u64,
        expected: Expected,
    },
    Held {
        holder: String,
        epoch: u64,
        age: Option<i64>,
        /// What a confirmed takeover would replace (`None`: never, e.g. our own live lease).
        expected: Option<Expected>,
        why: &'static str,
    },
}

impl std::fmt::Debug for BranchContender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BranchContender")
            .field("dir", &self.dir)
            .field("branch", &self.branch)
            .field("own", &self.own)
            .field("evidence", &self.evidence)
            .finish_non_exhaustive()
    }
}

impl BranchContender {
    /// A contender for `branch` in the project folder whose `.finisher/` is `dot`, for the
    /// server `server_id` of project `project_id`, running as [`process_run`].
    pub fn new(
        dot: &Path,
        project_id: &str,
        branch: &str,
        server_id: &str,
        params: Params,
    ) -> BranchContender {
        let own = names::own_id(project_id, server_id);
        BranchContender {
            dot: dot.to_path_buf(),
            dir: dot.join(names::LEASES_DIR),
            branch: branch.to_string(),
            server_id: server_id.to_string(),
            clock: ServerClock::new(dot, &own, params.clock.clone()),
            own,
            run: process_run().to_string(),
            params,
            evidence: None,
            counted: None,
            beat_lock: None,
            shortcut: false,
            keep: None,
            activity: Activity::new(),
            own_lost: None,
            relay_for: None,
            #[cfg(any(test, feature = "test-hooks"))]
            after_write: None,
        }
    }

    /// Test hook: `f(leases)` runs once, right after the next acquisition writes its record
    /// and before it reads it back (another writer, or a torn write).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn after_write_for_test(&mut self, f: impl FnOnce(&Path) + Send + Sync + 'static) {
        self.after_write = Some(Box::new(f));
    }

    /// The same, keeping the table it joins in `slot`.
    pub(crate) fn keeping_table(mut self, slot: Keep) -> BranchContender {
        self.keep = Some(slot);
        self
    }

    /// The same, taking `lock` (`beat.lock`) before every attempt, which also gives the restart
    /// shortcut where the lock allows it (module docs).
    pub fn with_beat_lock(mut self, lock: BeatLock) -> BranchContender {
        self.beat_lock = Some(lock);
        self
    }

    /// The same, as the process run `run` (a test standing in for another process, or a
    /// harness): a server-id-shaped ULID.
    pub fn with_run(mut self, run: &str) -> BranchContender {
        self.run = run.to_string();
        self
    }

    /// The same, handing every lease it takes the branch's `activity` at its acquisition (spec 4
    /// §4.9.3 "Idle release"; without it a fresh one, idle from the acquisition).
    pub fn with_activity(mut self, activity: &Activity) -> BranchContender {
        self.activity = activity.clone();
        self
    }

    /// The same, writing `relay_for` as the record's `relayFor` in every lease it takes (spec 4
    /// §4.9.4; `None`: no relay): a device hash (the authority checks it,
    /// [`super::authority::Holder::relaying`]).
    pub(crate) fn relaying(mut self, relay_for: Option<&str>) -> BranchContender {
        self.relay_for = relay_for.map(str::to_string);
        self
    }

    /// One attempt: takes a free branch, our own stopped lease of it, a released one (on a
    /// sync folder only our own) or, outside sync folders, a confirmed-stale one. Otherwise
    /// why not: `HeldElsewhere`, `Stale` (sync folders: ask the user) or `Lost` (the folder
    /// cannot be reached). The epoch is above the branch's segments under
    /// `segments/<branch>/` ([`BranchContender::try_acquire_with`] asks the caller instead).
    pub fn try_acquire(&mut self) -> Result<BranchLease, LeaseState> {
        let (dot, branch) = (self.dot.clone(), self.branch.clone());
        self.try_acquire_with(&mut || segment_floor(&dot, &branch))
    }

    /// [`BranchContender::try_acquire`], asking `floor` for the branch data's highest epoch
    /// right before the claim (an error claims nothing: `Lost`).
    pub fn try_acquire_with(
        &mut self,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<BranchLease, LeaseState> {
        let sched = self.join().map_err(|reason| LeaseState::HeldElsewhere {
            holder: reason,
            epoch: 0,
            age_server_ms: None,
        })?;
        match self
            .observe(true)
            .map_err(|reason| LeaseState::lost(super::LostKind::Unavailable, reason))?
        {
            Verdict::Free => self.take(Expected::Missing, floor, &sched),
            Verdict::Leftover(r) => self.take(Expected::Record(r), floor, &sched),
            Verdict::Released { record, free: true } => {
                self.take(Expected::Record(record), floor, &sched)
            }
            Verdict::Released { record, .. } => Err(LeaseState::Stale {
                holder: released_by(&record),
                epoch: record.epoch,
            }),
            Verdict::Stale { expected, .. } if self.params.auto_takeover => {
                self.take(expected, floor, &sched)
            }
            Verdict::Stale { holder, epoch, .. } => Err(LeaseState::Stale { holder, epoch }),
            Verdict::Held { .. } if let Some((epoch, here)) = self.own_lost.take() => {
                Err(LeaseState::lost(
                    super::LostKind::Unavailable,
                    own_lost(epoch, here, &self.params),
                ))
            }
            Verdict::Held {
                holder, epoch, age, ..
            } => Err(LeaseState::HeldElsewhere {
                holder,
                epoch,
                age_server_ms: age,
            }),
        }
    }

    /// `fin project takeover --branch <b> [--confirm]` (spec §3.5 "Takeover"): with `confirm` on
    /// a sync folder it takes the branch whatever its state; with `confirm` anywhere it replaces
    /// a damaged record.
    pub fn takeover(&mut self, confirm: bool) -> Result<BranchLease, CoreError> {
        let (dot, branch) = (self.dot.clone(), self.branch.clone());
        self.takeover_with(confirm, &mut || segment_floor(&dot, &branch))
    }

    /// [`BranchContender::takeover`], asking `floor` for the branch data's highest epoch.
    pub fn takeover_with(
        &mut self,
        confirm: bool,
        floor: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<BranchLease, CoreError> {
        let auto = self.params.auto_takeover;
        let sched = self
            .join()
            .map_err(|reason| refused("HELD", &reason, None))?;
        let verdict = self
            .observe(false)
            .map_err(|r| refused("UNAVAILABLE", &r, None))?;
        let taken = match verdict {
            Verdict::Free => self.take(Expected::Missing, floor, &sched),
            Verdict::Leftover(r) => self.take(Expected::Record(r), floor, &sched),
            Verdict::Released { record, free } if free || confirm => {
                self.take(Expected::Record(record), floor, &sched)
            }
            Verdict::Released { record, .. } => {
                return Err(refused(
                    "CONFIRM_REQUIRED",
                    "the holder released the branch's lease on a clean close, but on a sync folder it may re-take it offline; taking it needs confirmation",
                    Some((&released_by(&record), record.epoch, None)),
                ));
            }
            Verdict::Stale { expected, .. } if auto || confirm => {
                self.take(expected, floor, &sched)
            }
            Verdict::Stale { holder, epoch, .. } => {
                return Err(refused(
                    "CONFIRM_REQUIRED",
                    "the holder looks stopped, but on a sync folder only a confirmed takeover replaces it",
                    Some((&holder, epoch, None)),
                ));
            }
            Verdict::Held {
                holder,
                epoch,
                age,
                expected,
                why,
            } => match expected {
                Some(e) if confirm && (!auto || matches!(e, Expected::Corrupt(_))) => {
                    self.take(e, floor, &sched)
                }
                Some(_) if !auto => {
                    return Err(refused(
                        "CONFIRM_REQUIRED",
                        "another server holds the branch's lease; on a sync folder taking it over needs confirmation",
                        Some((&holder, epoch, age)),
                    ));
                }
                _ => {
                    return Err(refused(
                        why,
                        "another server holds the branch's lease",
                        Some((&holder, epoch, age)),
                    ));
                }
            },
        };
        taken.map_err(|s| match s {
            LeaseState::Lost { reason, .. } => refused("UNAVAILABLE", &reason, None),
            LeaseState::HeldElsewhere {
                holder,
                epoch,
                age_server_ms,
            } => refused(
                "CONTENDED",
                "another server acquired or is acquiring the branch's lease",
                Some((&holder, epoch, age_server_ms)),
            ),
            other => refused("CONTENDED", &format!("{other:?}"), None),
        })
    }

    /// This server's table for the project ([`super::scheduler`]), taking `beat.lock` when set;
    /// `Err` (why) while another process of this server data beats the project.
    fn join(&mut self) -> Result<Arc<Handle>, String> {
        let who = scheduler::Who {
            dot: &self.dot,
            server_id: &self.server_id,
            own: &self.own,
            run: &self.run,
            params: &self.params,
        };
        let h = scheduler::join(&who, self.beat_lock.as_ref()).map_err(|_| {
            "another process of this server data beats this project (its beat.lock is held)"
                .to_string()
        })?;
        self.shortcut = h.shortcut();
        if let Some(k) = &self.keep {
            *super::clock::lock(k) = Some(h.clone());
        }
        Ok(h)
    }

    fn record_path(&self) -> PathBuf {
        self.dir.join(names::branch_record(&self.branch))
    }

    fn claims(&self) -> names::Claims<'_> {
        names::Claims::Branch(&self.branch)
    }
}

/// The floor of a contender asked without one: the highest epoch under `segments/<branch>/`;
/// a listing that fails refuses the claim (plan Task 7's rule: a cut-short listing refuses).
fn segment_floor(dot: &Path, branch: &str) -> Result<u64, LeaseLost> {
    super::claim::highest_branch_segment_epoch(dot, branch).map_err(|e| {
        LeaseLost::unsure(format!(
            "cannot list segments/{branch} in full: {e}; fix the folder's permissions or mount"
        ))
    })
}

/// Why our own newest claim at `epoch`, beside a missing record, is lost to this server
/// (`here`: this process held it; else an earlier run's, no process of this server data holding
/// a lease). Others see the branch as held.
fn own_lost(epoch: u64, here: bool, p: &Params) -> String {
    let what = if here {
        format!("this server's lease at epoch {epoch} was lost (its record was deleted)")
    } else {
        format!(
            "the branch's record is missing beside this server's claim at epoch {epoch} from an earlier run (no process of this server data holds a lease)"
        )
    };
    if p.auto_takeover {
        let stale = p.stale_after.as_secs();
        format!("{what}; it is re-acquired once that claim is stale (~{stale} s)")
    } else {
        format!("{what}; on a sync folder `fin project takeover --confirm` re-takes it")
    }
}

/// The holder of a released record, as status and refusals name it.
fn released_by(r: &BranchRecord) -> String {
    format!("{} (released on a clean close)", r.holder)
}
