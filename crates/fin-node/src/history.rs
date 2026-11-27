//! Branch and history calls (plan 4B Task 17): a second `#[napi] impl Engine` block.
//!
//! Requests are the camelCase JSON of the `fin-store` request structs (they derive
//! `Deserialize`); results are the wire types' JSON. Everything but `recover` is a short call
//! ([`crate::tasks`]); `recover` may import a folder and copy many records, so it is a long call
//! on the worker. A dry run plans against the local database and keeps nothing, on a follower
//! too, and so does `reviewPlan` (plan 5E Decision 7), a read.
//!
//! Every napi method that writes takes an optional `metaJson` (`{actor?, guard?}`): `actor`
//! (finisherd's `callMeta`) is the actor of its `log.commit` entry ([`crate::commit_log`]);
//! `guard` (a `WriteGuard`, `{denyBranches?, allowBranches?}` of branch ids, from the
//! chain's policy stage) is checked by the store inside the write transaction against the
//! branch the call changes (`BRANCH_PROTECTED`, `BRANCH_NOT_ALLOWED`). A `metaJson` or
//! `guard` that does not decode is `INVALID_OP`; it is never ignored.

use fin_core::CoreError;
use fin_core::events::payloads::CommitRecord;
use fin_journal::Journal;
use fin_store::{
    BranchCreate, BranchSet, CheckpointReq, CherryPickReq, DropManyReq, DropReq, HistoryReq,
    MergeReq, RecoverReq, RevertReq, Store,
};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::commit_log::{self, Req};
use crate::engine::{Engine, Shared};
use crate::tasks::{Call, Reply, StoreTask};
use crate::{encode, reject};

/// Decodes a request; a bad one is `INVALID_OP` naming `what`.
fn parse<T: DeserializeOwned>(what: &str, json: &str) -> Result<T> {
    serde_json::from_str(json).map_err(|e| {
        reject(
            CoreError::new("INVALID_OP", format!("{what} request does not decode: {e}"))
                .with_details(json!({ "reason": e.to_string() }))
                .with_fix(format!(
                    "send the camelCase {what} request (see @finisher/contracts)"
                )),
        )
    })
}

/// The branch reference a history write changes, for its folder phase
/// (`crate::engine::with_writer`): `into` of a merge, pick or drop, else `branch`. None for a
/// read, a plan (`dryRun`), a branch create (its id is new: its lease is taken inside the
/// write) or a request that does not decode (the call's own parse refuses it).
fn write_target(call: &Call) -> Option<String> {
    let (req, field) = match call {
        Call::Merge { req_json, .. }
        | Call::CherryPick { req_json, .. }
        | Call::Drop { req_json, .. }
        | Call::DropMany { req_json, .. } => (req_json, "into"),
        Call::BranchSet { req_json, .. }
        | Call::Undo { req_json, .. }
        | Call::Redo { req_json, .. }
        | Call::Checkpoint { req_json, .. }
        | Call::Revert { req_json, .. } => (req_json, "branch"),
        _ => return None,
    };
    let v: serde_json::Value = serde_json::from_str(req).ok()?;
    if v.get("dryRun").and_then(serde_json::Value::as_bool) == Some(true) {
        return None;
    }
    v.get(field)?.as_str().map(str::to_owned)
}

/// The request side of a `log.commit` entry, taken only while the journal is on.
fn req(j: &Journal, tx_id: &str, author: &str, branch: Option<&str>) -> Option<Req> {
    j.gate().map(|_| Req {
        tx_id: tx_id.to_owned(),
        author: author.to_owned(),
        branch: branch.map(str::to_owned),
    })
}

/// `reviewPlan`'s request: the source and target branch references, and the origin roots a
/// per-author review's merge would name (`include`, arch D42 #307; absent: no limit).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewPlanReq {
    from: String,
    into: String,
    #[serde(default)]
    include: Option<Vec<String>>,
}

/// The short history calls (called from [`crate::tasks`]). Every one that writes is logged
/// as `log.commit` ([`commit_log::history`]); the listings are not.
pub(crate) fn run(store: &Shared, call: Call) -> Result<Reply> {
    let target = write_target(&call);
    let targets: Vec<&str> = target.iter().map(String::as_str).collect();
    crate::engine::with_writer(store, &targets, |s| {
        let j = &store.diag;
        let meta = call.meta_json().map(str::to_owned);
        let json = match call {
            Call::Branches { all } => {
                return Ok(Reply::Json(encode(&s.branches(all).map_err(reject)?)?));
            }
            Call::ReviewPlan { req_json } => {
                let r = parse::<ReviewPlanReq>("review plan", &req_json)?;
                let plan = s
                    .review_plan_including(&r.from, &r.into, r.include.as_deref())
                    .map_err(reject)?;
                return Ok(Reply::Json(encode(&plan)?));
            }
            Call::BranchSeen {
                branch,
                from,
                up_to,
                reader,
            } => {
                let from = crate::tasks::parse_count("from", from)?;
                let up_to = crate::tasks::parse_count("upTo", up_to)?;
                let summary = s
                    .seen_summary(&branch, from, up_to, &reader)
                    .map_err(reject)?;
                return Ok(Reply::Json(encode(&summary)?));
            }
            Call::ResolveBranch { name } => {
                return Ok(Reply::Json(encode(
                    &s.resolve_branch(&name).map_err(reject)?,
                )?));
            }
            Call::BranchCreate {
                req_json,
                meta_json,
            } => {
                let r = parse::<BranchCreate>("branch create", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.from));
                commit_log::history(s, j, CommitRecord::Branch, meta_json.as_deref(), q, |s| {
                    s.create_branch(r)
                })
            }
            Call::BranchSet {
                req_json,
                meta_json,
            } => {
                let r = parse::<BranchSet>("branch set", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.branch));
                commit_log::history(
                    s,
                    j,
                    CommitRecord::BranchSet,
                    meta_json.as_deref(),
                    q,
                    |s| s.set_branch(r),
                )
            }
            Call::Undo {
                req_json,
                meta_json,
            } => {
                let r = parse::<HistoryReq>("undo", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.branch));
                commit_log::history(s, j, CommitRecord::Undo, meta_json.as_deref(), q, |s| {
                    s.undo(r)
                })
            }
            Call::Redo {
                req_json,
                meta_json,
            } => {
                let r = parse::<HistoryReq>("redo", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.branch));
                commit_log::history(s, j, CommitRecord::Redo, meta_json.as_deref(), q, |s| {
                    s.redo(r)
                })
            }
            Call::Checkpoint {
                req_json,
                meta_json,
            } => {
                let r = parse::<CheckpointReq>("checkpoint", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.branch));
                commit_log::history(
                    s,
                    j,
                    CommitRecord::Checkpoint,
                    meta_json.as_deref(),
                    q,
                    |s| s.checkpoint(r),
                )
            }
            Call::Merge {
                req_json,
                meta_json,
            } => {
                let r = parse::<MergeReq>("merge", &req_json)?;
                // The group's first record, `<id>-1`, on every path (what `fin` reports).
                let q = req(j, &format!("{}-1", r.tx_id), &r.author, Some(&r.into));
                commit_log::history(s, j, CommitRecord::Merge, meta_json.as_deref(), q, |s| {
                    s.merge(r)
                })
            }
            Call::CherryPick {
                req_json,
                meta_json,
            } => {
                let r = parse::<CherryPickReq>("cherry-pick", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.into));
                commit_log::history(s, j, CommitRecord::Pick, meta_json.as_deref(), q, |s| {
                    s.cherry_pick(r)
                })
            }
            Call::Revert {
                req_json,
                meta_json,
            } => {
                let r = parse::<RevertReq>("revert", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.branch));
                commit_log::history(s, j, CommitRecord::Revert, meta_json.as_deref(), q, |s| {
                    s.revert(r)
                })
            }
            Call::Drop {
                req_json,
                meta_json,
            } => {
                let r = parse::<DropReq>("drop", &req_json)?;
                let q = req(j, &r.tx_id, &r.author, Some(&r.into));
                commit_log::history(s, j, CommitRecord::Drop, meta_json.as_deref(), q, |s| {
                    s.drop(r)
                })
            }
            Call::DropMany {
                req_json,
                meta_json,
            } => {
                let r = parse::<DropManyReq>("drop group", &req_json)?;
                // The group's first record, `<id>-1`, on every path (as a merge's).
                let q = req(j, &format!("{}-1", r.tx_id), &r.author, Some(&r.into));
                commit_log::history(s, j, CommitRecord::Drop, meta_json.as_deref(), q, |s| {
                    s.drop_many(r)
                })
            }
            _ => unreachable!("not a history call"),
        }
        .map_err(reject)?;
        // A branch or history write may change any branch's pins (Decision 34).
        store.fonts.rescan_all(s);
        Ok(Reply::Json(crate::generations::answer(
            s,
            meta.as_deref(),
            json,
        )?))
    })
}

/// `recover`: a listing is not logged; a request that makes or dismisses something is a
/// `log.commit` of record `recover`.
fn recover(s: &mut Store, j: &Journal, req_json: &str, meta: Option<&str>) -> Result<String> {
    let r = parse::<RecoverReq>("recover", req_json)?;
    if r.create.is_none() && r.dismiss.is_none() {
        // A listing, an import or a dry run with them: under the guard too (a dry run plans
        // through `Store::write`).
        let guard = crate::journal::ctx::guard_of_meta(meta).map_err(reject)?;
        let json = encode(&s.with_guard(guard, |s| s.recover(r)).map_err(reject)?)?;
        return crate::generations::answer(s, meta, json);
    }
    // The recovery's first record, `<id>-1`, on every path (what `fin` reports).
    let q = req(j, &format!("{}-1", r.tx_id), &r.author, None);
    let json = commit_log::history(s, j, CommitRecord::Recover, meta, q, |s| s.recover(r))
        .map_err(reject)?;
    crate::generations::answer(s, meta, json)
}

#[napi]
impl Engine {
    /// Makes a branch (`BranchCreate` JSON); resolves to the `BranchCreated` JSON.
    #[napi(catch_unwind)]
    pub fn branch_create(
        &self,
        req_json: String,
        meta_json: Option<String>,
    ) -> AsyncTask<StoreTask> {
        self.task(Call::BranchCreate {
            req_json,
            meta_json,
        })
    }

    /// Resolves to the `BranchView[]` JSON (`main` first; with `all`, archived ones too).
    #[napi(catch_unwind)]
    pub fn branches(&self, all: bool) -> AsyncTask<StoreTask> {
        self.task(Call::Branches { all })
    }

    /// Renames, archives or restores a branch (`BranchSet` JSON); resolves to the
    /// `CommittedTx` JSON.
    #[napi(catch_unwind)]
    pub fn branch_set(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::BranchSet {
            req_json,
            meta_json,
        })
    }

    /// Resolves to the JSON string of the branch id `name` (an id, a name, or `<name>#<id>`)
    /// names; `BRANCH_NOT_FOUND` otherwise.
    #[napi(catch_unwind)]
    pub fn resolve_branch(&self, name: String) -> AsyncTask<StoreTask> {
        self.task(Call::ResolveBranch { name })
    }

    /// Undoes (`HistoryReq` JSON); resolves to the `HistoryResult` JSON.
    #[napi(catch_unwind)]
    pub fn undo(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::Undo {
            req_json,
            meta_json,
        })
    }

    /// Redoes (`HistoryReq` JSON); resolves to the `HistoryResult` JSON.
    #[napi(catch_unwind)]
    pub fn redo(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::Redo {
            req_json,
            meta_json,
        })
    }

    /// Names the head of a branch (`CheckpointReq` JSON); resolves to the `CommittedTx` JSON.
    #[napi(catch_unwind)]
    pub fn checkpoint(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::Checkpoint {
            req_json,
            meta_json,
        })
    }

    /// Merges a branch into another (`MergeReq` JSON); resolves to the `MergeReport` JSON.
    #[napi(catch_unwind)]
    pub fn merge(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::Merge {
            req_json,
            meta_json,
        })
    }

    /// Copies one record onto a branch (`CherryPickReq` JSON); resolves to the `HistoryResult`
    /// JSON.
    #[napi(catch_unwind)]
    pub fn cherry_pick(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::CherryPick {
            req_json,
            meta_json,
        })
    }

    /// Reverts a merge group (`RevertReq` JSON); resolves to the `HistoryResult` JSON.
    #[napi(catch_unwind)]
    pub fn revert(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::Revert {
            req_json,
            meta_json,
        })
    }

    /// Drops (and undrops) origins of a source branch for a target (`DropReq` JSON); resolves
    /// to the `CommittedTx` JSON of the `drop` record.
    #[napi(catch_unwind)]
    pub fn drop(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::Drop {
            req_json,
            meta_json,
        })
    }

    /// Drops (and undrops) more origins than one `drop` record names, in one transaction
    /// (`DropManyReq` JSON, #375); resolves to the `DropManyReport` JSON. finisherd's review
    /// workflow only: no RPC calls it.
    #[napi(catch_unwind)]
    pub fn drop_many(&self, req_json: String, meta_json: Option<String>) -> AsyncTask<StoreTask> {
        self.task(Call::DropMany {
            req_json,
            meta_json,
        })
    }

    /// What a merge of `from` into `into` would do at their heads now (`{from, into, include?}`
    /// JSON, branch references; `include` limits it to those origin roots); resolves to the
    /// `ReviewPlan` JSON. A read: it writes nothing and works on a follower.
    #[napi(catch_unwind)]
    pub fn review_plan(&self, req_json: String) -> AsyncTask<StoreTask> {
        self.task(Call::ReviewPlan { req_json })
    }

    /// The records of authors other than `reader` on `branch` with `from < rev <= upTo`, oldest
    /// first, at most 20 (`branch.seen`, arch D41); resolves to the `SeenSummary` JSON
    /// (`{head, generation, through, others, more}`). A read: it works on a follower.
    #[napi(catch_unwind)]
    pub fn branch_seen(
        &self,
        branch: String,
        from: f64,
        up_to: f64,
        reader: String,
    ) -> AsyncTask<StoreTask> {
        self.task(Call::BranchSeen {
            branch,
            from,
            up_to,
            reader,
        })
    }

    /// Lists the recoverable groups, and with `create` makes their branches (`RecoverReq`
    /// JSON); resolves to the `RecoverReport` JSON (long call).
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn recover<'e>(
        &self,
        env: &'e Env,
        req_json: String,
        meta_json: Option<String>,
    ) -> Result<Object<'e>> {
        let j = self.inner.diag.clone();
        self.long(env, "recover", move |s| {
            recover(s, &j, &req_json, meta_json.as_deref())
        })
    }
}
