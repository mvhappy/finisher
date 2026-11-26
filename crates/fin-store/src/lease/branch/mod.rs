//! The per-branch lease (spec 4 §4.9.3; U2 stage 3 Task 2): [`BranchContender`], a server that
//! wants one branch's lease, and [`BranchLease`], what it holds.
//!
//! §3.5's mechanism carries over per branch (the module docs of [`super::acquire`] for the
//! project lease): claims and epochs, staleness over two counting rounds ≥ 5 s apart with the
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
//!     ([`super::acquire::evidence::judge_dead_run`]), so the restarted server has the first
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
//! Not yet here (later tasks of the plan): the beat itself and the scheduler (Task 3: until
//! then a [`BranchLease`] is not renewed and self-fences at its acquisition + 2×TTL), the
//! restart shortcut by `beat.lock` (Task 3: our own record under another run is judged like
//! anyone's), the shared fence pass (Task 4), idle release and the release retry (Task 5).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use fin_core::CoreError;

mod held;
mod observe;
mod take;

pub use held::BranchLease;

use super::acquire::evidence::Evidence;
use super::clock::{ProbeSample, ServerClock};
use super::names;
use super::record::BranchRecord;
use super::refusal::refused;
use super::{LeaseLost, LeaseState, Params};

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
}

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
        }
    }

    /// The same, as the process run `run` (a test standing in for another process, or a
    /// harness): a server-id-shaped ULID.
    pub fn with_run(mut self, run: &str) -> BranchContender {
        self.run = run.to_string();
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
        match self
            .observe(true)
            .map_err(|reason| LeaseState::Lost { reason })?
        {
            Verdict::Free => self.take(Expected::Missing, floor),
            Verdict::Leftover(r) => self.take(Expected::Record(r), floor),
            Verdict::Released { record, free: true } => self.take(Expected::Record(record), floor),
            Verdict::Released { record, .. } => Err(LeaseState::Stale {
                holder: released_by(&record),
                epoch: record.epoch,
            }),
            Verdict::Stale { expected, .. } if self.params.auto_takeover => {
                self.take(expected, floor)
            }
            Verdict::Stale { holder, epoch, .. } => Err(LeaseState::Stale { holder, epoch }),
            Verdict::Held {
                holder, epoch, age, ..
            } => Err(LeaseState::HeldElsewhere {
                holder,
                epoch,
                age_server_ms: age,
            }),
        }
    }

    /// `fin project takeover --branch <b> [--confirm]`, as the project's
    /// ([`super::Contender::takeover`]): with `confirm` on a sync folder it takes the branch
    /// whatever its state; with `confirm` anywhere it replaces a damaged record.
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
        let verdict = self
            .observe(false)
            .map_err(|r| refused("UNAVAILABLE", &r, None))?;
        let taken = match verdict {
            Verdict::Free => self.take(Expected::Missing, floor),
            Verdict::Leftover(r) => self.take(Expected::Record(r), floor),
            Verdict::Released { record, free } if free || confirm => {
                self.take(Expected::Record(record), floor)
            }
            Verdict::Released { record, .. } => {
                return Err(refused(
                    "CONFIRM_REQUIRED",
                    "the holder released the branch's lease on a clean close, but on a sync folder it may re-take it offline; taking it needs confirmation",
                    Some((&released_by(&record), record.epoch, None)),
                ));
            }
            Verdict::Stale { expected, .. } if auto || confirm => self.take(expected, floor),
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
                    self.take(e, floor)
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
            LeaseState::Lost { reason } => refused("UNAVAILABLE", &reason, None),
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
    super::claim::highest_branch_segment_epoch(dot, branch).map_err(|e| LeaseLost {
        transient: true,
        reason: format!(
            "cannot list segments/{branch} in full: {e}; fix the folder's permissions or mount"
        ),
    })
}

/// The holder of a released record, as status and refusals name it.
fn released_by(r: &BranchRecord) -> String {
    format!("{} (released on a clean close)", r.holder)
}
