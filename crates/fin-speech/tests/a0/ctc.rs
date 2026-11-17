//! A0 case `08-ctc-synthetic` (plan 8C Task 8): log-softmax and the CTC Viterbi over generated
//! logits, through the chunk windows. Included by `tests/a0.rs`.

use fin_speech::ctc::{self, Chunk, LogProbs, VOCAB_LEN, WordAlignment};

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
        "THE", "BIRCH", "CANOE", "SLID", "ON", "THE", "SMOOTH", "PLANKS",
    ],
    &[
        "GLUE",
        "THE",
        "SHEET",
        "TO",
        "THE",
        "DARK",
        "BLUE",
        "BACKGROUND",
        "42",
    ],
];

/// Logits that loosely follow each chunk's words (a noisy diagonal) so the path is non-trivial,
/// then the bytes of everything the stage outputs: the log-probabilities, the path, the frame
/// spans, the millisecond times and the score.
pub fn a0_ctc_synthetic() -> Vec<u8> {
    let chunks = [
        Chunk {
            start_ms: 400,
            end_ms: 3_400,
        },
        Chunk {
            start_ms: 3_900,
            end_ms: 7_600,
        },
    ];
    let windows = ctc::windows(&chunks, 8_000 * 16).expect("windows");
    let mut rng = Xorshift(0x9e37_79b9_7f4a_7c15);
    let mut out = Vec::new();
    for (w, words) in windows.iter().zip(WORDS) {
        let n = w.frames() as usize;
        let letters: Vec<u8> = words
            .iter()
            .filter_map(|x| ctc::tokens(x))
            .flatten()
            .collect();
        let mut logits = vec![0f32; n * VOCAB_LEN];
        for t in 0..n {
            let row = &mut logits[t * VOCAB_LEN..(t + 1) * VOCAB_LEN];
            for v in row.iter_mut() {
                *v = rng.unit() * 4.0 - 2.0;
            }
            row[usize::from(ctc::BLANK)] += 3.0;
            let k = letters[t * letters.len() / n];
            row[usize::from(k)] += 2.0 + rng.unit() * 3.0;
        }
        let lp = LogProbs::from_logits(&logits, n).expect("logits");
        for t in 0..n {
            for v in lp.row(t) {
                out.extend_from_slice(&v.to_bits().to_le_bytes());
            }
            out.extend_from_slice(&lp.blank_prob(t).to_bits().to_le_bytes());
        }
        let c = ctc::align_chunk(w, &lp, words).expect("align");
        let a = &c.alignment;
        for b in [a.frames.start as u64, a.frames.end as u64] {
            out.extend_from_slice(&b.to_le_bytes());
        }
        out.extend_from_slice(&a.score.expect("feasible").to_bits().to_le_bytes());
        for s in &a.path {
            out.push(s.token);
            out.extend_from_slice(&s.word.unwrap_or(u32::MAX).to_le_bytes());
        }
        for (word, time) in a.words.iter().zip(&c.times) {
            match (word, time) {
                (WordAlignment::Aligned(s), Some(t)) => {
                    for v in [s.first as u64, s.last as u64, t.start_ms, t.end_ms] {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
                (WordAlignment::Unaligned(_), None) => out.extend_from_slice(&[0xff; 32]),
                other => panic!("span and time disagree: {other:?}"),
            }
        }
    }
    out
}
