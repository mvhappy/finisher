//! Word keep coverage (plan Decisions 4, 5 and 8): which source words a timeline keeps, which a
//! mechanical reference keeps, and the precision, recall and F1 of the one against the other.
//!
//! A word is **kept** when at least half of its source span `[startUs, endUs)` is covered by
//! what an enabled, audio-bearing item of the scored timeline plays from that asset, wherever
//! on the timeline it plays (so a ripple, a move or a reorder changes nothing). "Enabled and
//! audio-bearing" is what `fin_core::eval::eval_audio` sounds: clips on audio tracks (and,
//! through nested items, on the nested timeline's audio tracks), minus muted tracks and, when a
//! track is soloed, the tracks that are not. A clip on a video track is silent, and so is a
//! clip of an asset with no audio stream. So is a stretch whose gain stays below
//! [`SILENCE_DB`] (track gain, item gain and nested gains, read as `gainBelow` reads them, so a
//! range `gainBelow {db: SILENCE_DB}` passes keeps no word). A transition's window counts: the
//! audio it extends an item by is audio that plays. Covered spans from several items of one asset are merged first,
//! so overlap is counted once. A zero-length word is kept when its instant is covered.
//!
//! A reference (`reference.json`) names source ranges to keep per asset; its kept set is the
//! words the same 50 % rule keeps against those ranges.

use std::collections::BTreeMap;

use fin_core::eval::{AudioItem, GainSegment, eval_audio};
use fin_core::{Interp, Item, Project, Rational, Timeline};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::task::Prf;

/// One word of a source asset (Decision 5), times in microseconds of the asset's own time.
/// The table lists words in source order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Word {
    /// The asset id in the scored project.
    pub asset: String,
    pub id: String,
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    /// A filler (`um`, `uh`, ...): absent is not one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub filler: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

/// `words.json`: every word of the task's sources.
pub type WordTable = Vec<Word>;

/// `reference.json` (Decision 4): the source ranges a correct edit keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub keep: Vec<ReferenceKeep>,
}

/// One asset's kept source ranges, each `[startUs, endUs)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReferenceKeep {
    pub asset: String,
    pub ranges: Vec<[i64; 2]>,
}

/// Merged, sorted, disjoint source spans per asset, in seconds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Coverage {
    spans: BTreeMap<String, Vec<(Rational, Rational)>>,
}

/// The silence floor in dB: audio whose gain stays below it is not heard, so its words are not
/// kept (the floor `mute-range`'s `gainBelow` uses, and the one to use for "silenced").
pub const SILENCE_DB: f64 = -60.0;

/// The largest value `lerp(v0, v1, ease(x))` reaches for `x` in `u` (a sub-range of `[0, 1]`).
/// Hold and linear are exact; a cubic Bézier's `y` stays inside its control points' hull, so
/// `ease` stays inside `[min(0, y1, y2), max(1, y1, y2)]`, an upper bound.
pub(crate) fn curve_max(v: [f64; 2], interp: &Interp, u: [f64; 2]) -> f64 {
    let at = |e: f64| v[0] + (v[1] - v[0]) * e;
    match *interp {
        Interp::Hold => v[0],
        Interp::Linear => at(u[0]).max(at(u[1])),
        Interp::Bezier { y1, y2, .. } => at(y1.min(y2).min(0.0)).max(at(y1.max(y2).max(1.0))),
    }
}

/// The loudest gain a segment reaches, in dB: its own curve plus its nested items' terms. Fades
/// and crossfades only lower a level and are not credited.
pub(crate) fn peak_db(seg: &GainSegment) -> f64 {
    let adds: f64 = seg.add.iter().map(|t| curve_max(t.v, &t.interp, t.u)).sum();
    curve_max(seg.db, &seg.interp, seg.u) + adds
}

/// The stretches of `item` (timeline time) not below [`SILENCE_DB`], in order.
fn audible_spans(item: &AudioItem) -> Vec<(Rational, Rational)> {
    let mut silent: Vec<(Rational, Rational)> = item
        .gain
        .iter()
        .filter(|g| peak_db(g) < SILENCE_DB)
        .map(|g| (g.from, g.to))
        .collect();
    silent.sort();
    let mut out = Vec::new();
    let mut at = item.from;
    for (a, b) in silent {
        if a > at {
            out.push((at, a.min(item.to)));
        }
        at = at.max(b);
    }
    if at < item.to {
        out.push((at, item.to));
    }
    out
}

/// Microseconds as exact seconds.
pub fn us(v: i64) -> Rational {
    // 1_000_000 is never zero, so this cannot fail.
    Rational::new(v, 1_000_000).unwrap_or_default()
}

fn err(e: fin_core::CoreError) -> String {
    format!("{}: {:?}", e.code, e.message)
}

impl Coverage {
    /// Coverage from raw spans: each asset's spans sorted and merged (empty ones dropped).
    pub fn from_spans(spans: impl IntoIterator<Item = (String, Rational, Rational)>) -> Self {
        let mut by: BTreeMap<String, Vec<(Rational, Rational)>> = BTreeMap::new();
        for (asset, a, b) in spans {
            if a < b {
                by.entry(asset).or_default().push((a, b));
            }
        }
        for list in by.values_mut() {
            list.sort();
            let mut merged: Vec<(Rational, Rational)> = Vec::with_capacity(list.len());
            for &(a, b) in list.iter() {
                match merged.last_mut() {
                    Some(last) if a <= last.1 => last.1 = last.1.max(b),
                    _ => merged.push((a, b)),
                }
            }
            *list = merged;
        }
        Coverage { spans: by }
    }

    /// What the timeline plays from each asset (see the module comment).
    pub fn of_timeline(project: &Project, timeline: &Timeline) -> Result<Self, String> {
        let Some(end) = timeline_end(timeline)? else {
            return Ok(Coverage::default());
        };
        let plan = eval_audio(project, &timeline.id, Rational::zero(), end).map_err(err)?;
        let mut spans = Vec::new();
        for item in plan.items {
            let audible = project
                .assets
                .get(&item.asset)
                .is_some_and(|a| a.audio.is_some());
            if !audible {
                continue;
            }
            // Source time at timeline time `t`.
            let src = |t: Rational| -> Result<Rational, String> {
                let off = t.checked_sub(item.from).map_err(err)?;
                item.source_from
                    .checked_add(off.checked_mul(item.speed).map_err(err)?)
                    .map_err(err)
            };
            for (x, y) in audible_spans(&item) {
                let (a, b) = (src(x)?, src(y)?);
                spans.push((item.asset.clone(), a.min(b), a.max(b)));
            }
        }
        Ok(Coverage::from_spans(spans))
    }

    /// The reference's ranges as coverage.
    pub fn of_reference(reference: &Reference) -> Self {
        Coverage::from_spans(reference.keep.iter().flat_map(|k| {
            k.ranges
                .iter()
                .map(|r| (k.asset.clone(), us(r[0]), us(r[1])))
        }))
    }

    /// How much of `[a, b)` of `asset` is covered.
    fn covered(&self, asset: &str, a: Rational, b: Rational) -> Result<Rational, String> {
        let mut sum = Rational::zero();
        for &(s, e) in self.spans.get(asset).map(Vec::as_slice).unwrap_or(&[]) {
            let (lo, hi) = (s.max(a), e.min(b));
            if lo < hi {
                sum = sum
                    .checked_add(hi.checked_sub(lo).map_err(err)?)
                    .map_err(err)?;
            }
        }
        Ok(sum)
    }

    /// Decision 8: at least half of the word's span is covered (a zero-length word: its
    /// instant is).
    pub fn keeps(&self, word: &Word) -> Result<bool, String> {
        let (a, b) = (us(word.start_us), us(word.end_us));
        if b <= a {
            return Ok(self
                .spans
                .get(&word.asset)
                .is_some_and(|l| l.iter().any(|&(s, e)| s <= a && a < e)));
        }
        let covered = self.covered(&word.asset, a, b)?;
        let len = b.checked_sub(a).map_err(err)?;
        Ok(covered.checked_add(covered).map_err(err)? >= len)
    }

    /// [`Coverage::keeps`] for every word, in table order.
    pub fn kept(&self, words: &[Word]) -> Result<Vec<bool>, String> {
        words.iter().map(|w| self.keeps(w)).collect()
    }
}

/// The end of the timeline's last item, or `None` when it has none.
pub fn timeline_end(timeline: &Timeline) -> Result<Option<Rational>, String> {
    let mut end: Option<Rational> = None;
    for item in timeline.tracks.iter().flat_map(|t| t.items.iter()) {
        let e = Item::end(item).map_err(err)?;
        end = Some(end.map_or(e, |x| x.max(e)));
    }
    Ok(end.filter(|e| e.is_positive()))
}

/// Precision, recall and F1 of `kept` against `reference` (same length, table order). Both
/// empty is a perfect score; otherwise an empty side scores 0.
pub fn prf(kept: &[bool], reference: &[bool]) -> Prf {
    let k = kept.iter().filter(|&&x| x).count();
    let r = reference.iter().filter(|&&x| x).count();
    if k == 0 && r == 0 {
        return Prf {
            precision: 1.0,
            recall: 1.0,
            f1: 1.0,
        };
    }
    let tp = kept
        .iter()
        .zip(reference)
        .filter(|(a, b)| **a && **b)
        .count();
    let ratio = |n: usize, d: usize| if d == 0 { 0.0 } else { n as f64 / d as f64 };
    let (precision, recall) = (ratio(tp, k), ratio(tp, r));
    let f1 = if precision + recall == 0.0 {
        0.0
    } else {
        2.0 * precision * recall / (precision + recall)
    };
    Prf {
        precision,
        recall,
        f1,
    }
}

/// Word keep F1 of `timeline` (the main one when `None`) against `reference`.
pub fn word_keep_f1(
    project: &Project,
    timeline: Option<&Timeline>,
    words: &[Word],
    reference: &Reference,
) -> Result<Prf, String> {
    let tl = match timeline {
        Some(t) => t,
        None => project
            .timelines
            .first()
            .ok_or_else(|| "the project has no timeline".to_string())?,
    };
    let kept = Coverage::of_timeline(project, tl)?.kept(words)?;
    let want = Coverage::of_reference(reference).kept(words)?;
    Ok(prf(&kept, &want))
}
