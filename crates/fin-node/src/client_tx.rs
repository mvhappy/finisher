//! A client's transaction once [`crate::tx_input`] has read it, and the apply-time mapping of
//! its refusals (#720). Free of napi, so the `commit_overhead` example includes it by path
//! with `commit_log.rs` (#795).

use fin_core::{CoreError, Tx};

/// A client's transaction as read by [`crate::tx_input::parse_tx`]: `ahead`, the client's own
/// model version when it was one additive step ahead and restamped to this server's (#720),
/// for [`at_apply`].
pub(crate) struct ClientTx {
    pub tx: Tx,
    pub ahead: Option<u32>,
}

/// An apply-time refusal of an edit from a client `ahead` of this server: one that depends on
/// this model's specs alone (marked `specOnly` at its source, `fin_core::upgrade::SPEC_ONLY_CODES`:
/// a path or effect kind with no spec, an enum value or a bound beyond the spec) is
/// `EDIT_TOO_NEW` with the path (`fin_core::upgrade::too_new_at_apply`); anything else, and any
/// refusal of an edit at this server's version, is as it was.
pub(crate) fn at_apply(ahead: Option<u32>, e: CoreError) -> CoreError {
    match ahead {
        Some(client) => fin_core::upgrade::too_new_at_apply(client, e),
        None => e,
    }
}
