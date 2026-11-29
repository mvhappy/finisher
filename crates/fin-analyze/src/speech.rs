//! The `speech` analyzer (plan 8C Task 12, Decisions 7, 13–15, 24): a `plugin.analyze` v1 run
//! to a validated [`Transcript`] in `out/artifact.json`.
//!
//! **Flow** ([`run`]): the language from the request, refused up front when it is not one of
//! the six (`ANALYSIS_LANGUAGE_UNSUPPORTED`); the `in/` budget ([`pcm::check_budget`]); pass 1
//! pages the input through Silero ([`Engines::vad`], its state carried across pages) and cuts
//! the regions into chunks of at most 30 s (`fin_speech::vad`); with no language in the
//! request, whisper's detection over the first 30 s of speech; pass 2 pages the chunks'
//! aligner windows (chunk ± 1 s) and per chunk runs the recogniser (Parakeet for `en`, else
//! whisper with the language forced), verbalises and normalises its words, aligns them (CTC
//! over the window), corrects each aligned word's boundaries (the start corrector, the end rule
//! of the params) and folds them into display times; then `fin_speech::assemble::transcript`
//! (which validates), and the JSON written with its declared size. Progress is reported per
//! page and per chunk and repeated by a [`Ticker`] at least every [`progress::INTERVAL`]; a
//! cancel is honoured between pages, VAD slices and chunks (`JOB_CANCELLED`).
//!
//! **Seams** (Task 12 design ruling, option C): [`JobIo`] is the job's host side, one method
//! per host facility (`media.pcm`, a file under a handle, the declared-size output, cancel,
//! progress); [`Engines`] is the models (`crate::engines` runs them on ONNX Runtime; the
//! tests give synthetic posteriors). The SDK's analyzer entry (Task 26) adapts its `Host` to
//! [`JobIo`] (`crate::host_io`), which `main.rs` serves.
//!
//! **The start corrector** is [`START_CORRECTOR`]: Task 24's start model,
//! `data/boundary-start-v1.bin` in the package, read under the job's `pkg` handle before any
//! work; the transcript names it ([`CORRECTOR_NAME`]) in `models.corrector`. The file is
//! required: a missing, unreadable or invalid one (not a `FINGBT1` start model of this build's
//! feature set) is `ANALYSIS_FAILED {stage: boundary, reason: corrector}`.
//! [`StartCorrector::Identity`] (raw CTC starts, `models.corrector: "none"`) remains for tests.
//! **The end rule** is the params' `endRules[<language>]`, default `raw`; a corrector rule is
//! refused: the end model is a Task 25 candidate the analyzer does not use.

use std::collections::BTreeMap;
use std::time::Duration;

use fin_core::CoreError;
use fin_core::analysis::{ArtifactKind, BuiltinArtifactKind, Transcript, TranscriptModels};
use fin_plugin_api::protocol::calls_analysis::{MediaPcm, MediaPcmReply};
use fin_plugin_api::protocol::{AnalyzeResult, AnalyzeRun, ArtifactOut, PluginError};
use fin_plugin_sdk::command::cancelled;
use fin_plugin_sdk::onnx::ANALYSIS_FAILED;
use fin_speech::assemble::{self, AsrWord, ChunkTiming, ChunkWords, Meta};
use fin_speech::boundary::Boundary;
use fin_speech::boundary::features::{Context, MelFrames};
use fin_speech::boundary::gbt::{Model, Node};
use fin_speech::boundary::rules::{Correctors, EndRule, Rules, StartRule};
use fin_speech::ctc::{self, LogProbs, Window};
use fin_speech::features::whisper as wfeat;
use fin_speech::verbalise::Lang;
use fin_speech::{normalise, vad};
use serde::Deserialize;

use crate::pcm::{self, PER_MS};
use crate::progress::{self, Phase, Sink, Ticker};

/// The analyzer's id in the manifest.
pub const ANALYZER: &str = "speech";
/// The analyzer's version before `+s<SPEECH_VERSION>` (the manifest's, `tests/manifest.rs`):
/// bumped with any change to the transcript this binary writes for the same input (0.2.0:
/// Task 24's start corrector).
pub const ANALYZER_VERSION: &str = "0.2.0";
/// The output's plain name in `out/`.
pub const OUTPUT: &str = "artifact.json";
/// The models' ids (the speech package's `models.lock.json`).
pub const SILERO: &str = "silero-vad";
pub const PARAKEET: &str = "parakeet-tdt-0.6b-v2";
pub const WHISPER: &str = "whisper-large-v3-turbo";
pub const WAV2VEC2: &str = "wav2vec2-base-960h";
/// The start corrector's name in a transcript once it ships.
pub const CORRECTOR_NAME: &str = "finisher/boundary-start";
/// A transcript's `models` entry for a stage that did not run.
pub const NONE: &str = "none";
/// Samples the VAD hears per call (a minute: cancel and progress between them).
const VAD_SLICE: usize = 60 * 16_000;

/// The job's host side (the SDK `Host`'s facilities, one to one).
pub trait JobIo {
    /// `media.pcm`.
    fn pcm(&mut self, req: &MediaPcm) -> Result<MediaPcmReply, PluginError>;
    /// The whole of `path` under `handle` (`in`, `pkg`, `model:<id>`), at most `cap` bytes.
    fn read(&mut self, handle: &str, path: &str, cap: u64) -> Result<Vec<u8>, PluginError>;
    /// `out/<name>` with exactly `bytes` (the declared-size writer).
    fn output(&mut self, name: &str, bytes: &[u8]) -> Result<(), PluginError>;
    /// Whether the host cancelled the job.
    fn cancelled(&self) -> bool;
    /// Where progress reports go (sent from a ticker thread too).
    fn progress(&self) -> Sink;
}

/// The models, as the pipeline calls them.
pub trait Engines {
    /// Silero's probabilities for `samples`, one per 512-sample window, its state carried from
    /// the previous call unless `first`; only the input's last call may end in a partial
    /// window (zero-padded).
    fn vad(&mut self, samples: &[f32], first: bool) -> Result<Vec<f32>, PluginError>;
    /// The language tag whisper hears in `speech` (at most 30 s).
    fn detect_language(&mut self, speech: &[f32]) -> Result<String, PluginError>;
    /// One chunk's display words (Parakeet for `en`, else whisper forced to `lang`), times in
    /// source ms (`offset_ms` is the chunk's start).
    fn asr(
        &mut self,
        lang: Lang,
        samples: &[f32],
        offset_ms: u64,
    ) -> Result<Vec<AsrWord>, PluginError>;
    /// wav2vec2's CTC logits for one window's samples, `[frames][32]`, and the frame count.
    fn align(&mut self, samples: &[f32]) -> Result<(Vec<f32>, usize), PluginError>;
}

/// Where starts get their correction (the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartCorrector {
    /// A zero offset: raw CTC starts.
    Identity,
    /// A `FINGBT1` start model at this path under `pkg`.
    File(&'static str),
}

/// The shipped choice: Task 24's start model in the package.
pub const START_CORRECTOR: StartCorrector = StartCorrector::File("data/boundary-start-v1.bin");
/// The largest boundary model file read.
const CORRECTOR_CAP: u64 = 16 << 20;

/// The pipeline's knobs; [`Options::default`] is the analyzer's.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub page_ms: u64,
    pub tick: Duration,
    pub corrector: StartCorrector,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            page_ms: pcm::PAGE_MS,
            tick: progress::INTERVAL,
            corrector: START_CORRECTOR,
        }
    }
}

/// The analyzer's params (the resolved values; Decision 19).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Params {
    /// The end rule per language tag (primary subtag), default `raw`.
    #[serde(default)]
    end_rules: BTreeMap<String, EndRule>,
}

/// A `fin-speech` error as the job's.
pub fn plugin_error(e: CoreError) -> PluginError {
    let mut out = PluginError::new(e.code, e.message);
    if let serde_json::Value::Object(map) = e.details {
        out.details = map;
    }
    out.fix = e.fix;
    out
}

fn unsupported(tag: &str) -> PluginError {
    let supported: Vec<&str> = Lang::ALL.iter().map(|l| l.tag()).collect();
    PluginError::new(
        "ANALYSIS_LANGUAGE_UNSUPPORTED",
        format!("the speech analyzer has no language {tag:?}"),
    )
    .with("language", tag)
    .with("supported", supported)
}

/// The tag rule `Transcript::validate` applies (a lower-case primary subtag of 2–3 letters,
/// then subtags of 1–8 letters or digits), checked before any work.
fn bcp47(s: &str) -> bool {
    let mut parts = s.split('-');
    let primary = parts.next().unwrap_or("");
    (2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn boundary_failed(message: impl Into<String>) -> PluginError {
    PluginError::new(ANALYSIS_FAILED, message)
        .with("stage", "boundary")
        .with("reason", "corrector")
}

fn check_cancel(io: &dyn JobIo) -> Result<(), PluginError> {
    if io.cancelled() {
        Err(cancelled())
    } else {
        Ok(())
    }
}

/// The start model and its transcript name.
fn start_model(
    io: &mut dyn JobIo,
    c: StartCorrector,
) -> Result<(Model, &'static str), PluginError> {
    match c {
        StartCorrector::Identity => Model::new(Boundary::Start, 0.0, vec![vec![Node::leaf(0.0)]])
            .map(|m| (m, NONE))
            .map_err(|e| boundary_failed(format!("the identity model: {}", e.as_str()))),
        StartCorrector::File(path) => {
            let bytes = io
                .read("pkg", path, CORRECTOR_CAP)
                .map_err(|e| boundary_failed(format!("{path}: {}", e.message)))?;
            Model::parse_for(&bytes, Boundary::Start, path)
                .map(|m| (m, CORRECTOR_NAME))
                .map_err(|e| boundary_failed(e.message))
        }
    }
}

/// The params' `endRules` keys must be the six languages' tags exactly (`en`, `pt` …), so one
/// rule has one spelling and one recipe.
fn check_params(params: &Params) -> Result<(), PluginError> {
    if let Some(k) = params
        .end_rules
        .keys()
        .find(|k| !Lang::ALL.iter().any(|l| l.tag() == k.as_str()))
    {
        return Err(PluginError::new(
            "INVALID_REQUEST",
            format!("the speech params: endRules has no language {k:?}"),
        )
        .with("reason", "params"));
    }
    Ok(())
}

/// The end rule for `lang`: a corrector rule is refused (the end model is a Task 25 candidate
/// the analyzer does not use).
fn end_rule(params: &Params, lang: Lang) -> Result<EndRule, PluginError> {
    let rule = params
        .end_rules
        .get(lang.tag())
        .copied()
        .unwrap_or(EndRule::RawCtc);
    if rule.needs_corrector() {
        return Err(boundary_failed(format!(
            "end rule {rule} needs the end corrector, which this analyzer does not use"
        )));
    }
    Ok(rule)
}

/// Runs the analyzer on `job` (the module docs give the flow).
pub fn run(
    io: &mut dyn JobIo,
    engines: &mut dyn Engines,
    job: &AnalyzeRun,
    opts: Options,
) -> Result<AnalyzeResult, PluginError> {
    if job.analyzer != ANALYZER {
        return Err(fin_plugin_sdk::analyzer::unknown_analyzer(&job.analyzer));
    }
    let params: Params = match &job.params {
        serde_json::Value::Null => Params::default(),
        v => serde_json::from_value(v.clone()).map_err(|e| {
            PluginError::new("INVALID_REQUEST", format!("the speech params: {e}"))
                .with("reason", "params")
        })?,
    };
    check_params(&params)?;
    let requested = match &job.input.language {
        Some(tag) if !bcp47(tag) => {
            return Err(PluginError::new(
                "INVALID_REQUEST",
                format!("{tag:?} is not a BCP 47 language tag"),
            )
            .with("reason", "language"));
        }
        Some(tag) => Some((
            tag.clone(),
            Lang::from_tag(tag).ok_or_else(|| unsupported(tag))?,
        )),
        None => None,
    };
    if let Some((_, lang)) = &requested {
        end_rule(&params, *lang)?;
    }
    let duration_ms = job.input.duration_ms;
    pcm::check_budget(duration_ms, opts.page_ms)?;
    let (start, corrector) = start_model(io, opts.corrector)?;
    let ticker = Ticker::start(io.progress(), opts.tick);
    let fp = job.input.fingerprint.clone();

    // Pass 1: the VAD over the whole input.
    let (probs, total) = pass1(io, engines, &ticker, &fp, duration_ms, opts.page_ms)?;
    let regions = vad::regions(&probs, total, &vad::VadParams::default()).map_err(plugin_error)?;
    let chunks = vad::chunks(&regions, &probs, vad::MAX_CHUNK_MS).map_err(plugin_error)?;
    drop(probs);

    // The language.
    let (tag, lang) = match requested {
        Some(t) => t,
        None if regions.is_empty() => {
            // No speech: nothing to detect and nothing to transcribe.
            return finish(io, &ticker, empty("und", corrector), duration_ms);
        }
        None => {
            let speech = first_speech(io, &fp, &regions, total)?;
            check_cancel(io)?;
            let tag = engines.detect_language(&speech)?;
            let lang = Lang::from_tag(&tag).ok_or_else(|| unsupported(&tag))?;
            end_rule(&params, lang)?;
            (tag, lang)
        }
    };
    let rules = Rules {
        start: StartRule::Corrector,
        end: end_rule(&params, lang)?,
    };
    let models = TranscriptModels {
        asr: if lang == Lang::En { PARAKEET } else { WHISPER }.into(),
        aligner: WAV2VEC2.into(),
        corrector: corrector.into(),
    };

    // Pass 2: per chunk.
    let windows = ctc::windows(&chunks, total).map_err(plugin_error)?;
    let correctors = Correctors {
        start: &start,
        end: None,
    };
    let fe = wfeat::FrontEnd::new();
    let mut out = Vec::with_capacity(chunks.len());
    let n = chunks.len() as u64;
    for page in pcm::plan_pages(&windows, opts.page_ms) {
        check_cancel(io)?;
        let samples = pcm::fetch(io, &fp, page.from_ms, page.to_ms)?;
        let base = page.from_ms * PER_MS;
        for k in page.windows {
            check_cancel(io)?;
            let w = windows[k];
            let slice = |a: u64, b: u64| -> Result<&[f32], PluginError> {
                let (a, b) = ((a - base) as usize, (b - base) as usize);
                samples.get(a..b).ok_or_else(|| {
                    PluginError::new(
                        ANALYSIS_FAILED,
                        "media.pcm answered fewer samples than the input holds",
                    )
                    .with("stage", "pcm")
                    .with("reason", "short")
                })
            };
            let c = chunks[k];
            let chunk_end = (c.end_ms * PER_MS).min(total);
            ticker.set(Phase::Asr, k as u64, n);
            let words = engines.asr(lang, slice(c.start_ms * PER_MS, chunk_end)?, c.start_ms)?;
            check_cancel(io)?;
            ticker.set(Phase::Align, k as u64, n);
            let timing = align_chunk(
                engines,
                &fe,
                &w,
                slice(w.start_sample(), w.end_sample())?,
                lang,
                &words,
                rules,
                &correctors,
            )?;
            out.push(ChunkWords {
                chunk: c,
                words,
                timing,
            });
        }
    }
    check_cancel(io)?;
    ticker.set(Phase::Assemble, 0, 1);
    let meta = Meta {
        language: tag,
        models,
        duration_ms,
    };
    let mut t = assemble::transcript(&meta, &out).map_err(plugin_error)?;
    if out.iter().all(|c| c.words.is_empty()) {
        // No chunk had words: neither model placed any.
        t.models.aligner = NONE.into();
        if chunks.is_empty() {
            t.models.asr = NONE.into();
        }
    }
    finish(io, &ticker, t, duration_ms)
}

/// Pass 1: every page through the VAD; the probabilities and the input's samples (at most
/// `duration_ms`' worth).
fn pass1(
    io: &mut dyn JobIo,
    engines: &mut dyn Engines,
    ticker: &Ticker,
    fp: &str,
    duration_ms: u64,
    page_ms: u64,
) -> Result<(Vec<f32>, u64), PluginError> {
    let mut probs = Vec::new();
    let mut total = 0u64;
    let mut carry: Vec<f32> = Vec::new();
    let mut first = true;
    ticker.set(Phase::Vad, 0, duration_ms);
    let window = vad::WINDOW_SAMPLES as usize;
    for (from_ms, to_ms) in pcm::pass1_pages(duration_ms, page_ms) {
        check_cancel(io)?;
        let mut samples = match pcm::fetch(io, fp, from_ms, to_ms) {
            // A feed that ends on this page's start, within the tolerance of the stated end:
            // the host refuses a range past its end (`INVALID_REQUEST {reason: pastEnd}`).
            Err(e)
                if e.code == "INVALID_REQUEST"
                    && e.details.get("reason").and_then(|r| r.as_str()) == Some("pastEnd")
                    && to_ms == duration_ms
                    && from_ms + pcm::SHORT_END_MS >= duration_ms =>
            {
                Vec::new()
            }
            r => r?,
        };
        let short = (samples.len() as u64) < (to_ms - from_ms) * PER_MS;
        total += samples.len() as u64;
        // Only the input's end may come short of its stated duration, and by at most
        // `pcm::SHORT_END_MS` (rounding of the feed's length); else a page came up short.
        if short
            && (to_ms < duration_ms || total + pcm::SHORT_END_MS * PER_MS < duration_ms * PER_MS)
        {
            return Err(PluginError::new(
                ANALYSIS_FAILED,
                format!(
                    "media.pcm {from_ms}..{to_ms} ms gave {} samples of an input of {duration_ms} ms",
                    samples.len()
                ),
            )
            .with("stage", "pcm")
            .with("reason", "short"));
        }
        if !carry.is_empty() {
            carry.append(&mut samples);
            samples = std::mem::take(&mut carry);
        }
        let whole = samples.len() - samples.len() % window;
        for part in samples[..whole].chunks(VAD_SLICE) {
            check_cancel(io)?;
            probs.extend(engines.vad(part, first)?);
            first = false;
        }
        carry = samples[whole..].to_vec();
        ticker.set(Phase::Vad, to_ms, duration_ms);
        if short {
            break;
        }
    }
    if !carry.is_empty() {
        probs.extend(engines.vad(&carry, first)?);
    }
    if probs.len() as u64 != vad::windows_for_samples(total) {
        return Err(PluginError::new(
            ANALYSIS_FAILED,
            format!("{} VAD probabilities for {total} samples", probs.len()),
        )
        .with("stage", "vad")
        .with("reason", "session"));
    }
    Ok((probs, total))
}

/// The first [`pcm::DETECT_MS`] of speech: the regions' samples in order.
fn first_speech(
    io: &mut dyn JobIo,
    fp: &str,
    regions: &[vad::Region],
    total: u64,
) -> Result<Vec<f32>, PluginError> {
    let want = (pcm::DETECT_MS * PER_MS) as usize;
    let mut out = Vec::with_capacity(want);
    for r in regions {
        let left = (want - out.len()) as u64;
        let to_ms = r.end_ms.min(r.start_ms + left.div_ceil(PER_MS));
        let mut s = pcm::fetch(io, fp, r.start_ms, to_ms)?;
        s.truncate((total - r.start_ms * PER_MS).min(left) as usize);
        out.extend(s);
        if out.len() >= want {
            break;
        }
    }
    Ok(out)
}

/// One chunk's timing: its words normalised, aligned over the window, corrected.
#[allow(clippy::too_many_arguments)]
fn align_chunk(
    engines: &mut dyn Engines,
    fe: &wfeat::FrontEnd,
    window: &Window,
    samples: &[f32],
    lang: Lang,
    words: &[AsrWord],
    rules: Rules,
    correctors: &Correctors<'_>,
) -> Result<ChunkTiming, PluginError> {
    if words.is_empty() {
        return Ok(ChunkTiming::Aligned(Vec::new()));
    }
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let spoken = normalise::align_words(lang, &texts);
    let letters: Vec<&str> = spoken.iter().map(|w| w.text.as_str()).collect();
    let (logits, frames) = engines.align(samples)?;
    let lp = LogProbs::from_logits(&logits, frames).map_err(plugin_error)?;
    let ca = ctc::align_chunk(window, &lp, &letters).map_err(plugin_error)?;
    let rows = fe.log_mel_rows(samples);
    let mel = MelFrames::new(&rows, window.start_ms).map_err(plugin_error)?;
    let ctx = Context::new(&lp, &ca, &letters, mel).map_err(plugin_error)?;
    assemble::chunk_timing(&ctx, &ca, &spoken, words.len(), rules, correctors).map_err(plugin_error)
}

/// A transcript with no words.
fn empty(language: &str, corrector: &str) -> Transcript {
    Transcript {
        language: language.into(),
        models: TranscriptModels {
            asr: NONE.into(),
            aligner: NONE.into(),
            corrector: corrector.into(),
        },
        words: Vec::new(),
        segments: Vec::new(),
        silences: Vec::new(),
    }
}

/// Validates, writes `out/artifact.json` and answers its declaration.
fn finish(
    io: &mut dyn JobIo,
    ticker: &Ticker,
    t: Transcript,
    duration_ms: u64,
) -> Result<AnalyzeResult, PluginError> {
    t.validate(duration_ms).map_err(plugin_error)?;
    let bytes = serde_json::to_vec(&t).map_err(|e| {
        PluginError::new(
            ANALYSIS_FAILED,
            format!("the transcript does not encode: {e}"),
        )
        .with("stage", "assemble")
    })?;
    io.output(OUTPUT, &bytes)?;
    ticker.set(Phase::Assemble, 1, 1);
    Ok(AnalyzeResult {
        artifacts: vec![ArtifactOut {
            kind: ArtifactKind::Builtin(BuiltinArtifactKind::Transcript),
            file: OUTPUT.into(),
            bytes: bytes.len() as u64,
            content_blake3: blake3::hash(&bytes).to_hex().to_string(),
        }],
    })
}
