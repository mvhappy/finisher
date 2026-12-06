//! The folder snapshot a holder places at a seq (spec §3.4; phase 1 step 4, §3.9; the seed
//! supersede, §3.8, #577): a present one that holds the database's state there is used;
//! otherwise a new one is written, fenced, written once and read back. One that differs is
//! left in place, never modified, moved or deleted. None is written of a partial state (arch
//! D39) or above the cap. Callers never place one on a state that rests on a seed not yet
//! compared or found to differ (`crate::diffs::rests_on_seed`).

use std::path::PathBuf;

use super::pack::{Ctx, read_snapshot, snapshot_matches};
use super::planned::{Planned, Point};
use super::view::{self, View};
use super::{Fence, Step, fsio_write};
use crate::folder::FolderKey;
use crate::names::{SnapName, hash12};
use crate::snapfile::{self, SnapHeader};
use crate::{StoreAccess, StoreError};

/// Where to place a snapshot: the seq, its record, and the present snapshots there of this
/// project and genesis.
pub(super) struct SnapPlan {
    pub(super) seq: u64,
    tx_hash: String,
    present: Vec<(String, FolderKey, PathBuf)>,
}

impl SnapPlan {
    pub(super) fn new(ctx: &Ctx, v: &View, seq: u64, tx_hash: &str) -> SnapPlan {
        let present = v
            .snaps
            .iter()
            .filter(|s| {
                s.header.seq == seq
                    && s.header.tx_hash == tx_hash
                    && s.header.project_id == ctx.project_id
                    && s.header.genesis_hash == ctx.genesis
            })
            .map(|s| (s.name.to_string(), s.key.clone(), s.path.clone()))
            .collect();
        SnapPlan {
            seq,
            tx_hash: tx_hash.to_string(),
            present,
        }
    }
}

/// What [`place`] did.
pub(super) enum Placed {
    /// A present snapshot holds the state.
    Present(String),
    /// This one was written.
    Written(String),
    /// None: the state is partial, or its snapshot is above the cap.
    Skipped,
}

impl Placed {
    /// The snapshot the seq has now, if any.
    pub(super) fn name(self) -> Option<String> {
        match self {
            Placed::Present(n) | Placed::Written(n) => Some(n),
            Placed::Skipped => None,
        }
    }
}

enum Choice {
    Use(String),
    Write(Box<fin_core::Project>),
    Skip,
}

/// Places the snapshot of `branch` at `sp.seq` through `access` (module docs): the present
/// ones are read without the store and compared with it; the new one is encoded, fenced and
/// written without it. `Err(step)`: not settled (a present one that cannot be read, a write
/// that failed: wait), the lease is lost, or the run was overtaken. `None`: `access` lost the
/// store.
pub(super) fn place<A: StoreAccess, T>(
    access: &mut A,
    planned: &Planned,
    ctx: &Ctx,
    branch: &str,
    sp: SnapPlan,
) -> Result<Option<Result<Placed, Step<T>>>, StoreError> {
    let folder = ctx.folder.clone();
    let reads: Vec<_> = sp
        .present
        .iter()
        .map(|(name, key, path)| (name, path, read_snapshot(folder.as_ref(), key)))
        .collect();
    let seq = sp.seq;
    let chosen = with!(access, |s| -> Result<Result<Choice, Step<T>>, StoreError> {
        if !planned.fresh(s) {
            return Ok(Err(Step::Overtaken));
        }
        let mut unread = None;
        for (name, path, read) in &reads {
            match read {
                Ok(snap) => {
                    if snapshot_matches(s, branch, path, snap)?.is_ok() {
                        return Ok(Ok(Choice::Use((*name).clone())));
                    }
                }
                Err(why) => unread = Some(why.clone()),
            }
        }
        // One that could not be read may hold the state: wait rather than add another.
        if let Some(why) = unread {
            return Ok(Err(Step::Wait(why)));
        }
        // No `.fsnap` of a partial state (arch D39, `crate::partial`): the state at `seq`,
        // which may rest on another basis than the head's.
        if crate::partial::mark_at(&s.conn, branch, seq)?.is_some_and(|m| m.covers(seq)) {
            return Ok(Ok(Choice::Skip));
        }
        Ok(Ok(Choice::Write(Box::new(view::state_at(s, branch, seq)?))))
    })?;
    let project = match chosen {
        Err(step) => return Ok(Some(Err(step))),
        Ok(Choice::Use(name)) => return Ok(Some(Ok(Placed::Present(name)))),
        Ok(Choice::Skip) => return Ok(Some(Ok(Placed::Skipped))),
        Ok(Choice::Write(p)) => p,
    };
    // Without the store: the fence, then the snapshot encoded, hashed and written.
    planned.at(Point::CompactSnapshotWrite);
    let lease_epoch = match planned.check_in(branch, 0) {
        Fence::Held(e) => e,
        Fence::Lost(why) => return Ok(Some(Err(Step::Stopped(why)))),
    };
    let Some((name, bytes, hash)) = encode(ctx, branch, (seq, sp.tx_hash), &project, lease_epoch)
    else {
        return Ok(Some(Ok(Placed::Skipped)));
    };
    let dir = match FolderKey::snapshots(branch) {
        Ok(d) => d,
        Err(e) => return Ok(Some(Err(Step::Wait(e.to_string())))),
    };
    let check = |b: &[u8]| snapfile::decode(b).is_ok_and(|s| s.hash == hash);
    if let Err(why) = fsio_write(folder.as_ref(), &dir, &name, &bytes, &check) {
        return Ok(Some(Err(Step::Wait(why))));
    }
    Ok(Some(Ok(Placed::Written(name))))
}

/// The new snapshot of `project` (the state at `seq`, record `tx_hash`) at `lease_epoch`:
/// its name, bytes and hash, unless it is above the cap (without the store).
pub(super) fn encode(
    ctx: &Ctx,
    branch: &str,
    (seq, tx_hash): (u64, String),
    project: &fin_core::Project,
    lease_epoch: u64,
) -> Option<(String, Vec<u8>, String)> {
    let header = SnapHeader {
        format_version: snapfile::FORMAT_VERSION,
        min_reader_version: snapfile::MIN_READER_VERSION,
        project_id: ctx.project_id.clone(),
        branch: branch.to_string(),
        seq,
        tx_hash,
        model_schema_version: project.schema_version,
        min_model_schema_version: fin_core::upgrade::floor_for(project.schema_version),
        writer_id: ctx.writer_id.clone(),
        epoch: lease_epoch,
        genesis_hash: ctx.genesis.clone(),
    };
    let (bytes, hash) = snapfile::encode(&header, project);
    if bytes.len() as u64 > crate::scan::SNAPSHOT_CAP {
        return None;
    }
    let name = hash12(&hash).and_then(|h| SnapName::new(seq, h))?;
    Some((name.to_string(), bytes, hash))
}
