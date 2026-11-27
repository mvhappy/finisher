//! The restart shortcut at open (spec 4 §4.9.3 "Liveness": "S re-takes the branch at once at a
//! fresh epoch when it has unexported rows on it, and otherwise releases it at open").
//!
//! Every record in `leases/` naming this server (its device hash) under another run, not
//! released, is a lease a process of this server data held before this one. Each is attempted
//! once: with the shortcut (`beat.lock` ours, module docs of [`super`]) it is re-taken at once
//! at a fresh epoch through a claim; then it is kept when the branch has unexported rows and
//! released otherwise (a release needs a lease, so "released at open" is the re-take's record
//! marked released). Each claim is above the caller's floor too (the store's `lease_branches`
//! row: an epoch this server used before the restart, U2 stage 3 Task 13b). Without the
//! shortcut the attempt is an ordinary one: the record is judged by its beat like anyone's, and
//! nothing is taken until it is stale.

use std::path::Path;

use super::super::activity::Activity;
use super::super::names::{self, LeaseFile};
use super::super::record::{self, Seen};
use super::super::{BeatLock, LeaseLost, Params};
use super::{BranchContender, BranchLease, Keep};
use crate::fsio;

/// What [`restart`] needs to contend as this server.
pub(crate) struct Restart<'a> {
    pub dot: &'a Path,
    pub project_id: &'a str,
    pub server_id: &'a str,
    pub run: &'a str,
    pub params: &'a Params,
    pub lock: Option<&'a BeatLock>,
    pub keep: Option<Keep>,
}

/// What the restart shortcut asks of its caller (U2 stage 3 Task 13b): each branch's floor and
/// each re-take's epoch, kept or released at once alike, so the caller raises its own floor
/// across restarts for every epoch the shortcut claimed.
pub trait RestartFloor {
    /// The floor of `branch`'s claim (above the branch's segments too); an error claims nothing.
    fn floor(&mut self, branch: &str) -> Result<u64, LeaseLost>;
    /// `branch` was re-taken at `epoch`.
    fn taken(&mut self, branch: &str, epoch: u64);
}

/// No floor beyond the segments, and nothing to note.
pub struct NoFloor;

impl RestartFloor for NoFloor {
    fn floor(&mut self, _branch: &str) -> Result<u64, LeaseLost> {
        Ok(0)
    }
    fn taken(&mut self, _branch: &str, _epoch: u64) {}
}

/// The restart shortcut over every branch (module docs): the leases kept, with their branch.
pub(crate) fn restart(
    r: &Restart<'_>,
    unexported: &mut dyn FnMut(&str) -> bool,
    activity: &mut dyn FnMut(&str) -> Activity,
    floor: &mut dyn RestartFloor,
) -> Vec<(String, BranchLease)> {
    let own = names::own_id(r.project_id, r.server_id);
    let dir = r.dot.join(names::LEASES_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut branches: Vec<String> = entries
        .filter_map(
            |e| match names::parse_leases_entry(e.ok()?.file_name().to_str()?) {
                Some(LeaseFile::Record(b)) => Some(b),
                _ => None,
            },
        )
        .collect();
    branches.sort();
    let mut kept = Vec::new();
    for b in branches {
        let path = dir.join(names::branch_record(&b));
        let ours = matches!(
            record::read_as(&|| fsio::read_uncached_once(&path), record::decode_branch),
            Ok(Seen::Valid(rec)) if rec.server_id == own && rec.run != r.run && !rec.released
        );
        if !ours {
            continue;
        }
        let mut c = BranchContender::new(r.dot, r.project_id, &b, r.server_id, r.params.clone())
            .with_run(r.run)
            .with_activity(&activity(&b));
        if let Some(l) = r.lock {
            c = c.with_beat_lock(l.clone());
        }
        if let Some(k) = &r.keep {
            c = c.keeping_table(k.clone());
        }
        // Above the segments and the caller's floor (the store's `lease_branches` row).
        let mut above = || Ok(floor.floor(&b)?.max(super::segment_floor(r.dot, &b)?));
        let Ok(lease) = c.try_acquire_with(&mut above) else {
            continue;
        };
        floor.taken(&b, lease.epoch());
        if unexported(&b) {
            kept.push((b, lease));
        } else {
            lease.release();
        }
    }
    kept
}
