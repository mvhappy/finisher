//! The parts [`crate::patch`] splits the model into: the project's own part, and a track and a
//! timeline as their upserts hold them (their own fields, their children by id), with the joins
//! that put them together again and the comparisons of two states' parts that build neither.
//!
//! Every function here destructures every field, so a field added to the model does not compile
//! until the patch carries it.

use super::{PatchProject, PatchTimeline, PatchTrack};
use crate::model::{Item, Project, Timeline, Track};

/// `project`'s own part: what [`super::flatten`] keeps of it beside the entities.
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
        content_language,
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
        content_language: content_language.clone(),
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe: *skew_probe,
    }
}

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

pub(super) fn join_track(value: &PatchTrack, items: Vec<Item>) -> Track {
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

pub(super) fn join_timeline(value: &PatchTimeline, tracks: Vec<Track>) -> Timeline {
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

/// Whether `a` and `b` have the same own part ([`own_part`]); neither is built.
pub fn same_own_part(a: &Project, b: &Project) -> bool {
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
        content_language,
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        skew_probe,
    } = a;
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    if *skew_probe != b.skew_probe {
        return false;
    }
    (id, name, schema_version, rate, fonts, content_language)
        == (
            &b.id,
            &b.name,
            &b.schema_version,
            &b.rate,
            &b.fonts,
            &b.content_language,
        )
        && timelines.len() == b.timelines.len()
        && timelines
            .iter()
            .zip(&b.timelines)
            .all(|(a, b)| a.id == b.id)
}

/// Whether `a` and `b` have the same own fields ([`split_track`]'s first half); their items
/// are not compared, and nothing is built.
pub fn same_track_part(a: &Track, b: &Track) -> bool {
    let Track {
        id,
        kind,
        name,
        mute,
        solo,
        lock,
        gain,
        items: _,
        transitions,
    } = a;
    (id, kind, name, mute, solo, lock, gain, transitions)
        == (
            &b.id,
            &b.kind,
            &b.name,
            &b.mute,
            &b.solo,
            &b.lock,
            &b.gain,
            &b.transitions,
        )
}

/// Whether `a` and `b` have the same own fields ([`split_timeline`]'s first half); their tracks
/// are not compared, and nothing is built.
pub fn same_timeline_part(a: &Timeline, b: &Timeline) -> bool {
    let Timeline {
        id,
        name,
        rate,
        resolution,
        markers,
        tracks: _,
    } = a;
    (id, name, rate, resolution, markers) == (&b.id, &b.name, &b.rate, &b.resolution, &b.markers)
}
