//! A0 case `12-assemble-fixture` (plan 8C Task 10): generated VAD probabilities through
//! `vad::regions` and `vad::chunks`, a generated TDT joint and whisper decoder through the
//! greedy loops, and three chunks (aligned through Tasks 8 and 9, Parakeet-timed, whisper-shared)
//! through `assemble::transcript`, whose JSON is hashed. Included by `tests/a0.rs`.

use fin_core::CoreError;
use fin_core::analysis::TranscriptModels;
use fin_speech::assemble::{self, ChunkTiming, ChunkWords, Meta};
use fin_speech::boundary::Boundary;
use fin_speech::boundary::features::{Context, MEL_BINS, MelFrames};
use fin_speech::boundary::gbt::{Model, Node};
use fin_speech::boundary::rules::{Correctors, EndRule, Rules, StartRule};
use fin_speech::ctc::{self, Chunk, LogProbs, VOCAB_LEN};
use fin_speech::normalise;
use fin_speech::tdt::{self, DURATIONS, JointOut, MAX_SYMBOLS, TdtConfig};
use fin_speech::vad::{self, MAX_CHUNK_MS, VadParams, WINDOW_SAMPLES};
use fin_speech::verbalise::Lang;
use fin_speech::whisper::{self, Vocab};

/// A fixed xorshift stream (no `rand`).
struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value in [0, 1) from the top 24 bits, exact in `f32`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn push_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// 75 s of alternating speech and pauses (0.1–12 s each) as Silero-like probabilities.
fn vad_part(rng: &mut Xorshift, out: &mut Vec<u8>) {
    let total = 75 * 16_000 + 123;
    let n = vad::windows_for_samples(total) as usize;
    let mut probs = Vec::with_capacity(n);
    let mut speech = false;
    while probs.len() < n {
        let len = 3 + (rng.next() % 375) as usize;
        for _ in 0..len.min(n - probs.len()) {
            let u = rng.unit();
            probs.push(if speech { 0.45 + 0.55 * u } else { 0.4 * u });
        }
        speech = !speech;
    }
    let regions = vad::regions(&probs, total, &VadParams::default()).expect("regions");
    let chunks = vad::chunks(&regions, &probs, MAX_CHUNK_MS).expect("chunks");
    let short = vad::chunks(&regions, &probs, 7_000).expect("short chunks");
    for r in &regions {
        push_u64(out, r.start_ms);
        push_u64(out, r.end_ms);
    }
    for c in chunks.iter().chain(&short) {
        push_u64(out, c.start_ms);
        push_u64(out, c.end_ms);
    }
    assert!(probs.len() as u64 * WINDOW_SAMPLES >= total);
}

const PIECES: [&str; 8] = ["▁the", "▁cat", "s", "▁sat", "▁on", "▁a", "▁mat", "."];

/// 40 encoder frames of a generated joint (the blank favoured), decoded and turned into words.
fn tdt_part(rng: &mut Xorshift, out: &mut Vec<u8>, offset_ms: u64) -> Vec<assemble::AsrWord> {
    let vocab = tdt::Vocab::new(&PIECES);
    let config = TdtConfig {
        blank: vocab.blank(),
        durations: &DURATIONS,
        max_symbols: MAX_SYMBOLS,
    };
    let mut joint = |frame: usize, last: u32, state: &u64| -> Result<JointOut<u64>, CoreError> {
        let mut token_logits: Vec<f32> = (0..=PIECES.len()).map(|_| rng.unit() * 4.0).collect();
        token_logits[PIECES.len()] += 1.2;
        let duration_logits = (0..DURATIONS.len()).map(|_| rng.unit() * 3.0).collect();
        Ok(JointOut {
            token_logits,
            duration_logits,
            state: state
                .wrapping_mul(31)
                .wrapping_add(u64::from(last) + frame as u64),
        })
    };
    let tokens = tdt::greedy(40, 7u64, &config, &mut joint).expect("tdt");
    for t in &tokens {
        out.extend_from_slice(&t.id.to_le_bytes());
        out.extend_from_slice(&t.frame.to_le_bytes());
        out.extend_from_slice(&t.duration.to_le_bytes());
        out.extend_from_slice(&t.prob.to_bits().to_le_bytes());
    }
    tdt::words(&tokens, &vocab, offset_ms).expect("tdt words")
}

/// A byte-level vocabulary (256 single bytes and a few merges) and its specials.
fn whisper_vocab() -> Vocab {
    let printable = |b: u8| matches!(b, 0x21..=0x7E | 0xA1..=0xAC | 0xAE..=0xFF);
    let ch = |b: u8| {
        if printable(b) {
            char::from(b)
        } else {
            char::from_u32(256 + (0..b).filter(|&x| !printable(x)).count() as u32).unwrap()
        }
    };
    let level = |s: &[u8]| s.iter().map(|&b| ch(b)).collect::<String>();
    let merged: [&[u8]; 6] = [b" the", b" cat", b" sat", " при".as_bytes(), b" mat", b"."];
    let normal: Vec<String> = (0..=255u8)
        .map(|b| level(&[b]))
        .chain(merged.iter().map(|m| level(m)))
        .collect();
    let specials = [
        "<|endoftext|>",
        "<|startoftranscript|>",
        "<|en|>",
        "<|de|>",
        "<|uk|>",
        "<|transcribe|>",
        "<|notimestamps|>",
        "<|0.00|>",
    ];
    Vocab::new(&normal, &specials).expect("vocab")
}

/// 24 generated decoder steps over the merges and letters, then the end; and detection.
fn whisper_part(rng: &mut Xorshift, out: &mut Vec<u8>) -> Vec<assemble::AsrWord> {
    let v = whisper_vocab();
    let prompt = v.prompt(Lang::En).expect("prompt");
    let mut decoder = |seq: &[u32]| -> Result<Vec<f32>, CoreError> {
        let mut l: Vec<f32> = (0..v.len()).map(|_| rng.unit() * 2.0).collect();
        for x in &mut l[256..262] {
            *x += 2.5;
        }
        if seq.len() >= prompt.len() + 24 {
            l[v.eot() as usize] = 99.0;
        }
        Ok(l)
    };
    let lang = whisper::detect_language(&v, &mut decoder).expect("detect");
    out.extend_from_slice(lang.as_bytes());
    let decoded = whisper::greedy(&v, &prompt, &mut decoder).expect("whisper");
    for t in &decoded.tokens {
        out.extend_from_slice(&t.id.to_le_bytes());
        out.extend_from_slice(&t.prob.to_bits().to_le_bytes());
    }
    out.push(decoded.stop as u8);
    whisper::words(&v, &decoded)
}

const DISPLAY: [&str; 8] = ["The", "boy", "paid", "$20", "and", "€", "5", "today."];

/// One aligned chunk over noisy-diagonal logits, with generated corrections.
fn aligned_part(rng: &mut Xorshift, c: Chunk, total_samples: u64) -> ChunkWords {
    let aligner = normalise::align_words(Lang::En, &DISPLAY);
    let texts: Vec<&str> = aligner.iter().map(|a| a.text.as_str()).collect();
    let win = ctc::windows(&[c], total_samples).expect("windows")[0];
    let n = win.frames() as usize;
    let letters: Vec<u8> = texts
        .iter()
        .filter_map(|t| ctc::tokens(t))
        .flatten()
        .collect();
    let mut logits = vec![0f32; n * VOCAB_LEN];
    for t in 0..n {
        let row = &mut logits[t * VOCAB_LEN..(t + 1) * VOCAB_LEN];
        for v in row.iter_mut() {
            *v = rng.unit() * 4.0 - 2.0;
        }
        row[usize::from(ctc::BLANK)] += 3.0;
        if t % 4 != 0 {
            let k = letters[t * letters.len() / n];
            row[usize::from(k)] += 2.5 + rng.unit() * 3.0;
        }
    }
    let lp = LogProbs::from_logits(&logits, n).expect("logits");
    let ca = ctc::align_chunk(&win, &lp, &texts).expect("align");
    let rows = (win.end_ms - win.start_ms) as usize / 10 + 1;
    let mel: Vec<f32> = (0..rows * MEL_BINS)
        .map(|_| rng.unit() * 6.0 - 8.0)
        .collect();
    let ctx = Context::new(
        &lp,
        &ca,
        &texts,
        MelFrames::new(&mel, win.start_ms).unwrap(),
    )
    .expect("context");
    let start = Model::new(
        Boundary::Start,
        -6.5,
        vec![vec![
            Node::split(0, 0.5, 1, 2),
            Node::leaf(-9.25),
            Node::leaf(14.0),
        ]],
    )
    .expect("start model");
    let models = Correctors {
        start: &start,
        end: None,
    };
    let rules = Rules {
        start: StartRule::Corrector,
        end: EndRule::RawPlus(10),
    };
    let timing =
        assemble::chunk_timing(&ctx, &ca, &aligner, DISPLAY.len(), rules, &models).expect("timing");
    ChunkWords {
        chunk: c,
        words: DISPLAY
            .iter()
            .map(|w| assemble::AsrWord {
                text: (*w).into(),
                conf: f64::from(rng.unit()),
                time: None,
            })
            .collect(),
        timing,
    }
}

/// `12-assemble-fixture`.
pub fn a0_assemble_fixture() -> Vec<u8> {
    let mut rng = Xorshift(0x1405_7b7e_f767_814f);
    let mut out = Vec::new();
    vad_part(&mut rng, &mut out);
    let total_samples = 20 * 16_000;
    let c1 = Chunk {
        start_ms: 400,
        end_ms: 4_600,
    };
    let c2 = Chunk {
        start_ms: 6_000,
        end_ms: 9_200,
    };
    let c3 = Chunk {
        start_ms: 11_000,
        end_ms: 19_000,
    };
    let aligned = aligned_part(&mut rng, c1, total_samples);
    let parakeet = ChunkWords {
        chunk: c2,
        words: tdt_part(&mut rng, &mut out, c2.start_ms),
        timing: ChunkTiming::AlignerFailed,
    };
    let shared = ChunkWords {
        chunk: c3,
        words: whisper_part(&mut rng, &mut out),
        timing: ChunkTiming::AlignerFailed,
    };
    let meta = Meta {
        language: "en".into(),
        models: TranscriptModels {
            asr: "nvidia/parakeet-tdt-0.6b-v2".into(),
            aligner: "facebook/wav2vec2-base-960h".into(),
            corrector: "finisher/boundary-start".into(),
        },
        duration_ms: vad::duration_ms(total_samples),
    };
    let t = assemble::transcript(&meta, &[aligned, parakeet, shared]).expect("assembles");
    assert!(
        t.words
            .iter()
            .any(|w| w.timing == fin_core::analysis::WordTiming::Aligned)
    );
    out.extend_from_slice(&serde_json::to_vec(&t).expect("serialises"));
    out
}
