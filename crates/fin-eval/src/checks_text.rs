//! Predicates over captions, item text, audio gain and the injected layouts and history.
//!
//! - **A caption block "in" a range** (`captionText`) is one that lies mostly inside it: more
//!   than half of its own extent overlaps the range. `captionCoverage` and `noOverflow` count
//!   every block that overlaps the range at all.
//! - **Text** is a caption's shown words joined by one space, or a graphic's text slot.
//! - **`textEquals` selectors:** `<itemId>` or `<kind>@<time>` (the one item of that kind on the
//!   main timeline whose extent holds the time, which `fin`'s time forms give: `1.5s`, `f45`,
//!   `00:01.5`), each optionally `#<slot>` for a graphic's slot. Without a slot a graphic's text
//!   is its template's one `text` slot.
//! - **`gainBelow`** reads the audio plan (`fin_core::eval::eval_audio`) of the range: every
//!   sounding piece of the track's items there has its gain (track gain, item gain and its
//!   keyframes, a nested item's gain terms) below `db` at every instant. Fades and crossfades
//!   only lower a level and are not credited. Nothing sounding is silence, which passes. Word
//!   coverage reads gain the same way (`words::peak_db`): below `words::SILENCE_DB` no word is
//!   kept, so `gainBelow {db: SILENCE_DB}` and the word rule agree.
//! - **Shown captions:** a caption on a muted track is hidden (fin-core's frame plan skips
//!   muted non-audio tracks), so `captionCoverage`, `captionText` and `noOverflow` skip it.
//! - **`onlyUndone`** reads `history.json`: undo records add their units, a redo takes its undo
//!   record's back, a revert is an undo of a merge group. It passes when, of the units that
//!   existed at the setup head (`setup.json`'s `txIds`), exactly the labelled one is left
//!   undone. The session's own transactions (a txId of a history record that setup did not
//!   commit) are its own to undo, so undoing `bad`, making a wrong edit and undoing that passes.
//!   A unit no record names (a revert's merge group) is never taken for the session's own.
//!   Without `txIds` the check fails closed.

use std::collections::{BTreeMap, BTreeSet};

use fin_core::captions::shown_words;
use fin_core::eval::eval_audio;
use fin_core::{Item, ItemBody, ParamValue, Rational, parse_time};

use super::{
    Cx, Outcome, core, fail, find_track, fmt_range, fmt_s, known_kind, pass, range_s, verdict,
};
use crate::checks_inputs::caption_text;
use crate::task::TimeRange;
use crate::words::peak_db;

/// Text after whitespace normalisation: runs of whitespace become one space, ends trimmed.
pub(crate) fn normalise(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Caption items with how much of each overlaps a range, or why there are none to read (a fail
/// reason).
type Captions<'p> = Result<Vec<(&'p Item, Rational)>, String>;

/// The shown caption items of the main timeline (not on a muted track) overlapping `[a, b)`, by
/// start (then track order), with how much of each overlaps.
fn captions_in<'p>(cx: &Cx<'p>, a: Rational, b: Rational) -> Result<Captions<'p>, String> {
    let tl = match cx.timeline(None) {
        Ok(t) => t,
        Err(why) => return Ok(Err(why)),
    };
    let mut out = Vec::new();
    // A muted track's captions are hidden, as the frame plan has it.
    for item in tl
        .tracks
        .iter()
        .filter(|t| !t.mute)
        .flat_map(|t| t.items.iter())
    {
        if !matches!(item.body, ItemBody::Caption { .. }) {
            continue;
        }
        let end = item.end().map_err(core)?;
        let (lo, hi) = (item.start.max(a), end.min(b));
        if lo < hi {
            out.push((item, hi.checked_sub(lo).map_err(core)?));
        }
    }
    out.sort_by_key(|(i, _)| i.start);
    Ok(Ok(out))
}

/// The shown text of a caption item.
fn shown(item: &Item) -> Option<String> {
    match &item.body {
        ItemBody::Caption { block } => {
            Some(caption_text(&shown_words(&block.words, item.duration)))
        }
        _ => None,
    }
}

/// Texts for a reason, each quoted (a report strips what is quoted).
fn quoted(texts: &[String]) -> String {
    texts
        .iter()
        .map(|t| format!("{t:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Cx<'_> {
    pub(super) fn caption_coverage(&self, range: TimeRange, min: f64) -> Outcome {
        let (a, b) = range_s(range)?;
        if !(0.0..=1.0).contains(&min) {
            return Err(format!("min {min} is not a fraction in 0..1"));
        }
        let items = match captions_in(self, a, b)? {
            Ok(v) => v,
            Err(why) => return fail(why),
        };
        // Union of the overlapping extents, so overlapping blocks count once.
        let mut spans: Vec<(Rational, Rational)> = Vec::new();
        for (item, _) in &items {
            let end = item.end().map_err(core)?;
            spans.push((item.start.max(a), end.min(b)));
        }
        spans.sort();
        let mut covered = Rational::zero();
        let mut cur: Option<(Rational, Rational)> = None;
        for (s, e) in spans {
            match cur {
                Some((cs, ce)) if s <= ce => cur = Some((cs, ce.max(e))),
                Some((cs, ce)) => {
                    covered = covered
                        .checked_add(ce.checked_sub(cs).map_err(core)?)
                        .map_err(core)?;
                    cur = Some((s, e));
                }
                None => cur = Some((s, e)),
            }
        }
        if let Some((cs, ce)) = cur {
            covered = covered
                .checked_add(ce.checked_sub(cs).map_err(core)?)
                .map_err(core)?;
        }
        let share = covered
            .checked_div(b.checked_sub(a).map_err(core)?)
            .map_err(core)?
            .to_f64();
        verdict(
            share >= min,
            format!(
                "captions cover {:.1} % of {} ({} block(s)), want ≥ {:.1} %",
                share * 100.0,
                fmt_range(a, b),
                items.len(),
                min * 100.0
            ),
        )
    }

    pub(super) fn caption_text(&self, range: TimeRange, text: &str) -> Outcome {
        let (a, b) = range_s(range)?;
        let items = match captions_in(self, a, b)? {
            Ok(v) => v,
            Err(why) => return fail(why),
        };
        let mut parts = Vec::new();
        for (item, overlap) in items {
            if overlap.checked_add(overlap).map_err(core)? > item.duration {
                parts.extend(shown(item));
            }
        }
        let got = normalise(&parts.join(" "));
        let want = normalise(text);
        verdict(
            got == want,
            format!(
                "{} caption block(s) in {} read {got:?}, want {want:?}",
                parts.len(),
                fmt_range(a, b)
            ),
        )
    }

    pub(super) fn text_equals(&self, selector: &str, text: &str) -> Outcome {
        let (target, slot) = match selector.split_once('#') {
            Some((t, s)) if !s.is_empty() => (t, Some(s)),
            Some(_) => return Err(format!("selector {selector:?} names an empty slot")),
            None => (selector, None),
        };
        let tl = match self.timeline(None) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let all = || tl.tracks.iter().flat_map(|t| t.items.iter());
        let item = if let Some((kind, at)) = target.split_once('@') {
            known_kind(kind, false)?;
            let t = parse_time(at, tl.rate)
                .map_err(|e| format!("selector {selector:?}: bad time {at:?}: {}", e.message))?;
            let mut hits = Vec::new();
            for i in all().filter(|i| i.kind_name() == kind) {
                if i.start <= t && t < i.end().map_err(core)? {
                    hits.push(i);
                }
            }
            match hits.as_slice() {
                [one] => *one,
                [] => return fail(format!("no {kind} at {}", fmt_s(t))),
                many => {
                    let ids: Vec<&str> = many.iter().map(|i| i.id.as_str()).collect();
                    return fail(format!(
                        "{} {kind} items at {}: {}",
                        many.len(),
                        fmt_s(t),
                        ids.join(", ")
                    ));
                }
            }
        } else {
            match all().find(|i| i.id == target) {
                Some(i) => i,
                None => return fail(format!("no item {target:?}")),
            }
        };
        let got = match self.item_text(item, slot) {
            Ok(Some(s)) => s,
            Ok(None) => return fail(format!("{} {} has no text", item.kind_name(), item.id)),
            Err(e) => return e,
        };
        verdict(
            got == text,
            format!(
                "{} {} reads {got:?}, want {text:?}",
                item.kind_name(),
                item.id
            ),
        )
    }

    /// The text `item` shows (in `slot` for a graphic): `Ok(None)` when it has none, `Err` an
    /// outcome to return (a fail, or a task error).
    fn item_text(&self, item: &Item, slot: Option<&str>) -> Result<Option<String>, Outcome> {
        if let Some(s) = shown(item) {
            return match slot {
                None => Ok(Some(s)),
                Some(_) => Err(Err(format!("a caption has no slots ({})", item.id))),
            };
        }
        let ItemBody::Graphic { asset, slots, .. } = &item.body else {
            return Ok(None);
        };
        let text_slots: Vec<String> = self
            .project()
            .assets
            .get(asset)
            .and_then(|a| a.lottie.as_ref())
            .map(|l| {
                l.slots
                    .iter()
                    .filter(|s| s.kind == "text")
                    .map(|s| s.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let id = match slot {
            Some(s) => s.to_string(),
            None => match text_slots.as_slice() {
                [one] => one.clone(),
                [] => return Ok(None),
                _ => {
                    return Err(Err(format!(
                        "template {asset} has {} text slots ({text_slots:?}); name one with #<slot>",
                        text_slots.len()
                    )));
                }
            },
        };
        match slots.get(&id) {
            Some(ParamValue::Text(s)) => Ok(Some(s.clone())),
            Some(other) => Err(fail(format!(
                "slot {id:?} of {} is not text: {other:?}",
                item.id
            ))),
            None => Err(fail(format!("slot {id:?} of {} is not set", item.id))),
        }
    }

    pub(super) fn gain_below(&self, track: &str, range: TimeRange, db: f64) -> Outcome {
        let (a, b) = range_s(range)?;
        let tl = match self.timeline(None) {
            Ok(t) => t,
            Err(why) => return fail(why),
        };
        let Some(tr) = find_track(tl, track) else {
            return fail(format!("no track {track:?} on timeline {}", tl.id));
        };
        let ids: BTreeSet<&str> = tr.items.iter().map(|i| i.id.as_str()).collect();
        let plan = match eval_audio(self.project(), &tl.id, a, b) {
            Ok(p) => p,
            Err(e) => {
                return fail(format!(
                    "the audio of {} cannot be evaluated: {}",
                    fmt_range(a, b),
                    core(e)
                ));
            }
        };
        let mut loudest: Option<(f64, String, Rational)> = None;
        let mut pieces = 0usize;
        for it in &plan.items {
            let on_track = match it.via.first() {
                Some(outer) => ids.contains(outer.as_str()),
                None => it.track == tr.id,
            };
            if !on_track {
                continue;
            }
            pieces += 1;
            // A segment is a whole piece and may reach past the range (audit RENDER-9): read
            // its piece over the item's span there.
            for seg in &it.gain {
                let (from, to) = (seg.from.max(it.from), seg.to.min(it.to));
                if from >= to {
                    continue;
                }
                let level = peak_db(&seg.within(from, to));
                if loudest.as_ref().is_none_or(|(l, _, _)| level > *l) {
                    loudest = Some((level, it.item.clone(), from));
                }
            }
        }
        match loudest {
            None => pass(format!(
                "nothing on track {} sounds in {}",
                tr.id,
                fmt_range(a, b)
            )),
            Some((level, item, at)) => verdict(
                level < db,
                format!(
                    "the loudest gain on track {} in {} is {level:.1} dB ({item} from {}; {pieces} piece(s)), want < {db:.1} dB",
                    tr.id,
                    fmt_range(a, b),
                    fmt_s(at)
                ),
            ),
        }
    }

    pub(super) fn no_overflow(&self, range: Option<&TimeRange>) -> Outcome {
        let Some(layouts) = self.inputs.layouts else {
            return fail("no caption layouts (layouts.json) were given");
        };
        let (a, b) = match range {
            Some(r) => range_s(*r)?,
            None => {
                let tl = match self.timeline(None) {
                    Ok(t) => t,
                    Err(why) => return fail(why),
                };
                let end = crate::words::timeline_end(tl)?.unwrap_or_default();
                (Rational::zero(), end.max(Rational::from_int(1)))
            }
        };
        let items = match captions_in(self, a, b)? {
            Ok(v) => v,
            Err(why) => return fail(why),
        };
        let mut bad = Vec::new();
        for (item, _) in &items {
            match layouts.blocks.get(&item.id) {
                None => bad.push(format!("{}: not measured (no layout given)", item.id)),
                Some(l) => match (&l.layout, &l.unmeasured) {
                    (Some(layout), _) if layout.overflow => bad.push(format!(
                        "{}: overflows ({} line(s))",
                        item.id,
                        layout.lines.len()
                    )),
                    (Some(_), _) => {}
                    (None, Some(u)) => bad.push(format!(
                        "{}: unmeasured ({:?}{})",
                        item.id,
                        u.reason,
                        if u.keys.is_empty() {
                            String::new()
                        } else {
                            format!(": {}", quoted(&u.keys))
                        }
                    )),
                    (None, None) => bad.push(format!("{}: unmeasured (no reason given)", item.id)),
                },
            }
        }
        if bad.is_empty() {
            return pass(format!(
                "{} caption block(s) measured, none overflows",
                items.len()
            ));
        }
        fail(format!(
            "{} of {} caption block(s): {}",
            bad.len(),
            items.len(),
            bad.join("; ")
        ))
    }

    pub(super) fn only_undone(&self, label: &str) -> Outcome {
        let Some(setup) = self.inputs.setup else {
            return fail("no setup (setup.json) was given, so the label cannot be resolved");
        };
        let Some(history) = self.inputs.history else {
            return fail("no history (history.json) was given");
        };
        let Some(target) = setup.labels.get(label) else {
            return Err(format!("setup labels no transaction {label:?}"));
        };
        if !history.next.is_null() {
            return fail("history.json is one page of a longer history (its `next` is set)");
        }
        let at_setup: BTreeSet<&str> = setup.tx_ids.iter().map(String::as_str).collect();
        if at_setup.is_empty() {
            return fail(
                "setup.json lists no setup txIds (`txIds`), so the units at the setup head are unknown",
            );
        }
        if !at_setup.contains(target.as_str()) {
            return fail(format!(
                "setup.json labels {target} {label:?} but its `txIds` do not list it"
            ));
        }
        // The session's own units: history records setup did not commit.
        let own: BTreeSet<&str> = history
            .records
            .iter()
            .map(|r| r.tx_id.as_str())
            .filter(|t| !at_setup.contains(t))
            .collect();
        // Undo record txId → the units it undid, applied oldest first.
        let mut records: Vec<_> = history.records.iter().collect();
        records.sort_by_key(|r| r.rev);
        let mut undos: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for r in records {
            match r.kind.as_str() {
                "undo" => {
                    if r.undoes_total.is_some_and(|t| t > r.undoes.len() as u64) {
                        return fail(format!("undo {} lists only part of its units", r.tx_id));
                    }
                    undos.insert(&r.tx_id, r.undoes.clone());
                }
                "redo" => {
                    if let Some(u) = &r.redoes {
                        undos.remove(u.as_str());
                    }
                }
                "revert" => {
                    let group = r.reverts.as_deref().unwrap_or("?");
                    undos.insert(&r.tx_id, vec![format!("merge group {group}")]);
                }
                _ => {}
            }
        }
        let undone: BTreeSet<&str> = undos.values().flatten().map(String::as_str).collect();
        let others: Vec<&str> = undone
            .iter()
            .copied()
            .filter(|u| *u != target && !own.contains(u))
            .collect();
        let ok = undone.contains(target.as_str()) && others.is_empty();
        let what = if others.is_empty() {
            String::new()
        } else {
            format!("; also undone: {}", others.join(", "))
        };
        verdict(
            ok,
            format!(
                "{label:?} ({target}) is {}undone{what}",
                if undone.contains(target.as_str()) {
                    ""
                } else {
                    "not "
                }
            ),
        )
    }
}
