//! Where a `branch` or `branchSet` record belongs, told by its shape (U2 stage 2, spec 4
//! §4.9.2; plan Task 1). Records do not store their format, and a compacted older folder can
//! hold older records in a newer file, so the fold reads the fields:
//!
//! - a `branch` record **with** `parent` (format 4) is the first record of its own branch:
//!   on `branchId`'s log at `forkSeq + 1`, its `parentHash` the parent's `forkHash`;
//! - one **without** (an older folder) is on its parent's log above the fork (4B as built);
//! - a `branchSet` with `appender` or `at`, or on the branch it names, is new-style and is
//!   accepted only on that branch; one on the named branch's parent is old-style; a foreign
//!   archive (`archived` with `at`, no `appender`, on another log) is left to branch
//!   authority (spec 4 §4.9.4), so the fold takes no effect from it.

use super::{Absorbed, BranchIndex, BranchInfo, id_number, malformed, validate_branch_name};
use crate::error::CoreError;
use crate::record::{Link, Record};

/// The branch a `branch` record at `seq` of `branch` makes (not yet in the index), or
/// `INVALID_FORMAT` when the record is off its place or refers to what the index lacks.
pub(super) fn branch_info(
    ix: &BranchIndex,
    branch: &str,
    seq: u64,
    rec: &Record,
    link: &Link,
    tx_hash: &str,
) -> Result<BranchInfo, CoreError> {
    let Link::Branch {
        branch_id,
        name,
        fork_seq,
        fork_hash,
        epoch,
        parent,
        ..
    } = link
    else {
        unreachable!("called on branch records");
    };
    let bad = |why: String| Err(malformed(rec, why));
    if id_number(branch_id).is_none() {
        return bad(format!("{branch_id:?} is not a branch id"));
    }
    if fork_hash.is_some() != (*fork_seq > 0) {
        return bad(format!(
            "forkHash must be present exactly when forkSeq ({fork_seq}) > 0"
        ));
    }
    let parent = match parent {
        Some(parent) => {
            if branch != branch_id {
                return bad(format!(
                    "a branch record naming its parent is the first record of its own branch \
                     {branch_id}, not on {branch:?}"
                ));
            }
            if !ix.by_id.contains_key(parent) {
                return bad(format!("its parent {parent:?} is unknown"));
            }
            if seq != fork_seq + 1 {
                return bad(format!(
                    "it is at seq {seq}, not right after forkSeq {fork_seq}"
                ));
            }
            if rec.parent_hash != *fork_hash {
                return bad(format!(
                    "its parentHash {:?} is not its forkHash {fork_hash:?}",
                    rec.parent_hash
                ));
            }
            parent.clone()
        }
        None => {
            if branch == branch_id {
                return bad(format!(
                    "a branch record without parent is on its parent's log, not {branch_id}'s"
                ));
            }
            if !ix.by_id.contains_key(branch) {
                return bad(format!("it is on unknown branch {branch:?}"));
            }
            if *fork_seq >= seq {
                return bad(format!(
                    "it forks at seq {fork_seq}, not below its own seq {seq}"
                ));
            }
            branch.to_string()
        }
    };
    validate_branch_name(name).map_err(|e| malformed(rec, e.message))?;
    if let Some(old) = ix.by_id.get(branch_id)
        && (old.record.as_deref() == Some(tx_hash) || old.parent.is_none())
    {
        return bad(format!("branch {branch_id} already exists"));
    }
    Ok(BranchInfo {
        id: branch_id.clone(),
        name: name.clone(),
        parent: Some(parent),
        fork_seq: *fork_seq,
        fork_hash: fork_hash.clone(),
        created_seq: Some(seq),
        created_by: rec.author.clone(),
        created_at: rec.committed_at,
        record: Some(tx_hash.to_string()),
        epoch: *epoch,
        archived: false,
        merged: false,
    })
}

/// Folds a `branchSet` record on `branch` (module docs for where it may be).
pub(super) fn branch_set(
    ix: &mut BranchIndex,
    branch: &str,
    rec: &Record,
    link: &Link,
) -> Result<Absorbed, CoreError> {
    let Link::BranchSet {
        branch_id,
        name,
        archived,
        appender,
        at,
        ..
    } = link
    else {
        unreachable!("called on branchSet records");
    };
    if let Some(name) = name {
        validate_branch_name(name).map_err(|e| malformed(rec, e.message))?;
    }
    if appender.is_none() && at.is_some() && branch != branch_id {
        // A foreign archive: valid or inert by branch authority, not by the fold.
        return Ok(Absorbed::Nothing);
    }
    let Some(info) = ix.by_id.get_mut(branch_id) else {
        return Err(malformed(rec, format!("branch {branch_id} is unknown")));
    };
    let new_style = appender.is_some() || at.is_some() || branch == branch_id;
    if new_style && branch != branch_id {
        return Err(malformed(
            rec,
            format!("a branchSet of {branch_id} with at or appender is on {branch_id}'s log"),
        ));
    }
    if !new_style && info.parent.as_deref() != Some(branch) {
        return Err(malformed(
            rec,
            format!("branch {branch_id} is not a child of {branch}"),
        ));
    }
    if let Some(name) = name {
        info.name = name.clone();
    }
    if let Some(archived) = archived {
        info.archived = *archived;
    }
    Ok(Absorbed::Set(branch_id.clone()))
}
