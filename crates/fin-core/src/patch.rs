//! Patches (arch D50, #320, design review 2026-11-19 P-1 to P-5): what changed between two
//! states of a project, entity by entity, for a client that keeps an id-indexed copy of the
//! project and does not replay ops (`patches.subscribe`). Not an op: [`between`] compares two
//! states; [`flatten`], [`apply`] and [`unflatten`] are a client's side, here for the tests and
//! for clients built on the core.
//!
//! The entities are assets, bins, styles, timelines, tracks and items, each keyed by its kind
//! and id. A container lists its children as ids, in order, never inline: the project its
//! timelines ([`PatchProject`]), a timeline its tracks, a track its items. What has no entry of
//! its own stays inline in its owner: markers in their timeline, transitions in their track,
//! effects, keyframes, the mask and the link group in their item, font pins in the project.
//! An upsert is the entity's whole value after the change, so a patch applied twice (or to a
//! state that already has some of it) changes nothing more.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::model::{
    Asset, Bin, CaptionStyle, Fonts, Item, Marker, Project, Resolution, Timeline, Track, TrackKind,
    Transition, is_false, is_zero,
};
use crate::record::{Record, RecordKind};
use crate::time::Rational;
use crate::tx::CommittedTx;

/// The kinds of entity a patch upserts or removes, in the order a patch lists them.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum PatchKind {
    Asset,
    Bin,
    Style,
    Timeline,
    Track,
    Item,
}

/// A `Track` without its items (the upsert lists their ids): the same fields, the same JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PatchTrack {
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mute: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub lock: bool,
    /// Decibels.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gain: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<Transition>,
}

/// A `Timeline` without its tracks (the upsert lists their ids): the same fields, the same JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PatchTimeline {
    pub id: String,
    pub name: String,
    // Frame rate in frames per second.
    pub rate: Rational,
    pub resolution: Resolution,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
}

/// The project's own fields: a `Project` without its assets, bins and styles (entities of their
/// own) and with its timelines as ids, the main one first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PatchProject {
    pub id: String,
    pub name: String,
    pub schema_version: u32,
    // The genesis frame rate in frames per second.
    pub rate: Rational,
    pub timelines: Vec<String>,
    #[serde(default, skip_serializing_if = "Fonts::is_empty")]
    pub fonts: Fonts,
    /// The synthetic member of the test-only skew step (#317).
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skew_probe: Option<crate::model::SkewProbe>,
}

/// One entity's whole value after a change, tagged by `kind`. An item names its track, a track
/// its timeline; a track lists its items and a timeline its tracks by id, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Upsert {
    Asset {
        id: String,
        value: Asset,
    },
    Bin {
        id: String,
        value: Bin,
    },
    Style {
        id: String,
        value: CaptionStyle,
    },
    Timeline {
        id: String,
        value: PatchTimeline,
        tracks: Vec<String>,
    },
    Track {
        id: String,
        timeline: String,
        value: PatchTrack,
        items: Vec<String>,
    },
    Item {
        id: String,
        track: String,
        value: Item,
    },
}

impl Upsert {
    pub fn kind(&self) -> PatchKind {
        match self {
            Upsert::Asset { .. } => PatchKind::Asset,
            Upsert::Bin { .. } => PatchKind::Bin,
            Upsert::Style { .. } => PatchKind::Style,
            Upsert::Timeline { .. } => PatchKind::Timeline,
            Upsert::Track { .. } => PatchKind::Track,
            Upsert::Item { .. } => PatchKind::Item,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Upsert::Asset { id, .. }
            | Upsert::Bin { id, .. }
            | Upsert::Style { id, .. }
            | Upsert::Timeline { id, .. }
            | Upsert::Track { id, .. }
            | Upsert::Item { id, .. } => id,
        }
    }
}

/// An entity the change took out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub kind: PatchKind,
    pub id: String,
}

/// What changed between two states ([`between`]): the entities upserted and removed, each in
/// [`PatchKind`] order and then by id, and the project's own part when it changed. Empty parts
/// are omitted from the JSON.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upserts: Vec<Upsert>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removes: Vec<Removed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<PatchProject>,
}

impl Patch {
    /// Whether the patch changes nothing.
    pub fn is_empty(&self) -> bool {
        self.upserts.is_empty() && self.removes.is_empty() && self.project.is_none()
    }
}

/// One committed record as a patch (`patches.subscribe`'s element): `rev` and `txId` let a
/// client match its own commit; `branch` is the branch that holds the record (an ancestor's
/// below a fork, as `CommittedTx.tx.branch`); `kind` is the record's kind, omitted for an
/// `edit`. A `resync` record carries no values: its patch was too large to send, and the
/// client reads `snapshot.get` instead. Empty parts are omitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PatchRecord {
    pub rev: u64,
    pub tx_id: String,
    pub author: String,
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "RecordKind")]
    pub kind: Option<RecordKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upserts: Vec<Upsert>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removes: Vec<Removed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "PatchProject")]
    pub project: Option<PatchProject>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub resync: bool,
}

impl PatchRecord {
    /// The record of `c` carrying `patch`.
    pub fn new(c: &CommittedTx, patch: Patch) -> PatchRecord {
        PatchRecord {
            upserts: patch.upserts,
            removes: patch.removes,
            project: patch.project,
            resync: false,
            ..PatchRecord::resync(c)
        }
    }

    /// The record of `c` without values, telling the client to read `snapshot.get`.
    pub fn resync(c: &CommittedTx) -> PatchRecord {
        PatchRecord {
            rev: c.rev,
            tx_id: c.tx.tx_id.clone(),
            author: c.tx.author.clone(),
            branch: c.tx.branch.clone(),
            kind: c
                .link
                .as_deref()
                .map(|l| l.kind())
                .filter(|k| *k != RecordKind::Edit),
            upserts: Vec::new(),
            removes: Vec::new(),
            project: None,
            resync: true,
        }
    }

    /// The record of the stored `record` carrying `patch` (`None`: a [`PatchRecord::resync`]
    /// record), for a reader that has the record and not its [`CommittedTx`]: the same fields
    /// as [`PatchRecord::new`] gives, with `txId`, `author` and `branch` its intent's and `kind`
    /// its own (the kind of its [`Record::link`]).
    pub fn from_record(record: &Record, patch: Option<Patch>) -> PatchRecord {
        let (resync, patch) = match patch {
            Some(p) => (false, p),
            None => (true, Patch::default()),
        };
        PatchRecord {
            rev: record.seq,
            tx_id: record.intent.tx_id.clone(),
            author: record.intent.author.clone(),
            branch: record.intent.branch.clone(),
            kind: Some(record.kind).filter(|k| *k != RecordKind::Edit),
            upserts: patch.upserts,
            removes: patch.removes,
            project: patch.project,
            resync,
        }
    }

    /// The patch the record carries.
    pub fn patch(&self) -> Patch {
        Patch {
            upserts: self.upserts.clone(),
            removes: self.removes.clone(),
            project: self.project.clone(),
        }
    }
}

/// A project as a client keeps it: its own part and every entity by kind and id, as upserts.
#[derive(Debug, Clone, PartialEq)]
pub struct Flat {
    pub project: PatchProject,
    pub entities: BTreeMap<(PatchKind, String), Upsert>,
}

/// `project`'s own part: what [`flatten`] keeps of it beside the entities.
pub fn own_part(project: &Project) -> PatchProject {
    let Project {
        id,
        name,
        schema_version,
        rate,
        timelines,
        bins: _,
        assets: _,
        styles: _,
        fonts,
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe,
    } = project;
    PatchProject {
        id: id.clone(),
        name: name.clone(),
        schema_version: *schema_version,
        rate: *rate,
        timelines: timelines.iter().map(|t| t.id.clone()).collect(),
        fonts: fonts.clone(),
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe: *skew_probe,
    }
}

/// `project` in its flat form.
pub fn flatten(project: &Project) -> Flat {
    // `own_part` names every field of the project, so a new one does not compile until it is placed.
    let Project {
        timelines,
        bins,
        assets,
        styles,
        ..
    } = project;
    let mut entities = BTreeMap::new();
    let mut put = |u: Upsert| {
        entities.insert((u.kind(), u.id().to_string()), u);
    };
    for (id, value) in assets {
        put(Upsert::Asset {
            id: id.clone(),
            value: value.clone(),
        });
    }
    for (id, value) in bins {
        put(Upsert::Bin {
            id: id.clone(),
            value: value.clone(),
        });
    }
    for (id, value) in styles {
        put(Upsert::Style {
            id: id.clone(),
            value: value.clone(),
        });
    }
    for timeline in timelines {
        let (value, tracks) = split_timeline(timeline);
        put(Upsert::Timeline {
            id: timeline.id.clone(),
            value,
            tracks,
        });
        for track in &timeline.tracks {
            let (value, items) = split_track(track);
            put(Upsert::Track {
                id: track.id.clone(),
                timeline: timeline.id.clone(),
                value,
                items,
            });
            for item in &track.items {
                put(Upsert::Item {
                    id: item.id.clone(),
                    track: track.id.clone(),
                    value: item.clone(),
                });
            }
        }
    }
    Flat {
        project: own_part(project),
        entities,
    }
}

/// The patch that takes `pre` to `post`: [`diff`] of their flat forms.
pub fn between(pre: &Project, post: &Project) -> Patch {
    diff(&flatten(pre), &flatten(post))
}

/// The patch that takes the flat state `pre` to `post`: every entity of `post` that `pre` does
/// not hold with the same value, every entity of `pre` that `post` does not hold, and `post`'s
/// own part when it differs.
pub fn diff(pre: &Flat, post: &Flat) -> Patch {
    Patch {
        upserts: post
            .entities
            .iter()
            .filter(|(k, v)| pre.entities.get(*k) != Some(*v))
            .map(|(_, v)| v.clone())
            .collect(),
        removes: pre
            .entities
            .keys()
            .filter(|k| !post.entities.contains_key(*k))
            .map(|(kind, id)| Removed {
                kind: *kind,
                id: id.clone(),
            })
            .collect(),
        project: (pre.project != post.project).then(|| post.project.clone()),
    }
}

/// Applies `patch` to `flat`: its removes, then its upserts, then its project part.
pub fn apply(flat: &mut Flat, patch: &Patch) {
    for r in &patch.removes {
        flat.entities.remove(&(r.kind, r.id.clone()));
    }
    for u in &patch.upserts {
        flat.entities
            .insert((u.kind(), u.id().to_string()), u.clone());
    }
    if let Some(p) = &patch.project {
        flat.project = p.clone();
    }
}

/// The project `flat` holds. `INVALID_PATCH {kind, id, reason}` when it is not one: a container
/// lists an id it does not hold (`missing`) or one another lists too (`twice`), a child names
/// another container than the one listing it (`parent`), or an entity no container reaches
/// (`orphan`).
pub fn unflatten(flat: &Flat) -> Result<Project, CoreError> {
    let mut reached = BTreeSet::new();
    let mut take = |kind: PatchKind, id: &String| -> Result<&Upsert, CoreError> {
        let key = (kind, id.clone());
        let u = flat
            .entities
            .get(&key)
            .ok_or_else(|| invalid(kind, id, "missing"))?;
        if !reached.insert(key) {
            return Err(invalid(kind, id, "twice"));
        }
        Ok(u)
    };
    let mut timelines = Vec::new();
    for tl_id in &flat.project.timelines {
        let Upsert::Timeline { value, tracks, .. } = take(PatchKind::Timeline, tl_id)? else {
            unreachable!("keyed by kind");
        };
        let mut tl_tracks = Vec::new();
        for t_id in tracks {
            let Upsert::Track {
                timeline,
                value,
                items,
                ..
            } = take(PatchKind::Track, t_id)?
            else {
                unreachable!("keyed by kind");
            };
            if timeline != tl_id {
                return Err(invalid(PatchKind::Track, t_id, "parent"));
            }
            let mut t_items = Vec::new();
            for i_id in items {
                let Upsert::Item { track, value, .. } = take(PatchKind::Item, i_id)? else {
                    unreachable!("keyed by kind");
                };
                if track != t_id {
                    return Err(invalid(PatchKind::Item, i_id, "parent"));
                }
                t_items.push(value.clone());
            }
            tl_tracks.push(join_track(value, t_items));
        }
        timelines.push(join_timeline(value, tl_tracks));
    }
    let (mut assets, mut bins, mut styles) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for (key, u) in &flat.entities {
        match u {
            Upsert::Asset { id, value } => drop(assets.insert(id.clone(), value.clone())),
            Upsert::Bin { id, value } => drop(bins.insert(id.clone(), value.clone())),
            Upsert::Style { id, value } => drop(styles.insert(id.clone(), value.clone())),
            _ if reached.contains(key) => {}
            _ => return Err(invalid(key.0, &key.1, "orphan")),
        }
    }
    let PatchProject {
        id,
        name,
        schema_version,
        rate,
        timelines: _,
        fonts,
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe,
    } = &flat.project;
    Ok(Project {
        id: id.clone(),
        name: name.clone(),
        schema_version: *schema_version,
        rate: *rate,
        timelines,
        bins,
        assets,
        styles,
        fonts: fonts.clone(),
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe: *skew_probe,
    })
}

fn invalid(kind: PatchKind, id: &str, reason: &str) -> CoreError {
    CoreError::new(
        "INVALID_PATCH",
        format!("the patched state is not a project: {kind:?} {id} is {reason}"),
    )
    .with_details(json!({ "kind": kind, "id": id, "reason": reason }))
    .with_fix("read `snapshot.get` and subscribe again from its rev")
}

// The splits and joins destructure every field, so a field added to the model does not compile
// here until the patch carries it.

/// `track` as its upsert holds it: its own fields, and its items by id.
pub fn split_track(track: &Track) -> (PatchTrack, Vec<String>) {
    let Track {
        id,
        kind,
        name,
        mute,
        solo,
        lock,
        gain,
        items,
        transitions,
    } = track;
    let value = PatchTrack {
        id: id.clone(),
        kind: *kind,
        name: name.clone(),
        mute: *mute,
        solo: *solo,
        lock: *lock,
        gain: *gain,
        transitions: transitions.clone(),
    };
    (value, items.iter().map(|i| i.id.clone()).collect())
}

fn join_track(value: &PatchTrack, items: Vec<Item>) -> Track {
    let PatchTrack {
        id,
        kind,
        name,
        mute,
        solo,
        lock,
        gain,
        transitions,
    } = value;
    Track {
        id: id.clone(),
        kind: *kind,
        name: name.clone(),
        mute: *mute,
        solo: *solo,
        lock: *lock,
        gain: *gain,
        items,
        transitions: transitions.clone(),
    }
}

/// `timeline` as its upsert holds it: its own fields, and its tracks by id.
pub fn split_timeline(timeline: &Timeline) -> (PatchTimeline, Vec<String>) {
    let Timeline {
        id,
        name,
        rate,
        resolution,
        markers,
        tracks,
    } = timeline;
    let value = PatchTimeline {
        id: id.clone(),
        name: name.clone(),
        rate: *rate,
        resolution: *resolution,
        markers: markers.clone(),
    };
    (value, tracks.iter().map(|t| t.id.clone()).collect())
}

fn join_timeline(value: &PatchTimeline, tracks: Vec<Track>) -> Timeline {
    let PatchTimeline {
        id,
        name,
        rate,
        resolution,
        markers,
    } = value;
    Timeline {
        id: id.clone(),
        name: name.clone(),
        rate: *rate,
        resolution: *resolution,
        markers: markers.clone(),
        tracks,
    }
}
