//! The boundary features (plan 8C Task 9; arch §27.4 S6b): one vector of [`FEATURE_COUNT`]
//! named `f32` values per word boundary, in [`FEATURE_NAMES`] order. Task 24 trains against it
//! and Decision 25's model files name its [`FEATURE_SET_HASH`].
//!
//! # Inputs
//!
//! - The chunk's CTC alignment ([`ChunkAlignment`], Task 8) and the aligner's log-probabilities
//!   for the same window ([`LogProbs`], 20 ms frames, the whole window including its margins).
//! - The normalised words the chunk was aligned with (Task 7's spoken forms).
//! - The chunk's log-mel frames ([`MelFrames`]): **Whisper's front end**, [`MEL_BINS`] = 128
//!   Slaney mel bins over 0–8 kHz (n_fft 400, hop 160 at 16 kHz, so one row per
//!   [`MEL_HOP_MS`] = 10 ms), each value `log10(max(mel_power, 1e-10))`, i.e. Whisper's log-mel
//!   **before** its per-window `max − 8` clamp and its `(x + 4) / 4` scaling (both depend on the
//!   whole 30 s window, so a word's features would depend on where the chunk was cut). Row `i`
//!   describes the source time `start_ms + 10 · i`. Whisper's bins rather than Parakeet's: the
//!   same front end serves every language (Task 6 computes it for five of the six anyway), its
//!   128 bands resolve the band edges finely, and Parakeet's per-feature normalisation is
//!   per-utterance, so it is context-dependent too.
//!
//! # The boundary
//!
//! A word's raw CTC span is `[start_ms, end_ms)` ([`crate::ctc::WordTime`]). For a
//! [`Boundary::Start`] the boundary time `b` is `start_ms` and the boundary frame `bt` is the
//! word's first letter frame; for a [`Boundary::End`], `b` is `end_ms` and `bt` is the frame
//! after its last letter frame. CTC frame offsets `k` count from `bt` (`p0` is `bt`, `m1` the
//! frame before it), so for a start `p0` is the first frame inside the word and for an end `p0`
//! is the first frame after it.
//!
//! # The features, in order
//!
//! | name | definition |
//! |---|---|
//! | `ctc_blank_m4` … `ctc_blank_p3` | `P(blank)` at CTC frame `bt + k`, `k = −4 … 3`; a frame outside the window's [`LogProbs`] is 1 |
//! | `ctc_sep_m1`, `ctc_sep_p0` | `P(|)` (the word separator) at `bt − 1` and `bt`; outside the window 0 |
//! | `ctc_edge_letter_prob` | `P(letter)` of the word's edge letter (first for a start, last for an end) at its edge frame |
//! | `ctc_edge_run_frames` | how many consecutive path frames, from the edge frame inward, emit that letter for this word |
//! | `mel_<band>_<win>` | the mean over the window's mel rows of the band's mean log-mel (below) |
//! | `edge_<band>_ms` | the offset (ms, row time − `b`) of the band's steepest **rise** (start) or **fall** (end) within ±[`EDGE_SEARCH_MS`] |
//! | `edge_<band>_size` | that step: `E(i) − E(i − 1)` of the band's mean log-mel |
//! | `pause_before_ms` | the word's raw start minus the raw end of the nearest preceding aligned word of the chunk (else minus the window's owned start), clamped to `0 …` [`PAUSE_CAP_MS`] |
//! | `pause_after_ms` | the raw start of the nearest following aligned word of the chunk (else the window's owned end) minus the word's raw end, clamped the same |
//! | `letter_edge_id` | the edge letter's aligner id (5 … 31, [`crate::ctc::VOCAB`]) |
//! | `letter_edge_class` | its [`letter_class`] |
//! | `letter_inner_class` | the class of the next letter inward (second for a start, second-to-last for an end); 0 for a one-letter word |
//! | `letter_neighbour_class` | the class of the adjacent letter of the neighbouring word: the last letter of the nearest preceding word with letters (start) or the first letter of the nearest following one (end); 0 if none |
//! | `word_letters` | the word's letter count |
//! | `word_span_ms` | its raw span, `end_ms − start_ms` |
//!
//! **Bands** ([`BANDS`], by mel bin index; centre frequencies in brackets): `b0` 0–11
//! (23–281 Hz, voicing), `b1` 12–41 (304–982 Hz, first formant), `b2` 42–70 (1.0–2.0 kHz),
//! `b3` 71–99 (2.0–4.0 kHz), `b4` 100–127 (4.1–7.8 kHz, frication), `all` 0–127. A row's band
//! energy `E(i)` is the mean of its bins' values (summed in bin order in `f64`); a row outside
//! the frames given is [`MEL_FLOOR`] (Whisper's `log10(1e-10)`).
//!
//! **Windows** ([`WINDOWS`], ms relative to `b`; a row belongs to a window when its time lies in
//! it): `pre2` [−60, −20), `pre1` [−20, 0), `post1` [0, 20), `post2` [20, 60).
//!
//! **Edges:** over the rows whose time lies in [`b − 100`, `b + 100`), the row `i` with the
//! largest `E(i) − E(i − 1)` (start) or the smallest (end); the earliest row on a tie.

use core::ops::Range;

use fin_core::CoreError;

use super::{Boundary, failed};
use crate::ctc::{
    self, BLANK, ChunkAlignment, FrameSpan, LogProbs, Unaligned, WORD_SEP, WordAlignment, WordTime,
};

/// The tag the feature set's hash starts with: a change to any definition above bumps its
/// `v<n>` (or renames a feature), so every model trained on the old set is refused.
pub const FEATURE_SET_TAG: &str = "fin-speech boundary features v1";

/// The number of features.
pub const FEATURE_COUNT: usize = 56;

/// Every feature's name, in vector order (the module docs define each).
#[rustfmt::skip]
pub const FEATURE_NAMES: [&str; FEATURE_COUNT] = [
    "ctc_blank_m4", "ctc_blank_m3", "ctc_blank_m2", "ctc_blank_m1",
    "ctc_blank_p0", "ctc_blank_p1", "ctc_blank_p2", "ctc_blank_p3",
    "ctc_sep_m1", "ctc_sep_p0", "ctc_edge_letter_prob", "ctc_edge_run_frames",
    "mel_b0_pre2", "mel_b0_pre1", "mel_b0_post1", "mel_b0_post2",
    "mel_b1_pre2", "mel_b1_pre1", "mel_b1_post1", "mel_b1_post2",
    "mel_b2_pre2", "mel_b2_pre1", "mel_b2_post1", "mel_b2_post2",
    "mel_b3_pre2", "mel_b3_pre1", "mel_b3_post1", "mel_b3_post2",
    "mel_b4_pre2", "mel_b4_pre1", "mel_b4_post1", "mel_b4_post2",
    "mel_all_pre2", "mel_all_pre1", "mel_all_post1", "mel_all_post2",
    "edge_b0_ms", "edge_b0_size", "edge_b1_ms", "edge_b1_size",
    "edge_b2_ms", "edge_b2_size", "edge_b3_ms", "edge_b3_size",
    "edge_b4_ms", "edge_b4_size", "edge_all_ms", "edge_all_size",
    "pause_before_ms", "pause_after_ms",
    "letter_edge_id", "letter_edge_class", "letter_inner_class", "letter_neighbour_class",
    "word_letters", "word_span_ms",
];

/// FNV-1a (64-bit) over [`FEATURE_SET_TAG`], then `\n` and each name in order. Decision 25's
/// model files store it; [`super::gbt::Model::parse`] refuses any other value.
pub const FEATURE_SET_HASH: u64 = feature_set_hash();

const fn feature_set_hash() -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    const fn eat(mut h: u64, bytes: &[u8]) -> u64 {
        let mut i = 0;
        while i < bytes.len() {
            h ^= bytes[i] as u64;
            h = h.wrapping_mul(PRIME);
            i += 1;
        }
        h
    }
    let mut h = eat(OFFSET, FEATURE_SET_TAG.as_bytes());
    let mut n = 0;
    while n < FEATURE_COUNT {
        h = eat(h, b"\n");
        h = eat(h, FEATURE_NAMES[n].as_bytes());
        n += 1;
    }
    h
}

/// Mel bins per row (Whisper large-v3's front end).
pub const MEL_BINS: usize = 128;
/// Milliseconds per mel row (hop 160 at 16 kHz).
pub const MEL_HOP_MS: u64 = 10;
/// The value of a mel row outside the frames given: `log10(1e-10)`, Whisper's floor.
pub const MEL_FLOOR: f64 = -10.0;
/// The bands, by mel bin index.
pub const BANDS: [(&str, Range<usize>); 6] = [
    ("b0", 0..12),
    ("b1", 12..42),
    ("b2", 42..71),
    ("b3", 71..100),
    ("b4", 100..128),
    ("all", 0..128),
];
/// The energy windows, `[from, to)` ms relative to the boundary.
pub const WINDOWS: [(&str, i64, i64); 4] = [
    ("pre2", -60, -20),
    ("pre1", -20, 0),
    ("post1", 0, 20),
    ("post2", 20, 60),
];
/// How far either side of the boundary the steepest edge is searched for.
pub const EDGE_SEARCH_MS: i64 = 100;
/// The pause features' cap.
pub const PAUSE_CAP_MS: u64 = 2_000;
/// The CTC blank offsets, `bt + k`.
const BLANK_OFFSETS: Range<i64> = -4..4;

/// A letter's coarse class (orthographic, not phonetic): 1 vowel `AEIOU`, 2 approximant
/// `WYLR`, 3 nasal `MN`, 4 voiceless stop `PTKCQ`, 5 voiced stop `BDG`, 6 fricative
/// `FVSZHXJ`, 7 apostrophe; 0 for anything else (no letter).
pub fn letter_class(token: u8) -> u8 {
    let Some(sym) = ctc::VOCAB.get(usize::from(token)) else {
        return 0;
    };
    match *sym {
        "A" | "E" | "I" | "O" | "U" => 1,
        "W" | "Y" | "L" | "R" => 2,
        "M" | "N" => 3,
        "P" | "T" | "K" | "C" | "Q" => 4,
        "B" | "D" | "G" => 5,
        "F" | "V" | "S" | "Z" | "H" | "X" | "J" => 6,
        "'" => 7,
        _ => 0,
    }
}

/// One boundary's features, in [`FEATURE_NAMES`] order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Features(pub [f32; FEATURE_COUNT]);

impl Features {
    /// The value of the feature `name`, if the set has it.
    pub fn get(&self, name: &str) -> Option<f32> {
        FEATURE_NAMES
            .iter()
            .position(|n| *n == name)
            .map(|i| self.0[i])
    }
}

/// A chunk's log-mel rows (the module docs give their definition).
#[derive(Debug, Clone, Copy)]
pub struct MelFrames<'a> {
    data: &'a [f32],
    start_ms: u64,
}

impl<'a> MelFrames<'a> {
    /// Rows of [`MEL_BINS`] values, row `i` at `start_ms + 10 · i`. A length that is not a whole
    /// number of rows or a non-finite value is `ANALYSIS_FAILED`.
    pub fn new(data: &'a [f32], start_ms: u64) -> Result<Self, CoreError> {
        if !data.len().is_multiple_of(MEL_BINS) {
            return Err(failed(format!(
                "{} mel values are not rows of {MEL_BINS}",
                data.len()
            )));
        }
        if let Some(i) = data.iter().position(|v| !v.is_finite()) {
            return Err(failed(format!(
                "mel value {} of row {} is not finite",
                i % MEL_BINS,
                i / MEL_BINS
            )));
        }
        Ok(MelFrames { data, start_ms })
    }

    /// The number of rows.
    pub fn rows(&self) -> usize {
        self.data.len() / MEL_BINS
    }

    /// `E(i)`: row `i`'s mean over `bins`, or [`MEL_FLOOR`] outside the rows.
    fn band(&self, i: i64, bins: &Range<usize>) -> f64 {
        if i < 0 || i >= self.rows() as i64 {
            return MEL_FLOOR;
        }
        let row = &self.data[i as usize * MEL_BINS..(i as usize + 1) * MEL_BINS];
        let mut sum = 0.0f64;
        for &v in &row[bins.clone()] {
            sum += f64::from(v);
        }
        sum / bins.len() as f64
    }

    /// The rows whose time lies in `[from, to)` ms of source time.
    fn rows_in(&self, from: i64, to: i64) -> Range<i64> {
        let s = self.start_ms as i64;
        let hop = MEL_HOP_MS as i64;
        ceil_div(from - s, hop)..ceil_div(to - s, hop)
    }

    fn row_ms(&self, i: i64) -> i64 {
        self.start_ms as i64 + MEL_HOP_MS as i64 * i
    }
}

fn ceil_div(a: i64, b: i64) -> i64 {
    let q = a.div_euclid(b);
    if a.rem_euclid(b) == 0 { q } else { q + 1 }
}

/// Everything one chunk's boundary features read, checked once.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    lp: &'a LogProbs,
    chunk: &'a ChunkAlignment,
    words: &'a [&'a str],
    mel: MelFrames<'a>,
}

impl<'a> Context<'a> {
    /// `lp` must be the aligner's answer for `chunk`'s window and `words` the words it was
    /// aligned with; anything else is `ANALYSIS_FAILED`. The words are checked against the
    /// alignment one by one: an aligned word's letters must be the letters its span of the path
    /// emits (each letter state's run of frames read once, nothing but its blanks between
    /// them), a word without letters must be the one left [`Unaligned::NoTokens`], and an
    /// infeasible one must have letters.
    pub fn new(
        lp: &'a LogProbs,
        chunk: &'a ChunkAlignment,
        words: &'a [&'a str],
        mel: MelFrames<'a>,
    ) -> Result<Self, CoreError> {
        if lp.frames() as u64 != chunk.window.frames() {
            return Err(failed(format!(
                "{} CTC frames for a window of {}",
                lp.frames(),
                chunk.window.frames()
            )));
        }
        let n = chunk.alignment.words.len();
        if words.len() != n || chunk.times.len() != n {
            return Err(failed(format!(
                "{} words for an alignment of {n}",
                words.len()
            )));
        }
        for (w, word) in words.iter().enumerate() {
            let ids = ctc::tokens(word);
            let ok = match (chunk.alignment.words[w], chunk.times[w]) {
                (WordAlignment::Aligned(span), Some(_)) => {
                    ids.is_some_and(|ids| span_letters(chunk, w, span).as_deref() == Some(&ids))
                }
                (WordAlignment::Unaligned(Unaligned::NoTokens), None) => ids.is_none(),
                (WordAlignment::Unaligned(Unaligned::Infeasible), None) => ids.is_some(),
                _ => false,
            };
            if !ok {
                return Err(failed(format!("word {w} is not the word aligned there")));
            }
        }
        Ok(Context {
            lp,
            chunk,
            words,
            mel,
        })
    }

    fn span_time(&self, w: usize) -> Option<(ctc::FrameSpan, WordTime)> {
        match (self.chunk.alignment.words[w], self.chunk.times[w]) {
            (WordAlignment::Aligned(s), Some(t)) => Some((s, t)),
            _ => None,
        }
    }

    fn blank(&self, t: i64) -> f64 {
        if t < 0 || t >= self.lp.frames() as i64 {
            1.0
        } else {
            self.lp.blank_prob(t as usize)
        }
    }

    fn sep(&self, t: i64) -> f64 {
        if t < 0 || t >= self.lp.frames() as i64 {
            0.0
        } else {
            libm::exp(self.lp.log_prob(t as usize, WORD_SEP))
        }
    }

    /// The path step at window frame `t`, if `t` was aligned over.
    fn step(&self, t: usize) -> Option<ctc::Step> {
        let a = &self.chunk.alignment;
        t.checked_sub(a.frames.start)
            .and_then(|i| a.path.get(i))
            .copied()
    }
}

/// The letters word `w`'s span of the path emits, one per letter state (a run of frames of one
/// letter of `w`; the aligner never puts two equal letters next to each other without a blank),
/// or `None` when the span is outside the path or holds anything but `w`'s letters and blanks.
fn span_letters(chunk: &ChunkAlignment, w: usize, span: FrameSpan) -> Option<Vec<u8>> {
    let a = &chunk.alignment;
    let first = span.first.checked_sub(a.frames.start)?;
    let last = span.last.checked_sub(a.frames.start)?;
    let steps = a.path.get(first..=last)?;
    let mut out = Vec::new();
    let mut prev: Option<ctc::Step> = None;
    for &step in steps {
        if step.word == Some(w as u32) {
            if prev != Some(step) {
                out.push(step.token);
            }
        } else if step.word.is_some() || step.token != BLANK {
            return None;
        }
        prev = Some(step);
    }
    Some(out)
}

/// The features of word `word`'s `kind` boundary, or `None` when the word is unaligned. A word
/// index outside the chunk is `ANALYSIS_FAILED`.
pub fn extract(
    ctx: &Context<'_>,
    word: usize,
    kind: Boundary,
) -> Result<Option<Features>, CoreError> {
    if word >= ctx.words.len() {
        return Err(failed(format!(
            "word {word} outside the chunk's {}",
            ctx.words.len()
        )));
    }
    let Some((span, time)) = ctx.span_time(word) else {
        return Ok(None);
    };
    let letters =
        ctc::tokens(ctx.words[word]).ok_or_else(|| failed("an aligned word has no letters"))?;
    let mut out = Vec::with_capacity(FEATURE_COUNT);
    let (bt, b, edge_frame, edge, inner) = match kind {
        Boundary::Start => (
            span.first as i64,
            time.start_ms as i64,
            span.first,
            letters[0],
            letters.get(1),
        ),
        Boundary::End => {
            let n = letters.len();
            (
                span.last as i64 + 1,
                time.end_ms as i64,
                span.last,
                letters[n - 1],
                n.checked_sub(2).map(|i| &letters[i]),
            )
        }
    };

    // CTC: blanks, separators, the edge letter.
    for k in BLANK_OFFSETS {
        out.push(ctx.blank(bt + k));
    }
    out.push(ctx.sep(bt - 1));
    out.push(ctx.sep(bt));
    out.push(libm::exp(ctx.lp.log_prob(edge_frame, edge)));
    out.push(edge_run(ctx, word, edge, edge_frame, kind) as f64);

    // Mel: band energies per window, then each band's steepest edge.
    for (_, bins) in &BANDS {
        for &(_, from, to) in &WINDOWS {
            let rows = ctx.mel.rows_in(b + from, b + to);
            let count = (rows.end - rows.start).max(1) as f64;
            let mut sum = 0.0f64;
            for i in rows {
                sum += ctx.mel.band(i, bins);
            }
            out.push(sum / count);
        }
    }
    for (_, bins) in &BANDS {
        let (at, size) = steepest(&ctx.mel, bins, b, kind);
        out.push(at as f64);
        out.push(size);
    }

    // Pauses to the neighbouring aligned words.
    let prev_end = (0..word)
        .rev()
        .find_map(|w| ctx.span_time(w))
        .map(|(_, t)| t.end_ms);
    let next_start = (word + 1..ctx.words.len())
        .find_map(|w| ctx.span_time(w))
        .map(|(_, t)| t.start_ms);
    let before = time
        .start_ms
        .saturating_sub(prev_end.unwrap_or(ctx.chunk.window.own_start_ms));
    let after = next_start
        .unwrap_or(ctx.chunk.window.own_end_ms)
        .saturating_sub(time.end_ms);
    out.push(before.min(PAUSE_CAP_MS) as f64);
    out.push(after.min(PAUSE_CAP_MS) as f64);

    // Letters and length.
    let neighbour = match kind {
        Boundary::Start => (0..word)
            .rev()
            .find_map(|w| ctc::tokens(ctx.words[w]))
            .and_then(|t| t.last().copied()),
        Boundary::End => (word + 1..ctx.words.len())
            .find_map(|w| ctc::tokens(ctx.words[w]))
            .map(|t| t[0]),
    };
    out.push(f64::from(edge));
    out.push(f64::from(letter_class(edge)));
    out.push(inner.map_or(0.0, |&t| f64::from(letter_class(t))));
    out.push(neighbour.map_or(0.0, |t| f64::from(letter_class(t))));
    out.push(letters.len() as f64);
    out.push((time.end_ms - time.start_ms) as f64);

    debug_assert_eq!(out.len(), FEATURE_COUNT);
    let mut values = [0f32; FEATURE_COUNT];
    for (v, x) in values.iter_mut().zip(out) {
        *v = x as f32;
    }
    Ok(Some(Features(values)))
}

/// How many consecutive path frames from `edge_frame` inward emit `edge` for `word`.
fn edge_run(ctx: &Context<'_>, word: usize, edge: u8, edge_frame: usize, kind: Boundary) -> u32 {
    let is_edge = |t: usize| {
        ctx.step(t)
            .is_some_and(|s| s.token == edge && s.word == Some(word as u32))
    };
    let mut run = 0u32;
    let mut t = edge_frame;
    while is_edge(t) {
        run += 1;
        match kind {
            Boundary::Start => t += 1,
            Boundary::End => match t.checked_sub(1) {
                Some(p) => t = p,
                None => break,
            },
        }
    }
    run
}

/// The band's steepest rise (start) or fall (end) near `b`: `(row ms − b, E(i) − E(i − 1))`.
fn steepest(mel: &MelFrames<'_>, bins: &Range<usize>, b: i64, kind: Boundary) -> (i64, f64) {
    let rows = mel.rows_in(b - EDGE_SEARCH_MS, b + EDGE_SEARCH_MS);
    let mut best: Option<(i64, f64)> = None;
    let mut prev = mel.band(rows.start - 1, bins);
    for i in rows {
        let e = mel.band(i, bins);
        let d = e - prev;
        prev = e;
        let better = match (best, kind) {
            (None, _) => true,
            (Some((_, x)), Boundary::Start) => d > x,
            (Some((_, x)), Boundary::End) => d < x,
        };
        if better {
            best = Some((mel.row_ms(i) - b, d));
        }
    }
    best.unwrap_or((0, 0.0))
}
