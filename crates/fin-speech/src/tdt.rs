//! Parakeet-TDT greedy decoding (plan 8C Task 10, Decision 7): the loop over the model's
//! encoder frames, with the prediction network and the joint behind one callback, so the loop
//! is pure and A0-tested while ONNX Runtime runs the networks (Task 11).
//!
//! **The rule** (NVIDIA's TDT greedy decoding, Xu et al. 2023, as NeMo's `GreedyTDTInfer`
//! does it; read as a reference, nothing copied): at frame `t` the joint scores the frame
//! against the prediction network's state after the last emitted token (the blank before the
//! first, NeMo's start symbol), giving token logits (the vocabulary, then the blank) and
//! duration logits (one per entry of [`TdtConfig::durations`]). The token and the duration are
//! each the arg-max (ties: the lower index). A non-blank token is emitted and the prediction
//! state moves on; a blank leaves it. Then `t` advances by the duration, with two guards that
//! bound the loop: a blank with duration 0 advances by 1 (it would otherwise repeat forever), and
//! after [`TdtConfig::max_symbols`] queries at one frame the frame advances by 1.
//!
//! **Open against NeMo (Task 11).** How the `max_symbols` guard counts (every query here, a
//! blank included) and whether a non-blank token with duration 0 at the bound advances by 1 are
//! read from the paper, not confirmed against `GreedyTDTInfer`'s source; Task 11 checks the
//! loop against the real model's output and changes it, with a `SPEECH_VERSION` bump, if they
//! differ.
//!
//! **Words.** The tokens are SentencePiece pieces: `▁` starts a word, `<0xHH>` is one raw
//! byte, and the control pieces (`<unk>`, `<s>`, `</s>`, `<pad>`) are no bytes. [`words`]
//! turns them into [`AsrWord`]s with the recogniser's own times (a token at frame `f` with
//! duration `d` spans `[f, f + max(d, 1))` frames of [`FRAME_MS`]), which the
//! transcript uses only when the aligner failed for the whole chunk (`timing: asr`).
//!
//! **Determinism (A0).** Arg-max compares `f32`s; a token's probability is the softmax of its
//! logit in `f64` (the maximum subtracted, `libm::exp` summed in id order).

use fin_core::CoreError;

use crate::assemble::{AsrPiece, AsrWord, asr_words};
use crate::ctc::WordTime;

/// Parakeet's encoder frame: 8× subsampling of 10 ms feature hops.
pub const FRAME_MS: u64 = 80;
/// Parakeet-TDT 0.6B v2's durations (`model_config.yaml`: `durations: [0, 1, 2, 3, 4]`).
pub const DURATIONS: [u32; 5] = [0, 1, 2, 3, 4];
/// The most joint queries per frame (NeMo's `max_symbols` for the model: 10).
pub const MAX_SYMBOLS: u32 = 10;

/// `ANALYSIS_FAILED {stage: "asr"}`.
pub(crate) fn failed(message: impl Into<String>) -> CoreError {
    CoreError::new("ANALYSIS_FAILED", format!("asr: {}", message.into()))
        .with_detail("stage", "asr")
}

/// The decoding's constants.
#[derive(Debug, Clone, Copy)]
pub struct TdtConfig<'a> {
    /// The blank's id: the vocabulary size (the last token logit).
    pub blank: u32,
    /// The frame advance each duration logit stands for.
    pub durations: &'a [u32],
    /// The most joint queries at one frame.
    pub max_symbols: u32,
}

/// What the joint answers for one query.
#[derive(Debug, Clone)]
pub struct JointOut<S> {
    /// `blank + 1` logits: the vocabulary, then the blank.
    pub token_logits: Vec<f32>,
    /// One logit per duration.
    pub duration_logits: Vec<f32>,
    /// The prediction network's state after the queried token, kept only if a non-blank token
    /// is emitted.
    pub state: S,
}

/// The prediction network and joint behind one call: `(frame, last_token, state)` to the
/// joint's answer ([`greedy`]).
pub type Joint<'a, S> = dyn FnMut(usize, u32, &S) -> Result<JointOut<S>, CoreError> + 'a;

/// One emitted token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TdtToken {
    pub id: u32,
    /// The encoder frame it was emitted at.
    pub frame: u32,
    /// The duration the joint predicted with it, in frames.
    pub duration: u32,
    /// Its softmax probability among the token logits.
    pub prob: f64,
}

/// The index of the largest of `v` (ties: the lower index); `None` for an empty slice or one
/// holding a NaN.
pub(crate) fn argmax(v: &[f32]) -> Option<usize> {
    if v.iter().any(|x| x.is_nan()) {
        return None;
    }
    let mut best: Option<usize> = None;
    for (i, &x) in v.iter().enumerate() {
        if best.is_none_or(|b| x > v[b]) {
            best = Some(i);
        }
    }
    best
}

/// The softmax probability of `v[k]`, in `f64`: the maximum subtracted, `libm::exp` summed in
/// index order (a `−∞` term adds 0).
pub(crate) fn softmax_prob(v: &[f32], k: usize) -> f64 {
    let max = v
        .iter()
        .fold(f64::NEG_INFINITY, |m, &x| m.max(f64::from(x)));
    let mut sum = 0.0f64;
    for &x in v {
        sum += libm::exp(f64::from(x) - max);
    }
    libm::exp(f64::from(v[k]) - max) / sum
}

/// The greedy decode of `frames` encoder frames. `joint(frame, last_token, state)` runs the
/// prediction network on the last emitted token (the blank at first) from `state` and the joint
/// on encoder frame `frame`. A wrong logit count, a non-finite logit or an invalid config is
/// `ANALYSIS_FAILED {stage: "asr"}`; the callback's own errors pass through.
pub fn greedy<S>(
    frames: usize,
    initial: S,
    config: &TdtConfig<'_>,
    joint: &mut Joint<'_, S>,
) -> Result<Vec<TdtToken>, CoreError> {
    if config.durations.is_empty() || config.max_symbols == 0 {
        return Err(failed(
            "the TDT config has no durations or a zero symbol bound",
        ));
    }
    let tokens = config.blank as usize + 1;
    let mut out = Vec::new();
    let mut state = initial;
    let mut last = config.blank;
    let mut t = 0usize;
    while t < frames {
        let mut symbols = 0u32;
        loop {
            let o = joint(t, last, &state)?;
            if o.token_logits.len() != tokens || o.duration_logits.len() != config.durations.len() {
                return Err(failed(format!(
                    "the joint answered {} token and {} duration logits, not {tokens} and {}",
                    o.token_logits.len(),
                    o.duration_logits.len(),
                    config.durations.len()
                )));
            }
            if o.token_logits
                .iter()
                .chain(&o.duration_logits)
                .any(|x| !x.is_finite())
            {
                return Err(failed(format!("a joint logit at frame {t} is not finite")));
            }
            let (Some(k), Some(d)) = (argmax(&o.token_logits), argmax(&o.duration_logits)) else {
                return Err(failed("the joint answered no logits"));
            };
            let duration = config.durations[d];
            let blank = k as u32 == config.blank;
            if !blank {
                out.push(TdtToken {
                    id: k as u32,
                    frame: t as u32,
                    duration,
                    prob: softmax_prob(&o.token_logits, k),
                });
                state = o.state;
                last = k as u32;
            }
            symbols += 1;
            if duration > 0 {
                t += duration as usize;
                break;
            }
            if blank || symbols >= config.max_symbols {
                t += 1;
                break;
            }
        }
    }
    Ok(out)
}

/// SentencePiece pieces by id (the blank excluded).
#[derive(Debug, Clone)]
pub struct Vocab {
    pieces: Vec<Vec<u8>>,
}

/// SentencePiece's control pieces (unknown, start, end, padding): they carry no text.
pub const CONTROL_PIECES: [&str; 4] = ["<unk>", "<s>", "</s>", "<pad>"];

/// `<0xHH>`'s byte.
fn byte_piece(p: &str) -> Option<u8> {
    let hex = p.strip_prefix("<0x")?.strip_suffix('>')?;
    if hex.len() != 2 {
        return None;
    }
    u8::from_str_radix(hex, 16).ok()
}

impl Vocab {
    /// The pieces in id order. `▁` (U+2581) becomes a space; `<0xHH>` one byte; the control
    /// pieces [`CONTROL_PIECES`] none.
    pub fn new<S: AsRef<str>>(pieces: &[S]) -> Vocab {
        let pieces = pieces
            .iter()
            .map(|p| {
                let p = p.as_ref();
                match byte_piece(p) {
                    Some(b) => vec![b],
                    None if CONTROL_PIECES.contains(&p) => Vec::new(),
                    None => p.replace('\u{2581}', " ").into_bytes(),
                }
            })
            .collect();
        Vocab { pieces }
    }

    /// The vocabulary size, which is also the blank's id.
    pub fn blank(&self) -> u32 {
        self.pieces.len() as u32
    }
}

/// The words of a chunk's tokens, each timed from its tokens' frames (`offset_ms` is the
/// source time of frame 0). A token id outside `vocab` is `ANALYSIS_FAILED {stage: "asr"}`.
pub fn words(
    tokens: &[TdtToken],
    vocab: &Vocab,
    offset_ms: u64,
) -> Result<Vec<AsrWord>, CoreError> {
    let mut pieces = Vec::with_capacity(tokens.len());
    for t in tokens {
        let bytes = vocab
            .pieces
            .get(t.id as usize)
            .ok_or_else(|| failed(format!("token {} is outside the vocabulary", t.id)))?;
        let frames = u64::from(t.frame);
        pieces.push(AsrPiece {
            bytes: bytes.clone(),
            prob: t.prob,
            time: Some(WordTime {
                start_ms: offset_ms + frames * FRAME_MS,
                end_ms: offset_ms + (frames + u64::from(t.duration.max(1))) * FRAME_MS,
            }),
        });
    }
    Ok(asr_words(&pieces))
}
