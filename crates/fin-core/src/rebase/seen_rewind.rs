//! The seen-rev window's states rebuilt from the head ([`rewind`]) and the judgment over them
//! ([`judge_rewinding`]); `seen_judge` has the comparison.

use crate::apply::{ApplyEnv, ApplyMode, apply_owned};
use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind, MemIds};
use crate::model::{Project, SCHEMA_VERSION};
use crate::ops::Op;
use crate::tx::{Diff, Tx};

use super::conflict::{Conflict, Conflicts, reasons};
use super::seen::{SEEN_WINDOW_MAX, Window};
use super::seen_judge::Judge;

/// The window's states from `head` down: each record's inverse (`inverses[i]`, as its apply
/// returned it, in window order) replayed on the state after it gives the state before it, and
/// `f(i, before, after)` is called for each record, the last first. An inverse that does not
/// apply leaves the window unjudgeable: `CONFLICT {reason: SEEN_TOO_OLD}` for `tx_id` (read
/// the branch again), and the state it left half rewound is never handed on.
///
/// The head is copied twice, never per record: both copies are rewound in place, `before` one
/// record ahead of `after`, so each inverse is applied twice (an inverse's apply is a few ops;
/// a copy of a large project is not).
pub fn rewind(
    tx_id: &str,
    head: &Project,
    inverses: &[&[Op]],
    mut f: impl FnMut(usize, &Project, &Project) -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    if inverses.is_empty() {
        return Ok(());
    }
    let (mut before, mut after) = (head.clone(), head.clone());
    for (i, inverse) in inverses.iter().enumerate().rev() {
        let mut ids = LazyIds {
            frame: &after,
            start: None,
            ids: None,
        };
        before = undo(tx_id, before, inverse, &mut ids)?;
        let start = ids.start;
        f(i, &before, &after)?;
        if i > 0 {
            // The same inverse on the same state from the same counters: it applies as it did
            // on `before` (and takes no id when that took none).
            after = undo(tx_id, after, inverse, &mut start.unwrap_or_default())?;
            // Checked in debug builds only: a release build relies on apply being deterministic
            // (the same state and the same counters give the same result).
            debug_assert!(after == before, "an inverse replayed twice differs");
        }
    }
    Ok(())
}

/// `project` with `inverse` replayed on it (Replay mode), in place; `SEEN_TOO_OLD` when it
/// does not apply.
fn undo(
    tx_id: &str,
    project: Project,
    inverse: &[Op],
    ids: &mut dyn IdAlloc,
) -> Result<Project, CoreError> {
    let env = ApplyEnv::default();
    apply_owned(
        project,
        SCHEMA_VERSION,
        inverse,
        ids,
        ApplyMode::Replay,
        env,
    )
    .map(|a| a.project)
    .map_err(|_| too_old(tx_id))
}

/// The ids an inverse replayed on `frame` takes: `MemIds::after(frame)`, counted only when it
/// takes one. An inverse names its entities by their ids, so it seldom does, and the count is
/// a pass over every id of the project.
struct LazyIds<'p> {
    frame: &'p Project,
    /// The counters as `frame` set them, once counted.
    start: Option<MemIds>,
    ids: Option<MemIds>,
}

impl IdAlloc for LazyIds<'_> {
    fn next(&mut self, kind: IdKind) -> String {
        let (frame, start) = (self.frame, &mut self.start);
        self.ids
            .get_or_insert_with(|| start.insert(MemIds::after(frame)).clone())
            .next(kind)
    }
}

/// `CONFLICT {reason: SEEN_TOO_OLD}`: the window cannot be judged.
fn too_old(tx_id: &str) -> CoreError {
    Conflicts::one(Conflict::new(tx_id, 0, reasons::SEEN_TOO_OLD, None)).into()
}

/// [`Judge`] over `window`, its states rebuilt from `head` (the state after its last record)
/// with each record's inverse ([`rewind`]). A window of more than [`SEEN_WINDOW_MAX`] records
/// is `SEEN_TOO_OLD` before anything is judged or rewound.
pub fn judge_rewinding(
    tx: &Tx,
    own: &Diff,
    window: &Window<'_>,
    head: &Project,
    inverses: &[&[Op]],
) -> Result<Option<Conflicts>, CoreError> {
    if window.before.len() + window.after.len() > SEEN_WINDOW_MAX {
        return Err(too_old(&tx.tx_id));
    }
    let mut judge = Judge::new(tx, own, window)?;
    rewind(&tx.tx_id, head, inverses, |i, b, a| judge.step(i, b, a))?;
    judge.finish()
}
