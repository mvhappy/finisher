//! A copied record whose file facts the target already holds (arch D40, plan arch-schema9
//! Tasks 11 and 15). The server commits an `asset.hash` when it has hashed a file, and an
//! `asset.update` when it converts a `legacy` asset to a root, on every live branch: two
//! branches then hold the same values from two records of different roots. Re-run, the copy
//! would touch the parameters the target's own record touched (`SAME_PARAM`), and the
//! client's policy refuses a hash the asset has (`unchanged`).
//!
//! A merge or pick judges such a record by the values it leaves, not by who wrote it: when
//! each of its ops is an `asset.hash` or `asset.update` that would leave its asset at the
//! target's head as it is ([`held_by`]), the record is already present. Nothing is copied or
//! committed, so the target's history and undo stay as they were; values that differ still
//! conflict. Its inverse stands in later candidates' steps mirrored by the target record
//! that made the same edit, when there is one ([`same_edits`]), so a later edit of the same
//! asset is judged against neither. An undo, redo or revert of such a record would undo or
//! redo the target's own edit: it is excluded as `UNDOES_TARGET_RECORDS`, as one tied to a
//! target record is ([`held_before`]).

use std::collections::HashSet;

use super::LogRec;
use super::candidates::unit_record_in;
use crate::model::Project;
use crate::ops::Op;
use crate::ops::util::asset_file;
use crate::rebase::Step;

/// Whether `ops` (a record's intent) are all `asset.hash` and `asset.update` ops that would
/// leave their assets in `head` as they are: an `asset.hash` of the asset's fingerprint with
/// the hash it has; an `asset.update` of the asset's kind, moving no pins, whose location,
/// fingerprint, `contentHash` and probe fields are the asset's. False for no ops.
pub(super) fn held_by(head: &Project, ops: &[Op]) -> bool {
    !ops.is_empty()
        && ops.iter().all(|op| match op {
            Op::AssetHash(h) => head.assets.get(&h.id).is_some_and(|a| {
                a.fingerprint == h.fingerprint && a.content_hash == h.content_hash
            }),
            Op::AssetUpdate(u) => {
                u.pins.is_empty()
                    && head
                        .assets
                        .get(&u.id)
                        .is_some_and(|a| a.kind == u.kind && asset_file::updated(a, u) == *a)
            }
            _ => false,
        })
}

/// For each source record (`inv`, the source path inverted), the target step that made the
/// same file edit, if any: the last forward target step (`target`, no mirror either way)
/// whose ops are the record's, for a record of `asset.hash` and `asset.update` ops only.
pub(super) fn same_edits(inv: &[Step], target: &[Step]) -> Vec<Option<usize>> {
    let mut paired = vec![false; target.len()];
    for (q, s) in target.iter().enumerate() {
        if let Some(m) = s.mirror_of {
            paired[m] = true;
            paired[q] = true;
        }
    }
    let file_ops = |ops: &[Op]| {
        !ops.is_empty()
            && ops
                .iter()
                .all(|o| matches!(o, Op::AssetHash(_) | Op::AssetUpdate(_)))
    };
    inv.iter()
        .map(|s| {
            if !file_ops(&s.ops) {
                return None;
            }
            (0..target.len())
                .rev()
                .find(|&q| !paired[q] && !target[q].invert && target[q].ops == s.ops)
        })
        .collect()
}

/// The records of `before` (a source path, oldest first) a merge leaves out as present at
/// `head` (not `present` by origin root, their file edit [`held_by`]), and each undo, redo or
/// revert whose unit holds one of these, which it excludes: what a merge's loop collects by
/// the time it reaches the record after `before`.
pub(super) fn held_before<'a>(
    head: &Project,
    before: &'a [LogRec],
    present: &[bool],
) -> HashSet<&'a str> {
    let mut held = HashSet::new();
    for (j, rec) in before.iter().enumerate() {
        let r = &rec.record;
        if present[j] || !(r.kind.is_content() || r.kind == crate::record::RecordKind::Merge) {
            continue;
        }
        if unit_record_in(&before[..j], r, |t| held.contains(t)).is_some()
            || held_by(head, &r.intent.ops)
        {
            held.insert(r.tx_id.as_str());
        }
    }
    held
}
