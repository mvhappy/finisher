//! The speech analyzer's fake host side and synthetic models (plan 8C Task 12, design ruling
//! option C): a [`FakeIo`] that answers `media.pcm` from a generated signal and records every
//! call, and [`Synthetic`] engines whose posteriors are made from the samples.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_analyze::progress::{Progress, Sink};
use fin_analyze::speech::JobIo;
use fin_plugin_api::protocol::calls_analysis::{MediaPcm, MediaPcmReply};
use fin_plugin_api::protocol::{AnalyzeRun, PluginError};
use fin_speech::assemble::AsrWord;
use fin_speech::ctc;
use fin_speech::verbalise::Lang;
use serde_json::{Value, json};

pub const PER_MS: u64 = 16;
pub const MIN: u64 = 60_000;

/// A signal: silence with tone bursts at `[from_ms, to_ms)`.
#[derive(Clone)]
pub struct Signal {
    pub bursts: Vec<(u64, u64)>,
    pub samples: u64,
}

impl Signal {
    pub fn new(duration_ms: u64, bursts: &[(u64, u64)]) -> Signal {
        Signal {
            bursts: bursts.to_vec(),
            samples: duration_ms * PER_MS,
        }
    }

    pub fn sample(&self, i: u64) -> f32 {
        let ms = i / PER_MS;
        if self.bursts.iter().any(|&(a, b)| ms >= a && ms < b) {
            (0.5 * (i as f64 * 0.17).sin()) as f32
        } else {
            0.0
        }
    }
}

/// The job's host side.
pub struct FakeIo {
    pub signal: Signal,
    pub fingerprint: String,
    /// Every `media.pcm` range asked, in order.
    pub ranges: Vec<(u64, u64)>,
    files: BTreeMap<String, Vec<u8>>,
    pub pkg: BTreeMap<String, Vec<u8>>,
    pub outputs: BTreeMap<String, Vec<u8>>,
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<Vec<(Instant, Progress)>>>,
    /// Rewrites a reply (a host's bug).
    pub tamper: Option<fn(&mut MediaPcmReply)>,
    /// From this call on (1-based), copy only half the range (a host's bug).
    pub short_from: Option<usize>,
}

impl FakeIo {
    pub fn new(signal: Signal) -> FakeIo {
        FakeIo {
            signal,
            fingerprint: "fp-speech".into(),
            ranges: Vec::new(),
            files: BTreeMap::new(),
            pkg: BTreeMap::new(),
            outputs: BTreeMap::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(Vec::new())),
            tamper: None,
            short_from: None,
        }
    }

    pub fn reports(&self) -> Vec<(Instant, Progress)> {
        self.progress.lock().unwrap().clone()
    }
}

impl JobIo for FakeIo {
    fn pcm(&mut self, req: &MediaPcm) -> Result<MediaPcmReply, PluginError> {
        req.check()
            .map_err(|e| PluginError::new("INVALID_REQUEST", e))?;
        assert_eq!((req.rate, req.channels), (16_000, 1));
        assert_eq!(req.fingerprint.as_deref(), Some(self.fingerprint.as_str()));
        let r = req.range.expect("a range");
        assert!(r.to_ms - r.from_ms <= 30 * MIN, "a page over 30 minutes");
        self.ranges.push((r.from_ms, r.to_ms));
        // As the host answers (8C Task 16): a range must start inside the feed.
        if r.from_ms * PER_MS >= self.signal.samples {
            return Err(PluginError::new(
                "INVALID_REQUEST",
                "the range starts past the input's end",
            )
            .with("reason", "pastEnd"));
        }
        let start = (r.from_ms * PER_MS).min(self.signal.samples);
        let mut end = (r.to_ms * PER_MS).min(self.signal.samples);
        if self.short_from.is_some_and(|k| self.ranges.len() >= k) {
            end = start + (end - start) / 2;
        }
        let mut bytes = Vec::with_capacity(((end - start) * 4) as usize);
        for i in start..end {
            bytes.extend_from_slice(&self.signal.sample(i).to_le_bytes());
        }
        let file = format!("pcm-{}.f32", self.ranges.len());
        self.files.insert(file.clone(), bytes);
        let mut reply = MediaPcmReply {
            file,
            rate: 16_000,
            channels: 1,
            frames: end - start,
            start_sample: start,
        };
        if let Some(t) = self.tamper {
            t(&mut reply);
        }
        Ok(reply)
    }

    fn read(&mut self, handle: &str, path: &str, cap: u64) -> Result<Vec<u8>, PluginError> {
        let got = match handle {
            "in" => self.files.remove(path),
            "pkg" => self.pkg.get(path).cloned(),
            _ => None,
        };
        let bytes = got.ok_or_else(|| {
            PluginError::new(
                "PLUGIN_COMMAND_FAILED",
                format!("{handle}:{path} is missing"),
            )
            .with("reason", "io")
        })?;
        assert!(bytes.len() as u64 <= cap, "{path}: over the cap");
        Ok(bytes)
    }

    fn output(&mut self, name: &str, bytes: &[u8]) -> Result<(), PluginError> {
        assert!(self.outputs.insert(name.into(), bytes.to_vec()).is_none());
        Ok(())
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn progress(&self) -> Sink {
        let log = Arc::clone(&self.progress);
        Arc::new(move |p| log.lock().unwrap().push((Instant::now(), p)))
    }
}

/// One `asr` call as the engines saw it.
#[derive(Debug, Clone, PartialEq)]
pub struct AsrCall {
    pub lang: Lang,
    pub samples: usize,
    pub offset_ms: u64,
}

/// Synthetic models: a window is speech when its mean magnitude is over 0.05; a chunk's words
/// are one per started second (`one`, `two` …, the last with a full stop); the CTC posteriors
/// favour the blank and leave every letter equally likely, so the aligner places the words.
#[derive(Default)]
pub struct Synthetic {
    pub vad_calls: Vec<(usize, bool)>,
    pub probs: Vec<f32>,
    pub detect: Vec<usize>,
    pub detected: Option<String>,
    pub asr_calls: Vec<AsrCall>,
    pub align_calls: usize,
    /// Each `asr` call sleeps this long.
    pub asr_delay: Duration,
    /// Cancel the job at the start of this `asr` call (1-based).
    pub cancel_at: Option<(usize, Arc<AtomicBool>)>,
}

const NUMBERS: [&str; 10] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

impl fin_analyze::speech::Engines for Synthetic {
    fn vad(&mut self, samples: &[f32], first: bool) -> Result<Vec<f32>, PluginError> {
        self.vad_calls.push((samples.len(), first));
        let out: Vec<f32> = samples
            .chunks(512)
            .map(|w| {
                let m = w.iter().map(|x| x.abs()).sum::<f32>() / 512.0;
                if m > 0.05 { 0.95 } else { 0.02 }
            })
            .collect();
        self.probs.extend(&out);
        Ok(out)
    }

    fn detect_language(&mut self, speech: &[f32]) -> Result<String, PluginError> {
        self.detect.push(speech.len());
        assert!(
            speech.iter().filter(|x| **x != 0.0).count() * 10 > speech.len() * 9,
            "the detection heard silence"
        );
        Ok(self.detected.clone().unwrap_or_else(|| "en".into()))
    }

    fn asr(
        &mut self,
        lang: Lang,
        samples: &[f32],
        offset_ms: u64,
    ) -> Result<Vec<AsrWord>, PluginError> {
        self.asr_calls.push(AsrCall {
            lang,
            samples: samples.len(),
            offset_ms,
        });
        if let Some((k, flag)) = &self.cancel_at
            && self.asr_calls.len() == *k
        {
            flag.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(self.asr_delay);
        let n = (samples.len() / 16_000).clamp(1, NUMBERS.len());
        Ok((0..n)
            .map(|i| AsrWord {
                text: if i + 1 == n {
                    format!("{}.", NUMBERS[i])
                } else {
                    NUMBERS[i].into()
                },
                conf: 0.9,
                time: None,
            })
            .collect())
    }

    fn align(&mut self, samples: &[f32]) -> Result<(Vec<f32>, usize), PluginError> {
        self.align_calls += 1;
        let frames = ctc::frames_for_samples(samples.len() as u64) as usize;
        let mut logits = vec![0.0f32; frames * ctc::VOCAB_LEN];
        for t in 0..frames {
            let row = &mut logits[t * ctc::VOCAB_LEN..(t + 1) * ctc::VOCAB_LEN];
            row[usize::from(ctc::BLANK)] = 1.0;
            // The non-letter tokens (padding, start, end, unknown) are never likely.
            for v in &mut row[1..usize::from(ctc::WORD_SEP)] {
                *v = -20.0;
            }
        }
        Ok((logits, frames))
    }
}

/// A `plugin.analyze` v1 run of the speech analyzer over `duration_ms` of input.
pub fn job(duration_ms: u64, language: Option<&str>, params: Value) -> AnalyzeRun {
    let sha = "4610c229a70a8fcb538134ac71982d549674b8d49ae00352d0ac8575ffa09a25";
    let mut input = json!({ "fingerprint": "fp-speech", "durationMs": duration_ms });
    if let Some(l) = language {
        input["language"] = json!(l);
    }
    serde_json::from_value(json!({
        "analyzer": "speech",
        "artifact": "ar:transcript:0123456789abcdef",
        "recipe": {
            "spec": { "analyzer": "speech", "analyzerVersion": format!("{}+s{}", fin_analyze::speech::ANALYZER_VERSION, fin_speech::SPEECH_VERSION), "models": [sha], "params": params },
            "input": {
                "fingerprint": "fp-speech",
                "stream": 0,
                "feed": { "recipe": "pcm16m", "recipeVersion": 1, "renderVersion": 3, "audioVersion": 2, "decoderClass": "fin-codecs" }
            },
            "runtime": { "ort": "1.31.0", "provider": "cpu" }
        },
        "input": input,
        "params": params,
        "models": [{ "id": "silero-vad", "sha256": sha, "files": ["silero_vad.onnx"] }]
    }))
    .unwrap()
}
