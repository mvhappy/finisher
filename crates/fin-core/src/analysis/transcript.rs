//! The transcript artifact, kv 1 (pl §8.3, plan 8C Decision 2), and its validation.
//!
//! Times are integer milliseconds of **source** time (the caption grid, core §5.5). The host
//! parses the plugin's file **as a copy** and validates it ([`Transcript::from_json`]); any
//! failure is `PLUGIN_OUTPUT_INVALID {reason: schema, rule, at?}`, `rule` naming the broken
//! rule and `at` a JSON pointer to the offending entry.

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::error::CoreError;

/// The transcript artifact's kind version.
pub const TRANSCRIPT_KV: u32 = 1;
/// At most 2²⁰ words.
pub const MAX_WORDS: usize = 1 << 20;
/// At most 256 bytes of UTF-8 in a word's `text` and in its `spoken` form (so one word always
/// fits an `analysis.get` page).
pub const MAX_WORD_BYTES: usize = 256;
/// At most 64 MiB of JSON.
pub const MAX_JSON_BYTES: usize = 64 << 20;

/// How a word's times were found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WordTiming {
    /// From the aligner's word span (with the start correction).
    Aligned,
    /// Interpolated between aligned neighbours (the aligner gave no span).
    Interpolated,
    /// The recogniser's own timing (no aligner for the language).
    Asr,
}

/// One word: display `text`, its `spoken` form when number verbalisation changed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "TranscriptWord")]
pub struct TWord {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoken: Option<String>,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Confidence in [0, 1].
    pub conf: f64,
    pub timing: WordTiming,
    /// Reserved for diarization (cut from v1, pl §1.3): always absent in kv 1. A present key
    /// reads as `Some` whatever it holds (`null` included), so [`Transcript::validate`]
    /// refuses it and a stored artifact never carries the key.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    #[schemars(with = "Option<String>")]
    pub speaker: Option<String>,
    /// From the closed per-language filler list (`fin-speech`'s assembler).
    pub filler: bool,
}

/// A segment (a sentence or a phrase): its time span and its word range `[first, end)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "TranscriptSegment")]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub words: [u32; 2],
}

/// A span of source time, `[startMs, endMs]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "MsSpan")]
pub struct Span {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// The models that made the transcript (ids from the analyzer's manifest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TranscriptModels {
    pub asr: String,
    pub aligner: String,
    pub corrector: String,
}

/// The transcript artifact (kv [`TRANSCRIPT_KV`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Transcript {
    /// BCP 47 (`en`, `pt-BR`).
    pub language: String,
    pub models: TranscriptModels,
    pub words: Vec<TWord>,
    pub segments: Vec<Segment>,
    pub silences: Vec<Span>,
}

/// A present `speaker` key, whatever its value: a string as itself, anything else (`null`
/// included) as its JSON text.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Some(match Value::deserialize(d)? {
        Value::String(s) => s,
        other => other.to_string(),
    }))
}

/// The bounds [`Transcript::validate`] applies; the crate's tests reduce them.
struct Limits {
    words: usize,
    json_bytes: usize,
}

const LIMITS: Limits = Limits {
    words: MAX_WORDS,
    json_bytes: MAX_JSON_BYTES,
};

/// Counts the bytes `serde_json` writes, failing as soon as they pass `cap` (so an oversized
/// transcript is never written out in full).
struct Counter {
    bytes: usize,
    cap: usize,
}

impl std::io::Write for Counter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.bytes = self.bytes.saturating_add(buf.len());
        if self.bytes > self.cap {
            return Err(std::io::Error::other("over the cap"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn invalid(rule: &str, at: Option<String>, message: impl Into<String>) -> CoreError {
    let mut details = json!({"reason": "schema", "rule": rule});
    if let Some(at) = at {
        details["at"] = json!(at);
    }
    CoreError::new("PLUGIN_OUTPUT_INVALID", message).with_details(details)
}

/// Whether a transcript string may not hold `c`: C0 and C1 controls, the bidi marks,
/// embeddings, overrides and isolates, and the line and paragraph separators. Public so the
/// speech stages drop exactly what [`Transcript::validate`] refuses.
pub fn forbidden_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{2028}'
                | '\u{2029}'
        )
}

/// `[a-z]{2,3}` then `-` subtags of 1–8 ASCII letters or digits.
fn bcp47(s: &str) -> bool {
    let mut parts = s.split('-');
    let primary = parts.next().unwrap_or("");
    (2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn check_text(s: &str, field: &str, at: &str) -> Result<(), CoreError> {
    if s.trim().is_empty() {
        return Err(invalid(
            "wordEmpty",
            Some(at.into()),
            format!("{field} is empty or whitespace"),
        ));
    }
    if s.len() > MAX_WORD_BYTES {
        return Err(invalid(
            "wordBytes",
            Some(at.into()),
            format!("{field} is {} bytes, over {MAX_WORD_BYTES}", s.len()),
        ));
    }
    if s.chars().any(forbidden_char) {
        return Err(invalid(
            "wordCharacter",
            Some(at.into()),
            format!("{field} holds a control or bidi character"),
        ));
    }
    Ok(())
}

fn check_span(start: u64, end: u64, duration_ms: u64, at: &str) -> Result<(), CoreError> {
    if start > end {
        return Err(invalid(
            "spanOrder",
            Some(at.into()),
            format!("starts at {start} ms, after its end {end} ms"),
        ));
    }
    if end > duration_ms {
        return Err(invalid(
            "duration",
            Some(at.into()),
            format!("ends at {end} ms, past the input's {duration_ms} ms"),
        ));
    }
    Ok(())
}

impl Transcript {
    /// Parses a transcript file's bytes (unknown fields refused) and validates it.
    pub fn from_json(bytes: &[u8], duration_ms: u64) -> Result<Transcript, CoreError> {
        if bytes.len() > MAX_JSON_BYTES {
            return Err(invalid(
                "jsonSize",
                None,
                format!(
                    "the transcript is {} bytes, over {MAX_JSON_BYTES}",
                    bytes.len()
                ),
            ));
        }
        let t: Transcript = serde_json::from_slice(bytes)
            .map_err(|e| invalid("json", None, format!("the transcript does not parse: {e}")))?;
        t.validate(duration_ms)?;
        Ok(t)
    }

    /// Decision 2's rules, in this order: the language; the word count (≤ 2²⁰); per word its
    /// text and spoken form (not empty or whitespace alone, ≤ 256 bytes, no control or bidi
    /// character), `conf` in [0, 1], no `speaker`, `startMs ≤ endMs ≤ duration`; words in
    /// order and non-overlapping (`endMs ≤` the next `startMs`); segments: each with its span
    /// and a non-empty word range `[first, end)` whose span covers its words' times, in order
    /// (`segmentOrder`: a range or span before the previous one's end) and contiguous, together
    /// covering every word `[0, n)` (`segmentGap`: a gap, an uncovered head or tail, or words
    /// with no segment); per silence its span, silences in order and disjoint, none
    /// overlapping an **aligned** word; last, the serialised JSON is at most 64 MiB
    /// (`jsonSize`, measured with a counting writer, nothing kept).
    pub fn validate(&self, duration_ms: u64) -> Result<(), CoreError> {
        self.check(duration_ms, &LIMITS)
    }

    fn check(&self, duration_ms: u64, limits: &Limits) -> Result<(), CoreError> {
        if !bcp47(&self.language) {
            return Err(invalid(
                "language",
                Some("/language".into()),
                format!("{:?} is not a BCP 47 language tag", self.language),
            ));
        }
        if self.words.len() > limits.words {
            return Err(invalid(
                "wordCount",
                Some("/words".into()),
                format!("{} words, over {}", self.words.len(), limits.words),
            ));
        }
        let mut prev_end = 0u64;
        for (i, w) in self.words.iter().enumerate() {
            let at = format!("/words/{i}");
            check_text(&w.text, "a word's text", &at)?;
            if let Some(s) = &w.spoken {
                check_text(s, "a word's spoken form", &at)?;
            }
            if !(0.0..=1.0).contains(&w.conf) {
                return Err(invalid(
                    "conf",
                    Some(at),
                    format!("conf {} is outside [0, 1]", w.conf),
                ));
            }
            if w.speaker.is_some() {
                return Err(invalid(
                    "speaker",
                    Some(at),
                    "speaker is reserved: absent in kv 1",
                ));
            }
            check_span(w.start_ms, w.end_ms, duration_ms, &at)?;
            if i > 0 && w.start_ms < prev_end {
                return Err(invalid(
                    "wordOrder",
                    Some(at),
                    format!(
                        "starts at {} ms, before the previous word ends ({prev_end} ms)",
                        w.start_ms
                    ),
                ));
            }
            prev_end = w.end_ms;
        }
        self.validate_segments(duration_ms)?;
        self.validate_silences(duration_ms)?;
        let mut counter = Counter {
            bytes: 0,
            cap: limits.json_bytes,
        };
        if serde_json::to_writer(&mut counter, self).is_err() {
            return Err(invalid(
                "jsonSize",
                None,
                format!(
                    "the transcript serialises to over {} bytes",
                    limits.json_bytes
                ),
            ));
        }
        Ok(())
    }

    fn validate_segments(&self, duration_ms: u64) -> Result<(), CoreError> {
        let n = self.words.len() as u64;
        let (mut prev_word, mut prev_end) = (0u64, 0u64);
        for (i, s) in self.segments.iter().enumerate() {
            let at = format!("/segments/{i}");
            check_span(s.start_ms, s.end_ms, duration_ms, &at)?;
            let [first, end] = s.words.map(u64::from);
            if first >= end || end > n {
                return Err(invalid(
                    "segmentRange",
                    Some(at),
                    format!("word range [{first}, {end}) is empty or past the {n} words"),
                ));
            }
            if i > 0 && (first < prev_word || s.start_ms < prev_end) {
                return Err(invalid(
                    "segmentOrder",
                    Some(at),
                    "the segment overlaps or precedes the previous one",
                ));
            }
            if first != prev_word {
                return Err(invalid(
                    "segmentGap",
                    Some(at),
                    format!("words [{prev_word}, {first}) are in no segment"),
                ));
            }
            let (a, b) = (&self.words[first as usize], &self.words[end as usize - 1]);
            if s.start_ms > a.start_ms || s.end_ms < b.end_ms {
                return Err(invalid(
                    "segmentCover",
                    Some(at),
                    "the segment's span does not cover its words",
                ));
            }
            (prev_word, prev_end) = (end, s.end_ms);
        }
        if prev_word != n {
            return Err(invalid(
                "segmentGap",
                Some("/segments".into()),
                format!("words [{prev_word}, {n}) are in no segment"),
            ));
        }
        Ok(())
    }

    fn validate_silences(&self, duration_ms: u64) -> Result<(), CoreError> {
        let mut prev_end = 0u64;
        for (i, s) in self.silences.iter().enumerate() {
            let at = format!("/silences/{i}");
            check_span(s.start_ms, s.end_ms, duration_ms, &at)?;
            if i > 0 && s.start_ms < prev_end {
                return Err(invalid(
                    "silenceOrder",
                    Some(at),
                    "the silence overlaps or precedes the previous one",
                ));
            }
            prev_end = s.end_ms;
            // Words are ordered and disjoint, so their ends are sorted: start from the first
            // word ending after the silence starts and stop at the first starting after it ends.
            let from = self.words.partition_point(|w| w.end_ms <= s.start_ms);
            let hit = self.words[from..]
                .iter()
                .take_while(|w| w.start_ms < s.end_ms)
                .position(|w| w.timing == WordTiming::Aligned && overlaps(w.start_ms, w.end_ms, s));
            if let Some(k) = hit {
                return Err(invalid(
                    "silenceOverlapsWord",
                    Some(at),
                    format!("the silence overlaps aligned word {}", from + k),
                ));
            }
        }
        Ok(())
    }
}

/// A word overlaps a silence when their open interiors meet; a zero-length word overlaps when
/// it lies strictly inside the silence.
fn overlaps(start: u64, end: u64, s: &Span) -> bool {
    if start == end {
        s.start_ms < start && start < s.end_ms
    } else {
        start < s.end_ms && s.start_ms < end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(i: u64) -> TWord {
        TWord {
            text: "a".into(),
            spoken: None,
            start_ms: i,
            end_ms: i,
            conf: 1.0,
            timing: WordTiming::Asr,
            speaker: None,
            filler: false,
        }
    }

    fn of(n: u64) -> Transcript {
        Transcript {
            language: "en".into(),
            models: TranscriptModels {
                asr: "a".into(),
                aligner: "b".into(),
                corrector: "c".into(),
            },
            words: (0..n).map(word).collect(),
            segments: vec![Segment {
                start_ms: 0,
                end_ms: n,
                words: [0, n as u32],
            }],
            silences: Vec::new(),
        }
    }

    fn rule(r: Result<(), CoreError>) -> String {
        r.unwrap_err().details["rule"].as_str().unwrap().to_string()
    }

    #[test]
    fn word_count_boundary_on_a_reduced_limit() {
        let limits = Limits {
            words: 4,
            json_bytes: MAX_JSON_BYTES,
        };
        of(4).check(10, &limits).expect("exactly the limit passes");
        assert_eq!(rule(of(5).check(10, &limits)), "wordCount");
    }

    #[test]
    fn json_size_boundary_on_a_reduced_limit() {
        let t = of(3);
        let len = serde_json::to_vec(&t).unwrap().len();
        let at = |json_bytes| Limits {
            words: MAX_WORDS,
            json_bytes,
        };
        t.check(10, &at(len)).expect("exactly the limit passes");
        assert_eq!(rule(t.check(10, &at(len - 1))), "jsonSize");
        assert_eq!(rule(t.check(10, &at(0))), "jsonSize");
    }

    #[test]
    fn the_real_limits_are_decision_2s() {
        assert_eq!(LIMITS.words, 1 << 20);
        assert_eq!(LIMITS.json_bytes, 64 * 1024 * 1024);
    }
}
