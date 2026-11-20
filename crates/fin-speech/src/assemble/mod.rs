//! Transcript assembly (plan 8C Task 10, Decision 2): the recogniser's words of every VAD chunk,
//! their aligned and corrected times, and the chunks themselves become the [`Transcript`]
//! artifact, which is validated before it is returned.
//!
//! **Words** ([`asr_words`]): the decoders' pieces are joined as bytes and split at ASCII
//! whitespace; control and bidi characters are dropped, a word is cut to 256 bytes at a
//! character boundary, an empty word is dropped. A word's `conf` is the mean of the
//! probabilities of the tokens that gave it bytes.
//!
//! **Times** (per chunk, [`ChunkTiming`]):
//! - `aligned`: a display word takes the corrected times of its aligner words (Task 7 maps each
//!   spoken word to one display word; Task 9 corrects each aligned one), from the first aligned
//!   one's start to the last one's end ([`display_times`], [`chunk_timing`]).
//! - `interpolated`: a run of display words with no aligned aligner word (no letters, as `€`
//!   whose words went onto the amount, or letters the aligner did not place) shares the slot
//!   between its neighbours in the chunk: from the previous word's end (or the chunk's start) to
//!   the next one's start (or the chunk's end), kept inside the words around it in the whole
//!   transcript. Each of the run's `k` words first gets `min(`[`MIN_INTERP_MS`]`, slot / k)`,
//!   and the rest of the slot is shared by the words' character counts (prefix sums, rounded
//!   down), so the words are contiguous and in order. **A short slot borrows**: Task 9 cuts the
//!   pause between two aligned words at one point, and both may grow to it, so a slot can be
//!   zero; when it holds less than `k ·` [`MIN_INTERP_MS`], the shortfall is taken from the
//!   neighbours, half (rounded up) from the previous word's end and the rest from the next
//!   word's start, then whatever one side could not give from the other; a neighbour never
//!   gives below [`MIN_INTERP_MS`] of its own (and a shorter one gives nothing), and a chunk
//!   edge with no neighbour gives the free time up to the transcript's previous (or next)
//!   word. Only when neither side can give do the run's words share a shorter slot, down to
//!   zero length at one instant (valid: `startMs ≤ endMs`, and silences skip unaligned words).
//! - `asr`: when the aligner failed for the whole chunk ([`ChunkTiming::AlignerFailed`]), the
//!   recogniser's own times (Parakeet's frames) clamped into the chunk and in order (a word is
//!   zero-length when Parakeet emits it at the frame where the next one starts); whisper has
//!   none, so its words share the chunk as an interpolated run does.
//!
//! **The rest.** `spoken` is the word's verbalised form (Task 7, over the chunk's words) when
//! it differs from the text, is not empty (`€` before an amount) and fits 256 bytes; `filler`
//! is membership of [`FILLERS`] (the word folded, its surrounding punctuation dropped);
//! segments end after a word ending in sentence punctuation (`.`, `!`, `?`, `…` and the CJK
//! full stops, before closing quotes and brackets) and at each chunk's last word; silences are
//! the gaps of at least [`SILENCE_MIN_MS`] between two consecutive words that are both aligned.
//! [`Transcript::validate`] then runs; a failure is an assembly bug, `ANALYSIS_FAILED {stage:
//! "assemble", rule, at}`.

mod fillers;
mod interp;
mod words;

use fin_core::CoreError;
use fin_core::analysis::{
    MAX_WORD_BYTES, Segment, Span, TWord, Transcript, TranscriptModels, WordTiming,
};

use crate::boundary::Boundary;
use crate::boundary::features::{self, Context};
use crate::boundary::rules::{self, Correctors, Limits, Rules, WordFeatures};
use crate::ctc::{Chunk, ChunkAlignment, WordTime};
use crate::normalise::AlignWord;
use crate::verbalise::{Lang, verbalise};

pub use fillers::{FILLERS, fillers, is_filler};
pub use words::{AsrPiece, asr_words};

/// The shortest gap between two aligned words that is a silence (Decision 7).
pub const SILENCE_MIN_MS: u64 = 250;
/// The time each interpolated word is given first, and the least a neighbour keeps when a
/// short slot borrows from it (Task 9's shortest corrected word, one CTC frame).
pub const MIN_INTERP_MS: u64 = crate::boundary::rules::MIN_WORD_MS;

/// `ANALYSIS_FAILED {stage: "assemble"}`.
fn failed(message: impl Into<String>) -> CoreError {
    CoreError::new("ANALYSIS_FAILED", format!("assemble: {}", message.into()))
        .with_detail("stage", "assemble")
}

/// One recognised display word.
#[derive(Debug, Clone, PartialEq)]
pub struct AsrWord {
    pub text: String,
    /// The mean probability of its tokens, in [0, 1].
    pub conf: f64,
    /// The recogniser's own time (Parakeet), if it has one.
    pub time: Option<WordTime>,
}

/// How one chunk's words are timed.
#[derive(Debug, Clone, PartialEq)]
pub enum ChunkTiming {
    /// Per display word, its aligned and corrected time, `None` when none of its aligner words
    /// was placed.
    Aligned(Vec<Option<WordTime>>),
    /// The aligner placed nothing in the chunk (its letters did not fit its frames).
    AlignerFailed,
}

/// One VAD chunk's words and their times.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkWords {
    pub chunk: Chunk,
    pub words: Vec<AsrWord>,
    pub timing: ChunkTiming,
}

/// What the transcript records beside its words.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    /// The BCP 47 tag (`en`, `pt-BR`); its primary subtag must be one of the six languages.
    pub language: String,
    pub models: TranscriptModels,
    /// The input's duration (every time is inside it).
    pub duration_ms: u64,
}

/// Per display word (`words` of them), the span of its aligner words' times: from the first
/// placed one's start to the last placed one's end. `aligner` and `times` are one chunk's
/// aligner words and their (corrected) times, in order; a length mismatch or a word index out
/// of order or range is `ANALYSIS_FAILED {stage: "assemble"}`.
pub fn display_times(
    aligner: &[AlignWord],
    times: &[Option<WordTime>],
    words: usize,
) -> Result<Vec<Option<WordTime>>, CoreError> {
    if aligner.len() != times.len() {
        return Err(failed(format!(
            "{} times for {} aligner words",
            times.len(),
            aligner.len()
        )));
    }
    let mut out: Vec<Option<WordTime>> = vec![None; words];
    let mut prev = 0usize;
    for (a, t) in aligner.iter().zip(times) {
        if a.word >= words || a.word < prev {
            return Err(failed(format!(
                "aligner word of display word {} is out of order or past {words} words",
                a.word
            )));
        }
        prev = a.word;
        if let Some(t) = *t {
            let slot = &mut out[a.word];
            *slot = Some(match *slot {
                None => t,
                Some(o) => WordTime {
                    start_ms: o.start_ms.min(t.start_ms),
                    end_ms: o.end_ms.max(t.end_ms),
                },
            });
        }
    }
    Ok(out)
}

/// One chunk's timing from its alignment: [`ChunkTiming::AlignerFailed`] when the alignment
/// is infeasible, else each aligned aligner word corrected by `rules` (Task 9: its features
/// from `ctx`, its limits from `chunk`) and folded into its display word
/// ([`display_times`]). `ctx` must be built from `chunk` and `aligner`'s texts.
pub fn chunk_timing(
    ctx: &Context<'_>,
    chunk: &ChunkAlignment,
    aligner: &[AlignWord],
    words: usize,
    rules: Rules,
    models: &Correctors<'_>,
) -> Result<ChunkTiming, CoreError> {
    if chunk.alignment.score.is_none() {
        return Ok(ChunkTiming::AlignerFailed);
    }
    let mut times = Vec::with_capacity(chunk.times.len());
    for (w, raw) in chunk.times.iter().enumerate() {
        let Some(raw) = *raw else {
            times.push(None);
            continue;
        };
        let start = features::extract(ctx, w, Boundary::Start)?;
        let end = features::extract(ctx, w, Boundary::End)?;
        let (Some(start), Some(end), Some(limits)) = (start, end, Limits::for_word(chunk, w))
        else {
            return Err(failed(format!(
                "aligned word {w} has no features or limits"
            )));
        };
        let features = WordFeatures {
            start: &start,
            end: &end,
        };
        times.push(Some(rules::apply(raw, rules, models, &features, limits)?));
    }
    display_times(aligner, &times, words).map(ChunkTiming::Aligned)
}

/// The transcript of `chunks` (in order, disjoint, inside the input), validated (the module
/// docs give the rules). A language outside the six is `ANALYSIS_LANGUAGE_UNSUPPORTED`;
/// inconsistent inputs and a transcript that fails validation are `ANALYSIS_FAILED {stage:
/// "assemble"}`.
pub fn transcript(meta: &Meta, chunks: &[ChunkWords]) -> Result<Transcript, CoreError> {
    let lang = Lang::from_tag(&meta.language).ok_or_else(|| {
        let supported: Vec<&str> = Lang::ALL.iter().map(|l| l.tag()).collect();
        CoreError::new(
            "ANALYSIS_LANGUAGE_UNSUPPORTED",
            format!("no transcript for language {:?}", meta.language),
        )
        .with_detail("language", meta.language.as_str())
        .with_detail("supported", supported)
    })?;
    check_chunks(chunks, meta.duration_ms)?;
    let placed = interp::place(chunks, meta.duration_ms)?;
    let mut words = Vec::with_capacity(placed.len());
    let mut segments = Vec::new();
    let mut base = 0usize;
    for c in chunks {
        let texts: Vec<&str> = c.words.iter().map(|w| w.text.as_str()).collect();
        let spoken = verbalise(lang, &texts);
        let mut first = base;
        for (i, (w, s)) in c.words.iter().zip(spoken).enumerate() {
            let k = base + i;
            let (start_ms, end_ms, timing) = placed[k];
            words.push(TWord {
                text: w.text.clone(),
                spoken: s
                    .filter(|s| !s.trim().is_empty() && s.len() <= MAX_WORD_BYTES && *s != w.text),
                start_ms,
                end_ms,
                conf: w.conf,
                timing,
                speaker: None,
                filler: is_filler(lang, &w.text),
            });
            if ends_sentence(&w.text) || i + 1 == c.words.len() {
                segments.push(Segment {
                    start_ms: words[first].start_ms,
                    end_ms,
                    words: [first as u32, k as u32 + 1],
                });
                first = k + 1;
            }
        }
        base += c.words.len();
    }
    let silences = words
        .windows(2)
        .filter(|p| p[0].timing == WordTiming::Aligned && p[1].timing == WordTiming::Aligned)
        .filter(|p| p[1].start_ms >= p[0].end_ms + SILENCE_MIN_MS)
        .map(|p| Span {
            start_ms: p[0].end_ms,
            end_ms: p[1].start_ms,
        })
        .collect();
    let t = Transcript {
        language: meta.language.clone(),
        models: meta.models.clone(),
        words,
        segments,
        silences,
    };
    t.validate(meta.duration_ms).map_err(|e| {
        let mut err = failed(format!("the transcript does not validate: {}", e.message));
        for key in ["rule", "at"] {
            if let Some(v) = e.details.get(key) {
                err = err.with_detail(key, v.clone());
            }
        }
        err
    })?;
    Ok(t)
}

/// Chunks in order, disjoint, inside the input, each with one time per word.
fn check_chunks(chunks: &[ChunkWords], duration_ms: u64) -> Result<(), CoreError> {
    for (k, c) in chunks.iter().enumerate() {
        let ch = c.chunk;
        if ch.start_ms >= ch.end_ms || ch.end_ms > duration_ms {
            return Err(failed(format!(
                "chunk {k} {}..{} ms is empty or outside 0..{duration_ms}",
                ch.start_ms, ch.end_ms
            )));
        }
        if k > 0 && chunks[k - 1].chunk.end_ms > ch.start_ms {
            return Err(failed(format!(
                "chunk {k} overlaps or precedes chunk {}",
                k - 1
            )));
        }
        if let ChunkTiming::Aligned(t) = &c.timing
            && t.len() != c.words.len()
        {
            return Err(failed(format!(
                "chunk {k} has {} times for {} words",
                t.len(),
                c.words.len()
            )));
        }
    }
    Ok(())
}

/// Whether a word ends a sentence: its last character, past closing quotes and brackets, is a
/// full stop, `!`, `?` or `…` (or a CJK one).
fn ends_sentence(text: &str) -> bool {
    let core = text.trim_end_matches(['"', '\'', '»', '”', '’', ')', ']', '}']);
    core.ends_with(['.', '!', '?', '…', '。', '！', '？'])
}
