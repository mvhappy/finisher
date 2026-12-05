//! Reads for a client store (sub-project 9 Task 6): the project as a store keeps it, entity by
//! entity ([`fin_core::patch`]'s flat form), and what changed in it since the store last asked.
//!
//! - **The state read** is the speculative one ([`Session::speculative`]): the committed state
//!   with the pending txs drawn. A drag's overlays are in frames only, never here.
//! - **The protocol.** [`Session::take_changes`] names the entities to read again
//!   ([`Session::entities_by_ids`]; one that does not come back is gone) and the shifts to apply,
//!   in order, to every other item the store holds: an item on `track` starting at or after
//!   `from` moves by `by`. A ripple over 5,000 items is so one shift, not 5,000 reads. `project`
//!   says the project's own part changed (every read carries it). `all` says to read everything
//!   ([`Session::entities`]): the first take of a session, which is what a resync makes, or more
//!   than [`CHANGES_MAX`] entries since the last take.
//! - **Exact by comparison.** Each change of the state is the two states compared entity by
//!   entity ([`crate::core::changes_compare`]), so nothing depends on a diff naming every entity
//!   of this shape (a marker is inline in its timeline, a transition in its track, an effect or a
//!   link in its item; a container lists its children's ids). An item is left to the shifts just
//!   when they take its old value to its new one; any other item is named.
//! - **Whose shifts.** The comparison is offered the shifts that may explain the moves
//!   ([`crate::core::changes_trail`]): a record's, a proposal's own, and those of a pending tx
//!   that is withdrawn, refused or dropped, undone. It takes them only when they explain more
//!   than they name.
//! - **Cost.** Nothing is compared or kept until the first take, so a client that never takes
//!   (the player alone) pays nothing. After it, a change of the state costs one walk of both
//!   states that copies nothing of either but the ids it names, and a read by ids costs what it
//!   returns: each change keeps where the entities it names are, and the read looks there.

use std::collections::{BTreeMap, HashMap};

use fin_core::patch::{self, PatchKind, PatchProject, Upsert};
use fin_core::{CoreError, Item, Project, Rational, Timeline, Track};
#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::changes_compare::compare;
use crate::core::session::Session;

/// The most changed ids and shifts kept between two takes; past it the next take is `all`.
pub const CHANGES_MAX: usize = 4096;

/// Entity ids by kind: the entities a take of the session's changes names, and the ones to read.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SessionIds"))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ids {
    pub asset: Vec<String>,
    pub bin: Vec<String>,
    pub style: Vec<String>,
    pub timeline: Vec<String>,
    pub track: Vec<String>,
    pub item: Vec<String>,
}

impl Ids {
    /// The ids of `kind`.
    pub fn of(&mut self, kind: PatchKind) -> &mut Vec<String> {
        match kind {
            PatchKind::Asset => &mut self.asset,
            PatchKind::Bin => &mut self.bin,
            PatchKind::Style => &mut self.style,
            PatchKind::Timeline => &mut self.timeline,
            PatchKind::Track => &mut self.track,
            PatchKind::Item => &mut self.item,
        }
    }

    /// Every id with its kind, in [`PatchKind`] order.
    pub fn iter(&self) -> impl Iterator<Item = (PatchKind, &str)> {
        [
            (PatchKind::Asset, &self.asset),
            (PatchKind::Bin, &self.bin),
            (PatchKind::Style, &self.style),
            (PatchKind::Timeline, &self.timeline),
            (PatchKind::Track, &self.track),
            (PatchKind::Item, &self.item),
        ]
        .into_iter()
        .flat_map(|(kind, ids)| ids.iter().map(move |id| (kind, id.as_str())))
    }
}

/// The ids [`Session::entities_by_ids`] is asked for, by kind: a kind left out names none, so
/// what a take gives in `changed` ([`Ids`]) is one as it is.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SessionIdsToRead"))]
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct IdsToRead {
    pub asset: Vec<String>,
    pub bin: Vec<String>,
    pub style: Vec<String>,
    pub timeline: Vec<String>,
    pub track: Vec<String>,
    pub item: Vec<String>,
}

/// Every item on `track` starting at or after `from` moved by `by`, unless the take names it.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SessionShift"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackShift {
    pub track: String,
    pub from: Rational,
    pub by: Rational,
}

/// What changed in the session's state since a client store last took its changes.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SessionChanges"))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Read everything; the other fields are empty.
    pub all: bool,
    /// The project's own part changed.
    pub project: bool,
    /// The entities to read again; one that is not read back is gone.
    pub changed: Ids,
    /// The shifts of every other item, in order.
    pub shifts: Vec<TrackShift>,
}

/// The project's own part and entities of it, by kind (asset, bin, style, timeline, track, item)
/// and then by id.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SessionEntities"))]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entities {
    pub project: PatchProject,
    pub entities: Vec<Upsert>,
}

/// Where a state holds a timeline, a track or an item: the timeline's index in the project, the
/// track's in it and the item's on that track (zero where the entity has none).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Place {
    pub(super) timeline: usize,
    pub(super) track: usize,
    pub(super) item: usize,
}

/// The entities named, each with where the state held it when it was named last (`None`: it
/// held none; an asset, a bin or a style has no place, the project keeps them by id).
type Named = BTreeMap<(PatchKind, String), Option<Place>>;

/// What changed since the last take, as it is gathered.
#[derive(Debug)]
pub(super) struct Tracker {
    /// Nothing the client holds is known: nothing is gathered until it takes.
    all: bool,
    project: bool,
    changed: Named,
    shifts: Vec<TrackShift>,
    /// What the last take named: where [`Session::entities_by_ids`] looks for it.
    taken: Named,
}

impl Default for Tracker {
    fn default() -> Tracker {
        Tracker {
            all: true,
            project: false,
            changed: Named::new(),
            shifts: Vec::new(),
            taken: Named::new(),
        }
    }
}

impl Tracker {
    /// The state went from `old` to `new`, `offered` being the shifts that may explain its moves.
    pub(super) fn note(&mut self, old: &Project, new: &Project, offered: &[TrackShift]) {
        if self.all || std::ptr::eq(old, new) {
            return;
        }
        self.project |= !patch::same_own_part(old, new);
        let changed = &mut self.changed;
        let shifts = compare(old, new, offered, &mut |kind, id, at| {
            changed.insert((kind, id.to_string()), at);
        });
        self.shifts.extend(shifts);
        if self.changed.len() + self.shifts.len() > CHANGES_MAX {
            *self = Tracker::default();
        }
    }

    fn take(&mut self) -> Changes {
        let taken = std::mem::replace(
            self,
            Tracker {
                all: false,
                ..Tracker::default()
            },
        );
        let mut changed = Ids::default();
        for (kind, id) in taken.changed.keys() {
            changed.of(*kind).push(id.clone());
        }
        self.taken = taken.changed;
        Changes {
            all: taken.all,
            project: taken.project,
            changed,
            shifts: taken.shifts,
        }
    }

    /// Where the entity was when a change named it last, if one did since the take before the
    /// last: `Some(None)` when the state held none then.
    fn place(&self, kind: PatchKind, id: &str) -> Option<Option<Place>> {
        let key = (kind, id.to_string());
        self.changed
            .get(&key)
            .or_else(|| self.taken.get(&key))
            .copied()
    }
}

/// `ids_json` (an [`IdsToRead`]) as ids by kind, a kind it leaves out having none;
/// `INVALID_FORMAT` when it does not decode.
pub fn ids(ids_json: &str) -> Result<Ids, CoreError> {
    // An object only: a struct would decode from a list of its fields too.
    let read = serde_json::from_str::<serde_json::Map<String, Value>>(ids_json)
        .and_then(|kinds| IdsToRead::deserialize(Value::Object(kinds)))
        .map_err(|e| {
            CoreError::new("INVALID_FORMAT", format!("the ids do not decode: {e}"))
                .with_details(json!({ "what": "ids", "reason": e.to_string() }))
                .with_fix("pass ids by kind, as takeChanges gives them in `changed`")
        })?;
    let IdsToRead {
        asset,
        bin,
        style,
        timeline,
        track,
        item,
    } = read;
    Ok(Ids {
        asset,
        bin,
        style,
        timeline,
        track,
        item,
    })
}

fn timeline_upsert(timeline: &Timeline) -> Upsert {
    let (value, tracks) = patch::split_timeline(timeline);
    Upsert::Timeline {
        id: timeline.id.clone(),
        value,
        tracks,
    }
}

fn track_upsert(timeline: &Timeline, track: &Track) -> Upsert {
    let (value, items) = patch::split_track(track);
    Upsert::Track {
        id: track.id.clone(),
        timeline: timeline.id.clone(),
        value,
        items,
    }
}

fn item_upsert(track: &Track, item: &Item) -> Upsert {
    Upsert::Item {
        id: item.id.clone(),
        track: track.id.clone(),
        value: item.clone(),
    }
}

/// The timeline, track or item `id` when `project` holds it at `at`.
fn held_at(project: &Project, kind: PatchKind, id: &str, at: Place) -> Option<Upsert> {
    let timeline = project.timelines.get(at.timeline)?;
    if kind == PatchKind::Timeline {
        return (timeline.id == id).then(|| timeline_upsert(timeline));
    }
    let track = timeline.tracks.get(at.track)?;
    if kind == PatchKind::Track {
        return (track.id == id).then(|| track_upsert(timeline, track));
    }
    let item = track.items.get(at.item)?;
    (item.id == id).then(|| item_upsert(track, item))
}

/// Fills `found` with the timelines, tracks and items `sought` names (each with its index in
/// `found`), by one walk of `project`: of its items only when an item is sought.
fn search(project: &Project, sought: &[(usize, PatchKind, &str)], found: &mut [Option<Upsert>]) {
    let mut want: HashMap<(PatchKind, &str), Vec<usize>> = HashMap::new();
    for (n, kind, id) in sought {
        want.entry((*kind, *id)).or_default().push(*n);
    }
    let items = sought.iter().any(|(_, kind, _)| *kind == PatchKind::Item);
    let mut put = |kind: PatchKind, id: &str, upsert: &dyn Fn() -> Upsert| {
        for n in want.get(&(kind, id)).into_iter().flatten() {
            found[*n] = Some(upsert());
        }
    };
    for timeline in &project.timelines {
        put(PatchKind::Timeline, &timeline.id, &|| {
            timeline_upsert(timeline)
        });
        for track in &timeline.tracks {
            put(PatchKind::Track, &track.id, &|| {
                track_upsert(timeline, track)
            });
            for item in track.items.iter().filter(|_| items) {
                put(PatchKind::Item, &item.id, &|| item_upsert(track, item));
            }
        }
    }
}

impl Session {
    /// What changed in the state the reads give since the last call (module docs).
    pub fn take_changes(&mut self) -> Changes {
        self.reads.take()
    }

    /// The project's own part and every entity.
    pub fn entities(&self) -> Entities {
        let flat = patch::flatten(self.speculative());
        Entities {
            project: flat.project,
            entities: flat.entities.into_values().collect(),
        }
    }

    /// The project's own part and the entities `ids` names, in its order; an id nothing holds
    /// gives nothing. An entity a change named since the take before the last is read where
    /// that change found it (or not at all, when it found it gone); any other timeline, track or
    /// item, and one that moved since, by one walk of the project.
    ///
    /// The walk is the cost of a stale place: one pass over the project (over its items only
    /// when an item is sought) for the whole call, however many ids it serves. A place is stale
    /// when a change after the one that named the entity moved its index without naming it
    /// again (it inserts or removes an item before it on its track, say) and the read comes
    /// after both. A store that takes and reads after every apply reads each id where its one
    /// change found it, and never walks for a place.
    pub fn entities_by_ids(&self, ids: &Ids) -> Entities {
        let project = self.speculative();
        let mut found = Vec::new();
        let mut sought = Vec::new();
        for (kind, id) in ids.iter() {
            let id_of = || id.to_string();
            let by_key = match kind {
                PatchKind::Asset => project.assets.get(id).map(|v| Upsert::Asset {
                    id: id_of(),
                    value: v.clone(),
                }),
                PatchKind::Bin => project.bins.get(id).map(|v| Upsert::Bin {
                    id: id_of(),
                    value: v.clone(),
                }),
                PatchKind::Style => project.styles.get(id).map(|v| Upsert::Style {
                    id: id_of(),
                    value: v.clone(),
                }),
                PatchKind::Timeline | PatchKind::Track | PatchKind::Item => {
                    let held = match self.reads.place(kind, id) {
                        Some(None) => continue,
                        Some(Some(at)) => held_at(project, kind, id, at),
                        _ => None,
                    };
                    if held.is_none() {
                        sought.push((found.len(), kind, id));
                    }
                    held
                }
            };
            found.push(by_key);
        }
        if !sought.is_empty() {
            search(project, &sought, &mut found);
        }
        Entities {
            project: patch::own_part(project),
            entities: found.into_iter().flatten().collect(),
        }
    }
}
