//! Word addressing over transcripts (arch §9.2, plan 8C Decision 4).
//!
//! - `w:<a>..w:<b>` names words `a` to `b` of a transcript, 0-based and **inclusive** of both
//!   ends (`w:182..w:240` is 59 words); `w:<a>` alone is one word ([`parse_words`]).
//! - Indices are the **transcript's**, never a clip's: a clip shows the words its source range
//!   covers ([`clip_span`], [`words_within`]; its edges are exact rationals, never rounded) with
//!   their global indices, and a range outside them is refused ([`check_range`]).
//! - `--quote "<text>"` matches the **display** text (never the spoken form), normalised:
//!   case-folded (full Unicode folding), punctuation dropped, whitespace collapsed
//!   ([`normalise`]); it must match whole words exactly once in the clip's range
//!   ([`find_quote`]).
//! - Every resolution echoes `{words, text, sourceMs, timeline}` ([`echo`]).
//!
//! Refusals are `WORD_RANGE_INVALID {reason, words, …}`: `words` is what the caller addressed,
//! as given (the `w:` range, or the quote's text), and `reason` is one of `syntax`, `reversed`,
//! `outOfRange` (with `transcriptWords`), `outsideClip` (with `clip`), `quoteNotFound` or
//! `quoteAmbiguous` (both with `candidates` and `count`).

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
    /// The number of words, `last − first + 1`. A reversed range (`first > last`, which only a
    /// hand-built or deserialised one can be; [`check_range`] refuses it) has none.
    pub fn len(&self) -> u64 {
        (u64::from(self.last) + 1).saturating_sub(u64::from(self.first))
    }

    /// True only for a reversed range: a parsed one names at least one word.
    pub fn is_empty(&self) -> bool {
        self.first > self.last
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

/// A source window `[start, end)` in seconds with exact rational edges: a clip's edge need not
/// fall on a whole millisecond, and is never rounded to one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRange {
    pub start: Rational,
    pub end: Rational,
}

impl SourceRange {
    /// The window of a span of whole milliseconds, `[startMs, endMs)`.
    pub fn from_ms(span: Span) -> Result<SourceRange, CoreError> {
        let at = |ms: u64| -> Result<Rational, CoreError> {
            Rational::new(
                i64::try_from(ms).map_err(|_| crate::time::overflow())?,
                1000,
            )
        };
        Ok(SourceRange {
            start: at(span.start_ms)?,
            end: at(span.end_ms)?,
        })
    }
}

pub(crate) fn invalid(reason: &str, message: impl Into<String>, mut details: Value) -> CoreError {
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
/// leading zero) within `u32`; anything else is `WORD_RANGE_INVALID {reason: syntax, words}`,
/// and `a > b` is `{reason: reversed, words}`, `words` being the input.
pub fn parse_words(s: &str) -> Result<WordRange, CoreError> {
    let syntax = || {
        invalid(
            "syntax",
            format!("{s:?} is not a word range"),
            json!({"words": s}),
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
            json!({"words": s}),
        )
        .with_fix(format!("write w:{last}..w:{first}")));
    }
    Ok(WordRange { first, last })
}

/// Whether a word's midpoint, `(startMs + endMs) / 2` ms, is before `at` seconds, compared
/// exactly as `(startMs + endMs) × den < 2000 × num` in `u128` (the left side is below
/// `2⁶⁵ × 2⁶³`). Nothing is before a negative `at`.
fn mid_before(w: &TWord, at: Rational) -> bool {
    let Ok(edge) = u128::try_from(2000 * i128::from(at.num())) else {
        return false;
    };
    let mid2 = u128::from(w.start_ms) + u128::from(w.end_ms);
    mid2 * u128::from(at.den().unsigned_abs()) < edge
}

/// The words a source window shows: those whose **midpoint** lies in `[start, end)`, against
/// the window's exact edges, so the two pieces of a split clip own each word exactly once.
/// Words are in order and do not overlap, so the set is one contiguous range; `None` when it
/// is empty.
pub fn words_within(t: &Transcript, within: SourceRange) -> Option<WordRange> {
    let first = t.words.partition_point(|w| mid_before(w, within.start));
    let end = t.words.partition_point(|w| mid_before(w, within.end));
    (first < end).then(|| WordRange {
        first: first as u32,
        last: (end - 1) as u32,
    })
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

/// A clip's source range, `[sourceIn, sourceIn + duration × speed)`, exactly (so the pieces of
/// a split share their edge). Only a clip has one (else `INVALID_OP`).
pub fn clip_span(item: &Item) -> Result<SourceRange, CoreError> {
    let (source_in, speed) = clip_parts(item)?;
    let end = source_in.checked_add(item.duration.checked_mul(speed)?)?;
    Ok(SourceRange {
        start: source_in,
        end,
    })
}

/// Checks `r`, whose `words` every refusal carries: a reversed range (`first > last`, built by
/// hand or deserialised) is `reversed`; one past the transcript's last word is
/// `outOfRange {transcriptWords}`; and, when a clip's window is given, one outside the words it
/// shows is `outsideClip {clip}`, `clip` being the range it shows (`null` when it shows none).
pub fn check_range(
    t: &Transcript,
    within: Option<SourceRange>,
    r: WordRange,
) -> Result<(), CoreError> {
    if r.is_empty() {
        let forwards = WordRange {
            first: r.last,
            last: r.first,
        };
        return Err(invalid(
            "reversed",
            format!("{r} runs backwards: w:{} is after w:{}", r.first, r.last),
            json!({"words": r.to_string()}),
        )
        .with_fix(format!("write {forwards}")));
    }
    let n = t.words.len();
    if r.last as usize >= n {
        return Err(invalid(
            "outOfRange",
            format!("{r} is past the transcript's {n} words"),
            json!({"words": r.to_string(), "transcriptWords": n}),
        )
        .with_fix(match n {
            0 => "the transcript has no words".to_string(),
            _ => format!("use indices w:0..w:{}", n - 1),
        }));
    }
    if let Some(window) = within {
        let shown = words_within(t, window);
        let inside = shown.is_some_and(|s| s.first <= r.first && r.last <= s.last);
        if !inside {
            let clip = shown.map(|s| s.to_string());
            return Err(invalid(
                "outsideClip",
                format!("{r} is outside the clip's words"),
                json!({"words": r.to_string(), "clip": clip}),
            )
            .with_fix(match clip {
                Some(c) => format!("the clip shows {c}"),
                None => "the clip shows no words of this transcript".to_string(),
            }));
        }
    }
    Ok(())
}

/// Full Unicode case folding of one character: lowercase, uppercase, then lowercase again, with
/// std's full (multi-character, context-free) mappings. Lowercasing alone misses the foldings
/// that only exist through uppercase (`ß`, `ẞ` and `SS` all fold to `ss`, `ﬁ` to `fi`, `ſ` to
/// `s`, `µ` to `μ`, `ᾳ` to `αι`); the first lowercase puts every case variant of a letter on
/// one path (`ẞ` → `ß` → `SS` → `ss`). Like CaseFolding.txt's full folding it ignores language
/// (no Turkic dotless i). The tables are the toolchain's (pinned by `rust-toolchain.toml`), so
/// the fold is the same on every target, wasm32 included, and needs no dependency.
///
/// The one exception is `ı` (U+0131, dotless i): the round trip would join it with `i` (its
/// uppercase is `I`), which full folding keeps apart, so it folds to itself. Checked against
/// CaseFolding.txt (through `unicase` 2.9, in an archived spike) for every scalar value.
fn fold_into(c: char, out: &mut String) {
    if c == DOTLESS_I {
        out.push(c);
    } else {
        out.extend(
            c.to_lowercase()
                .flat_map(char::to_uppercase)
                .flat_map(char::to_lowercase),
        );
    }
}

const DOTLESS_I: char = '\u{131}';

/// The normalised form a quote is matched in: case-folded ([`fold_into`]), then every character
/// that is neither a letter, a digit nor whitespace dropped (after folding, so a mark the fold
/// adds, as in `İ` → `i̇`, goes too), and the whitespace collapsed to one space.
pub fn normalise(s: &str) -> String {
    let mut folded = String::with_capacity(s.len());
    for c in s.chars() {
        fold_into(c, &mut folded);
    }
    let kept: String = folded
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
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

/// Finds `quote` in the words a clip's window shows (`None`: the whole transcript, as for an
/// asset's): it must match whole words of the normalised display text ([`normalise`]; a word of
/// punctuation alone is passed over) **exactly once**. No match is
/// `WORD_RANGE_INVALID {reason: quoteNotFound, words, candidates, count}`, `words` being the
/// quote as given and the candidates its matches elsewhere in the transcript (outside the
/// window); several are `{reason: quoteAmbiguous, words, candidates, count}`. Candidates are
/// `w:` ranges, at most [`MAX_QUOTE_CANDIDATES`]; `count` is the total.
pub fn find_quote(
    t: &Transcript,
    within: Option<SourceRange>,
    quote: &str,
) -> Result<WordRange, CoreError> {
    let want: Vec<String> = normalise(quote)
        .split(' ')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect();
    let all = quote_matches(t, &want);
    let shown = match within {
        Some(window) => words_within(t, window),
        None => t.words.len().checked_sub(1).map(|last| WordRange {
            first: 0,
            last: last as u32,
        }),
    };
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
            json!({"words": quote, "candidates": candidates, "count": list.len()}),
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

/// The echo of `r` ([`WordEcho`]): checked first ([`check_range`], against the clip's window
/// when a clip is given), so a reversed range is refused before any indexing. The timeline span
/// maps the source span through the clip: `start + (source − sourceIn) / speed`, held inside
/// `[start, start + duration]` (a word the clip's edge cuts shows only its visible part).
pub fn echo(t: &Transcript, r: WordRange, clip: Option<&Item>) -> Result<WordEcho, CoreError> {
    let window = clip.map(clip_span).transpose()?;
    check_range(t, window, r)?;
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
