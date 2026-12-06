//! Two states compared entity by entity, for [`crate::core::changes`]: what a store that holds
//! the first must read again to hold the second, and the shifts that move the rest.
//!
//! - **No copy.** Both states are walked as the session holds them and nothing of either is
//!   built: a track's and a timeline's own fields are compared in place
//!   ([`patch::same_track_part`], [`patch::same_timeline_part`]), an item with its counterpart.
//! - **Items are paired in order.** Two states of a track mostly list the same items in the same
//!   order, so the two lists are walked together; at an item only one of them holds, the walk
//!   looks [`LOOK`] items ahead for the next pair. What it does not pair so (a track reordered,
//!   an item moved to another track) is paired by id afterwards.
//! - **Shifts are offered, never trusted.** An item that is the same but for its start is named
//!   unless the offered shifts take its old start to its new one. They are used only when they
//!   leave fewer items to name than no shift would, so a shift that explains nothing (a record
//!   resolving a prediction drawn already) names nothing.

use std::collections::{BTreeMap, HashMap};

use fin_core::patch::{self, PatchKind};
use fin_core::{Item, Project, Rational, Timeline, Track};

use crate::core::changes::{Place, TrackShift};

/// How far from an item only one state holds the walk of a track looks for the next pair.
const LOOK: usize = 64;

/// Names an entity to read again: its kind and id, and where the new state holds it (`None`:
/// it does not).
type Name<'n> = &'n mut dyn FnMut(PatchKind, &str, Option<Place>);

/// An item both states hold on the same track, the same but perhaps for its start.
struct Kept<'a> {
    track: &'a str,
    id: &'a str,
    at: Place,
    was: Rational,
    now: Rational,
}

/// The items of both states, as the walk of the tracks leaves them.
struct Items<'a> {
    offered: &'a [TrackShift],
    kept: Vec<Kept<'a>>,
    /// The items of the old state the walk did not pair, each with its track.
    gone: Vec<(&'a str, &'a Item)>,
    /// The items of the new state the walk did not pair, each with its track and place.
    came: Vec<(&'a str, Place, &'a Item)>,
}

/// Names every entity of `new` that `old` does not hold with the same value and every entity
/// of `old` that `new` does not hold, except an item that only moved as `offered` says, and
/// returns the shifts a store applies to the items not named: `offered`, or none.
pub(super) fn compare(
    old: &Project,
    new: &Project,
    offered: &[TrackShift],
    name: Name<'_>,
) -> Vec<TrackShift> {
    keyed(PatchKind::Asset, &old.assets, &new.assets, name);
    keyed(PatchKind::Bin, &old.bins, &new.bins, name);
    keyed(PatchKind::Style, &old.styles, &new.styles, name);
    timelines(old, new, name);
    let mut items = Items {
        offered,
        kept: Vec::new(),
        gone: Vec::new(),
        came: Vec::new(),
    };
    items.tracks(old, new, name);
    items.unpaired(name);
    items.settle(name)
}

/// The entities the project keeps by id.
fn keyed<V: PartialEq>(
    kind: PatchKind,
    old: &BTreeMap<String, V>,
    new: &BTreeMap<String, V>,
    name: Name<'_>,
) {
    if old == new {
        return;
    }
    for (id, value) in new {
        if old.get(id) != Some(value) {
            name(kind, id, None);
        }
    }
    for id in old.keys().filter(|id| !new.contains_key(*id)) {
        name(kind, id, None);
    }
}

/// The index of the one of `all` that `is`: `i` when that one is it, as it mostly is.
fn find<T>(all: &[T], i: usize, is: impl Fn(&T) -> bool) -> Option<usize> {
    match all.get(i) {
        Some(t) if is(t) => Some(i),
        _ => all.iter().position(is),
    }
}

/// The index of the item `id` among the [`LOOK`] items of `list` from `from`.
fn ahead(list: &[Item], from: usize, id: &str) -> Option<usize> {
    (from..list.len().min(from + LOOK)).find(|k| list[*k].id == id)
}

fn track_ids(timeline: &Timeline) -> impl Iterator<Item = &str> {
    timeline.tracks.iter().map(|t| t.id.as_str())
}

fn timelines(old: &Project, new: &Project, name: Name<'_>) {
    for (i, timeline) in new.timelines.iter().enumerate() {
        let same = find(&old.timelines, i, |t| t.id == timeline.id).is_some_and(|k| {
            let was = &old.timelines[k];
            patch::same_timeline_part(was, timeline) && track_ids(was).eq(track_ids(timeline))
        });
        if !same {
            let at = Place {
                timeline: i,
                ..Place::default()
            };
            name(PatchKind::Timeline, &timeline.id, Some(at));
        }
    }
    let held = |id: &str| new.timelines.iter().any(|t| t.id == id);
    for timeline in old.timelines.iter().filter(|t| !held(&t.id)) {
        name(PatchKind::Timeline, &timeline.id, None);
    }
}

impl<'a> Items<'a> {
    /// Names the tracks, and walks the items of each track both states hold.
    fn tracks(&mut self, old: &'a Project, new: &'a Project, name: Name<'_>) {
        let was: Vec<(&Timeline, &Track)> = old
            .timelines
            .iter()
            .flat_map(|tl| tl.tracks.iter().map(move |t| (tl, t)))
            .collect();
        let mut met = vec![false; was.len()];
        let mut nth = 0;
        for (i, timeline) in new.timelines.iter().enumerate() {
            for (j, track) in timeline.tracks.iter().enumerate() {
                let at = Place {
                    timeline: i,
                    track: j,
                    item: 0,
                };
                let same = match find(&was, nth, |(_, t)| t.id == track.id) {
                    Some(k) => {
                        met[k] = true;
                        let (of, t) = was[k];
                        // The walk first: the items are paired whatever the track itself is.
                        self.items(t, track, at, name)
                            && of.id == timeline.id
                            && patch::same_track_part(t, track)
                    }
                    None => {
                        self.new_left(track, 0, at);
                        false
                    }
                };
                if !same {
                    name(PatchKind::Track, &track.id, Some(at));
                }
                nth += 1;
            }
        }
        for (&(_, track), met) in was.iter().zip(met) {
            if !met {
                name(PatchKind::Track, &track.id, None);
                self.old_left(track, 0..track.items.len());
            }
        }
    }

    /// The items `range` of `track` (the old state's) are not paired by the walk.
    fn old_left(&mut self, track: &'a Track, range: std::ops::Range<usize>) {
        let items = track.items[range].iter();
        self.gone
            .extend(items.map(|item| (track.id.as_str(), item)));
    }

    /// The items of `track` (the new state's, at `at`) from `from` on are not paired by the walk.
    fn new_left(&mut self, track: &'a Track, from: usize, at: Place) {
        let items = track.items.iter().enumerate().skip(from);
        let placed = items.map(|(x, item)| (track.id.as_str(), Place { item: x, ..at }, item));
        self.came.extend(placed);
    }

    /// Pairs the items of a track's two states in order; whether both list the same ids in the
    /// same order.
    fn items(&mut self, old: &'a Track, new: &'a Track, at: Place, name: Name<'_>) -> bool {
        let shifted = self.shifted(&new.id);
        let (a, b) = (&old.items, &new.items);
        let unpaired = (self.gone.len(), self.came.len());
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            if a[i].id == b[j].id {
                let at = Place { item: j, ..at };
                self.pair(&new.id, &a[i], &b[j], at, shifted, name);
                (i, j) = (i + 1, j + 1);
            } else if let Some(k) = ahead(a, i + 1, &b[j].id) {
                self.old_left(old, i..k);
                i = k;
            } else if let Some(k) = ahead(b, j + 1, &a[i].id) {
                let passed = b[j..k].iter().zip(j..);
                let placed =
                    passed.map(|(item, x)| (new.id.as_str(), Place { item: x, ..at }, item));
                self.came.extend(placed);
                j = k;
            } else {
                break;
            }
        }
        self.old_left(old, i..a.len());
        self.new_left(new, j, at);
        unpaired == (self.gone.len(), self.came.len())
    }

    /// Whether a shift is offered for `track`.
    fn shifted(&self, track: &str) -> bool {
        self.offered.iter().any(|s| s.track == track)
    }

    /// An item both states hold on `track`: named when anything but its start differs, kept for
    /// [`Items::settle`] when its start does or a shift is offered for its track.
    fn pair(
        &mut self,
        track: &'a str,
        was: &'a Item,
        now: &'a Item,
        at: Place,
        shifted: bool,
        name: Name<'_>,
    ) {
        let Item {
            id,
            start,
            duration,
            body,
            common,
        } = now;
        if (id, duration, body, common) != (&was.id, &was.duration, &was.body, &was.common) {
            name(PatchKind::Item, id, Some(at));
        } else if shifted || was.start != *start {
            self.kept.push(Kept {
                track,
                id,
                at,
                was: was.start,
                now: *start,
            });
        }
    }

    /// The items the walk did not pair, paired by id: one both states hold on the same track is
    /// a pair; any other is named.
    fn unpaired(&mut self, name: Name<'_>) {
        let came = std::mem::take(&mut self.came);
        let gone = std::mem::take(&mut self.gone);
        if came.is_empty() {
            for (_, item) in gone {
                name(PatchKind::Item, &item.id, None);
            }
            return;
        }
        let mut gone: HashMap<&str, (&str, &Item)> = gone
            .into_iter()
            .map(|(track, item)| (item.id.as_str(), (track, item)))
            .collect();
        for (track, at, item) in came {
            match gone.remove(item.id.as_str()) {
                Some((on, was)) if on == track => {
                    let shifted = self.shifted(track);
                    self.pair(track, was, item, at, shifted, name);
                }
                _ => name(PatchKind::Item, &item.id, Some(at)),
            }
        }
        for id in gone.keys() {
            name(PatchKind::Item, id, None);
        }
    }

    /// Names the kept items the shifts leave unexplained and returns the shifts: the offered
    /// ones when fewer items are named with them than without, else none.
    fn settle(self, name: Name<'_>) -> Vec<TrackShift> {
        let explained = |k: &Kept<'_>| {
            let mut on = self.offered.iter().filter(|s| s.track == k.track);
            let moved = on.try_fold(k.was, |at, s| match at >= s.from {
                true => at.checked_add(s.by).ok(),
                false => Some(at),
            });
            moved == Some(k.now)
        };
        let moved = |k: &Kept<'_>| k.was != k.now;
        let with = self.kept.iter().filter(|k| !explained(k)).count();
        let shift = with < self.kept.iter().filter(|k| moved(k)).count();
        for k in &self.kept {
            if if shift { !explained(k) } else { moved(k) } {
                name(PatchKind::Item, k.id, Some(k.at));
            }
        }
        if shift {
            self.offered.to_vec()
        } else {
            Vec::new()
        }
    }
}
