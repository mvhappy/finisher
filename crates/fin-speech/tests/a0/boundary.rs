//! A0 cases `09-boundary-features` and `09-gbt-predict` (plan 8C Task 9): the boundary
//! features over generated CTC logits and log-mel rows, a generated boundary model's file
//! bytes, its predictions and every pre-registered end rule applied. Included by `tests/a0.rs`.

use fin_speech::boundary::Boundary;
use fin_speech::boundary::features::{self, Context, FEATURE_COUNT, Features, MEL_BINS, MelFrames};
use fin_speech::boundary::gbt::{Model, Node};
use fin_speech::boundary::rules::{
    self, Correctors, EndRule, Limits, Rules, StartRule, WordFeatures,
};
use fin_speech::ctc::{self, Chunk, LogProbs, VOCAB_LEN, WordTime};

/// A fixed xorshift stream (no `rand`: the bits must not depend on a crate's version).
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

const WORDS: [&[&str]; 2] = [
    &[
        "A",
        "LARGE",
        "SIZE",
        "IN",
        "STOCKINGS",
        "IS",
        "HARD",
        "TO",
        "SELL",
    ],
    &[
        "THE", "BOY", "WAS", "THERE", "WHEN", "THE", "SUN", "ROSE", "7",
    ],
];

/// One chunk's inputs: its alignment, log-probabilities and mel rows.
struct Fixture {
    chunk: ctc::ChunkAlignment,
    lp: LogProbs,
    mel: Vec<f32>,
    words: &'static [&'static str],
}

/// Two chunks of noisy-diagonal logits (as `08-ctc-synthetic`) and mel rows that swell with
/// each letter frame's band, plus noise.
fn fixtures() -> Vec<Fixture> {
    let chunks = [
        Chunk {
            start_ms: 300,
            end_ms: 3_300,
        },
        Chunk {
            start_ms: 3_800,
            end_ms: 7_400,
        },
    ];
    let windows = ctc::windows(&chunks, 128_000).expect("windows");
    let mut rng = Xorshift(0x2545_f491_4f6c_dd1d);
    let mut out = Vec::new();
    for (w, words) in windows.iter().zip(WORDS) {
        let n = w.frames() as usize;
        let letters: Vec<u8> = words
            .iter()
            .filter_map(|x| ctc::tokens(x))
            .flatten()
            .collect();
        let mut logits = vec![0f32; n * VOCAB_LEN];
        let mut voiced = vec![false; n];
        for t in 0..n {
            let row = &mut logits[t * VOCAB_LEN..(t + 1) * VOCAB_LEN];
            for v in row.iter_mut() {
                *v = rng.unit() * 4.0 - 2.0;
            }
            row[usize::from(ctc::BLANK)] += 3.0;
            if t % 5 != 0 {
                let k = letters[t * letters.len() / n];
                row[usize::from(k)] += 2.0 + rng.unit() * 3.0;
                voiced[t] = true;
            }
        }
        let lp = LogProbs::from_logits(&logits, n).expect("logits");
        let chunk = ctc::align_chunk(w, &lp, words).expect("align");
        let rows = (w.end_ms - w.start_ms) as usize / 10 + 1;
        let mut mel = vec![0f32; rows * MEL_BINS];
        for r in 0..rows {
            let loud = voiced[(r / 2).min(n - 1)];
            for b in 0..MEL_BINS {
                let shape = libm::sin(b as f64 * 0.11 + r as f64 * 0.07) as f32;
                let base = if loud { -3.0 } else { -7.5 };
                mel[r * MEL_BINS + b] = base + shape + rng.unit() - 0.5;
            }
        }
        out.push(Fixture {
            chunk,
            lp,
            mel,
            words,
        });
    }
    out
}

/// Every aligned word's start and end features, chunk by chunk.
fn all_features() -> Vec<(WordTime, Limits, Features, Features)> {
    let mut out = Vec::new();
    for f in fixtures() {
        let mel = MelFrames::new(&f.mel, f.chunk.window.start_ms).expect("mel");
        let ctx = Context::new(&f.lp, &f.chunk, f.words, mel).expect("context");
        for (i, time) in f.chunk.times.iter().enumerate() {
            let s = features::extract(&ctx, i, Boundary::Start).expect("start");
            let e = features::extract(&ctx, i, Boundary::End).expect("end");
            let limits = Limits::for_word(&f.chunk, i);
            match (time, s, e, limits) {
                (Some(t), Some(s), Some(e), Some(l)) => out.push((*t, l, s, e)),
                (None, None, None, None) => {}
                other => panic!("time and features disagree: {other:?}"),
            }
        }
    }
    out
}

/// `09-boundary-features`: the feature vectors' `f32` bits.
pub fn a0_boundary_features() -> Vec<u8> {
    let mut out = Vec::new();
    for (time, _, s, e) in all_features() {
        out.extend_from_slice(&time.start_ms.to_le_bytes());
        out.extend_from_slice(&time.end_ms.to_le_bytes());
        for v in s.0.iter().chain(e.0.iter()) {
            out.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
    out
}

/// A generated model: 48 depth-3 trees whose splits take thresholds from the features
/// themselves (so both branches are taken) and leaves in [−8, 8) ms.
fn model(target: Boundary, rng: &mut Xorshift, samples: &[Features]) -> Model {
    let trees = (0..48)
        .map(|_| {
            let mut nodes = Vec::with_capacity(15);
            for i in 0..7u32 {
                let f = (rng.next() % FEATURE_COUNT as u64) as u16;
                let sample = &samples[(rng.next() % samples.len() as u64) as usize];
                nodes.push(Node::split(
                    f,
                    sample.0[usize::from(f)],
                    2 * i + 1,
                    2 * i + 2,
                ));
            }
            for _ in 0..8 {
                nodes.push(Node::leaf(rng.unit() * 16.0 - 8.0));
            }
            nodes
        })
        .collect();
    Model::new(target, rng.unit() * 4.0 - 2.0, trees).expect("model")
}

/// `09-gbt-predict`: the two models' file bytes, every word's two predictions (`f64` bits)
/// and its time under every pre-registered end rule.
pub fn a0_gbt_predict() -> Vec<u8> {
    let words = all_features();
    let starts: Vec<Features> = words.iter().map(|w| w.2).collect();
    let ends: Vec<Features> = words.iter().map(|w| w.3).collect();
    let mut rng = Xorshift(0x5851_f42d_4c95_7f2d);
    let start = model(Boundary::Start, &mut rng, &starts);
    let end = model(Boundary::End, &mut rng, &ends);
    let mut out = Vec::new();
    for m in [&start, &end] {
        let bytes = m.to_bytes();
        assert_eq!(&Model::parse(&bytes).expect("parses"), m);
        out.extend_from_slice(&bytes);
    }
    let models = Correctors {
        start: &start,
        end: Some(&end),
    };
    for (time, limits, s, e) in &words {
        out.extend_from_slice(&start.predict(s).to_bits().to_le_bytes());
        out.extend_from_slice(&end.predict(e).to_bits().to_le_bytes());
        for rule in EndRule::candidates() {
            let rules = Rules {
                start: StartRule::Corrector,
                end: rule,
            };
            let t = rules::apply(
                *time,
                rules,
                &models,
                &WordFeatures { start: s, end: e },
                *limits,
            )
            .expect("applies");
            out.extend_from_slice(&t.start_ms.to_le_bytes());
            out.extend_from_slice(&t.end_ms.to_le_bytes());
        }
    }
    out
}
