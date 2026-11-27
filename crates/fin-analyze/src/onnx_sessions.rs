//! The four models' ONNX sessions (plan 8C Decision 7, Task 11): typed calls over the graphs
//! the model lock pins, shaped for `fin-speech`'s stages. Every session comes from
//! [`Onnx::session_with`] (Decision A1's settings; external data from the model's own files).
//!
//! - [`Vad`]: Silero VAD (`silero_vad.onnx`), one speech probability per 512-sample window at
//!   16 kHz (`fin_speech::vad`), the last window zero-padded, its 64-sample context and
//!   recurrent state carried from window to window as the upstream package does.
//! - [`Parakeet`]: Parakeet-TDT 0.6B v2 (`encoder.onnx` + `encoder.onnx.data`,
//!   `decoder_joint.onnx`): the encoder over `fin_speech::features::parakeet` log-mels, then one
//!   joint query per `fin_speech::tdt::greedy` callback.
//! - [`Whisper`]: whisper large-v3-turbo (`encoder.onnx` + `.data`, `decoder.onnx`): the encoder
//!   over one 30 s log-mel window, then a decoder with its self-attention cache, answering
//!   `fin_speech::whisper`'s decoder callback (the whole sequence in, the last position's logits
//!   out).
//! - [`Aligner`]: wav2vec2-base-960h (`model.onnx`): CTC logits for a window of samples,
//!   normalised to zero mean and unit variance first (its `preprocessor_config.json`:
//!   `do_normalize`), `fin_speech::ctc::frames_for_samples` frames (50 a second).
//!
//! A refusal from the runtime is `ANALYSIS_FAILED {stage, reason: session, model}` with the
//! stage the model serves (`vad`, `asr`, `align`).

use std::collections::BTreeMap;

use fin_plugin_api::protocol::handles::HandleInfo;
use fin_plugin_api::protocol::{ModelPath, PluginError};
use fin_plugin_sdk::onnx::ort::session::{Session, SessionInputValue, SessionOutputs};
use fin_plugin_sdk::onnx::ort::value::PrimitiveTensorElementType;
use fin_plugin_sdk::onnx::ort::value::Tensor;
use fin_plugin_sdk::onnx::{ANALYSIS_FAILED, Onnx};
use fin_plugin_sdk::roots::Roots;
use fin_speech::features::LogMel;
use fin_speech::tdt::JointOut;

/// Where sessions come from: the loaded runtime and the job's roots and handles.
#[derive(Clone, Copy)]
pub struct Models<'a> {
    pub onnx: &'a Onnx,
    pub roots: &'a Roots,
    pub handles: &'a BTreeMap<String, HandleInfo>,
}

impl Models<'_> {
    fn session(&self, model: &ModelPath, file: &str) -> Result<Session, PluginError> {
        self.onnx
            .session_with(self.roots, self.handles, model, file)
    }
}

/// `ANALYSIS_FAILED {stage, reason: session, model}` from a runtime error.
fn run_failed(stage: &str, model: &ModelPath, e: impl std::fmt::Display) -> PluginError {
    PluginError::new(ANALYSIS_FAILED, format!("{}: {e}", model.id))
        .with("stage", stage)
        .with("reason", "session")
        .with("model", model.id.as_str())
}

/// Runs `s` on named inputs and hands the outputs to `f`.
fn run<R>(
    s: &mut Session,
    inputs: Vec<(&'static str, SessionInputValue<'_>)>,
    f: impl FnOnce(&SessionOutputs<'_>) -> Result<R, String>,
) -> Result<R, String> {
    let inputs: Vec<_> = inputs
        .into_iter()
        .map(|(k, v)| (std::borrow::Cow::Borrowed(k), v))
        .collect();
    let out = s.run(inputs).map_err(|e| e.to_string())?;
    f(&out)
}

/// Output `name` as `(shape, values)`.
fn get<T: PrimitiveTensorElementType + Copy>(
    out: &SessionOutputs<'_>,
    name: &str,
) -> Result<(Vec<i64>, Vec<T>), String> {
    let v = out
        .get(name)
        .ok_or_else(|| format!("the graph has no output {name}"))?;
    let (shape, data) = v.try_extract_tensor::<T>().map_err(|e| e.to_string())?;
    Ok((shape.to_vec(), data.to_vec()))
}

fn tensor<T>(shape: Vec<i64>, data: Vec<T>) -> Result<SessionInputValue<'static>, String>
where
    T: PrimitiveTensorElementType + std::fmt::Debug + Clone + 'static,
{
    Tensor::from_array((shape, data))
        .map(|t| t.into_dyn().into())
        .map_err(|e| e.to_string())
}

// --- Silero VAD ---

/// Silero's window and context at 16 kHz.
const VAD_WINDOW: usize = fin_speech::vad::WINDOW_SAMPLES as usize;
const VAD_CONTEXT: usize = 64;
const VAD_STATE: usize = 2 * 128;

pub struct Vad {
    model: ModelPath,
    session: Session,
    /// The recurrent state and the last 64 samples, carried between windows and calls.
    state: Vec<f32>,
    context: Vec<f32>,
}

impl Vad {
    pub const FILE: &'static str = "silero_vad.onnx";

    pub fn open(m: &Models<'_>, model: &ModelPath) -> Result<Vad, PluginError> {
        Ok(Vad {
            session: m.session(model, Vad::FILE)?,
            model: model.clone(),
            state: vec![0f32; VAD_STATE],
            context: vec![0f32; VAD_CONTEXT],
        })
    }

    /// One probability per window of `samples` (16 kHz mono), from a fresh state.
    pub fn probs(&mut self, samples: &[f32]) -> Result<Vec<f32>, PluginError> {
        self.stream(samples, true)
    }

    /// [`Vad::probs`] of one piece of a longer input: the state and context carry over from
    /// the previous call unless `first`. Every piece but the last must hold whole windows (the
    /// last window of a call is zero-padded).
    pub fn stream(&mut self, samples: &[f32], first: bool) -> Result<Vec<f32>, PluginError> {
        let fail = |e: String| run_failed("vad", &self.model, e);
        if first {
            self.state = vec![0f32; VAD_STATE];
            self.context = vec![0f32; VAD_CONTEXT];
        }
        let mut out = Vec::with_capacity(samples.len().div_ceil(VAD_WINDOW));
        for w in samples.chunks(VAD_WINDOW) {
            let mut input = Vec::with_capacity(VAD_CONTEXT + VAD_WINDOW);
            input.extend_from_slice(&self.context);
            input.extend_from_slice(w);
            input.resize(VAD_CONTEXT + VAD_WINDOW, 0.0);
            self.context.copy_from_slice(&input[VAD_WINDOW..]);
            let inputs = vec![
                (
                    "input",
                    tensor(vec![1, input.len() as i64], input).map_err(fail)?,
                ),
                (
                    "state",
                    tensor(vec![2, 1, 128], self.state.clone()).map_err(fail)?,
                ),
                ("sr", tensor(vec![], vec![16_000i64]).map_err(fail)?),
            ];
            let (p, s) = run(&mut self.session, inputs, |o| {
                Ok((get::<f32>(o, "output")?.1, get::<f32>(o, "stateN")?.1))
            })
            .map_err(fail)?;
            if p.len() != 1 || s.len() != VAD_STATE {
                return Err(fail(format!(
                    "{} probabilities, a state of {}",
                    p.len(),
                    s.len()
                )));
            }
            out.push(p[0]);
            self.state = s;
        }
        Ok(out)
    }
}

// --- Parakeet-TDT ---

/// The prediction network's state between joint queries (two LSTM layers' `h` and `c`).
#[derive(Debug, Clone, PartialEq)]
pub struct TdtState {
    pub h: Vec<f32>,
    pub c: Vec<f32>,
}

const PRED_STATE: usize = 2 * 640;

/// The encoder's output: `dim` values per frame, frame-major.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub dim: usize,
    pub frames: usize,
    pub data: Vec<f32>,
}

impl Encoded {
    pub fn frame(&self, t: usize) -> &[f32] {
        &self.data[t * self.dim..(t + 1) * self.dim]
    }
}

pub struct Parakeet {
    model: ModelPath,
    encoder: Session,
    joint: Session,
}

impl Parakeet {
    pub const ENCODER: &'static str = "encoder.onnx";
    pub const JOINT: &'static str = "decoder_joint.onnx";
    /// The encoder's feature width.
    pub const DIM: usize = 1024;

    pub fn open(m: &Models<'_>, model: &ModelPath) -> Result<Parakeet, PluginError> {
        Ok(Parakeet {
            encoder: m.session(model, Parakeet::ENCODER)?,
            joint: m.session(model, Parakeet::JOINT)?,
            model: model.clone(),
        })
    }

    /// The encoder over `mel` (`fin_speech::features::parakeet`, 128 mels), frame-major.
    pub fn encode(&mut self, mel: &LogMel) -> Result<Encoded, PluginError> {
        let fail = |e: String| run_failed("asr", &self.model, e);
        let shape = vec![1, mel.n_mels as i64, mel.n_frames as i64];
        let inputs = vec![
            (
                "audio_signal",
                tensor(shape, mel.data.clone()).map_err(fail)?,
            ),
            (
                "length",
                tensor(vec![1], vec![mel.n_frames as i64]).map_err(fail)?,
            ),
        ];
        let ((shape, data), lens) = run(&mut self.encoder, inputs, |o| {
            Ok((
                get::<f32>(o, "outputs")?,
                get::<i64>(o, "encoded_lengths")?.1,
            ))
        })
        .map_err(fail)?;
        if shape.len() != 3 || shape[0] != 1 || shape[1] != Parakeet::DIM as i64 {
            return Err(fail(format!("encoder output shape {shape:?}")));
        }
        let all = shape[2] as usize;
        let frames = (lens.first().copied().unwrap_or(0).max(0) as usize).min(all);
        // [1, dim, T] → frame-major.
        let mut out = Vec::with_capacity(frames * Parakeet::DIM);
        for t in 0..frames {
            out.extend((0..Parakeet::DIM).map(|d| data[d * all + t]));
        }
        Ok(Encoded {
            dim: Parakeet::DIM,
            frames,
            data: out,
        })
    }

    /// The initial prediction-network state.
    pub fn initial_state() -> TdtState {
        TdtState {
            h: vec![0.0; PRED_STATE],
            c: vec![0.0; PRED_STATE],
        }
    }

    /// One joint query: frame `frame` of `enc`, the last emitted token, the state before it;
    /// the logits split as `fin_speech::tdt::greedy` wants them (`blank + 1` tokens, then
    /// `durations` duration logits).
    pub fn joint(
        &mut self,
        enc: &Encoded,
        frame: usize,
        last: u32,
        state: &TdtState,
        blank: u32,
        durations: usize,
    ) -> Result<JointOut<TdtState>, PluginError> {
        let fail = |e: String| run_failed("asr", &self.model, e);
        let inputs = vec![
            (
                "encoder_outputs",
                tensor(vec![1, enc.dim as i64, 1], enc.frame(frame).to_vec()).map_err(fail)?,
            ),
            (
                "targets",
                tensor(vec![1, 1], vec![last as i32]).map_err(fail)?,
            ),
            ("target_length", tensor(vec![1], vec![1i32]).map_err(fail)?),
            (
                "input_states_1",
                tensor(vec![2, 1, 640], state.h.clone()).map_err(fail)?,
            ),
            (
                "input_states_2",
                tensor(vec![2, 1, 640], state.c.clone()).map_err(fail)?,
            ),
        ];
        let (logits, h, c) = run(&mut self.joint, inputs, |o| {
            Ok((
                get::<f32>(o, "outputs")?.1,
                get::<f32>(o, "output_states_1")?.1,
                get::<f32>(o, "output_states_2")?.1,
            ))
        })
        .map_err(fail)?;
        let tokens = blank as usize + 1;
        if logits.len() != tokens + durations || h.len() != PRED_STATE || c.len() != PRED_STATE {
            return Err(fail(format!(
                "{} joint logits for {tokens} tokens and {durations} durations",
                logits.len()
            )));
        }
        Ok(JointOut {
            token_logits: logits[..tokens].to_vec(),
            duration_logits: logits[tokens..].to_vec(),
            state: TdtState { h, c },
        })
    }
}

// --- whisper large-v3-turbo ---

/// The decoder's layers and width (`self_k` is `[LAYERS, 1, past, WIDTH]`).
const WHISPER_LAYERS: usize = 4;
const WHISPER_WIDTH: usize = 1280;

pub struct Whisper {
    model: ModelPath,
    encoder: Session,
    decoder: Session,
    cross: Option<(Vec<f32>, Vec<f32>, Vec<i64>)>,
    /// The tokens the self-attention cache holds, and the cache.
    cached: Vec<u32>,
    self_kv: (Vec<f32>, Vec<f32>),
}

impl Whisper {
    pub const ENCODER: &'static str = "encoder.onnx";
    pub const DECODER: &'static str = "decoder.onnx";

    pub fn open(m: &Models<'_>, model: &ModelPath) -> Result<Whisper, PluginError> {
        Ok(Whisper {
            encoder: m.session(model, Whisper::ENCODER)?,
            decoder: m.session(model, Whisper::DECODER)?,
            model: model.clone(),
            cross: None,
            cached: Vec::new(),
            self_kv: (Vec::new(), Vec::new()),
        })
    }

    /// Encodes one 30 s window (`fin_speech::features::whisper`'s `log_mel_chunk`: 128 mels,
    /// 3,000 frames) and resets the decoder's cache.
    pub fn encode(&mut self, mel: &LogMel) -> Result<(), PluginError> {
        let fail = |e: String| run_failed("asr", &self.model, e);
        let shape = vec![1, mel.n_mels as i64, mel.n_frames as i64];
        let inputs = vec![(
            "input_features",
            tensor(shape, mel.data.clone()).map_err(fail)?,
        )];
        let (k, v) = run(&mut self.encoder, inputs, |o| {
            Ok((get::<f32>(o, "cross_k")?, get::<f32>(o, "cross_v")?.1))
        })
        .map_err(fail)?;
        self.cross = Some((k.1, v, k.0));
        self.cached.clear();
        self.self_kv = (Vec::new(), Vec::new());
        Ok(())
    }

    /// The logits after `seq` (the prompt and the tokens so far): `fin_speech::whisper`'s
    /// decoder callback. A sequence extending the cached one feeds only the new tokens.
    pub fn logits(&mut self, seq: &[u32]) -> Result<Vec<f32>, PluginError> {
        let fail = |e: String| run_failed("asr", &self.model, e);
        if seq.is_empty() {
            return Err(fail("the decoder needs at least one token".into()));
        }
        let Some((ck, cv, cshape)) = &self.cross else {
            return Err(fail("the decoder ran before the encoder".into()));
        };
        if !seq.starts_with(&self.cached) || seq.len() == self.cached.len() {
            self.cached.clear();
            self.self_kv = (Vec::new(), Vec::new());
        }
        let new: Vec<i64> = seq[self.cached.len()..]
            .iter()
            .map(|&t| i64::from(t))
            .collect();
        let past = self.cached.len() as i64;
        let kv = vec![WHISPER_LAYERS as i64, 1, past, WHISPER_WIDTH as i64];
        let n = new.len() as i64;
        let inputs = vec![
            ("tokens", tensor(vec![1, n], new).map_err(fail)?),
            (
                "self_k",
                tensor(kv.clone(), self.self_kv.0.clone()).map_err(fail)?,
            ),
            ("self_v", tensor(kv, self.self_kv.1.clone()).map_err(fail)?),
            ("cross_k", tensor(cshape.clone(), ck.clone()).map_err(fail)?),
            ("cross_v", tensor(cshape.clone(), cv.clone()).map_err(fail)?),
        ];
        let ((lshape, logits), k, v) = run(&mut self.decoder, inputs, |o| {
            Ok((
                get::<f32>(o, "logits")?,
                get::<f32>(o, "new_self_k")?.1,
                get::<f32>(o, "new_self_v")?.1,
            ))
        })
        .map_err(fail)?;
        if lshape.len() != 3 || lshape[1] != n || lshape[2] <= 0 {
            return Err(fail(format!("decoder logits shape {lshape:?}")));
        }
        let width = lshape[2] as usize;
        self.cached = seq.to_vec();
        self.self_kv = (k, v);
        Ok(logits[logits.len() - width..].to_vec())
    }
}

// --- wav2vec2 CTC ---

pub struct Aligner {
    model: ModelPath,
    session: Session,
}

impl Aligner {
    pub const FILE: &'static str = "model.onnx";

    pub fn open(m: &Models<'_>, model: &ModelPath) -> Result<Aligner, PluginError> {
        Ok(Aligner {
            session: m.session(model, Aligner::FILE)?,
            model: model.clone(),
        })
    }

    /// The raw CTC logits for `samples` (16 kHz), `[frames][32]` row-major, and the frame
    /// count. The input is normalised in `f64` in sample order: mean, then variance, then
    /// `(x − mean) / sqrt(var + 1e-7)`.
    pub fn logits(&mut self, samples: &[f32]) -> Result<(Vec<f32>, usize), PluginError> {
        let fail = |e: String| run_failed("align", &self.model, e);
        let input = normalise(samples);
        let inputs = vec![(
            "input_values",
            tensor(vec![1, input.len() as i64], input).map_err(fail)?,
        )];
        let (shape, data) =
            run(&mut self.session, inputs, |o| get::<f32>(o, "logits")).map_err(fail)?;
        if shape.len() != 3 || shape[2] as usize != fin_speech::ctc::VOCAB_LEN {
            return Err(fail(format!("aligner logits shape {shape:?}")));
        }
        Ok((data, shape[1] as usize))
    }
}

/// wav2vec2's feature normalisation (`Wav2Vec2FeatureExtractor.zero_mean_unit_var_norm`).
pub fn normalise(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let n = samples.len() as f64;
    let mean = samples.iter().map(|&x| f64::from(x)).sum::<f64>() / n;
    let var = samples
        .iter()
        .map(|&x| {
            let d = f64::from(x) - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    let scale = 1.0 / (var + 1e-7).sqrt();
    samples
        .iter()
        .map(|&x| ((f64::from(x) - mean) * scale) as f32)
        .collect()
}
