//! The start and end rules (plan 8C Decision 24): which offset each boundary of an aligned word
//! takes.
//!
//! **Starts** always take the start corrector ([`StartRule::Corrector`], arch §27.4:
//! "starts use the learned correction"). **Ends** take one of Decision 24's pre-registered
//! candidates ([`EndRule::candidates`]): the raw CTC span end (today's rule), the raw end plus a
//! fixed −40 … +40 ms in 10 ms steps, the end corrector retrained in Task 24, or that corrector
//! plus −20 … +20 ms. Task 25 picks one per language; the choice is the analyzer's default
//! `endRules` param, so it is hashed into every recipe (Decision 1). Nothing outside the list
//! parses or applies: no candidate is added after scoring.
//!
//! **Applying** ([`apply`]): a corrector's prediction is rounded half away from zero to whole ms
//! and clamped to ±[`MAX_CORRECTION_MS`]; each boundary is then clamped, **after** the rule's
//! offsets, into the word's [`Limits`] ([`Limits::for_word`]: the window's owned time, cut at
//! the midpoints of the pauses to the neighbouring aligned words), so no rule moves an end past
//! the owned end and corrected neighbours never overlap. A word is never inverted: when its
//! corrected start would come later than [`MIN_WORD_MS`] before its end, the **start** yields
//! (the end rule is the gated, selected one): it moves to `end − MIN_WORD_MS`, not below the
//! lower limit, and only if the limits leave no room does the end move up to
//! `start + MIN_WORD_MS`, not above the upper one. So `start ≤ end` always holds, and since every boundary stays in its
//! limits and the pause between two aligned neighbours is cut at one point, the first's end is
//! never after the second's start.

use core::fmt;
use core::str::FromStr;

use fin_core::CoreError;
use serde::{Deserialize, Serialize};

use super::features::Features;
use super::gbt::Model;
use super::{Boundary, failed};
use crate::ctc::{ChunkAlignment, WordTime};

/// The largest offset a corrector may move a boundary by.
pub const MAX_CORRECTION_MS: i64 = 200;
/// The shortest word a correction leaves (one CTC frame, the shortest raw span).
pub const MIN_WORD_MS: u64 = 20;
/// The pre-registered fixed offsets on the raw end (Decision 24), in order.
pub const RAW_OFFSETS_MS: [i16; 8] = [-40, -30, -20, -10, 10, 20, 30, 40];
/// The pre-registered fixed offsets on the corrected end, in order.
pub const CORRECTOR_OFFSETS_MS: [i16; 4] = [-20, -10, 10, 20];

/// How a word's end is placed: one of Decision 24's candidates. Its wire form is `raw`,
/// `raw+10`, `raw-40`, `corrector`, `corrector+20` …
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum EndRule {
    /// The raw CTC span end.
    RawCtc,
    /// The end corrector's offset on the raw end.
    Corrector,
    /// The raw end plus a fixed offset in ms (one of [`RAW_OFFSETS_MS`]).
    RawPlus(i16),
    /// The corrected end plus a fixed offset in ms (one of [`CORRECTOR_OFFSETS_MS`]).
    CorrectorPlus(i16),
}

impl EndRule {
    /// Every pre-registered candidate, in `PROTOCOL.md`'s order: raw, raw ± offsets,
    /// corrector, corrector ± offsets (14 rules).
    pub fn candidates() -> Vec<EndRule> {
        let mut out = vec![EndRule::RawCtc];
        out.extend(RAW_OFFSETS_MS.iter().map(|&d| EndRule::RawPlus(d)));
        out.push(EndRule::Corrector);
        out.extend(
            CORRECTOR_OFFSETS_MS
                .iter()
                .map(|&d| EndRule::CorrectorPlus(d)),
        );
        out
    }

    /// Whether the rule is one of the candidates.
    pub fn is_registered(self) -> bool {
        match self {
            EndRule::RawCtc | EndRule::Corrector => true,
            EndRule::RawPlus(d) => RAW_OFFSETS_MS.contains(&d),
            EndRule::CorrectorPlus(d) => CORRECTOR_OFFSETS_MS.contains(&d),
        }
    }

    /// Whether it needs the end corrector.
    pub fn needs_corrector(self) -> bool {
        matches!(self, EndRule::Corrector | EndRule::CorrectorPlus(_))
    }
}

impl fmt::Display for EndRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EndRule::RawCtc => f.write_str("raw"),
            EndRule::Corrector => f.write_str("corrector"),
            EndRule::RawPlus(d) => write!(f, "raw{d:+}"),
            EndRule::CorrectorPlus(d) => write!(f, "corrector{d:+}"),
        }
    }
}

impl FromStr for EndRule {
    type Err = CoreError;

    /// The wire form of a registered rule; anything else is `INVALID_REQUEST`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let refuse = || {
            CoreError::new(
                "INVALID_REQUEST",
                format!("end rule `{s}` is not a pre-registered candidate"),
            )
        };
        let offset = |rest: &str| -> Option<i16> {
            let sign = rest.chars().next().filter(|c| *c == '+' || *c == '-')?;
            let digits = &rest[1..];
            if digits.is_empty()
                || !digits.bytes().all(|b| b.is_ascii_digit())
                || digits.starts_with('0')
            {
                return None;
            }
            let v: i16 = digits.parse().ok()?;
            Some(if sign == '-' { -v } else { v })
        };
        let rule = match s {
            "raw" => EndRule::RawCtc,
            "corrector" => EndRule::Corrector,
            _ => {
                if let Some(rest) = s.strip_prefix("corrector") {
                    EndRule::CorrectorPlus(offset(rest).ok_or_else(refuse)?)
                } else if let Some(rest) = s.strip_prefix("raw") {
                    EndRule::RawPlus(offset(rest).ok_or_else(refuse)?)
                } else {
                    return Err(refuse());
                }
            }
        };
        if !rule.is_registered() {
            return Err(refuse());
        }
        Ok(rule)
    }
}

impl TryFrom<String> for EndRule {
    type Error = String;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse().map_err(|e: CoreError| e.message)
    }
}

impl From<EndRule> for String {
    fn from(r: EndRule) -> String {
        r.to_string()
    }
}

/// How a word's start is placed: always the start corrector (wire form `corrector`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StartRule {
    #[default]
    Corrector,
}

/// A word's two rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub start: StartRule,
    pub end: EndRule,
}

/// The boundary models: the start corrector always, the end corrector when an end rule needs
/// it.
#[derive(Debug, Clone, Copy)]
pub struct Correctors<'a> {
    pub start: &'a Model,
    pub end: Option<&'a Model>,
}

/// A word's start and end features ([`super::features::extract`]).
#[derive(Debug, Clone, Copy)]
pub struct WordFeatures<'a> {
    pub start: &'a Features,
    pub end: &'a Features,
}

/// The time a word may occupy, ms (`lo_ms ≤ hi_ms`); [`Limits::for_word`] gives the one the
/// pipeline uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub lo_ms: u64,
    pub hi_ms: u64,
}

impl Limits {
    /// Word `word`'s limits in its chunk: the window's **owned** time (Task 8: the time up to
    /// the midpoint of the pause to each neighbouring chunk), cut at the [`midpoint_ms`] of the
    /// pause from the nearest preceding aligned word's raw end to this word's raw start, and of
    /// the pause from its raw end to the nearest following aligned word's raw start. Two aligned
    /// neighbours share that cut (one's `hi_ms` is the next one's `lo_ms`), so their corrected
    /// times never overlap, a positive end offset never carries a chunk's last word into the
    /// next chunk, and words with no pause between them keep their raw boundary. Unaligned
    /// words take no part: the pause between the aligned words around them is split as if they
    /// were not there. `None` for an unaligned word or an index outside the chunk. Raw spans
    /// never overlap and lie in the owned time, so `lo_ms ≤ raw start ≤ raw end ≤ hi_ms`.
    pub fn for_word(chunk: &ChunkAlignment, word: usize) -> Option<Limits> {
        let raw = chunk.times.get(word).copied().flatten()?;
        let prev = chunk.times[..word]
            .iter()
            .rev()
            .find_map(|t| *t)
            .map(|t| midpoint_ms(t.end_ms, raw.start_ms));
        let next = chunk.times[word + 1..]
            .iter()
            .find_map(|t| *t)
            .map(|t| midpoint_ms(raw.end_ms, t.start_ms));
        let w = &chunk.window;
        Some(Limits {
            lo_ms: prev.map_or(w.own_start_ms, |p| p.max(w.own_start_ms)),
            hi_ms: next.map_or(w.own_end_ms, |n| n.min(w.own_end_ms)),
        })
    }
}

/// The cut in the pause `a ≤ b` between two words: `a + (b − a) / 2`, rounded **down** to whole
/// ms (raw times in one window differ by whole 20 ms frames, so the halving is exact there).
/// Both neighbours use this one value, so they cannot cross however it rounds. With `a > b`
/// (never so for raw spans) it is `a`.
pub fn midpoint_ms(a: u64, b: u64) -> u64 {
    a + b.saturating_sub(a) / 2
}

/// A corrector's offset: its prediction rounded half away from zero and clamped to
/// ±[`MAX_CORRECTION_MS`].
pub fn correction_ms(model: &Model, features: &Features) -> i64 {
    let ms = libm::round(model.predict(features));
    let max = MAX_CORRECTION_MS as f64;
    ms.clamp(-max, max) as i64
}

/// The word's corrected time (the module docs give the rule). An unregistered end rule, a
/// corrector rule without an end model, a model of the wrong target or inverted limits is
/// `ANALYSIS_FAILED`.
pub fn apply(
    raw: WordTime,
    rules: Rules,
    models: &Correctors<'_>,
    features: &WordFeatures<'_>,
    limits: Limits,
) -> Result<WordTime, CoreError> {
    if limits.lo_ms > limits.hi_ms {
        return Err(failed(format!(
            "limits {}..{} ms are inverted",
            limits.lo_ms, limits.hi_ms
        )));
    }
    if !rules.end.is_registered() {
        return Err(failed(format!(
            "end rule {} is not pre-registered",
            rules.end
        )));
    }
    if models.start.target() != Boundary::Start {
        return Err(failed("the start corrector is not a start model"));
    }
    let StartRule::Corrector = rules.start;
    let ds = correction_ms(models.start, features.start);
    let de = match rules.end {
        EndRule::RawCtc => 0,
        EndRule::RawPlus(d) => i64::from(d),
        EndRule::Corrector | EndRule::CorrectorPlus(_) => {
            let end = models
                .end
                .ok_or_else(|| failed(format!("end rule {} needs the end corrector", rules.end)))?;
            if end.target() != Boundary::End {
                return Err(failed("the end corrector is not an end model"));
            }
            let extra = match rules.end {
                EndRule::CorrectorPlus(d) => i64::from(d),
                _ => 0,
            };
            correction_ms(end, features.end) + extra
        }
    };
    let clamp = |ms: i64| ms.clamp(limits.lo_ms as i64, limits.hi_ms as i64) as u64;
    let mut start = clamp(raw.start_ms as i64 + ds);
    let mut end = clamp(raw.end_ms as i64 + de);
    if start + MIN_WORD_MS > end {
        start = end.saturating_sub(MIN_WORD_MS).max(limits.lo_ms);
        if start + MIN_WORD_MS > end {
            end = (start + MIN_WORD_MS).min(limits.hi_ms);
        }
    }
    Ok(WordTime {
        start_ms: start,
        end_ms: end,
    })
}
