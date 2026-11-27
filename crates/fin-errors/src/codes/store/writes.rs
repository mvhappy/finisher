//! The details of the store's branch, history, lease and commit codes (#323 Task 4a). Each
//! takes the job relays' `job`, `asset` and `fix` (`tests/job_codes.rs`), and `fin batch`'s
//! `line` where a batch can meet it.

use fin_core::details_type;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

details_type! {
    /// `BRANCH_NOT_FOUND`: no branch `branch` (with the active ones as `alternatives`, `fin`), or
    /// one the import left `orphaned` (`reason`).
    "BRANCH_NOT_FOUND" BranchNotFound {
        branch: String,
    } ? {
        alternatives: Vec<String>,
        reason: String,
        source: String,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NAME_TAKEN`: display name `name` is held by branch `branch`, or is a checkpoint of
    /// `branch` already (at `seq`, made by `txId`).
    "NAME_TAKEN" NameTaken {
        name: String,
        branch: String,
    } ? { seq: u64, tx_id: String, line: u64, job: String, asset: String, fix: String }
}

details_type! {
    /// `BRANCH_ARCHIVED`: a write to archived branch `branch` (named `name`).
    "BRANCH_ARCHIVED" BranchArchived {
        branch: String,
        name: String,
    } ? { line: u64, job: String, asset: String, fix: String }
}

details_type! {
    /// `BASE_REV_AHEAD`: a rev past `head` of `branch`: a commit's `baseRev` or `seenRev` (with
    /// the `field` it is in, and its `txId`), a subscription's `fromRev`.
    "BASE_REV_AHEAD" BaseRevAhead {
        branch: String,
        head: u64,
    } ? {
        tx_id: String,
        base_rev: u64,
        seen_rev: u64,
        from_rev: u64,
        field: String,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `PROJECT_READ_ONLY`: the project or `branch` is read-only for `reason` (`LEASE_HELD` by
    /// `holder`, `LEASE_LOST` for a `cause`, `CATCHING_UP` with the ordering rule's remaining
    /// wait as `retryAfterMs`, `REMOTE_OWNER`, a subtree's `scope`, a seed's `seedBranch` and the
    /// code its rebuild failed with as `seedRebuildFailed`); a write across several names the
    /// `branches` refused. The server's hash and relink refusals name
    /// the `asset` alone.
    "PROJECT_READ_ONLY" ProjectReadOnly {} ? {
        reason: String,
        project_id: String,
        branch: String,
        holder: String,
        cause: String,
        scope: String,
        seed_branch: String,
        seed_rebuild_failed: String,
        branches: Vec<String>,
        retry_after_ms: u64,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `LEASE_TAKEOVER_REFUSED`: the lease was not taken over (`reason`: `HELD`, `CONTENDED`,
    /// `STALE_UNCONFIRMED`, `CONFIRM_REQUIRED`, `UNAVAILABLE`, a newer server's): its `holder`,
    /// `epoch` and age by the server's clock (`ageServerMs`, null when unknown); project
    /// `projectId`.
    "LEASE_TAKEOVER_REFUSED" LeaseTakeoverRefused {
        reason: String,
    } ? {
        holder: String,
        epoch: u64,
        age_server_ms: i64,
        project_id: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `LEASE_LOST`: the lease was lost (`cause`, why), or changed during a write (`{}`).
    "LEASE_LOST" LeaseLost {} ? { cause: String, job: String, asset: String, fix: String }
}

details_type! {
    /// `HISTORY_REWOUND`: `branch`'s history from `rev` is gone since the caller read it
    /// (`reason`: `REWOUND`, `REBUILT`, `GENERATION`, `TOO_FAR_BEHIND`, `EVENTS_LAGGED`): its
    /// `generation` now and the `expected` one, the database's `incarnation` (and the
    /// `expectedIncarnation`), the commit's `baseRev` and `seenRev`; a project's (`projectId`).
    /// A client queue's sent edit that crossed a rewind or rebuild (`@finisher/preview`
    /// `PendingQueue`, arch D50) adds what `tx.get` said of it on the new history: `status`
    /// (`setAside`, `unseen`, or `unknown` with the `cause` code `tx.get` failed with) and, when
    /// set aside, its `setAside` reason and origin.
    "HISTORY_REWOUND" HistoryRewound {} ? {
        rev: u64,
        branch: String,
        reason: String,
        generation: u64,
        expected: u64,
        incarnation: String,
        expected_incarnation: String,
        base_rev: u64,
        seen_rev: u64,
        project_id: String,
        status: String,
        set_aside: RewoundSetAside,
        cause: String,
        line: u64, job: String, asset: String, fix: String,
    }
}

/// `HISTORY_REWOUND.setAside`: why `tx.get` says the edit was set aside, and where it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RewoundSetAside {
    pub reason: String,
    pub origin: String,
}

details_type! {
    /// `TX_SET_ASIDE` (`fin`'s retry): transaction `txId` committed once but was set aside on
    /// `branch` for `reason` (`origin` the set-aside's).
    "TX_SET_ASIDE" TxSetAside {
        tx_id: String,
        branch: String,
        reason: String,
        origin: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `TX_TOO_LARGE`: transaction `txId` is `bytes` long as a record, past `limit`.
    "TX_TOO_LARGE" TxTooLarge {
        tx_id: String,
        bytes: u64,
        limit: u64,
    } ? { line: u64, job: String, asset: String, fix: String }
}
