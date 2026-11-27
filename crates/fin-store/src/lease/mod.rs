//! The lease: one writer per branch of a project folder (spec §3.5, carried per branch by
//! sub-project 4 §4.9.3; parent spec §27.9 "v3", the design that passed 300 cross-host races
//! with 0 double holders, 0/48 early takeovers and 0/50 stale writes, under +9.9 s clock skew).
//!
//! Files in `.finisher/leases/` (the lease never creates `.finisher/`: a project folder that
//! vanished must not come back empty):
//! - `<branch>.json`: the 512-byte checksummed record ([`record`], v4), created once (staged in
//!   a temp file, then published without replacing: `publish`), then only ever rewritten in
//!   place (a release, the mend of our own torn record);
//! - `<branch>.claim-<epoch:08>`: one per acquisition, created with `create_new` ([`claim`]);
//! - `<deviceHash>.beat`: each server's beat ([`beat`]), one per server for all its branches;
//! - and in `.finisher/`, `lease.probe-<deviceHash>`: each server's probe file, whose mtime is
//!   server time ([`clock`]).
//!
//! The project lease before stage 3 (`lease.json`, `lease.claim-*`) is only read now: an older
//! build's creator, `OLD_LAYOUT` folders, the rewind tops ([`tops`]).
//!
//! # Rules, and where they come from
//!
//! | Rule | Source |
//! |---|---|
//! | TTL 10 s, beat 5 s, stale after 45 s of server time, on every kind | spec §3.5 table |
//! | Takeover after two stale probes ≥ 5 s apart, each with round trip ≤ TTL/4, what is judged unchanged between them | spec §3.5 table; plan Task 9 |
//! | …and unchanged for ≥ self-fence + beat (25 s) by the observer's monotonic clock | review of Task 9 |
//! | Staleness evidence expires after 2 × stale-after without a look | review of Task 9 |
//! | A probe is used only if it moved forward and lands ≤ 1 s (+ the previous round trip) below the extrapolated server time; a sample older than 60 s is ignored | spec §3.5 "Probe file"; review of Task 9 |
//! | Sync folders: never automatic, only with confirmation | spec §3.5 table, "On sync folders" |
//! | Every acquisition takes a fresh epoch through a claim | spec §3.5 "Claims and epochs" |
//! | After acquiring, claims below the epoch are deleted | spec §3.5 "Claims and epochs" |
//! | Missing (or empty: a no-hard-links publish cut short) record beside any claim = held | spec §3.5 "Record"; §27.9 (Windows not-found cache) |
//! | Unreadable or bad checksum: held when acquiring; when fencing, the write is refused and the lease lost alone at 2×TTL unread, unless our own write tore it and no claim is above ours: written back (`branch::ours`, #55) | spec §3.5 "Record"; spike comparison (§3.13 item 3) |
//! | A record naming another server or epoch over ours: lost, never rewritten | spec §3.5 "Heartbeat and fencing" |
//! | The fence is a shared pass over the table's leases, trusted for 1 s by a commit | spec 4 §4.9.3 "The holder" |
//! | Self-fence at the table's last beat that passed every step + 2×TTL, monotonic | spec §3.5 "Fencing" |
//! | The monotonic clock counts time asleep ([`SystemClock`]) | review of Task 9 (a sleeping Mac must wake fenced) |
//! | A claim above our epoch, younger than 45 s of server time = lost (claims are the authority on epochs) | §27.9 fenced design ("no newer epoch claim") |
//! | One claim per acquisition (`base + 1`); taken → back off creating nothing | second review of Task 9 |
//! | A new epoch is above every claim, segment epoch and our own last epoch | second review of Task 9 |
//! | The folder released is the folder acquired (#629) | spec §3.5 |
//! | Never compare the local wall clock with a server mtime | §27.9 "Clock skew" |
//! | Lease reads are uncached, with delete sharing on Windows | §27.9 "Reads", "Windows SMB client" |
//!
//! # After every acquisition
//!
//! A new lease only says no one else writes the branch from now on. What the previous holder
//! exported up to the takeover is not yet in our database, so the owner must block commits and
//! exports until an import pass at the new epoch has resolved every branch. `Store` does this
//! (its `tick` module, "The ordering rule"), using the lease's [`Previous`] to decide whether
//! it must first wait out the directory-cache window.
//!
//! # Holding
//!
//! A held lease ([`branch::BranchLease`]) is an entry of its server's table for the project
//! ([`scheduler`]), whose one thread beats for every lease of it. Its fence is the table's
//! shared pass. Dropping it lets it go: the table releases it once no fence of it remains,
//! unless the branch has rows not yet exported. Once lost, a lease stays lost; re-acquiring
//! makes a new one at a new epoch.

pub mod activity;
pub mod authority;
pub mod beat;
mod beat_lock;
pub mod branch;
pub mod claim;
pub mod clock;
mod evidence;
#[cfg(any(test, feature = "test-hooks"))]
mod fixed;
mod folder;
#[cfg(any(test, feature = "test-hooks"))]
mod hooks;
mod lost;
pub mod names;
mod params;
mod previous;
mod publish;
pub mod record;
mod refusal;
mod registry;
pub mod scheduler;
pub mod tops;

use std::time::Duration;

use fin_core::CoreError;
use serde::Serialize;
use serde_json::json;

pub use beat_lock::{BEAT_LOCK, BeatLock};
#[cfg(any(test, feature = "test-hooks"))]
pub use clock::FakeClock;
pub use clock::{MonoClock, ServerClock, SystemClock};
#[cfg(any(test, feature = "test-hooks"))]
pub use hooks::{
    ReadFault, before_next_claim_for_test, branch_record_reads_for_test, busy_renames_for_test,
    claim_lands_failing_for_test, crash_after_placeholder_for_test,
    crash_before_publishing_record_for_test, deny_claim_creates_for_test,
    fail_branch_record_writes_for_test, fault_branch_record_reads_for_test,
    fault_record_reads_for_test, no_hard_links_for_test, refuse_rename_for_test, renames_for_test,
    take_over_branch_record_for_test,
};
pub use lost::LostKind;
pub use params::Params;
pub use previous::Previous;

#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub use registry::forget_process_for_test;
/// A beat (or a release) that failed is tried again this soon (monotonic).
pub const RETRY_AFTER: Duration = Duration::from_secs(1);
/// Stopping a table waits this long for its beat thread (blocked in folder I/O on a hung
/// share, it is left to finish on its own).
const JOIN_WAIT: Duration = Duration::from_secs(2);

/// The lease as one server sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LeaseState {
    /// This server writes, at `epoch`.
    Held { epoch: u64 },
    /// Another server holds it. `age_server_ms`: server time since its last stamp, when this
    /// round's probe could tell.
    HeldElsewhere {
        holder: String,
        epoch: u64,
        age_server_ms: Option<i64>,
    },
    /// The holder is confirmed stopped, but this storage kind needs confirmation to take over.
    Stale { holder: String, epoch: u64 },
    /// This server's lease is lost (or could not be acquired: the folder is unreachable).
    Lost {
        reason: String,
        // Why, typed ([`LostKind`]): in process only, not in the serialized state (nor its
        // schema and the contracts generated from it).
        #[serde(skip)]
        kind: LostKind,
    },
}

/// Why a lease's fence refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaseLost {
    pub reason: String,
    /// Only this check failed (the folder could not be listed, or `lease.json` could not be
    /// read as one valid record): the write is refused but the lease is not lost.
    pub transient: bool,
    /// Why, typed ([`LostKind::Unsure`] when `transient`); build one with [`LeaseLost::lost`] or
    /// [`LeaseLost::unsure`].
    pub kind: LostKind,
}

impl From<LeaseLost> for CoreError {
    fn from(l: LeaseLost) -> Self {
        CoreError::new("LEASE_LOST", format!("the lease is lost: {}", l.reason))
            .with_details(json!({ "cause": l.reason }))
            .with_fix("the lease is re-acquired automatically when possible; otherwise take the project over")
    }
}

/// A server id usable in the record and in a probe file name: 1–64 lowercase ASCII letters
/// and digits ([`crate::server_id()`] gives a lowercase ULID).
pub fn valid_server_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}
