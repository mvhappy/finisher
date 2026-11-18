//! A project snapshot, read with the model vocabulary this SDK was built with (audit PLUG-1,
//! owner decision D5; plugins first-class spec §3.14).
//!
//! The model's closed enums (asset kinds, item kinds, blend modes, …) gain values as the model
//! schema moves on, and each schema bump takes a host-API minor
//! (`fin_plugin_api::contribution::MODEL_SCHEMAS`). A plugin built against schema N may run on a
//! host serving N+1, so a snapshot can carry a value this build's fin-core cannot decode. Such
//! a snapshot is read tolerantly: every list or map entry that holds an unknown value is set
//! aside whole, with its pointer and its JSON as sent ([`Snapshot::unknown`]), and the rest is
//! decoded as usual. An entity is never mapped to a value it does not have, so a plugin can
//! trust what it reads and see what it skipped; a reference to a set-aside entity (an item's
//! `asset`) then names nothing in [`Snapshot::project`]. A snapshot of the SDK's own schema or
//! an older one stays strict: an unknown value there is a broken host, `snapshotJson`.

use std::ops::Deref;

use fin_core::model::Project;
use fin_plugin_api::protocol::PluginError;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::command::protocol;

mod vocab;

use vocab::Vocab;

/// What [`crate::Host::snapshot`] returns: the project as this SDK's fin-core decodes it, and
/// whatever a newer host sent that it does not know.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub project: Project,
    pub unknown: Vec<SetAside>,
}

impl Deref for Snapshot {
    type Target = Project;

    fn deref(&self) -> &Project {
        &self.project
    }
}

/// An entity set aside: `pointer` is a JSON pointer into the snapshot as the host sent it,
/// `value` the entity's JSON there, unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAside {
    pub pointer: String,
    pub value: Value,
}

/// Decodes `value` as `T` with this build's vocabulary of `T`: the JSON Schema schemars derives
/// for it (`vocab`). Each entry of a list or map that holds a value the vocabulary does not
/// know is taken out and returned as a [`SetAside`], the innermost such entry (an item, not
/// its track); nothing is mapped to a known value. A value that fails outside every list and
/// map is `PLUGIN_PROTOCOL {reason: snapshotVocabulary, pointer, value}`; a value that does not
/// decode for any other reason `{reason: snapshotJson}`.
pub fn decode<T: DeserializeOwned + JsonSchema>(
    mut value: Value,
) -> Result<(T, Vec<SetAside>), PluginError> {
    let vocab = Vocab::new(
        schemars::SchemaGenerator::default()
            .into_root_schema_for::<T>()
            .to_value(),
    );
    let mut unknown = Vec::new();
    vocab.prune(&mut value, vocab.root(), "", &mut unknown, 0);
    match T::deserialize(&value) {
        Ok(t) => Ok((t, unknown)),
        Err(e) => Err(match vocab.first_mismatch(&value, vocab.root(), "", 0) {
            Some((pointer, bad)) if !pointer.is_empty() => protocol(
                "snapshotVocabulary",
                format!("{pointer} holds a value this SDK's model does not know: {e}"),
            )
            .with("pointer", pointer)
            .with("value", bad),
            _ => protocol("snapshotJson", format!("the snapshot does not decode: {e}")),
        }),
    }
}

/// The joined bytes of `project.snapshot`'s pages.
pub(crate) fn read(bytes: &[u8]) -> Result<Snapshot, PluginError> {
    let json = |e: serde_json::Error| {
        protocol("snapshotJson", format!("the snapshot does not decode: {e}"))
    };
    let value: Value = serde_json::from_slice(bytes).map_err(json)?;
    match Project::deserialize(&value) {
        Ok(project) => Ok(Snapshot {
            project,
            unknown: Vec::new(),
        }),
        Err(e) if !newer(&value) => Err(json(e)),
        Err(_) => {
            let (project, unknown) = decode::<Project>(value)?;
            Ok(Snapshot { project, unknown })
        }
    }
}

/// Whether `project` is of a newer model schema than this SDK's fin-core.
fn newer(project: &Value) -> bool {
    project["schemaVersion"]
        .as_u64()
        .is_some_and(|v| v > u64::from(fin_core::model::SCHEMA_VERSION))
}
