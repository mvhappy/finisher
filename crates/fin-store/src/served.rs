//! A committed tx as the store's read surfaces return it (arch D39, plan arch-schema9 Task 3
//! point 6): `tx.get` ([`crate::Store::tx_status`]), the log ([`crate::Store::log`]) and the
//! op pages ([`crate::Store::ops_page_at`], [`crate::Store::ops_since_at`]).

use std::borrow::{Borrow, Cow};
use std::ops::Deref;

use fin_core::{CommittedTx, Project};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// A committed tx as a read surface serves it: the decoded [`CommittedTx`] (what Rust code
/// reads, through `Deref`) and, for a record one model version up, its stored `intent` and
/// diff as written. It serializes as a `CommittedTx` whose `tx` and `diff` are those stored
/// values, so an op or a member this Finisher does not know reaches clients as the newer
/// writer wrote it (TS readers skip unknown members, #299). A record at or below this version
/// serializes its decoded value: the current shape, upcast from older ones.
#[derive(Debug, Clone, PartialEq)]
pub struct ServedTx {
    committed: CommittedTx,
    stored: Option<Box<Stored>>,
}

/// A newer record's stored `intent` and diff.
#[derive(Debug, Clone, PartialEq)]
struct Stored {
    tx: Value,
    diff: Value,
}

impl ServedTx {
    /// `committed`, which serves its stored `tx` (`intent`) and `diff` when given.
    pub(crate) fn new(committed: CommittedTx, stored: Option<(Value, Value)>) -> ServedTx {
        ServedTx {
            committed,
            stored: stored.map(|(tx, diff)| Box::new(Stored { tx, diff })),
        }
    }

    /// The decoded tx.
    pub fn into_committed(self) -> CommittedTx {
        self.committed
    }

    /// The stored `intent` JSON this serves for a newer record (`None`: its decoded `tx`).
    pub fn stored_tx(&self) -> Option<&Value> {
        self.stored.as_deref().map(|s| &s.tx)
    }
}

impl From<CommittedTx> for ServedTx {
    fn from(committed: CommittedTx) -> ServedTx {
        ServedTx::new(committed, None)
    }
}

impl Deref for ServedTx {
    type Target = CommittedTx;

    fn deref(&self) -> &CommittedTx {
        &self.committed
    }
}

impl Borrow<CommittedTx> for ServedTx {
    fn borrow(&self) -> &CommittedTx {
        &self.committed
    }
}

impl PartialEq<CommittedTx> for ServedTx {
    fn eq(&self, other: &CommittedTx) -> bool {
        self.committed == *other
    }
}

impl Serialize for ServedTx {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(stored) = &self.stored else {
            return self.committed.serialize(s);
        };
        let mut v = serde_json::to_value(&self.committed).map_err(serde::ser::Error::custom)?;
        v["tx"] = stored.tx.clone();
        v["diff"] = stored.diff.clone();
        v.serialize(s)
    }
}

/// Reads a `CommittedTx` (one this Finisher decodes in full).
impl<'de> Deserialize<'de> for ServedTx {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<ServedTx, D::Error> {
        CommittedTx::deserialize(d).map(ServedTx::from)
    }
}

/// The schema of `CommittedTx`: the wire shape is the same.
impl JsonSchema for ServedTx {
    fn schema_name() -> Cow<'static, str> {
        CommittedTx::schema_name()
    }

    fn schema_id() -> Cow<'static, str> {
        CommittedTx::schema_id()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        CommittedTx::json_schema(generator)
    }

    fn inline_schema() -> bool {
        CommittedTx::inline_schema()
    }
}

/// `project` as a snapshot carries it (arch D39, #637): its JSON with the reader floor under
/// `minModelSchemaVersion` when it is below the version (`fin_core::upgrade::floor_for`),
/// omitted otherwise. The one marking of a stored snapshot row (`db::insert_snapshot_marked`)
/// and of the project `snapshot.get` serves, so the row and the wire cannot drift.
pub fn served_project(project: &Project) -> serde_json::Result<Value> {
    let mut v = serde_json::to_value(project)?;
    if let (Some(floor), Value::Object(map)) =
        (fin_core::upgrade::floor_for(project.schema_version), &mut v)
    {
        map.insert(fin_core::upgrade::SNAPSHOT_FLOOR_KEY.into(), floor.into());
    }
    Ok(v)
}
