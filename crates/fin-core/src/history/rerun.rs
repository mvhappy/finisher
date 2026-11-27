//! The mode a merge or pick re-runs a copied record in (spec §4.4; plan 4B Decisions 18 and
//! 20; arch D40).

use crate::apply::ApplyMode;
use crate::ops::Op;
use crate::record::{Record, RecordKind};

/// Whether `op` marks a copy of unknown origin as an inverse's: an internal op, or a
/// `caption.setWords`. Clients may send that op since plan 8C (Decision 22), but it is still
/// mostly an inverse (of `caption.setText`, `split`, `merge`), whose times may lie outside the
/// item after a start trim and which a client's checks would refuse; read as internal, as
/// before 8C, a copy of an undo still re-runs, and a copy of a client's resync re-runs with the
/// structural checks. The whole copy runs so, not the `setWords` alone (#728 O2): an undo's
/// other ops may be client ops in an inverse-only shape (a strict or `alone` `item.trim`, a
/// slide's sides) or touch a track locked since, which a client's checks would refuse. No
/// narrower rule is correct (#728, judge 2026-11-26): a record does not say whether its
/// `setWords` was a client's or an inverse's (an inverse carries `source` too; an undo of
/// `caption.setText` is a lone `setWords`), and the checks that would tell (times inside the
/// item, a lock) read the head, not the record. The copy was accepted under its own mode where
/// it was written; the cost, a later lock not honoured, is limited to unknown-root copies.
fn inverse_shaped(op: &Op) -> bool {
    op.is_internal() || matches!(op, Op::CaptionSetWords(_))
}

/// The mode a copy of `r` re-runs in, by `root`, the kind of its origin root when the log
/// holds the root ([`super::origin::Roots::root_kind`]): `Client` for an edit (full client
/// policy); `Internal` for an undo, redo or revert, or a copy of one however many times copied
/// (inverses may remove and restore, name the ids they bring back, and carry inverse-only
/// fields). A copy whose root the log does not hold is `Client` unless one of its ops is
/// internal or a `caption.setWords` ([`inverse_shaped`]).
///
/// `Client` is `ClientSchema8` (arch D40) when the edit is not new input: `r` or its root
/// (`root_schema8`; a copy of one is stamped with the current version) was stored at an older
/// model schema, or `r` is a copy whose root the log does not hold (a recovery's `cherryPick`
/// of a quarantined row, say). Its asset ops may then name the schema-8 file an upcast left
/// (`legacy`, `fp1:`), and its `caption.merge` the `keepSource` the step from 12 wrote (#728),
/// so the copy keeps the source as the original does. A client's own edit is never a copy,
/// and a copy took its ops from a stored record, which a client's rule refused such a file in
/// when it was written at 9.
pub(super) fn rerun_mode(r: &Record, root: Option<RecordKind>, root_schema8: bool) -> ApplyMode {
    let copy = matches!(r.kind, RecordKind::CherryPick | RecordKind::Merge);
    let client = match root.unwrap_or(r.kind) {
        RecordKind::Edit => true,
        RecordKind::CherryPick | RecordKind::Merge => !r.intent.ops.iter().any(inverse_shaped),
        _ => false,
    };
    let schema8 = root_schema8 || r.upcast_from.is_some() || (copy && root.is_none());
    match (client, schema8) {
        (true, true) => ApplyMode::ClientSchema8,
        (true, false) => ApplyMode::Client,
        (false, _) => ApplyMode::Internal,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A cherry-pick record holding `op`.
    fn pick_of(op: serde_json::Value) -> Record {
        serde_json::from_value(json!({
            "txId": "k1", "seq": 1, "kind": "cherryPick", "origin": "u1", "from": "br",
            "schemaVersion": crate::SCHEMA_VERSION, "parentHash": null, "author": "alice",
            "committedAt": 0,
            "intent": {"txId": "k1", "author": "alice", "branch": "main", "baseRev": 0,
                       "schemaVersion": crate::SCHEMA_VERSION, "ops": [op]},
            "resolved": [], "inverse": [], "bindings": {}
        }))
        .unwrap()
    }

    /// A copy whose root the log does not hold re-runs internally when it holds a
    /// `caption.setWords` (client-accepted since 8C, but mostly an inverse whose times may lie
    /// outside the item), as before 8C; a client op alone keeps it a client's.
    #[test]
    fn a_copy_of_unknown_root_holding_set_words_reruns_internally() {
        let set_words = json!({"op": "caption.setWords", "item": "cap1",
                               "words": [{"text": "a", "start": "-1", "end": "1/2"}]});
        assert!(!pick_of(set_words.clone()).intent.ops[0].is_internal());
        assert_eq!(
            rerun_mode(&pick_of(set_words), None, false),
            ApplyMode::Internal
        );
        let text = json!({"op": "caption.setText", "item": "cap1", "text": "a"});
        assert_eq!(
            rerun_mode(&pick_of(text), None, false),
            ApplyMode::ClientSchema8
        );
    }
}
