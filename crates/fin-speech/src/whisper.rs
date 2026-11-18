//! whisper large-v3-turbo greedy decoding (plan 8C Task 10, Decision 7): the token loop over a
//! decoder callback, the forced-language prompt, the stops and the byte-level detokenisation,
//! pure and A0-tested while ONNX Runtime runs the encoder and decoder (Task 11).
//!
//! **Prompt.** `<|startoftranscript|><|xx|><|transcribe|><|notimestamps|>` with the language
//! forced ([`Vocab::prompt`]); timing comes from the aligner, so no timestamp token is ever
//! decoded. [`detect_language`] reads the language tokens' logits after the start token alone
//! (whisper's own detection), for the analyzer to run over the first 30 s of speech when the
//! request names no language.
//!
//! **Greedy loop** ([`greedy`]): the decoder gets the whole sequence so far (the prompt, then
//! the tokens decoded) and answers the next token's logits; every special token but
//! `<|endoftext|>` is suppressed, and at the first step `<|endoftext|>` and the bare space are
//! too (whisper's `SuppressBlank`); the token is the arg-max (ties: the lower id). whisper's
//! default `suppress_tokens="-1"` set (the non-speech symbols: `♪`, brackets, speaker dashes
//! and the like) is **not** suppressed: it is a list of token ids built from the tokenizer, not
//! from the vocabulary file alone, and these symbols at worst add a word with low confidence
//! that the boundary and caption stages handle as any other; Task 11 compares against the real
//! model and adds it, with a `SPEECH_VERSION` bump, if the A1 fixtures need it. It stops at
//! `<|endoftext|>`, after [`MAX_TOKENS`] tokens (whisper's `sample_len`, half the text
//! context), or at a **repetition**: when the tokens end with `r` copies of one block of
//! `p ≤` [`REPEAT_MAX_PERIOD`] tokens and `r ≥ max(`[`REPEAT_MIN_COPIES`]`, ⌈`[`REPEAT_TOKENS`]`
//! / p⌉)` (16 of one token, 8 of a pair, 4 of a block of 4 or more), the copies after the first
//! are dropped and decoding stops (the loop a hallucinating decoder falls into).
//!
//! **Detokenisation** ([`Vocab::decode`], [`words`]): the vocabulary's tokens are GPT-2
//! byte-level strings (each character one byte, through GPT-2's fixed byte-to-character table),
//! so a character may be split over tokens; the bytes are joined first and decoded as UTF-8
//! (invalid sequences become U+FFFD), then split into words at ASCII whitespace.
//!
//! **Determinism (A0).** Arg-max compares `f32`s; a token's probability is the softmax of its
//! logit in `f64` (the maximum subtracted, `libm::exp` summed in id order, suppressed ids
//! excluded).

use fin_core::CoreError;

use crate::assemble::{AsrPiece, AsrWord, asr_words};
use crate::tdt::failed;
use crate::verbalise::Lang;

/// The most tokens decoded per chunk (whisper's `sample_len`: `n_text_ctx / 2`).
pub const MAX_TOKENS: usize = 224;
/// The longest repeated block the repetition stop looks for.
pub const REPEAT_MAX_PERIOD: usize = 32;
/// The fewest copies of a block that stop decoding.
pub const REPEAT_MIN_COPIES: usize = 4;
/// The fewest repeated tokens that stop decoding (`copies · period`).
pub const REPEAT_TOKENS: usize = 16;

/// A whisper vocabulary: the byte-level tokens by id, then the special tokens.
#[derive(Debug, Clone)]
pub struct Vocab {
    bytes: Vec<Vec<u8>>,
    eot: u32,
    sot: u32,
    transcribe: u32,
    no_timestamps: u32,
    space: Option<u32>,
    languages: Vec<(String, u32)>,
    len: u32,
}

/// GPT-2's byte-level alphabet, inverted: the byte a token character stands for. Bytes
/// `!`–`~`, `¡`–`¬` and `®`–`ÿ` are their own character; the other 68 are U+0100 on, in byte
/// order.
fn char_byte(c: char) -> Option<u8> {
    let printable = |b: u32| matches!(b, 0x21..=0x7E | 0xA1..=0xAC | 0xAE..=0xFF);
    let u = c as u32;
    if printable(u) {
        return Some(u as u8);
    }
    let n = u.checked_sub(256)?;
    (0u32..=255)
        .filter(|&b| !printable(b))
        .nth(n as usize)
        .map(|b| b as u8)
}

/// `<|xx|>` for a language tag of 2–3 lower-case letters.
fn language_of(special: &str) -> Option<&str> {
    let tag = special.strip_prefix("<|")?.strip_suffix("|>")?;
    ((2..=3).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_lowercase())).then_some(tag)
}

impl Vocab {
    /// `normal` are the byte-level tokens in id order (`vocab.json`'s ids `0..n`); `specials`
    /// the special tokens from id `n` on (`added_tokens`, `<|endoftext|>` first). The specials
    /// the decoding needs must be present, every normal token must be a byte-level string;
    /// else `ANALYSIS_FAILED {stage: "asr"}`.
    pub fn new<S: AsRef<str>, T: AsRef<str>>(
        normal: &[S],
        specials: &[T],
    ) -> Result<Vocab, CoreError> {
        let mut bytes = Vec::with_capacity(normal.len());
        for (id, t) in normal.iter().enumerate() {
            let b: Option<Vec<u8>> = t.as_ref().chars().map(char_byte).collect();
            bytes.push(
                b.ok_or_else(|| failed(format!("whisper token {id} is not a byte-level string")))?,
            );
        }
        let n = normal.len() as u32;
        let find = |name: &str| -> Result<u32, CoreError> {
            specials
                .iter()
                .position(|s| s.as_ref() == name)
                .map(|i| n + i as u32)
                .ok_or_else(|| failed(format!("the whisper vocabulary has no {name}")))
        };
        let eot = find("<|endoftext|>")?;
        if eot != n {
            return Err(failed("<|endoftext|> is not the first special token"));
        }
        let languages = specials
            .iter()
            .enumerate()
            .filter_map(|(i, s)| language_of(s.as_ref()).map(|t| (t.to_string(), n + i as u32)))
            .collect();
        let space = bytes.iter().position(|b| b == b" ").map(|i| i as u32);
        Ok(Vocab {
            eot,
            sot: find("<|startoftranscript|>")?,
            transcribe: find("<|transcribe|>")?,
            no_timestamps: find("<|notimestamps|>")?,
            space,
            languages,
            len: n + specials.len() as u32,
            bytes,
        })
    }

    /// The number of token ids (the decoder's logit count).
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// Whether the vocabulary is empty (never, once built).
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// `<|endoftext|>`.
    pub fn eot(&self) -> u32 {
        self.eot
    }

    /// The id of language token `<|tag|>`.
    pub fn language_token(&self, tag: &str) -> Option<u32> {
        self.languages
            .iter()
            .find(|(t, _)| t == tag)
            .map(|(_, id)| *id)
    }

    /// The forced prompt for `lang`; a vocabulary without its language token is
    /// `ANALYSIS_FAILED {stage: "asr"}`.
    pub fn prompt(&self, lang: Lang) -> Result<Vec<u32>, CoreError> {
        let l = self
            .language_token(lang.tag())
            .ok_or_else(|| failed(format!("the whisper vocabulary has no <|{}|>", lang.tag())))?;
        Ok(vec![self.sot, l, self.transcribe, self.no_timestamps])
    }

    /// The bytes of `ids`' normal tokens, joined (special tokens give none).
    pub fn decode(&self, ids: &[u32]) -> Vec<u8> {
        ids.iter()
            .filter_map(|&id| self.bytes.get(id as usize))
            .flatten()
            .copied()
            .collect()
    }
}

/// The decoder behind one call: the sequence so far to the next token's logits ([`greedy`]).
pub type Decoder<'a> = dyn FnMut(&[u32]) -> Result<Vec<f32>, CoreError> + 'a;

/// Why decoding stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    EndOfText,
    Cap,
    Repetition,
}

/// One decoded token and its probability.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhisperToken {
    pub id: u32,
    pub prob: f64,
}

/// The decoded tokens (the prompt and `<|endoftext|>` excluded) and why decoding stopped.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub tokens: Vec<WhisperToken>,
    pub stop: Stop,
}

/// One decoder answer, checked: `vocab.len()` logits, all finite (as `tdt::greedy` checks
/// the joint's).
fn ask(vocab: &Vocab, decoder: &mut Decoder<'_>, seq: &[u32]) -> Result<Vec<f32>, CoreError> {
    let logits = decoder(seq)?;
    if logits.len() != vocab.len() {
        return Err(failed(format!(
            "the decoder answered {} logits for a vocabulary of {}",
            logits.len(),
            vocab.len()
        )));
    }
    if let Some(i) = logits.iter().position(|x| !x.is_finite()) {
        return Err(failed(format!("decoder logit {i} is {}", logits[i])));
    }
    Ok(logits)
}

/// The number of tokens to drop when `ids` end in a repetition (the module docs give the
/// rule): all but the first copy.
fn repetition(ids: &[u32]) -> Option<usize> {
    let n = ids.len();
    for p in 1..=REPEAT_MAX_PERIOD.min(n / 2) {
        let need = REPEAT_MIN_COPIES.max(REPEAT_TOKENS.div_ceil(p));
        if need * p > n {
            continue;
        }
        let block = &ids[n - p..];
        let copies = ids.rchunks_exact(p).take_while(|c| *c == block).count();
        if copies >= need {
            return Some((copies - 1) * p);
        }
    }
    None
}

/// The greedy decode after `prompt` (the module docs give the rule). A logit count other than
/// the vocabulary's or a non-finite logit is `ANALYSIS_FAILED {stage: "asr"}`; the callback's
/// own errors pass through.
pub fn greedy(
    vocab: &Vocab,
    prompt: &[u32],
    decoder: &mut Decoder<'_>,
) -> Result<Decoded, CoreError> {
    let mut seq = prompt.to_vec();
    let mut tokens: Vec<WhisperToken> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    loop {
        if tokens.len() >= MAX_TOKENS {
            return Ok(Decoded {
                tokens,
                stop: Stop::Cap,
            });
        }
        let mut logits = ask(vocab, decoder, &seq)?;
        for v in &mut logits[vocab.eot as usize + 1..] {
            *v = f32::NEG_INFINITY;
        }
        if tokens.is_empty() {
            logits[vocab.eot as usize] = f32::NEG_INFINITY;
            if let Some(s) = vocab.space {
                logits[s as usize] = f32::NEG_INFINITY;
            }
        }
        let k = crate::tdt::argmax(&logits)
            .filter(|&k| logits[k] > f32::NEG_INFINITY)
            .ok_or_else(|| failed("every decoder logit is suppressed"))?;
        if k as u32 == vocab.eot {
            return Ok(Decoded {
                tokens,
                stop: Stop::EndOfText,
            });
        }
        let prob = crate::tdt::softmax_prob(&logits, k);
        tokens.push(WhisperToken { id: k as u32, prob });
        ids.push(k as u32);
        seq.push(k as u32);
        if let Some(drop) = repetition(&ids) {
            tokens.truncate(tokens.len() - drop);
            return Ok(Decoded {
                tokens,
                stop: Stop::Repetition,
            });
        }
    }
}

/// The language whisper hears: the tag (`en`, `uk` …) of the language token with the highest
/// logit after `<|startoftranscript|>` alone (ties: the lower id).
pub fn detect_language(vocab: &Vocab, decoder: &mut Decoder<'_>) -> Result<String, CoreError> {
    let logits = ask(vocab, decoder, &[vocab.sot])?;
    let mut best: Option<(&str, f32)> = None;
    for (tag, id) in &vocab.languages {
        let v = logits[*id as usize];
        if best.is_none_or(|(_, b)| v > b) {
            best = Some((tag, v));
        }
    }
    best.map(|(t, _)| t.to_string())
        .ok_or_else(|| failed("the whisper vocabulary has no language tokens"))
}

/// The words of a chunk's decoded tokens (no times: whisper is decoded without timestamps).
pub fn words(vocab: &Vocab, decoded: &Decoded) -> Vec<AsrWord> {
    let pieces: Vec<AsrPiece> = decoded
        .tokens
        .iter()
        .map(|t| AsrPiece {
            bytes: vocab.decode(&[t.id]),
            prob: t.prob,
            time: None,
        })
        .collect();
    asr_words(&pieces)
}
