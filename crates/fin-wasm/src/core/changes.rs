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
//!   entity, so nothing depends on a diff naming every entity of this shape (a marker is inline
//!   in its timeline, a transition in its track, an effect or a link in its item; a container
//!   lists its children's ids). The diff gives the shifts only, and an item is left to them just
//!   when they take its old value to its new one; any other item is named.
//! - **Whose shifts.** A record with nothing pending before or after it gives its diff's; a
//!   proposal gives its own ops'. Any other change of the queue (a rebase, a withdrawal, a
//!   refusal, a new measurer) names each item it moved. A record that resolves its prediction
//!   as drawn changes nothing and reports nothing.
//! - **Cost.** Nothing is compared or kept until the first take, so a client that never takes
//!   (the player alone) pays nothing. After it, a change costs one pass over both states here,
//!   and a change of the queue one copy of the state drawn before it.

use std::collections::{BTreeMap, BTreeSet};

use fin_core::patch::{self, PatchKind, PatchProject, PatchTimeline, PatchTrack, Upsert};
use fin_core::{Asset, Bin, CaptionStyle, CoreError, Item, Project, Rational, Shift};
#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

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

/// What changed since the last take, as it is gathered.
#[derive(Debug)]
pub(super) struct Tracker {
    /// Nothing the client holds is known: nothing is gathered until it takes.
    all: bool,
    project: bool,
    changed: BTreeSet<(PatchKind, String)>,
    shifts: Vec<TrackShift>,
}

impl Default for Tracker {
    fn default() -> Tracker {
        Tracker {
            all: true,
            project: false,
            changed: BTreeSet::new(),
            shifts: Vec::new(),
        }
    }
}

impl Tracker {
    /// The state went from `old` to `new`, `shifts` being the ones that may explain its moves.
    fn note(&mut self, old: &Project, new: &Project, shifts: &[Shift]) {
        if self.all || std::ptr::eq(old, new) {
            return;
        }
        self.project |= patch::own_part(old) != patch::own_part(new);
        let (a, b) = (index(old), index(new));
        let mut name = |key: &Key<'_>| self.changed.insert((key.0, key.1.to_string()));
        for (key, was) in &a {
            if b.get(key).is_none_or(|is| !was.stands(is, shifts)) {
                name(key);
            }
        }
        b.keys().filter(|k| !a.contains_key(*k)).for_each(|k| {
            name(k);
        });
        self.shifts.extend(shifts.iter().map(|s| TrackShift {
            track: s.track.clone(),
            from: s.from,
            by: s.by,
        }));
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
        for (kind, id) in taken.changed {
            changed.of(kind).push(id);
        }
        Changes {
            all: taken.all,
            project: taken.project,
            changed,
            shifts: taken.shifts,
        }
    }
}

/// `ids_json` as ids by kind; `INVALID_FORMAT` when it does not decode.
pub fn ids(ids_json: &str) -> Result<Ids, CoreError> {
    serde_json::from_str(ids_json).map_err(|e| {
        CoreError::new("INVALID_FORMAT", format!("the ids do not decode: {e}"))
            .with_details(json!({ "what": "ids", "reason": e.to_string() }))
            .with_fix("pass ids by kind, as takeChanges gives them in `changed`")
    })
}

type Key<'a> = (PatchKind, &'a str);

/// One entity of a project as its upsert holds it, borrowed where the project holds it so.
#[derive(PartialEq)]
enum Entity<'a> {
    Asset(&'a Asset),
    Bin(&'a Bin),
    Style(&'a CaptionStyle),
    Timeline(PatchTimeline, Vec<String>),
    /// Its timeline first.
    Track(&'a str, PatchTrack, Vec<String>),
    /// Its track first.
    Item(&'a str, &'a Item),
}

impl Entity<'_> {
    /// Whether a store holding `self` holds `is` once it applied `shifts`: an item where the
    /// shifts of its track take its start to the new one and nothing else differs, any other
    /// entity when it is equal.
    fn stands(&self, is: &Entity<'_>, shifts: &[Shift]) -> bool {
        let (Entity::Item(track, was), Entity::Item(on, now)) = (self, is) else {
            return self == is;
        };
        let moved = shifts
            .iter()
            .filter(|s| s.track == *track)
            .try_fold(was.start, |at, s| {
                if at >= s.from {
                    at.checked_add(s.by).ok()
                } else {
                    Some(at)
                }
            });
        let Item {
            id,
            start,
            duration,
            body,
            common,
        } = now;
        track == on
            && moved == Some(*start)
            && (id, duration, body, common) == (&was.id, &was.duration, &was.body, &was.common)
    }

    fn upsert(&self, id: &str) -> Upsert {
        let id = id.to_string();
        match self {
            Entity::Asset(value) => Upsert::Asset {
                id,
                value: (*value).clone(),
            },
            Entity::Bin(value) => Upsert::Bin {
                id,
                value: (*value).clone(),
            },
            Entity::Style(value) => Upsert::Style {
                id,
                value: (*value).clone(),
            },
            Entity::Timeline(value, tracks) => Upsert::Timeline {
                id,
                value: value.clone(),
                tracks: tracks.clone(),
            },
            Entity::Track(timeline, value, items) => Upsert::Track {
                id,
                timeline: (*timeline).to_string(),
                value: value.clone(),
                items: items.clone(),
            },
            Entity::Item(track, value) => Upsert::Item {
                id,
                track: (*track).to_string(),
                value: (*value).clone(),
            },
        }
    }
}

/// Every entity of `project` by kind and id: [`patch::flatten`]'s entities, without their copies.
fn index(project: &Project) -> BTreeMap<Key<'_>, Entity<'_>> {
    let mut all = BTreeMap::new();
    for (id, value) in &project.assets {
        all.insert((PatchKind::Asset, id.as_str()), Entity::Asset(value));
    }
    for (id, value) in &project.bins {
        all.insert((PatchKind::Bin, id.as_str()), Entity::Bin(value));
    }
    for (id, value) in &project.styles {
        all.insert((PatchKind::Style, id.as_str()), Entity::Style(value));
    }
    for timeline in &project.timelines {
        let (value, tracks) = patch::split_timeline(timeline);
        let key = (PatchKind::Timeline, timeline.id.as_str());
        all.insert(key, Entity::Timeline(value, tracks));
        for track in &timeline.tracks {
            let (value, items) = patch::split_track(track);
            let key = (PatchKind::Track, track.id.as_str());
            all.insert(key, Entity::Track(&timeline.id, value, items));
            for item in &track.items {
                let key = (PatchKind::Item, item.id.as_str());
                all.insert(key, Entity::Item(&track.id, item));
            }
        }
    }
    all
}

impl Session {
    /// The state the queue draws now, when a change of the queue is about to replace it and a
    /// client follows the changes: what [`Session::redrawn`] and [`Session::recorded`] compare.
    pub(super) fn was(&self) -> Option<Project> {
        if self.reads.all {
            return None;
        }
        self.pending.speculative().cloned()
    }

    /// [`Session::redraw`] after a change of the queue over the same committed state, `was`
    /// drawn before it; a proposal's own shifts explain its moves.
    pub(super) fn redrawn(&mut self, was: Option<Project>) {
        self.redraw();
        let shifts = std::mem::take(&mut self.pending.proposed);
        let old = was.as_ref().unwrap_or(&self.project);
        let new = self.pending.speculative().unwrap_or(&self.project);
        self.reads.note(old, new, &shifts);
    }

    /// After a record whose diff has `shifts`: the committed state was `before`, and `was` was
    /// drawn over it. The shifts explain the moves only while nothing is pending.
    pub(super) fn recorded(&mut self, was: Option<Project>, before: &Project, shifts: &[Shift]) {
        let plain = was.is_none() && self.pending.speculative().is_none();
        let old = was.as_ref().unwrap_or(before);
        let new = self.pending.speculative().unwrap_or(&self.project);
        self.reads.note(old, new, if plain { shifts } else { &[] });
    }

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
    /// gives nothing.
    pub fn entities_by_ids(&self, ids: &Ids) -> Entities {
        let all = index(self.speculative());
        Entities {
            project: patch::own_part(self.speculative()),
            entities: ids
                .iter()
                .filter_map(|(kind, id)| Some(all.get(&(kind, id))?.upsert(id)))
                .collect(),
        }
    }
}
