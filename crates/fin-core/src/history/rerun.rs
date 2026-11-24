//! The mode a merge or pick re-runs a copied record in (spec §4.4; plan 4B Decisions 18 and
//! 20; arch D40).

use crate::apply::ApplyMode;
use crate::record::{Record, RecordKind};

/// The mode a copy of `r` re-runs in, by `root`, the kind of its origin root when the log
/// holds the root ([`super::origin::Roots::root_kind`]): `Client` for an edit (full client
/// policy); `Internal` for an undo, redo or revert, or a copy of one however many times copied
/// (inverses may remove and restore, name the ids they bring back, and carry inverse-only
/// fields). A copy whose root the log does not hold is `Client` unless one of its ops is
/// internal.
///
/// `Client` is `ClientSchema8` (arch D40) when the edit's file is not new input: `r` or its
/// root (`root_schema8`; a copy of one is stamped 9) was stored at model schema 8 or earlier,
/// or `r` is a copy whose root the log does not hold (a recovery's `cherryPick` of a
/// quarantined row, say). Its asset ops may then name the schema-8 file an upcast left
/// (`legacy`, `fp1:`). A client's own edit is never a copy, and a copy took its ops from a
/// stored record, which a client's rule refused such a file in when it was written at 9.
pub(super) fn rerun_mode(r: &Record, root: Option<RecordKind>, root_schema8: bool) -> ApplyMode {
    let copy = matches!(r.kind, RecordKind::CherryPick | RecordKind::Merge);
    let client = match root.unwrap_or(r.kind) {
        RecordKind::Edit => true,
        RecordKind::CherryPick | RecordKind::Merge => !r.intent.ops.iter().any(|o| o.is_internal()),
        _ => false,
    };
    let schema8 = root_schema8 || r.upcast_from.is_some() || (copy && root.is_none());
    match (client, schema8) {
        (true, true) => ApplyMode::ClientSchema8,
        (true, false) => ApplyMode::Client,
        (false, _) => ApplyMode::Internal,
    }
}
