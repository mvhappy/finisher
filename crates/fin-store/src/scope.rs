//! Subtree scope of `CHAIN_FORK` and branch conflict copies (U2 stage 2, spec 4 §4.9.2 "Fork
//! and conflict-copy scope", §4.9.3).
//!
//! - A `CHAIN_FORK` on a branch makes that branch and its descendants read-only; every other
//!   branch stays writable and exports.
//! - A conflict copy maps to a branch when its name, without the provider's marker, is one of
//!   that branch's `SegmentStore` files: a segment (`segments/<b>/`), a snapshot
//!   (`snapshots/<b>/`), the branch directory itself (`segments/<b> (conflicted copy)`, and
//!   the files in it), or its compaction manifest (a copy of `compaction/<ulid>.json` whose
//!   content names the branch). It scopes like a fork.
//! - A conflict copy of a per-device file under `devices/` (a claim or a claim set) is listed
//!   only: each device writes its own, so it makes nothing read-only (§4.9.2).
//! - A conflict copy of a branch's lease record or claim (`leases/<b>.json`,
//!   `leases/<b>.claim-*`) maps to that branch (U2 stage 3); a copy of a beat
//!   (`leases/<hash>.beat`) or of a probe (`lease.probe-<hash>`) is listed only: each server
//!   writes its own.
//! - Any other conflict copy (a Finisher file under a name not its own, an `OLD_LAYOUT`
//!   folder's `lease.json` or `lease.claim-*`, any other file in `leases/`, a copy that cannot
//!   be read) keeps the project-wide `CONFLICT_COPY` (owner review 2026-11-25, fix 5).
//!
//! The scopes are recomputed by every import pass ([`compute`]) from the pass's forks and
//! foreign files. Within one branch `CHAIN_FORK` outranks `CONFLICT_COPY` (§3.7's order),
//! then the nearest cause. Precedence of a write's reason: the project's, then the subtree's,
//! then `REMOTE_OWNER`, then the lease's (`Store::read_only_for`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use rusqlite::Connection;
use schemars::JsonSchema;
use serde::Serialize;

use crate::conflict_names::{self, Provider};
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::names::{ManifestName, SegmentName, SnapName};
use crate::{ReadOnlyReason, StoreError};

/// Why a branch is read-only by its subtree, or by itself (`branches[].readOnly` in
/// `project.status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchReadOnly {
    /// `CHAIN_FORK` or `CONFLICT_COPY` (stage 2: also `REMOTE_OWNER`; stage 3: also the
    /// branch's lease reason, `LEASE_HELD`, `LEASE_LOST` or `CATCHING_UP`, and `CATCHING_UP`
    /// while it rests on a differing seed).
    pub reason: ReadOnlyReason,
    /// The branch whose fork or conflict copy caused it: this one or an ancestor (the branch
    /// itself for `REMOTE_OWNER` and a lease reason; for a differing seed, the branch whose
    /// seed differs: this one or an ancestor).
    pub scope: String,
}

/// Every read-only branch by id.
pub(crate) type Scopes = BTreeMap<String, BranchReadOnly>;

/// Where a conflict copy's read-only state applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CopyScope {
    /// The subtree of this branch.
    Branch(String),
    /// The whole project (`CONFLICT_COPY`).
    Project,
    /// Nowhere: listed only (a per-device file).
    Listed,
}

/// The scope of a foreign file at `path` that is a conflict copy of `provider` (module docs).
pub(crate) fn copy_scope(folder: &dyn SegmentStore, path: &Path, provider: Provider) -> CopyScope {
    if provider == Provider::Unknown {
        return CopyScope::Project;
    }
    let Some(key) = folder.key_at(path) else {
        return CopyScope::Project;
    };
    let parts: Vec<&str> = key.segments_iter().collect();
    let branch_of = |dir: &str| {
        crate::scan::valid_branch(dir)
            .then(|| dir.to_string())
            .or_else(|| conflict_names::original_branch_dir(dir))
    };
    if let [".finisher", crate::devices::claims::DIR, file] = parts.as_slice()
        && conflict_names::classify_device_file(file).is_some()
    {
        return CopyScope::Listed;
    }
    if let [".finisher", crate::lease::names::LEASES_DIR, file] = parts.as_slice() {
        use crate::lease::names::LeaseFile;
        return match conflict_names::original_leases_file(file) {
            Some(LeaseFile::Record(b) | LeaseFile::Claim(b, _)) => CopyScope::Branch(b),
            Some(LeaseFile::Beat(_)) => CopyScope::Listed,
            None => CopyScope::Project,
        };
    }
    let scoped = match parts.as_slice() {
        // A conflicted branch directory.
        [".finisher", "segments" | "snapshots", dir] => conflict_names::original_branch_dir(dir),
        [".finisher", "segments", dir, file] => {
            let own = conflict_names::original(file)
                .is_some_and(|n| SegmentName::parse(&n).is_some())
                || (!crate::scan::valid_branch(dir) && SegmentName::parse(file).is_some());
            own.then(|| branch_of(dir)).flatten()
        }
        [".finisher", "snapshots", dir, file] => conflict_names::original(file)
            .is_some_and(|n| SnapName::parse(&n).is_some())
            .then(|| branch_of(dir))
            .flatten(),
        [".finisher", "compaction", file] => conflict_names::original(file)
            .is_some_and(|n| ManifestName::parse(&n).is_some())
            .then(|| manifest_branch(folder, &key))
            .flatten(),
        _ => None,
    };
    scoped.map_or(CopyScope::Project, CopyScope::Branch)
}

/// The branch a copied compaction manifest names, when it reads as one.
fn manifest_branch(folder: &dyn SegmentStore, key: &FolderKey) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Named {
        magic: String,
        branch: String,
    }
    let bytes = folder.read(key, ReadHow::Uncached).ok()?;
    let m: Named = serde_json::from_slice(&bytes).ok()?;
    (m.magic == "finisher-compaction" && crate::scan::valid_branch(&m.branch)).then_some(m.branch)
}

/// The scopes `causes` give (each a branch and its reason): every branch of the index in a
/// cause's subtree, with its highest-ranking cause (module docs). A cause on a branch the
/// index does not hold scopes that id alone.
pub(crate) fn compute(
    conn: &Connection,
    causes: &[(String, ReadOnlyReason)],
) -> Result<Scopes, StoreError> {
    if causes.is_empty() {
        return Ok(Scopes::new());
    }
    let mut parent: HashMap<String, Option<String>> = HashMap::new();
    let mut stmt = conn.prepare_cached("SELECT id, parent FROM branches")?;
    for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (id, p): (String, Option<String>) = row?;
        parent.insert(id, p);
    }
    parent.entry(crate::MAIN.to_string()).or_insert(None);
    let rank = |r: ReadOnlyReason| match r {
        ReadOnlyReason::ChainFork => 0,
        _ => 1,
    };
    let mut ids: Vec<String> = parent.keys().cloned().collect();
    for (b, _) in causes {
        if !parent.contains_key(b) {
            ids.push(b.clone());
        }
    }
    let mut out = Scopes::new();
    for id in ids {
        // Self first, then each ancestor (nearest first).
        let mut best: Option<(usize, usize, &str, ReadOnlyReason)> = None;
        let mut at = Some(id.as_str());
        let mut depth = 0usize;
        while let Some(b) = at {
            for (c, r) in causes.iter().filter(|(c, _)| c == b) {
                let cand = (rank(*r), depth, c.as_str(), *r);
                if best.is_none_or(|x| (cand.0, cand.1) < (x.0, x.1)) {
                    best = Some(cand);
                }
            }
            at = parent.get(b).and_then(|p| p.as_deref());
            depth += 1;
            if depth > parent.len() + 1 {
                break;
            }
        }
        if let Some((_, _, scope, reason)) = best {
            out.insert(
                id.clone(),
                BranchReadOnly {
                    reason,
                    scope: scope.to_string(),
                },
            );
        }
    }
    Ok(out)
}

/// The branches whose scope differs between `old` and `new`, sorted.
pub(crate) fn changed(old: &Scopes, new: &Scopes) -> Vec<String> {
    let mut out: Vec<String> = old
        .keys()
        .chain(new.keys())
        .filter(|b| old.get(*b) != new.get(*b))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `PROJECT_READ_ONLY` for a write on `branch`, read-only by its subtree:
/// `details {reason, projectId, branch, scope}`.
pub(crate) fn error(project_id: &str, branch: &str, s: &BranchReadOnly) -> StoreError {
    fin_core::CoreError::new(
        "PROJECT_READ_ONLY",
        format!(
            "branch {branch:?} is read-only ({} on {:?})",
            s.reason.code(),
            s.scope
        ),
    )
    .with_details(serde_json::json!({
        "reason": s.reason,
        "projectId": project_id,
        "branch": branch,
        "scope": s.scope,
    }))
    .with_fix(s.reason.fix())
    .into()
}
