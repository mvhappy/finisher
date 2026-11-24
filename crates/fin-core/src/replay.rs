//! Replay of committed history (sub-project 4 spec §2 rule 2, §3.2): a record's `intent` is
//! applied again with its recorded bindings feeding id allocation. Only structural checks run;
//! a rule added later never rejects an existing project.

use std::collections::{BTreeMap, VecDeque};

use serde_json::json;

use crate::apply::{Applier, ApplyEnv, ApplyMode, apply_tx_mode};
use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind, suffix};
use crate::model::{Project, SCHEMA_VERSION};
use crate::ops::Op;
use crate::tx::{Applied, Tx};

/// Hands out a committed transaction's bound ids again, in placeholder (op) order, so replay
/// reproduces the same ids. Never invents an id: a request of the wrong kind or past the end
/// is recorded and reported by [`BoundIds::finished`] being false.
#[derive(Debug, Clone)]
pub struct BoundIds<'a> {
    queue: VecDeque<&'a str>,
    mismatch: bool,
}

impl<'a> BoundIds<'a> {
    /// The ids `bindings` gives the placeholders that `ops` allocate, in op order. A placeholder
    /// without a binding is `UNBOUND_PLACEHOLDER`.
    pub fn new(ops: &[Op], bindings: &'a BTreeMap<String, String>) -> Result<Self, CoreError> {
        // A placeholder is bound by the first op that names it (a later `keyframe.set` of it
        // edits that key).
        let mut seen = std::collections::BTreeSet::new();
        let queue = ops
            .iter()
            .enumerate()
            .filter_map(|(i, op)| op.allocates().map(|p| (i, p)))
            .filter(|(_, p)| seen.insert(*p))
            .map(|(i, p)| {
                bindings.get(p).map(String::as_str).ok_or_else(|| {
                    CoreError::new(
                        "UNBOUND_PLACEHOLDER",
                        format!("placeholder {p} has no recorded binding"),
                    )
                    .with_details(json!({ "placeholder": p, "opIndex": i }))
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(BoundIds {
            queue,
            mismatch: false,
        })
    }

    /// Every bound id was handed out, each for its own kind.
    pub fn finished(&self) -> bool {
        !self.mismatch && self.queue.is_empty()
    }
}

impl IdAlloc for BoundIds<'_> {
    fn next(&mut self, kind: IdKind) -> String {
        match self.queue.pop_front() {
            Some(id) => {
                if suffix(id, kind.prefix()).is_none() {
                    self.mismatch = true;
                }
                id.to_string()
            }
            None => {
                self.mismatch = true;
                String::new()
            }
        }
    }
}

/// `intent` (a committed transaction) applied again to `project` in [`ApplyMode::Replay`],
/// with `bindings` fixing every new id. The result's bindings equal `bindings`.
///
/// Fails only on structural damage, as `REPLAY_FAILED` with `details {txId, cause}`; `cause`
/// is the structural error (`NOT_FOUND`, `DUPLICATE_ID`, `INVALID_ID`, `TRACK_KIND_MISMATCH`,
/// `ASSET_IN_USE`, `CLIP_OVERLAP`, `CLIP_EMPTY`, `CLIP_NEGATIVE`, `INVALID_RANGE` for a
/// non-positive asset or transition duration, `UNBOUND_PLACEHOLDER`, `DUPLICATE_PLACEHOLDER`,
/// `TIME_OVERFLOW`, and 4C's `NOT_ADJACENT`, `OVERWRITE_SPLITS_ITEM`, `SLIDE_BLOCKED`,
/// `MOVE_INTO_ITSELF`, `TRANSITION_INVALID`), or
/// `BINDINGS_MISMATCH` when the recorded bindings are not the ones the intent allocates.
///
/// An intent of a model newer than this code is never damage: it is `NEWER_FORMAT`
/// ([`crate::upgrade::newer_format`], `class: "breaking"`: the intent carries no floor, and this
/// strict path reads nothing it does not know).
pub fn apply_committed(
    project: &Project,
    intent: &Tx,
    bindings: &BTreeMap<String, String>,
) -> Result<Applied, CoreError> {
    if intent.schema_version > SCHEMA_VERSION {
        let v = intent.schema_version;
        return Err(crate::upgrade::newer_format("record", v, v, SCHEMA_VERSION));
    }
    let failed = |cause: CoreError| {
        CoreError::new(
            "REPLAY_FAILED",
            format!(
                "committed tx {} does not replay: {}",
                intent.tx_id, cause.message
            ),
        )
        .with_details(json!({ "txId": intent.tx_id, "cause": cause }))
        .with_fix("the stored history is damaged; restore the project from a backup")
    };
    let mut ids = BoundIds::new(&intent.ops, bindings).map_err(failed)?;
    let applied = apply_tx_mode(project, intent, &mut ids, ApplyMode::Replay).map_err(failed)?;
    if !ids.finished() || applied.bindings != *bindings {
        return Err(failed(
            CoreError::new(
                "BINDINGS_MISMATCH",
                "the recorded bindings are not the ids the transaction allocates",
            )
            .with_details(json!({ "recorded": bindings, "allocated": applied.bindings })),
        ));
    }
    Ok(applied)
}

/// The tolerant replay of a record newer than this code whose floor it meets (arch D39, plan
/// arch-schema9 Task 3), read by [`crate::upgrade::read_record`]: `intent`'s ops (the ones that
/// decoded) apply in order, each with its own recorded bindings; an op that does not apply is
/// skipped, leaving the state as it was before it. The recorded bindings are trusted: no
/// `BINDINGS_MISMATCH` comparison is made. Returns the result and the stored indices of the
/// ops that were skipped, ascending (verify leaves their entries out of a stored diff, as it
/// does the entries of the ops the read dropped).
///
/// `dropped` ([`crate::upgrade::Partial::dropped`]): the stored indices of the ops the read
/// left out. Each op applied is named by its index in the stored record, not in `intent.ops`,
/// so the diff's `op` fields are the newer writer's (verify compares them with its stored
/// diff, and a stream serves them with the stored intent).
///
/// Sound only for an additive step, where a new op writes only new members (the rule in
/// `upgrade::steps`); the caller holds a branch read-only once anything was skipped.
pub fn apply_committed_tolerant(
    project: &Project,
    intent: &Tx,
    bindings: &BTreeMap<String, String>,
    dropped: &[usize],
) -> Result<(Applied, Vec<usize>), CoreError> {
    let start = || -> Result<Applier, CoreError> {
        let mut run = Applier::new(
            project,
            SCHEMA_VERSION,
            ApplyMode::Replay,
            ApplyEnv::default(),
        )?;
        run.reserve(&intent.ops);
        Ok(run)
    };
    let stored = || (0..).filter(|i| dropped.binary_search(i).is_err());
    // Every op applying is the common case: one pass, no state kept per op to go back to.
    let mut run = start()?;
    let whole = intent.ops.iter().zip(stored()).all(|(op, i)| {
        BoundIds::new(std::slice::from_ref(op), bindings)
            .is_ok_and(|mut ids| run.op(i, op, &mut ids).is_ok())
    });
    if whole {
        return Ok((run.finish()?, Vec::new()));
    }
    // Op by op, each that does not apply leaving the state as it was before it.
    let mut run = start()?;
    let mut skipped = Vec::new();
    for (op, i) in intent.ops.iter().zip(stored()) {
        let applied = BoundIds::new(std::slice::from_ref(op), bindings)
            .is_ok_and(|mut ids| run.try_op(i, op, &mut ids));
        if !applied {
            skipped.push(i);
        }
    }
    Ok((run.finish()?, skipped))
}
