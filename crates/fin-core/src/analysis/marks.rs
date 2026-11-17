//! Mark projections (plan 8C Decision 3): a transcript's words, segments, silences or fillers
//! inside a window of source time, decimated deterministically, for fc §3.13's overlays and the
//! console (`analysis.marks`, the windowed read).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::transcript::Transcript;
use crate::error::CoreError;

/// The mark sets of a transcript. 8D reserves [`RESERVED_MARK_SETS`] for its artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MarkSet {
    Words,
    Segments,
    Silences,
    Fillers,
}

/// Mark set names reserved by 8D (scenes, beats, loudness, audio classes): refused until then.
pub const RESERVED_MARK_SETS: [&str; 5] = ["cuts", "beats", "downbeats", "loudness", "classes"];

impl MarkSet {
    pub const ALL: [MarkSet; 4] = [
        MarkSet::Words,
        MarkSet::Segments,
        MarkSet::Silences,
        MarkSet::Fillers,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MarkSet::Words => "words",
            MarkSet::Segments => "segments",
            MarkSet::Silences => "silences",
            MarkSet::Fillers => "fillers",
        }
    }

    /// A set by name: `INVALID_REQUEST {field: set, set, reason: reserved|unknown, sets}`.
    pub fn parse(s: &str) -> Result<MarkSet, CoreError> {
        if let Some(set) = MarkSet::ALL.into_iter().find(|m| m.as_str() == s) {
            return Ok(set);
        }
        let reserved = RESERVED_MARK_SETS.contains(&s);
        let sets: Vec<&str> = MarkSet::ALL.iter().map(|m| m.as_str()).collect();
        Err(CoreError::new(
            "INVALID_REQUEST",
            if reserved {
                format!("mark set {s:?} is reserved for a later analyzer")
            } else {
                format!("unknown mark set {s:?}")
            },
        )
        .with_details(json!({
            "field": "set",
            "set": s,
            "reason": if reserved { "reserved" } else { "unknown" },
            "sets": sets,
        })))
    }
}

/// One mark: the index of its word, segment or silence in the transcript, its span, and for
/// words and fillers the word's display text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mark {
    pub index: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// The marks of one set in `[fromMs, toMs)`: `total` marks are in the window; every `step`-th
/// is kept (with the first and the last), at most the caller's `max`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Marks {
    pub set: MarkSet,
    pub from_ms: u64,
    pub to_ms: u64,
    pub total: u32,
    /// `k = ⌈total / max⌉` (1 when nothing is dropped, 0 when `max` is 0).
    pub step: u32,
    pub marks: Vec<Mark>,
}

/// A mark is in the half-open window `[from, to)` when it starts before `to` and ends after
/// `from`; a zero-length mark is in when `from ≤ start < to`.
fn in_window(start: u64, end: u64, from: u64, to: u64) -> bool {
    start < to && (end > from || (start == end && start >= from))
}

/// The indices of `spans` (ordered, non-overlapping: a validated transcript's) in the window.
fn window(spans: &[(u64, u64)], from: u64, to: u64) -> Vec<u32> {
    if from >= to {
        return Vec::new();
    }
    let lo = spans.partition_point(|&(_, end)| end < from);
    spans[lo..]
        .iter()
        .take_while(|&&(start, _)| start < to)
        .enumerate()
        .filter(|&(_, &(s, e))| in_window(s, e, from, to))
        .map(|(i, _)| (lo + i) as u32)
        .collect()
}

/// The positions kept out of `n`: every k-th (`k = ⌈n / max⌉`) from the first; the last is
/// added if room remains, else it replaces the final pick (so the first and the last are kept
/// whenever `max ≥ 2`, and never more than `max`).
fn decimate(n: usize, max: usize) -> (usize, Vec<usize>) {
    if max == 0 {
        return (0, Vec::new());
    }
    if n <= max {
        return (1, (0..n).collect());
    }
    let k = n.div_ceil(max);
    let mut picks: Vec<usize> = (0..n).step_by(k).collect();
    if picks.last() != Some(&(n - 1)) {
        if picks.len() < max {
            picks.push(n - 1);
        } else if picks.len() >= 2
            && let Some(last) = picks.last_mut()
        {
            *last = n - 1;
        }
    }
    (k, picks)
}

/// The marks of `set` in `[from_ms, to_ms)`, at most `max` (Decision 3). On a validated
/// transcript; an empty window (`from_ms ≥ to_ms`) or `max == 0` gives no marks.
pub fn marks(t: &Transcript, set: MarkSet, from_ms: u64, to_ms: u64, max: u32) -> Marks {
    let spans: Vec<(u64, u64)> = match set {
        MarkSet::Words | MarkSet::Fillers => {
            t.words.iter().map(|w| (w.start_ms, w.end_ms)).collect()
        }
        MarkSet::Segments => t.segments.iter().map(|s| (s.start_ms, s.end_ms)).collect(),
        MarkSet::Silences => t.silences.iter().map(|s| (s.start_ms, s.end_ms)).collect(),
    };
    let mut hits = window(&spans, from_ms, to_ms);
    if set == MarkSet::Fillers {
        hits.retain(|&i| t.words[i as usize].filler);
    }
    let (step, picks) = decimate(hits.len(), max as usize);
    let marks = picks
        .into_iter()
        .map(|p| {
            let i = hits[p];
            let (start_ms, end_ms) = spans[i as usize];
            let text = match set {
                MarkSet::Words | MarkSet::Fillers => Some(t.words[i as usize].text.clone()),
                MarkSet::Segments | MarkSet::Silences => None,
            };
            Mark {
                index: i,
                start_ms,
                end_ms,
                text,
            }
        })
        .collect();
    Marks {
        set,
        from_ms,
        to_ms,
        total: u32::try_from(hits.len()).unwrap_or(u32::MAX),
        step: u32::try_from(step).unwrap_or(u32::MAX),
        marks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_length_marks_count_at_their_start() {
        let spans = [(0, 0), (10, 10), (20, 30)];
        assert_eq!(window(&spans, 0, 10), [0]);
        assert_eq!(window(&spans, 10, 11), [1]);
        assert_eq!(window(&spans, 5, 10), Vec::<u32>::new());
        assert_eq!(window(&spans, 30, 40), Vec::<u32>::new());
        assert_eq!(window(&spans, 29, 40), [2]);
    }

    #[test]
    fn decimation_never_exceeds_max() {
        for n in 0..60 {
            for max in 0..20 {
                let (_, p) = decimate(n, max);
                assert!(p.len() <= max);
                assert!(p.windows(2).all(|w| w[0] < w[1]));
                if n > 0 && max > 0 {
                    assert_eq!(p[0], 0);
                }
                if n > 0 && max >= 2 {
                    assert_eq!(*p.last().unwrap(), n - 1);
                }
            }
        }
    }
}
