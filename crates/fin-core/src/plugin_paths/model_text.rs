//! The project's typed text positions as a plugin reads them (#545 Q1, owner decision
//! 2026-11-24; design judge 2026-11-25): one visitor ([`visit_text`]) that both the redaction
//! ([`redact_model_text`]) and the restore of a plugin's ops (`super::restore`) walk, so the two
//! never disagree on what is text.
//!
//! The positions: the project's, timelines', tracks', bins' and caption styles' names, a style's
//! `text.family`, `origin` and `safeArea.zone` (provenance, free text within a length bound),
//! markers' labels, a caption's words, and every [`ParamValue::Text`] of a graphic's
//! slots, a generator's params, an effect's params, a caption's overrides, a keyframe's value and
//! a transition's params. Never ids, kind names, colours held outside a param, refs, map keys or
//! asset probe strings. Each takes the in-text rule only ([`redact_text`]), not the whole-string
//! one, so `/cut` and web URLs stay.
//!
//! A caption is redacted on its words joined by one space (an empty word adds none), so a known root holding a space that
//! the words split (`/Users/Jo` `Ann/a.mov`) is still found; the result keeps the word count: a
//! run over several words gives its last word the run's name and each earlier one [`FOLDER`]
//! (the text before the run in its first word and after it in its last are kept). Each word then
//! takes [`redact_text`] alone (the shape scan).

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::model::{ItemBody, ParamValue, Project, Word};

use super::text::{FOLDER, Roots, redact_text, root_spans};

/// Where a text sits, by the ids and paths the ops name it with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextAt {
    /// The project's name (no op sets it).
    Project,
    /// A timeline's `name` (`timeline.set`).
    Timeline(String),
    /// A track's `name` (`track.set`).
    Track(String),
    /// A marker's `label` (`marker.set`).
    Marker(String),
    /// A bin's `name` (no op sets it).
    Bin(String),
    /// A caption style's `name` (`style.set`).
    StyleName(String),
    /// A caption style's `text.family` (`style.set`).
    StyleFamily(String),
    /// A caption style's `origin` (provenance, written only by `style.add`).
    StyleOrigin(String),
    /// A caption style's `safeArea.zone` (provenance, written whole by `style.setSafeArea`).
    StyleZone(String),
    /// An item's param by its `param.set` path: `slots.<name>`, `params.<name>` or
    /// `effects.<fx>.<param>`.
    Param(String, String),
    /// A caption's override by its style path (`caption.setStyle`); an empty path stands for
    /// the whole map.
    Override(String, String),
    /// A keyframe's value: the item, the param path and the key id (`keyframe.set`); an empty
    /// key stands for every key of the path.
    Key(String, String, String),
    /// A transition's param (`transition.set`); an empty name stands for the whole map.
    Transition(String, String),
    /// A caption's words (`caption.setText`).
    Words(String),
}

/// A text position's value.
pub(crate) enum Slot<'a> {
    Text(&'a mut String),
    Words(&'a mut Vec<Word>),
}

/// Calls `f` with every text position of `project` (see the module docs).
pub(crate) fn visit_text(project: &mut Project, f: &mut dyn FnMut(TextAt, Slot<'_>)) {
    f(TextAt::Project, Slot::Text(&mut project.name));
    for bin in project.bins.values_mut() {
        f(TextAt::Bin(bin.id.clone()), Slot::Text(&mut bin.name));
    }
    for style in project.styles.values_mut() {
        f(
            TextAt::StyleName(style.id.clone()),
            Slot::Text(&mut style.name),
        );
        let family = TextAt::StyleFamily(style.id.clone());
        f(family, Slot::Text(&mut style.text.family));
        if let Some(origin) = &mut style.origin {
            f(TextAt::StyleOrigin(style.id.clone()), Slot::Text(origin));
        }
        if let Some(zone) = style.safe_area.as_mut().and_then(|a| a.zone.as_mut()) {
            f(TextAt::StyleZone(style.id.clone()), Slot::Text(zone));
        }
    }
    for timeline in &mut project.timelines {
        f(
            TextAt::Timeline(timeline.id.clone()),
            Slot::Text(&mut timeline.name),
        );
        for marker in &mut timeline.markers {
            f(
                TextAt::Marker(marker.id.clone()),
                Slot::Text(&mut marker.label),
            );
        }
        for track in &mut timeline.tracks {
            f(TextAt::Track(track.id.clone()), Slot::Text(&mut track.name));
            for t in &mut track.transitions {
                params(&mut t.params, f, |k| {
                    TextAt::Transition(t.id.clone(), k.into())
                });
            }
            for item in &mut track.items {
                let id = item.id.clone();
                let param =
                    |prefix: &str, k: &str| TextAt::Param(id.clone(), format!("{prefix}{k}"));
                match &mut item.body {
                    ItemBody::Graphic { slots, .. } => params(slots, f, |k| param("slots.", k)),
                    ItemBody::Generator { params: p, .. } => params(p, f, |k| param("params.", k)),
                    ItemBody::Caption { block } => {
                        let over = |k: &str| TextAt::Override(id.clone(), k.into());
                        params(&mut block.overrides, f, over);
                        f(TextAt::Words(id.clone()), Slot::Words(&mut block.words));
                    }
                    _ => {}
                }
                for e in &mut item.common.effects {
                    let prefix = format!("effects.{}.", e.id);
                    params(&mut e.params, f, |k| param(&prefix, k));
                }
                for (path, keys) in &mut item.common.keyframes {
                    for k in keys {
                        if let ParamValue::Text(s) = &mut k.value {
                            let at = TextAt::Key(id.clone(), path.clone(), k.id.clone());
                            f(at, Slot::Text(s));
                        }
                    }
                }
            }
        }
    }
}

/// `f` over the text values of a param map, each at `at(key)`.
fn params(
    map: &mut BTreeMap<String, ParamValue>,
    f: &mut dyn FnMut(TextAt, Slot<'_>),
    at: impl Fn(&str) -> TextAt,
) {
    for (k, v) in map {
        if let ParamValue::Text(s) = v {
            f(at(k), Slot::Text(s));
        }
    }
}

/// `project`'s text positions as a plugin reads them (see the module docs).
pub(crate) fn redact_model_text(project: &mut Project, roots: &Roots) {
    visit_text(project, &mut |_, slot| match slot {
        Slot::Text(s) => {
            if let Cow::Owned(t) = redact_text(s, roots) {
                *s = t;
            }
        }
        Slot::Words(words) => {
            let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            let seen = redact_words(&texts, roots);
            for (w, t) in words.iter_mut().zip(seen) {
                w.text = t;
            }
        }
    });
}

/// A caption's word texts as a plugin reads them: redacted on their joined text, the word count
/// kept (see the module docs).
pub(crate) fn redact_words(words: &[&str], roots: &Roots) -> Vec<String> {
    // The words joined by one space, an empty word adding nothing (so it splits no root), and
    // each word's byte range in it (an empty word's is empty, where the next word starts).
    let mut joined = String::with_capacity(words.iter().map(|w| w.len() + 1).sum());
    let mut ranges = Vec::with_capacity(words.len());
    for w in words {
        if !w.is_empty() && !joined.is_empty() {
            joined.push(' ');
        }
        ranges.push(joined.len()..joined.len() + w.len());
        joined.push_str(w);
    }
    let mut out = vec![String::new(); words.len()];
    // The word holding byte `i` of `joined` (a run never starts or ends on a joining space).
    let word_of = |i: usize| ranges.partition_point(|r| r.end <= i);
    // Appends `joined[from..to]` to the words it overlaps (the joining spaces are no word's),
    // reading only those words: the pass stays linear in the caption.
    let copy = |out: &mut [String], from: usize, to: usize| {
        let first = word_of(from);
        for (k, r) in ranges.iter().enumerate().skip(first) {
            if r.start >= to {
                break;
            }
            let (a, b) = (from.max(r.start), to.min(r.end));
            if a < b {
                out[k].push_str(&joined[a..b]);
            }
        }
    };
    let mut copied = 0;
    for (run, name) in root_spans(&joined, roots) {
        copy(&mut out, copied, run.start);
        let (first, last) = (word_of(run.start), word_of(run.end - 1));
        for (w, read) in out[first..last].iter_mut().zip(&words[first..last]) {
            if !read.is_empty() {
                w.push_str(FOLDER);
            }
        }
        out[last].push_str(name);
        copied = run.end;
    }
    copy(&mut out, copied, joined.len());
    out.into_iter()
        .map(|w| match redact_text(&w, roots) {
            Cow::Owned(t) => t,
            Cow::Borrowed(_) => w,
        })
        .collect()
}
