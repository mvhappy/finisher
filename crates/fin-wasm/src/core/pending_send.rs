//! What the sender transmits for a pending tx (`send_form`, `mark_sent`): the tx, the
//! snapshot's generation, the generation its `seenRev` was read at, and, for a client one model
//! step ahead of its server (#720), the floor sent in the tx beside its `schemaVersion`.

use fin_core::{SCHEMA_VERSION, Tx};
use serde::Serialize;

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

/// The tx as sent: its own fields in its own order, with the floor after them when set. With no
/// floor these are exactly the tx's bytes, so a server at this build's version gets the form a
/// client before #720 sent, byte for byte.
#[derive(Serialize)]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(rename = "PendingWireTx")
)]
struct WireTx<'a> {
    #[serde(flatten)]
    tx: &'a Tx,
    #[serde(rename = "minSchemaVersion", skip_serializing_if = "Option::is_none")]
    floor: Option<u32>,
}

/// What `sendForm` and `markSent` answer: `tx.commit`'s `tx`, `generation` and `seenGeneration`,
/// sent as they are (every retry the same bytes).
#[derive(Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
struct Wire<'a> {
    tx: WireTx<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(schema_with = "generation_ref"))]
    generation: Option<&'a Generation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(schema_with = "generation_ref"))]
    seen_generation: Option<&'a Generation>,
}

/// The store's `Generation` (fin-store's `export_schema` registers it; this crate cannot name
/// it): the same `{incarnation, n}` as [`Generation`], one definition in the TS contract.
#[cfg(feature = "schema")]
fn generation_ref(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let path = g.settings().definitions_path.clone();
    schemars::json_schema!({ "$ref": format!("#{path}/Generation") })
}

/// `SendForm`'s schema is its wire form's ([`Wire`]), named `PendingSendForm` in the TS contract.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for SendForm {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PendingSendForm".into()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Wire::json_schema(g)
    }
}

impl Serialize for SendForm {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Wire {
            tx: WireTx {
                tx: &self.tx,
                floor: self.floor,
            },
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
