//! The mode a merge or pick re-runs a copied record in (spec §4.4; plan 4B Decisions 18 and
//! 20; arch D40).

use crate::apply::ApplyMode;
use crate::ops::Op;
use crate::record::{Record, RecordKind};

/// The mode a copy of `r` re-runs in, by `root`, the kind of its origin root when the log
/// holds the root ([`super::origin::Roots::root_kind`]): `Client` for an edit (full client
/// policy); `Internal` for an undo, redo or revert, or a copy of one however many times copied
/// (inverses may remove and restore, name the ids they bring back, and carry inverse-only
/// fields). A copy of unknown origin (its root is not in the log, or is itself a copy) is
/// `Client` unless one of its ops is internal.
///
/// `Client` is `ClientSchema8` (arch D40) when the edit's ops are not new input: `r` or its
/// root (`root_schema8`; a copy of one is stamped 9) was stored at model schema 8 or earlier,
/// or `r` is a copy of unknown origin (a recovery's `cherryPick` of a quarantined row, say).
/// Its asset ops may then name the schema-8 file an upcast left (`legacy`, `fp1:`), and its
/// `caption.setWords` is judged as an inverse's (#728 O2): clients may send that op since plan
/// 8C (Decision 22), but it is mostly an inverse (of `caption.setText`, `split`, `merge`)
/// whose times may lie outside the item after a start trim, so a copy of an undo still
/// re-runs, while the copy's other ops keep the client's checks. A client's own edit is never
/// a copy, and a copy took its ops from a stored record, which a client's rule refused such a
/// file or word in when it was written at 9.
pub(super) fn rerun_mode(r: &Record, root: Option<RecordKind>, root_schema8: bool) -> ApplyMode {
    let unknown = matches!(
        root.unwrap_or(r.kind),
        RecordKind::CherryPick | RecordKind::Merge
    );
    let client = match root.unwrap_or(r.kind) {
        RecordKind::Edit => true,
        RecordKind::CherryPick | RecordKind::Merge => !r.intent.ops.iter().any(Op::is_internal),
        _ => false,
    };
    let schema8 = root_schema8 || r.upcast_from.is_some() || unknown;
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

    /// A copy whose root the log does not hold re-runs as a stored client record when it holds
    /// a `caption.setWords` (client-accepted since 8C; the apply judges that op alone as an
    /// inverse's, #728 O2), as it does with a client op alone; an internal op makes it
    /// internal.
    #[test]
    fn a_copy_of_unknown_root_holding_set_words_reruns_as_a_stored_client_record() {
        let set_words = json!({"op": "caption.setWords", "item": "cap1",
                               "words": [{"text": "a", "start": "-1", "end": "1/2"}]});
        assert!(!pick_of(set_words.clone()).intent.ops[0].is_internal());
        assert_eq!(
            rerun_mode(&pick_of(set_words), None, false),
            ApplyMode::ClientSchema8
        );
        let text = json!({"op": "caption.setText", "item": "cap1", "text": "a"});
        assert_eq!(
            rerun_mode(&pick_of(text), None, false),
            ApplyMode::ClientSchema8
        );
    }
}
