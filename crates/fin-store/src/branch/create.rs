//! Making, renaming, archiving and restoring branches (spec §4.1; plan 4B Decisions 3 and
//! 11–14), each one record on the branch's own log through the one write path
//! ([`Store::write`]; U2 stage 2, spec 4 §4.9.2): a `branch` record makes a branch as its
//! first record (seq `forkSeq + 1`, on `forkHash`), a `branchSet` record renames, archives
//! or restores it. Both carry no ops. The parent is only read: its head never moves. The
//! index row follows from the record ([`super::index::absorb`]); a new branch also gets the
//! parent's state at its fork as its own snapshot there, both staged before the record is
//! appended so the record lands on the child's head.

use std::collections::BTreeMap;

use fin_core::branch::{BranchIndex, BranchInfo, validate_branch_name};
use fin_core::{
    CommittedTx, CoreError, Diff, IdAlloc, IdKind, Link, SCHEMA_VERSION, Tx, kind_name,
};
use serde_json::json;

use super::{index, lineage};
use crate::commit::{check_args_hash, same_author, same_scope};
use crate::db::{self, Counters};
use crate::write::{Draft, WriteCtx, writable};
use crate::{BranchCreated, BranchView, Store, StoreError};

/// Where a new branch forks from its parent.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum At {
    /// The parent's seq (at most its head).
    Seq(u64),
    /// A checkpoint on the parent's lineage, by name (`NOT_FOUND`, `details.kind`
    /// `checkpoint`, when there is none): the fork is at the checkpoint record's seq.
    Checkpoint(String),
}

/// [`Store::create_branch`]'s request.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchCreate {
    /// The idempotency key: the `branch` record's txId.
    pub tx_id: String,
    pub author: String,
    /// The display name; `None`: `try-<n>` for the new id `br<n>` (`try-<n>-2`, `-3`, … when
    /// a branch holds that name).
    pub name: Option<String>,
    /// The parent, as a branch reference.
    pub from: String,
    /// The fork point; `None`: the parent's head.
    pub at: Option<At>,
    #[serde(default)]
    pub dry_run: bool,
    /// The command input's hash, stored on the record's intent (Decision 26); a retry of the
    /// txId with another hash is `IDEM_KEY_REUSED`.
    pub args_hash: Option<String>,
}

/// [`Store::set_branch`]'s request: a new name, archive (`true`) or restore (`false`), or
/// both (`fin branch archive <b> --restore --as <new>`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BranchSet {
    /// The idempotency key: the `branchSet` record's txId.
    pub tx_id: String,
    pub author: String,
    /// The branch, as a reference (an archived one by id or `<name>#<id>`).
    pub branch: String,
    pub name: Option<String>,
    pub archived: Option<bool>,
    #[serde(default)]
    pub dry_run: bool,
    /// As [`BranchCreate::args_hash`].
    pub args_hash: Option<String>,
    /// The branch's own head seq the caller planned at (the `branchSet` record then lands
    /// right above it): another is `CONFLICT {reason: headMoved}`.
    #[serde(default)]
    pub expect_head: Option<u64>,
}

impl Store {
    /// Every branch (with `all`, archived ones too): `main` first, then by numeric id.
    pub fn branches(&self, all: bool) -> Result<Vec<BranchView>, StoreError> {
        let ix = index::load(&self.conn)?;
        let mut out = vec![];
        for (display, i) in ix.list() {
            // A foreign archive in effect archives the branch (spec 4 §4.9.4).
            let i = super::authority::with_archive(&self.conn, i.clone())?;
            if all || !i.archived {
                out.push(view(&i, display, self.head_of(&i.id)));
            }
        }
        Ok(out)
    }

    /// The id branch reference `r` names (Decision 12): an id, the display name of a
    /// non-archived branch (case-insensitively), or `<name>#<id>`. `BRANCH_NOT_FOUND`
    /// otherwise.
    pub fn resolve_branch(&self, r: &str) -> Result<String, StoreError> {
        Ok(index::resolve(&self.conn, r)?.id)
    }

    /// Makes a branch: the next `br<n>`, forking from `from` at `at` (default: its head), by a
    /// `branch` record that is the new branch's first record; returns the branch (head =
    /// its fork seq + 1) and the record. The parent's head does not move.
    ///
    /// Errors, in order: `INVALID_OP` (empty txId), `INVALID_NAME`; then as a commit: a
    /// retried txId answers with the branch it made (`IDEM_KEY_REUSED` when that txId holds
    /// another kind of record), `PROJECT_READ_ONLY`; `BRANCH_NOT_FOUND`, `BRANCH_ARCHIVED`
    /// (the parent), `INVALID_OP` (`at` past the parent's head), `NOT_FOUND` (a checkpoint),
    /// `NAME_TAKEN` (an active or merged branch holds the name). A dry run plans it against
    /// the local database and keeps nothing, on a follower too (Decision 26).
    pub fn create_branch(&mut self, r: BranchCreate) -> Result<BranchCreated, StoreError> {
        check_key(&r.tx_id)?;
        check_args_hash(r.args_hash.as_deref(), &r.tx_id)?;
        if let Some(name) = &r.name {
            validate_branch_name(name)?;
        }
        loop {
            if let Some(c) = self.write(&r.tx_id, r.dry_run, &[], |ctx| plan_create(ctx, &r))? {
                return Ok(c);
            }
            // Deduped; gone again (an import rewound it since): the create runs again.
            if let Some(existing) = db::find_tx(&self.conn, &r.tx_id)? {
                // Bound to the parent it forked: the record is on the child's own log, so
                // the parent is the index's (an older folder's record names it by its log).
                let parent = match existing.link.as_deref() {
                    Some(Link::Branch {
                        parent: Some(p), ..
                    }) => p.clone(),
                    _ => existing.tx.branch.clone(),
                };
                let args = r.args_hash.as_deref();
                return self.created(same_scope(
                    &self.conn, &r.author, args, &r.from, &parent, existing,
                )?);
            }
        }
    }

    /// Renames, archives or restores a branch by a `branchSet` record on its own log (an
    /// archived branch takes its own `branchSet`, spec 4 §4.9.2). Returns the record.
    ///
    /// Errors, in order: `INVALID_OP` (empty txId, nothing to set), `INVALID_NAME`; then as a
    /// commit (dedupe, `PROJECT_READ_ONLY`); `BRANCH_NOT_FOUND`; `INVALID_OP` for `main` (it
    /// is never renamed or archived, Decision 13), and when nothing would change (a restore of
    /// an active branch, an archive of an archived one, a rename to its own name), after
    /// `CONFLICT {reason: headMoved}` for an `expect_head` that is not the branch's head; `NAME_TAKEN` when the branch would be
    /// active under a name another non-archived branch holds (restoring one: `fix` names
    /// `--restore --as <new>`).
    pub fn set_branch(&mut self, r: BranchSet) -> Result<CommittedTx, StoreError> {
        check_key(&r.tx_id)?;
        check_args_hash(r.args_hash.as_deref(), &r.tx_id)?;
        if r.name.is_none() && r.archived.is_none() {
            return Err(CoreError::new("INVALID_OP", "nothing to set on the branch")
                .with_details(json!({ "branch": r.branch, "txId": r.tx_id }))
                .with_fix("give a new name, archive or restore")
                .into());
        }
        if let Some(name) = &r.name {
            validate_branch_name(name)?;
        }
        loop {
            if let Some(c) =
                self.write(&r.tx_id, r.dry_run, &[&r.branch], |ctx| plan_set(ctx, &r))?
            {
                return Ok(c);
            }
            if let Some(existing) = db::find_tx(&self.conn, &r.tx_id)? {
                // The author first (D3, #305): another principal's record is never described further.
                let existing = same_author(&r.author, existing)?;
                return match existing.link.as_deref() {
                    Some(Link::BranchSet { branch_id, .. }) => {
                        // Bound to the branch it set.
                        let set = branch_id.clone();
                        same_scope(
                            &self.conn,
                            &r.author,
                            r.args_hash.as_deref(),
                            &r.branch,
                            &set,
                            existing,
                        )
                    }
                    _ => Err(key_reused(&existing)),
                };
            }
        }
    }

    /// The answer to a retried create: the branch its record made, as it is now.
    fn created(&self, existing: CommittedTx) -> Result<BranchCreated, StoreError> {
        let Some(Link::Branch { branch_id, .. }) = existing.link.as_deref() else {
            return Err(key_reused(&existing));
        };
        let ix = index::load(&self.conn)?;
        let info = ix.get(branch_id).ok_or_else(|| index::missing(branch_id))?;
        Ok(BranchCreated {
            branch: view(info, ix.display(info), self.head_of(&info.id)),
            record: existing,
            dry_run: false,
        })
    }
}

pub(crate) fn view(info: &BranchInfo, display: String, head: u64) -> BranchView {
    BranchView {
        id: info.id.clone(),
        name: info.name.clone(),
        display,
        parent: info.parent.clone(),
        fork_seq: info.fork_seq,
        head,
        state: info.state(),
        created_by: info.created_by.clone(),
    }
}

pub(crate) fn check_key(tx_id: &str) -> Result<(), CoreError> {
    if tx_id.trim().is_empty() {
        return Err(CoreError::new("INVALID_OP", "the request's txId is empty")
            .with_details(json!({ "field": "txId" }))
            .with_fix("send a non-empty txId (a ULID, or the caller's idempotency key)"));
    }
    Ok(())
}

pub(crate) fn key_reused(existing: &CommittedTx) -> StoreError {
    let kind = existing
        .link
        .as_deref()
        .map_or_else(|| "edit".to_string(), |l| kind_name(l.kind()));
    CoreError::new(
        "IDEM_KEY_REUSED",
        format!(
            "txId {} already committed a record of kind {kind} at rev {} on {}",
            existing.tx.tx_id, existing.rev, existing.tx.branch
        ),
    )
    .with_details(json!({
        "txId": existing.tx.tx_id,
        "rev": existing.rev,
        "branch": existing.tx.branch,
        "kind": kind,
    }))
    .with_fix("use a new idempotency key (txId) for a different command")
    .into()
}

fn name_taken(name: &str, ix: &BranchIndex, holder: &BranchInfo, fix: String) -> StoreError {
    CoreError::new(
        "NAME_TAKEN",
        format!(
            "branch name {name:?} is taken by branch {}",
            ix.display(holder)
        ),
    )
    .with_details(json!({ "name": name, "branch": holder.id }))
    .with_fix(fix)
    .into()
}

/// A no-op record (`branch`, `branchSet`, `checkpoint`) on `branch` at its head.
pub(crate) fn metadata_draft(
    ctx: &mut WriteCtx<'_>,
    branch: &str,
    tx_id: &str,
    author: &str,
    link: Link,
) -> Result<Draft, StoreError> {
    let head = ctx.head(branch)?;
    Ok(Draft {
        branch: branch.to_string(),
        link,
        intent: Tx {
            tx_id: tx_id.to_string(),
            author: author.to_string(),
            branch: branch.to_string(),
            base_rev: head.rev,
            schema_version: SCHEMA_VERSION,
            ops: vec![],
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
        },
        inverse: vec![],
        bindings: BTreeMap::new(),
        diff: Diff::default(),
        project: head.project.clone(),
    })
}

fn plan_create(ctx: &mut WriteCtx<'_>, r: &BranchCreate) -> Result<BranchCreated, StoreError> {
    plan_create_with(ctx, r, None)
}

/// [`plan_create`], with the `branch` record standing for the quarantined record
/// `recovers` (a recovered branch, plan 4B Decision 27).
pub(crate) fn plan_create_with(
    ctx: &mut WriteCtx<'_>,
    r: &BranchCreate,
    recovers: Option<String>,
) -> Result<BranchCreated, StoreError> {
    let txn = ctx.txn;
    crate::history_ops::merge_id_taken(txn, &r.tx_id)?;
    // The parent is only read (the fork): not a target of the guard (`crate::guard`).
    let parent = writable(txn, &r.from)?.id;
    // The child joins the parent's subtree: read-only with it (`crate::scope`).
    ctx.refuse_scoped(&parent)?;
    // Only read (its head never moves, the `branch` record goes on the child's log), but a
    // fork source: not one resting on a differing seed (#578), nor a partial head, which has
    // no state to fork from.
    ctx.refuse_catching_up(&parent)?;
    ctx.refuse_partial(&parent)?;
    let head = ctx.head(&parent)?;
    let head_rev = head.rev;
    let fork_seq = match &r.at {
        None => head_rev,
        Some(At::Seq(seq)) => *seq,
        Some(At::Checkpoint(name)) => crate::history_ops::checkpoint::find(txn, &parent, name)?.1,
    };
    if fork_seq > head_rev {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("branch {parent} has no seq {fork_seq} to fork at (its head is {head_rev})"),
        )
        .with_details(json!({ "branch": parent, "at": fork_seq, "head": head_rev }))
        .with_fix(format!("fork at a seq from 0 to {head_rev}"))
        .into());
    }
    // The parent's head is not partial (refused above), but the state at a lower fork seq
    // may be: built from another snapshot basis (arch D39, `crate::partial::mark_at`). Its fork
    // snapshot is then marked, as an import marks it, and the new branch is read-only here.
    let (fork_state, partial) = if fork_seq == head_rev {
        (head.project.clone(), None)
    } else {
        let project = head.project.clone();
        let state = lineage::state_near_head(txn, &parent, fork_seq, head_rev, &project)?;
        (state, crate::partial::mark_at(txn, &parent, fork_seq)?)
    };
    let fork_hash = lineage::hash_at(txn, &parent, fork_seq)?;
    let mut ids = Counters::load(txn)?;
    let id = ids.next(IdKind::Branch);
    ids.save(txn)?;
    let ix = index::load(txn)?;
    let name = match &r.name {
        Some(name) => name.clone(),
        None => {
            // `try-<n>_<tag>` from `br<n>_<tag>` (spec 4 §4.9.1: two devices' default names
            // never clash); when a branch holds that name, `-2`, `-3`, …
            let base = format!("try-{}", id.strip_prefix("br").unwrap_or(&id));
            let mut name = base.clone();
            let mut k = 2;
            while ix.holder(&name).is_some() {
                name = format!("{base}-{k}");
                k += 1;
            }
            name
        }
    };
    if let Some(holder) = ix.holder(&name) {
        let fix = format!(
            "choose another name, or rename or archive branch {} first",
            ix.display(holder)
        );
        return Err(name_taken(&name, &ix, holder, fix));
    }
    // The child's own first lease epoch (spec 4 §4.9.3 "New branches"; 0 in a dry run, which
    // keeps nothing): it orders an id collision with another server's record (Decision 33).
    let epoch = ctx.epoch_of(&id)?;
    // The child is staged first, its index row and its fork state, so its head (`forkSeq`,
    // tip `forkHash`) is where its first record goes; the record's fold then replaces the
    // staged row (`index::absorb`).
    index::save(
        txn,
        &index::staged(
            &id,
            &name,
            &parent,
            fork_seq,
            fork_hash.clone(),
            None,
            epoch,
        ),
    )?;
    db::insert_snapshot_marked(txn, &id, fork_seq, &fork_state, partial)?;
    let link = Link::Branch {
        branch_id: id.clone(),
        name,
        fork_seq,
        fork_hash,
        epoch,
        recovers,
        parent: Some(parent),
        appender: Some(ctx.device.clone()),
    };
    let mut draft = metadata_draft(ctx, &id, &r.tx_id, &r.author, link)?;
    draft.intent.args_hash = r.args_hash.clone();
    let record = ctx.append(draft)?;
    let ix = index::load(txn)?;
    let info = ix.get(&id).ok_or_else(|| index::missing(&id))?;
    Ok(BranchCreated {
        branch: view(info, ix.display(info), record.rev),
        record,
        dry_run: ctx.dry_run,
    })
}

fn plan_set(ctx: &mut WriteCtx<'_>, r: &BranchSet) -> Result<CommittedTx, StoreError> {
    let txn = ctx.txn;
    crate::history_ops::merge_id_taken(txn, &r.tx_id)?;
    let info = index::resolve(txn, &r.branch)?;
    // The branch it changes, by its id now; the record goes on its own log, archived or not.
    ctx.guarded(&info)?;
    if info.parent.is_none() {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("branch {} cannot be renamed or archived", info.id),
        )
        .with_details(json!({ "branch": info.id }))
        .with_fix("make a branch from it instead (fin branch new <name>)")
        .into());
    }
    if let Some(expect) = r.expect_head {
        let head = ctx.head(&info.id)?.rev;
        if head != expect {
            return Err(CoreError::new(
                "CONFLICT",
                format!("branch {} moved since it was read", info.id),
            )
            .with_details(json!({ "reason": "headMoved", "branch": info.id, "expectHead": expect, "head": head }))
            .with_fix("read the branch again")
            .into());
        }
    }
    let archived = r.archived.unwrap_or(info.archived);
    let name = r.name.as_deref().unwrap_or(&info.name);
    if name == info.name && archived == info.archived {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("nothing to change on branch {}", info.id),
        )
        .with_details(json!({ "branch": info.id, "name": info.name, "archived": info.archived }))
        .with_fix(if info.archived {
            format!("restore it: fin branch archive {} --restore", info.id)
        } else {
            "give another name, or archive it".to_string()
        })
        .into());
    }
    let ix = index::load(txn)?;
    if !archived && let Some(holder) = ix.holder(name).filter(|h| h.id != info.id) {
        let fix = if info.archived && r.name.is_none() {
            format!("fin branch archive {} --restore --as <new>", info.id)
        } else {
            format!(
                "choose another name, or rename or archive branch {} first",
                ix.display(holder)
            )
        };
        return Err(name_taken(name, &ix, holder, fix));
    }
    let link = Link::BranchSet {
        branch_id: info.id.clone(),
        name: r.name.clone(),
        archived: r.archived,
        recovers: None,
        appender: None,
        from: None,
        at: None,
    };
    let mut draft = metadata_draft(ctx, &info.id, &r.tx_id, &r.author, link)?;
    draft.intent.args_hash = r.args_hash.clone();
    ctx.append(draft)
}
