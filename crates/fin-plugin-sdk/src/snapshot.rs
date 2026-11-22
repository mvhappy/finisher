//! A project snapshot, read with the model this SDK was built with (audit PLUG-1, owner
//! decision D5; plugins first-class spec §3.14).
//!
//! The model's closed enums (asset kinds, item kinds, blend modes, interpolations, …) gain
//! values as the model schema moves on; a bump that adds an op or a member a plugin may need adds
//! a `model:` feature id, never a host-API minor (arch D39, #300). A plugin built against schema
//! N may run on a host serving N+1, so a snapshot can carry a value this build's fin-core cannot
//! decode.
//!
//! Such a snapshot is read by **whole model entities**: each timeline, track, item, asset, bin
//! and caption style is decoded on its own, innermost first, and one that does not decode is set
//! aside whole ([`Snapshot::unknown`]: its JSON pointer and its JSON as sent). An entity is never
//! kept in part (an item with one of its two keyframes, an effect without one of its params) or
//! mapped to a value it does not have. A value that fails outside every entity fails the read
//! (`PLUGIN_PROTOCOL {reason: snapshotVocabulary}`). A snapshot of the SDK's own schema or an
//! older one stays strict: an unknown value there is a broken host (`snapshotJson`).
//!
//! **A partial project is opt-in.** [`Snapshot::project`] refuses one with entities set aside
//! (`snapshotPartial`); [`Snapshot::partial_project`] returns it. In a partial project:
//! - a reference to a set-aside entity (an item's `asset`, a compound's timeline) names nothing;
//! - **positions are not the host's**: a list that lost an entry is shorter, so an index read
//!   from it (for `track.add {index}`, `track.move {index}`, `effect.move {to}`) is off by the
//!   entries set aside before it. [`Snapshot::host_index`] translates a position; an op that
//!   names ids instead of positions needs no translation.

use fin_core::model::{Asset, Bin, CaptionStyle, Item, Project, SCHEMA_VERSION, Timeline, Track};
use fin_plugin_api::protocol::PluginError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::command::protocol;

/// What [`crate::Host::snapshot`] returns: the project as this SDK's fin-core decodes it, and
/// the entities of a newer model it could not.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    project: Project,
    unknown: Vec<SetAside>,
}

/// An entity set aside: `pointer` is a JSON pointer into the snapshot as the host sent it,
/// `value` the entity's JSON there, unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAside {
    pub pointer: String,
    pub value: Value,
}

impl Snapshot {
    /// The project, when nothing was set aside; otherwise `PLUGIN_PROTOCOL {reason:
    /// snapshotPartial, schemaVersion, setAside: [pointer]}` with a fix.
    pub fn project(&self) -> Result<&Project, PluginError> {
        match self.partial_error() {
            None => Ok(&self.project),
            Some(e) => Err(e),
        }
    }

    /// [`Snapshot::project`], by value.
    pub fn into_project(self) -> Result<Project, PluginError> {
        match self.partial_error() {
            None => Ok(self.project),
            Some(e) => Err(e),
        }
    }

    /// The project without the entities set aside (see the module docs for what that means for
    /// references and positions). The same as [`Snapshot::project`] when nothing was.
    pub fn partial_project(&self) -> &Project {
        &self.project
    }

    /// The entities set aside, in document order (an item before the track after it).
    pub fn unknown(&self) -> &[SetAside] {
        &self.unknown
    }

    /// The host's position of the entry at `index` in the partial project's list at `list`, a
    /// JSON pointer in the host's positions (`/timelines/0/tracks`): `index` plus the entries
    /// set aside before it.
    pub fn host_index(&self, list: &str, index: usize) -> usize {
        let aside = |h: usize| {
            let at = format!("{list}/{h}");
            self.unknown.iter().any(|u| u.pointer == at)
        };
        let mut kept = 0;
        let mut h = 0;
        loop {
            if !aside(h) {
                if kept == index {
                    return h;
                }
                kept += 1;
            }
            h += 1;
        }
    }

    fn partial_error(&self) -> Option<PluginError> {
        if self.unknown.is_empty() {
            return None;
        }
        let pointers: Vec<&str> = self.unknown.iter().map(|u| u.pointer.as_str()).collect();
        let mut e = protocol(
            "snapshotPartial",
            format!(
                "the host's model schema {} is newer than this plugin's ({SCHEMA_VERSION}): {} \
                 entities did not decode and were set aside",
                self.project.schema_version,
                pointers.len()
            ),
        )
        .with("schemaVersion", self.project.schema_version)
        .with("setAside", pointers);
        e.fix = Some(
            "rebuild the plugin against this host's SDK, or read `partial_project()` and handle \
             `unknown()`"
                .into(),
        );
        Some(e)
    }
}

/// The joined bytes of `project.snapshot`'s pages.
pub fn read(bytes: &[u8]) -> Result<Snapshot, PluginError> {
    let json = |e: serde_json::Error| {
        protocol("snapshotJson", format!("the snapshot does not decode: {e}"))
    };
    let mut value: Value = serde_json::from_slice(bytes).map_err(json)?;
    match Project::deserialize(&value) {
        Ok(project) => {
            return Ok(Snapshot {
                project,
                unknown: Vec::new(),
            });
        }
        Err(e) if !newer(&value) => return Err(json(e)),
        Err(_) => {}
    }
    let mut unknown = Vec::new();
    map_entries::<Asset>(&mut value, "assets", &mut unknown);
    map_entries::<Bin>(&mut value, "bins", &mut unknown);
    map_entries::<CaptionStyle>(&mut value, "styles", &mut unknown);
    if let Some(Value::Array(timelines)) = value.get_mut("timelines") {
        list_entries(
            timelines,
            "/timelines",
            &mut unknown,
            |tl, at, out| {
                if let Some(Value::Array(tracks)) = tl.get_mut("tracks") {
                    list_entries(
                        tracks,
                        &format!("{at}/tracks"),
                        out,
                        |tr, at, out| {
                            if let Some(Value::Array(items)) = tr.get_mut("items") {
                                list_entries(
                                    items,
                                    &format!("{at}/items"),
                                    out,
                                    |_, _, _| {},
                                    decodes::<Item>,
                                );
                            }
                        },
                        decodes::<Track>,
                    );
                }
            },
            decodes::<Timeline>,
        );
    }
    match Project::deserialize(&value) {
        Ok(project) => Ok(Snapshot { project, unknown }),
        Err(e) => Err(protocol(
            "snapshotVocabulary",
            format!(
                "the snapshot holds a value this SDK's model does not know outside any timeline, \
                 track, item, asset, bin or style: {e}"
            ),
        )
        .with("schemaVersion", value["schemaVersion"].clone())),
    }
}

/// Whether `project` is of a newer model schema than this SDK's fin-core.
fn newer(project: &Value) -> bool {
    project["schemaVersion"]
        .as_u64()
        .is_some_and(|v| v > u64::from(SCHEMA_VERSION))
}

fn decodes<T: DeserializeOwned>(v: &Value) -> bool {
    T::deserialize(v).is_ok()
}

/// Sets aside each entry of the map at `key` that does not decode as `T`.
fn map_entries<T: DeserializeOwned>(project: &mut Value, key: &str, out: &mut Vec<SetAside>) {
    let Some(Value::Object(map)) = project.get_mut(key) else {
        return;
    };
    let bad: Vec<String> = map
        .iter()
        .filter(|(_, v)| !decodes::<T>(v))
        .map(|(k, _)| k.clone())
        .collect();
    for k in bad {
        if let Some(value) = map.remove(&k) {
            out.push(SetAside {
                pointer: format!("/{key}/{}", escape(&k)),
                value,
            });
        }
    }
}

/// Sets aside each entry of `list` (at pointer `at`) that does not decode after its own
/// entities are handled by `inner`: whole, as sent, in place of whatever `inner` set aside in it.
fn list_entries(
    list: &mut Vec<Value>,
    at: &str,
    out: &mut Vec<SetAside>,
    inner: impl Fn(&mut Value, &str, &mut Vec<SetAside>),
    decodes: fn(&Value) -> bool,
) {
    let mut keep = Vec::with_capacity(list.len());
    for (i, entry) in list.iter_mut().enumerate() {
        let here = format!("{at}/{i}");
        let sent = entry.clone();
        let before = out.len();
        inner(entry, &here, out);
        let ok = decodes(entry);
        if !ok {
            out.truncate(before);
            out.push(SetAside {
                pointer: here,
                value: sent,
            });
        }
        keep.push(ok);
    }
    let mut keep = keep.into_iter();
    list.retain(|_| keep.next().unwrap_or(true));
}

/// A key as a JSON pointer token (RFC 6901).
fn escape(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}
