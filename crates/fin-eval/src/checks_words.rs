//! Predicates over the word table and the main timeline's word coverage (`words.rs`).
//!
//! - **Quotes** are matched token by token against the table in its order: each word's text
//!   and the quote are lower-cased and split into tokens of letters, digits and inner
//!   apostrophes, so case and punctuation never matter. A quote must occur in the table; one
//!   that occurs more than once needs `occurrence` (from 1). Either failing is a task error.
//! - `wordsKept` passes when every word of the match is kept, `wordsDropped` when none is.
//! - `noFiller` passes when no filler is kept; a table that marks no filler is a task error.
//! - `speakerKept` counts non-filler words only, and ignores words with no speaker: at least
//!   `minKept` of the speaker's are kept, and at most `maxOthers` of each other speaker's.

use std::collections::BTreeMap;

use super::{Cx, Outcome, fail, pass, verdict};
use crate::words::Word;

/// The tokens of `s`: lower-cased runs of letters and digits, apostrophes kept inside a run.
pub(crate) fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let inner_apostrophe = (c == '\'' || c == '’')
            && !cur.is_empty()
            && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
        if c.is_alphanumeric() {
            cur.extend(c.to_lowercase());
        } else if inner_apostrophe {
            cur.push('\'');
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The word indices of every match of `quote` in `words`, in order.
pub(crate) fn matches(words: &[Word], quote: &[String]) -> Vec<Vec<usize>> {
    // Every token with the word it came from.
    let flat: Vec<(String, usize)> = words
        .iter()
        .enumerate()
        .flat_map(|(i, w)| tokens(&w.text).into_iter().map(move |t| (t, i)))
        .collect();
    if quote.is_empty() || flat.len() < quote.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for start in 0..=flat.len() - quote.len() {
        let window = &flat[start..start + quote.len()];
        if window.iter().zip(quote).all(|((t, _), q)| t == q) {
            let mut idx: Vec<usize> = window.iter().map(|(_, i)| *i).collect();
            idx.dedup();
            out.push(idx);
        }
    }
    out
}

/// A share for a reason.
fn pct(n: usize, d: usize) -> f64 {
    if d == 0 { 0.0 } else { n as f64 / d as f64 }
}

impl Cx<'_> {
    /// The word table and which of its words the main timeline keeps; `Err` an outcome (a fail
    /// naming the missing input or the evaluation error).
    fn kept(&self) -> Result<(&[Word], Vec<bool>), Outcome> {
        let Some(words) = self.inputs.words else {
            return Err(fail("no word table (words.json) was given"));
        };
        let cov = self.coverage().map_err(|e| {
            fail(format!(
                "the main timeline's audio cannot be evaluated: {e}"
            ))
        })?;
        let kept = cov
            .kept(words)
            .map_err(|e| fail(format!("word coverage failed: {e}")))?;
        Ok((words, kept))
    }

    pub(super) fn words_quote(&self, quote: &str, occurrence: Option<u32>, keep: bool) -> Outcome {
        let q = tokens(quote);
        if q.is_empty() {
            return Err(format!("quote {quote:?} has no words"));
        }
        // The quote is judged against the table even before the table's coverage: an ambiguous
        // quote is a task error whatever the session did.
        let Some(words) = self.inputs.words else {
            return fail("no word table (words.json) was given");
        };
        let found = matches(words, &q);
        let idx = match (found.len(), occurrence) {
            (0, _) => return Err(format!("quote {quote:?} is not in the word table")),
            (_, Some(0)) => return Err("occurrence counts from 1".into()),
            (n, Some(k)) if k as usize > n => {
                return Err(format!("quote {quote:?} occurs {n} time(s), not {k}"));
            }
            (_, Some(k)) => &found[k as usize - 1],
            (1, None) => &found[0],
            (n, None) => {
                return Err(format!(
                    "quote {quote:?} occurs {n} times; name one with `occurrence`"
                ));
            }
        };
        let (words, kept) = match self.kept() {
            Ok(v) => v,
            Err(o) => return o,
        };
        let wrong: Vec<&str> = idx
            .iter()
            .filter(|&&i| kept[i] != keep)
            .map(|&i| words[i].id.as_str())
            .collect();
        let which = occurrence.map_or_else(String::new, |k| format!(" (occurrence {k})"));
        let (verb, not) = if keep {
            ("kept", "dropped")
        } else {
            ("dropped", "kept")
        };
        if wrong.is_empty() {
            return pass(format!(
                "all {} word(s) of {quote:?}{which} are {verb}",
                idx.len()
            ));
        }
        // By id: a word's text is the transcript's, which a report holds no copy of.
        fail(format!(
            "{} of {} word(s) of {quote:?}{which} are {not}: {}{}",
            wrong.len(),
            idx.len(),
            wrong
                .iter()
                .take(10)
                .copied()
                .collect::<Vec<_>>()
                .join(", "),
            if wrong.len() > 10 { ", …" } else { "" }
        ))
    }

    pub(super) fn no_filler(&self) -> Outcome {
        if let Some(words) = self.inputs.words
            && !words.iter().any(|w| w.filler)
        {
            return Err("the word table marks no filler, so noFiller cannot discriminate".into());
        }
        let (words, kept) = match self.kept() {
            Ok(v) => v,
            Err(o) => return o,
        };
        let fillers = words.iter().filter(|w| w.filler).count();
        let left: Vec<&str> = words
            .iter()
            .zip(&kept)
            .filter(|(w, k)| w.filler && **k)
            .map(|(w, _)| w.id.as_str())
            .collect();
        if left.is_empty() {
            return pass(format!("none of {fillers} filler(s) is kept"));
        }
        let n = left.len();
        fail(format!(
            "{n} of {fillers} filler(s) kept: {}{}",
            left.iter().take(10).copied().collect::<Vec<_>>().join(", "),
            if n > 10 { ", …" } else { "" }
        ))
    }

    pub(super) fn speaker_kept(&self, speaker: &str, min_kept: f64, max_others: f64) -> Outcome {
        if !(0.0..=1.0).contains(&min_kept) || !(0.0..=1.0).contains(&max_others) {
            return Err("minKept and maxOthers are fractions in 0..1".into());
        }
        let (words, kept) = match self.kept() {
            Ok(v) => v,
            Err(o) => return o,
        };
        // Speaker → (kept, total) over non-filler words.
        let mut by: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for (w, k) in words.iter().zip(&kept) {
            let Some(s) = w.speaker.as_deref() else {
                continue;
            };
            if w.filler {
                continue;
            }
            let e = by.entry(s).or_default();
            e.0 += usize::from(*k);
            e.1 += 1;
        }
        let Some(&(k, n)) = by.get(speaker) else {
            return Err(format!("the word table has no word of speaker {speaker:?}"));
        };
        let own = pct(k, n);
        let mut parts = vec![format!(
            "{speaker:?}: {k}/{n} kept ({:.1} %, want ≥ {:.1} %)",
            own * 100.0,
            min_kept * 100.0
        )];
        let mut ok = own >= min_kept;
        for (&s, &(k, n)) in by.iter().filter(|(s, _)| **s != speaker) {
            let share = pct(k, n);
            if share > max_others {
                ok = false;
                parts.push(format!(
                    "{s:?}: {k}/{n} kept ({:.1} %, want ≤ {:.1} %)",
                    share * 100.0,
                    max_others * 100.0
                ));
            }
        }
        verdict(ok, parts.join("; "))
    }
}
