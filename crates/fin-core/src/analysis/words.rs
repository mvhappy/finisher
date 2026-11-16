//! Word addressing over transcripts (arch §9.2, plan 8C Decision 4).
//!
//! - `w:<a>..w:<b>` names words `a` to `b` of a transcript, 0-based and **inclusive** of both
//!   ends (`w:182..w:240` is 59 words); `w:<a>` alone is one word ([`parse_words`]).
//! - Indices are the **transcript's**, never a clip's: a clip shows the words its source range
//!   covers ([`clip_span`], [`words_within`]) with their global indices, and a range outside
//!   them is refused ([`check_range`]).
//! - `--quote "<text>"` matches the **display** text (never the spoken form), normalised:
//!   case-folded, punctuation dropped, whitespace collapsed; it must match whole words exactly
//!   once in the clip's range ([`find_quote`]).
//! - Every resolution echoes `{words, text, sourceMs, timeline}` ([`echo`]).
//!
//! Refusals are `WORD_RANGE_INVALID {reason, …}` with `reason` one of `syntax`, `reversed`,
//! `outOfRange`, `outsideClip`, `quoteNotFound` or `quoteAmbiguous`.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::transcript::{Span, TWord, Transcript};
use crate::error::CoreError;
use crate::model::{Item, ItemBody};
use crate::time::Rational;

/// The most candidates a quote refusal lists (`count` says how many there were).
pub const MAX_QUOTE_CANDIDATES: usize = 20;

/// Words `first` to `last` of a transcript, both inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WordRange {
    pub first: u32,
    pub last: u32,
}

impl WordRange {
    /// The number of words (`last − first + 1`; a range is never empty).
    pub fn len(&self) -> u64 {
        u64::from(self.last) - u64::from(self.first) + 1
    }

    /// Never true: a range names at least one word (for clippy's `len` without `is_empty`).
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// `w:<a>..w:<b>`, or `w:<a>` for one word.
impl fmt::Display for WordRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.first == self.last {
            write!(f, "w:{}", self.first)
        } else {
            write!(f, "w:{}..w:{}", self.first, self.last)
        }
    }
}

/// What a resolved word range echoes: its indices, its display text (the words joined by one
/// space), its source span in milliseconds (the first word's start to the last word's end) and,
/// for a clip, that span on the timeline (exact rationals, held inside the clip's extent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WordEcho {
    pub words: [u32; 2],
    pub text: String,
    pub source_ms: [u64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<[Rational; 2]>,
}

fn invalid(reason: &str, message: impl Into<String>, mut details: Value) -> CoreError {
    details["reason"] = json!(reason);
    CoreError::new("WORD_RANGE_INVALID", message).with_details(details)
}

const GRAMMAR_FIX: &str = "write words as w:<a>..w:<b> (0-based, inclusive) or w:<a>";

/// A canonical decimal `u32`: digits only, no leading zero, at most `u32::MAX`.
fn index(s: &str) -> Option<u32> {
    let canonical =
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    canonical.then(|| s.parse().ok()).flatten()
}

/// Parses `w:<a>..w:<b>` (inclusive) or `w:<a>`. Indices are canonical decimals (no sign, no
/// leading zero) within `u32`; anything else is `WORD_RANGE_INVALID {reason: syntax, input}`,
/// and `a > b` is `{reason: reversed, input}`.
pub fn parse_words(s: &str) -> Result<WordRange, CoreError> {
    let syntax = || {
        invalid(
            "syntax",
            format!("{s:?} is not a word range"),
            json!({"input": s}),
        )
        .with_fix(GRAMMAR_FIX)
    };
    let one = |part: &str| part.strip_prefix("w:").and_then(index).ok_or_else(syntax);
    let (first, last) = match s.split_once("..") {
        Some((a, b)) => (one(a)?, one(b)?),
        None => {
            let a = one(s)?;
            (a, a)
        }
    };
    if first > last {
        return Err(invalid(
            "reversed",
            format!("{s:?} runs backwards: w:{first} is after w:{last}"),
            json!({"input": s}),
        )
        .with_fix(format!("write w:{last}..w:{first}")));
    }
    Ok(WordRange { first, last })
}

/// A word's midpoint, in half-milliseconds (`startMs + endMs`).
fn mid2(w: &TWord) -> u128 {
    u128::from(w.start_ms) + u128::from(w.end_ms)
}

/// The words a source span shows: those whose **midpoint** lies in `[startMs, endMs)`, so the
/// two pieces of a split clip own each word exactly once. Words are in order and do not
/// overlap, so the set is one contiguous range; `None` when it is empty.
pub fn words_within(t: &Transcript, within: Span) -> Option<WordRange> {
    let (lo, hi) = (
        2 * u128::from(within.start_ms),
        2 * u128::from(within.end_ms),
    );
    let first = t.words.partition_point(|w| mid2(w) < lo);
    let end = t.words.partition_point(|w| mid2(w) < hi);
    (first < end).then(|| WordRange {
        first: first as u32,
        last: (end - 1) as u32,
    })
}

/// `⌈r × 1000⌉` in milliseconds, held at 0 below.
fn ceil_ms(r: Rational) -> u64 {
    let n = i128::from(r.num()) * 1000;
    let d = i128::from(r.den());
    let q = n.div_euclid(d) + i128::from(n.rem_euclid(d) != 0);
    q.clamp(0, i128::from(u64::MAX)) as u64
}

fn clip_parts(item: &Item) -> Result<(Rational, Rational), CoreError> {
    match &item.body {
        ItemBody::Clip {
            source_in, speed, ..
        } => Ok((*source_in, *speed)),
        _ => Err(CoreError::new(
            "INVALID_OP",
            format!(
                "item {} is not a clip: only a clip reads a transcript",
                item.id
            ),
        )
        .with_details(json!({"item": item.id}))),
    }
}

/// A clip's source range, `[sourceIn, sourceIn + duration × speed)`, in milliseconds: each edge
/// is rounded **up** to the next whole millisecond (transcript times are whole milliseconds),
/// so the pieces of a split share their edge. Only a clip has one (else `INVALID_OP`).
pub fn clip_span(item: &Item) -> Result<Span, CoreError> {
    let (source_in, speed) = clip_parts(item)?;
    let out = source_in.checked_add(item.duration.checked_mul(speed)?)?;
    Ok(Span {
        start_ms: ceil_ms(source_in),
        end_ms: ceil_ms(out),
    })
}

/// Checks `r` against the transcript (`outOfRange {words}` past its last word) and, when a
/// clip's span is given, against the words it shows (`outsideClip {clip}`, `clip` being the
/// range it shows, or `null` when it shows none).
pub fn check_range(t: &Transcript, within: Option<Span>, r: WordRange) -> Result<(), CoreError> {
    let n = t.words.len();
    if r.last as usize >= n {
        return Err(invalid(
            "outOfRange",
            format!("{r} is past the transcript's {n} words"),
            json!({"range": r.to_string(), "words": n}),
        )
        .with_fix(match n {
            0 => "the transcript has no words".to_string(),
            _ => format!("use indices w:0..w:{}", n - 1),
        }));
    }
    if let Some(span) = within {
        let shown = words_within(t, span);
        let inside = shown.is_some_and(|s| s.first <= r.first && r.last <= s.last);
        if !inside {
            let clip = shown.map(|s| s.to_string());
            return Err(invalid(
                "outsideClip",
                format!("{r} is outside the clip's words"),
                json!({"range": r.to_string(), "clip": clip}),
            )
            .with_fix(match clip {
                Some(c) => format!("the clip shows {c}"),
                None => "the clip shows no words of this transcript".to_string(),
            }));
        }
    }
    Ok(())
}

/// The normalised form a quote is matched in: case-folded, every character that is neither a
/// letter, a digit nor whitespace dropped, and the whitespace collapsed to one space.
pub fn normalise(s: &str) -> String {
    let kept: String = s
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every whole-word match of the quote's tokens in the transcript, in order.
fn quote_matches(t: &Transcript, quote: &[String]) -> Vec<WordRange> {
    // The display text's tokens, each with its word and whether it starts or ends that word.
    let mut tokens: Vec<(String, u32, bool, bool)> = Vec::new();
    for (i, w) in t.words.iter().enumerate() {
        let norm = normalise(&w.text);
        let parts: Vec<&str> = norm.split(' ').filter(|p| !p.is_empty()).collect();
        let k = parts.len();
        for (j, p) in parts.into_iter().enumerate() {
            tokens.push((p.to_string(), i as u32, j == 0, j + 1 == k));
        }
    }
    let q = quote.len();
    if q == 0 || tokens.len() < q {
        return Vec::new();
    }
    (0..=tokens.len() - q)
        .filter(|&i| {
            let window = &tokens[i..i + q];
            window[0].2
                && window[q - 1].3
                && window.iter().zip(quote).all(|(tok, want)| tok.0 == *want)
        })
        .map(|i| WordRange {
            first: tokens[i].1,
            last: tokens[i + q - 1].1,
        })
        .collect()
}

/// Finds `quote` in the words the span shows: it must match whole words of the normalised
/// display text ([`normalise`]; a word of punctuation alone is passed over) **exactly once**.
/// No match is `WORD_RANGE_INVALID {reason: quoteNotFound, quote, candidates, count}`, the
/// candidates being matches elsewhere in the transcript (outside the span); several are
/// `{reason: quoteAmbiguous, quote, candidates, count}`. Candidates are `w:` ranges, at most
/// [`MAX_QUOTE_CANDIDATES`]; `count` is the total.
pub fn find_quote(t: &Transcript, within: Span, quote: &str) -> Result<WordRange, CoreError> {
    let want: Vec<String> = normalise(quote)
        .split(' ')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect();
    let all = quote_matches(t, &want);
    let shown = words_within(t, within);
    let inside = |m: &WordRange| shown.is_some_and(|s| s.first <= m.first && m.last <= s.last);
    let (hits, elsewhere): (Vec<WordRange>, Vec<WordRange>) = all.into_iter().partition(inside);
    let refuse = |reason: &str, message: String, list: &[WordRange], fix: &str| {
        let candidates: Vec<String> = list
            .iter()
            .take(MAX_QUOTE_CANDIDATES)
            .map(|m| m.to_string())
            .collect();
        invalid(
            reason,
            message,
            json!({"quote": quote, "candidates": candidates, "count": list.len()}),
        )
        .with_fix(fix)
    };
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(refuse(
            "quoteNotFound",
            format!("{quote:?} is not in the clip's words"),
            &elsewhere,
            "quote whole words of the transcript's display text, or address them with w:<a>..w:<b>",
        )),
        many => Err(refuse(
            "quoteAmbiguous",
            format!("{quote:?} matches {} times in the clip's words", many.len()),
            many,
            "quote more words, or address one of the candidates with w:<a>..w:<b>",
        )),
    }
}

/// The echo of `r` ([`WordEcho`]): checked first ([`check_range`], against the clip's span when
/// a clip is given). The timeline span maps the source span through the clip:
/// `start + (source − sourceIn) / speed`, held inside `[start, start + duration]` (a word the
/// clip's edge cuts shows only its visible part).
pub fn echo(t: &Transcript, r: WordRange, clip: Option<&Item>) -> Result<WordEcho, CoreError> {
    let span = clip.map(clip_span).transpose()?;
    check_range(t, span, r)?;
    let words = &t.words[r.first as usize..=r.last as usize];
    let text = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let source_ms = [words[0].start_ms, words[words.len() - 1].end_ms];
    let timeline = match clip {
        None => None,
        Some(item) => {
            let (source_in, speed) = clip_parts(item)?;
            let end = item.start.checked_add(item.duration)?;
            let at = |ms: u64| -> Result<Rational, CoreError> {
                let ms = i64::try_from(ms).map_err(|_| crate::time::overflow())?;
                let local = Rational::new(ms, 1000)?
                    .checked_sub(source_in)?
                    .checked_div(speed)?;
                Ok(item.start.checked_add(local)?.clamp(item.start, end))
            };
            Some([at(source_ms[0])?, at(source_ms[1])?])
        }
    };
    Ok(WordEcho {
        words: [r.first, r.last],
        text,
        source_ms,
        timeline,
    })
}
