//! What the sender transmits for a pending tx (`send_form`, `mark_sent`): the tx, the
//! snapshot's generation, the generation its `seenRev` was read at, and, for a client one model
//! step ahead of its server (#720), the floor sent in the tx beside its `schemaVersion`.

use fin_core::upgrade::RECORD_FLOOR_KEY;
use fin_core::{SCHEMA_VERSION, Tx};
use serde::Serialize;
use serde::ser::Error as _;

use crate::core::pending::Pending;
use crate::core::session::Generation;

/// What the sender transmits (what `mark_sent` returned): the tx and the snapshot's generation.
/// Serialized as `tx.commit`'s payload fields `{tx, generation?, seenGeneration?}`, `tx`
/// carrying `minSchemaVersion` when [`SendForm::floor`] is set.
#[derive(Debug, Clone, PartialEq)]
pub struct SendForm {
    pub tx: Tx,
    pub generation: Option<Generation>,
    /// The generation `tx.seenRev` was read at (the session's), sent with it (arch D41).
    pub seen_generation: Option<Generation>,
    /// The reader floor sent beside the tx's `schemaVersion` (#720): set when the server is
    /// behind this build and the tx is at this build's version, so the older server judges it
    /// by its strict read ([`crate::core::session::Session::send_floor`]); `None` otherwise, and
    /// the form is what a client at the server's version sends.
    pub floor: Option<u32>,
}

impl SendForm {
    pub(super) fn new(tx: Tx, generation: Option<&Generation>, floor: Option<u32>) -> SendForm {
        let seen_generation = tx.seen_rev.and(generation.cloned());
        let floor = floor.filter(|_| tx.schema_version == SCHEMA_VERSION);
        SendForm {
            tx,
            generation: generation.cloned(),
            seen_generation,
            floor,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Wire<'a> {
    tx: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<&'a Generation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seen_generation: Option<&'a Generation>,
}

impl Serialize for SendForm {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut tx = serde_json::to_value(&self.tx).map_err(S::Error::custom)?;
        if let (Some(floor), serde_json::Value::Object(map)) = (self.floor, &mut tx) {
            map.insert(RECORD_FLOOR_KEY.into(), floor.into());
        }
        Wire {
            tx,
            generation: self.generation.as_ref(),
            seen_generation: self.seen_generation.as_ref(),
        }
        .serialize(s)
    }
}

impl Pending {
    /// The schema version `tx_id` was sent at, while it is sent (a refusal of it may be final,
    /// [`crate::core::session::Session::server_refused`]).
    pub(super) fn sent_schema(&self, tx_id: &str) -> Option<u32> {
        let i = self.find(tx_id)?;
        self.entries[i].frozen.as_ref().map(|tx| tx.schema_version)
    }
}
