//! CTC Viterbi word spans (plan 8C Task 8, Decision 7; arch §27.4 S6): the forced alignment of
//! normalised words against wav2vec2-base-960h's per-frame posteriors, and the per-chunk windows
//! that bound it.
//!
//! **Topology.** The standard CTC one: the words' letters in order, a blank state before, between
//! and after every letter; a state either repeats or advances by one, and may skip the blank
//! between two **different** letters (so a doubled letter, within a word or across a word
//! boundary, takes a blank frame between). The blank states **between words and at the two
//! ends** ("gaps") also accept the model's word separator `|`: wav2vec2-base-960h emits it in
//! the pauses between words, and both collapse to the same word sequence, so a gap frame scores
//! the likelier of the two (the blank on a tie). Blanks inside a word accept only the blank.
//!
//! **Output.** The Viterbi path (one [`Step`] per frame) and, per word, its first and last
//! letter frame ([`FrameSpan`]); a word's raw CTC span ends where its last letter frame ends
//! (arch §27.4: "ends use the raw CTC span end"). A word whose normalised form is empty or holds a
//! symbol outside the aligner's alphabet is [`Unaligned::NoTokens`] and takes no state; when the
//! letters cannot fit the frames, every word is [`Unaligned::Infeasible`] (assembly then falls
//! back for the whole chunk, Task 10). Task 9's boundary features read the blank probabilities
//! around each span from [`LogProbs`] and the path.
//!
//! **Chunks.** Alignment runs per VAD chunk ([`windows`]): the aligner hears the chunk with
//! [`CHUNK_MARGIN_MS`] either side, clamped to the source, but each window **owns** only the
//! time up to the midpoint of the pause to its neighbour, and only owned frames enter the
//! Viterbi, so no instant is given to two chunks' words.
//!
//! **Determinism (A0).** Log-softmax sums `libm::exp` terms in `f64` in vocabulary order and
//! takes `libm::log`; the Viterbi only adds and compares `f64`s; every tie resolves by a fixed
//! rule (a state stays rather than advances, advances by one rather than skips; the final state
//! is the trailing gap unless the last letter is strictly likelier). Times are integer ms.
//!
//! **Cost.** O(T · S) time and O(T · S) bytes of back-pointers for T frames and S = 2L + 1
//! states (L letters); T is at most [`MAX_ALIGN_FRAMES`] (a 30 s chunk with its margins).

use core::ops::Range;

use fin_core::CoreError;

/// wav2vec2-base-960h's output symbols in id order: `vocab.json` at
/// `facebook/wav2vec2-base-960h@22aad52d435eb6dbaf354bdad9b0da84ce7d6156` (Apache-2.0; file
/// SHA-256 `19727f8944fe6459fc3f240ae2c198395b740f6a029bd23e06656266b83bcf64`; `config.json`:
/// `vocab_size` 32, `pad_token_id` 0). Id 0 `<pad>` is the CTC blank; `<s>`, `</s>` and
/// `<unk>` are never aligned to.
pub const VOCAB: [&str; VOCAB_LEN] = [
    "<pad>", "<s>", "</s>", "<unk>", "|", "E", "T", "A", "O", "N", "I", "H", "S", "R", "D", "L",
    "U", "M", "W", "C", "F", "G", "Y", "P", "B", "V", "K", "'", "X", "J", "Q", "Z",
];
/// The aligner's vocabulary size: the last axis of its logits.
pub const VOCAB_LEN: usize = 32;
/// The CTC blank (`<pad>`).
pub const BLANK: u8 = 0;
/// The word separator `|`.
pub const WORD_SEP: u8 = 4;
/// The aligner's input rate.
pub const SAMPLE_RATE_HZ: u64 = 16_000;
/// Samples per output frame: the feature encoder's strides, 5 · 2⁶ (`config.json`
/// `conv_stride` [5, 2, 2, 2, 2, 2, 2]).
pub const FRAME_SAMPLES: u64 = 320;
/// Milliseconds per output frame (320 samples at 16 kHz).
pub const FRAME_MS: u64 = 20;
/// The audio the aligner hears beyond each side of a VAD chunk (plan 8C Task 8).
pub const CHUNK_MARGIN_MS: u64 = 1_000;
/// The longest VAD chunk (Decision 7).
pub const MAX_CHUNK_MS: u64 = 30_000;
/// The most frames one alignment takes: a 30 s chunk with both margins (32 s) and one spare.
pub const MAX_ALIGN_FRAMES: usize = ((MAX_CHUNK_MS + 2 * CHUNK_MARGIN_MS) / FRAME_MS) as usize + 1;

/// The receptive field of one output frame, in samples (`conv_kernel` [10, 3, 3, 3, 3, 2, 2]
/// with those strides: 400 samples, 25 ms).
const RECEPTIVE_SAMPLES: u64 = 400;

/// `ANALYSIS_FAILED {stage: "align"}`.
fn failed(message: impl Into<String>) -> CoreError {
    CoreError::new("ANALYSIS_FAILED", format!("align: {}", message.into()))
        .with_detail("stage", "align")
}

/// The id of one letter of the normalised alphabet (`A`–`Z`, `'`), or `None`.
pub fn token_of(c: char) -> Option<u8> {
    let mut buf = [0u8; 4];
    let s: &str = c.encode_utf8(&mut buf);
    VOCAB
        .iter()
        .skip(usize::from(WORD_SEP) + 1)
        .position(|v| *v == s)
        .map(|i| (i + usize::from(WORD_SEP) + 1) as u8)
}

/// A normalised word's letter ids, or `None` when it is empty or holds anything outside the
/// alphabet (Task 7's normaliser emits upper-case `A`–`Z` and `'` only).
pub fn tokens(word: &str) -> Option<Vec<u8>> {
    let ids: Option<Vec<u8>> = word.chars().map(token_of).collect();
    ids.filter(|v| !v.is_empty())
}

/// How many frames the aligner emits for `samples` samples at 16 kHz: its feature encoder's
/// valid convolutions, `⌊(n − 400) / 320⌋ + 1` (0 below one receptive field).
pub fn frames_for_samples(samples: u64) -> u64 {
    if samples < RECEPTIVE_SAMPLES {
        0
    } else {
        (samples - RECEPTIVE_SAMPLES) / FRAME_SAMPLES + 1
    }
}

/// Per-frame log-probabilities over [`VOCAB`], row-major `[frames][VOCAB_LEN]`, in `f64`.
#[derive(Debug, Clone, PartialEq)]
pub struct LogProbs {
    frames: usize,
    data: Vec<f64>,
}

impl LogProbs {
    /// The log-softmax of the aligner's raw logits (`[frames][VOCAB_LEN]`, as ONNX Runtime
    /// returns them). Each row: the maximum, then `Σ exp(x − max)` in vocabulary order, then
    /// `x − max − ln Σ`. A non-finite logit or a wrong length is `ANALYSIS_FAILED`.
    pub fn from_logits(logits: &[f32], frames: usize) -> Result<Self, CoreError> {
        check_len(logits.len(), frames)?;
        if let Some(i) = logits.iter().position(|v| !v.is_finite()) {
            return Err(failed(format!(
                "logit {} of frame {} is not finite",
                i % VOCAB_LEN,
                i / VOCAB_LEN
            )));
        }
        let mut data = Vec::with_capacity(logits.len());
        // `check_len` made the length a whole number of rows: no remainder.
        let (rows, _) = logits.as_chunks::<VOCAB_LEN>();
        for row in rows {
            let max = row
                .iter()
                .fold(f64::NEG_INFINITY, |m, &v| m.max(f64::from(v)));
            let mut sum = 0.0f64;
            for &v in row {
                sum += libm::exp(f64::from(v) - max);
            }
            let log_sum = libm::log(sum);
            data.extend(row.iter().map(|&v| f64::from(v) - max - log_sum));
        }
        Ok(LogProbs { frames, data })
    }

    /// Log-probabilities given directly (synthetic posteriors, tests). Each value is ≤ 0 or
    /// `−∞`; NaN, `+∞`, a positive value or a wrong length is `ANALYSIS_FAILED`.
    pub fn from_log_probs(data: Vec<f64>, frames: usize) -> Result<Self, CoreError> {
        check_len(data.len(), frames)?;
        if let Some(i) = data.iter().position(|v| v.is_nan() || *v > 0.0) {
            return Err(failed(format!("log-probability {i} is not in [-inf, 0]")));
        }
        Ok(LogProbs { frames, data })
    }

    /// The number of frames.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Frame `t`'s row, [`VOCAB_LEN`] values.
    pub fn row(&self, t: usize) -> &[f64] {
        &self.data[t * VOCAB_LEN..(t + 1) * VOCAB_LEN]
    }

    /// `ln P(token | frame t)`.
    pub fn log_prob(&self, t: usize, token: u8) -> f64 {
        self.data[t * VOCAB_LEN + usize::from(token)]
    }

    /// `P(blank | frame t)` (`libm::exp`), the input of Task 9's boundary features.
    pub fn blank_prob(&self, t: usize) -> f64 {
        libm::exp(self.log_prob(t, BLANK))
    }

    /// What a gap state emits at frame `t`: the separator if strictly likelier, else the blank.
    fn gap(&self, t: usize) -> (u8, f64) {
        let (b, s) = (self.log_prob(t, BLANK), self.log_prob(t, WORD_SEP));
        if s > b { (WORD_SEP, s) } else { (BLANK, b) }
    }
}

fn check_len(len: usize, frames: usize) -> Result<(), CoreError> {
    if frames.checked_mul(VOCAB_LEN) != Some(len) {
        return Err(failed(format!(
            "{len} values are not {frames} frames of {VOCAB_LEN}"
        )));
    }
    Ok(())
}

/// One frame of the Viterbi path: the symbol it emits and, for a letter, the word it belongs to
/// (an index into the words passed to [`align`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub token: u8,
    pub word: Option<u32>,
}

/// A word's first and last letter frame, inclusive, as indices into the [`LogProbs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSpan {
    pub first: usize,
    pub last: usize,
}

/// Why a word has no frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unaligned {
    /// Its normalised form is empty or holds a symbol outside the alphabet.
    NoTokens,
    /// The chunk's letters do not fit its frames: no word of the chunk is placed.
    Infeasible,
}

/// One word's outcome, in input order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordAlignment {
    Aligned(FrameSpan),
    Unaligned(Unaligned),
}

/// The alignment of one frame range.
#[derive(Debug, Clone, PartialEq)]
pub struct Alignment {
    /// The frames aligned over, as indices into the [`LogProbs`].
    pub frames: Range<usize>,
    /// One step per frame of `frames`; empty when infeasible.
    pub path: Vec<Step>,
    /// One entry per input word.
    pub words: Vec<WordAlignment>,
    /// The path's total log-probability; `None` when infeasible.
    pub score: Option<f64>,
}

/// A Viterbi state: a gap, a blank inside a word, or a letter of a word.
#[derive(Clone, Copy)]
enum State {
    Gap,
    Blank,
    Letter { token: u8, word: u32 },
}

/// The state sequence of the alignable words, and how many frames it needs at least.
fn states(words: &[&str]) -> (Vec<State>, Vec<WordAlignment>, usize) {
    let mut seq = vec![State::Gap];
    let mut outcome = Vec::with_capacity(words.len());
    let (mut letters, mut repeats, mut prev) = (0usize, 0usize, None);
    for (w, word) in words.iter().enumerate() {
        let Some(ids) = tokens(word) else {
            outcome.push(WordAlignment::Unaligned(Unaligned::NoTokens));
            continue;
        };
        // `first` is set by the path's first letter frame of the word (`usize::MAX` until then).
        outcome.push(WordAlignment::Aligned(FrameSpan {
            first: usize::MAX,
            last: 0,
        }));
        for (i, &token) in ids.iter().enumerate() {
            if i > 0 {
                seq.push(State::Blank);
            }
            seq.push(State::Letter {
                token,
                word: w as u32,
            });
            repeats += usize::from(prev == Some(token));
            prev = Some(token);
            letters += 1;
        }
        seq.push(State::Gap);
    }
    (seq, outcome, letters + repeats)
}

/// The Viterbi alignment of `words` (normalised spoken forms, Task 7) over `lp`'s frames
/// `frames`. A range outside `lp` or longer than [`MAX_ALIGN_FRAMES`] is `ANALYSIS_FAILED`;
/// words that cannot be placed are reported per word, never as an error.
pub fn align(lp: &LogProbs, frames: Range<usize>, words: &[&str]) -> Result<Alignment, CoreError> {
    if frames.start > frames.end || frames.end > lp.frames() {
        return Err(failed(format!(
            "frames {}..{} outside 0..{}",
            frames.start,
            frames.end,
            lp.frames()
        )));
    }
    let n = frames.end - frames.start;
    if n > MAX_ALIGN_FRAMES {
        return Err(failed(format!(
            "{n} frames exceed {MAX_ALIGN_FRAMES}: align per VAD chunk"
        )));
    }
    let (seq, mut outcome, needed) = states(words);
    if needed > n {
        return Ok(infeasible(frames, outcome));
    }
    if n == 0 {
        // No frames and no letters: nothing to place.
        return Ok(Alignment {
            frames,
            path: Vec::new(),
            words: outcome,
            score: Some(0.0),
        });
    }
    let Some((score, states_path)) = viterbi(lp, frames.start, n, &seq) else {
        return Ok(infeasible(frames, outcome));
    };
    let mut path = Vec::with_capacity(n);
    for (i, &s) in states_path.iter().enumerate() {
        let t = frames.start + i;
        let step = match seq[s] {
            State::Gap => Step {
                token: lp.gap(t).0,
                word: None,
            },
            State::Blank => Step {
                token: BLANK,
                word: None,
            },
            State::Letter { token, word } => {
                let w = word as usize;
                if let WordAlignment::Aligned(span) = &mut outcome[w] {
                    if span.first == usize::MAX {
                        span.first = t;
                    }
                    span.last = t;
                }
                Step {
                    token,
                    word: Some(word),
                }
            }
        };
        path.push(step);
    }
    Ok(Alignment {
        frames,
        path,
        words: outcome,
        score: Some(score),
    })
}

/// No word of the range is placed: every alignable word becomes [`Unaligned::Infeasible`].
fn infeasible(frames: Range<usize>, mut words: Vec<WordAlignment>) -> Alignment {
    for w in &mut words {
        if let WordAlignment::Aligned(_) = w {
            *w = WordAlignment::Unaligned(Unaligned::Infeasible);
        }
    }
    Alignment {
        frames,
        path: Vec::new(),
        words,
        score: None,
    }
}

/// The emission of state `s` at frame `t`.
fn emit(lp: &LogProbs, t: usize, s: State) -> f64 {
    match s {
        State::Gap => lp.gap(t).1,
        State::Blank => lp.log_prob(t, BLANK),
        State::Letter { token, .. } => lp.log_prob(t, token),
    }
}

/// Whether state `s` may be entered from `s − 2`, skipping the blank between two different
/// letters.
fn may_skip(seq: &[State], s: usize) -> bool {
    match (seq[s], s.checked_sub(2).map(|p| seq[p])) {
        (State::Letter { token: a, .. }, Some(State::Letter { token: b, .. })) => a != b,
        _ => false,
    }
}

/// The best state path over `n ≥ 1` frames from `t0`, or `None` if every path has
/// probability 0. Back-pointers are the step taken into each state (0 stay, 1 advance,
/// 2 skip).
fn viterbi(lp: &LogProbs, t0: usize, n: usize, seq: &[State]) -> Option<(f64, Vec<usize>)> {
    let s_len = seq.len();
    let mut prev = vec![f64::NEG_INFINITY; s_len];
    let mut cur = vec![f64::NEG_INFINITY; s_len];
    let mut back = vec![0u8; n * s_len];
    prev[0] = emit(lp, t0, seq[0]);
    if s_len > 1 {
        prev[1] = emit(lp, t0, seq[1]);
    }
    for i in 1..n {
        let t = t0 + i;
        let row = &mut back[i * s_len..(i + 1) * s_len];
        for s in 0..s_len {
            let (mut best, mut step) = (prev[s], 0u8);
            if s >= 1 && prev[s - 1] > best {
                (best, step) = (prev[s - 1], 1);
            }
            if may_skip(seq, s) && prev[s - 2] > best {
                (best, step) = (prev[s - 2], 2);
            }
            row[s] = step;
            cur[s] = if best == f64::NEG_INFINITY {
                f64::NEG_INFINITY
            } else {
                best + emit(lp, t, seq[s])
            };
        }
        core::mem::swap(&mut prev, &mut cur);
    }
    let mut s = s_len - 1;
    if s_len > 1 && prev[s_len - 2] > prev[s] {
        s = s_len - 2;
    }
    let score = prev[s];
    if score == f64::NEG_INFINITY {
        return None;
    }
    let mut path = vec![0usize; n];
    for i in (0..n).rev() {
        path[i] = s;
        s -= usize::from(back[i * s_len + s]);
    }
    debug_assert!(path[0] <= 1);
    Some((score, path))
}

/// A VAD chunk of the source, in ms (Task 10's `vad::chunks`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// The audio the aligner hears for one chunk (`start_ms..end_ms`, the chunk with its margins,
/// clamped to the source) and the part of it this chunk owns (`own_start_ms..own_end_ms`).
/// The samples fed are [`Window::start_sample`]`..`[`Window::end_sample`]: the end is clamped
/// to the source's real length in samples, so `end_ms` of the last window may round a final
/// partial millisecond up while the samples never pass the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub start_ms: u64,
    pub end_ms: u64,
    pub own_start_ms: u64,
    pub own_end_ms: u64,
    end_sample: u64,
}

impl Window {
    /// The first sample to feed the aligner (16 kHz).
    pub fn start_sample(&self) -> u64 {
        self.start_ms * (SAMPLE_RATE_HZ / 1_000)
    }

    /// One past the last sample to feed it.
    pub fn end_sample(&self) -> u64 {
        self.end_sample
    }

    /// How many samples to feed it.
    pub fn samples(&self) -> u64 {
        self.end_sample - self.start_sample()
    }

    /// How many frames the aligner answers with for exactly those samples.
    pub fn frames(&self) -> u64 {
        frames_for_samples(self.samples())
    }

    /// The source time, in ms, at which frame `t` of this window starts.
    ///
    /// **Convention.** Frame `t` is computed from samples `[320 t, 320 t + 400)` of the window,
    /// about `[20 t, 20 t + 25)` ms; it is placed at `[20 t, 20 t + 20)` ms, as Hugging Face's
    /// `offset × 0.02` does. Against the receptive field's centre that is a constant 2.5 ms
    /// early bias, which the pre-registered end-rule offsets (Decision 24) absorb.
    pub fn frame_start_ms(&self, t: usize) -> u64 {
        self.start_ms + FRAME_MS * t as u64
    }

    /// The frames (of `frames`) whose start lies in the owned time.
    pub fn owned_frames(&self, frames: usize) -> Range<usize> {
        let first = |ms: u64| ms.saturating_sub(self.start_ms).div_ceil(FRAME_MS);
        let lo = first(self.own_start_ms).min(frames as u64) as usize;
        let hi = first(self.own_end_ms).min(frames as u64) as usize;
        lo..hi.max(lo)
    }
}

/// One window per chunk of a source of `total_samples` samples at 16 kHz. Chunks must be
/// non-empty, at most [`MAX_CHUNK_MS`] (30,000 ms exactly; Task 10's VAD cutting guarantees
/// it) long, in order, disjoint and inside the source (`end_ms` at most the millisecond that
/// holds the last sample, `⌈total_samples / 16⌉`); anything else is `ANALYSIS_FAILED`. Window
/// `k` hears `[start − margin, end + margin]` clamped to the source (its samples to
/// `total_samples` itself) and owns from the midpoint of the pause before it (or its own
/// start) to the midpoint of the pause after it (or its own end).
pub fn windows(chunks: &[Chunk], total_samples: u64) -> Result<Vec<Window>, CoreError> {
    let per_ms = SAMPLE_RATE_HZ / 1_000;
    let duration_ms = total_samples.div_ceil(per_ms);
    for (k, c) in chunks.iter().enumerate() {
        if c.start_ms >= c.end_ms || c.end_ms > duration_ms {
            return Err(failed(format!(
                "chunk {k} {}..{} ms is empty or outside 0..{duration_ms}",
                c.start_ms, c.end_ms
            )));
        }
        if c.end_ms - c.start_ms > MAX_CHUNK_MS {
            return Err(failed(format!(
                "chunk {k} is longer than {MAX_CHUNK_MS} ms"
            )));
        }
        if k > 0 && chunks[k - 1].end_ms > c.start_ms {
            return Err(failed(format!(
                "chunk {k} overlaps or precedes chunk {}",
                k - 1
            )));
        }
    }
    let mid = |a: &Chunk, b: &Chunk| a.end_ms + (b.start_ms - a.end_ms) / 2;
    Ok(chunks
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let start_ms = c.start_ms.saturating_sub(CHUNK_MARGIN_MS);
            let end_ms = (c.end_ms + CHUNK_MARGIN_MS).min(duration_ms);
            let end_sample = ((c.end_ms + CHUNK_MARGIN_MS) * per_ms).min(total_samples);
            let own_start_ms = match k {
                0 => start_ms,
                _ => mid(&chunks[k - 1], c).max(start_ms),
            };
            let own_end_ms = match chunks.get(k + 1) {
                Some(next) => mid(c, next).min(end_ms),
                None => end_ms,
            };
            Window {
                start_ms,
                end_ms,
                own_start_ms,
                own_end_ms,
                end_sample,
            }
        })
        .collect())
}

/// A word's source time in ms: from its first letter frame's start to its last letter frame's
/// end (the raw CTC span), the end clamped to the window's owned time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordTime {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// One chunk's alignment and its words' source times (`None` for an unaligned word). An end
/// rule applied after alignment (Task 9) re-clamps to `window.own_end_ms`, as `times` is.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkAlignment {
    pub window: Window,
    pub alignment: Alignment,
    pub times: Vec<Option<WordTime>>,
}

/// Aligns one chunk's words over the window's owned frames. `lp` must be the aligner's answer
/// for exactly this window's samples ([`Window::frames`] rows), else `ANALYSIS_FAILED`.
pub fn align_chunk(
    window: &Window,
    lp: &LogProbs,
    words: &[&str],
) -> Result<ChunkAlignment, CoreError> {
    if lp.frames() as u64 != window.frames() {
        return Err(failed(format!(
            "{} frames for a window of {} frames",
            lp.frames(),
            window.frames()
        )));
    }
    let alignment = align(lp, window.owned_frames(lp.frames()), words)?;
    let times = alignment
        .words
        .iter()
        .map(|w| match w {
            WordAlignment::Aligned(s) => Some(WordTime {
                start_ms: window.frame_start_ms(s.first),
                end_ms: (window.frame_start_ms(s.last) + FRAME_MS).min(window.own_end_ms),
            }),
            WordAlignment::Unaligned(_) => None,
        })
        .collect();
    Ok(ChunkAlignment {
        window: *window,
        alignment,
        times,
    })
}
