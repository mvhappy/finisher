//! The speech pipeline's [`Engines`] on ONNX Runtime (plan 8C Task 12 over Task 11's sessions):
//! each model's session opens the first time a stage needs it, and its vocabulary comes from
//! its own files under `model:<id>` through [`JobIo::read`].
//!
//! - VAD: [`Vad::stream`], the state carried across calls.
//! - ASR, `en`: Parakeet's front end and encoder over the chunk, then `tdt::greedy` over the
//!   joint and `tdt::words` (times from the encoder frames).
//! - ASR, the other five: whisper's 30 s log-mel window (a chunk is at most 30 s), the encoder,
//!   then `whisper::greedy` after the forced-language prompt and `whisper::words` (no times).
//! - Detection: whisper's encoder over the first 30 s of speech and `whisper::detect_language`.
//! - Alignment: wav2vec2's logits over the window's samples.

use std::collections::BTreeMap;

use fin_core::CoreError;
use fin_plugin_api::protocol::{ModelPath, PluginError};
use fin_plugin_sdk::onnx::ANALYSIS_FAILED;
use fin_speech::assemble::AsrWord;
use fin_speech::features::{parakeet, whisper as wfeat};
use fin_speech::verbalise::Lang;
use fin_speech::{tdt, whisper};

use crate::onnx_sessions::{Aligner, Models, Parakeet, Vad, Whisper};
use crate::speech::{Engines, JobIo, PARAKEET, SILERO, WAV2VEC2, WHISPER, plugin_error};

/// The largest vocabulary file read.
const VOCAB_CAP: u64 = 16 << 20;

/// A model the job was not given: `ANALYSIS_FAILED {stage: model, reason: missing, model}`.
fn missing(id: &str) -> PluginError {
    PluginError::new(ANALYSIS_FAILED, format!("the job names no model {id}"))
        .with("stage", "model")
        .with("reason", "missing")
        .with("model", id)
}

fn vocab_failed(id: &str, message: impl Into<String>) -> PluginError {
    PluginError::new(ANALYSIS_FAILED, message)
        .with("stage", "model")
        .with("reason", "vocab")
        .with("model", id)
}

/// A session callback's error as `fin-speech` wants it (the original kept aside).
fn core(slot: &mut Option<PluginError>, e: PluginError) -> CoreError {
    let c = CoreError::new("ANALYSIS_FAILED", e.message.clone());
    *slot = Some(e);
    c
}

/// Parakeet's SentencePiece pieces (`tokenizer.vocab`: one `piece<TAB>score` per line).
pub fn tdt_vocab(text: &[u8]) -> Result<tdt::Vocab, String> {
    let text = std::str::from_utf8(text).map_err(|e| format!("tokenizer.vocab: {e}"))?;
    let pieces: Vec<&str> = text
        .lines()
        .map(|l| l.split('\t').next().unwrap_or(""))
        .collect();
    Ok(tdt::Vocab::new(&pieces))
}

/// whisper's vocabulary from `vocab.json` and `added_tokens.json` (token → id maps).
pub fn whisper_vocab(vocab: &[u8], added: &[u8]) -> Result<whisper::Vocab, String> {
    let ids = |bytes: &[u8], file: &str| -> Result<Vec<String>, String> {
        let map: BTreeMap<String, u32> =
            serde_json::from_slice(bytes).map_err(|e| format!("{file}: {e}"))?;
        let mut v: Vec<(u32, String)> = map.into_iter().map(|(k, i)| (i, k)).collect();
        v.sort();
        Ok(v.into_iter().map(|(_, k)| k).collect())
    };
    let normal = ids(vocab, "vocab.json")?;
    let known: std::collections::BTreeSet<&String> = normal.iter().collect();
    let specials: Vec<String> = ids(added, "added_tokens.json")?
        .into_iter()
        .filter(|k| !known.contains(k))
        .collect();
    whisper::Vocab::new(&normal, &specials).map_err(|e| e.message)
}

/// The four models of one job, opened on demand.
pub struct OnnxEngines<'a> {
    models: Models<'a>,
    paths: BTreeMap<String, ModelPath>,
    vad: Option<Vad>,
    parakeet: Option<(Parakeet, tdt::Vocab)>,
    whisper: Option<(Whisper, whisper::Vocab)>,
    aligner: Option<Aligner>,
    /// Vocabulary bytes read through the job's host side before a session needs them.
    files: BTreeMap<(String, String), Vec<u8>>,
}

impl<'a> OnnxEngines<'a> {
    /// The engines over `models` (the job's runtime and handles) and the job's model list.
    pub fn new(models: Models<'a>, paths: &[ModelPath]) -> OnnxEngines<'a> {
        OnnxEngines {
            models,
            paths: paths.iter().map(|m| (m.id.clone(), m.clone())).collect(),
            vad: None,
            parakeet: None,
            whisper: None,
            aligner: None,
            files: BTreeMap::new(),
        }
    }

    /// Reads the vocabularies the job will need through `io` (`model:<id>` handles). The
    /// pipeline calls the engines without `io`, so they are read first.
    pub fn load_vocabularies(&mut self, io: &mut dyn JobIo) -> Result<(), PluginError> {
        for (id, file) in [
            (PARAKEET, "tokenizer.vocab"),
            (WHISPER, "vocab.json"),
            (WHISPER, "added_tokens.json"),
        ] {
            if self.paths.contains_key(id) {
                let bytes = io.read(&format!("model:{id}"), file, VOCAB_CAP)?;
                self.files.insert((id.into(), file.into()), bytes);
            }
        }
        Ok(())
    }

    fn model(&self, id: &str) -> Result<&ModelPath, PluginError> {
        self.paths.get(id).ok_or_else(|| missing(id))
    }

    fn file(&self, id: &str, file: &str) -> Result<&[u8], PluginError> {
        self.files
            .get(&(id.to_owned(), file.to_owned()))
            .map(Vec::as_slice)
            .ok_or_else(|| vocab_failed(id, format!("{file} was not read")))
    }

    fn parakeet(&mut self) -> Result<&mut (Parakeet, tdt::Vocab), PluginError> {
        if self.parakeet.is_none() {
            let vocab = tdt_vocab(self.file(PARAKEET, "tokenizer.vocab")?)
                .map_err(|e| vocab_failed(PARAKEET, e))?;
            let p = Parakeet::open(&self.models, self.model(PARAKEET)?)?;
            self.parakeet = Some((p, vocab));
        }
        Ok(self.parakeet.as_mut().expect("opened"))
    }

    fn whisper(&mut self) -> Result<&mut (Whisper, whisper::Vocab), PluginError> {
        if self.whisper.is_none() {
            let vocab = whisper_vocab(
                self.file(WHISPER, "vocab.json")?,
                self.file(WHISPER, "added_tokens.json")?,
            )
            .map_err(|e| vocab_failed(WHISPER, e))?;
            let w = Whisper::open(&self.models, self.model(WHISPER)?)?;
            self.whisper = Some((w, vocab));
        }
        Ok(self.whisper.as_mut().expect("opened"))
    }

    /// Parakeet's words for one chunk (times from its encoder frames, from `offset_ms`).
    pub fn parakeet_words(
        &mut self,
        samples: &[f32],
        offset_ms: u64,
    ) -> Result<Vec<AsrWord>, PluginError> {
        let (p, vocab) = self.parakeet()?;
        let enc = p.encode(&parakeet::FrontEnd::new().log_mel(samples))?;
        let blank = vocab.blank();
        let config = tdt::TdtConfig {
            blank,
            durations: &tdt::DURATIONS,
            max_symbols: tdt::MAX_SYMBOLS,
        };
        let mut err = None;
        let mut joint = |frame: usize, last: u32, state: &_| {
            p.joint(&enc, frame, last, state, blank, tdt::DURATIONS.len())
                .map_err(|e| core(&mut err, e))
        };
        let tokens = match tdt::greedy(enc.frames, Parakeet::initial_state(), &config, &mut joint) {
            Ok(t) => t,
            Err(e) => return Err(err.unwrap_or_else(|| plugin_error(e))),
        };
        tdt::words(&tokens, vocab, offset_ms).map_err(plugin_error)
    }

    /// whisper's words for one chunk (at most 30 s), `lang` forced.
    pub fn whisper_words(
        &mut self,
        lang: Lang,
        samples: &[f32],
    ) -> Result<Vec<AsrWord>, PluginError> {
        let (w, vocab) = self.whisper()?;
        w.encode(&wfeat::FrontEnd::new().log_mel_chunk(samples))?;
        let prompt = vocab.prompt(lang).map_err(plugin_error)?;
        let mut err = None;
        let mut decoder = |seq: &[u32]| w.logits(seq).map_err(|e| core(&mut err, e));
        let decoded = match whisper::greedy(vocab, &prompt, &mut decoder) {
            Ok(d) => d,
            Err(e) => return Err(err.unwrap_or_else(|| plugin_error(e))),
        };
        Ok(whisper::words(vocab, &decoded))
    }
}

impl Engines for OnnxEngines<'_> {
    fn vad(&mut self, samples: &[f32], first: bool) -> Result<Vec<f32>, PluginError> {
        if self.vad.is_none() {
            self.vad = Some(Vad::open(&self.models, self.model(SILERO)?)?);
        }
        self.vad.as_mut().expect("opened").stream(samples, first)
    }

    fn detect_language(&mut self, speech: &[f32]) -> Result<String, PluginError> {
        let (w, vocab) = self.whisper()?;
        w.encode(&wfeat::FrontEnd::new().log_mel_chunk(speech))?;
        let mut err = None;
        let mut decoder = |seq: &[u32]| w.logits(seq).map_err(|e| core(&mut err, e));
        whisper::detect_language(vocab, &mut decoder)
            .map_err(|e| err.take().unwrap_or_else(|| plugin_error(e)))
    }

    fn asr(
        &mut self,
        lang: Lang,
        samples: &[f32],
        offset_ms: u64,
    ) -> Result<Vec<AsrWord>, PluginError> {
        // The VAD is done once ASR starts, and English needs no whisper after its detection.
        self.vad = None;
        match lang {
            Lang::En => {
                self.whisper = None;
                self.parakeet_words(samples, offset_ms)
            }
            _ => self.whisper_words(lang, samples),
        }
    }

    fn align(&mut self, samples: &[f32]) -> Result<(Vec<f32>, usize), PluginError> {
        if self.aligner.is_none() {
            self.aligner = Some(Aligner::open(&self.models, self.model(WAV2VEC2)?)?);
        }
        self.aligner.as_mut().expect("opened").logits(samples)
    }
}
